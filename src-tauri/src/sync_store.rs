//! The local side of syncing: what's in SQLite. Turns the rows that changed here
//! into changes for the server, and writes in what the server answers or sends.
//! The network side is team_sync.rs; the conflict rules are toolkit-sync's.
//!
//! Rows sync with a *space*: a project on the server. Most go to the account's
//! hidden personal space, called `PERSONAL` here; a shared project's rows go to
//! that project instead. A row's space comes from its root, the row its `root`
//! column names (a link's project, a task's chart): roots listed in `sync_space`
//! belong to that shared project, and the rest to the personal space.
//!
//! Each synced database gets these tables of its own:
//! - `sync_shadow`: each row as the server last confirmed it in each space, with
//!   the server's version of it and who changed it last. Comparing a row with it
//!   gives the fields to send, and its version is what the change is based on.
//! - `sync_meta`: which server and account the shadows belong to, and how far
//!   this computer has pulled in each space (the highest `seq` seen).
//! - `sync_space`: which roots belong to which shared project.
//! - `sync_moved`: rows moved into another space, whose deletion the space they
//!   left still needs to hear about.
//! - `sync_held`: rows from the server that couldn't be saved here, like one
//!   missing a column this version needs. The rest of the sync goes on without
//!   them, and they're tried again with each pull until one goes in or the
//!   server sends a newer copy.
//!
//! Rows are written from the server so that sync_track's triggers don't count it
//! as a change made here: an UPDATE that changes one of the sync columns itself is
//! left alone, and an INSERT is followed by one that marks the row as sent.

use std::collections::HashMap;

use chrono::{DateTime, Utc};
use rusqlite::types::Value as SqlValue;
use rusqlite::{params, params_from_iter, Connection, OptionalExtension, Result};
use serde_json::Value;
use toolkit_sync::api::{PushResult, SyncedItem};
use toolkit_sync::{changed_fields, Change, Fields, Op};

/// A table that syncs. Its rows are told apart by an `id` column, and, in a
/// table that holds more than one list, by the `scope` column too.
pub struct Table {
    /// What the server calls this kind of row.
    pub kind: &'static str,
    pub name: &'static str,
    /// For a table holding more than one list, like toolkit.db's `items`: the
    /// column that says which list, and the list that syncs, as `(column, value)`.
    /// Only that list's rows sync, and the column itself isn't sent.
    pub scope: Option<(&'static str, &'static str)>,
    /// The columns that sync, apart from `id`.
    pub columns: &'static [&'static str],
    /// Columns that hold JSON as text. They're sent as JSON, so the server
    /// keeps them readable and a different key order isn't a change.
    pub json: &'static [&'static str],
    /// Columns that must name an existing row, of another table or this one, as
    /// `(column, table)`. A row whose parent isn't here is left out; an empty
    /// column names no parent.
    pub parents: &'static [(&'static str, &'static str)],
    /// Columns that are unique together. A row from the server replaces a row
    /// made here with the same values in them, as both mean the same thing.
    pub unique: &'static [&'static str],
    /// The column naming the row's root, which says which space it syncs with:
    /// `id` for a root itself, like a project, or its parent's id column, like a
    /// link's `project_id`. `None` for rows that only ever sync with the personal space.
    pub root: Option<&'static str>,
    /// Columns of text that two computers may edit at once, like a note's
    /// content. When one edit loses a conflict on the server, the two are merged
    /// line by line instead, and only lines both changed differently make a
    /// conflict: then the server's text stays and the other is kept in
    /// `sync_conflicts`, for the table's owner to save somewhere (vault_sync
    /// saves it as a note of its own).
    pub text: &'static [&'static str],
}

/// The account's own hidden space on the server, as sync_store calls it.
/// team_sync swaps it for the real project ID (`personal-<user id>`).
pub const PERSONAL: &str = "";

/// The tables of projects.db, parents first.
/// Whether `tables` is the list with `kind` in it, such as PLANNER_TABLES for
/// "time_entries". Compared by what's in it, as a const's address can differ between uses.
pub fn has_kind(tables: &[Table], kind: &str) -> bool {
    tables.iter().any(|t| t.kind == kind)
}

pub const PROJECT_TABLES: &[Table] = &[
    Table {
        kind: "projects",
        name: "projects",
        scope: None,
        columns: &["name", "created"],
        json: &[],
        parents: &[],
        unique: &[],
        root: Some("id"),
        text: &[],
    },
    Table {
        kind: "project_links",
        name: "project_links",
        scope: None,
        columns: &["project_id", "kind", "target", "label", "main", "position"],
        json: &[],
        parents: &[("project_id", "projects")],
        unique: &["project_id", "kind", "target"],
        root: Some("project_id"),
        text: &[],
    },
    // The notes in Vault folders linked to a project, mirrored from the files by
    // vault_sync. `path` is relative to the linked folder.
    Table {
        kind: "vault_notes",
        name: "vault_notes",
        scope: None,
        columns: &["project_id", "link_id", "path", "content"],
        json: &[],
        parents: &[("project_id", "projects"), ("link_id", "project_links")],
        unique: &[],
        root: Some("project_id"),
        text: &["content"],
    },
];

/// What syncs of toolkit.db: the saved commands beside the terminal, and the
/// snippets. Each is its own root, like a Gantt chart: linked to a shared
/// project, it joins it. The rest of toolkit.db's lists stay on the computer.
pub const TOOLKIT_TABLES: &[Table] = &[
    Table {
        kind: "saved_commands",
        name: "items",
        scope: Some(("kind", "command")),
        columns: &["position", "data"],
        json: &["data"],
        parents: &[],
        unique: &[],
        root: Some("id"),
        text: &[],
    },
    Table {
        kind: "snippets",
        name: "items",
        scope: Some(("kind", "snippet")),
        columns: &["position", "data"],
        json: &["data"],
        parents: &[],
        unique: &[],
        root: Some("id"),
        text: &[],
    },
];

/// The tables of gantt.db, parents first.
pub const GANTT_TABLES: &[Table] = &[
    Table {
        kind: "gantt_projects",
        name: "gantt_projects",
        scope: None,
        columns: &["name", "description", "start_date", "color_scheme", "zoom_level", "created_at", "updated_at"],
        json: &[],
        parents: &[],
        unique: &[],
        root: Some("id"),
        text: &[],
    },
    Table {
        kind: "gantt_tasks",
        name: "gantt_tasks",
        scope: None,
        columns: &[
            "project_id",
            "title",
            "start_date",
            "end_date",
            "progress",
            "color",
            "group_name",
            "sort_order",
            "collapsed",
            "parent_task_id",
            "assigned_to",
            "notes",
            "created_at",
            "updated_at",
        ],
        json: &[],
        parents: &[("project_id", "gantt_projects"), ("parent_task_id", "gantt_tasks")],
        unique: &[],
        root: Some("project_id"),
        text: &[],
    },
    Table {
        kind: "gantt_dependencies",
        name: "gantt_dependencies",
        scope: None,
        columns: &["project_id", "from_task_id", "to_task_id", "dependency_type"],
        json: &[],
        parents: &[("project_id", "gantt_projects"), ("from_task_id", "gantt_tasks"), ("to_task_id", "gantt_tasks")],
        unique: &["from_task_id", "to_task_id"],
        root: Some("project_id"),
        text: &[],
    },
    Table {
        kind: "gantt_milestones",
        name: "gantt_milestones",
        scope: None,
        columns: &["project_id", "title", "date", "color", "sort_order", "created_at", "updated_at"],
        json: &[],
        parents: &[("project_id", "gantt_projects")],
        unique: &[],
        root: Some("project_id"),
        text: &[],
    },
];

/// The tables of planner.db. They sync between the account's own computers,
/// apart from time entries for a shared project, which sync with it. None names another row as a parent: a task's list, or a time
/// block's event or task, can be gone, and the Planner shows it without.
pub const PLANNER_TABLES: &[Table] = &[
    Table {
        kind: "planner_events",
        name: "events",
        scope: None,
        columns: &["title", "description", "start_time", "end_time", "all_day", "color", "recurrence_rule", "created_at", "updated_at"],
        json: &[],
        parents: &[],
        unique: &[],
        root: None,
        text: &[],
    },
    Table {
        kind: "planner_task_lists",
        name: "task_lists",
        scope: None,
        columns: &["name", "color", "sort_order"],
        json: &[],
        parents: &[],
        unique: &[],
        root: None,
        text: &[],
    },
    Table {
        kind: "planner_tasks",
        name: "tasks",
        scope: None,
        columns: &[
            "title",
            "description",
            "due_date",
            "due_time",
            "priority",
            "completed",
            "completed_at",
            "list_id",
            "sort_order",
            "created_at",
            "updated_at",
        ],
        json: &[],
        parents: &[],
        unique: &[],
        root: None,
        text: &[],
    },
    Table {
        kind: "planner_time_blocks",
        name: "time_blocks",
        scope: None,
        columns: &["title", "start_time", "end_time", "color", "event_id", "task_id", "created_at"],
        json: &[],
        parents: &[],
        unique: &[],
        root: None,
        text: &[],
    },
    // The Time Tracker's entries. One for a shared project goes to that project,
    // for its members to see; the rest sync between your own computers. The
    // project is in projects.db, so it isn't a parent here.
    Table {
        kind: "time_entries",
        name: "time_entries",
        scope: None,
        columns: &["description", "project_id", "project_name", "started_at", "ended_at", "focus_minutes", "by_user"],
        json: &[],
        parents: &[],
        unique: &[],
        root: Some("project_id"),
        text: &[],
    },
];

/// Sticky notes, in sticky_notes.db: personal, between your own computers. Where a
/// note sits on the board or on screen stays on each computer (see sticky_db::SYNCED).
pub const STICKY_TABLES: &[Table] = &[Table {
    kind: "sticky_notes",
    name: "sticky_notes",
    scope: None,
    columns: crate::sticky_db::SYNCED,
    json: &[],
    parents: &[],
    unique: &[],
    root: None,
    text: &[],
}];

/// Separates the parts of a key in `sync_tombstones`, as sync_track joins them.
const KEY_JOIN: char = '\u{1f}';

impl Table {
    /// The condition that picks this table's rows: all of them, or one list's.
    /// The scope is a constant of this file, never something typed in.
    fn scope_sql(&self) -> String {
        match self.scope {
            Some((column, value)) => format!("{column} = '{value}'"),
            None => "1".into(),
        }
    }

    /// The condition that picks one row, by `?1`.
    fn row_sql(&self) -> String {
        format!("id = ?1 AND {}", self.scope_sql())
    }

    /// How sync_track names a row in `sync_tombstones`.
    fn tombstone_key(&self, id: &str) -> String {
        match self.scope {
            Some((_, value)) => format!("{value}{KEY_JOIN}{id}"),
            None => id.to_string(),
        }
    }

    /// The row a tombstone is about, if it's one of this table's.
    fn id_of<'a>(&self, key: &'a str) -> Option<&'a str> {
        match self.scope {
            Some((_, value)) => key.strip_prefix(value)?.strip_prefix(KEY_JOIN),
            None => Some(key),
        }
    }

    fn forget_tombstone(&self, conn: &Connection, id: &str) -> Result<()> {
        conn.execute("DELETE FROM sync_tombstones WHERE tbl = ?1 AND row_key = ?2", params![self.name, self.tombstone_key(id)])?;
        Ok(())
    }

    /// The tombstones of this table's rows, as `(id, deleted_at)`.
    fn tombstones(&self, conn: &Connection) -> Result<Vec<(String, i64)>> {
        let all: Vec<(String, i64)> = conn
            .prepare("SELECT row_key, deleted_at FROM sync_tombstones WHERE tbl = ?1")?
            .query_map([self.name], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<_>>()?;
        Ok(all.into_iter().filter_map(|(key, at)| self.id_of(&key).map(|id| (id.to_string(), at))).collect())
    }

    fn is_json(&self, column: &str) -> bool {
        self.json.contains(&column)
    }

    /// The condition that picks the rows syncing with the space bound to `?{n}`.
    fn space_sql(&self, n: usize) -> String {
        match self.root {
            None => format!("?{n} = ''"),
            Some(column) => format!("COALESCE((SELECT space FROM sync_space WHERE root = {}.{column}), '') = ?{n}", self.name),
        }
    }

    /// The root of a row that's here, or None when it isn't here or names no root.
    fn root_of(&self, conn: &Connection, id: &str) -> Result<Option<String>> {
        Ok(self.root_value(conn, id)?.flatten())
    }

    /// Whether a row is here (the outer Option) and the root it names, if any. A
    /// time entry for no project names none, and syncs with the personal space.
    fn root_value(&self, conn: &Connection, id: &str) -> Result<Option<Option<String>>> {
        let Some(column) = self.root else { return Ok(None) };
        conn.query_row(&format!("SELECT {column} FROM {} WHERE {}", self.name, self.row_sql()), [id], |r| r.get(0)).optional()
    }

    /// The root a row from the server names.
    fn root_in(&self, item: &SyncedItem) -> Option<String> {
        match self.root? {
            "id" => Some(item.id.clone()),
            column => item.fields.get(column)?.as_str().map(String::from),
        }
    }
}

pub fn prepare(conn: &Connection) -> Result<()> {
    // Shadows from before spaces all belong to the personal space.
    let old: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'sync_shadow')
            AND NOT EXISTS (SELECT 1 FROM pragma_table_info('sync_shadow') WHERE name = 'space')",
        [],
        |r| r.get(0),
    )?;
    let tx = conn.unchecked_transaction()?;
    if old {
        tx.execute_batch("ALTER TABLE sync_shadow RENAME TO sync_shadow_old")?;
    }
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS sync_shadow (
            space   TEXT NOT NULL DEFAULT '',
            tbl     TEXT NOT NULL,
            row_key TEXT NOT NULL,
            version INTEGER NOT NULL,
            fields  TEXT NOT NULL,
            deleted INTEGER NOT NULL DEFAULT 0,
            changed_by TEXT,
            PRIMARY KEY (space, tbl, row_key)
        );
        CREATE TABLE IF NOT EXISTS sync_meta (
            key   TEXT PRIMARY KEY,
            value TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS sync_space (
            root  TEXT PRIMARY KEY,
            space TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS sync_moved (
            space    TEXT NOT NULL,
            tbl      TEXT NOT NULL,
            row_key  TEXT NOT NULL,
            moved_at INTEGER NOT NULL,
            PRIMARY KEY (space, tbl, row_key)
        );
        CREATE TABLE IF NOT EXISTS sync_conflicts (
            tbl     TEXT NOT NULL,
            row_key TEXT NOT NULL,
            column  TEXT NOT NULL,
            value   TEXT NOT NULL,
            -- Who wrote the text that lost: 1 for this computer, 0 for someone else.
            mine    INTEGER NOT NULL,
            at      INTEGER NOT NULL
        );
        CREATE TABLE IF NOT EXISTS sync_held (
            space   TEXT NOT NULL,
            tbl     TEXT NOT NULL,
            row_key TEXT NOT NULL,
            item    TEXT NOT NULL,
            problem TEXT NOT NULL,
            PRIMARY KEY (space, tbl, row_key)
        );",
    )?;
    if old {
        tx.execute_batch(
            "INSERT INTO sync_shadow (space, tbl, row_key, version, fields, deleted)
                 SELECT '', tbl, row_key, version, fields, deleted FROM sync_shadow_old;
             DROP TABLE sync_shadow_old;",
        )?;
    }
    let knows_who: bool =
        tx.query_row("SELECT EXISTS (SELECT 1 FROM pragma_table_info('sync_shadow') WHERE name = 'changed_by')", [], |r| r.get(0))?;
    if !knows_who {
        tx.execute_batch("ALTER TABLE sync_shadow ADD COLUMN changed_by TEXT")?;
    }
    tx.commit()
}

// ---------- Which server ----------

fn meta(conn: &Connection, key: &str) -> Result<Option<String>> {
    conn.query_row("SELECT value FROM sync_meta WHERE key = ?1", [key], |r| r.get(0)).optional()
}

fn set_meta(conn: &Connection, key: &str, value: &str) -> Result<()> {
    conn.execute(
        "INSERT INTO sync_meta (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![key, value],
    )?;
    Ok(())
}

