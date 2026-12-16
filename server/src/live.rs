//! Live updates over a WebSocket at `GET /api/live`.
//!
//! The socket only nudges: when someone's changes to a project are saved, the
//! server tells that project's other connected apps "project X changed", and
//! each pulls as it always does. So the rules, roles and history all stay in
//! sync.rs, and an app whose socket drops only goes back to pulling every few
//! seconds. The socket also carries which Vault notes each person has open, so
//! the app can say "Sam has this note open".
//!
//! Who's connected lives in this process's memory: the server is one process.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Mutex;
use std::time::Duration;

use axum::extract::ws::{Message, WebSocket};
use sqlx::PgPool;
use tokio::sync::broadcast;
use tokio::time::{interval, Instant, MissedTickBehavior};
use toolkit_sync::api::{LiveMessage, LiveRequest, NoteViewers, OpenNote, MAX_OPEN_NOTES};
use uuid::Uuid;

/// How often a connection checks that its sign-in still works and which
/// projects it's in, and pings the app so a dead connection is noticed.
const CHECK_EVERY: Duration = Duration::from_secs(30);

#[derive(Debug, Clone)]
enum Event {
    /// A project's rows changed, by the session `by` (which already knows).
    Changed { project_id: String, by: Option<Uuid> },
    /// Who has the project's notes open changed.
    Presence { project_id: String },
}

/// One connected app's open notes.
struct Viewer {
    username: String,
    notes: BTreeSet<OpenNote>,
}

/// The connected apps, shared by every request.
pub struct Live {
    events: broadcast::Sender<Event>,
    viewers: Mutex<HashMap<Uuid, Viewer>>,
}

impl Default for Live {
    fn default() -> Self {
        Live { events: broadcast::channel(256).0, viewers: Mutex::new(HashMap::new()) }
    }
}

impl Live {
    /// Tells the project's connected apps that its rows changed, except the
    /// session that changed them.
    pub fn changed(&self, project_id: &str, by: Option<Uuid>) {
        // Nobody connected is not a mistake.
        let _ = self.events.send(Event::Changed { project_id: project_id.to_string(), by });
    }

    /// Who has which of a project's notes open.
    fn presence(&self, project_id: &str) -> Vec<NoteViewers> {
        let viewers = self.viewers.lock().unwrap();
        let mut notes: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
        for viewer in viewers.values() {
            for note in viewer.notes.iter().filter(|n| n.project_id == project_id) {
                notes.entry(&note.note_id).or_default().insert(&viewer.username);
            }
        }
        notes
            .into_iter()
            .map(|(note_id, names)| NoteViewers { note_id: note_id.to_string(), usernames: names.into_iter().map(str::to_string).collect() })
            .collect()
    }

    /// Sets what one connection has open, and tells the projects that changed.
    fn set_open(&self, connection: Uuid, username: &str, notes: BTreeSet<OpenNote>) {
        let before = {
            let mut viewers = self.viewers.lock().unwrap();
            let before = viewers.remove(&connection).map(|v| v.notes).unwrap_or_default();
            if !notes.is_empty() {
                viewers.insert(connection, Viewer { username: username.to_string(), notes: notes.clone() });
            }
            before
        };
        if before == notes {
            return;
        }
        let projects: BTreeSet<&String> = before.iter().chain(&notes).map(|n| &n.project_id).collect();
        for project_id in projects {
            let _ = self.events.send(Event::Presence { project_id: project_id.clone() });
        }
    }
}

/// The projects a signed-in session's account is in, or None once the
/// session has ended (signed out, or the account was disabled).
async fn still_in(db: &PgPool, session: Uuid) -> Result<Option<BTreeSet<String>>, sqlx::Error> {
    let signed_in: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM sessions s JOIN users u ON u.id = s.user_id
                         WHERE s.id = $1 AND s.expires_at > now() AND u.disabled_at IS NULL)",
    )
    .bind(session)
    .fetch_one(db)
    .await?;
    if !signed_in {
        return Ok(None);
    }
    let projects: Vec<String> =
        sqlx::query_scalar("SELECT m.project_id FROM members m JOIN sessions s ON s.user_id = m.user_id WHERE s.id = $1")
            .bind(session)
            .fetch_all(db)
            .await?;
    Ok(Some(projects.into_iter().collect()))
}

async fn say(socket: &mut WebSocket, message: &LiveMessage) -> bool {
    let text = serde_json::to_string(message).expect("live messages serialize");
    socket.send(Message::Text(text.into())).await.is_ok()
}

