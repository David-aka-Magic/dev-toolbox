use rusqlite::{params, Connection, OptionalExtension, Result};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::Mutex;

/// Managed state wrapping the sticky notes SQLite connection behind a Mutex.
pub struct StickyDb(pub Mutex<Connection>);

#[derive(Debug, Clone, Serialize)]
pub struct StickyNote {
    pub id: String,
    pub text: String,
    pub color: String,
    /// Position on the board, in CSS pixels.
    pub x: f64,
    pub y: f64,
    /// "small", "medium" or "large".
    pub size: String,
    /// What that size comes to, in CSS pixels, on the board and as a window.
    pub width: f64,
    pub height: f64,
    pub rotation: f64,
    pub z: i64,
    /// True while the note is off the board, in its own window.
    pub popped_out: bool,
    /// Where the floating window was last left, in physical screen pixels.
    pub win_x: Option<i32>,
    pub win_y: Option<i32>,
    pub on_top: bool,
}

/// The fields of a note that can change; anything left out stays as it is.
#[derive(Debug, Default, Deserialize)]
pub struct StickyNotePatch {
    pub text: Option<String>,
    pub color: Option<String>,
    pub x: Option<f64>,
    pub y: Option<f64>,
    pub size: Option<String>,
    pub z: Option<i64>,
    pub on_top: Option<bool>,
}

const COLUMNS: &str =
    "id, text, color, x, y, size, rotation, z, popped_out, win_x, win_y, on_top";

/// The width and height of a note size, or None if there is no such size.
/// src/lib/stores/stickyNoteStore.ts has the same numbers for placing new notes.
pub fn dimensions(size: &str) -> Option<(f64, f64)> {
    match size {
        "small" => Some((220.0, 200.0)),
        "medium" => Some((280.0, 260.0)),
        "large" => Some((380.0, 360.0)),
        _ => None,
    }
}

const DEFAULT_DIMENSIONS: (f64, f64) = (280.0, 260.0);

fn row_to_note(row: &rusqlite::Row) -> Result<StickyNote> {
    let size: String = row.get(5)?;
    let (width, height) = dimensions(&size).unwrap_or(DEFAULT_DIMENSIONS);
    Ok(StickyNote {
        id: row.get(0)?,
        text: row.get(1)?,
        color: row.get(2)?,
        x: row.get(3)?,
        y: row.get(4)?,
        size,
        width,
        height,
        rotation: row.get(6)?,
        z: row.get(7)?,
        popped_out: row.get(8)?,
        win_x: row.get(9)?,
        win_y: row.get(10)?,
        on_top: row.get(11)?,
    })
}

/// Open (or create) `sticky_notes.db` at `path`.
pub fn initialize(path: &Path) -> Result<Connection> {
    let conn = Connection::open(path)?;
    create_schema(&conn)?;
    Ok(conn)
}

fn create_schema(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "
        PRAGMA journal_mode = WAL;

        CREATE TABLE IF NOT EXISTS sticky_notes (
            id         TEXT PRIMARY KEY,
            text       TEXT NOT NULL DEFAULT '',
            color      TEXT NOT NULL,
            x          REAL NOT NULL,
            y          REAL NOT NULL,
            size       TEXT NOT NULL DEFAULT 'medium',
            rotation   REAL NOT NULL DEFAULT 0,
            z          INTEGER NOT NULL DEFAULT 0,
            popped_out INTEGER NOT NULL DEFAULT 0,
            win_x      INTEGER,
            win_y      INTEGER,
            on_top     INTEGER NOT NULL DEFAULT 1
        );
        ",
    )?;

    // Notes used to have a free width and height instead of a size.
    if conn.prepare("SELECT width FROM sticky_notes LIMIT 0").is_ok() {
        conn.execute_batch(
            "
            ALTER TABLE sticky_notes ADD COLUMN size TEXT NOT NULL DEFAULT 'medium';
            ALTER TABLE sticky_notes DROP COLUMN width;
            ALTER TABLE sticky_notes DROP COLUMN height;
            ",
        )?;
    }
    Ok(())
}

pub fn list(conn: &Connection) -> Result<Vec<StickyNote>> {
    let mut stmt = conn.prepare(&format!("SELECT {COLUMNS} FROM sticky_notes ORDER BY z"))?;
    let notes = stmt.query_map([], row_to_note)?.collect();
    notes
}

pub fn get(conn: &Connection, id: &str) -> Result<Option<StickyNote>> {
    conn.query_row(
        &format!("SELECT {COLUMNS} FROM sticky_notes WHERE id = ?1"),
        [id],
        row_to_note,
    )
    .optional()
}

/// Add a note on top of all the others.
pub fn insert(
    conn: &Connection,
    id: &str,
    text: &str,
    color: &str,
    (x, y): (f64, f64),
    size: &str,
    rotation: f64,
) -> Result<()> {
    conn.execute(
        "INSERT INTO sticky_notes (id, text, color, x, y, size, rotation, z)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7,
                 (SELECT COALESCE(MAX(z), 0) + 1 FROM sticky_notes))",
        params![id, text, color, x, y, size, rotation],
    )?;
    Ok(())
}

