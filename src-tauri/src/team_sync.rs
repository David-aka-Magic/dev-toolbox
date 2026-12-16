//! Keeps this computer's Projects, saved commands and Gantt charts in step with the
//! team server, in the background.
//!
//! Each round first asks the server which shared projects this account is in.
//! A shared project's rows (the project, its links, and the Gantt charts linked
//! to it when it was shared or since) sync with that project on the server; the
//! rest sync with the account's personal space. A shared project the server no
//! longer lists, because this account left it or it was deleted, is removed here.
//!
//! Every few seconds it looks for changes made here and sends them; every half
//! minute, and when the window comes back into focus, it also pulls what changed
//! elsewhere. What goes into SQLite and out of it is sync_store's business; the
//! sign-in is team_server's. The web page hears about it through these events:
//! `team-sync-status` with a [`SyncStatus`], `projects-changed` when rows from the
//! server changed what's in projects.db, `saved-data-changed` with the lists of
//! toolkit.db that changed, like `["command"]`, and `gantt-changed` for gantt.db.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use reqwest::StatusCode;
use rusqlite::Connection;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::Notify;
use tokio::time::Instant;
use toolkit_sync::api::{CreateProjectRequest, ProjectInfo, PullQuery, PullResponse, PushRequest, PushResponse, UserInfo, MAX_PUSH};

use crate::gantt_db::GanttDb;
use crate::local_data::LocalData;
use crate::project_db::ProjectDb;
use crate::sync_store::{self, Table, GANTT_TABLES, PERSONAL, PROJECT_TABLES, TOOLKIT_TABLES};
use crate::team_server::{self, CallError};

/// How often to look for changes made here.
const LOOK_EVERY: Duration = Duration::from_secs(5);
/// How often to pull changes made elsewhere.
const PULL_EVERY: Duration = Duration::from_secs(30);
/// How many rows to ask for in one pull.
const PULL_PAGE: u32 = 500;

#[derive(Debug, Clone, Copy, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum SyncState {
    /// No team server set up.
    Off,
    /// Not signed in to it.
    SignedOut,
    /// Sending changes made here.
    Syncing,
    /// Everything here is on the server, as of `last_synced`.
    Synced,
    /// The server can't be reached; changes wait here until it can.
    Offline,
    /// The server answered with something that stopped syncing.
    Problem,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SyncStatus {
    pub state: SyncState,
    /// Changes made here that the server doesn't have yet.
    pub pending: i64,
    /// When the last round finished, in milliseconds since 1970.
    pub last_synced: Option<i64>,
    pub message: Option<String>,
}

impl Default for SyncStatus {
    fn default() -> Self {
        SyncStatus { state: SyncState::Off, pending: 0, last_synced: None, message: None }
    }
}

#[derive(Default)]
struct Shared {
    /// The server's address, as team_server saves it.
    url: Mutex<Option<String>>,
    status: Mutex<SyncStatus>,
    /// Rings to sync now instead of waiting.
    wake: Notify,
}

/// The sync loop's state, managed by Tauri.
#[derive(Clone, Default)]
pub struct TeamSync(Arc<Shared>);

/// Starts the loop. It does nothing until the page names a server.
pub fn start(app: AppHandle, sync: TeamSync) {
    tauri::async_runtime::spawn(run(app, sync.0));
}

// ---------- Commands ----------

/// Which server to sync with, or none. The page calls this when it starts and
/// whenever the server in Settings changes.
#[tauri::command]
pub fn team_sync_set_server(sync: tauri::State<'_, TeamSync>, url: Option<String>) -> Result<(), String> {
    let url = url.filter(|u| !u.trim().is_empty()).map(|u| team_server::normalize_url(&u)).transpose()?;
    let mut current = sync.0.url.lock().unwrap();
    if *current != url {
        *current = url;
        sync.0.wake.notify_one();
    }
    Ok(())
}

/// Sync now, such as when the window comes back into focus or after signing in.
#[tauri::command]
pub fn team_sync_now(sync: tauri::State<'_, TeamSync>) {
    sync.0.wake.notify_one();
}

#[tauri::command]
pub fn team_sync_status(sync: tauri::State<'_, TeamSync>) -> SyncStatus {
    sync.0.status.lock().unwrap().clone()
}

