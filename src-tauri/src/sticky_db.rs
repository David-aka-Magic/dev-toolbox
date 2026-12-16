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
    /// The stack the note is in on the board, if any: notes with the same one are piled up.
    pub stack: Option<String>,
    /// Its place in the stack, counting from the first note put in it.
    pub stack_pos: i64,
    /// True while its stack is laid out side by side; the notes stay tied together so
    /// the stack can be put back together.
    pub spread: bool,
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
    /// The stack to put the note in; an empty one takes it out of its stack.
    pub stack: Option<String>,
    pub stack_pos: Option<i64>,
    pub spread: Option<bool>,
}

const COLUMNS: &str =
    "id, text, color, x, y, size, rotation, z, popped_out, win_x, win_y, on_top, stack, stack_pos, spread";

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
        stack: row.get(12)?,
        stack_pos: row.get(13)?,
        spread: row.get(14)?,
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
            x          REAL NOT NULL DEFAULT (60 + abs(random()) % 400),
            y          REAL NOT NULL DEFAULT (60 + abs(random()) % 300),
            size       TEXT NOT NULL DEFAULT 'medium',
            rotation   REAL NOT NULL DEFAULT 0,
            z          INTEGER NOT NULL DEFAULT 0,
            popped_out INTEGER NOT NULL DEFAULT 0,
            win_x      INTEGER,
            win_y      INTEGER,
            on_top     INTEGER NOT NULL DEFAULT 1,
            stack      TEXT,
            stack_pos  INTEGER NOT NULL DEFAULT 0,
            spread     INTEGER NOT NULL DEFAULT 0
        );
        ",
    )?;

    // Notes from before stacks.
    if conn.prepare("SELECT stack FROM sticky_notes LIMIT 0").is_err() {
        conn.execute_batch(
            "
            ALTER TABLE sticky_notes ADD COLUMN stack TEXT;
            ALTER TABLE sticky_notes ADD COLUMN stack_pos INTEGER NOT NULL DEFAULT 0;
            ",
        )?;
    }
    if conn.prepare("SELECT spread FROM sticky_notes LIMIT 0").is_err() {
        conn.execute_batch("ALTER TABLE sticky_notes ADD COLUMN spread INTEGER NOT NULL DEFAULT 0;")?;
    }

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
    give_positions_defaults(conn)?;
    crate::sync_track::track_columns(conn, "sticky_notes", &["id"], SYNCED)
}

/// What syncs between your computers: what a note says and looks like, and the stacks.
/// Where it sits on this screen, and whether it floats in a window of its own, stays here.
pub const SYNCED: &[&str] = &["text", "color", "size", "rotation", "stack", "stack_pos"];

/// Notes from before syncing had no default position, so a note from another computer,
/// which comes without one, couldn't be added. SQLite can't change a column's default,
/// so the table is made again with them.
fn give_positions_defaults(conn: &Connection) -> Result<()> {
    let default: Option<String> =
        conn.query_row("SELECT dflt_value FROM pragma_table_info('sticky_notes') WHERE name = 'x'", [], |r| r.get(0))?;
    if default.is_some() {
        return Ok(());
    }
    let tracked = conn.prepare("SELECT sync_version FROM sticky_notes LIMIT 0").is_ok();
    let columns = format!(
        "id, text, color, x, y, size, rotation, z, popped_out, win_x, win_y, on_top, stack, stack_pos, spread{}",
        if tracked { ", sync_version, sync_updated_at, sync_dirty" } else { "" }
    );
    conn.execute_batch(&format!(
        "
        BEGIN;
        DROP TRIGGER IF EXISTS sticky_notes_sync_insert;
        DROP TRIGGER IF EXISTS sticky_notes_sync_update;
        DROP TRIGGER IF EXISTS sticky_notes_sync_delete;
        CREATE TABLE sticky_notes_new (
            id         TEXT PRIMARY KEY,
            text       TEXT NOT NULL DEFAULT '',
            color      TEXT NOT NULL,
            x          REAL NOT NULL DEFAULT (60 + abs(random()) % 400),
            y          REAL NOT NULL DEFAULT (60 + abs(random()) % 300),
            size       TEXT NOT NULL DEFAULT 'medium',
            rotation   REAL NOT NULL DEFAULT 0,
            z          INTEGER NOT NULL DEFAULT 0,
            popped_out INTEGER NOT NULL DEFAULT 0,
            win_x      INTEGER,
            win_y      INTEGER,
            on_top     INTEGER NOT NULL DEFAULT 1,
            stack      TEXT,
            stack_pos  INTEGER NOT NULL DEFAULT 0,
            spread     INTEGER NOT NULL DEFAULT 0,
            sync_version    INTEGER NOT NULL DEFAULT 0,
            sync_updated_at INTEGER,
            sync_dirty      INTEGER NOT NULL DEFAULT 1
        );
        INSERT INTO sticky_notes_new ({columns}) SELECT {columns} FROM sticky_notes;
        DROP TABLE sticky_notes;
        ALTER TABLE sticky_notes_new RENAME TO sticky_notes;
        COMMIT;
        "
    ))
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
            on_top = COALESCE(?8, on_top),
            stack  = CASE WHEN ?9 IS NULL THEN stack WHEN ?9 = '' THEN NULL ELSE ?9 END,
            stack_pos = COALESCE(?10, stack_pos),
            spread = COALESCE(?11, spread)
         WHERE id = ?1",
        params![
            id,
            patch.text,
            patch.color,
            patch.x,
            patch.y,
            patch.size,
            patch.z,
            patch.on_top,
            patch.stack,
            patch.stack_pos,
            patch.spread
        ],
    )?;
    Ok(())
}