/// Ties this database's sync state to one server and account. When it was tied
/// to another, or to none, everything is sent again as new, and everything is
/// pulled from the start. Gives back whether that happened.
pub fn bind(conn: &Connection, tables: &[Table], account: &str) -> Result<bool> {
    prepare(conn)?;
    if meta(conn, "account")?.as_deref() == Some(account) {
        return Ok(false);
    }
    let tx = conn.unchecked_transaction()?;
    // Shared projects belong to the old account: with the new one, everything
    // starts in its personal space.
    tx.execute_batch(
        "DELETE FROM sync_shadow; DELETE FROM sync_space; DELETE FROM sync_moved; DELETE FROM sync_held;
         DELETE FROM sync_meta WHERE key LIKE 'cursor%';",
    )?;
    for table in tables {
        // Changing sync_dirty itself is left alone by the triggers.
        tx.execute(&format!("UPDATE {} SET sync_dirty = 1 WHERE sync_dirty = 0 AND {}", table.name, table.scope_sql()), [])?;
        for (id, _) in table.tombstones(&tx)? {
            table.forget_tombstone(&tx, &id)?;
        }
    }
    set_meta(&tx, "cursor", "0")?;
    set_meta(&tx, "account", account)?;
    tx.commit()?;
    Ok(true)
}

fn cursor_key(space: &str) -> String {
    if space == PERSONAL {
        "cursor".into()
    } else {
        format!("cursor:{space}")
    }
}

/// The highest `seq` pulled so far from a space.
pub fn cursor(conn: &Connection, space: &str) -> Result<i64> {
    Ok(meta(conn, &cursor_key(space))?.and_then(|v| v.parse().ok()).unwrap_or(0))
}

/// How many rows and deletions haven't been sent yet.
pub fn pending(conn: &Connection, tables: &[Table]) -> Result<i64> {
    let mut count = 0;
    for table in tables {
        count += conn.query_row(
            &format!("SELECT COUNT(*) FROM {} WHERE sync_dirty = 1 AND {}", table.name, table.scope_sql()),
            [],
            |r| r.get::<_, i64>(0),
        )?;
        count += table.tombstones(conn)?.len() as i64;
        count += conn.query_row("SELECT COUNT(*) FROM sync_moved WHERE tbl = ?1", [table.kind], |r| r.get::<_, i64>(0))?;
    }
    Ok(count)
}

// ---------- Spaces ----------

/// The space a root's rows sync with.
pub fn space_of(conn: &Connection, root: &str) -> Result<String> {
    Ok(conn
        .query_row("SELECT space FROM sync_space WHERE root = ?1", [root], |r| r.get(0))
        .optional()?
        .unwrap_or_else(|| PERSONAL.into()))
}

/// The shared projects that rows here sync with.
pub fn spaces(conn: &Connection) -> Result<Vec<String>> {
    conn.prepare("SELECT DISTINCT space FROM sync_space ORDER BY space")?.query_map([], |r| r.get(0))?.collect()
}

/// Notes that a root's rows sync with a shared project that already has them,
/// or will send them: they aren't sent from here. For a project that's shared
/// from another computer. A root already in a shared project stays there.
pub fn assign(conn: &Connection, tables: &[Table], root: &str, space: &str) -> Result<()> {
    if space_of(conn, root)? != PERSONAL {
        return Ok(());
    }
    let tx = conn.unchecked_transaction()?;
    claim(&tx, tables, root, space)?;
    tx.commit()
}

/// Takes a root that's in the personal space here into a shared project,
/// because the server has it there. Copies of its rows that this computer sent
/// to the personal space are deleted there, as when a project is shared from
/// here, or they'd stay behind for good, as after moving to another server and
/// syncing before joining the project again. The rows aren't sent again: the
/// shared project has them.
fn claim(conn: &Connection, tables: &[Table], root: &str, space: &str) -> Result<()> {
    for table in tables {
        let Some(column) = table.root else { continue };
        let ids: Vec<String> = conn
            .prepare(&format!("SELECT id FROM {} WHERE {column} = ?1 AND {}", table.name, table.scope_sql()))?
            .query_map([root], |r| r.get(0))?
            .collect::<Result<_>>()?;
        for id in &ids {
            if shadow(conn, table, PERSONAL, id)?.is_some_and(|s| !s.deleted) {
                conn.execute(
                    "INSERT OR REPLACE INTO sync_moved (space, tbl, row_key, moved_at) VALUES (?1, ?2, ?3, ?4)",
                    params![PERSONAL, table.kind, id, now_ms()],
                )?;
            }
        }
    }
    conn.execute("INSERT OR REPLACE INTO sync_space (root, space) VALUES (?1, ?2)", params![root, space])?;
    Ok(())
}

/// Moves a root and the rows under it to another space, as when a project is
/// shared on this computer: they're sent to the new space as new, and deleted
/// from the one they were in.
pub fn move_root(conn: &Connection, tables: &[Table], root: &str, space: &str) -> Result<()> {
    let old = space_of(conn, root)?;
    if old == space {
        return Ok(());
    }
    let tx = conn.unchecked_transaction()?;
    for table in tables {
        let Some(column) = table.root else { continue };
        let ids: Vec<String> = tx
            .prepare(&format!("SELECT id FROM {} WHERE {column} = ?1 AND {}", table.name, table.scope_sql()))?
            .query_map([root], |r| r.get(0))?
            .collect::<Result<_>>()?;
        for id in &ids {
            if shadow(&tx, table, &old, id)?.is_some_and(|s| !s.deleted) {
                tx.execute(
                    "INSERT OR REPLACE INTO sync_moved (space, tbl, row_key, moved_at) VALUES (?1, ?2, ?3, ?4)",
                    params![old, table.kind, id, now_ms()],
                )?;
            }
            // Moved back before the move away was sent: nothing to delete there now.
            tx.execute("DELETE FROM sync_moved WHERE space = ?1 AND tbl = ?2 AND row_key = ?3", params![space, table.kind, id])?;
        }
        // Changing sync_dirty itself is left alone by the triggers.
        tx.execute(&format!("UPDATE {} SET sync_dirty = 1 WHERE {column} = ?1 AND {}", table.name, table.scope_sql()), [root])?;
    }
    if space == PERSONAL {
        tx.execute("DELETE FROM sync_space WHERE root = ?1", [root])?;
    } else {
        tx.execute("INSERT OR REPLACE INTO sync_space (root, space) VALUES (?1, ?2)", params![root, space])?;
    }
    tx.commit()
}

/// Moves a project that was just shared on the server to sync with it there:
/// the project and its links in projects.db, the Gantt charts linked to it in
/// gantt.db and the saved commands and snippets linked to it in toolkit.db. The project's
/// ID is the shared project's.
pub fn share_project(projects: &Connection, gantt: &Connection, toolkit: &Connection, project_id: &str) -> Result<()> {
    prepare(projects)?;
    move_root(projects, PROJECT_TABLES, project_id, project_id)?;
    let linked = |kind: &str| -> Result<Vec<String>> {
        projects
            .prepare("SELECT target FROM project_links WHERE project_id = ?1 AND kind = ?2")?
            .query_map([project_id, kind], |r| r.get(0))?
            .collect()
    };
    for chart in linked("gantt")? {
        share_chart(gantt, &chart, project_id)?;
    }
    for command in linked("command")? {
        share_command(toolkit, &command, project_id)?;
    }
    for snippet in linked("snippet")? {
        share_snippet(toolkit, &snippet, project_id)?;
    }
    Ok(())
}

/// Moves a snippet into a shared project, when it's here and still in the
/// personal space, as for a saved command. A snippet is only text to copy, so
/// there's nothing to approve.
pub fn share_snippet(toolkit: &Connection, snippet: &str, space: &str) -> Result<()> {
    prepare(toolkit)?;
    let here: bool =
        toolkit.query_row("SELECT EXISTS (SELECT 1 FROM items WHERE kind = 'snippet' AND id = ?1)", [snippet], |r| r.get(0))?;
    if here && space_of(toolkit, snippet)? == PERSONAL {
        move_root(toolkit, TOOLKIT_TABLES, snippet, space)?;
    }
    Ok(())
}

/// Moves a saved command into a shared project, when it's here and still in
/// the personal space, as for a Gantt chart. Sharing it from here counts as
/// approving what it says: see local_data's check before running.
pub fn share_command(toolkit: &Connection, command: &str, space: &str) -> Result<()> {
    prepare(toolkit)?;
    let here: bool =
        toolkit.query_row("SELECT EXISTS (SELECT 1 FROM items WHERE kind = 'command' AND id = ?1)", [command], |r| r.get(0))?;
    if here && space_of(toolkit, command)? == PERSONAL {
        crate::local_data::approve_current(toolkit, command)?;
        move_root(toolkit, TOOLKIT_TABLES, command, space)?;
    }
    Ok(())
}

/// Moves a Gantt chart into a shared project, when it's here and still in the
/// personal space. A chart already in a shared project stays in that one, also
/// after it's unlinked.
pub fn share_chart(gantt: &Connection, chart: &str, space: &str) -> Result<()> {
    prepare(gantt)?;
    let here: bool = gantt.query_row("SELECT EXISTS (SELECT 1 FROM gantt_projects WHERE id = ?1)", [chart], |r| r.get(0))?;
    if here && space_of(gantt, chart)? == PERSONAL {
        move_root(gantt, GANTT_TABLES, chart, space)?;
    }
    Ok(())
}

/// Moves the time entries for a project that was just shared on the server into it,
/// everyone's that are here. Entries for other projects, or none, stay personal.
pub fn share_time(planner: &Connection, project_id: &str) -> Result<()> {
    prepare(planner)?;
    move_root(planner, PLANNER_TABLES, project_id, project_id)
}

/// Notes that a row now under another root may have left the space it was in,
/// like a time entry moved from a shared project to another: the space it left
/// still needs to hear it's gone from there. `old` is the space before the change.
/// Needs `prepare` first, which can't run inside a transaction.
pub fn note_move(conn: &Connection, table: &Table, id: &str, old: &str) -> Result<()> {
    let new = space_for(conn, table, id)?;
    if new == old {
        return Ok(());
    }
    if shadow(conn, table, old, id)?.is_some_and(|s| !s.deleted) {
        conn.execute(
            "INSERT OR REPLACE INTO sync_moved (space, tbl, row_key, moved_at) VALUES (?1, ?2, ?3, ?4)",
            params![old, table.kind, id, now_ms()],
        )?;
    }
    // Moved back before the move away was sent: nothing to delete there now.
    conn.execute("DELETE FROM sync_moved WHERE space = ?1 AND tbl = ?2 AND row_key = ?3", params![new, table.kind, id])?;
    Ok(())
}

/// Moves everything in a shared project back to the personal space, after its
/// owner deleted it from the server to stop sharing it: the project, its links,
/// its Gantt charts, saved commands and snippets, with what others added, stay here
/// and sync with the personal space again.
pub fn unshare(projects: &Connection, gantt: &Connection, toolkit: &Connection, planner: &Connection, space: &str) -> Result<()> {
    for (conn, tables) in [(projects, PROJECT_TABLES), (gantt, GANTT_TABLES), (toolkit, TOOLKIT_TABLES), (planner, PLANNER_TABLES)] {
        prepare(conn)?;
        let roots: Vec<String> =
            conn.prepare("SELECT root FROM sync_space WHERE space = ?1")?.query_map([space], |r| r.get(0))?.collect::<Result<_>>()?;
        for root in roots {
            move_root(conn, tables, &root, PERSONAL)?;
        }
        // The shared project is gone from the server: nothing there is left to delete.
        conn.execute("DELETE FROM sync_moved WHERE space = ?1", [space])?;
        conn.execute("DELETE FROM sync_held WHERE space = ?1", [space])?;
        conn.execute("DELETE FROM sync_shadow WHERE space = ?1", [space])?;
        conn.execute("DELETE FROM sync_meta WHERE key = ?1", [cursor_key(space)])?;
    }
    Ok(())
}

/// Puts back what was changed here in a shared project this account can only
/// look at, as a viewer, since the server would refuse it all: changed and
/// deleted rows become the server's copy again, and rows made here are deleted,
/// without any of it counting as a change to send. Gives back how many rows it
/// put back.
pub fn revert(conn: &Connection, tables: &[Table], space: &str) -> Result<usize> {
    let tx = conn.unchecked_transaction()?;
    tx.execute_batch("PRAGMA defer_foreign_keys = ON")?;
    let mut undone = 0;
    let mut made_here: Vec<(&Table, String)> = Vec::new();
    for table in tables {
        // Deleted here: back as the server has it, parents first, before the
        // rows changed here that may name them.
        for (id, _) in table.tombstones(&tx)? {
            let Some(last) = shadow(&tx, table, space, &id)?.filter(|s| !s.deleted) else { continue };
            table.forget_tombstone(&tx, &id)?;
            if row(&tx, table, &id)?.is_none() {
                write_row(&tx, table, space, &last.item(table, &id))?;
            }
            undone += 1;
        }
        let sql = format!("SELECT id FROM {} WHERE sync_dirty = 1 AND {} AND {}", table.name, table.scope_sql(), table.space_sql(1));
        let dirty: Vec<String> = tx.prepare(&sql)?.query_map([space], |r| r.get(0))?.collect::<Result<_>>()?;
        for id in dirty {
            match shadow(&tx, table, space, &id)? {
                Some(last) if !last.deleted => {
                    write_row(&tx, table, space, &last.item(table, &id))?;
                }
                _ => made_here.push((table, id)),
            }
            undone += 1;
        }
    }
    // Made here: deleted, children first.
    for (table, id) in made_here.iter().rev() {
        tx.execute(&format!("DELETE FROM {} WHERE {}", table.name, table.row_sql()), [id])?;
    }
    for (table, id) in &made_here {
        table.forget_tombstone(&tx, id)?;
    }
    // Only an owner moves rows out of a shared project, when they stop sharing it.
    tx.execute("DELETE FROM sync_moved WHERE space = ?1", [space])?;
    tx.commit()?;
    Ok(undone)
}

/// Forgets a shared project this computer no longer syncs with, as after
/// leaving it: its rows are deleted here without counting as deletions to
/// send, and what was known about it on the server goes. Gives back how many
/// rows were deleted.
pub fn drop_space(conn: &Connection, tables: &[Table], space: &str) -> Result<usize> {
    let tx = conn.unchecked_transaction()?;
    tx.execute_batch("PRAGMA defer_foreign_keys = ON")?;
    let mut deleted = 0;
    // Children first, so deleting a parent doesn't take rows with it unseen.
    for table in tables.iter().rev() {
        let Some(column) = table.root else { continue };
        let in_space = format!("{column} IN (SELECT root FROM sync_space WHERE space = ?1) AND {}", table.scope_sql());
        let ids: Vec<String> = tx
            .prepare(&format!("SELECT id FROM {} WHERE {in_space}", table.name))?
            .query_map([space], |r| r.get(0))?
            .collect::<Result<_>>()?;
        tx.execute(&format!("DELETE FROM {} WHERE {in_space}", table.name), [space])?;
        for id in &ids {
            table.forget_tombstone(&tx, id)?;
        }
        deleted += ids.len();
    }
    tx.execute("DELETE FROM sync_shadow WHERE space = ?1", [space])?;
    tx.execute("DELETE FROM sync_moved WHERE space = ?1", [space])?;
    tx.execute("DELETE FROM sync_held WHERE space = ?1", [space])?;
    tx.execute("DELETE FROM sync_space WHERE space = ?1", [space])?;
    tx.execute("DELETE FROM sync_meta WHERE key = ?1", [cursor_key(space)])?;
    tx.commit()?;
    Ok(deleted)
}

// ---------- History ----------

/// The table of a kind of row, among the given ones.
pub fn table_of<'a>(tables: &'a [Table], kind: &str) -> Option<&'a Table> {
    tables.iter().find(|t| t.kind == kind)
}

/// The space a row syncs with, to ask for its history: its root's. For a row
/// that isn't here, the space the server last had it in; a row that moved
/// into a shared project has a copy in both, and the shared project wins.
pub fn space_for(conn: &Connection, table: &Table, id: &str) -> Result<String> {
    match table.root_value(conn, id)? {
        Some(Some(root)) => return space_of(conn, &root),
        Some(None) => return Ok(PERSONAL.into()),
        None => {}
    }
    if table.root.is_none() {
        return Ok(PERSONAL.into());
    }
    let newest: Option<String> = conn
        .query_row(
            "SELECT space FROM sync_shadow WHERE tbl = ?1 AND row_key = ?2 ORDER BY space DESC LIMIT 1",
            params![table.kind, id],
            |r| r.get(0),
        )
        .optional()?;
    Ok(newest.unwrap_or_default())
}