/// The server and sign-in that sharing works with, or why there isn't one.
fn signed_in(sync: &TeamSync) -> Result<(String, team_server::Saved), String> {
    let url = sync.0.url.lock().unwrap().clone().ok_or("Set up a team server in Settings → Team Server first.")?;
    let saved = team_server::load(&url).ok_or("Sign in to the team server in Settings → Team Server first.")?;
    Ok((url, saved))
}

/// The shared projects the signed-in account is in, with its role in each.
#[tauri::command]
pub async fn team_shared_projects(sync: tauri::State<'_, TeamSync>) -> Result<Vec<ProjectInfo>, String> {
    let (url, saved) = signed_in(&sync)?;
    let request = team_server::client().get(format!("{url}/api/projects")).bearer_auth(&saved.token);
    team_server::send(request).await.map_err(|e| e.explain(&url))
}

/// Shares a project: puts it on the team server with this account as its
/// owner, and moves it, its links and its linked Gantt charts out of the
/// personal space to sync with it there instead.
#[tauri::command]
pub async fn team_share_project(app: AppHandle, sync: tauri::State<'_, TeamSync>, project_id: String) -> Result<ProjectInfo, String> {
    let (url, saved) = signed_in(&sync)?;
    let name: String = {
        let conn = app.state::<ProjectDb>().inner().0.lock().unwrap();
        conn.query_row("SELECT name FROM projects WHERE id = ?1", [&project_id], |r| r.get(0)).map_err(|e| e.to_string())?
    };
    let body = CreateProjectRequest { id: project_id.clone(), name };
    let request = team_server::client().post(format!("{url}/api/projects")).bearer_auth(&saved.token).json(&body);
    let info: ProjectInfo = team_server::send(request).await.map_err(|e| e.explain(&url))?;
    {
        let projects = app.state::<ProjectDb>().inner().0.lock().unwrap();
        let gantt = app.state::<GanttDb>().inner().0.lock().unwrap();
        sync_store::share_project(&projects, &gantt, &project_id).map_err(|e| e.to_string())?;
    }
    sync.0.wake.notify_one();
    Ok(info)
}

/// Moves a Gantt chart into a shared project: see `sync_store::share_chart`.
pub(crate) fn share_chart(app: &AppHandle, chart: &str, space: &str) -> rusqlite::Result<()> {
    sync_store::share_chart(&app.state::<GanttDb>().inner().0.lock().unwrap(), chart, space)
}

// ---------- The loop ----------

/// Why a round stopped.
enum Stop {
    SignedOut(Option<String>),
    Offline(String),
    Problem(String),
}

impl Stop {
    fn from_call(error: CallError, url: &str) -> Stop {
        match error {
            CallError::Offline(detail) => Stop::Offline(detail),
            CallError::Rejected { status: StatusCode::UNAUTHORIZED, message } => Stop::SignedOut(Some(message)),
            other => Stop::Problem(other.explain(url)),
        }
    }
}

impl From<rusqlite::Error> for Stop {
    fn from(e: rusqlite::Error) -> Self {
        Stop::Problem(format!("projects.db: {e}"))
    }
}

async fn run(app: AppHandle, shared: Arc<Shared>) {
    let mut next_pull = Instant::now();
    // After a round that didn't get through, wait for the next pull, or a wake,
    // before trying again, instead of every few seconds.
    let mut stuck = false;
    loop {
        let woken = tokio::select! {
            _ = shared.wake.notified() => true,
            _ = tokio::time::sleep(LOOK_EVERY) => false,
        };
        let Some(url) = shared.url.lock().unwrap().clone() else {
            update(&app, &shared, SyncStatus::default());
            continue;
        };
        let pull = woken || Instant::now() >= next_pull;
        let pending = count_pending(&app).unwrap_or(0);
        if !pull && (stuck || pending == 0) {
            // Nothing to do now, but the count of what's waiting can change.
            let mut status = shared.status.lock().unwrap().clone();
            status.pending = pending;
            update(&app, &shared, status);
            continue;
        }
        if pull {
            next_pull = Instant::now() + PULL_EVERY;
        }

        let last_synced = shared.status.lock().unwrap().last_synced;
        let outcome = round(&app, &shared, &url, pull).await;
        let pending = count_pending(&app).unwrap_or(0);
        stuck = outcome.is_err();
        let status = match outcome {
            Ok(()) => SyncStatus { state: SyncState::Synced, pending, last_synced: Some(now_ms()), message: None },
            Err(Stop::SignedOut(message)) => SyncStatus { state: SyncState::SignedOut, pending, last_synced, message },
            Err(Stop::Offline(detail)) => SyncStatus { state: SyncState::Offline, pending, last_synced, message: Some(detail) },
            Err(Stop::Problem(message)) => {
                log::warn!("team sync: {message}");
                SyncStatus { state: SyncState::Problem, pending, last_synced, message: Some(message) }
            }
        };
        update(&app, &shared, status);
    }
}

