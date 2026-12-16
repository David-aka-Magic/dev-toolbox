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
//! toolkit.db that changed, like `["command"]`, `gantt-changed` for gantt.db, and
//! `vault-synced` when note files in the vault were written from the server, and
//! `vault-sync-pictures` with the notes newly left out for a picture in their text.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use reqwest::StatusCode;
use rusqlite::Connection;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::Notify;
use tokio::time::Instant;
use toolkit_sync::api::{ProjectInfo, PullQuery, PullResponse, PushRequest, PushResponse, UserInfo, MAX_PUSH};
use toolkit_sync::Role;

use crate::gantt_db::GanttDb;
use crate::local_data::LocalData;
use crate::project_db::ProjectDb;
use crate::planner_db::PlannerDb;
use crate::sticky_db::StickyDb;
use crate::sync_store::{self, Table, GANTT_TABLES, PERSONAL, PLANNER_TABLES, PROJECT_TABLES, STICKY_TABLES, TOOLKIT_TABLES};
use crate::team_notify::{self, Assigned};
use crate::team_server::{self, CallError};
use crate::vault_sync;

/// How often to look for changes made here.
const LOOK_EVERY: Duration = Duration::from_secs(5);
/// How often to pull changes made elsewhere.
const PULL_EVERY: Duration = Duration::from_secs(30);
/// How often while a note in a shared Vault node is open, so two people
/// editing it see each other's changes within seconds.
const PULL_EVERY_LIVE: Duration = Duration::from_secs(5);
// While the live connection is up (team_live), the server says when there's
// something to pull, so PULL_EVERY is only a safety net.
/// About how many bytes of changes to send in one push. Vault notes make
/// changes big; the server takes up to 16 MB.
const PUSH_BYTES: usize = 4 * 1024 * 1024;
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
    /// Held through each round, and while a project is shared, left or stops
    /// being shared, so a round never sees that half done.
    turn: tokio::sync::Mutex<()>,
    /// The shared projects this account is only a viewer in, as of the last round.
    viewing: Mutex<Vec<String>>,
    /// The vault's folder, for syncing notes (vault_sync), once the page has said.
    vault: Mutex<Option<std::path::PathBuf>>,
    /// The notes open in the Vault, by path in the vault.
    open_notes: Mutex<Vec<String>>,
    /// The signed-in username, as of the last round.
    me: Mutex<Option<String>>,
    /// The notes last said to be left out for having a picture in their text.
    with_pictures: Mutex<Vec<String>>,
    /// The next round should pull too, not only send.
    pull_wanted: AtomicBool,
    /// The live connection to the server is up (team_live).
    live_connected: AtomicBool,
    /// Rings when the open notes change, for team_live to tell the server.
    opened: Notify,
}

impl Shared {
    /// A round now, sending and pulling.
    fn wake_pull(&self) {
        self.pull_wanted.store(true, Ordering::SeqCst);
        self.wake.notify_one();
    }
}

/// The sync loop's state, managed by Tauri.
#[derive(Clone, Default)]
pub struct TeamSync(Arc<Shared>);

impl TeamSync {
    /// The server and sign-in that sharing works with, or why there isn't one.
    pub(crate) fn signed_in(&self) -> Result<(String, team_server::Saved), String> {
        let url = self.0.url.lock().unwrap().clone().ok_or("Set up a team server in Settings → Team Server first.")?;
        let saved = team_server::load(&url).ok_or("Sign in to the team server in Settings → Team Server first.")?;
        Ok((url, saved))
    }

    /// Waits for the round in progress, if any, and keeps the next one from starting until it's dropped.
    pub(crate) async fn hold(&self) -> tokio::sync::MutexGuard<'_, ()> {
        self.0.turn.lock().await
    }

    pub(crate) fn wake(&self) {
        self.0.wake_pull();
    }

    /// Sends what changed here now, without pulling, such as a note just saved.
    pub(crate) fn push_soon(&self) {
        self.0.wake.notify_one();
    }

    /// The server's URL, as the page set it.
    pub(crate) fn url(&self) -> Option<String> {
        self.0.url.lock().unwrap().clone()
    }

    /// The notes open in the Vault, by path in the vault.
    pub(crate) fn open_notes(&self) -> Vec<String> {
        self.0.open_notes.lock().unwrap().clone()
    }

    /// Rings when the open notes change.
    pub(crate) fn opened(&self) -> &Notify {
        &self.0.opened
    }

    pub(crate) fn set_live(&self, up: bool) {
        self.0.live_connected.store(up, Ordering::SeqCst);
    }
}