/// Serves one app's WebSocket until it closes, its sign-in ends, or it stops answering.
pub async fn serve(live: &Live, db: PgPool, session: Uuid, username: String, mut socket: WebSocket) {
    let connection = Uuid::new_v4();
    let mut events = live.events.subscribe();
    let Ok(Some(mut projects)) = still_in(&db, session).await else { return };
    let mut checked = Instant::now();

    // Who has what open now, in the projects with anyone.
    for project_id in &projects {
        let notes = live.presence(project_id);
        if !notes.is_empty() && !say(&mut socket, &LiveMessage::Presence { project_id: project_id.clone(), notes }).await {
            return;
        }
    }

    let mut check = interval(CHECK_EVERY);
    check.set_missed_tick_behavior(MissedTickBehavior::Delay);
    check.tick().await;
    loop {
        tokio::select! {
            incoming = socket.recv() => match incoming {
                Some(Ok(Message::Text(text))) => match serde_json::from_str::<LiveRequest>(&text) {
                    Ok(LiveRequest::Open { notes }) => {
                        let notes: BTreeSet<OpenNote> =
                            notes.into_iter().filter(|n| projects.contains(&n.project_id)).take(MAX_OPEN_NOTES).collect();
                        live.set_open(connection, &username, notes);
                    }
                    Err(e) => tracing::debug!("live: a message that isn't understood: {e}"),
                },
                Some(Ok(Message::Close(_))) | None | Some(Err(_)) => break,
                Some(Ok(_)) => {}
            },
            event = events.recv() => {
                let message = match event {
                    Ok(Event::Changed { by: Some(by), .. }) if by == session => continue,
                    Ok(Event::Changed { project_id, .. }) => {
                        // Someone just added to a project isn't listened for yet.
                        if !projects.contains(&project_id) && checked.elapsed() > Duration::from_secs(2) {
                            match still_in(&db, session).await {
                                Ok(Some(now)) => projects = now,
                                Ok(None) => break,
                                Err(_) => {}
                            }
                            checked = Instant::now();
                        }
                        if !projects.contains(&project_id) {
                            continue;
                        }
                        LiveMessage::Changed { project_id }
                    }
                    Ok(Event::Presence { project_id }) if projects.contains(&project_id) => {
                        let notes = live.presence(&project_id);
                        LiveMessage::Presence { project_id, notes }
                    }
                    Ok(Event::Presence { .. }) => continue,
                    // Too far behind to know what was missed: say every project changed.
                    Err(broadcast::error::RecvError::Lagged(_)) => {
                        let mut ok = true;
                        for project_id in &projects {
                            ok &= say(&mut socket, &LiveMessage::Changed { project_id: project_id.clone() }).await;
                        }
                        if !ok {
                            break;
                        }
                        continue;
                    }
                    Err(broadcast::error::RecvError::Closed) => break,
                };
                if !say(&mut socket, &message).await {
                    break;
                }
            },
            _ = check.tick() => {
                match still_in(&db, session).await {
                    Ok(Some(now)) => {
                        if now != projects {
                            // Notes left open in a project it's no longer in stop showing.
                            let open: BTreeSet<OpenNote> = live
                                .viewers
                                .lock()
                                .unwrap()
                                .get(&connection)
                                .map(|v| v.notes.iter().filter(|n| now.contains(&n.project_id)).cloned().collect())
                                .unwrap_or_default();
                            projects = now;
                            live.set_open(connection, &username, open);
                        }
                        checked = Instant::now();
                    }
                    Ok(None) => break,
                    Err(e) => tracing::debug!("live: checking a sign-in: {e}"),
                }
                if socket.send(Message::Ping(Vec::new().into())).await.is_err() {
                    break;
                }
            },
        }
    }
    live.set_open(connection, &username, BTreeSet::new());
    let _ = socket.send(Message::Close(None)).await;
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_util::{SinkExt, StreamExt};
    use tokio_tungstenite::tungstenite::client::IntoClientRequest;
    use tokio_tungstenite::tungstenite::Message as WsMessage;
    use toolkit_sync::api::{CreateProjectRequest, PushRequest};
    use toolkit_sync::{Change, Op, Role};

    use crate::auth::create_session;
    use crate::state::AppState;
    use crate::testing::{database, new_user};

    type Socket = tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

    /// A server on a free port, and its address.
    async fn server(db: PgPool) -> (AppState, String) {
        let state = AppState::for_tests(db, None);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let app = crate::routes::router(state.clone());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        (state, format!("127.0.0.1:{}", addr.port()))
    }

    async fn connect(addr: &str, token: &str) -> Socket {
        let mut request = format!("ws://{addr}/api/live").into_client_request().unwrap();
        request.headers_mut().insert("authorization", format!("Bearer {token}").parse().unwrap());
        tokio_tungstenite::connect_async(request).await.unwrap().0
    }

    /// The next message, or None if there's none within a second.
    async fn next(socket: &mut Socket) -> Option<LiveMessage> {
        loop {
            match tokio::time::timeout(Duration::from_secs(1), socket.next()).await {
                Ok(Some(Ok(WsMessage::Text(text)))) => return Some(serde_json::from_str(&text).unwrap()),
                Ok(Some(Ok(_))) => continue,
                _ => return None,
            }
        }
    }

    async fn open(socket: &mut Socket, project_id: &str, note_ids: &[&str]) {
        let notes = note_ids.iter().map(|n| OpenNote { project_id: project_id.into(), note_id: n.to_string() }).collect();
        let text = serde_json::to_string(&LiveRequest::Open { notes }).unwrap();
        socket.send(WsMessage::Text(text.into())).await.unwrap();
    }

    /// Two people in a shared project, each signed in once, with the server.
    async fn pair() -> Option<(AppState, String, String, String, String, String)> {
        let db = database().await?;
        let (state, addr) = server(db).await;
        let (sam, dana) = (new_user(&state.db).await, new_user(&state.db).await);
        let project = format!("p{}", Uuid::new_v4().simple());
        crate::sharing::create_project(&state.db, sam.id, CreateProjectRequest { id: project.clone(), name: "Launch".into() }).await.unwrap();
        let invite = crate::sharing::create_invite(&state.db, sam.id, &project, Role::Editor).await.unwrap();
        crate::sharing::accept_invite(&state.db, dana.id, &invite.code).await.unwrap();
        let (sam_token, _) = create_session(&state.db, sam.id, None).await.unwrap();
        let (dana_token, _) = create_session(&state.db, dana.id, None).await.unwrap();
        Some((state, addr, project, sam_token, dana_token, dana.username))
    }

    #[tokio::test]
    async fn a_push_nudges_the_others_but_not_the_one_who_pushed() {
        let Some((_state, addr, project, sam_token, dana_token, _)) = pair().await else { return };
        let mut sam = connect(&addr, &sam_token).await;
        let mut dana = connect(&addr, &dana_token).await;

        let change = Change {
            kind: "gantt_tasks".into(),
            id: "t1".into(),
            base_version: 0,
            made_at: chrono::Utc::now(),
            op: Op::Upsert { fields: serde_json::json!({ "title": "Design" }).as_object().unwrap().clone() },
        };
        let body = PushRequest { project_id: project.clone(), changes: vec![change] };
        let pushed = tokio::task::spawn_blocking({
            let addr = addr.clone();
            move || push_over_http(&addr, &sam_token, &body)
        })
        .await
        .unwrap();
        assert!(pushed.starts_with("HTTP/1.1 200"), "{pushed}");

        assert_eq!(next(&mut dana).await, Some(LiveMessage::Changed { project_id: project.clone() }));
        assert_eq!(next(&mut sam).await, None);
    }

    /// Sends a push the plain way, as the app does, so the route's nudge is tested too.
    fn push_over_http(addr: &str, token: &str, body: &PushRequest) -> String {
        use std::io::{Read, Write};
        let json = serde_json::to_string(body).unwrap();
        let mut stream = std::net::TcpStream::connect(addr).unwrap();
        write!(
            stream,
            "POST /api/sync/push HTTP/1.1\r\nHost: {addr}\r\nAuthorization: Bearer {token}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{json}",
            json.len()
        )
        .unwrap();
        let mut answer = String::new();
        stream.read_to_string(&mut answer).unwrap();
        answer
    }

    #[tokio::test]
    async fn who_has_a_note_open_is_told_and_untold() {
        let Some((_state, addr, project, sam_token, dana_token, dana_name)) = pair().await else { return };
        let mut sam = connect(&addr, &sam_token).await;
        let mut dana = connect(&addr, &dana_token).await;

        open(&mut dana, &project, &["n1"]).await;
        let told = LiveMessage::Presence {
            project_id: project.clone(),
            notes: vec![NoteViewers { note_id: "n1".into(), usernames: vec![dana_name.clone()] }],
        };
        assert_eq!(next(&mut sam).await, Some(told.clone()));
        let _ = next(&mut dana).await;

        // Someone connecting later hears it at once.
        let mut sam_laptop = connect(&addr, &sam_token).await;
        assert_eq!(next(&mut sam_laptop).await, Some(told));

        // Closing the app takes it away.
        dana.close(None).await.unwrap();
        assert_eq!(next(&mut sam).await, Some(LiveMessage::Presence { project_id: project.clone(), notes: vec![] }));
    }

    #[tokio::test]
    async fn notes_in_projects_youre_not_in_arent_told() {
        let Some((state, addr, project, sam_token, _dana_token, _)) = pair().await else { return };
        let outsider = new_user(&state.db).await;
        let (token, _) = create_session(&state.db, outsider.id, None).await.unwrap();
        let mut sam = connect(&addr, &sam_token).await;
        let mut stranger = connect(&addr, &token).await;
        // Saying a note in someone else's project is open says nothing to them.
        open(&mut stranger, &project, &["n1"]).await;
        assert_eq!(next(&mut sam).await, None);
        // Nor does it hear their changes.
        state.live.changed(&project, None);
        assert_eq!(next(&mut stranger).await, None);
        assert_eq!(next(&mut sam).await, Some(LiveMessage::Changed { project_id: project }));
    }

    #[tokio::test]
    async fn without_signing_in_there_is_no_socket() {
        let Some(db) = database().await else { return };
        let (_state, addr) = server(db).await;
        let request = format!("ws://{addr}/api/live").into_client_request().unwrap();
        assert!(tokio_tungstenite::connect_async(request).await.is_err());
    }
}
