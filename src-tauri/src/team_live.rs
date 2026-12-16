//! The live connection to the team server: a WebSocket at `/api/live`
//! (server/src/live.rs) that stays open while signed in.
//!
//! The server says when a project has something new, and this wakes team_sync
//! to pull it at once, instead of waiting for the next pull. It also tells the
//! server which notes of shared Vault nodes are open here, and hears which ones
//! others have open, which it passes to the page as `vault-presence`.
//!
//! Nothing depends on it: when it's down, team_sync pulls every few seconds
//! while a shared note is open, as before, and this tries again with longer
//! waits, up to a minute.

use std::collections::{BTreeMap, HashMap};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use tauri::{AppHandle, Emitter, Manager};
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::Message;
use toolkit_sync::api::{LiveMessage, LiveRequest, NoteViewers, OpenNote};

use crate::project_db::ProjectDb;
use crate::team_server;
use crate::team_sync::TeamSync;
use crate::vault_sync;

type Socket = tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

/// How often an open connection checks that it's still the server and sign-in
/// in use, and what's open, in case a note's folder came in since.
const CHECK_EVERY: Duration = Duration::from_secs(10);
const RETRY_FIRST: Duration = Duration::from_secs(2);
const RETRY_MOST: Duration = Duration::from_secs(60);

/// Starts keeping the connection. It does nothing until there's a server and a sign-in.
pub fn start(app: AppHandle, sync: TeamSync) {
    tauri::async_runtime::spawn(run(app, sync));
}

/// `http://host:port` → `ws://host:port/api/live`.
fn live_address(url: &str) -> Option<String> {
    let rest = url.strip_prefix("http://").map(|r| ("ws://", r)).or_else(|| url.strip_prefix("https://").map(|r| ("wss://", r)))?;
    Some(format!("{}{}/api/live", rest.0, rest.1.trim_end_matches('/')))
}

async fn connect(url: &str, token: &str) -> Result<Socket, String> {
    let address = live_address(url).ok_or_else(|| format!("{url} isn't an http address"))?;
    let mut request = address.into_client_request().map_err(|e| e.to_string())?;
    let header = format!("Bearer {token}").parse().map_err(|_| "the sign-in can't go in a header".to_string())?;
    request.headers_mut().insert("authorization", header);
    let (socket, _) = tokio::time::timeout(Duration::from_secs(15), tokio_tungstenite::connect_async(request))
        .await
        .map_err(|_| "it took too long".to_string())?
        .map_err(|e| e.to_string())?;
    Ok(socket)
}

async fn run(app: AppHandle, sync: TeamSync) {
    let mut wait = RETRY_FIRST;
    loop {
        let signed_in = sync.url().and_then(|url| team_server::load(&url).map(|saved| (url, saved)));
        let Some((url, saved)) = signed_in else {
            tokio::time::sleep(Duration::from_secs(5)).await;
            continue;
        };
        match connect(&url, &saved.token).await {
            Ok(socket) => {
                log::info!("team live: connected to {url}");
                wait = RETRY_FIRST;
                sync.set_live(true);
                // Whatever changed while it was down comes now.
                sync.wake();
                serve(&app, &sync, &url, &saved.token, &saved.user.username, socket).await;
                sync.set_live(false);
                let _ = app.emit("vault-presence", HashMap::<String, Vec<String>>::new());
                log::info!("team live: disconnected from {url}");
            }
            // An older server without live updates says 404: syncing works without it.
            Err(e) => log::debug!("team live: can't connect to {url}: {e}"),
        }
        tokio::time::sleep(wait).await;
        wait = (wait * 2).min(RETRY_MOST);
    }
}

/// The open notes of shared nodes, as the server is told them.
fn open_here(app: &AppHandle, sync: &TeamSync) -> Vec<OpenNote> {
    let conn = app.state::<ProjectDb>().inner().0.lock().unwrap();
    vault_sync::shared_note_ids(&conn, &sync.open_notes())
        .unwrap_or_default()
        .into_iter()
        .map(|(project_id, note_id)| OpenNote { project_id, note_id })
        .collect()
}

/// Who else has each note open, by path in this computer's vault.
fn others_by_path(app: &AppHandle, presence: &HashMap<String, Vec<NoteViewers>>, me: &str) -> BTreeMap<String, Vec<String>> {
    let notes: Vec<&NoteViewers> = presence.values().flatten().collect();
    let ids: Vec<&str> = notes.iter().map(|n| n.note_id.as_str()).collect();
    let paths = {
        let conn = app.state::<ProjectDb>().inner().0.lock().unwrap();
        vault_sync::note_paths(&conn, &ids).unwrap_or_default()
    };
    let mut by_path: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for note in notes {
        let Some(path) = paths.get(&note.note_id) else { continue };
        let others: Vec<String> = note.usernames.iter().filter(|u| !u.eq_ignore_ascii_case(me)).cloned().collect();
        if !others.is_empty() {
            by_path.entry(path.clone()).or_default().extend(others);
        }
    }
    by_path
}