/// A note was saved in the Vault: if it's in a node that syncs with a shared
/// project, it's sent now instead of at the next look.
pub(crate) fn note_saved(app: &AppHandle, path: &str) {
    let shared = {
        let conn = app.state::<ProjectDb>().inner().0.lock().unwrap();
        vault_sync::open_in_shared(&conn, &[path.to_string()]).unwrap_or(false)
    };
    if shared {
        app.state::<TeamSync>().push_soon();
    }
}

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
        sync.0.wake_pull();
    }
    Ok(())
}

/// Where the vault is, for syncing the notes of Vault nodes linked to projects.
/// The page calls this when it starts and whenever the vault's folder changes.
#[tauri::command]
pub fn team_sync_set_vault(sync: tauri::State<'_, TeamSync>, root: Option<String>) {
    *sync.0.vault.lock().unwrap() = root.filter(|r| !r.trim().is_empty()).map(Into::into);
    sync.0.wake_pull();
}

/// The notes open in the Vault. While one of them is in a shared node, changes
/// from others are fetched every few seconds instead of every half minute.
#[tauri::command]
pub fn team_sync_open_notes(sync: tauri::State<'_, TeamSync>, paths: Vec<String>) {
    *sync.0.open_notes.lock().unwrap() = paths;
    sync.0.opened.notify_one();
}

/// The folders of the vault whose notes sync, and whether each is shared.
#[tauri::command]
pub fn team_vault_folders(app: AppHandle) -> Result<Vec<vault_sync::SyncedFolder>, String> {
    let conn = app.state::<ProjectDb>().inner().0.lock().unwrap();
    vault_sync::synced_folders(&conn).map_err(|e| e.to_string())
}

/// Sync now, such as when the window comes back into focus or after signing in.
#[tauri::command]
pub fn team_sync_now(sync: tauri::State<'_, TeamSync>) {
    sync.0.wake_pull();
}

#[tauri::command]
pub fn team_sync_status(sync: tauri::State<'_, TeamSync>) -> SyncStatus {
    sync.0.status.lock().unwrap().clone()
}

/// Whether this account can only look at a shared project. Moving a chart or a
/// command into one would only have it put back, so it stays where it is.
pub(crate) fn viewer_in(app: &AppHandle, space: &str) -> bool {
    app.state::<TeamSync>().0.viewing.lock().unwrap().iter().any(|s| s == space)
}

/// Moves a Gantt chart into a shared project: see `sync_store::share_chart`.
pub(crate) fn share_chart(app: &AppHandle, chart: &str, space: &str) -> rusqlite::Result<()> {
    if viewer_in(app, space) {
        return Ok(());
    }
    sync_store::share_chart(&app.state::<GanttDb>().inner().0.lock().unwrap(), chart, space)
}

/// Moves a saved command into a shared project: see `sync_store::share_command`.
pub(crate) fn share_command(app: &AppHandle, command: &str, space: &str) -> rusqlite::Result<()> {
    if viewer_in(app, space) {
        return Ok(());
    }
    sync_store::share_command(&app.state::<LocalData>().inner().0.lock().unwrap(), command, space)
}

