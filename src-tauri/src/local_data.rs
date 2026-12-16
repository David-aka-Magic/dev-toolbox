//! `toolkit.db`: the lists the tools save, like saved commands, snippets and API
//! collections. They used to be kept in the web page's storage, which is easy to lose
//! and can't be synced or backed up.
//!
//! Each list is a kind, and each thing in it is a row with its id, its place in the list
//! and the thing itself as JSON. The tools decide what goes in it.
//!
//! Saved commands can be shared with a project on a team server, and a shared command
//! runs on everyone's own computer. So the app asks before running one whose text
//! someone else wrote or changed: `command_ok` keeps, for each command, the text
//! that's been written or approved on this computer. A command that syncs only with
//! your own personal space never asks, as only you can change those.

use rusqlite::{params, Connection, OptionalExtension, Result};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::Mutex;
use tauri::State;

pub struct LocalData(pub Mutex<Connection>);

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Item {
    pub id: String,
    pub data: serde_json::Value,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Placed {
    pub id: String,
    pub position: i64,
    pub data: serde_json::Value,
}

pub fn initialize(path: &Path) -> Result<Connection> {
    let conn = Connection::open(path)?;
    create_tables(&conn)?;
    Ok(conn)
}

pub(crate) fn create_tables(conn: &Connection) -> Result<()> {
    let checks_new: bool =
        !conn.query_row("SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'command_ok')", [], |r| r.get(0))?;
    conn.execute_batch(
        "
        PRAGMA journal_mode = WAL;

        CREATE TABLE IF NOT EXISTS items (
            kind     TEXT NOT NULL,
            id       TEXT NOT NULL,
            position INTEGER NOT NULL DEFAULT 0,
            data     TEXT NOT NULL,
            PRIMARY KEY (kind, id)
        );

        -- Things this database remembers about itself, like which lists were moved in.
        CREATE TABLE IF NOT EXISTS meta (
            key   TEXT PRIMARY KEY,
            value TEXT NOT NULL
        );

        -- The text of each saved command that's been written or approved here.
        CREATE TABLE IF NOT EXISTS command_ok (
            id      TEXT PRIMARY KEY,
            command TEXT NOT NULL
        );
        ",
    )?;
    if checks_new {
        // Commands from before sharing them was possible are all your own.
        conn.execute(
            "INSERT OR IGNORE INTO command_ok (id, command)
             SELECT id, json_extract(data, '$.command') FROM items WHERE kind = 'command' AND json_extract(data, '$.command') IS NOT NULL",
            [],
        )?;
    }
    crate::sync_track::track(conn, "items", &["kind", "id"])
}

/// The text of a saved command, as it is here.
fn command_text(conn: &Connection, id: &str) -> Result<Option<String>> {
    conn.query_row("SELECT json_extract(data, '$.command') FROM items WHERE kind = 'command' AND id = ?1", [id], |r| r.get(0))
        .optional()
        .map(Option::flatten)
}

fn approve(conn: &Connection, id: &str, command: &str) -> Result<()> {
    conn.execute(
        "INSERT INTO command_ok (id, command) VALUES (?1, ?2) ON CONFLICT (id) DO UPDATE SET command = excluded.command",
        params![id, command],
    )?;
    Ok(())
}

/// Approves what a saved command says now, as when it's shared from this computer.
pub(crate) fn approve_current(conn: &Connection, id: &str) -> Result<()> {
    if let Some(text) = command_text(conn, id)? {
        approve(conn, id, &text)?;
    }
    Ok(())
}

/// A saved command to ask about before running it.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Unchecked {
    /// What it says now, which is what runs if it's approved.
    pub command: String,
    /// The shared project it's in.
    pub project_id: String,
    /// Who changed it last on the server, if it knows. It can be yourself, on
    /// another computer, or after a teammate's change was merged into yours.
    pub changed_by: Option<String>,
}

