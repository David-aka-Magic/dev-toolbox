use rusqlite::{Connection, Result};
use std::path::Path;
use std::sync::Mutex;

/// Managed state wrapping the SQLite connection behind a Mutex.
pub struct PlannerDb(pub Mutex<Connection>);

/// Open (or create) the SQLite database at `path` and run all CREATE TABLE
/// migrations. Returns the ready-to-use connection.
pub fn initialize(path: &Path) -> Result<Connection> {
    let conn = Connection::open(path)?;

    conn.execute_batch(
        "
        PRAGMA journal_mode = WAL;
        PRAGMA foreign_keys = ON;

        CREATE TABLE IF NOT EXISTS events (
            id               TEXT PRIMARY KEY,
            title            TEXT NOT NULL,
            description      TEXT,
            start_time       TEXT NOT NULL,
            end_time         TEXT NOT NULL,
            all_day          INTEGER DEFAULT 0,
            color            TEXT DEFAULT '#3b82f6',
            recurrence_rule  TEXT,
            created_at       TEXT,
            updated_at       TEXT
        );

        CREATE INDEX IF NOT EXISTS idx_events_start ON events(start_time);

        CREATE TABLE IF NOT EXISTS task_lists (
            id         TEXT PRIMARY KEY,
            name       TEXT NOT NULL,
            color      TEXT DEFAULT '#3b82f6',
            sort_order INTEGER DEFAULT 0
        );

        CREATE TABLE IF NOT EXISTS tasks (
            id           TEXT PRIMARY KEY,
            title        TEXT NOT NULL,
            description  TEXT,
            due_date     TEXT,
            due_time     TEXT,
            priority     INTEGER DEFAULT 0,
            completed    INTEGER DEFAULT 0,
            completed_at TEXT,
            list_id      TEXT,
            sort_order   INTEGER DEFAULT 0,
            created_at   TEXT,
            updated_at   TEXT
        );

        CREATE INDEX IF NOT EXISTS idx_tasks_list ON tasks(list_id);
        CREATE INDEX IF NOT EXISTS idx_tasks_due  ON tasks(due_date);

        CREATE TABLE IF NOT EXISTS time_blocks (
            id         TEXT PRIMARY KEY,
            title      TEXT NOT NULL,
            start_time TEXT NOT NULL,
            end_time   TEXT NOT NULL,
            color      TEXT DEFAULT '#8b5cf6',
            event_id   TEXT,
            task_id    TEXT,
            created_at TEXT
        );

        CREATE INDEX IF NOT EXISTS idx_time_blocks_start ON time_blocks(start_time);
        ",
    )?;

    for table in ["events", "task_lists", "tasks", "time_blocks"] {
        crate::sync_track::track(&conn, table, &["id"])?;
    }
    crate::time_tracker::create_schema(&conn)?;

    Ok(conn)
}

#[cfg(test)]
mod tests {
    //! Two computers' planner.db syncing through sync_store's pretend server,
    //! as team_sync does it for the account's personal space.

    use super::*;
    use crate::sync_store::tests::Server;
    use crate::sync_store::{absorb, bind, collect, cursor, pending, settle, PERSONAL, PLANNER_TABLES};

    fn planner() -> Connection {
        initialize(Path::new(":memory:")).unwrap()
    }

    fn sync(conn: &Connection, server: &mut Server) {
        bind(conn, PLANNER_TABLES, "http://server:8787 me").unwrap();
        let (changes, sent) = collect(conn, PLANNER_TABLES, PERSONAL).unwrap();
        server.pusher = Some("me".into());
        let results = server.push(&changes);
        settle(conn, PLANNER_TABLES, PERSONAL, &sent, &results).unwrap();
        let (items, next) = server.pull(cursor(conn, PERSONAL).unwrap());
        absorb(conn, PLANNER_TABLES, PERSONAL, &items, next).unwrap();
    }

    fn titles(conn: &Connection, table: &str) -> Vec<String> {
        conn.prepare(&format!("SELECT title FROM {table} ORDER BY title"))
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<_>>()
            .unwrap()
    }

    #[test]
    fn the_planner_made_before_syncing_reaches_the_other_computer() {
        let mut server = Server::default();
        let (desk, laptop) = (planner(), planner());
        desk.execute_batch(
            "INSERT INTO events (id, title, start_time, end_time, recurrence_rule) VALUES ('e1', 'Standup', '2026-12-17T09:00', '2026-12-17T09:15', 'FREQ=DAILY');
             INSERT INTO task_lists (id, name) VALUES ('l1', 'Work');
             INSERT INTO tasks (id, title, list_id, due_date) VALUES ('t1', 'Write the docs', 'l1', '2026-12-18');
             INSERT INTO time_blocks (id, title, start_time, end_time, task_id) VALUES ('b1', 'Docs', '2026-12-17T10:00', '2026-12-17T11:00', 't1');",
        )
        .unwrap();
        sync(&desk, &mut server);
        sync(&laptop, &mut server);
        assert_eq!(titles(&laptop, "events"), ["Standup"]);
        assert_eq!(titles(&laptop, "tasks"), ["Write the docs"]);
        assert_eq!(titles(&laptop, "time_blocks"), ["Docs"]);
        let rule: String = laptop.query_row("SELECT recurrence_rule FROM events WHERE id = 'e1'", [], |r| r.get(0)).unwrap();
        assert_eq!(rule, "FREQ=DAILY");
        assert_eq!(pending(&desk, PLANNER_TABLES).unwrap(), 0);

        // Ticked on the laptop, ticked on the desk.
        laptop.execute("UPDATE tasks SET completed = 1, completed_at = '2026-12-17' WHERE id = 't1'", []).unwrap();
        sync(&laptop, &mut server);
        sync(&desk, &mut server);
        let done: i64 = desk.query_row("SELECT completed FROM tasks WHERE id = 't1'", [], |r| r.get(0)).unwrap();
        assert_eq!(done, 1);
    }

    #[test]
    fn deleting_a_list_on_one_computer_keeps_its_tasks_on_both() {
        let mut server = Server::default();
        let (desk, laptop) = (planner(), planner());
        desk.execute_batch(
            "INSERT INTO task_lists (id, name) VALUES ('l1', 'Work');
             INSERT INTO tasks (id, title, list_id) VALUES ('t1', 'Write the docs', 'l1');",
        )
        .unwrap();
        sync(&desk, &mut server);
        sync(&laptop, &mut server);
        // As the Planner deletes a list.
        laptop.execute_batch("UPDATE tasks SET list_id = NULL WHERE list_id = 'l1'; DELETE FROM task_lists WHERE id = 'l1';").unwrap();
        sync(&laptop, &mut server);
        sync(&desk, &mut server);
        let lists: i64 = desk.query_row("SELECT count(*) FROM task_lists", [], |r| r.get(0)).unwrap();
        assert_eq!(lists, 0);
        let list: Option<String> = desk.query_row("SELECT list_id FROM tasks WHERE id = 't1'", [], |r| r.get(0)).unwrap();
        assert_eq!(list, None);
    }
}