/// The other notes floating in the same window as this one, in its stack, top first.
/// Notes taken out of the stack float on their own, so they have none.
pub fn floating_stack_mates(conn: &Connection, id: &str) -> Result<Vec<StickyNote>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {COLUMNS} FROM sticky_notes
         WHERE popped_out = 1 AND spread = 0 AND id <> ?1 AND stack IS NOT NULL
           AND stack = (SELECT stack FROM sticky_notes WHERE id = ?1 AND spread = 0)
         ORDER BY z DESC"
    ))?;
    let notes = stmt.query_map([id], row_to_note)?.collect();
    notes
}

/// Take a note off the board. A note on a stack takes the whole stack with it; a note
/// set aside from a stack goes alone, still tied to it so it can be stacked again.
pub fn set_popped_out(conn: &Connection, id: &str) -> Result<()> {
    conn.execute(
        "UPDATE sticky_notes SET popped_out = 1
         WHERE id = ?1
            OR (popped_out = 0 AND spread = 0 AND stack IS NOT NULL
                AND stack = (SELECT stack FROM sticky_notes WHERE id = ?1 AND spread = 0))",
        [id],
    )?;
    Ok(())
}

/// Sets a note aside from its stack, still tied to it so it can be stacked again.
pub fn set_aside(conn: &Connection, id: &str) -> Result<()> {
    conn.execute("UPDATE sticky_notes SET spread = 1 WHERE id = ?1 AND stack IS NOT NULL", [id])?;
    Ok(())
}

/// Puts a note's whole stack back together where the note is, on the board or floating,
/// in the order it was stacked with this note on top. Returns the other notes in it.
pub fn stack_again(conn: &Connection, id: &str) -> Result<Vec<StickyNote>> {
    let Some(note) = get(conn, id)? else { return Ok(Vec::new()) };
    let Some(stack) = note.stack.clone() else { return Ok(Vec::new()) };
    let mut others: Vec<StickyNote> =
        list(conn)?.into_iter().filter(|n| n.id != id && n.stack.as_deref() == Some(stack.as_str())).collect();
    others.sort_by_key(|n| n.stack_pos);
    for other in &others {
        conn.execute(
            "UPDATE sticky_notes SET popped_out = ?2, spread = 0, x = ?3, y = ?4, win_x = ?5, win_y = ?6 WHERE id = ?1",
            params![other.id, note.popped_out, note.x, note.y, note.win_x, note.win_y],
        )?;
        raise(conn, &other.id)?;
    }
    conn.execute("UPDATE sticky_notes SET spread = 0 WHERE id = ?1", [id])?;
    raise(conn, id)?;
    Ok(others)
}

/// A floating note leaves its stack, staying where it floats.
pub fn leave_stack(conn: &Connection, id: &str) -> Result<()> {
    conn.execute("UPDATE sticky_notes SET stack = NULL, spread = 0 WHERE id = ?1", [id])?;
    Ok(())
}

/// Puts a floating note on top of a floating stack.
pub fn join_floating_stack(conn: &Connection, id: &str, stack: &str, stack_pos: i64) -> Result<()> {
    conn.execute(
        "UPDATE sticky_notes SET popped_out = 1, stack = ?2, stack_pos = ?3, spread = 0,
            z = (SELECT COALESCE(MAX(z), 0) + 1 FROM sticky_notes)
         WHERE id = ?1",
        params![id, stack, stack_pos],
    )?;
    Ok(())
}