/// Keeps one connection until it closes, or the server or sign-in in use changes.
async fn serve(app: &AppHandle, sync: &TeamSync, url: &str, token: &str, me: &str, mut socket: Socket) {
    let mut presence: HashMap<String, Vec<NoteViewers>> = HashMap::new();
    let mut told_server: Option<Vec<OpenNote>> = None;
    let mut told_page: Option<BTreeMap<String, Vec<String>>> = None;
    let mut check = tokio::time::interval(CHECK_EVERY);
    check.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);

    loop {
        // Tell the server what's open here, when that changed.
        let open = open_here(app, sync);
        if told_server.as_ref() != Some(&open) {
            let text = serde_json::to_string(&LiveRequest::Open { notes: open.clone() }).expect("live requests serialize");
            if socket.send(Message::Text(text.into())).await.is_err() {
                return;
            }
            told_server = Some(open);
        }
        // Tell the page who else has what open, when that changed.
        let others = others_by_path(app, &presence, me);
        if told_page.as_ref() != Some(&others) {
            let _ = app.emit("vault-presence", &others);
            told_page = Some(others);
        }

        tokio::select! {
            incoming = socket.next() => match incoming {
                Some(Ok(Message::Text(text))) => match serde_json::from_str::<LiveMessage>(&text) {
                    Ok(LiveMessage::Changed { .. }) => sync.wake(),
                    Ok(LiveMessage::Presence { project_id, notes }) => {
                        presence.insert(project_id, notes);
                    }
                    Err(e) => log::debug!("team live: a message that isn't understood: {e}"),
                },
                Some(Ok(Message::Close(_))) | None | Some(Err(_)) => return,
                Some(Ok(_)) => {}
            },
            _ = sync.opened().notified() => {}
            _ = check.tick() => {
                let same = sync.url().as_deref() == Some(url) && team_server::load(url).is_some_and(|s| s.token == token);
                if !same {
                    let _ = socket.close(None).await;
                    return;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::team_sync::tests::sign_in;
    use toolkit_sync::api::{PushRequest, PushResponse};
    use toolkit_sync::{Change, Op};

    /// Against a real toolkit-server, as team_sync's tests are: skipped unless
    /// TEAM_SERVER_URL, TEAM_SERVER_USER and TEAM_SERVER_PASSWORD are set.
    #[tokio::test]
    async fn a_change_from_another_computer_comes_as_a_nudge() {
        let (Some((url, desk)), Some((_, laptop))) = (sign_in().await, sign_in().await) else {
            eprintln!("skipped: set TEAM_SERVER_URL, TEAM_SERVER_USER and TEAM_SERVER_PASSWORD");
            return;
        };
        let mut socket = connect(&url, &desk.token).await.expect("connecting");
        let change = Change {
            kind: "saved_commands".into(),
            id: format!("team_live-test-{}", uuid::Uuid::new_v4()),
            base_version: 0,
            made_at: chrono::Utc::now(),
            op: Op::Upsert { fields: serde_json::json!({ "command": "echo live" }).as_object().unwrap().clone() },
        };
        let project = laptop.user.personal_project_id.clone();
        let body = PushRequest { project_id: project.clone(), changes: vec![change.clone()] };
        let request = team_server::client().post(format!("{url}/api/sync/push")).bearer_auth(&laptop.token).json(&body);
        let _: PushResponse = team_server::send(request).await.expect("pushing");
        let heard = loop {
            match tokio::time::timeout(Duration::from_secs(3), socket.next()).await.expect("a nudge within 3 seconds") {
                Some(Ok(Message::Text(text))) => break serde_json::from_str::<LiveMessage>(&text).unwrap(),
                Some(Ok(_)) => continue,
                other => panic!("the socket closed: {other:?}"),
            }
        };
        assert_eq!(heard, LiveMessage::Changed { project_id: project.clone() });

        // Tidy up: the test command goes again.
        let gone = Change { base_version: 1, op: Op::Delete, made_at: chrono::Utc::now(), ..change };
        let body = PushRequest { project_id: project, changes: vec![gone] };
        let _ = team_server::send::<PushResponse>(team_server::client().post(format!("{url}/api/sync/push")).bearer_auth(&laptop.token).json(&body)).await;
        for token in [&desk.token, &laptop.token] {
            let _ = team_server::client().post(format!("{url}/api/auth/logout")).bearer_auth(token).send().await;
        }
    }

    #[test]
    fn the_live_address_follows_the_servers() {
        assert_eq!(live_address("http://my-pc:8787").as_deref(), Some("ws://my-pc:8787/api/live"));
        assert_eq!(live_address("https://team.example/").as_deref(), Some("wss://team.example/api/live"));
        assert_eq!(live_address("my-pc:8787"), None);
    }
}