/// Puts a row back as it was in an older version, from its history. It's an
/// edit made here like any other, so the next sync sends it and the conflict
/// rules treat it as one. A deleted row comes back, in the space it was in.
///
/// A row stays under its root (a task in its chart), so putting back a version
/// from before it moved doesn't move it. A parent that has gone since, like a
/// deleted parent task, is left as it is now. Fields the version doesn't have,
/// like a column added later, keep their value.
pub fn put_back(conn: &Connection, table: &Table, space: &str, id: &str, fields: &Fields) -> std::result::Result<(), String> {
    let failed = |e: rusqlite::Error| format!("Couldn't put it back: {e}");
    let exists = row(conn, table, id).map_err(failed)?.is_some();
    let parent_here = |parent: &str, value: &Value| -> Result<bool> {
        match value {
            Value::String(parent_id) => {
                conn.query_row(&format!("SELECT EXISTS (SELECT 1 FROM {parent} WHERE id = ?1)"), [parent_id], |r| r.get(0))
            }
            _ => Ok(true),
        }
    };

    let mut columns = Vec::new();
    let mut values = Vec::new();
    for column in table.columns {
        let Some(value) = fields.get(*column) else { continue };
        let is_root = table.root == Some(*column);
        if is_root && exists {
            continue;
        }
        if let Some((_, parent)) = table.parents.iter().find(|(c, _)| c == column) {
            if !parent_here(parent, value).map_err(failed)? {
                if is_root {
                    return Err(format!("Couldn't put it back: the {} it belonged to has been deleted.", parent.replace('_', " ")));
                }
                continue;
            }
        }
        columns.push(*column);
        values.push(to_sql(value, table.is_json(column)));
    }

    let tx = conn.unchecked_transaction().map_err(failed)?;
    if exists {
        if columns.is_empty() {
            return Ok(());
        }
        // sync_track's update trigger marks it as not sent, with a new version.
        let sets = columns.iter().enumerate().map(|(i, c)| format!("{c} = ?{}", i + 2)).collect::<Vec<_>>().join(", ");
        let mut all = vec![SqlValue::Text(id.into())];
        all.extend(values);
        tx.execute(&format!("UPDATE {} SET {sets} WHERE {}", table.name, table.row_sql()), params_from_iter(all)).map_err(failed)?;
    } else {
        let scope_column = table.scope.map(|(column, _)| column);
        let names = std::iter::once("id").chain(scope_column).chain(columns.iter().copied()).collect::<Vec<_>>();
        let marks = (1..=names.len()).map(|i| format!("?{i}")).collect::<Vec<_>>().join(", ");
        let mut all = vec![SqlValue::Text(id.into())];
        if let Some((_, value)) = table.scope {
            all.push(SqlValue::Text(value.into()));
        }
        all.extend(values);
        // The insert trigger marks it as not sent and forgets its tombstone.
        tx.execute(&format!("INSERT INTO {} ({}) VALUES ({marks})", table.name, names.join(", ")), params_from_iter(all))
            .map_err(failed)?;
        if table.root == Some("id") && space != PERSONAL {
            tx.execute("INSERT OR REPLACE INTO sync_space (root, space) VALUES (?1, ?2)", params![id, space]).map_err(failed)?;
        }
    }
    tx.commit().map_err(failed)
}

// ---------- Shadows and rows ----------

struct Shadow {
    version: i64,
    fields: Fields,
    deleted: bool,
    changed_by: Option<String>,
}

impl Shadow {
    /// The row as the server last confirmed it, to write back in.
    fn item(&self, table: &Table, id: &str) -> SyncedItem {
        SyncedItem {
            kind: table.kind.into(),
            id: id.into(),
            version: self.version,
            fields: self.fields.clone(),
            deleted: self.deleted,
            seq: 0,
            changed_by: self.changed_by.clone(),
        }
    }
}

fn shadow(conn: &Connection, table: &Table, space: &str, id: &str) -> Result<Option<Shadow>> {
    conn.query_row(
        "SELECT version, fields, deleted, changed_by FROM sync_shadow WHERE space = ?1 AND tbl = ?2 AND row_key = ?3",
        params![space, table.kind, id],
        |r| {
            let fields: String = r.get(1)?;
            Ok(Shadow {
                version: r.get(0)?,
                fields: serde_json::from_str(&fields).unwrap_or_default(),
                deleted: r.get::<_, i64>(2)? != 0,
                changed_by: r.get(3)?,
            })
        },
    )
    .optional()
}

fn set_shadow(conn: &Connection, table: &Table, space: &str, item: &SyncedItem) -> Result<()> {
    conn.execute(
        "INSERT INTO sync_shadow (space, tbl, row_key, version, fields, deleted, changed_by) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
         ON CONFLICT(space, tbl, row_key) DO UPDATE SET
             version = excluded.version, fields = excluded.fields, deleted = excluded.deleted, changed_by = excluded.changed_by",
        params![
            space,
            table.kind,
            item.id,
            item.version,
            Value::Object(item.fields.clone()).to_string(),
            item.deleted as i64,
            item.changed_by
        ],
    )?;
    Ok(())
}

/// Forgets a row's tombstone once no space still has it to delete.
fn finish_tombstone(conn: &Connection, table: &Table, id: &str) -> Result<()> {
    let waiting: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM sync_shadow WHERE tbl = ?1 AND row_key = ?2 AND deleted = 0)",
        params![table.kind, id],
        |r| r.get(0),
    )?;
    if !waiting {
        table.forget_tombstone(conn, id)?;
    }
    Ok(())
}

fn to_json(value: SqlValue, json: bool) -> Value {
    match value {
        SqlValue::Text(s) if json => serde_json::from_str(&s).unwrap_or(Value::String(s)),
        SqlValue::Null => Value::Null,
        SqlValue::Integer(i) => Value::from(i),
        SqlValue::Real(f) => Value::from(f),
        SqlValue::Text(s) => Value::String(s),
        // No synced column holds bytes; if one ever does, it needs an encoding.
        SqlValue::Blob(_) => Value::Null,
    }
}

fn to_sql(value: &Value, json: bool) -> SqlValue {
    match value {
        Value::Null => SqlValue::Null,
        other if json => SqlValue::Text(other.to_string()),
        Value::Bool(b) => SqlValue::Integer(*b as i64),
        Value::Number(n) => n.as_i64().map(SqlValue::Integer).unwrap_or_else(|| SqlValue::Real(n.as_f64().unwrap_or(0.0))),
        Value::String(s) => SqlValue::Text(s.clone()),
        other => SqlValue::Text(other.to_string()),
    }
}

/// A row's synced columns, and its local `sync_version`.
fn row(conn: &Connection, table: &Table, id: &str) -> Result<Option<(Fields, i64)>> {
    let sql = format!("SELECT {}, sync_version FROM {} WHERE {}", table.columns.join(", "), table.name, table.row_sql());
    conn.query_row(&sql, [id], |r| {
        let mut fields = Fields::new();
        for (i, column) in table.columns.iter().enumerate() {
            fields.insert(column.to_string(), to_json(r.get(i)?, table.is_json(column)));
        }
        Ok((fields, r.get(table.columns.len())?))
    })
    .optional()
}

fn now_ms() -> i64 {
    Utc::now().timestamp_millis()
}

/// Whether every row that `item` names as its parent is here.
fn parents_here(conn: &Connection, table: &Table, item: &SyncedItem) -> Result<bool> {
    for (column, parent) in table.parents {
        if let Some(Value::String(parent_id)) = item.fields.get(*column) {
            let exists: bool =
                conn.query_row(&format!("SELECT EXISTS (SELECT 1 FROM {parent} WHERE id = ?1)"), [parent_id], |r| r.get(0))?;
            if !exists {
                return Ok(false);
            }
        }
    }
    Ok(true)
}

/// Whether an error from writing a row is about that row, like a missing
/// column or a wrong type, rather than about the database, like a full disk.
fn bad_row(error: &rusqlite::Error) -> bool {
    use rusqlite::ErrorCode::{ConstraintViolation, TypeMismatch};
    matches!(error, rusqlite::Error::SqliteFailure(e, _) if matches!(e.code, ConstraintViolation | TypeMismatch))
}

/// Writes a row as the server has it, without it counting as a change made here.
/// Gives back false when it was left out because a parent of it isn't here, or
/// because it can't be saved here: then it's held, to be tried again with the
/// next pull, and the rest of the sync goes on.
fn write_row(conn: &Connection, table: &Table, space: &str, item: &SyncedItem) -> Result<bool> {
    conn.execute_batch("SAVEPOINT write_row")?;
    match write_row_now(conn, table, space, item) {
        Ok(written) => {
            conn.execute_batch("RELEASE write_row")?;
            Ok(written)
        }
        Err(error) => {
            conn.execute_batch("ROLLBACK TO write_row; RELEASE write_row")?;
            if !bad_row(&error) {
                return Err(error);
            }
            log::warn!("team sync: couldn't save {} {} here, holding it to try again: {error}", table.kind, item.id);
            let json = serde_json::to_string(item).unwrap_or_default();
            conn.execute(
                "INSERT OR REPLACE INTO sync_held (space, tbl, row_key, item, problem) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![space, table.kind, item.id, json, error.to_string()],
            )?;
            Ok(false)
        }
    }
}

/// Rows held because they couldn't be saved, across all spaces.
pub fn held(conn: &Connection) -> Result<i64> {
    prepare(conn)?;
    conn.query_row("SELECT COUNT(*) FROM sync_held", [], |r| r.get(0))
}

fn write_row_now(conn: &Connection, table: &Table, space: &str, item: &SyncedItem) -> Result<bool> {
    let columns: Vec<&str> = table.columns.iter().copied().filter(|c| item.fields.contains_key(*c)).collect();
    if !parents_here(conn, table, item)? {
        return Ok(false);
    }
    // The same thing made on two computers under two ids, like one folder linked to
    // a project on both while offline. Every computer keeps the one with the smaller
    // id and deletes the other, so they all agree without asking each other.
    if !table.unique.is_empty() && table.unique.iter().all(|c| item.fields.contains_key(*c)) {
        let matching = table.unique.iter().enumerate().map(|(i, c)| format!("{c} = ?{}", i + 2)).collect::<Vec<_>>().join(" AND ");
        let mut values = vec![SqlValue::Text(item.id.clone())];
        values.extend(table.unique.iter().map(|c| to_sql(&item.fields[*c], table.is_json(c))));
        let others: Vec<String> = conn
            .prepare(&format!("SELECT id FROM {} WHERE id <> ?1 AND {matching}", table.name))?
            .query_map(params_from_iter(values.iter()), |r| r.get(0))?
            .collect::<Result<_>>()?;
        if others.iter().any(|other| *other < item.id) {
            // The server's copy is the one to go: remember it as deleted here, so
            // the next push deletes it on the server too.
            set_shadow(conn, table, space, item)?;
            conn.execute(
                "INSERT OR REPLACE INTO sync_tombstones (tbl, row_key, deleted_at) VALUES (?1, ?2, ?3)",
                params![table.name, table.tombstone_key(&item.id), now_ms()],
            )?;
            return Ok(false);
        }
        conn.execute(&format!("DELETE FROM {} WHERE id <> ?1 AND {matching}", table.name), params_from_iter(values))?;
    }

    let values: Vec<SqlValue> = columns.iter().map(|c| to_sql(&item.fields[*c], table.is_json(c))).collect();
    let exists = row(conn, table, &item.id)?.is_some();
    if exists {
        let sets: String = columns.iter().enumerate().map(|(i, c)| format!("{c} = ?{}, ", i + 4)).collect();
        // sync_updated_at always changes, so the update trigger leaves the row alone.
        let sql = format!(
            "UPDATE {} SET {sets}sync_version = ?2, sync_dirty = 0,
                 sync_updated_at = MAX(?3, COALESCE(sync_updated_at, 0) + 1)
             WHERE {}",
            table.name,
            table.row_sql()
        );
        let mut all = vec![SqlValue::Text(item.id.clone()), SqlValue::Integer(item.version), SqlValue::Integer(now_ms())];
        all.extend(values);
        conn.execute(&sql, params_from_iter(all))?;
    } else {
        let scope_column = table.scope.map(|(column, _)| column);
        let names = std::iter::once("id").chain(scope_column).chain(columns.iter().copied()).collect::<Vec<_>>().join(", ");
        let marks = (1..=columns.len() + 1 + scope_column.is_some() as usize).map(|i| format!("?{i}")).collect::<Vec<_>>().join(", ");
        let mut all = vec![SqlValue::Text(item.id.clone())];
        if let Some((_, value)) = table.scope {
            all.push(SqlValue::Text(value.into()));
        }
        all.extend(values);
        conn.execute(&format!("INSERT INTO {} ({names}) VALUES ({marks})", table.name), params_from_iter(all))?;
        // The insert trigger marked it as not sent; changing sync_dirty itself is left alone.
        conn.execute(
            &format!("UPDATE {} SET sync_dirty = 0, sync_version = ?2 WHERE {}", table.name, table.row_sql()),
            params![item.id, item.version],
        )?;
    }
    set_shadow(conn, table, space, item)?;
    Ok(true)
}

/// Deletes a row the server says is deleted, without it counting as a deletion made here.
fn remove_row(conn: &Connection, table: &Table, space: &str, item: &SyncedItem) -> Result<()> {
    conn.execute(&format!("DELETE FROM {} WHERE {}", table.name, table.row_sql()), [&item.id])?;
    table.forget_tombstone(conn, &item.id)?;
    if table.root == Some("id") {
        conn.execute("DELETE FROM sync_space WHERE root = ?1 AND space = ?2", params![item.id, space])?;
    }
    set_shadow(conn, table, space, item)
}

// ---------- Push ----------

/// What a change in a push was about, to settle it when the answer comes.
#[derive(Debug, Clone)]
pub struct Sent {
    table: usize,
    id: String,
    /// The row's local `sync_version` when it was read, or `None` for a deletion.
    version: Option<i64>,
    /// A deletion because the row moved to another space, not because it was deleted.
    moved: bool,
}

fn made_at(ms: Option<i64>) -> DateTime<Utc> {
    ms.and_then(DateTime::from_timestamp_millis).unwrap_or_else(Utc::now)
}