/// The databases that sync: each one's connection, its tables, and the event that
/// tells the page when rows from the server changed it. projects.db comes first:
/// it says which projects are shared before the others sync.
fn databases(app: &AppHandle) -> [(&Mutex<Connection>, &'static [Table], &'static str); 3] {
    [
        (&app.state::<ProjectDb>().inner().0, PROJECT_TABLES, "projects-changed"),
        (&app.state::<LocalData>().inner().0, TOOLKIT_TABLES, "saved-data-changed"),
        (&app.state::<GanttDb>().inner().0, GANTT_TABLES, "gantt-changed"),
    ]
}

/// One round for the app: the sign-in from Credential Manager, the databases, and
/// the status and events for the page.
async fn round(app: &AppHandle, shared: &Shared, url: &str, pull: bool) -> Result<(), Stop> {
    let saved = team_server::load(url).ok_or(Stop::SignedOut(None))?;
    // Asked every round, so that leaving a project, or its deletion, is noticed.
    let request = team_server::client().get(format!("{url}/api/projects")).bearer_auth(&saved.token);
    let projects: Vec<ProjectInfo> = team_server::send(request).await.map_err(|e| Stop::from_call(e, url))?;
    let in_projects: Vec<String> = projects.into_iter().map(|p| p.id).collect();
    let sending = |count: usize| {
        let mut status = shared.status.lock().unwrap().clone();
        status.state = SyncState::Syncing;
        status.pending = count as i64;
        update(app, shared, status);
    };
    for (db, tables, event) in databases(app) {
        let rewritten = sync_db(db, tables, url, &saved.token, &saved.user, &in_projects, pull, &sending).await?;
        if rewritten > 0 {
            if event == "saved-data-changed" {
                let lists: Vec<&str> = tables.iter().filter_map(|t| t.scope.map(|(_, list)| list)).collect();
                let _ = app.emit(event, lists);
            } else {
                let _ = app.emit(event, ());
            }
        }
    }
    Ok(())
}

/// Syncs `db`'s `tables` with each shared project in `shared`, then with the
/// personal space: sends what changed here, then, if `pull`, takes in what
/// changed elsewhere. `sending` hears how many changes are about to go, when
/// there are any. Gives back how many rows here were changed to match the server.
#[allow(clippy::too_many_arguments)]
async fn sync_db(
    db: &Mutex<Connection>,
    tables: &[Table],
    url: &str,
    token: &str,
    user: &UserInfo,
    shared: &[String],
    pull: bool,
    sending: &(dyn Fn(usize) + Sync),
) -> Result<usize, Stop> {
    let account = format!("{url} {}", user.id);
    let can_share = tables.iter().any(|t| t.root.is_some());

    let (rebound, mut rewritten) = {
        let conn = db.lock().unwrap();
        let rebound = sync_store::bind(&conn, tables, &account)?;
        if std::ptr::eq(tables, PROJECT_TABLES) {
            // A shared project is its own root. Shared from another computer, its
            // rows here wait to hear from it rather than being sent again.
            for id in shared {
                sync_store::assign(&conn, id, id)?;
            }
        }
        let mut dropped = 0;
        for space in sync_store::spaces(&conn)? {
            if !shared.contains(&space) {
                let rows = sync_store::drop_space(&conn, tables, &space)?;
                log::info!("team sync: no longer in shared project {space}; removed its {rows} rows here");
                dropped += rows;
            }
        }
        (rebound, dropped)
    };
    if rebound {
        let kinds: Vec<&str> = tables.iter().map(|t| t.kind).collect();
        log::info!("team sync: {} now synced with {account}", kinds.join(", "));
    }

    // Shared projects first: a project shared from another computer joins its
    // shared project before its old copies are deleted from the personal space.
    let spaces: Vec<&str> = if can_share { shared.iter().map(String::as_str).collect() } else { Vec::new() };
    for space in spaces.into_iter().chain([PERSONAL]) {
        let project_id = if space == PERSONAL { user.personal_project_id.as_str() } else { space };
        match sync_space(db, tables, url, token, space, project_id, pull || rebound, sending).await {
            Ok(n) => rewritten += n,
            // Left or removed since the list was fetched: it goes next round.
            Err(CallError::Rejected { status: StatusCode::FORBIDDEN, .. }) if space != PERSONAL => {}
            Err(e) => return Err(Stop::from_call(e, url)),
        }
    }
    Ok(rewritten)
}