/// Where a floating note, and the rest of its stack, was left on screen.
pub fn set_window_position(conn: &Connection, id: &str, x: i32, y: i32) -> Result<()> {
    conn.execute(
        "UPDATE sticky_notes SET win_x = ?2, win_y = ?3
         WHERE id = ?1
            OR (popped_out = 1 AND spread = 0 AND stack IS NOT NULL
                AND stack = (SELECT stack FROM sticky_notes WHERE id = ?1 AND spread = 0))",
        params![id, x, y],
    )?;
    Ok(())
}

/// Put a note back on the board, on top of the others, with the rest of its stack if it
/// was floating in one. `position` is where it was dropped; without one it goes back
/// where it was.
pub fn set_on_board(conn: &Connection, id: &str, position: Option<(f64, f64)>) -> Result<()> {
    let Some(note) = get(conn, id)? else { return Ok(()) };
    let (x, y) = position.unwrap_or((note.x, note.y));
    // The stack lands in the order it was in, with what showed on top still on top.
    let mut going = floating_stack_mates(conn, id)?;
    going.push(note);
    going.sort_by_key(|n| n.z);
    let top: i64 = conn.query_row("SELECT COALESCE(MAX(z), 0) FROM sticky_notes", [], |r| r.get(0))?;
    for (i, n) in going.iter().enumerate() {
        conn.execute(
            "UPDATE sticky_notes SET popped_out = 0, x = ?2, y = ?3, z = ?4 WHERE id = ?1",
            params![n.id, x, y, top + 1 + i as i64],
        )?;
    }
    Ok(())
}