/// The changes to send to a space: rows changed here and rows deleted here,
/// parents first, and deletions of rows that moved away from it.
pub fn collect(conn: &Connection, tables: &[Table], space: &str) -> Result<(Vec<Change>, Vec<Sent>)> {
    let mut changes = Vec::new();
    let mut sent = Vec::new();
    for (index, table) in tables.iter().enumerate() {
        let sql = format!(
            "SELECT id, sync_version, sync_updated_at FROM {} WHERE sync_dirty = 1 AND {} AND {}",
            table.name,
            table.scope_sql(),
            table.space_sql(1)
        );
        let dirty: Vec<(String, i64, Option<i64>)> =
            conn.prepare(&sql)?.query_map([space], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<Result<_>>()?;
        for (id, version, updated_at) in dirty {
            let Some((fields, _)) = row(conn, table, &id)? else { continue };
            let last = shadow(conn, table, space, &id)?;
            // A row whose deletion this computer saw and that was made again is new.
            let (base, last_fields) = match &last {
                Some(s) if !s.deleted => (s.version, Some(&s.fields)),
                Some(s) => (s.version, None),
                None => (0, None),
            };
            let changed = changed_fields(last_fields, &fields);
            if changed.is_empty() {
                // Changed and changed back: nothing to tell.
                conn.execute(
                    &format!("UPDATE {} SET sync_dirty = 0 WHERE {} AND sync_version = ?2", table.name, table.row_sql()),
                    params![id, version],
                )?;
                continue;
            }
            changes.push(Change {
                kind: table.kind.into(),
                id: id.clone(),
                base_version: base,
                made_at: made_at(updated_at),
                op: Op::Upsert { fields: changed },
            });
            sent.push(Sent { table: index, id, version: Some(version), moved: false });
        }

        let moved: Vec<(String, i64)> = conn
            .prepare("SELECT row_key, moved_at FROM sync_moved WHERE space = ?1 AND tbl = ?2")?
            .query_map(params![space, table.kind], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<_>>()?;
        for (id, moved_at) in &moved {
            match shadow(conn, table, space, id)? {
                Some(s) if !s.deleted => {
                    changes.push(Change {
                        kind: table.kind.into(),
                        id: id.clone(),
                        base_version: s.version,
                        made_at: made_at(Some(*moved_at)),
                        op: Op::Delete,
                    });
                    sent.push(Sent { table: index, id: id.clone(), version: None, moved: true });
                }
                _ => {
                    conn.execute("DELETE FROM sync_moved WHERE space = ?1 AND tbl = ?2 AND row_key = ?3", params![space, table.kind, id])?;
                }
            }
        }

        for (id, deleted_at) in table.tombstones(conn)? {
            if moved.iter().any(|(m, _)| *m == id) {
                continue;
            }
            match shadow(conn, table, space, &id)? {
                Some(s) if !s.deleted => {
                    changes.push(Change {
                        kind: table.kind.into(),
                        id: id.clone(),
                        base_version: s.version,
                        made_at: made_at(Some(deleted_at)),
                        op: Op::Delete,
                    });
                    sent.push(Sent { table: index, id, version: None, moved: false });
                }
                // Never on the server, or already deleted there: nobody needs telling,
                // unless another space still has it.
                _ => finish_tombstone(conn, table, &id)?,
            }
        }
    }
    Ok((changes, sent))
}

/// Takes in the server's answer to a push. Each row becomes what the server has,
/// unless it was changed here again while the push was on its way, in which case
/// that newer change goes in the next push. Gives back how many rows changed here.
pub fn settle(conn: &Connection, tables: &[Table], space: &str, sent: &[Sent], results: &[PushResult]) -> Result<usize> {
    let tx = conn.unchecked_transaction()?;
    // A row may be written before a row it names; they're checked at the end.
    tx.execute_batch("PRAGMA defer_foreign_keys = ON")?;
    let mut rewritten = 0;
    for (sent, result) in sent.iter().zip(results) {
        let table = &tables[sent.table];
        if sent.moved {
            // Gone from the space it left. Whatever the server says, the row lives on in its new one.
            tx.execute("DELETE FROM sync_moved WHERE space = ?1 AND tbl = ?2 AND row_key = ?3", params![space, table.kind, sent.id])?;
            match &result.item {
                Some(item) => set_shadow(&tx, table, space, item)?,
                None => {
                    tx.execute("DELETE FROM sync_shadow WHERE space = ?1 AND tbl = ?2 AND row_key = ?3", params![space, table.kind, sent.id])?;
                }
            }
            continue;
        }
        let Some(item) = &result.item else {
            // A deletion of something the server never had.
            tx.execute("DELETE FROM sync_shadow WHERE space = ?1 AND tbl = ?2 AND row_key = ?3", params![space, table.kind, sent.id])?;
            finish_tombstone(&tx, table, &sent.id)?;
            continue;
        };
        match sent.version {
            None => {
                if item.deleted {
                    set_shadow(&tx, table, space, item)?;
                    finish_tombstone(&tx, table, &sent.id)?;
                } else {
                    table.forget_tombstone(&tx, &sent.id)?;
                    if row(&tx, table, &sent.id)?.is_none() {
                        // The deletion lost to an edit made elsewhere: the row comes back.
                        rewritten += write_row(&tx, table, space, item)? as usize;
                    }
                }
            }
            Some(version) => match row(&tx, table, &sent.id)? {
                Some((_, now)) if now != version => {
                    // Changed again here meanwhile: keep that, and base it on the server's answer.
                    set_shadow(&tx, table, space, item)?;
                }
                Some((fields, _)) => {
                    let before = shadow(&tx, table, space, &sent.id)?;
                    if item.deleted {
                        // The edit lost to a deletion made elsewhere.
                        remove_row(&tx, table, space, item)?;
                        rewritten += 1;
                    } else if fields != item.fields {
                        // Part of it lost a conflict, or the server has more: take the server's.
                        let written = write_row(&tx, table, space, item)?;
                        rewritten += written as usize;
                        if written {
                            merge_after_push(&tx, table, &sent.id, before.as_ref(), &fields, item, &result.overruled)?;
                        }
                    } else {
                        tx.execute(
                            &format!("UPDATE {} SET sync_dirty = 0, sync_version = ?2 WHERE {}", table.name, table.row_sql()),
                            params![sent.id, item.version],
                        )?;
                        set_shadow(&tx, table, space, item)?;
                        // It won, but may have replaced text it hadn't seen.
                        rewritten += merge_after_push(&tx, table, &sent.id, before.as_ref(), &fields, item, &result.overruled)? as usize;
                    }
                }
                // Deleted here meanwhile: its tombstone goes in the next push.
                None => set_shadow(&tx, table, space, item)?,
            },
        }
    }
    tx.commit()?;
    Ok(rewritten)
}

/// Merges two edits of a text made from the same starting text, line by line.
/// `None` when both changed the same lines differently.
pub fn merge_text(base: &str, ours: &str, theirs: &str) -> Option<String> {
    if ours == theirs || base == theirs {
        return Some(ours.to_string());
    }
    if base == ours {
        return Some(theirs.to_string());
    }
    diffy::merge(base, ours, theirs).ok()
}

fn text_in(fields: &Fields, column: &str) -> String {
    fields.get(column).and_then(Value::as_str).unwrap_or_default().to_string()
}

/// After a push, for a table with text columns: where this computer's text lost
/// a conflict, or replaced text it hadn't seen, the two are merged from the
/// text the shadow had before (`before`), and the merge becomes an edit made
/// here, sent with the next push. Text that can't be merged stays as the server
/// has it, and the other goes to `sync_conflicts`. Gives back whether the row changed.
fn merge_after_push(
    conn: &Connection,
    table: &Table,
    id: &str,
    before: Option<&Shadow>,
    ours: &Fields,
    item: &SyncedItem,
    overruled: &[toolkit_sync::Overruled],
) -> Result<bool> {
    use toolkit_sync::Side;
    let mut changed = false;
    for column in table.text {
        let about = |o: &&toolkit_sync::Overruled| o.field.as_deref() == Some(*column);
        let (mine, theirs, lost) = if overruled.iter().filter(about).any(|o| o.side == Side::Incoming) {
            (text_in(ours, column), text_in(&item.fields, column), true)
        } else if let Some(o) = overruled.iter().filter(about).find(|o| o.side == Side::Existing) {
            (text_in(ours, column), o.value.as_ref().and_then(Value::as_str).unwrap_or_default().to_string(), false)
        } else {
            continue;
        };
        let base = before.filter(|b| !b.deleted).map(|b| text_in(&b.fields, column)).unwrap_or_default();
        match merge_text(&base, &mine, &theirs) {
            Some(merged) => {
                if merged != text_in(&item.fields, column) {
                    // An ordinary UPDATE, so sync_track marks it as not sent.
                    conn.execute(&format!("UPDATE {} SET {column} = ?2 WHERE {}", table.name, table.row_sql()), params![id, merged])?;
                    changed = true;
                }
            }
            None => {
                let (loser, mine) = if lost { (mine, true) } else { (theirs, false) };
                conn.execute(
                    "INSERT INTO sync_conflicts (tbl, row_key, column, value, mine, at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                    params![table.kind, id, column, loser, mine as i64, now_ms()],
                )?;
            }
        }
    }
    Ok(changed)
}

// ---------- Pull ----------

/// Whether a row from `space` is one this computer keeps in step with it. A
/// row here that syncs with another space is left alone, like a shared project's
/// rows when its old copies in the personal space are deleted there. A root
/// coming from a shared project that this computer has only in its personal
/// space joins that project, which happens when it was shared from another computer.
fn belongs(conn: &Connection, tables: &[Table], table: &Table, space: &str, item: &SyncedItem) -> Result<bool> {
    if table.root.is_none() {
        return Ok(space == PERSONAL);
    }
    let root = match table.root_of(conn, &item.id)? {
        Some(root) => root,
        None if item.deleted => return Ok(true),
        None => match table.root_in(item) {
            Some(root) => root,
            None => return Ok(space == PERSONAL),
        },
    };
    let current = space_of(conn, &root)?;
    if current == space {
        return Ok(true);
    }
    if current == PERSONAL && space != PERSONAL && table.root == Some("id") && !item.deleted {
        claim(conn, tables, &root, space)?;
        return Ok(true);
    }
    Ok(false)
}

/// Writes in rows changed elsewhere, parents first. A row with a change made
/// here that hasn't been sent yet is left as it is: that change is sent next,
/// and the server settles the two. Gives back how many rows changed here.
pub fn absorb(conn: &Connection, tables: &[Table], space: &str, items: &[SyncedItem], cursor: i64) -> Result<usize> {
    let order: HashMap<&str, usize> = tables.iter().enumerate().map(|(i, t)| (t.kind, i)).collect();
    // Rows held from earlier pulls get another try, unless this pull has a newer copy.
    // Any that fail again are held again by write_row.
    let held: Vec<SyncedItem> = conn
        .prepare("SELECT item FROM sync_held WHERE space = ?1")?
        .query_map([space], |r| r.get::<_, String>(0))?
        .collect::<Result<Vec<_>>>()?
        .iter()
        .filter_map(|json| serde_json::from_str::<SyncedItem>(json).ok())
        .filter(|old| !items.iter().any(|new| new.kind == old.kind && new.id == old.id))
        .collect();
    let mut known: Vec<(&Table, &SyncedItem)> =
        held.iter().chain(items).filter_map(|item| order.get(item.kind.as_str()).map(|&i| (&tables[i], item))).collect();
    // New and changed rows go parents first, so a link's project is there
    // before it. Deletions go after them, children first, so that deleting a
    // project doesn't take links with it that then count as deleted here.
    let last = tables.len();
    known.sort_by_key(|(table, item)| {
        let place = order[table.kind];
        (item.deleted, if item.deleted { last - place } else { place }, item.seq)
    });

    let tx = conn.unchecked_transaction()?;
    tx.execute("DELETE FROM sync_held WHERE space = ?1", [space])?;
    // Rows that name each other, like a task and its parent task, can come in
    // any order; they're checked once all of them are in.
    tx.execute_batch("PRAGMA defer_foreign_keys = ON")?;
    let mut changed = 0;
    let mut waiting: Vec<(&Table, &SyncedItem)> = Vec::new();
    for (table, item) in known {
        if !belongs(&tx, tables, table, space, item)? {
            set_shadow(&tx, table, space, item)?;
            continue;
        }
        let dirty: bool = tx
            .query_row(&format!("SELECT sync_dirty FROM {} WHERE {}", table.name, table.row_sql()), [&item.id], |r| r.get::<_, i64>(0))
            .optional()?
            .is_some_and(|d| d != 0);
        let deleted_here: bool = tx.query_row(
            "SELECT EXISTS (SELECT 1 FROM sync_tombstones WHERE tbl = ?1 AND row_key = ?2)",
            params![table.name, table.tombstone_key(&item.id)],
            |r| r.get(0),
        )?;
        if dirty || deleted_here {
            continue;
        }
        if item.deleted {
            // Rows still waiting for a parent get their last try before deletions start.
            changed += write_waiting(&tx, space, &mut waiting)?;
            if row(&tx, table, &item.id)?.is_some() {
                changed += 1;
            }
            remove_row(&tx, table, space, item)?;
        } else if row(&tx, table, &item.id)?.map(|(fields, _)| fields) != Some(item.fields.clone()) {
            if parents_here(&tx, table, item)? {
                changed += write_row(&tx, table, space, item)? as usize;
            } else {
                // Its parent may come later in this pull, like a parent task changed after its subtask.
                waiting.push((table, item));
            }
        } else {
            set_shadow(&tx, table, space, item)?;
        }
    }
    changed += write_waiting(&tx, space, &mut waiting)?;
    set_meta(&tx, &cursor_key(space), &cursor.to_string())?;
    tx.commit()?;
    Ok(changed)
}

/// Writes the rows that were waiting for a parent, again and again while that
/// lets more of them in. Those whose parent never came are left out.
fn write_waiting(conn: &Connection, space: &str, waiting: &mut Vec<(&Table, &SyncedItem)>) -> Result<usize> {
    let mut changed = 0;
    loop {
        let before = waiting.len();
        let mut still = Vec::new();
        for (table, item) in waiting.drain(..) {
            if parents_here(conn, table, item)? {
                changed += write_row(conn, table, space, item)? as usize;
            } else {
                still.push((table, item));
            }
        }
        *waiting = still;
        if waiting.is_empty() || waiting.len() == before {
            return Ok(changed);
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    //! Two computers' projects.db, syncing through a pretend server that keeps
    //! rows the way toolkit-server does and uses the same conflict rules.

    use super::*;
    use crate::project_db;
    use std::collections::BTreeMap;
    use toolkit_sync::{apply, Item, Role};

    #[derive(Default)]
    pub(crate) struct Server {
        items: BTreeMap<(String, String), (Item, i64)>,
        seq: i64,
        /// Who sends the next push, and who made each row's latest change.
        pub(crate) pusher: Option<String>,
        by: BTreeMap<(String, String), String>,
    }

    impl Server {
        pub(crate) fn push(&mut self, changes: &[Change]) -> Vec<PushResult> {
            changes
                .iter()
                .map(|change| {
                    let key = (change.kind.clone(), change.id.clone());
                    let current = self.items.get(&key).cloned();
                    let outcome = apply(current.as_ref().map(|(i, _)| i), change, Role::Owner, Utc::now()).unwrap();
                    let mut seq = current.map_or(0, |(_, s)| s);
                    if outcome.changed {
                        self.seq += 1;
                        seq = self.seq;
                        self.items.insert(key.clone(), (outcome.item.clone().unwrap(), seq));
                        if let Some(who) = &self.pusher {
                            self.by.insert(key.clone(), who.clone());
                        }
                    }
                    let by = self.by.get(&key).cloned();
                    PushResult {
                        kind: change.kind.clone(),
                        id: change.id.clone(),
                        item: outcome.item.map(|item| SyncedItem { changed_by: by, ..synced(&change.kind, &change.id, &item, seq) }),
                        overruled: outcome.overruled,
                    }
                })
                .collect()
        }

        pub(crate) fn pull(&self, after: i64) -> (Vec<SyncedItem>, i64) {
            let mut items: Vec<SyncedItem> = self
                .items
                .iter()
                .filter(|(_, (_, seq))| *seq > after)
                .map(|((kind, id), (item, seq))| SyncedItem {
                    changed_by: self.by.get(&(kind.clone(), id.clone())).cloned(),
                    ..synced(kind, id, item, *seq)
                })
                .collect();
            items.sort_by_key(|i| i.seq);
            let next = items.last().map_or(after, |i| i.seq);
            (items, next)
        }
    }

    fn synced(kind: &str, id: &str, item: &Item, seq: i64) -> SyncedItem {
        SyncedItem {
            kind: kind.into(),
            id: id.into(),
            version: item.version,
            fields: item.fields.clone(),
            deleted: item.deleted.is_some(),
            seq,
            changed_by: None,
        }
    }

    struct Computer(Connection);

    impl Computer {
        fn new() -> Self {
            let conn = Connection::open_in_memory().unwrap();
            project_db::create_tables(&conn).unwrap();
            bind(&conn, PROJECT_TABLES, "http://server:8787 me").unwrap();
            Computer(conn)
        }

        /// One round, as team_sync does it: push, then pull.
        fn sync(&self, server: &mut Server) {
            let (changes, sent) = collect(&self.0, PROJECT_TABLES, PERSONAL).unwrap();
            let results = server.push(&changes);
            settle(&self.0, PROJECT_TABLES, PERSONAL, &sent, &results).unwrap();
            let (items, next) = server.pull(cursor(&self.0, PERSONAL).unwrap());
            absorb(&self.0, PROJECT_TABLES, PERSONAL, &items, next).unwrap();
        }

        fn projects(&self) -> Vec<(String, Vec<String>)> {
            project_db::list(&self.0)
                .unwrap()
                .into_iter()
                .map(|p| (p.name, p.links.into_iter().map(|l| format!("{}{}", l.target, if l.main { " (main)" } else { "" })).collect()))
                .collect()
        }

        fn pending(&self) -> i64 {
            pending(&self.0, PROJECT_TABLES).unwrap()
        }
    }

    /// The edits in these tests happen within the same millisecond; this makes sure
    /// the one meant to be later has a later time.
    fn later() {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }

    #[test]
    fn a_project_made_on_one_computer_reaches_the_other() {
        let mut server = Server::default();
        let (desk, laptop) = (Computer::new(), Computer::new());
        let p = project_db::create(&desk.0, "Toolkit").unwrap();
        project_db::link(&desk.0, &p, "folder", "C:\\code\\toolkit", "").unwrap();
        assert_eq!(desk.pending(), 2);

        desk.sync(&mut server);
        laptop.sync(&mut server);
        assert_eq!(laptop.projects(), desk.projects());
        assert_eq!(laptop.projects(), [("Toolkit".to_string(), vec!["C:\\code\\toolkit (main)".to_string()])]);
        // Nothing left to send on either, and the rows written in don't count as changes.
        assert_eq!((desk.pending(), laptop.pending()), (0, 0));
        laptop.sync(&mut server);
        desk.sync(&mut server);
        assert_eq!(server.seq, 2);
    }

    #[test]
    fn a_row_that_cant_be_saved_is_held_and_the_rest_still_syncs() {
        let mut server = Server::default();
        let (desk, laptop) = (Computer::new(), Computer::new());
        project_db::create(&desk.0, "Toolkit").unwrap();
        desk.sync(&mut server);
        // A project row this version can't save: it has no `created`.
        let change = |base, fields: Value| Change {
            kind: "projects".into(),
            id: "odd".into(),
            base_version: base,
            made_at: Utc::now(),
            op: Op::Upsert { fields: fields.as_object().unwrap().clone() },
        };
        server.push(&[change(0, serde_json::json!({ "name": "Odd" }))]);

        laptop.sync(&mut server);
        assert_eq!(laptop.projects().iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>(), ["Toolkit"]);
        assert_eq!(held(&laptop.0).unwrap(), 1);
        // Tried again with each pull, even with nothing new.
        laptop.sync(&mut server);
        assert_eq!(held(&laptop.0).unwrap(), 1);

        // A newer copy that can be saved takes its place.
        server.push(&[change(1, serde_json::json!({ "created": 1 }))]);
        laptop.sync(&mut server);
        assert_eq!(held(&laptop.0).unwrap(), 0);
        assert_eq!(laptop.projects().len(), 2);
        assert_eq!(laptop.pending(), 0);
    }

    #[test]
    fn edits_to_different_fields_on_two_computers_both_stick() {
        let mut server = Server::default();
        let (desk, laptop) = (Computer::new(), Computer::new());
        let p = project_db::create(&desk.0, "Toolkit").unwrap();
        project_db::link(&desk.0, &p, "folder", "C:\\a", "").unwrap();
        let b = project_db::link(&desk.0, &p, "folder", "C:\\b", "").unwrap();
        desk.sync(&mut server);
        laptop.sync(&mut server);

        // Offline, the desk renames the project and the laptop makes the other folder the main one.
        project_db::rename(&desk.0, &p, "Dev Toolkit").unwrap();
        project_db::set_main(&laptop.0, &b).unwrap();
        desk.sync(&mut server);
        laptop.sync(&mut server);
        desk.sync(&mut server);

        let expected = [("Dev Toolkit".to_string(), vec!["C:\\a".to_string(), "C:\\b (main)".to_string()])];
        assert_eq!(desk.projects(), expected);
        assert_eq!(laptop.projects(), expected);
        assert_eq!((desk.pending(), laptop.pending()), (0, 0));
    }

    #[test]
    fn the_same_field_goes_to_the_later_edit_on_both() {
        let mut server = Server::default();
        let (desk, laptop) = (Computer::new(), Computer::new());
        let p = project_db::create(&desk.0, "Toolkit").unwrap();
        desk.sync(&mut server);
        laptop.sync(&mut server);

        // The desk renames it first, but the laptop's later rename reaches the server first.
        project_db::rename(&desk.0, &p, "Desk name").unwrap();
        later();
        project_db::rename(&laptop.0, &p, "Laptop name").unwrap();
        laptop.sync(&mut server);
        desk.sync(&mut server);
        laptop.sync(&mut server);

        assert_eq!(desk.projects()[0].0, "Laptop name");
        assert_eq!(laptop.projects()[0].0, "Laptop name");
        assert_eq!((desk.pending(), laptop.pending()), (0, 0));
    }

    #[test]
    fn a_change_waiting_to_be_sent_isnt_overwritten_by_a_pull() {
        let mut server = Server::default();
        let (desk, laptop) = (Computer::new(), Computer::new());
        let p = project_db::create(&desk.0, "Toolkit").unwrap();
        desk.sync(&mut server);
        laptop.sync(&mut server);

        project_db::rename(&desk.0, &p, "Older").unwrap();
        desk.sync(&mut server);
        later();
        project_db::rename(&laptop.0, &p, "Newer").unwrap();
        // The laptop pulls "Older" before sending "Newer": its own stays until the server settles it.
        let (items, next) = server.pull(cursor(&laptop.0, PERSONAL).unwrap());
        absorb(&laptop.0, PROJECT_TABLES, PERSONAL, &items, next).unwrap();
        assert_eq!(laptop.projects()[0].0, "Newer");

        laptop.sync(&mut server);
        desk.sync(&mut server);
        assert_eq!((desk.projects()[0].0.as_str(), laptop.projects()[0].0.as_str()), ("Newer", "Newer"));
    }

    #[test]
    fn an_edit_that_loses_is_replaced_by_the_servers() {
        let mut server = Server::default();
        let (desk, laptop) = (Computer::new(), Computer::new());
        let p = project_db::create(&desk.0, "Toolkit").unwrap();
        desk.sync(&mut server);
        laptop.sync(&mut server);

        project_db::rename(&laptop.0, &p, "Earlier").unwrap();
        later();
        project_db::rename(&desk.0, &p, "Later").unwrap();
        desk.sync(&mut server);
        // The laptop sends its earlier rename, loses, and takes the server's.
        let (changes, sent) = collect(&laptop.0, PROJECT_TABLES, PERSONAL).unwrap();
        let results = server.push(&changes);
        assert_eq!(settle(&laptop.0, PROJECT_TABLES, PERSONAL, &sent, &results).unwrap(), 1);
        assert_eq!(laptop.projects()[0].0, "Later");
        assert_eq!(laptop.pending(), 0);
    }

    #[test]
    fn deleting_a_project_deletes_it_and_its_links_everywhere() {
        let mut server = Server::default();
        let (desk, laptop) = (Computer::new(), Computer::new());
        let p = project_db::create(&desk.0, "Toolkit").unwrap();
        project_db::link(&desk.0, &p, "folder", "C:\\a", "").unwrap();
        project_db::create(&desk.0, "Other").unwrap();
        desk.sync(&mut server);
        laptop.sync(&mut server);

        project_db::delete(&desk.0, &p).unwrap();
        desk.sync(&mut server);
        laptop.sync(&mut server);
        desk.sync(&mut server);
        laptop.sync(&mut server);

        assert_eq!(laptop.projects(), [("Other".to_string(), vec![])]);
        assert_eq!(desk.projects(), laptop.projects());
        assert_eq!((desk.pending(), laptop.pending()), (0, 0));
    }

    #[test]
    fn putting_back_an_old_name_is_an_edit_that_syncs() {
        let mut server = Server::default();
        let (desk, laptop) = (Computer::new(), Computer::new());
        let p = project_db::create(&desk.0, "Toolkit").unwrap();
        desk.sync(&mut server);
        laptop.sync(&mut server);
        project_db::rename(&laptop.0, &p, "Oops").unwrap();
        laptop.sync(&mut server);
        desk.sync(&mut server);

        let table = table_of(PROJECT_TABLES, "projects").unwrap();
        assert_eq!(space_for(&desk.0, table, &p).unwrap(), PERSONAL);
        let old = serde_json::json!({ "name": "Toolkit", "created": 0, "gone": "a column from another version" });
        put_back(&desk.0, table, PERSONAL, &p, old.as_object().unwrap()).unwrap();
        // `created` isn't put back over the real one here: only differences are sent.
        assert_eq!(desk.pending(), 1);
        desk.sync(&mut server);
        laptop.sync(&mut server);
        assert_eq!(laptop.projects()[0].0, "Toolkit");
    }

    #[test]
    fn a_deleted_shared_project_comes_back_in_its_shared_project() {
        let desk = Computer::new();
        let p = project_db::create(&desk.0, "Toolkit").unwrap();
        desk.0.execute("INSERT INTO sync_space (root, space) VALUES (?1, 'shared-1')", [&p]).unwrap();
        let table = table_of(PROJECT_TABLES, "projects").unwrap();
        let (fields, _) = row(&desk.0, table, &p).unwrap().unwrap();
        project_db::delete(&desk.0, &p).unwrap();
        desk.0.execute("DELETE FROM sync_space", []).unwrap();
        desk.0
            .execute("INSERT INTO sync_shadow (space, tbl, row_key, version, fields, deleted) VALUES ('shared-1', 'projects', ?1, 2, '{}', 1)", [&p])
            .unwrap();

        let space = space_for(&desk.0, table, &p).unwrap();
        assert_eq!(space, "shared-1");
        put_back(&desk.0, table, &space, &p, &fields).unwrap();
        assert_eq!(desk.projects()[0].0, "Toolkit");
        assert_eq!(space_of(&desk.0, &p).unwrap(), "shared-1");
        assert_eq!(desk.pending(), 1);
    }

    #[test]
    fn a_link_pulled_before_its_project_still_lands() {
        let mut server = Server::default();
        let (desk, laptop) = (Computer::new(), Computer::new());
        let p = project_db::create(&desk.0, "Toolkit").unwrap();
        project_db::link(&desk.0, &p, "folder", "C:\\a", "").unwrap();
        desk.sync(&mut server);
        // Renaming the project gives it a later seq than its link.
        project_db::rename(&desk.0, &p, "Renamed").unwrap();
        desk.sync(&mut server);

        laptop.sync(&mut server);
        assert_eq!(laptop.projects(), [("Renamed".to_string(), vec!["C:\\a (main)".to_string()])]);
    }

    #[test]
    fn the_same_folder_linked_on_both_computers_ends_up_linked_once() {
        let mut server = Server::default();
        let (desk, laptop) = (Computer::new(), Computer::new());
        let p = project_db::create(&desk.0, "Toolkit").unwrap();
        desk.sync(&mut server);
        laptop.sync(&mut server);

        // Both link the same folder while offline, as two links with their own ids.
        project_db::link(&desk.0, &p, "folder", "C:\\a", "").unwrap();
        project_db::link(&laptop.0, &p, "folder", "C:\\a", "").unwrap();
        desk.sync(&mut server);
        laptop.sync(&mut server);
        desk.sync(&mut server);
        laptop.sync(&mut server);
        // Each deleted the link with the larger id as soon as it saw the other's;
        // the last of those deletions goes out with the next round.
        desk.sync(&mut server);
        laptop.sync(&mut server);

        let live = server.items.iter().filter(|((kind, _), (item, _))| kind == "project_links" && item.deleted.is_none());
        assert_eq!(live.count(), 1);
        assert_eq!(desk.projects(), [("Toolkit".to_string(), vec!["C:\\a (main)".to_string()])]);
        assert_eq!(laptop.projects(), desk.projects());
        assert_eq!((desk.pending(), laptop.pending()), (0, 0));
    }

    #[test]
    fn this_computers_own_folder_path_doesnt_sync() {
        let mut server = Server::default();
        let (desk, laptop) = (Computer::new(), Computer::new());
        let p = project_db::create(&desk.0, "Toolkit").unwrap();
        let link = project_db::link(&desk.0, &p, "folder", "D:\\code\\toolkit", "").unwrap();
        desk.sync(&mut server);
        laptop.sync(&mut server);

        project_db::set_local_path(&laptop.0, &link, Some("C:\\Users\\me\\toolkit")).unwrap();
        assert_eq!(laptop.pending(), 0);
        laptop.sync(&mut server);
        desk.sync(&mut server);
        assert_eq!(desk.projects()[0].1, ["D:\\code\\toolkit (main)"]);
        assert_eq!(laptop.projects()[0].1, ["C:\\Users\\me\\toolkit (main)"]);
    }

    #[test]
    fn another_account_sends_everything_again() {
        let mut first = Server::default();
        let desk = Computer::new();
        project_db::create(&desk.0, "Toolkit").unwrap();
        desk.sync(&mut first);
        assert_eq!(desk.pending(), 0);

        assert!(bind(&desk.0, PROJECT_TABLES, "http://other:8787 me").unwrap());
        assert!(!bind(&desk.0, PROJECT_TABLES, "http://other:8787 me").unwrap());
        assert_eq!(desk.pending(), 1);
        assert_eq!(cursor(&desk.0, PERSONAL).unwrap(), 0);

        let mut second = Server::default();
        desk.sync(&mut second);
        assert_eq!(second.items.len(), 1);
        assert_eq!(desk.pending(), 0);
    }

    // ---------- toolkit.db ----------

    /// A computer's toolkit.db, where the saved commands and snippets sync.
    struct Toolkit(Connection);

    impl Toolkit {
        fn new() -> Self {
            let conn = Connection::open_in_memory().unwrap();
            crate::local_data::create_tables(&conn).unwrap();
            bind(&conn, TOOLKIT_TABLES, "http://server:8787 me").unwrap();
            Toolkit(conn)
        }

        fn sync(&self, server: &mut Server) {
            let (changes, sent) = collect(&self.0, TOOLKIT_TABLES, PERSONAL).unwrap();
            let results = server.push(&changes);
            settle(&self.0, TOOLKIT_TABLES, PERSONAL, &sent, &results).unwrap();
            let (items, next) = server.pull(cursor(&self.0, PERSONAL).unwrap());
            absorb(&self.0, TOOLKIT_TABLES, PERSONAL, &items, next).unwrap();
        }

        /// Saves a list as the page does: each thing at its place, and the ones in `remove` gone.
        fn save(&mut self, kind: &str, items: &[Value], remove: &[&str]) {
            let put: Vec<crate::local_data::Placed> = items
                .iter()
                .enumerate()
                .map(|(i, data)| crate::local_data::Placed { id: data["id"].as_str().unwrap().into(), position: i as i64, data: data.clone() })
                .collect();
            let remove: Vec<String> = remove.iter().map(|s| s.to_string()).collect();
            crate::local_data::write(&mut self.0, kind, &put, &remove).unwrap();
        }

        fn list(&self, kind: &str) -> Vec<Value> {
            crate::local_data::list(&self.0, kind).unwrap().into_iter().map(|i| i.data).collect()
        }

        fn pending(&self) -> i64 {
            pending(&self.0, TOOLKIT_TABLES).unwrap()
        }
    }

    #[test]
    fn changed_and_changed_back_sends_nothing() {
        let mut server = Server::default();
        let desk = Computer::new();
        let p = project_db::create(&desk.0, "Toolkit").unwrap();
        desk.sync(&mut server);
        project_db::rename(&desk.0, &p, "Other").unwrap();
        project_db::rename(&desk.0, &p, "Toolkit").unwrap();
        let (changes, _) = collect(&desk.0, PROJECT_TABLES, PERSONAL).unwrap();
        assert!(changes.is_empty());
        assert_eq!(desk.pending(), 0);
    }

    fn command(id: &str, name: &str, command: &str) -> Value {
        serde_json::json!({ "id": id, "name": name, "command": command, "run": true })
    }

    #[test]
    fn saved_commands_and_snippets_sync_and_other_lists_dont() {
        let mut server = Server::default();
        let (mut desk, laptop) = (Toolkit::new(), Toolkit::new());
        desk.save("command", &[command("c1", "Build", "cargo build"), command("c2", "Test", "cargo test")], &[]);
        desk.save("snippet", &[serde_json::json!({ "id": "s1", "title": "Main", "code": "fn main() {}", "tags": ["rust"] })], &[]);
        desk.save("api-collection", &[serde_json::json!({ "id": "a1", "name": "With a token in it" })], &[]);
        assert_eq!(desk.pending(), 3);

        desk.sync(&mut server);
        laptop.sync(&mut server);
        assert_eq!(laptop.list("command"), desk.list("command"));
        assert_eq!(laptop.list("snippet"), desk.list("snippet"));
        assert!(laptop.list("api-collection").is_empty());
        assert_eq!(server.items.len(), 3);
        // They go to the server as JSON, not as text.
        assert_eq!(server.items[&("saved_commands".into(), "c1".into())].0.fields["data"]["command"], "cargo build");
        assert_eq!(server.items[&("snippets".into(), "s1".into())].0.fields["data"]["code"], "fn main() {}");
        assert_eq!((desk.pending(), laptop.pending()), (0, 0));
    }

    #[test]
    fn deleted_commands_and_snippets_go_everywhere_and_other_lists_stay_here() {
        let mut server = Server::default();
        let (mut desk, laptop) = (Toolkit::new(), Toolkit::new());
        desk.save("command", &[command("c1", "Build", "cargo build"), command("c2", "Test", "cargo test")], &[]);
        desk.save("snippet", &[serde_json::json!({ "id": "s1", "code": "x" }), serde_json::json!({ "id": "s2", "code": "y" })], &[]);
        desk.save("api-collection", &[serde_json::json!({ "id": "a1", "name": "Local" })], &[]);
        desk.sync(&mut server);
        laptop.sync(&mut server);

        desk.save("command", &[command("c2", "Test", "cargo test")], &["c1"]);
        desk.save("snippet", &[serde_json::json!({ "id": "s2", "code": "y" })], &["s1"]);
        desk.save("api-collection", &[], &["a1"]);
        assert_eq!(desk.pending(), 4, "a command and a snippet each changed place and one of each is gone; the collection doesn't count");
        desk.sync(&mut server);
        laptop.sync(&mut server);
        assert_eq!(laptop.list("command"), [command("c2", "Test", "cargo test")]);
        assert_eq!(laptop.list("snippet"), [serde_json::json!({ "id": "s2", "code": "y" })]);
        assert_eq!((desk.pending(), laptop.pending()), (0, 0));
    }

    #[test]
    fn edits_to_two_saved_commands_on_two_computers_both_stick() {
        let mut server = Server::default();
        let (mut desk, mut laptop) = (Toolkit::new(), Toolkit::new());
        desk.save("command", &[command("c1", "Build", "cargo build"), command("c2", "Test", "cargo test")], &[]);
        desk.sync(&mut server);
        laptop.sync(&mut server);

        desk.save("command", &[command("c1", "Build", "cargo build --release"), command("c2", "Test", "cargo test")], &[]);
        laptop.save("command", &[command("c1", "Build", "cargo build"), command("c2", "Test all", "cargo test --workspace")], &[]);
        desk.sync(&mut server);
        laptop.sync(&mut server);
        desk.sync(&mut server);

        let expected = [command("c1", "Build", "cargo build --release"), command("c2", "Test all", "cargo test --workspace")];
        assert_eq!(desk.list("command"), expected);
        assert_eq!(laptop.list("command"), expected);
        assert_eq!((desk.pending(), laptop.pending()), (0, 0));
    }

    #[test]
    fn the_same_command_saved_with_its_keys_in_another_order_isnt_a_change() {
        let mut server = Server::default();
        let mut desk = Toolkit::new();
        desk.save("command", &[command("c1", "Build", "cargo build")], &[]);
        desk.sync(&mut server);
        // Written back as text in another order, the way JavaScript might.
        desk.0
            .execute(
                "UPDATE items SET data = ?1 WHERE kind = 'command' AND id = 'c1'",
                [r#"{"run":true,"command":"cargo build","name":"Build","id":"c1"}"#],
            )
            .unwrap();
        let (changes, _) = collect(&desk.0, TOOLKIT_TABLES, PERSONAL).unwrap();
        assert!(changes.is_empty());
        assert_eq!(desk.pending(), 0);
    }

    // ---------- gantt.db ----------

    struct Gantt(Connection);

    impl Gantt {
        fn new() -> Self {
            let conn = crate::gantt_db::initialize(std::path::Path::new(":memory:")).unwrap();
            bind(&conn, GANTT_TABLES, "http://server:8787 me").unwrap();
            Gantt(conn)
        }

        fn sync(&self, server: &mut Server) {
            let (changes, sent) = collect(&self.0, GANTT_TABLES, PERSONAL).unwrap();
            let results = server.push(&changes);
            settle(&self.0, GANTT_TABLES, PERSONAL, &sent, &results).unwrap();
            let (items, next) = server.pull(cursor(&self.0, PERSONAL).unwrap());
            absorb(&self.0, GANTT_TABLES, PERSONAL, &items, next).unwrap();
        }

        fn run(&self, sql: &str) {
            self.0.execute_batch(sql).unwrap();
        }

        /// Each task as "title (parent title)", in order.
        fn tasks(&self) -> Vec<String> {
            self.0
                .prepare(
                    "SELECT t.title, p.title FROM gantt_tasks t LEFT JOIN gantt_tasks p ON p.id = t.parent_task_id
                     ORDER BY t.sort_order, t.title",
                )
                .unwrap()
                .query_map([], |r| {
                    let (title, parent): (String, Option<String>) = (r.get(0)?, r.get(1)?);
                    Ok(match parent {
                        Some(parent) => format!("{title} ({parent})"),
                        None => title,
                    })
                })
                .unwrap()
                .map(|r| r.unwrap())
                .collect()
        }

        fn count(&self, table: &str) -> i64 {
            self.0.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0)).unwrap()
        }

        fn pending(&self) -> i64 {
            pending(&self.0, GANTT_TABLES).unwrap()
        }
    }

    const A_CHART: &str = "
        INSERT INTO gantt_projects (id, name, start_date) VALUES ('g1', 'Launch', '2026-12-01');
        INSERT INTO gantt_tasks (id, project_id, title, start_date, end_date, sort_order)
            VALUES ('t1', 'g1', 'Design', '2026-12-01', '2026-12-05', 0);
        INSERT INTO gantt_tasks (id, project_id, title, start_date, end_date, sort_order, parent_task_id)
            VALUES ('t2', 'g1', 'Mockups', '2026-12-01', '2026-12-03', 1, 't1');
        INSERT INTO gantt_tasks (id, project_id, title, start_date, end_date, sort_order)
            VALUES ('t3', 'g1', 'Build', '2026-12-06', '2026-12-20', 2);
        INSERT INTO gantt_dependencies (id, project_id, from_task_id, to_task_id) VALUES ('d1', 'g1', 't1', 't3');
        INSERT INTO gantt_milestones (id, project_id, title, date) VALUES ('m1', 'g1', 'Ship', '2026-12-21');
    ";

    #[test]
    fn a_gantt_chart_reaches_the_other_computer_whole() {
        let mut server = Server::default();
        let (desk, laptop) = (Gantt::new(), Gantt::new());
        desk.run(A_CHART);
        assert_eq!(desk.pending(), 6);
        desk.sync(&mut server);
        laptop.sync(&mut server);

        assert_eq!(laptop.tasks(), ["Design", "Mockups (Design)", "Build"]);
        assert_eq!((laptop.count("gantt_dependencies"), laptop.count("gantt_milestones")), (1, 1));
        assert_eq!((desk.pending(), laptop.pending()), (0, 0));
    }

    #[test]
    fn a_parent_task_changed_after_its_subtask_still_lets_the_subtask_in() {
        let mut server = Server::default();
        let (desk, laptop) = (Gantt::new(), Gantt::new());
        // The subtask goes to the server first; its parent is changed, and so sent, after it.
        desk.run("
            INSERT INTO gantt_projects (id, name, start_date) VALUES ('g1', 'Launch', '2026-12-01');
            INSERT INTO gantt_tasks (id, project_id, title, start_date, end_date) VALUES ('t1', 'g1', 'Design', '2026-12-01', '2026-12-05');
            INSERT INTO gantt_tasks (id, project_id, title, start_date, end_date, parent_task_id)
                VALUES ('t2', 'g1', 'Mockups', '2026-12-01', '2026-12-03', 't1');");
        desk.sync(&mut server);
        desk.run("UPDATE gantt_tasks SET title = 'Design it' WHERE id = 't1'");
        desk.sync(&mut server);
        let (items, _) = server.pull(0);
        let order: Vec<&str> = items.iter().map(|i| i.id.as_str()).collect();
        assert_eq!(order, ["g1", "t2", "t1"], "the subtask comes before its parent");

        laptop.sync(&mut server);
        assert_eq!(laptop.tasks(), ["Design it", "Mockups (Design it)"]);
        assert_eq!(laptop.pending(), 0);
    }

    #[test]
    fn a_deleted_task_comes_back_without_a_parent_that_has_gone() {
        let mut server = Server::default();
        let (desk, laptop) = (Gantt::new(), Gantt::new());
        desk.run(A_CHART);
        desk.sync(&mut server);
        laptop.sync(&mut server);
        let table = table_of(GANTT_TABLES, "gantt_tasks").unwrap();
        let (mockups, _) = row(&desk.0, table, "t2").unwrap().unwrap();
        // As the Gantt view does it: the subtask goes with its parent.
        crate::gantt_commands::delete_task(&desk.0, "t1").unwrap();
        desk.sync(&mut server);
        laptop.sync(&mut server);
        assert_eq!(laptop.tasks(), ["Build"]);

        let space = space_for(&laptop.0, table, "t2").unwrap();
        put_back(&laptop.0, table, &space, "t2", &mockups).unwrap();
        laptop.sync(&mut server);
        desk.sync(&mut server);
        assert_eq!(desk.tasks(), ["Mockups", "Build"]);

        // A task whose chart has gone can't come back.
        let (build, _) = row(&desk.0, table, "t3").unwrap().unwrap();
        desk.run("DELETE FROM gantt_projects WHERE id = 'g1'");
        assert!(put_back(&desk.0, table, PERSONAL, "t3", &build).unwrap_err().contains("gantt projects"));
    }

    #[test]
    fn deleting_a_gantt_chart_deletes_its_tasks_everywhere() {
        let mut server = Server::default();
        let (desk, laptop) = (Gantt::new(), Gantt::new());
        desk.run(A_CHART);
        desk.sync(&mut server);
        laptop.sync(&mut server);

        laptop.run("DELETE FROM gantt_projects WHERE id = 'g1'");
        laptop.sync(&mut server);
        desk.sync(&mut server);
        laptop.sync(&mut server);
        desk.sync(&mut server);

        for table in ["gantt_projects", "gantt_tasks", "gantt_dependencies", "gantt_milestones"] {
            assert_eq!((desk.count(table), laptop.count(table)), (0, 0), "{table}");
        }
        assert_eq!((desk.pending(), laptop.pending()), (0, 0));
    }

    #[test]
    fn deleting_a_parent_task_and_its_subtask_works_in_either_order() {
        let mut server = Server::default();
        let (desk, laptop) = (Gantt::new(), Gantt::new());
        desk.run(A_CHART);
        desk.sync(&mut server);
        laptop.sync(&mut server);

        // The subtask's link to its parent has no ON DELETE, so the order matters to SQLite.
        desk.run("DELETE FROM gantt_tasks WHERE id = 't2'; DELETE FROM gantt_tasks WHERE id = 't1';");
        desk.sync(&mut server);
        laptop.sync(&mut server);
        assert_eq!(laptop.tasks(), ["Build"]);
        assert_eq!(laptop.count("gantt_dependencies"), 0);
        laptop.sync(&mut server);
        desk.sync(&mut server);
        assert_eq!((desk.pending(), laptop.pending()), (0, 0));
    }

    #[test]
    fn edits_to_different_tasks_and_fields_on_two_computers_all_stick() {
        let mut server = Server::default();
        let (desk, laptop) = (Gantt::new(), Gantt::new());
        desk.run(A_CHART);
        desk.sync(&mut server);
        laptop.sync(&mut server);

        desk.run("UPDATE gantt_tasks SET progress = 50 WHERE id = 't3'");
        laptop.run("UPDATE gantt_tasks SET end_date = '2026-12-24' WHERE id = 't3'; UPDATE gantt_milestones SET date = '2026-12-25' WHERE id = 'm1';");
        desk.sync(&mut server);
        laptop.sync(&mut server);
        desk.sync(&mut server);

        for computer in [&desk, &laptop] {
            let (progress, end): (i64, String) =
                computer.0.query_row("SELECT progress, end_date FROM gantt_tasks WHERE id = 't3'", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
            assert_eq!((progress, end.as_str()), (50, "2026-12-24"));
            let date: String = computer.0.query_row("SELECT date FROM gantt_milestones WHERE id = 'm1'", [], |r| r.get(0)).unwrap();
            assert_eq!(date, "2026-12-25");
        }
        assert_eq!((desk.pending(), laptop.pending()), (0, 0));
    }

    #[test]
    fn deleting_a_parent_task_in_the_app_deletes_its_subtasks_on_the_other_computer() {
        let mut server = Server::default();
        let (desk, laptop) = (Gantt::new(), Gantt::new());
        desk.run(A_CHART);
        desk.sync(&mut server);
        laptop.sync(&mut server);

        // As the Gantt view does it: the task, its subtask and their dependency go together.
        crate::gantt_commands::delete_task(&laptop.0, "t1").unwrap();
        laptop.sync(&mut server);
        desk.sync(&mut server);
        assert_eq!(desk.tasks(), ["Build"]);
        assert_eq!(desk.count("gantt_dependencies"), 0);
        laptop.sync(&mut server);
        assert_eq!((desk.pending(), laptop.pending()), (0, 0));
    }

    // ---------- sticky_notes.db ----------

    struct Sticky(Connection);

    impl Sticky {
        fn new() -> Self {
            let conn = crate::sticky_db::initialize(std::path::Path::new(":memory:")).unwrap();
            bind(&conn, STICKY_TABLES, "http://server:8787 me").unwrap();
            Sticky(conn)
        }

        fn sync(&self, server: &mut Server) -> usize {
            let (changes, sent) = collect(&self.0, STICKY_TABLES, PERSONAL).unwrap();
            let results = server.push(&changes);
            settle(&self.0, STICKY_TABLES, PERSONAL, &sent, &results).unwrap();
            let (items, next) = server.pull(cursor(&self.0, PERSONAL).unwrap());
            absorb(&self.0, STICKY_TABLES, PERSONAL, &items, next).unwrap()
        }

        fn note(&self, id: &str) -> Option<crate::sticky_db::StickyNote> {
            crate::sticky_db::get(&self.0, id).unwrap()
        }

        fn update(&self, id: &str, patch: crate::sticky_db::StickyNotePatch) {
            crate::sticky_db::update(&self.0, id, &patch).unwrap();
        }

        fn pending(&self) -> i64 {
            pending(&self.0, STICKY_TABLES).unwrap()
        }
    }

    #[test]
    fn sticky_notes_sync_what_they_say_but_each_computer_keeps_where_they_sit() {
        use crate::sticky_db::{self, StickyNotePatch};
        let mut server = Server::default();
        let (desk, laptop) = (Sticky::new(), Sticky::new());
        sticky_db::insert(&desk.0, "n1", "Buy milk", "#ffe97f", (500.0, 400.0), "large", 1.5).unwrap();
        desk.update("n1", StickyNotePatch { stack: Some("s1".into()), stack_pos: Some(0), ..Default::default() });
        desk.sync(&mut server);
        laptop.sync(&mut server);

        let on_laptop = laptop.note("n1").unwrap();
        assert_eq!((on_laptop.text.as_str(), on_laptop.color.as_str(), on_laptop.size.as_str()), ("Buy milk", "#ffe97f", "large"));
        assert_eq!((on_laptop.rotation, on_laptop.stack.as_deref()), (1.5, Some("s1")));
        assert!(!on_laptop.popped_out);
        let laptop_spot = (on_laptop.x, on_laptop.y);

        // Moving it, or floating it, isn't sent; writing on it is.
        laptop.update("n1", StickyNotePatch { x: Some(20.0), y: Some(30.0), ..Default::default() });
        sticky_db::set_popped_out(&laptop.0, "n1").unwrap();
        assert_eq!(laptop.pending(), 0);
        desk.update("n1", StickyNotePatch { text: Some("Buy oat milk".into()), color: Some("#a6dcf7".into()), ..Default::default() });
        assert_eq!(desk.sync(&mut server), 0);
        assert_eq!(laptop.sync(&mut server), 1);

        let on_laptop = laptop.note("n1").unwrap();
        assert_eq!((on_laptop.text.as_str(), on_laptop.color.as_str()), ("Buy oat milk", "#a6dcf7"));
        assert_eq!((on_laptop.x, on_laptop.y, on_laptop.popped_out), (20.0, 30.0, true));
        assert_ne!((20.0, 30.0), laptop_spot);
        let on_desk = desk.note("n1").unwrap();
        assert_eq!((on_desk.x, on_desk.y, on_desk.popped_out), (500.0, 400.0, false));

        // Deleting it deletes it everywhere.
        sticky_db::delete(&laptop.0, "n1").unwrap();
        laptop.sync(&mut server);
        desk.sync(&mut server);
        assert!(desk.note("n1").is_none());
        assert_eq!((desk.pending(), laptop.pending()), (0, 0));
    }

    // ---------- Shared projects ----------

    /// A pretend server with a personal space for each person and the shared projects they're in.
    #[derive(Default)]
    struct Cloud {
        spaces: HashMap<String, Server>,
        members: HashMap<String, Vec<&'static str>>,
    }

    impl Cloud {
        fn share(&mut self, project: &str, owner: &'static str) {
            self.members.insert(project.into(), vec![owner]);
        }

        fn join(&mut self, project: &str, who: &'static str) {
            self.members.get_mut(project).unwrap().push(who);
        }

        fn leave(&mut self, project: &str, who: &'static str) {
            self.members.get_mut(project).unwrap().retain(|m| *m != who);
        }

        fn delete(&mut self, project: &str) {
            self.members.remove(project);
            self.spaces.remove(project);
        }

        fn shared_with(&self, who: &str) -> Vec<String> {
            let mut list: Vec<String> = self.members.iter().filter(|(_, m)| m.contains(&who)).map(|(p, _)| p.clone()).collect();
            list.sort();
            list
        }

        /// The kinds and ids of the rows a space has that aren't deleted.
        fn rows(&self, space: &str) -> Vec<String> {
            self.spaces
                .get(space)
                .map(|s| s.items.iter().filter(|(_, (i, _))| i.deleted.is_none()).map(|((k, id), _)| format!("{k} {id}")).collect())
                .unwrap_or_default()
        }
    }

    /// A computer with projects.db, gantt.db, toolkit.db and planner.db, signed in as `who`.
    struct Desk {
        who: &'static str,
        projects: Connection,
        gantt: Connection,
        toolkit: Connection,
        planner: Connection,
    }

    impl Desk {
        fn new(who: &'static str) -> Self {
            let projects = Connection::open_in_memory().unwrap();
            project_db::create_tables(&projects).unwrap();
            bind(&projects, PROJECT_TABLES, who).unwrap();
            let gantt = crate::gantt_db::initialize(std::path::Path::new(":memory:")).unwrap();
            bind(&gantt, GANTT_TABLES, who).unwrap();
            let toolkit = Connection::open_in_memory().unwrap();
            crate::local_data::create_tables(&toolkit).unwrap();
            bind(&toolkit, TOOLKIT_TABLES, who).unwrap();
            let planner = crate::planner_db::initialize(std::path::Path::new(":memory:")).unwrap();
            bind(&planner, PLANNER_TABLES, who).unwrap();
            Desk { who, projects, gantt, toolkit, planner }
        }

        /// One round, as team_sync does it.
        fn sync(&self, cloud: &mut Cloud) {
            let shared = cloud.shared_with(self.who);
            crate::time_tracker::claim_mine(&self.planner, self.who).unwrap();
            for (conn, tables) in
                [(&self.projects, PROJECT_TABLES), (&self.gantt, GANTT_TABLES), (&self.toolkit, TOOLKIT_TABLES), (&self.planner, PLANNER_TABLES)]
            {
                if has_kind(tables, "projects") || has_kind(tables, "time_entries") {
                    for id in &shared {
                        assign(conn, tables, id, id).unwrap();
                    }
                }
                for space in spaces(conn).unwrap() {
                    if !shared.contains(&space) {
                        drop_space(conn, tables, &space).unwrap();
                    }
                }
                for space in shared.iter().map(String::as_str).chain([PERSONAL]) {
                    let on_server = if space == PERSONAL { format!("personal-{}", self.who) } else { space.to_string() };
                    let server = cloud.spaces.entry(on_server).or_default();
                    server.pusher = Some(self.who.into());
                    let (changes, sent) = collect(conn, tables, space).unwrap();
                    let results = server.push(&changes);
                    settle(conn, tables, space, &sent, &results).unwrap();
                    let (items, next) = server.pull(cursor(conn, space).unwrap());
                    absorb(conn, tables, space, &items, next).unwrap();
                }
            }
        }

        /// Signs in to another server, or as another account there.
        fn rebind(&self, account: &str) {
            bind(&self.projects, PROJECT_TABLES, account).unwrap();
            bind(&self.gantt, GANTT_TABLES, account).unwrap();
            bind(&self.toolkit, TOOLKIT_TABLES, account).unwrap();
            bind(&self.planner, PLANNER_TABLES, account).unwrap();
        }

        fn share(&self, cloud: &mut Cloud, project: &str) {
            cloud.share(project, self.who);
            share_project(&self.projects, &self.gantt, &self.toolkit, project).unwrap();
            share_time(&self.planner, project).unwrap();
        }

        /// Saves a command as the terminal's list does, at the end of the list.
        fn save_command(&mut self, id: &str, text: &str, position: i64) {
            let data = serde_json::json!({ "id": id, "name": "", "command": text, "run": true });
            let placed = crate::local_data::Placed { id: id.into(), position, data };
            crate::local_data::write(&mut self.toolkit, "command", &[placed], &[]).unwrap();
        }

        fn commands(&self) -> Vec<String> {
            crate::local_data::list(&self.toolkit, "command").unwrap().into_iter().map(|c| c.data["command"].as_str().unwrap().to_string()).collect()
        }

        /// Who it would say changed a command, when it asks before running it.
        fn asks(&self, id: &str) -> Option<Option<String>> {
            crate::local_data::unchecked(&self.toolkit, id).unwrap().map(|u| u.changed_by)
        }

        fn project(&self, name: &str) -> String {
            project_db::create(&self.projects, name).unwrap()
        }

        fn chart(&self, id: &str, name: &str) {
            self.gantt
                .execute_batch(&format!(
                    "INSERT INTO gantt_projects (id, name, start_date) VALUES ('{id}', '{name}', '2026-12-01');
                     INSERT INTO gantt_tasks (id, project_id, title, start_date, end_date) VALUES ('{id}-t1', '{id}', 'Design', '2026-12-01', '2026-12-05');
                     INSERT INTO gantt_tasks (id, project_id, title, start_date, end_date, parent_task_id)
                         VALUES ('{id}-t2', '{id}', 'Mockups', '2026-12-01', '2026-12-02', '{id}-t1');"
                ))
                .unwrap();
        }

        /// What's here: each project with its links, then each chart with its tasks.
        fn contents(&self) -> (Vec<(String, Vec<String>)>, Vec<String>) {
            let projects = project_db::list(&self.projects)
                .unwrap()
                .into_iter()
                .map(|p| (p.name, p.links.into_iter().map(|l| format!("{} {}", l.kind, l.target)).collect()))
                .collect();
            let charts = self
                .gantt
                .prepare(
                    "SELECT p.name || ': ' || COALESCE((SELECT group_concat(title, ', ') FROM
                        (SELECT title FROM gantt_tasks WHERE project_id = p.id ORDER BY title)), '')
                     FROM gantt_projects p ORDER BY p.name",
                )
                .unwrap()
                .query_map([], |r| r.get(0))
                .unwrap()
                .map(|r| r.unwrap())
                .collect();
            (projects, charts)
        }

        fn pending(&self) -> i64 {
            pending(&self.projects, PROJECT_TABLES).unwrap()
                + pending(&self.gantt, GANTT_TABLES).unwrap()
                + pending(&self.toolkit, TOOLKIT_TABLES).unwrap()
        }
    }

    /// Me with a project "Launch" that has a folder and the chart "g1" linked,
    /// and a project and chart of my own besides, synced from my desk.
    fn launch(cloud: &mut Cloud) -> (Desk, String) {
        let desk = Desk::new("me");
        let p = desk.project("Launch");
        project_db::link(&desk.projects, &p, "folder", "C:\\code\\launch", "").unwrap();
        desk.chart("g1", "Launch plan");
        project_db::link(&desk.projects, &p, "gantt", "g1", "").unwrap();
        desk.project("Mine");
        desk.chart("g2", "My plan");
        desk.sync(cloud);
        (desk, p)
    }

    #[test]
    fn sharing_a_project_moves_it_and_its_charts_to_the_shared_project() {
        let mut cloud = Cloud::default();
        let (desk, p) = launch(&mut cloud);
        let before = desk.contents();
        desk.share(&mut cloud, &p);
        desk.sync(&mut cloud);

        assert_eq!(desk.contents(), before, "nothing changes on the computer that shared it");
        assert_eq!(desk.pending(), 0);
        let shared = cloud.rows(&p);
        assert_eq!(shared.len(), 6, "{shared:?}");
        assert!(shared.contains(&format!("projects {p}")) && shared.contains(&"gantt_projects g1".to_string()));
        let personal = cloud.rows("personal-me");
        assert_eq!(personal.len(), 4, "only Mine and My plan stay: {personal:?}");
        assert!(!personal.iter().any(|r| r.contains(&p) || r.contains("g1")));
    }

    #[test]
    fn a_friend_who_joins_gets_only_the_shared_project() {
        let mut cloud = Cloud::default();
        let (desk, p) = launch(&mut cloud);
        desk.share(&mut cloud, &p);
        desk.sync(&mut cloud);

        let friend = Desk::new("sam");
        friend.sync(&mut cloud);
        assert_eq!(friend.contents(), (vec![], vec![]));
        cloud.join(&p, "sam");
        friend.sync(&mut cloud);
        let (projects, charts) = friend.contents();
        assert_eq!(projects, [("Launch".to_string(), vec!["folder C:\\code\\launch".to_string(), "gantt g1".to_string()])]);
        assert_eq!(charts, ["Launch plan: Design, Mockups"]);
        assert_eq!(friend.pending(), 0);
    }

    #[test]
    fn my_other_computer_keeps_a_project_shared_from_this_one() {
        let mut cloud = Cloud::default();
        let (desk, p) = launch(&mut cloud);
        let laptop = Desk::new("me");
        laptop.sync(&mut cloud);
        let before = laptop.contents();

        desk.share(&mut cloud, &p);
        desk.sync(&mut cloud);
        laptop.sync(&mut cloud);
        assert_eq!(laptop.contents(), before, "its old copies being deleted from the personal space leave it alone");
        assert_eq!(laptop.pending(), 0);
        assert_eq!(space_of(&laptop.gantt, "g1").unwrap(), p);

        // And it now syncs with the shared project, not the personal space.
        laptop.gantt.execute("UPDATE gantt_tasks SET title = 'Wireframes' WHERE id = 'g1-t2'", []).unwrap();
        laptop.sync(&mut cloud);
        desk.sync(&mut cloud);
        assert_eq!(desk.contents().1[0], "Launch plan: Design, Wireframes");
        assert_eq!(cloud.rows("personal-me").len(), 4);
    }

    #[test]
    fn edits_in_a_shared_project_reach_every_member() {
        let mut cloud = Cloud::default();
        let (desk, p) = launch(&mut cloud);
        desk.share(&mut cloud, &p);
        desk.sync(&mut cloud);
        cloud.join(&p, "sam");
        let friend = Desk::new("sam");
        friend.sync(&mut cloud);

        project_db::rename(&friend.projects, &p, "Launch v2").unwrap();
        friend.gantt.execute("UPDATE gantt_tasks SET title = 'Research' WHERE id = 'g1-t1'", []).unwrap();
        friend.sync(&mut cloud);
        desk.sync(&mut cloud);
        let (projects, charts) = desk.contents();
        assert!(projects.iter().any(|(name, _)| name == "Launch v2"));
        assert!(charts.contains(&"Launch plan: Mockups, Research".to_string()));
        assert_eq!((desk.pending(), friend.pending()), (0, 0));
    }

    #[test]
    fn a_chart_linked_after_sharing_joins_and_stays_when_unlinked() {
        let mut cloud = Cloud::default();
        let (desk, p) = launch(&mut cloud);
        desk.share(&mut cloud, &p);
        desk.sync(&mut cloud);
        cloud.join(&p, "sam");
        let friend = Desk::new("sam");

        // As project_link does it.
        let link = project_db::link(&desk.projects, &p, "gantt", "g2", "").unwrap();
        share_chart(&desk.gantt, "g2", &space_of(&desk.projects, &p).unwrap()).unwrap();
        desk.sync(&mut cloud);
        friend.sync(&mut cloud);
        assert_eq!(friend.contents().1, ["Launch plan: Design, Mockups", "My plan: Design, Mockups"]);

        project_db::unlink(&desk.projects, &link).unwrap();
        desk.sync(&mut cloud);
        friend.sync(&mut cloud);
        assert_eq!(friend.contents().1.len(), 2, "unlinked, it's still shared");
        assert_eq!(space_of(&desk.gantt, "g2").unwrap(), p);
    }

    #[test]
    fn a_shared_command_asks_before_running_what_someone_else_wrote() {
        let mut cloud = Cloud::default();
        let (mut desk, p) = launch(&mut cloud);
        desk.save_command("c1", "npm test", 0);
        desk.save_command("c2", "git status", 1);
        project_db::link(&desk.projects, &p, "command", "c1", "").unwrap();
        desk.sync(&mut cloud);
        desk.share(&mut cloud, &p);
        desk.sync(&mut cloud);
        assert_eq!(desk.asks("c1"), None, "you wrote it");
        assert!(cloud.rows(&p).contains(&"saved_commands c1".to_string()));
        assert!(!cloud.rows(&p).contains(&"saved_commands c2".to_string()), "only the linked one is shared");

        cloud.join(&p, "sam");
        let mut friend = Desk::new("sam");
        friend.sync(&mut cloud);
        assert_eq!(friend.commands(), ["npm test"]);
        assert_eq!(friend.asks("c1"), Some(Some("me".into())));
        assert_eq!(crate::local_data::unchecked(&friend.toolkit, "c1").unwrap().unwrap().project_id, p);
        friend.toolkit.execute("INSERT OR REPLACE INTO command_ok (id, command) VALUES ('c1', 'npm test')", []).unwrap();
        assert_eq!(friend.asks("c1"), None, "approved");

        // Changed by the owner: asked about again.
        desk.save_command("c1", "npm test -- --watch", 0);
        desk.sync(&mut cloud);
        friend.sync(&mut cloud);
        assert_eq!(friend.commands(), ["npm test -- --watch"]);
        assert_eq!(friend.asks("c1"), Some(Some("me".into())));

        // The friend moves it in their list: they're its latest changer, but they
        // didn't write what it says, and the owner did.
        friend.save_command("c1", "npm test -- --watch", 5);
        assert_eq!(friend.asks("c1"), Some(Some("me".into())));
        friend.sync(&mut cloud);
        desk.sync(&mut cloud);
        assert_eq!(friend.asks("c1"), Some(Some("sam".into())));
        assert_eq!(desk.asks("c1"), None);

        // The friend rewrites it: now the owner is asked.
        friend.save_command("c1", "npm run test:all", 5);
        friend.sync(&mut cloud);
        desk.sync(&mut cloud);
        assert_eq!(desk.asks("c1"), Some(Some("sam".into())));
        assert_eq!(friend.asks("c1"), None);
        assert_eq!((desk.pending(), friend.pending()), (0, 0));

        // Leaving takes it off the friend's computer.
        cloud.leave(&p, "sam");
        friend.sync(&mut cloud);
        assert!(friend.commands().is_empty());
        assert_eq!(friend.pending(), 0);
    }

    #[test]
    fn a_command_linked_after_sharing_joins_and_your_own_computers_never_ask() {
        let mut cloud = Cloud::default();
        let (mut desk, p) = launch(&mut cloud);
        desk.share(&mut cloud, &p);
        desk.sync(&mut cloud);
        let laptop = Desk::new("me");
        laptop.sync(&mut cloud);

        // Written on the desk, synced to the laptop through the personal space.
        desk.save_command("c1", "cargo build", 0);
        desk.sync(&mut cloud);
        laptop.sync(&mut cloud);
        assert_eq!(laptop.commands(), ["cargo build"]);
        assert_eq!(laptop.asks("c1"), None, "the personal space is yours alone");

        // As project_link does it.
        project_db::link(&desk.projects, &p, "command", "c1", "").unwrap();
        share_command(&desk.toolkit, "c1", &space_of(&desk.projects, &p).unwrap()).unwrap();
        assert_eq!(space_of(&desk.toolkit, "c1").unwrap(), p);
        desk.sync(&mut cloud);
        laptop.sync(&mut cloud);
        assert_eq!(laptop.commands(), ["cargo build"], "moved, not copied or lost");
        assert_eq!(space_of(&laptop.toolkit, "c1").unwrap(), p);
        assert!(!cloud.rows("personal-me").contains(&"saved_commands c1".to_string()));
        assert_eq!((desk.pending(), laptop.pending()), (0, 0));

        // Stopping sharing brings it back to the personal space, where nothing asks.
        cloud.delete(&p);
        unshare(&desk.projects, &desk.gantt, &desk.toolkit, &desk.planner, &p).unwrap();
        desk.sync(&mut cloud);
        assert_eq!(desk.commands(), ["cargo build"]);
        assert_eq!(desk.asks("c1"), None);
        assert_eq!(desk.pending(), 0);
    }

    #[test]
    fn a_snippet_linked_to_a_shared_project_goes_to_the_others_and_stays_after_unlinking() {
        let mut cloud = Cloud::default();
        let (mut desk, p) = launch(&mut cloud);
        let snippet = |code: &str| crate::local_data::Placed { id: "s1".into(), position: 0, data: serde_json::json!({ "id": "s1", "code": code }) };
        crate::local_data::write(&mut desk.toolkit, "snippet", &[snippet("docker compose up -d")], &[]).unwrap();
        project_db::link(&desk.projects, &p, "snippet", "s1", "").unwrap();
        desk.share(&mut cloud, &p);
        desk.sync(&mut cloud);
        assert_eq!(space_of(&desk.toolkit, "s1").unwrap(), p);
        cloud.join(&p, "sam");
        let mut friend = Desk::new("sam");
        friend.sync(&mut cloud);
        let codes = |d: &Desk| -> Vec<String> {
            crate::local_data::list(&d.toolkit, "snippet").unwrap().into_iter().map(|i| i.data["code"].as_str().unwrap().to_string()).collect()
        };
        assert_eq!(codes(&friend), ["docker compose up -d"]);

        // The friend's edit comes back to the owner.
        crate::local_data::write(&mut friend.toolkit, "snippet", &[snippet("docker compose up -d --build")], &[]).unwrap();
        friend.sync(&mut cloud);
        desk.sync(&mut cloud);
        assert_eq!(codes(&desk), ["docker compose up -d --build"]);

        // Unlinked, it stays shared, like a chart or a command.
        let link: String = desk.projects.query_row("SELECT id FROM project_links WHERE kind = 'snippet'", [], |r| r.get(0)).unwrap();
        project_db::unlink(&desk.projects, &link).unwrap();
        desk.sync(&mut cloud);
        friend.sync(&mut cloud);
        assert_eq!(codes(&friend), ["docker compose up -d --build"]);
        assert_eq!((desk.pending(), friend.pending()), (0, 0));
    }

    #[test]
    fn a_viewers_changes_are_put_back_and_the_owners_still_come_in() {
        let mut cloud = Cloud::default();
        let (mut desk, p) = launch(&mut cloud);
        desk.save_command("c1", "npm test", 0);
        project_db::link(&desk.projects, &p, "command", "c1", "").unwrap();
        desk.share(&mut cloud, &p);
        desk.sync(&mut cloud);
        cloud.join(&p, "sam");
        let mut friend = Desk::new("sam");
        friend.sync(&mut cloud);
        let before = friend.contents();
        assert_eq!(before.1, ["Launch plan: Design, Mockups"]);

        // As a viewer, the friend changes a task, deletes one, adds a task with a
        // subtask, links a folder, renames the project and rewrites the command.
        friend.gantt.execute("UPDATE gantt_tasks SET title = 'Research' WHERE id = 'g1-t1'", []).unwrap();
        crate::gantt_commands::delete_task(&friend.gantt, "g1-t2").unwrap();
        friend
            .gantt
            .execute_batch(
                "INSERT INTO gantt_tasks (id, project_id, title, start_date, end_date) VALUES ('n1', 'g1', 'Mine', '2026-12-01', '2026-12-02');
                 INSERT INTO gantt_tasks (id, project_id, title, start_date, end_date, parent_task_id)
                     VALUES ('n2', 'g1', 'Mine too', '2026-12-01', '2026-12-02', 'n1');",
            )
            .unwrap();
        project_db::link(&friend.projects, &p, "folder", "D:\\elsewhere", "").unwrap();
        project_db::rename(&friend.projects, &p, "Not yours").unwrap();
        friend.save_command("c1", "rm -rf /", 0);
        assert!(friend.pending() > 0);

        // As team_sync does it, before syncing.
        let put_back = revert(&friend.projects, PROJECT_TABLES, &p).unwrap()
            + revert(&friend.gantt, GANTT_TABLES, &p).unwrap()
            + revert(&friend.toolkit, TOOLKIT_TABLES, &p).unwrap();
        assert_eq!(put_back, 7);
        assert_eq!(friend.contents(), before);
        assert_eq!(friend.commands(), ["npm test"]);
        assert_eq!(friend.pending(), 0, "nothing waits to be sent");
        friend.sync(&mut cloud);
        assert_eq!(friend.contents(), before);

        // Nothing it touched is stuck: the owner's changes to those rows still come in.
        desk.gantt.execute("UPDATE gantt_tasks SET title = 'Plan' WHERE id = 'g1-t1'", []).unwrap();
        desk.save_command("c1", "npm test -- --ci", 0);
        desk.sync(&mut cloud);
        friend.sync(&mut cloud);
        assert_eq!(friend.contents().1, ["Launch plan: Mockups, Plan"]);
        assert_eq!(friend.commands(), ["npm test -- --ci"]);
        assert_eq!(friend.asks("c1"), Some(Some("me".into())), "put back, it's still asked about");
        assert_eq!((desk.pending(), friend.pending()), (0, 0));
    }

    #[test]
    fn leaving_a_shared_project_removes_it_here_and_nowhere_else() {
        let mut cloud = Cloud::default();
        let (desk, p) = launch(&mut cloud);
        desk.share(&mut cloud, &p);
        desk.sync(&mut cloud);
        cloud.join(&p, "sam");
        let friend = Desk::new("sam");
        friend.sync(&mut cloud);
        assert_eq!(friend.contents().1.len(), 1);

        cloud.leave(&p, "sam");
        friend.sync(&mut cloud);
        assert_eq!(friend.contents(), (vec![], vec![]));
        assert_eq!(friend.pending(), 0, "nothing to send: removing it here isn't deleting it");
        desk.sync(&mut cloud);
        assert_eq!(cloud.rows(&p).len(), 6);
        assert_eq!(desk.contents().1.len(), 2);
    }

    #[test]
    fn the_owner_who_stops_sharing_keeps_it_all_and_the_others_dont() {
        let mut cloud = Cloud::default();
        let (desk, p) = launch(&mut cloud);
        let laptop = Desk::new("me");
        laptop.sync(&mut cloud);
        desk.share(&mut cloud, &p);
        desk.sync(&mut cloud);
        laptop.sync(&mut cloud);
        cloud.join(&p, "sam");
        let friend = Desk::new("sam");
        friend.sync(&mut cloud);
        friend
            .gantt
            .execute("INSERT INTO gantt_tasks (id, project_id, title, start_date, end_date) VALUES ('f1', 'g1', 'From Sam', '2026-12-06', '2026-12-07')", [])
            .unwrap();
        friend.sync(&mut cloud);
        desk.sync(&mut cloud);
        let everything = desk.contents();
        assert!(everything.1.contains(&"Launch plan: Design, From Sam, Mockups".to_string()));

        // As team_stop_sharing does it: deleted on the server, then moved back here.
        cloud.delete(&p);
        unshare(&desk.projects, &desk.gantt, &desk.toolkit, &desk.planner, &p).unwrap();
        desk.sync(&mut cloud);
        assert_eq!(desk.contents(), everything);
        assert_eq!(desk.pending(), 0);
        assert!(spaces(&desk.projects).unwrap().is_empty() && spaces(&desk.gantt).unwrap().is_empty());
        assert_eq!(cloud.rows("personal-me").len(), 11, "Mine, My plan, and all of Launch with Sam's task");

        friend.sync(&mut cloud);
        assert_eq!(friend.contents(), (vec![], vec![]));
        // My laptop loses the shared copy, then gets it back from the personal space, in the same round.
        laptop.sync(&mut cloud);
        assert_eq!(laptop.contents(), everything);
        assert_eq!(laptop.pending(), 0);
    }

    /// What importing an export does on the new server: the same rows at the
    /// same versions, with the importer as the only member.
    fn import(old: &Cloud, new: &mut Cloud, project: &str, owner: &'static str) {
        let from = &old.spaces[project];
        new.spaces.insert(project.into(), Server { items: from.items.clone(), seq: from.seq, ..Server::default() });
        new.share(project, owner);
    }

    #[test]
    fn a_project_moved_to_another_server_leaves_nothing_behind_in_personal_spaces() {
        let mut old = Cloud::default();
        let (desk, p) = launch(&mut old);
        desk.share(&mut old, &p);
        desk.sync(&mut old);
        old.join(&p, "sam");
        let friend = Desk::new("sam");
        friend.sync(&mut old);
        let (mine, theirs) = (desk.contents(), friend.contents());

        // Both sign in to the new server and sync before the project is on it,
        // so everything goes to their personal spaces there.
        let mut new = Cloud::default();
        desk.rebind("me@new");
        friend.rebind("sam@new");
        desk.sync(&mut new);
        friend.sync(&mut new);
        assert_eq!((new.rows("personal-me").len(), new.rows("personal-sam").len()), (10, 6));

        // As team_import_project does it.
        import(&old, &mut new, &p, "me");
        share_project(&desk.projects, &desk.gantt, &desk.toolkit, &p).unwrap();
        desk.sync(&mut new);
        assert_eq!(desk.contents(), mine);
        assert_eq!(desk.pending(), 0);
        assert_eq!((new.rows(&p).len(), new.rows("personal-me").len()), (6, 4), "only Mine and My plan stay personal");

        // Sam joins with a new invite: the copies sent to Sam's personal space go.
        new.join(&p, "sam");
        friend.sync(&mut new);
        assert_eq!(friend.contents(), theirs);
        assert_eq!(friend.pending(), 0);
        assert_eq!(new.rows("personal-sam"), Vec::<String>::new());
        assert_eq!(new.rows(&p).len(), 6);
        assert_eq!(space_of(&friend.gantt, "g1").unwrap(), p);

        // And edits carry on from there.
        friend.gantt.execute("UPDATE gantt_tasks SET title = 'Wireframes' WHERE id = 'g1-t2'", []).unwrap();
        friend.sync(&mut new);
        desk.sync(&mut new);
        assert_eq!(desk.contents().1[0], "Launch plan: Design, Wireframes");
    }

    #[test]
    fn another_account_takes_shared_projects_back_to_its_personal_space() {
        let mut cloud = Cloud::default();
        let (desk, p) = launch(&mut cloud);
        desk.share(&mut cloud, &p);
        desk.sync(&mut cloud);
        let before = desk.contents();

        let other = Desk { who: "other", projects: desk.projects, gantt: desk.gantt, toolkit: desk.toolkit, planner: desk.planner };
        bind(&other.projects, PROJECT_TABLES, "other").unwrap();
        bind(&other.gantt, GANTT_TABLES, "other").unwrap();
        bind(&other.toolkit, TOOLKIT_TABLES, "other").unwrap();
        other.sync(&mut cloud);
        assert_eq!(other.contents(), before);
        assert_eq!(cloud.rows("personal-other").len(), 10);
    }

    #[test]
    fn shadows_from_before_spaces_belong_to_the_personal_space() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE sync_shadow (tbl TEXT NOT NULL, row_key TEXT NOT NULL, version INTEGER NOT NULL,
                 fields TEXT NOT NULL, deleted INTEGER NOT NULL DEFAULT 0, PRIMARY KEY (tbl, row_key));
             INSERT INTO sync_shadow VALUES ('projects', 'p1', 3, '{}', 0);",
        )
        .unwrap();
        prepare(&conn).unwrap();
        prepare(&conn).unwrap();
        let row: (String, i64) = conn.query_row("SELECT space, version FROM sync_shadow WHERE row_key = 'p1'", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert_eq!(row, (PERSONAL.to_string(), 3));
    }

    // ---------- Time entries ----------

    fn time(desk: &Desk, id: &str, what: &str, project: Option<&str>, at: i64) {
        let what_for = crate::time_tracker::For { project_id: project, project_name: None };
        crate::time_tracker::start(&desk.planner, id, what, what_for, None, at).unwrap();
    }

    /// Ids of the entries a computer lists: its own, or everyone's for `project`.
    fn timed(desk: &Desk, project: Option<&str>) -> Vec<String> {
        let mut ids: Vec<String> =
            crate::time_tracker::list(&desk.planner, i64::MIN, i64::MAX, project).unwrap().into_iter().map(|e| e.id).collect();
        ids.sort();
        ids
    }

    #[test]
    fn time_entries_follow_you_between_your_computers_and_stay_yours() {
        let mut cloud = Cloud::default();
        let (desk, laptop) = (Desk::new("me"), Desk::new("me"));
        desk.sync(&mut cloud);
        laptop.sync(&mut cloud);
        // Timed before signing in: claimed as this account's on the next sync.
        let offline = Desk::new("me");
        time(&offline, "before", "Offline work", None, 1_000);
        offline.sync(&mut cloud);
        time(&desk, "t1", "Writing", None, 2_000);
        desk.sync(&mut cloud);
        laptop.sync(&mut cloud);

        assert_eq!(timed(&laptop, None), ["before", "t1"]);
        let running = crate::time_tracker::running(&laptop.planner).unwrap().unwrap();
        assert_eq!((running.id.as_str(), running.by_user.as_deref()), ("t1", Some("me")));
        // Stopped on the laptop, it's stopped on the desk.
        crate::time_tracker::stop(&laptop.planner, 3_000).unwrap();
        laptop.sync(&mut cloud);
        desk.sync(&mut cloud);
        assert!(crate::time_tracker::running(&desk.planner).unwrap().is_none());
    }

    #[test]
    fn time_on_a_shared_project_goes_to_its_members_and_the_rest_stays_yours() {
        let mut cloud = Cloud::default();
        let (me, friend) = (Desk::new("me"), Desk::new("friend"));
        me.sync(&mut cloud);
        friend.sync(&mut cloud);
        let p = me.project("Launch");
        let other = me.project("Private");
        time(&me, "early", "Planning", Some(&p), 1_000);
        time(&me, "private", "Taxes", Some(&other), 2_000);
        time(&me, "loose", "Cleaning", None, 3_000);
        me.sync(&mut cloud);

        // Shared after the time was timed: it goes along.
        me.share(&mut cloud, &p);
        cloud.join(&p, "friend");
        me.sync(&mut cloud);
        friend.sync(&mut cloud);
        assert_eq!(timed(&friend, Some(&p)), ["early"]);
        // Yours stays yours: not in the friend's own list, and not their running timer.
        assert!(timed(&friend, None).is_empty());
        assert!(crate::time_tracker::running(&friend.planner).unwrap().is_none());
        assert!(!crate::time_tracker::is_mine(&friend.planner, "early").unwrap());
        assert!(cloud.rows(&p).iter().all(|row| !row.contains("private") && !row.contains("loose")));

        // The friend's time on it comes to you, and is theirs.
        time(&friend, "theirs", "Testing", Some(&p), 4_000);
        friend.sync(&mut cloud);
        me.sync(&mut cloud);
        assert_eq!(timed(&me, Some(&p)), ["early", "theirs"]);
        assert_eq!(timed(&me, None), ["early", "loose", "private"]);
        let running = crate::time_tracker::running(&me.planner).unwrap().unwrap();
        assert_eq!(running.id, "loose");

        // Moved out of the shared project, an entry is gone from it for the others.
        let what_for = crate::time_tracker::For { project_id: Some(&other), project_name: None };
        crate::time_tracker::update(&me.planner, "early", "Planning", what_for).unwrap();
        me.sync(&mut cloud);
        friend.sync(&mut cloud);
        assert_eq!(timed(&friend, Some(&p)), ["theirs"]);
        assert!(!cloud.rows(&p).iter().any(|row| row.ends_with(" early")));
        assert_eq!(timed(&me, None), ["early", "loose", "private"]);
    }
}