/// Syncs `db`'s rows that belong to `space` with the server's project `project_id`.
#[allow(clippy::too_many_arguments)]
async fn sync_space(
    db: &Mutex<Connection>,
    tables: &[Table],
    url: &str,
    token: &str,
    space: &str,
    project_id: &str,
    pull: bool,
    sending: &(dyn Fn(usize) + Sync),
) -> Result<usize, CallError> {
    let (changes, sent) = sync_store::collect(&db.lock().unwrap(), tables, space)?;
    let mut rewritten = 0;
    if !changes.is_empty() {
        sending(changes.len());
    }
    for (chunk, chunk_sent) in changes.chunks(MAX_PUSH).zip(sent.chunks(MAX_PUSH)) {
        let body = PushRequest { project_id: project_id.to_string(), changes: chunk.to_vec() };
        let request = team_server::client().post(format!("{url}/api/sync/push")).bearer_auth(token).json(&body);
        let answer: PushResponse = team_server::send(request).await?;
        if answer.results.len() != chunk.len() {
            return Err(CallError::Local(format!(
                "The server answered {} of the {} changes sent.",
                answer.results.len(),
                chunk.len()
            )));
        }
        let conn = db.lock().unwrap();
        rewritten += sync_store::settle(&conn, tables, space, chunk_sent, &answer.results)?;
    }

    if pull {
        // All the pages first, then into SQLite in one go, so that a link whose
        // project comes on a later page still finds it there.
        let mut after = sync_store::cursor(&db.lock().unwrap(), space)?;
        let mut items = Vec::new();
        loop {
            let query = PullQuery { project_id: project_id.to_string(), after, limit: Some(PULL_PAGE) };
            let request = team_server::client().get(format!("{url}/api/sync/pull")).bearer_auth(token).query(&query);
            let page: PullResponse = team_server::send(request).await?;
            items.extend(page.items);
            after = page.next_after;
            if !page.more {
                break;
            }
        }
        let conn = db.lock().unwrap();
        rewritten += sync_store::absorb(&conn, tables, space, &items, after)?;
    }
    Ok(rewritten)
}

fn count_pending(app: &AppHandle) -> rusqlite::Result<i64> {
    let mut count = 0;
    for (db, tables, _) in databases(app) {
        count += sync_store::pending(&db.lock().unwrap(), tables)?;
    }
    Ok(count)
}

