//! Each synced row's history on the team server, and putting it back as it was.
//! The server works out what the row looked like after each change
//! (toolkit-sync's `history`); putting a version back is an edit made here like
//! any other (`sync_store::put_back`), which the next sync sends. See
//! docs/team-server-plan.md, Phase 3.

use std::sync::Mutex;

use rusqlite::Connection;
use serde::Serialize;
use tauri::{AppHandle, Emitter, State};
use toolkit_sync::api::{HistoryQuery, HistoryResponse};
use toolkit_sync::{Fields, HistoryEntry};

use crate::sync_store::{self, Table, PERSONAL};
use crate::team_server;
use crate::team_sync::{self, TeamSync};

/// A row's history, for the page.
#[derive(Serialize)]
pub struct ItemHistory {
    /// Newest first.
    entries: Vec<HistoryEntry>,
    /// There are older changes than these.
    more: bool,
    /// The shared project the row is in, or `None` for the personal space.
    space: Option<String>,
}

/// The database that keeps a kind of row, its tables, and the event that tells
/// the page it changed.
fn find<'a>(app: &'a AppHandle, kind: &str) -> Result<(&'a Mutex<Connection>, &'static Table, &'static str), String> {
    team_sync::databases(app)
        .into_iter()
        .find_map(|(db, tables, event)| sync_store::table_of(tables, kind).map(|table| (db, table, event)))
        .ok_or_else(|| format!("\"{kind}\" rows don't sync, so they have no history."))
}

/// A row's changes on the team server, newest first, with what it looked like
/// after each. History starts when the row reached the space it's in now: a
/// project's history starts when it was shared.
#[tauri::command]
pub async fn team_item_history(app: AppHandle, sync: State<'_, TeamSync>, kind: String, id: String) -> Result<ItemHistory, String> {
    let (url, saved) = sync.signed_in()?;
    let space = {
        let (db, table, _) = find(&app, &kind)?;
        let conn = db.lock().unwrap();
        sync_store::space_for(&conn, table, &id).map_err(|e| e.to_string())?
    };
    let project_id = if space == PERSONAL { saved.user.personal_project_id.clone() } else { space.clone() };
    let address = format!("{url}/api/sync/history");
    let query = HistoryQuery { project_id, kind, id };
    let request = team_server::client().get(address).query(&query).bearer_auth(&saved.token);
    let answer: HistoryResponse = team_server::send(request).await.map_err(|e| e.explain(&url))?;
    Ok(ItemHistory { entries: answer.entries, more: answer.more, space: (space != PERSONAL).then_some(space) })
}

/// Puts a row back as it was after one of its changes. It syncs as an edit.
#[tauri::command]
pub fn team_put_back(app: AppHandle, sync: State<'_, TeamSync>, kind: String, id: String, fields: Fields) -> Result<(), String> {
    let (db, table, event) = find(&app, &kind)?;
    {
        let conn = db.lock().unwrap();
        let space = sync_store::space_for(&conn, table, &id).map_err(|e| e.to_string())?;
        if space != PERSONAL && team_sync::viewer_in(&app, &space) {
            return Err("You can only look at this project, so you can't put things back in it.".into());
        }
        sync_store::put_back(&conn, table, &space, &id, &fields)?;
    }
    if event == "saved-data-changed" {
        let _ = app.emit(event, ["command"]);
    } else {
        let _ = app.emit(event, ());
    }
    sync.wake();
    Ok(())
}