/// Whether a saved command needs asking about before it runs: it's in a shared
/// project, and what it says isn't what was written or approved here.
pub fn unchecked(conn: &Connection, id: &str) -> Result<Option<Unchecked>> {
    let Some(text) = command_text(conn, id)? else { return Ok(None) };
    let approved: Option<String> = conn.query_row("SELECT command FROM command_ok WHERE id = ?1", [id], |r| r.get(0)).optional()?;
    if approved.as_deref() == Some(text.as_str()) {
        return Ok(None);
    }
    let syncs: bool = conn.query_row("SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'sync_space')", [], |r| r.get(0))?;
    if !syncs {
        return Ok(None);
    }
    let space = crate::sync_store::space_of(conn, id)?;
    if space == crate::sync_store::PERSONAL {
        return Ok(None);
    }
    let changed_by: Option<String> = conn
        .query_row(
            "SELECT changed_by FROM sync_shadow WHERE space = ?1 AND tbl = 'saved_commands' AND row_key = ?2",
            params![space, id],
            |r| r.get(0),
        )
        .optional()?
        .flatten();
    Ok(Some(Unchecked { command: text, project_id: space, changed_by }))
}

pub fn list(conn: &Connection, kind: &str) -> Result<Vec<Item>> {
    let mut stmt = conn.prepare("SELECT id, data FROM items WHERE kind = ?1 ORDER BY position, rowid")?;
    let rows = stmt.query_map([kind], |r| {
        let data: String = r.get(1)?;
        Ok(Item { id: r.get(0)?, data: serde_json::from_str(&data).unwrap_or(serde_json::Value::Null) })
    })?;
    rows.collect()
}

/// Saves what changed in one go: either all of it is saved or none of it is.
pub fn write(conn: &mut Connection, kind: &str, put: &[Placed], remove: &[String]) -> Result<()> {
    let tx = conn.transaction()?;
    if kind == "command" {
        // A command whose text is written here, new or changed, is approved: you wrote it.
        // One that's only moved or renamed keeps what it had.
        for item in put {
            let Some(text) = item.data.get("command").and_then(|c| c.as_str()) else { continue };
            if command_text(&tx, &item.id)?.as_deref() != Some(text) {
                approve(&tx, &item.id, text)?;
            }
        }
        for id in remove {
            tx.execute("DELETE FROM command_ok WHERE id = ?1", [id])?;
        }
    }
    {
        // A thing that's saved again unchanged isn't counted as a change.
        let mut upsert = tx.prepare(
            "INSERT INTO items (kind, id, position, data) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (kind, id) DO UPDATE SET position = excluded.position, data = excluded.data
             WHERE position IS NOT excluded.position OR data IS NOT excluded.data",
        )?;
        for item in put {
            upsert.execute(params![kind, item.id, item.position, item.data.to_string()])?;
        }
        let mut delete = tx.prepare("DELETE FROM items WHERE kind = ?1 AND id = ?2")?;
        for id in remove {
            delete.execute(params![kind, id])?;
        }
    }
    tx.commit()
}

/// Moves a list in from the web page's storage the first time only, so that a list
/// that was emptied on purpose doesn't come back. Says whether it moved it.
pub fn import_once(conn: &mut Connection, kind: &str, items: &[Item]) -> Result<bool> {
    let flag = format!("imported:{kind}");
    let tx = conn.transaction()?;
    let done = tx.query_row("SELECT 1 FROM meta WHERE key = ?1", [&flag], |_| Ok(())).optional()?.is_some();
    if done {
        return Ok(false);
    }
    {
        // Something already saved here wins over the old copy.
        let mut insert = tx.prepare("INSERT OR IGNORE INTO items (kind, id, position, data) VALUES (?1, ?2, ?3, ?4)")?;
        for (position, item) in items.iter().enumerate() {
            insert.execute(params![kind, item.id, position as i64, item.data.to_string()])?;
        }
    }
    tx.execute("INSERT INTO meta (key, value) VALUES (?1, '1')", [&flag])?;
    tx.commit()?;
    Ok(true)
}

