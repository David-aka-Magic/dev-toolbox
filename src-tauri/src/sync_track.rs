//! Groundwork for syncing (see docs/team-server-plan.md). A table that is tracked gets
//! three extra columns, kept up to date by SQLite itself, so the code that reads and
//! writes the table doesn't change:
//!
//! - `sync_version` goes up by one every time the row changes.
//! - `sync_updated_at` is when it last changed, in milliseconds since 1970.
//! - `sync_dirty` is 1 while the change hasn't been sent anywhere yet.
//!
//! A deleted row leaves a note in `sync_tombstones`, so other computers can learn it's
//! gone. Nothing reads these yet; syncing will.

use rusqlite::{Connection, Result};

/// The time now in milliseconds since 1970, in SQLite.
const NOW: &str = "CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER)";

/// Separates the parts of a key made of more than one column.
const KEY_JOIN: &str = " || char(31) || ";

/// Tracks `table`, whose rows are told apart by the `key` columns.
pub fn track(conn: &Connection, table: &str, key: &[&str]) -> Result<()> {
    track_columns(conn, table, key, &[])
}

/// Tracks `table` like [`track`], but only changes to `counted` columns count as
/// changes. Others, like where a sticky note sits on this screen, stay on this
/// computer and change the row without it needing to be sent. Empty counts them all.
pub fn track_columns(conn: &Connection, table: &str, key: &[&str], counted: &[&str]) -> Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS sync_tombstones (
            tbl        TEXT NOT NULL,
            row_key    TEXT NOT NULL,
            deleted_at INTEGER NOT NULL,
            PRIMARY KEY (tbl, row_key)
        );",
    )?;

    for (column, kind) in [
        ("sync_version", "INTEGER NOT NULL DEFAULT 0"),
        ("sync_updated_at", "INTEGER"),
        ("sync_dirty", "INTEGER NOT NULL DEFAULT 1"),
    ] {
        if conn.prepare(&format!("SELECT {column} FROM {table} LIMIT 0")).is_err() {
            conn.execute_batch(&format!("ALTER TABLE {table} ADD COLUMN {column} {kind};"))?;
        }
    }

    let key_of = |row: &str| key.iter().map(|c| format!("{row}.{c}")).collect::<Vec<_>>().join(KEY_JOIN);
    let (new_key, old_key) = (key_of("NEW"), key_of("OLD"));

    // Rows from before tracking count as changed, so they're sent the first time.
    conn.execute(&format!("UPDATE {table} SET sync_updated_at = {NOW} WHERE sync_updated_at IS NULL"), [])?;

    let any_counted = if counted.is_empty() {
        String::new()
    } else {
        let differs = counted.iter().map(|c| format!("NEW.{c} IS NOT OLD.{c}")).collect::<Vec<_>>().join(" OR ");
        format!("\n         AND ({differs})")
    };
    // Made again each time, in case what counts has changed since it was made.
    conn.execute_batch(&format!("DROP TRIGGER IF EXISTS {table}_sync_update;"))?;

    conn.execute_batch(&format!(
        "
        CREATE TRIGGER IF NOT EXISTS {table}_sync_insert AFTER INSERT ON {table}
        BEGIN
            UPDATE {table} SET sync_updated_at = {NOW}, sync_dirty = 1 WHERE rowid = NEW.rowid;
            DELETE FROM sync_tombstones WHERE tbl = '{table}' AND row_key = {new_key};
        END;

        -- Only changes made by the app count. When syncing sets these columns itself,
        -- the row is left as it is.
        CREATE TRIGGER {table}_sync_update AFTER UPDATE ON {table}
        WHEN NEW.sync_version IS OLD.sync_version
         AND NEW.sync_dirty IS OLD.sync_dirty
         AND NEW.sync_updated_at IS OLD.sync_updated_at{any_counted}
        BEGIN
            UPDATE {table}
               SET sync_version = OLD.sync_version + 1, sync_updated_at = {NOW}, sync_dirty = 1
             WHERE rowid = NEW.rowid;
        END;

        CREATE TRIGGER IF NOT EXISTS {table}_sync_delete AFTER DELETE ON {table}
        BEGIN
            INSERT OR REPLACE INTO sync_tombstones (tbl, row_key, deleted_at)
            VALUES ('{table}', {old_key}, {NOW});
        END;
        "
    ))?;
    forget_old_tombstones(conn).map(|_| ())
}

/// Deleted rows older than this are forgotten. A computer that hasn't synced for longer
/// than this gets everything again instead.
const KEEP_TOMBSTONES_MS: i64 = 90 * 24 * 60 * 60 * 1000;