/// Moves a snippet into a shared project: see `sync_store::share_snippet`.
pub(crate) fn share_snippet(app: &AppHandle, snippet: &str, space: &str) -> rusqlite::Result<()> {
    if viewer_in(app, space) {
        return Ok(());
    }
    sync_store::share_snippet(&app.state::<LocalData>().inner().0.lock().unwrap(), snippet, space)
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
        tokio::select! {
            _ = shared.wake.notified() => {}
            _ = tokio::time::sleep(LOOK_EVERY) => {}
        }
        let Some(url) = shared.url.lock().unwrap().clone() else {
            update(&app, &shared, SyncStatus::default());
            continue;
        };
        // Note files edited since the last look become rows to send.
        {
            let _turn = shared.turn.lock().await;
            reconcile_vault(&app, &shared);
        }
        let pull = shared.pull_wanted.swap(false, Ordering::SeqCst) || Instant::now() >= next_pull;
        let pending = count_pending(&app).unwrap_or(0);
        if !pull && (stuck || pending == 0) {
            // Nothing to do now, but the count of what's waiting can change.
            let mut status = shared.status.lock().unwrap().clone();
            status.pending = pending;
            update(&app, &shared, status);
            continue;
        }
        if pull {
            let connected = shared.live_connected.load(Ordering::SeqCst);
            next_pull = Instant::now() + if !connected && live(&app, &shared) { PULL_EVERY_LIVE } else { PULL_EVERY };
        }

        let last_synced = shared.status.lock().unwrap().last_synced;
        let outcome = {
            let _turn = shared.turn.lock().await;
            round(&app, &shared, &url, pull).await
        };
        let pending = count_pending(&app).unwrap_or(0);
        stuck = outcome.is_err();
        let status = match outcome {
            Ok(()) => SyncStatus { state: SyncState::Synced, pending, last_synced: Some(now_ms()), message: held_note(&app) },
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
pub(crate) fn databases(app: &AppHandle) -> [(&Mutex<Connection>, &'static [Table], &'static str); 5] {
    [
        (&app.state::<ProjectDb>().inner().0, PROJECT_TABLES, "projects-changed"),
        (&app.state::<LocalData>().inner().0, TOOLKIT_TABLES, "saved-data-changed"),
        (&app.state::<GanttDb>().inner().0, GANTT_TABLES, "gantt-changed"),
        (&app.state::<PlannerDb>().inner().0, PLANNER_TABLES, "planner-changed"),
        (&app.state::<StickyDb>().inner().0, STICKY_TABLES, crate::sticky_commands::EVENT_CHANGED),
    ]
}

/// Tells the pages that rows of `tables` changed, after a sync or a put back.
pub(crate) fn announce(app: &AppHandle, event: &str, tables: &[Table]) {
    if event == "saved-data-changed" {
        let lists: Vec<&str> = tables.iter().filter_map(|t| t.scope.map(|(_, list)| list)).collect();
        let _ = app.emit(event, lists);
    } else {
        if event == "planner-changed" {
            // Time entries are in planner.db too, from your other computers and shared projects.
            let _ = app.emit("time-entries-changed", ());
        }
        if event == crate::sticky_commands::EVENT_CHANGED {
            // Notes floating in windows of their own may be gone, or stacked differently.
            crate::sticky_commands::tidy_windows(app);
        }
        let _ = app.emit(event, ());
    }
}

/// One round for the app: the sign-in from Credential Manager, the databases, and
/// the status and events for the page.
async fn round(app: &AppHandle, shared: &Shared, url: &str, pull: bool) -> Result<(), Stop> {
    let saved = team_server::load(url).ok_or(Stop::SignedOut(None))?;
    // Asked every round, so that leaving a project, or its deletion, is noticed.
    let request = team_server::client().get(format!("{url}/api/projects")).bearer_auth(&saved.token);
    let projects: Vec<ProjectInfo> = team_server::send(request).await.map_err(|e| Stop::from_call(e, url))?;
    // The page shows who's online from it, so it's passed on every round.
    let _ = app.emit("team-projects", &projects);
    let in_projects: Vec<String> = projects.iter().map(|p| p.id.clone()).collect();
    let viewing: Vec<String> = projects.iter().filter(|p| p.role == Role::Viewer).map(|p| p.id.clone()).collect();
    *shared.viewing.lock().unwrap() = viewing.clone();
    let mut undone: HashMap<String, usize> = HashMap::new();
    let mut assigned: Vec<Assigned> = Vec::new();
    let sending = |count: usize| {
        let mut status = shared.status.lock().unwrap().clone();
        status.state = SyncState::Syncing;
        status.pending = count as i64;
        update(app, shared, status);
    };
    for (db, tables, event) in databases(app) {
        // A viewer's changes would be refused, and wait to be sent forever.
        let mut put_back = 0;
        {
            let conn = db.lock().unwrap();
            sync_store::prepare(&conn)?;
            for space in &viewing {
                let rows = sync_store::revert(&conn, tables, space)?;
                if rows > 0 {
                    log::info!("team sync: viewer in shared project {space}; put back {rows} rows changed here");
                    *undone.entry(space.clone()).or_default() += rows;
                    put_back += rows;
                }
            }
        }
        let rewritten =
            put_back + sync_db(db, tables, url, &saved.token, &saved.user, &in_projects, pull, &sending, &mut assigned).await?;
        if rewritten > 0 {
            announce(app, event, tables);
        }
    }
    // Notes that came from the server go into their files.
    *shared.me.lock().unwrap() = Some(saved.user.username.clone());
    reconcile_vault(app, shared);
    let put_back: Vec<PutBack> = projects
        .iter()
        .filter_map(|p| undone.get(&p.id).map(|&count| PutBack { project: p.name.clone(), count }))
        .collect();
    if !put_back.is_empty() {
        let _ = app.emit("team-sync-put-back", put_back);
    }
    if !assigned.is_empty() {
        for task in &mut assigned {
            task.project = projects.iter().find(|p| p.id == task.space).map(|p| p.name.clone()).unwrap_or_default();
        }
        let _ = app.emit("team-task-assigned", &assigned);
    }
    Ok(())
}

/// Brings the notes of linked Vault nodes and their rows into step (vault_sync),
/// once the page has said where the vault is and a round has said who's signed
/// in. Tells the page when files changed. Call it holding the turn.
fn reconcile_vault(app: &AppHandle, shared: &Shared) {
    let Some(root) = shared.vault.lock().unwrap().clone() else { return };
    let Some(me) = shared.me.lock().unwrap().clone() else { return };
    let viewing = shared.viewing.lock().unwrap().clone();
    let conn = app.state::<ProjectDb>().inner().0.lock().unwrap();
    match vault_sync::reconcile(&conn, &root, &viewing, &me) {
        Ok(done) => {
            if done.files > 0 {
                let _ = app.emit("vault-synced", ());
            }
            // Said once each time the list changes, not every few seconds.
            let mut told = shared.with_pictures.lock().unwrap();
            if *told != done.with_pictures {
                let new: Vec<&String> = done.with_pictures.iter().filter(|p| !told.contains(p)).collect();
                if !new.is_empty() {
                    let _ = app.emit("vault-sync-pictures", new);
                }
                *told = done.with_pictures;
            }
        }
        Err(e) => log::warn!("team sync: Vault notes: {e}"),
    }
}

/// Whether a note open in the Vault is in a shared node.
fn live(app: &AppHandle, shared: &Shared) -> bool {
    let open = shared.open_notes.lock().unwrap().clone();
    if open.is_empty() {
        return false;
    }
    let conn = app.state::<ProjectDb>().inner().0.lock().unwrap();
    vault_sync::open_in_shared(&conn, &open).unwrap_or(false)
}

/// Changes made here in a project this account is a viewer in, put back, to tell the page.
#[derive(Debug, Clone, Serialize)]
struct PutBack {
    project: String,
    count: usize,
}

/// Syncs `db`'s `tables` with each shared project in `shared`, then with the
/// personal space: sends what changed here, then, if `pull`, takes in what
/// changed elsewhere. `sending` hears how many changes are about to go, when
/// there are any. Gantt tasks someone else newly assigned to this account go
/// into `assigned`. Gives back how many rows here were changed to match the server.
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
    assigned: &mut Vec<Assigned>,
) -> Result<usize, Stop> {
    let account = format!("{url} {}", user.id);
    let can_share = tables.iter().any(|t| t.root.is_some());

    let (rebound, mut rewritten) = {
        let conn = db.lock().unwrap();
        let rebound = sync_store::bind(&conn, tables, &account)?;
        if sync_store::has_kind(tables, "time_entries") {
            // Time entries made here before signing in are this account's.
            crate::time_tracker::claim_mine(&conn, &user.username)?;
        }
        if sync_store::has_kind(tables, "projects") || sync_store::has_kind(tables, "time_entries") {
            // A shared project is its own root, and a time entry's. Shared from another
            // computer, its rows here wait to hear from it rather than being sent again.
            for id in shared {
                sync_store::assign(&conn, tables, id, id)?;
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
        let told = if space == PERSONAL { None } else { Some((user.username.as_str(), &mut *assigned)) };
        match sync_space(db, tables, url, token, space, project_id, pull || rebound, sending, told).await {
            Ok(n) => rewritten += n,
            // Left or removed since the list was fetched: it goes next round.
            Err(CallError::Rejected { status: StatusCode::FORBIDDEN, .. }) if space != PERSONAL => {}
            Err(e) => return Err(Stop::from_call(e, url)),
        }
    }
    Ok(rewritten)
}

/// Syncs `db`'s rows that belong to `space` with the server's project `project_id`.
/// With `told`, Gantt tasks assigned to that username by someone else go into
/// its list, except on the first pull, which brings everything.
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
    told: Option<(&str, &mut Vec<Assigned>)>,
) -> Result<usize, CallError> {
    let (changes, sent) = sync_store::collect(&db.lock().unwrap(), tables, space)?;
    let mut rewritten = 0;
    if !changes.is_empty() {
        sending(changes.len());
    }
    for (start, end) in batches(&changes) {
        let (chunk, chunk_sent) = (&changes[start..end], &sent[start..end]);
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
        let first = after == 0;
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
        if let Some((me, assigned)) = told.filter(|_| !first && sync_store::has_kind(tables, "gantt_tasks")) {
            assigned.extend(team_notify::newly_assigned(&conn, space, &items, me)?);
        }
        rewritten += sync_store::absorb(&conn, tables, space, &items, after)?;
    }
    Ok(rewritten)
}

/// Splits changes into pushes of at most `MAX_PUSH` changes and about `PUSH_BYTES`,
/// as `(start, end)` ranges. A change bigger than that goes on its own.
fn batches(changes: &[toolkit_sync::Change]) -> Vec<(usize, usize)> {
    let mut ranges = Vec::new();
    let (mut start, mut bytes) = (0, 0);
    for (i, change) in changes.iter().enumerate() {
        let size = serde_json::to_vec(change).map(|v| v.len()).unwrap_or(0);
        if i > start && (i - start == MAX_PUSH || bytes + size > PUSH_BYTES) {
            ranges.push((start, i));
            (start, bytes) = (i, 0);
        }
        bytes += size;
    }
    if start < changes.len() {
        ranges.push((start, changes.len()));
    }
    ranges
}

/// Says so when rows from the server couldn't be saved here and are being held.
fn held_note(app: &AppHandle) -> Option<String> {
    let held: i64 = databases(app).iter().map(|(db, _, _)| sync_store::held(&db.lock().unwrap()).unwrap_or(0)).sum();
    match held {
        0 => None,
        1 => Some("1 change from the server couldn't be saved on this computer. It's tried again with each sync.".into()),
        n => Some(format!("{n} changes from the server couldn't be saved on this computer. They're tried again with each sync.")),
    }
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
pub(crate) mod tests {
    //! Two computers' projects.db syncing through a real toolkit-server. Skipped
    //! unless TEAM_SERVER_URL, TEAM_SERVER_USER and TEAM_SERVER_PASSWORD are set,
    //! such as `http://localhost:8787`, `test` and `dev-toolbox` for the Docker one.
    //! It adds a project to that account and deletes it again at the end.

    use super::*;
    use crate::project_db;
    use toolkit_sync::api::{LoginRequest, SessionResponse};

    pub(crate) async fn sign_in() -> Option<(String, SessionResponse)> {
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
        match sync_db(db, PROJECT_TABLES, url, &session.token, &session.user, &[], true, &|_| {}, &mut Vec::new()).await {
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
    async fn an_old_name_from_the_history_can_be_put_back() {
        let Some((url, session)) = sign_in().await else {
            eprintln!("skipped: set TEAM_SERVER_URL, TEAM_SERVER_USER and TEAM_SERVER_PASSWORD");
            return;
        };
        let (desk, laptop) = (computer(), computer());
        sync(&desk, &url, &session).await;
        sync(&laptop, &url, &session).await;
        let name = format!("history test {}", uuid::Uuid::new_v4());
        let p = project_db::create(&desk.lock().unwrap(), &name).unwrap();
        sync(&desk, &url, &session).await;
        sync(&laptop, &url, &session).await;
        project_db::rename(&laptop.lock().unwrap(), &p, "renamed by mistake").unwrap();
        sync(&laptop, &url, &session).await;
        sync(&desk, &url, &session).await;

        // As team_history::team_item_history asks for it.
        let query = toolkit_sync::api::HistoryQuery {
            project_id: session.user.personal_project_id.clone(),
            kind: "projects".into(),
            id: p.clone(),
        };
        let request = team_server::client().get(format!("{url}/api/sync/history")).query(&query).bearer_auth(&session.token);
        let history: toolkit_sync::api::HistoryResponse = team_server::send(request).await.unwrap();
        let names: Vec<_> = history.entries.iter().map(|e| e.fields["name"].as_str().unwrap().to_string()).collect();
        assert_eq!(names, ["renamed by mistake".to_string(), name.clone()]);
        assert_eq!(history.entries[0].made_by.as_deref(), Some(session.user.username.as_str()));

        let table = sync_store::table_of(PROJECT_TABLES, "projects").unwrap();
        sync_store::put_back(&desk.lock().unwrap(), table, PERSONAL, &p, &history.entries[1].fields).unwrap();
        sync(&desk, &url, &session).await;
        sync(&laptop, &url, &session).await;
        assert!(names_of(&laptop).contains(&name));

        project_db::delete(&desk.lock().unwrap(), &p).unwrap();
        sync(&desk, &url, &session).await;
        let _ = team_server::client().post(format!("{url}/api/auth/logout")).bearer_auth(&session.token).send().await;
    }

    #[tokio::test]
    async fn vault_notes_sync_and_merge_through_the_server() {
        let Some((url, session)) = sign_in().await else {
            eprintln!("skipped: set TEAM_SERVER_URL, TEAM_SERVER_USER and TEAM_SERVER_PASSWORD");
            return;
        };
        let me = session.user.username.clone();
        let vault = || {
            let dir = std::env::temp_dir().join(format!("vault-e2e-{}", uuid::Uuid::new_v4()));
            std::fs::create_dir_all(&dir).unwrap();
            dir
        };
        let (desk, laptop) = (computer(), computer());
        let (desk_vault, laptop_vault) = (vault(), vault());
        async fn both(db: &Mutex<Connection>, dir: &std::path::Path, url: &str, session: &SessionResponse, me: &str) {
            vault_sync::reconcile(&db.lock().unwrap(), dir, &[], me).unwrap();
            sync(db, url, session).await;
            vault_sync::reconcile(&db.lock().unwrap(), dir, &[], me).unwrap();
        }
        sync(&desk, &url, &session).await;
        sync(&laptop, &url, &session).await;

        let node = format!("e2e {}", uuid::Uuid::new_v4());
        std::fs::create_dir_all(desk_vault.join(&node)).unwrap();
        std::fs::write(desk_vault.join(&node).join("plan.md"), "one\ntwo\nthree\n").unwrap();
        let p = project_db::create(&desk.lock().unwrap(), "vault e2e").unwrap();
        project_db::link(&desk.lock().unwrap(), &p, "vault-node", &node, "").unwrap();
        both(&desk, &desk_vault, &url, &session, &me).await;
        both(&laptop, &laptop_vault, &url, &session, &me).await;
        let note = laptop_vault.join(&node).join("plan.md");
        assert_eq!(std::fs::read_to_string(&note).unwrap(), "one\ntwo\nthree\n");

        std::fs::write(desk_vault.join(&node).join("plan.md"), "ONE\ntwo\nthree\n").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(&note, "one\ntwo\nTHREE\n").unwrap();
        both(&desk, &desk_vault, &url, &session, &me).await;
        both(&laptop, &laptop_vault, &url, &session, &me).await;
        both(&laptop, &laptop_vault, &url, &session, &me).await;
        both(&desk, &desk_vault, &url, &session, &me).await;
        assert_eq!(std::fs::read_to_string(&note).unwrap(), "ONE\ntwo\nTHREE\n");
        assert_eq!(std::fs::read_to_string(desk_vault.join(&node).join("plan.md")).unwrap(), "ONE\ntwo\nTHREE\n");

        project_db::delete(&desk.lock().unwrap(), &p).unwrap();
        sync(&desk, &url, &session).await;
        let _ = std::fs::remove_dir_all(&desk_vault);
        let _ = std::fs::remove_dir_all(&laptop_vault);
        let _ = team_server::client().post(format!("{url}/api/auth/logout")).bearer_auth(&session.token).send().await;
    }

    fn names_of(db: &Mutex<Connection>) -> Vec<String> {
        names(db).into_iter().map(|(n, _)| n).collect()
    }

    #[tokio::test]
    async fn saved_commands_and_snippets_sync_through_the_server() {
        let Some((url, session)) = sign_in().await else {
            eprintln!("skipped: set TEAM_SERVER_URL, TEAM_SERVER_USER and TEAM_SERVER_PASSWORD");
            return;
        };
        let toolkit = || {
            let conn = Connection::open_in_memory().unwrap();
            crate::local_data::create_tables(&conn).unwrap();
            Mutex::new(conn)
        };
        let (url_, session_) = (&url, &session);
        let sync = move |db| async move { sync_db(db, TOOLKIT_TABLES, url_, &session_.token, &session_.user, &[], true, &|_| {}, &mut Vec::new()).await };
        let (desk, laptop) = (toolkit(), toolkit());
        assert!(sync(&desk).await.is_ok());
        assert!(sync(&laptop).await.is_ok());

        let id = format!("team_sync-test-{}", uuid::Uuid::new_v4());
        let command = serde_json::json!({ "id": id, "name": "Test", "command": "echo synced", "run": false });
        let placed = crate::local_data::Placed { id: id.clone(), position: 0, data: command.clone() };
        crate::local_data::write(&mut desk.lock().unwrap(), "command", &[placed], &[]).unwrap();
        let snippet = serde_json::json!({ "id": id, "title": "Test", "language": "bash", "code": "echo synced", "tags": [] });
        let placed = crate::local_data::Placed { id: id.clone(), position: 0, data: snippet.clone() };
        crate::local_data::write(&mut desk.lock().unwrap(), "snippet", &[placed], &[]).unwrap();
        assert!(sync(&desk).await.is_ok());
        assert!(sync(&laptop).await.is_ok());
        let on_laptop = crate::local_data::list(&laptop.lock().unwrap(), "command").unwrap();
        assert!(on_laptop.iter().any(|item| item.data == command));
        let on_laptop = crate::local_data::list(&laptop.lock().unwrap(), "snippet").unwrap();
        assert!(on_laptop.iter().any(|item| item.data == snippet));

        for kind in ["command", "snippet"] {
            crate::local_data::write(&mut laptop.lock().unwrap(), kind, &[], std::slice::from_ref(&id)).unwrap();
        }
        assert!(sync(&laptop).await.is_ok());
        assert!(sync(&desk).await.is_ok());
        for kind in ["command", "snippet"] {
            assert!(!crate::local_data::list(&desk.lock().unwrap(), kind).unwrap().iter().any(|item| item.id == id));
        }
        for db in [&desk, &laptop] {
            assert_eq!(sync_store::pending(&db.lock().unwrap(), TOOLKIT_TABLES).unwrap(), 0);
        }
        let _ = team_server::client().post(format!("{url}/api/auth/logout")).bearer_auth(&session.token).send().await;
    }

    #[tokio::test]
    async fn sticky_notes_sync_through_the_server() {
        let Some((url, session)) = sign_in().await else {
            eprintln!("skipped: set TEAM_SERVER_URL, TEAM_SERVER_USER and TEAM_SERVER_PASSWORD");
            return;
        };
        let notes = || Mutex::new(crate::sticky_db::initialize(std::path::Path::new(":memory:")).unwrap());
        let (url_, session_) = (&url, &session);
        let sync = move |db| async move { sync_db(db, STICKY_TABLES, url_, &session_.token, &session_.user, &[], true, &|_| {}, &mut Vec::new()).await };
        let (desk, laptop) = (notes(), notes());
        assert!(sync(&desk).await.is_ok());
        assert!(sync(&laptop).await.is_ok());

        let id = format!("team_sync-test-{}", uuid::Uuid::new_v4());
        crate::sticky_db::insert(&desk.lock().unwrap(), &id, "Call the vet", "#b5eaa0", (300.0, 200.0), "small", -1.0).unwrap();
        assert!(sync(&desk).await.is_ok());
        assert!(sync(&laptop).await.is_ok());
        let on_laptop = crate::sticky_db::get(&laptop.lock().unwrap(), &id).unwrap().expect("the note reached the laptop");
        assert_eq!((on_laptop.text.as_str(), on_laptop.size.as_str(), on_laptop.rotation), ("Call the vet", "small", -1.0));

        crate::sticky_db::delete(&laptop.lock().unwrap(), &id).unwrap();
        assert!(sync(&laptop).await.is_ok());
        assert!(sync(&desk).await.is_ok());
        for db in [&desk, &laptop] {
            assert!(crate::sticky_db::get(&db.lock().unwrap(), &id).unwrap().is_none());
            assert_eq!(sync_store::pending(&db.lock().unwrap(), STICKY_TABLES).unwrap(), 0);
        }
        let _ = team_server::client().post(format!("{url}/api/auth/logout")).bearer_auth(&session.token).send().await;
    }

    #[tokio::test]
    async fn the_planner_syncs_through_the_server() {
        let Some((url, session)) = sign_in().await else {
            eprintln!("skipped: set TEAM_SERVER_URL, TEAM_SERVER_USER and TEAM_SERVER_PASSWORD");
            return;
        };
        let planner = || Mutex::new(crate::planner_db::initialize(std::path::Path::new(":memory:")).unwrap());
        let (url_, session_) = (&url, &session);
        let sync = move |db| async move { sync_db(db, PLANNER_TABLES, url_, &session_.token, &session_.user, &[], true, &|_| {}, &mut Vec::new()).await };
        let (desk, laptop) = (planner(), planner());
        assert!(sync(&desk).await.is_ok());
        assert!(sync(&laptop).await.is_ok());

        let p = format!("team_sync-test-{}", uuid::Uuid::new_v4());
        desk.lock()
            .unwrap()
            .execute_batch(&format!(
                "INSERT INTO events (id, title, start_time, end_time) VALUES ('{p}-e', 'Standup', '2026-12-17T09:00', '2026-12-17T09:15');
                 INSERT INTO task_lists (id, name) VALUES ('{p}-l', 'Work');
                 INSERT INTO tasks (id, title, list_id) VALUES ('{p}-t', 'Write the docs', '{p}-l');
                 INSERT INTO time_blocks (id, title, start_time, end_time, task_id) VALUES ('{p}-b', 'Docs', '2026-12-17T10:00', '2026-12-17T11:00', '{p}-t');"
            ))
            .unwrap();
        assert!(sync(&desk).await.is_ok());
        assert!(sync(&laptop).await.is_ok());
        let count = |db: &Mutex<Connection>| -> i64 {
            db.lock()
                .unwrap()
                .query_row(
                    &format!(
                        "SELECT (SELECT COUNT(*) FROM events WHERE id LIKE '{p}%') + (SELECT COUNT(*) FROM task_lists WHERE id LIKE '{p}%')
                              + (SELECT COUNT(*) FROM tasks WHERE id LIKE '{p}%') + (SELECT COUNT(*) FROM time_blocks WHERE id LIKE '{p}%')"
                    ),
                    [],
                    |r| r.get(0),
                )
                .unwrap()
        };
        assert_eq!(count(&laptop), 4);

        laptop
            .lock()
            .unwrap()
            .execute_batch(&format!(
                "DELETE FROM time_blocks WHERE id = '{p}-b'; DELETE FROM tasks WHERE id = '{p}-t';
                 DELETE FROM task_lists WHERE id = '{p}-l'; DELETE FROM events WHERE id = '{p}-e';"
            ))
            .unwrap();
        assert!(sync(&laptop).await.is_ok());
        assert!(sync(&desk).await.is_ok());
        for db in [&desk, &laptop] {
            assert_eq!(count(db), 0);
            assert_eq!(sync_store::pending(&db.lock().unwrap(), PLANNER_TABLES).unwrap(), 0);
        }
        let _ = team_server::client().post(format!("{url}/api/auth/logout")).bearer_auth(&session.token).send().await;
    }

    #[tokio::test]
    async fn time_entries_sync_through_the_server() {
        use crate::time_tracker::{self, For};
        let Some((url, session)) = sign_in().await else {
            eprintln!("skipped: set TEAM_SERVER_URL, TEAM_SERVER_USER and TEAM_SERVER_PASSWORD");
            return;
        };
        let planner = || Mutex::new(crate::planner_db::initialize(std::path::Path::new(":memory:")).unwrap());
        let (url_, session_) = (&url, &session);
        let sync = move |db| async move { sync_db(db, PLANNER_TABLES, url_, &session_.token, &session_.user, &[], true, &|_| {}, &mut Vec::new()).await };
        let (desk, laptop) = (planner(), planner());
        // Timed before signing in: it becomes yours on the first sync.
        let id = format!("team_sync-test-{}", uuid::Uuid::new_v4());
        let what = For { project_id: None, project_name: Some("Cleaning") };
        time_tracker::start(&desk.lock().unwrap(), &id, "The garage", what, None, 1_000).unwrap();
        time_tracker::stop(&desk.lock().unwrap(), 61_000).unwrap();
        assert!(sync(&desk).await.is_ok());
        assert!(sync(&laptop).await.is_ok());

        let on = |db: &Mutex<Connection>| time_tracker::list(&db.lock().unwrap(), 0, 100_000, None).unwrap().into_iter().find(|e| e.id == id);
        let entry = on(&laptop).expect("the entry reached the laptop");
        assert_eq!((entry.description.as_str(), entry.project_name.as_deref()), ("The garage", Some("Cleaning")));
        assert_eq!((entry.started_at, entry.ended_at), (1_000, Some(61_000)));
        assert_eq!(entry.by_user.as_deref(), Some(session.user.username.as_str()));

        time_tracker::update(&laptop.lock().unwrap(), &id, "The garage and the shed", what).unwrap();
        assert!(sync(&laptop).await.is_ok());
        assert!(sync(&desk).await.is_ok());
        assert_eq!(on(&desk).unwrap().description, "The garage and the shed");

        time_tracker::delete(&desk.lock().unwrap(), &id).unwrap();
        assert!(sync(&desk).await.is_ok());
        assert!(sync(&laptop).await.is_ok());
        for db in [&desk, &laptop] {
            assert!(on(db).is_none());
            assert_eq!(sync_store::pending(&db.lock().unwrap(), PLANNER_TABLES).unwrap(), 0);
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
        let (url_, session_) = (&url, &session);
        let sync = move |db| async move { sync_db(db, GANTT_TABLES, url_, &session_.token, &session_.user, &[], true, &|_| {}, &mut Vec::new()).await };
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