/// Saves the status, and tells the page when it changed.
fn update(app: &AppHandle, shared: &Shared, status: SyncStatus) {
    let mut current = shared.status.lock().unwrap();
    if *current != status {
        *current = status.clone();
        drop(current);
        let _ = app.emit("team-sync-status", status);
    }
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

#[cfg(test)]
mod tests {
    //! Two computers' projects.db syncing through a real toolkit-server. Skipped
    //! unless TEAM_SERVER_URL, TEAM_SERVER_USER and TEAM_SERVER_PASSWORD are set,
    //! such as `http://localhost:8787`, `test` and `dev-toolbox` for the Docker one.
    //! It adds a project to that account and deletes it again at the end.

    use super::*;
    use crate::project_db;
    use toolkit_sync::api::{LoginRequest, SessionResponse};

    async fn sign_in() -> Option<(String, SessionResponse)> {
        let url = std::env::var("TEAM_SERVER_URL").ok()?;
        let body = LoginRequest {
            username: std::env::var("TEAM_SERVER_USER").ok()?,
            password: std::env::var("TEAM_SERVER_PASSWORD").ok()?,
            device_name: Some("team_sync test".into()),
        };
        let session = team_server::send(team_server::client().post(format!("{url}/api/auth/login")).json(&body)).await.ok()?;
        Some((url, session))
    }

    fn computer() -> Mutex<Connection> {
        let conn = Connection::open_in_memory().unwrap();
        project_db::create_tables(&conn).unwrap();
        Mutex::new(conn)
    }

    async fn sync(db: &Mutex<Connection>, url: &str, session: &SessionResponse) -> usize {
        match sync_db(db, PROJECT_TABLES, url, &session.token, &session.user, &[], true, &|_| {}).await {
            Ok(n) => n,
            Err(Stop::Offline(e) | Stop::Problem(e)) => panic!("{e}"),
            Err(Stop::SignedOut(e)) => panic!("signed out: {e:?}"),
        }
    }

    fn names(db: &Mutex<Connection>) -> Vec<(String, Vec<String>)> {
        project_db::list(&db.lock().unwrap())
            .unwrap()
            .into_iter()
            .map(|p| (p.name, p.links.into_iter().map(|l| l.target).collect()))
            .collect()
    }

    #[tokio::test]
    async fn two_computers_sync_through_the_server() {
        let Some((url, session)) = sign_in().await else {
            eprintln!("skipped: set TEAM_SERVER_URL, TEAM_SERVER_USER and TEAM_SERVER_PASSWORD");
            return;
        };
        let (desk, laptop) = (computer(), computer());
        // Whatever the account already has comes down to both first.
        sync(&desk, &url, &session).await;
        sync(&laptop, &url, &session).await;
        let before = names(&desk);

        let name = format!("team_sync test {}", uuid::Uuid::new_v4());
        let p = project_db::create(&desk.lock().unwrap(), &name).unwrap();
        project_db::link(&desk.lock().unwrap(), &p, "folder", "C:\\code\\toolkit", "").unwrap();
        sync(&desk, &url, &session).await;
        assert_eq!(sync(&laptop, &url, &session).await, 2);
        assert!(names(&laptop).contains(&(name.clone(), vec!["C:\\code\\toolkit".to_string()])));

        project_db::rename(&laptop.lock().unwrap(), &p, "renamed on the laptop").unwrap();
        sync(&laptop, &url, &session).await;
        sync(&desk, &url, &session).await;
        assert!(names(&desk).iter().any(|(n, _)| n == "renamed on the laptop"));

        project_db::delete(&desk.lock().unwrap(), &p).unwrap();
        sync(&desk, &url, &session).await;
        sync(&laptop, &url, &session).await;
        assert_eq!(names(&desk), before);
        assert_eq!(names(&laptop), before);
        for db in [&desk, &laptop] {
            assert_eq!(sync_store::pending(&db.lock().unwrap(), PROJECT_TABLES).unwrap(), 0);
        }

        let _ = team_server::client().post(format!("{url}/api/auth/logout")).bearer_auth(&session.token).send().await;
    }

    #[tokio::test]
    async fn saved_commands_sync_through_the_server() {
        let Some((url, session)) = sign_in().await else {
            eprintln!("skipped: set TEAM_SERVER_URL, TEAM_SERVER_USER and TEAM_SERVER_PASSWORD");
            return;
        };
        let toolkit = || {
            let conn = Connection::open_in_memory().unwrap();
            crate::local_data::create_tables(&conn).unwrap();
            Mutex::new(conn)
        };
        let sync = |db| sync_db(db, TOOLKIT_TABLES, &url, &session.token, &session.user, &[], true, &|_| {});
        let (desk, laptop) = (toolkit(), toolkit());
        assert!(sync(&desk).await.is_ok());
        assert!(sync(&laptop).await.is_ok());

        let id = format!("team_sync-test-{}", uuid::Uuid::new_v4());
        let command = serde_json::json!({ "id": id, "name": "Test", "command": "echo synced", "run": false });
        let placed = crate::local_data::Placed { id: id.clone(), position: 0, data: command.clone() };
        crate::local_data::write(&mut desk.lock().unwrap(), "command", &[placed], &[]).unwrap();
        assert!(sync(&desk).await.is_ok());
        assert!(sync(&laptop).await.is_ok());
        let on_laptop = crate::local_data::list(&laptop.lock().unwrap(), "command").unwrap();
        assert!(on_laptop.iter().any(|item| item.data == command));

        crate::local_data::write(&mut laptop.lock().unwrap(), "command", &[], std::slice::from_ref(&id)).unwrap();
        assert!(sync(&laptop).await.is_ok());
        assert!(sync(&desk).await.is_ok());
        assert!(!crate::local_data::list(&desk.lock().unwrap(), "command").unwrap().iter().any(|item| item.id == id));
        for db in [&desk, &laptop] {
            assert_eq!(sync_store::pending(&db.lock().unwrap(), TOOLKIT_TABLES).unwrap(), 0);
        }
        let _ = team_server::client().post(format!("{url}/api/auth/logout")).bearer_auth(&session.token).send().await;
    }

    #[tokio::test]
    async fn gantt_charts_sync_through_the_server() {
        let Some((url, session)) = sign_in().await else {
            eprintln!("skipped: set TEAM_SERVER_URL, TEAM_SERVER_USER and TEAM_SERVER_PASSWORD");
            return;
        };
        let gantt = || Mutex::new(crate::gantt_db::initialize(std::path::Path::new(":memory:")).unwrap());
        let sync = |db| sync_db(db, GANTT_TABLES, &url, &session.token, &session.user, &[], true, &|_| {});
        let (desk, laptop) = (gantt(), gantt());
        assert!(sync(&desk).await.is_ok());
        assert!(sync(&laptop).await.is_ok());

        let g = format!("team_sync-test-{}", uuid::Uuid::new_v4());
        desk.lock()
            .unwrap()
            .execute_batch(&format!(
                "INSERT INTO gantt_projects (id, name, start_date) VALUES ('{g}', 'Test chart', '2026-12-01');
                 INSERT INTO gantt_tasks (id, project_id, title, start_date, end_date) VALUES ('{g}-t1', '{g}', 'Parent', '2026-12-01', '2026-12-05');
                 INSERT INTO gantt_tasks (id, project_id, title, start_date, end_date, parent_task_id)
                     VALUES ('{g}-t2', '{g}', 'Child', '2026-12-01', '2026-12-02', '{g}-t1');
                 INSERT INTO gantt_milestones (id, project_id, title, date) VALUES ('{g}-m1', '{g}', 'Done', '2026-12-06');"
            ))
            .unwrap();
        assert!(sync(&desk).await.is_ok());
        assert!(sync(&laptop).await.is_ok());
        let parent: String = laptop
            .lock()
            .unwrap()
            .query_row(&format!("SELECT parent_task_id FROM gantt_tasks WHERE id = '{g}-t2'"), [], |r| r.get(0))
            .unwrap();
        assert_eq!(parent, format!("{g}-t1"));

        laptop.lock().unwrap().execute(&format!("DELETE FROM gantt_projects WHERE id = '{g}'"), []).unwrap();
        assert!(sync(&laptop).await.is_ok());
        assert!(sync(&desk).await.is_ok());
        assert!(sync(&laptop).await.is_ok());
        assert!(sync(&desk).await.is_ok());
        for db in [&desk, &laptop] {
            let conn = db.lock().unwrap();
            let left: i64 = conn
                .query_row(&format!("SELECT (SELECT COUNT(*) FROM gantt_projects WHERE id = '{g}') + (SELECT COUNT(*) FROM gantt_tasks WHERE project_id = '{g}')"), [], |r| r.get(0))
                .unwrap();
            assert_eq!(left, 0);
            assert_eq!(sync_store::pending(&conn, GANTT_TABLES).unwrap(), 0);
        }
        let _ = team_server::client().post(format!("{url}/api/auth/logout")).bearer_auth(&session.token).send().await;
    }
}