/// Forgets deletions older than 90 days.
pub fn forget_old_tombstones(conn: &Connection) -> Result<usize> {
    conn.execute(
        &format!("DELETE FROM sync_tombstones WHERE deleted_at < {NOW} - ?1"),
        [KEEP_TOMBSTONES_MS],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(conn: &Connection, id: &str) -> (i64, Option<i64>, i64) {
        conn.query_row(
            "SELECT sync_version, sync_updated_at, sync_dirty FROM things WHERE id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap()
    }

    fn tombstones(conn: &Connection) -> Vec<String> {
        let mut stmt = conn.prepare("SELECT row_key FROM sync_tombstones ORDER BY row_key").unwrap();
        stmt.query_map([], |r| r.get(0)).unwrap().map(|r| r.unwrap()).collect()
    }

    #[test]
    fn keeps_track_of_changes() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "PRAGMA foreign_keys = ON;
             CREATE TABLE things (id TEXT PRIMARY KEY, name TEXT);
             CREATE TABLE parts (id TEXT PRIMARY KEY, thing TEXT REFERENCES things(id) ON DELETE CASCADE);
             INSERT INTO things (id, name) VALUES ('old', 'from before');",
        )
        .unwrap();
        track(&conn, "things", &["id"]).unwrap();
        track(&conn, "parts", &["id"]).unwrap();
        // Doing it again changes nothing.
        track(&conn, "things", &["id"]).unwrap();

        let (version, at, dirty) = row(&conn, "old");
        assert_eq!((version, dirty), (0, 1));
        assert!(at.unwrap() > 1_700_000_000_000);

        conn.execute("INSERT INTO things (id, name) VALUES ('a', 'one')", []).unwrap();
        assert_eq!(row(&conn, "a").0, 0);

        conn.execute("UPDATE things SET name = 'two' WHERE id = 'a'", []).unwrap();
        conn.execute("UPDATE things SET name = 'three' WHERE id = 'a'", []).unwrap();
        assert_eq!(row(&conn, "a").0, 2);

        // Syncing marks it as sent, which isn't a change of its own.
        conn.execute("UPDATE things SET sync_dirty = 0 WHERE id = 'a'", []).unwrap();
        assert_eq!(row(&conn, "a"), (2, row(&conn, "a").1, 0));
        conn.execute("UPDATE things SET name = 'four' WHERE id = 'a'", []).unwrap();
        assert_eq!((row(&conn, "a").0, row(&conn, "a").2), (3, 1));

        // Deleting leaves a note, and so does a row deleted along with it.
        conn.execute("INSERT INTO parts (id, thing) VALUES ('p', 'a')", []).unwrap();
        conn.execute("DELETE FROM things WHERE id = 'a'", []).unwrap();
        assert_eq!(tombstones(&conn), ["a", "p"]);

        // Putting it back takes the note away again.
        conn.execute("INSERT INTO things (id, name) VALUES ('a', 'back')", []).unwrap();
        assert_eq!(tombstones(&conn), ["p"]);

        assert_eq!(forget_old_tombstones(&conn).unwrap(), 0);
        conn.execute("UPDATE sync_tombstones SET deleted_at = 0", []).unwrap();
        assert_eq!(forget_old_tombstones(&conn).unwrap(), 1);
    }

    #[test]
    fn joins_keys_of_several_columns() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("CREATE TABLE pairs (kind TEXT, id TEXT, PRIMARY KEY (kind, id));").unwrap();
        track(&conn, "pairs", &["kind", "id"]).unwrap();
        conn.execute("INSERT INTO pairs (kind, id) VALUES ('snippet', '1')", []).unwrap();
        conn.execute("DELETE FROM pairs", []).unwrap();
        let keys: Vec<String> = {
            let mut stmt = conn.prepare("SELECT row_key FROM sync_tombstones").unwrap();
            stmt.query_map([], |r| r.get(0)).unwrap().map(|r| r.unwrap()).collect()
        };
        assert_eq!(keys, ["snippet\u{1f}1"]);
    }

    #[test]
    fn changes_to_columns_that_dont_count_leave_the_row_as_it_was() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("CREATE TABLE things (id TEXT PRIMARY KEY, name TEXT, x REAL);").unwrap();
        // Tracked once counting everything, as an older version did.
        track(&conn, "things", &["id"]).unwrap();
        track_columns(&conn, "things", &["id"], &["name"]).unwrap();
        conn.execute("INSERT INTO things (id, name, x) VALUES ('a', 'first', 0)", []).unwrap();
        conn.execute("UPDATE things SET sync_dirty = 0", []).unwrap();

        conn.execute("UPDATE things SET x = 10 WHERE id = 'a'", []).unwrap();
        assert_eq!((row(&conn, "a").0, row(&conn, "a").2), (0, 0));
        conn.execute("UPDATE things SET name = 'second', x = 20 WHERE id = 'a'", []).unwrap();
        assert_eq!((row(&conn, "a").0, row(&conn, "a").2), (1, 1));
    }
}