/// Bring a note to the top of everything, and so of its stack.
pub fn raise(conn: &Connection, id: &str) -> Result<()> {
    conn.execute(
        "UPDATE sticky_notes SET z = (SELECT COALESCE(MAX(z), 0) + 1 FROM sticky_notes) WHERE id = ?1",
        [id],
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
    fn notes_can_be_stacked_and_taken_out_again() {
        let conn = db_with_note();
        assert_eq!(get(&conn, "a").unwrap().unwrap().stack, None);

        let patch = StickyNotePatch { stack: Some("s".into()), stack_pos: Some(2), ..Default::default() };
        update(&conn, "a", &patch).unwrap();
        let note = get(&conn, "a").unwrap().unwrap();
        assert_eq!((note.stack.as_deref(), note.stack_pos), (Some("s"), 2));

        // Other changes leave the stack alone.
        update(&conn, "a", &StickyNotePatch { text: Some("x".into()), ..Default::default() }).unwrap();
        assert_eq!(get(&conn, "a").unwrap().unwrap().stack.as_deref(), Some("s"));

        update(&conn, "a", &StickyNotePatch { stack: Some(String::new()), ..Default::default() }).unwrap();
        assert_eq!(get(&conn, "a").unwrap().unwrap().stack, None);
    }

    #[test]
    fn a_note_taken_off_the_board_keeps_its_stack() {
        let conn = db_with_note();
        update(&conn, "a", &StickyNotePatch { stack: Some("s".into()), ..Default::default() }).unwrap();
        set_popped_out(&conn, "a").unwrap();
        assert_eq!(get(&conn, "a").unwrap().unwrap().stack.as_deref(), Some("s"));
    }

    #[test]
    fn notes_from_before_stacks_are_in_none() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE sticky_notes (
                id TEXT PRIMARY KEY, text TEXT NOT NULL DEFAULT '', color TEXT NOT NULL,
                x REAL NOT NULL, y REAL NOT NULL, size TEXT NOT NULL DEFAULT 'medium',
                rotation REAL NOT NULL DEFAULT 0, z INTEGER NOT NULL DEFAULT 0,
                popped_out INTEGER NOT NULL DEFAULT 0, win_x INTEGER, win_y INTEGER,
                on_top INTEGER NOT NULL DEFAULT 1
            );
            INSERT INTO sticky_notes (id, text, color, x, y) VALUES ('old', 'kept', '#fff', 1, 2);",
        )
        .unwrap();
        create_schema(&conn).unwrap();
        create_schema(&conn).unwrap();
        let note = get(&conn, "old").unwrap().unwrap();
        assert_eq!((note.text.as_str(), note.stack, note.stack_pos), ("kept", None, 0));
    }

    fn stack_of_three(conn: &Connection) {
        insert(conn, "b", "", "#fff", (10.0, 20.0), "medium", 0.0).unwrap();
        insert(conn, "c", "", "#fff", (10.0, 20.0), "medium", 0.0).unwrap();
        for (i, id) in ["a", "b", "c"].iter().enumerate() {
            let patch = StickyNotePatch { stack: Some("s".into()), stack_pos: Some(i as i64), ..Default::default() };
            update(conn, id, &patch).unwrap();
        }
    }

    #[test]
    fn a_stack_goes_off_the_board_and_back_together() {
        let conn = db_with_note();
        stack_of_three(&conn);
        insert(&conn, "other", "", "#fff", (0.0, 0.0), "medium", 0.0).unwrap();

        set_popped_out(&conn, "c").unwrap();
        let notes = list(&conn).unwrap();
        let floating: Vec<_> = notes.iter().filter(|n| n.popped_out).map(|n| n.id.as_str()).collect();
        assert_eq!(floating, ["a", "b", "c"]);
        assert!(notes.iter().all(|n| n.id == "other" || n.stack.as_deref() == Some("s")));
        assert_eq!(floating_stack_mates(&conn, "c").unwrap().iter().map(|n| n.id.as_str()).collect::<Vec<_>>(), ["b", "a"]);

        set_window_position(&conn, "c", 5, 6).unwrap();
        assert_eq!((get(&conn, "a").unwrap().unwrap().win_x, get(&conn, "a").unwrap().unwrap().win_y), (Some(5), Some(6)));

        set_on_board(&conn, "c", Some((70.0, 80.0))).unwrap();
        let notes = list(&conn).unwrap();
        assert!(notes.iter().all(|n| !n.popped_out));
        // Still in the same order, now above the note that stayed behind.
        assert_eq!(notes.iter().map(|n| n.id.as_str()).collect::<Vec<_>>(), ["other", "a", "b", "c"]);
        assert!(notes.iter().filter(|n| n.id != "other").all(|n| (n.x, n.y) == (70.0, 80.0)));
    }

    #[test]
    fn a_note_set_aside_from_a_stack_goes_alone_and_stays_tied_to_it() {
        let conn = db_with_note();
        stack_of_three(&conn);
        for id in ["a", "b", "c"] {
            update(&conn, id, &StickyNotePatch { spread: Some(true), ..Default::default() }).unwrap();
        }
        set_popped_out(&conn, "b").unwrap();
        let b = get(&conn, "b").unwrap().unwrap();
        assert!(b.popped_out && b.spread);
        assert_eq!(b.stack.as_deref(), Some("s"));
        let a = get(&conn, "a").unwrap().unwrap();
        assert!(!a.popped_out && a.spread);
    }

    #[test]
    fn a_note_taken_out_of_a_floating_stack_floats_alone_until_stacked_again() {
        let conn = db_with_note();
        stack_of_three(&conn);
        set_popped_out(&conn, "a").unwrap();
        set_aside(&conn, "b").unwrap();
        // b has a window of its own now, and the stack's window doesn't show it.
        assert!(floating_stack_mates(&conn, "b").unwrap().is_empty());
        assert_eq!(floating_stack_mates(&conn, "a").unwrap().iter().map(|n| n.id.as_str()).collect::<Vec<_>>(), ["c"]);
        set_window_position(&conn, "b", 9, 9).unwrap();
        assert_eq!(get(&conn, "a").unwrap().unwrap().win_x, None);

        let others = stack_again(&conn, "b").unwrap();
        assert_eq!(others.iter().map(|n| n.id.as_str()).collect::<Vec<_>>(), ["a", "c"]);
        let notes = list(&conn).unwrap();
        assert!(notes.iter().all(|n| n.popped_out && !n.spread && n.win_x == Some(9)));
        // In the order they were stacked, with the one it was done from on top.
        assert_eq!(notes.iter().map(|n| n.id.as_str()).collect::<Vec<_>>(), ["a", "c", "b"]);
    }

    #[test]
    fn stacking_again_on_the_board_brings_floating_notes_back() {
        let conn = db_with_note();
        stack_of_three(&conn);
        update(&conn, "c", &StickyNotePatch { x: Some(500.0), spread: Some(true), ..Default::default() }).unwrap();
        set_popped_out(&conn, "a").unwrap();
        stack_again(&conn, "c").unwrap();
        let notes = list(&conn).unwrap();
        assert!(notes.iter().all(|n| !n.popped_out && !n.spread && n.x == 500.0));
    }

    #[test]
    fn floating_notes_can_join_and_leave_a_stack() {
        let conn = db_with_note();
        insert(&conn, "b", "", "#fff", (0.0, 0.0), "medium", 0.0).unwrap();
        set_popped_out(&conn, "a").unwrap();
        update(&conn, "a", &StickyNotePatch { stack: Some("a".into()), ..Default::default() }).unwrap();
        join_floating_stack(&conn, "b", "a", 1).unwrap();
        let b = get(&conn, "b").unwrap().unwrap();
        assert!(b.popped_out);
        assert_eq!(b.stack.as_deref(), Some("a"));
        assert_eq!(floating_stack_mates(&conn, "a").unwrap().len(), 1);

        leave_stack(&conn, "b").unwrap();
        assert!(floating_stack_mates(&conn, "a").unwrap().is_empty());
        assert!(get(&conn, "b").unwrap().unwrap().popped_out);
    }

    #[test]
    fn a_deleted_note_is_gone() {
        let conn = db_with_note();
        delete(&conn, "a").unwrap();
        assert!(get(&conn, "a").unwrap().is_none());
    }

    fn dirty(conn: &Connection, id: &str) -> i64 {
        conn.query_row("SELECT sync_dirty FROM sticky_notes WHERE id = ?1", [id], |r| r.get(0)).unwrap()
    }

    #[test]
    fn moving_a_note_is_not_a_change_to_send_but_writing_on_it_is() {
        let conn = db_with_note();
        conn.execute("UPDATE sticky_notes SET sync_dirty = 0", []).unwrap();
        update(&conn, "a", &StickyNotePatch { x: Some(300.0), y: Some(40.0), z: Some(9), ..Default::default() }).unwrap();
        set_popped_out(&conn, "a").unwrap();
        set_window_position(&conn, "a", 100, 100).unwrap();
        assert_eq!(dirty(&conn, "a"), 0);
        update(&conn, "a", &StickyNotePatch { text: Some("hello".into()), ..Default::default() }).unwrap();
        assert_eq!(dirty(&conn, "a"), 1);
    }

    #[test]
    fn a_note_from_another_computer_gets_a_place_on_the_board() {
        let conn = db_with_note();
        conn.execute(
            "INSERT INTO sticky_notes (id, text, color, size, rotation, stack, stack_pos) VALUES ('b', 'hi', '#fff', 'small', 0, NULL, 0)",
            [],
        )
        .unwrap();
        let note = get(&conn, "b").unwrap().unwrap();
        assert!((60.0..460.0).contains(&note.x) && (60.0..360.0).contains(&note.y));
        assert!(!note.popped_out);
    }

    #[test]
    fn notes_from_before_syncing_are_kept_when_the_table_is_made_again() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE sticky_notes (
                id TEXT PRIMARY KEY, text TEXT NOT NULL DEFAULT '', color TEXT NOT NULL,
                x REAL NOT NULL, y REAL NOT NULL, size TEXT NOT NULL DEFAULT 'medium',
                rotation REAL NOT NULL DEFAULT 0, z INTEGER NOT NULL DEFAULT 0,
                popped_out INTEGER NOT NULL DEFAULT 0, win_x INTEGER, win_y INTEGER,
                on_top INTEGER NOT NULL DEFAULT 1, stack TEXT, stack_pos INTEGER NOT NULL DEFAULT 0,
                spread INTEGER NOT NULL DEFAULT 0);
             INSERT INTO sticky_notes (id, text, color, x, y, z, popped_out, win_x, win_y, stack, stack_pos)
             VALUES ('a', 'kept', '#fff', 12, 34, 5, 1, 70, 80, 's', 2);",
        )
        .unwrap();
        // Tracked once already, by the version before this one.
        crate::sync_track::track(&conn, "sticky_notes", &["id"]).unwrap();
        create_schema(&conn).unwrap();
        // And again, as the next start does.
        create_schema(&conn).unwrap();

        let note = get(&conn, "a").unwrap().unwrap();
        assert_eq!((note.text.as_str(), note.x, note.y, note.z), ("kept", 12.0, 34.0, 5));
        assert_eq!((note.popped_out, note.win_x, note.win_y), (true, Some(70), Some(80)));
        assert_eq!((note.stack.as_deref(), note.stack_pos), (Some("s"), 2));
        // Still tracked: never sent, and deleting it leaves a note behind.
        assert_eq!(dirty(&conn, "a"), 1);
        delete(&conn, "a").unwrap();
        let gone: i64 = conn.query_row("SELECT COUNT(*) FROM sync_tombstones WHERE tbl = 'sticky_notes'", [], |r| r.get(0)).unwrap();
        assert_eq!(gone, 1);
    }
}