pub fn update(conn: &Connection, id: &str, patch: &StickyNotePatch) -> Result<()> {
    conn.execute(
        "UPDATE sticky_notes SET
            text   = COALESCE(?2, text),
            color  = COALESCE(?3, color),
            x      = COALESCE(?4, x),
            y      = COALESCE(?5, y),
            size   = COALESCE(?6, size),
            z      = COALESCE(?7, z),
            on_top = COALESCE(?8, on_top)
         WHERE id = ?1",
        params![
            id,
            patch.text,
            patch.color,
            patch.x,
            patch.y,
            patch.size,
            patch.z,
            patch.on_top
        ],
    )?;
    Ok(())
}

pub fn set_popped_out(conn: &Connection, id: &str) -> Result<()> {
    conn.execute("UPDATE sticky_notes SET popped_out = 1 WHERE id = ?1", [id])?;
    Ok(())
}

pub fn set_window_position(conn: &Connection, id: &str, x: i32, y: i32) -> Result<()> {
    conn.execute(
        "UPDATE sticky_notes SET win_x = ?2, win_y = ?3 WHERE id = ?1",
        params![id, x, y],
    )?;
    Ok(())
}

/// Put a note back on the board, on top of the others. `position` is where it
/// was dropped; without one it goes back where it was.
pub fn set_on_board(conn: &Connection, id: &str, position: Option<(f64, f64)>) -> Result<()> {
    let (x, y) = position.unzip();
    conn.execute(
        "UPDATE sticky_notes SET
            popped_out = 0,
            x = COALESCE(?2, x),
            y = COALESCE(?3, y),
            z = (SELECT COALESCE(MAX(z), 0) + 1 FROM sticky_notes)
         WHERE id = ?1",
        params![id, x, y],
    )?;
    Ok(())
}

pub fn delete(conn: &Connection, id: &str) -> Result<()> {
    conn.execute("DELETE FROM sticky_notes WHERE id = ?1", [id])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db_with_note() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        create_schema(&conn).unwrap();
        insert(&conn, "a", "", "#fff", (10.0, 20.0), "medium", 1.5).unwrap();
        conn
    }

    #[test]
    fn a_new_note_starts_on_the_board_and_on_top_of_the_others() {
        let conn = db_with_note();
        insert(&conn, "b", "written", "#000", (0.0, 0.0), "large", 0.0).unwrap();

        let notes = list(&conn).unwrap();
        assert_eq!(notes.iter().map(|n| n.id.as_str()).collect::<Vec<_>>(), ["a", "b"]);
        assert!(!notes[0].popped_out);
        assert!(notes[0].on_top);
        assert_eq!(notes[1].text, "written");
    }

    #[test]
    fn an_update_keeps_the_fields_it_does_not_mention() {
        let conn = db_with_note();
        let patch = StickyNotePatch { text: Some("hello".into()), ..Default::default() };
        update(&conn, "a", &patch).unwrap();

        let note = get(&conn, "a").unwrap().unwrap();
        assert_eq!(note.text, "hello");
        assert_eq!(note.color, "#fff");
        assert_eq!((note.x, note.y), (10.0, 20.0));
    }

    #[test]
    fn returning_to_the_board_keeps_the_old_spot_unless_dropped_somewhere() {
        let conn = db_with_note();
        set_popped_out(&conn, "a").unwrap();
        assert!(get(&conn, "a").unwrap().unwrap().popped_out);

        set_on_board(&conn, "a", None).unwrap();
        let note = get(&conn, "a").unwrap().unwrap();
        assert!(!note.popped_out);
        assert_eq!((note.x, note.y), (10.0, 20.0));

        set_popped_out(&conn, "a").unwrap();
        set_on_board(&conn, "a", Some((50.0, 60.0))).unwrap();
        let note = get(&conn, "a").unwrap().unwrap();
        assert_eq!((note.x, note.y), (50.0, 60.0));
    }

    #[test]
    fn a_note_takes_its_measurements_from_its_size() {
        let conn = db_with_note();
        let patch = StickyNotePatch { size: Some("small".into()), ..Default::default() };
        update(&conn, "a", &patch).unwrap();

        let note = get(&conn, "a").unwrap().unwrap();
        assert_eq!((note.width, note.height), dimensions("small").unwrap());
    }

    #[test]
    fn notes_from_before_sizes_become_medium_and_keep_their_text() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE sticky_notes (
                id TEXT PRIMARY KEY, text TEXT NOT NULL DEFAULT '', color TEXT NOT NULL,
                x REAL NOT NULL, y REAL NOT NULL, width REAL NOT NULL, height REAL NOT NULL,
                rotation REAL NOT NULL DEFAULT 0, z INTEGER NOT NULL DEFAULT 0,
                popped_out INTEGER NOT NULL DEFAULT 0, win_x INTEGER, win_y INTEGER,
                on_top INTEGER NOT NULL DEFAULT 1
            );
            INSERT INTO sticky_notes (id, text, color, x, y, width, height)
            VALUES ('old', 'kept', '#fff', 1, 2, 300, 300);",
        )
        .unwrap();

        // Twice: opening an already updated database must change nothing.
        create_schema(&conn).unwrap();
        create_schema(&conn).unwrap();

        let note = get(&conn, "old").unwrap().unwrap();
        assert_eq!((note.text.as_str(), note.size.as_str()), ("kept", "medium"));
    }

    #[test]
    fn a_deleted_note_is_gone() {
        let conn = db_with_note();
        delete(&conn, "a").unwrap();
        assert!(get(&conn, "a").unwrap().is_none());
    }
}