fn with_db<T>(db: &State<LocalData>, f: impl FnOnce(&mut Connection) -> Result<T>) -> Result<T, String> {
    let mut conn = db.0.lock().map_err(|_| "The saved data is busy after an error. Restart the app.".to_string())?;
    f(&mut conn).map_err(|e| format!("Could not use the saved data: {e}"))
}

#[tauri::command]
pub fn data_list(db: State<LocalData>, kind: String) -> Result<Vec<Item>, String> {
    with_db(&db, |c| list(c, &kind))
}

#[tauri::command]
pub fn data_write(db: State<LocalData>, kind: String, put: Vec<Placed>, remove: Vec<String>) -> Result<(), String> {
    with_db(&db, |c| write(c, &kind, &put, &remove))
}

/// What to ask before running a saved command, or nothing when it can just run.
#[tauri::command]
pub fn saved_command_check(db: State<LocalData>, id: String) -> Result<Option<Unchecked>, String> {
    with_db(&db, |c| unchecked(c, &id))
}

/// Approves a saved command's text, after asking about it. It's the text that was
/// shown, so a change that came in meanwhile is asked about again.
#[tauri::command]
pub fn saved_command_approve(db: State<LocalData>, id: String, command: String) -> Result<(), String> {
    with_db(&db, |c| approve(c, &id, &command))
}

#[tauri::command]
pub fn data_import_once(db: State<LocalData>, kind: String, items: Vec<Item>) -> Result<bool, String> {
    with_db(&db, |c| import_once(c, &kind, &items))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn db() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        create_tables(&conn).unwrap();
        conn
    }

    fn placed(id: &str, position: i64, data: serde_json::Value) -> Placed {
        Placed { id: id.into(), position, data }
    }

    fn ids(conn: &Connection, kind: &str) -> Vec<String> {
        list(conn, kind).unwrap().into_iter().map(|i| i.id).collect()
    }

    fn version(conn: &Connection, id: &str) -> i64 {
        conn.query_row("SELECT sync_version FROM items WHERE id = ?1", [id], |r| r.get(0)).unwrap()
    }

    #[test]
    fn saves_lists_in_order() {
        let mut conn = db();
        write(&mut conn, "snippet", &[placed("b", 1, json!({"t": "B"})), placed("a", 0, json!({"t": "A"}))], &[]).unwrap();
        write(&mut conn, "command", &[placed("c", 0, json!("other kind"))], &[]).unwrap();
        assert_eq!(ids(&conn, "snippet"), ["a", "b"]);
        assert_eq!(list(&conn, "snippet").unwrap()[0].data, json!({"t": "A"}));

        // Moved and changed.
        write(&mut conn, "snippet", &[placed("a", 1, json!({"t": "A2"})), placed("b", 0, json!({"t": "B"}))], &[]).unwrap();
        assert_eq!(ids(&conn, "snippet"), ["b", "a"]);
        assert_eq!(version(&conn, "a"), 1);

        // Saved again just the same: not a change.
        write(&mut conn, "snippet", &[placed("b", 0, json!({"t": "B"}))], &[]).unwrap();
        assert_eq!(version(&conn, "b"), 1);

        write(&mut conn, "snippet", &[], &["a".into()]).unwrap();
        assert_eq!(ids(&conn, "snippet"), ["b"]);
        assert_eq!(ids(&conn, "command"), ["c"]);
    }

    #[test]
    fn moves_old_lists_in_once() {
        let mut conn = db();
        let old = [Item { id: "x".into(), data: json!(1) }, Item { id: "y".into(), data: json!(2) }];
        assert!(import_once(&mut conn, "snippet", &old).unwrap());
        assert_eq!(ids(&conn, "snippet"), ["x", "y"]);

        // Emptied later, it stays empty.
        write(&mut conn, "snippet", &[], &["x".into(), "y".into()]).unwrap();
        assert!(!import_once(&mut conn, "snippet", &old).unwrap());
        assert!(ids(&conn, "snippet").is_empty());
    }
}
