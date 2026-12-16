//! Projects: a name, and links to what belongs to it. A project isn't a folder of its
//! own; it ties together folders, and later Gantt projects, Vault nodes, snippets,
//! database connections and containers, which stay where they are.
//!
//! A link is a kind and a target: for a folder, its path. One folder can be the main
//! one, which the terminal, File Manager, Editor and Git start in.
//!
//! Projects and their links sync between computers (see team_sync.rs), but a folder
//! may be somewhere else on each computer. So a computer can keep its own path for a
//! folder link in `local_paths`, which isn't synced: the link shows that path here,
//! and keeps the shared one everywhere else.

use rusqlite::{params, Connection, OptionalExtension, Result};
use serde::Serialize;
use std::path::Path;
use std::sync::Mutex;
use tauri::State;
use uuid::Uuid;

pub struct ProjectDb(pub Mutex<Connection>);

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ProjectLink {
    pub id: String,
    pub kind: String,
    /// A folder's path on this computer, or the id of what's linked.
    pub target: String,
    /// What to call it, when its target isn't enough, like a Gantt project's name.
    pub label: String,
    pub main: bool,
    /// For a folder: the path the project has on other computers, when this
    /// computer uses its own path for it. `None` when it uses the shared one.
    pub shared_target: Option<String>,
    /// For a folder: it isn't on this computer (at `target`).
    pub missing: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct Project {
    pub id: String,
    pub name: String,
    /// Milliseconds since 1970.
    pub created: i64,
    pub links: Vec<ProjectLink>,
}

pub fn initialize(path: &Path) -> Result<Connection> {
    let conn = Connection::open(path)?;
    create_tables(&conn)?;
    Ok(conn)
}

pub(crate) fn create_tables(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "
        PRAGMA journal_mode = WAL;
        PRAGMA foreign_keys = ON;

        CREATE TABLE IF NOT EXISTS projects (
            id      TEXT PRIMARY KEY,
            name    TEXT NOT NULL,
            created INTEGER NOT NULL
        );

        CREATE TABLE IF NOT EXISTS project_links (
            id         TEXT PRIMARY KEY,
            project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
            kind       TEXT NOT NULL,
            target     TEXT NOT NULL,
            label      TEXT NOT NULL DEFAULT '',
            main       INTEGER NOT NULL DEFAULT 0,
            position   INTEGER NOT NULL DEFAULT 0,
            UNIQUE(project_id, kind, target)
        );

        CREATE INDEX IF NOT EXISTS idx_pl_project ON project_links(project_id);
        CREATE INDEX IF NOT EXISTS idx_pl_target  ON project_links(kind, target);

        -- This computer's own path for a folder link, where it differs from the
        -- shared one. Not synced: it belongs to this computer.
        CREATE TABLE IF NOT EXISTS local_paths (
            link_id TEXT PRIMARY KEY REFERENCES project_links(id) ON DELETE CASCADE,
            path    TEXT NOT NULL
        );

        -- The notes in Vault nodes linked to a project, so they sync like the rest
        -- (vault_sync.rs keeps them in step with the files). `path` is relative to
        -- the node.
        CREATE TABLE IF NOT EXISTS vault_notes (
            id         TEXT PRIMARY KEY,
            project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
            link_id    TEXT NOT NULL REFERENCES project_links(id) ON DELETE CASCADE,
            path       TEXT NOT NULL,
            content    TEXT NOT NULL DEFAULT ''
        );
        CREATE INDEX IF NOT EXISTS idx_vn_link ON vault_notes(link_id);

        -- The text each synced note's file had when it was last read or written
        -- here: what tells an edit made in the file from one that came from the
        -- server. Not synced, and kept apart so that writing it isn't an edit.
        CREATE TABLE IF NOT EXISTS vault_disk (
            note_id TEXT PRIMARY KEY,
            link_id TEXT NOT NULL,
            text    TEXT NOT NULL
        );

        -- Which folder of the vault a linked node's notes are in on this computer.
        -- Not synced: a node renamed on another computer doesn't move it here, and a
        -- node that came from elsewhere goes beside a folder of the same name here.
        CREATE TABLE IF NOT EXISTS vault_folders (
            link_id TEXT PRIMARY KEY REFERENCES project_links(id) ON DELETE CASCADE,
            path    TEXT NOT NULL
        );
        ",
    )?;
    crate::sync_track::track(conn, "projects", &["id"])?;
    crate::sync_track::track(conn, "project_links", &["id"])?;
    crate::sync_track::track(conn, "vault_notes", &["id"])
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

pub fn list(conn: &Connection) -> Result<Vec<Project>> {
    let mut stmt = conn.prepare("SELECT id, name, created FROM projects ORDER BY name COLLATE NOCASE")?;
    let mut projects = stmt
        .query_map([], |row| Ok(Project { id: row.get(0)?, name: row.get(1)?, created: row.get(2)?, links: Vec::new() }))?
        .collect::<Result<Vec<_>>>()?;

    let mut stmt = conn.prepare(
        "SELECT l.id, l.project_id, l.kind, l.target, l.label, l.main, p.path
           FROM project_links l LEFT JOIN local_paths p ON p.link_id = l.id
          ORDER BY l.position, l.rowid",
    )?;
    let links = stmt.query_map([], |row| {
        let project: String = row.get(1)?;
        let kind: String = row.get(2)?;
        let shared: String = row.get(3)?;
        let local: Option<String> = row.get(6)?;
        let target = local.clone().unwrap_or_else(|| shared.clone());
        let missing = kind == "folder" && !Path::new(&target).is_dir();
        let link = ProjectLink {
            id: row.get(0)?,
            shared_target: local.map(|_| shared),
            kind,
            target,
            label: row.get(4)?,
            main: row.get::<_, i64>(5)? != 0,
            missing,
        };
        Ok((project, link))
    })?;
    for item in links {
        let (project, link) = item?;
        if let Some(p) = projects.iter_mut().find(|p| p.id == project) {
            p.links.push(link);
        }
    }
    Ok(projects)
}

pub fn create(conn: &Connection, name: &str) -> Result<String> {
    let id = Uuid::new_v4().to_string();
    conn.execute("INSERT INTO projects (id, name, created) VALUES (?1, ?2, ?3)", params![id, name, now_ms()])?;
    Ok(id)
}

pub fn rename(conn: &Connection, id: &str, name: &str) -> Result<()> {
    conn.execute("UPDATE projects SET name = ?2 WHERE id = ?1", params![id, name])?;
    Ok(())
}

pub fn delete(conn: &Connection, id: &str) -> Result<()> {
    conn.execute("DELETE FROM projects WHERE id = ?1", params![id])?;
    Ok(())
}

/// Links something to a project, or gives back the link there already is. The first
/// folder linked is the main one.
pub fn link(conn: &Connection, project: &str, kind: &str, target: &str, label: &str) -> Result<String> {
    // Already linked here, by its shared path or by this computer's own path for it.
    let existing: Option<String> = conn
        .query_row(
            "SELECT id FROM project_links WHERE project_id = ?1 AND kind = ?2
                AND (target = ?3 OR id IN (SELECT link_id FROM local_paths WHERE path = ?3))",
            params![project, kind, target],
            |row| row.get(0),
        )
        .optional()?;
    if let Some(id) = existing {
        return Ok(id);
    }
    let (count, mains): (i64, i64) = conn.query_row(
        "SELECT COUNT(*), COALESCE(SUM(main), 0) FROM project_links WHERE project_id = ?1 AND kind = ?2",
        params![project, kind],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let main = kind == "folder" && mains == 0;
    let id = Uuid::new_v4().to_string();
    conn.execute(
        "INSERT INTO project_links (id, project_id, kind, target, label, main, position) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![id, project, kind, target, label, main as i64, count],
    )?;
    Ok(id)
}

/// Takes a link off. If it was the main folder, the next folder becomes the main one.
pub fn unlink(conn: &Connection, link_id: &str) -> Result<()> {
    let link: Option<(String, String, bool)> = conn
        .query_row(
            "SELECT project_id, kind, main FROM project_links WHERE id = ?1",
            params![link_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get::<_, i64>(2)? != 0)),
        )
        .optional()?;
    conn.execute("DELETE FROM project_links WHERE id = ?1", params![link_id])?;
    if let Some((project, kind, true)) = link {
        conn.execute(
            "UPDATE project_links SET main = 1 WHERE id = (
                SELECT id FROM project_links WHERE project_id = ?1 AND kind = ?2 ORDER BY position, rowid LIMIT 1
            )",
            params![project, kind],
        )?;
    }
    Ok(())
}

/// Makes a link the main one of its kind in its project.
pub fn set_main(conn: &Connection, link_id: &str) -> Result<()> {
    conn.execute(
        "UPDATE project_links SET main = (id = ?1)
         WHERE (project_id, kind) = (SELECT project_id, kind FROM project_links WHERE id = ?1)",
        params![link_id],
    )?;
    Ok(())
}

/// Something linked was renamed or moved: its links follow. For a Vault node, so do the
/// links to nodes inside it, as their paths start with its path and a `/`.
///
/// A folder that has this computer's own path follows on this computer only: its
/// shared path is another computer's folder, which hasn't moved.
pub fn retarget(conn: &Connection, kind: &str, old: &str, new: &str) -> Result<()> {
    conn.execute(
        "UPDATE OR IGNORE project_links SET target = ?3 || substr(target, length(?2) + 1)
         WHERE kind = ?1 AND (target = ?2 OR substr(target, 1, length(?2) + 1) = ?2 || '/')
           AND id NOT IN (SELECT link_id FROM local_paths)",
        params![kind, old, new],
    )?;
    if kind == "folder" {
        conn.execute(
            "UPDATE local_paths SET path = ?2 || substr(path, length(?1) + 1)
             WHERE path = ?1 OR substr(path, 1, length(?1) + 1) = ?1 || '/'",
            params![old, new],
        )?;
    }
    if kind == "vault-node" {
        // The node's notes are where it went on this computer, whatever its link says.
        conn.execute(
            "UPDATE vault_folders SET path = ?2 || substr(path, length(?1) + 1)
             WHERE path = ?1 OR substr(path, 1, length(?1) + 1) = ?1 || '/'",
            params![old, new],
        )?;
    }
    // A project that already linked to the new place keeps that one.
    forget(conn, kind, old)
}

/// Something linked is gone: it's taken out of every project, with what was inside it.
///
/// A folder that has this computer's own path only loses that path: the link stays,
/// as the folder is still on the computers that use the shared path.
pub fn forget(conn: &Connection, kind: &str, target: &str) -> Result<()> {
    conn.execute(
        "DELETE FROM project_links WHERE kind = ?1 AND (target = ?2 OR substr(target, 1, length(?2) + 1) = ?2 || '/')
           AND id NOT IN (SELECT link_id FROM local_paths)",
        params![kind, target],
    )?;
    if kind == "folder" {
        conn.execute(
            "DELETE FROM local_paths WHERE path = ?1 OR substr(path, 1, length(?1) + 1) = ?1 || '/'",
            params![target],
        )?;
    }
    Ok(())
}

/// Gives a folder link this computer's own path, or with `None` goes back to the
/// shared one. The same path as the shared one needs no path of its own.
pub fn set_local_path(conn: &Connection, link_id: &str, path: Option<&str>) -> Result<()> {
    let shared: Option<String> = conn
        .query_row("SELECT target FROM project_links WHERE id = ?1", params![link_id], |row| row.get(0))
        .optional()?;
    match (shared, path) {
        (Some(shared), Some(path)) if shared != path => {
            conn.execute(
                "INSERT INTO local_paths (link_id, path) VALUES (?1, ?2)
                 ON CONFLICT(link_id) DO UPDATE SET path = excluded.path",
                params![link_id, path],
            )?;
        }
        _ => {
            conn.execute("DELETE FROM local_paths WHERE link_id = ?1", params![link_id])?;
        }
    }
    Ok(())
}

// ─── Commands ─────────────────────────────────────────────────────────────────

fn with_db<T>(db: &State<ProjectDb>, f: impl FnOnce(&Connection) -> Result<T>) -> Result<T, String> {
    let conn = db.0.lock().map_err(|e| e.to_string())?;
    f(&conn).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn projects_list(db: State<ProjectDb>) -> Result<Vec<Project>, String> {
    with_db(&db, list)
}

#[tauri::command]
pub fn project_create(db: State<ProjectDb>, name: String) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("A project needs a name".into());
    }
    with_db(&db, |c| create(c, name))
}

#[tauri::command]
pub fn project_rename(db: State<ProjectDb>, id: String, name: String) -> Result<(), String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("A project needs a name".into());
    }
    with_db(&db, |c| rename(c, &id, name))
}

#[tauri::command]
pub fn project_delete(db: State<ProjectDb>, id: String) -> Result<(), String> {
    with_db(&db, |c| delete(c, &id))
}

/// Links something to a project. A Gantt chart linked to a shared project
/// joins it (see team_sync), and stays shared if it's unlinked later.
#[tauri::command]
pub fn project_link(
    app: tauri::AppHandle,
    db: State<ProjectDb>,
    project_id: String,
    kind: String,
    target: String,
    label: Option<String>,
) -> Result<String, String> {
    let (id, space) = with_db(&db, |c| {
        let id = link(c, &project_id, &kind, &target, label.as_deref().unwrap_or(""))?;
        crate::sync_store::prepare(c)?;
        Ok((id, crate::sync_store::space_of(c, &project_id)?))
    })?;
    if space != crate::sync_store::PERSONAL {
        match kind.as_str() {
            "gantt" => crate::team_sync::share_chart(&app, &target, &space).map_err(|e| e.to_string())?,
            "command" => crate::team_sync::share_command(&app, &target, &space).map_err(|e| e.to_string())?,
            "snippet" => crate::team_sync::share_snippet(&app, &target, &space).map_err(|e| e.to_string())?,
            _ => {}
        }
    }
    Ok(id)
}

#[tauri::command]
pub fn project_unlink(db: State<ProjectDb>, link_id: String) -> Result<(), String> {
    with_db(&db, |c| unlink(c, &link_id))
}

#[tauri::command]
pub fn project_set_main(db: State<ProjectDb>, link_id: String) -> Result<(), String> {
    with_db(&db, |c| set_main(c, &link_id))
}

#[tauri::command]
pub fn project_retarget(db: State<ProjectDb>, kind: String, old: String, new: String) -> Result<(), String> {
    with_db(&db, |c| retarget(c, &kind, &old, &new))
}

#[tauri::command]
pub fn project_forget(db: State<ProjectDb>, kind: String, target: String) -> Result<(), String> {
    with_db(&db, |c| forget(c, &kind, &target))
}

#[tauri::command]
pub fn project_set_local_path(db: State<ProjectDb>, link_id: String, path: Option<String>) -> Result<(), String> {
    with_db(&db, |c| set_local_path(c, &link_id, path.as_deref()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        create_tables(&conn).unwrap();
        conn
    }

    fn folders(conn: &Connection, project: &str) -> Vec<(String, bool)> {
        let all = list(conn).unwrap();
        let p = all.iter().find(|p| p.id == project).unwrap();
        p.links.iter().filter(|l| l.kind == "folder").map(|l| (l.target.clone(), l.main)).collect()
    }

    #[test]
    fn the_first_folder_is_the_main_one() {
        let conn = db();
        let p = create(&conn, "Toolkit").unwrap();
        link(&conn, &p, "folder", "C:\\a", "").unwrap();
        link(&conn, &p, "folder", "C:\\b", "").unwrap();
        assert_eq!(folders(&conn, &p), vec![("C:\\a".into(), true), ("C:\\b".into(), false)]);
    }

    #[test]
    fn linking_twice_gives_the_same_link() {
        let conn = db();
        let p = create(&conn, "Toolkit").unwrap();
        let a = link(&conn, &p, "folder", "C:\\a", "").unwrap();
        assert_eq!(link(&conn, &p, "folder", "C:\\a", "").unwrap(), a);
        assert_eq!(folders(&conn, &p).len(), 1);
    }

    #[test]
    fn the_main_folder_can_change_and_passes_on_when_unlinked() {
        let conn = db();
        let p = create(&conn, "Toolkit").unwrap();
        let a = link(&conn, &p, "folder", "C:\\a", "").unwrap();
        let b = link(&conn, &p, "folder", "C:\\b", "").unwrap();
        link(&conn, &p, "folder", "C:\\c", "").unwrap();
        set_main(&conn, &b).unwrap();
        assert_eq!(folders(&conn, &p), vec![("C:\\a".into(), false), ("C:\\b".into(), true), ("C:\\c".into(), false)]);
        unlink(&conn, &b).unwrap();
        assert_eq!(folders(&conn, &p), vec![("C:\\a".into(), true), ("C:\\c".into(), false)]);
        unlink(&conn, &a).unwrap();
        assert_eq!(folders(&conn, &p), vec![("C:\\c".into(), true)]);
    }

    #[test]
    fn a_project_is_deleted_with_its_links_and_others_stay() {
        let conn = db();
        let p = create(&conn, "One").unwrap();
        let q = create(&conn, "Two").unwrap();
        link(&conn, &p, "folder", "C:\\a", "").unwrap();
        link(&conn, &q, "folder", "C:\\a", "").unwrap();
        delete(&conn, &p).unwrap();
        let left = list(&conn).unwrap();
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].name, "Two");
        let links: i64 = conn.query_row("SELECT COUNT(*) FROM project_links", [], |r| r.get(0)).unwrap();
        assert_eq!(links, 1);
    }

    fn targets(conn: &Connection, kind: &str) -> Vec<String> {
        let mut all: Vec<String> =
            list(conn).unwrap().into_iter().flat_map(|p| p.links).filter(|l| l.kind == kind).map(|l| l.target).collect();
        all.sort();
        all
    }

    #[test]
    fn a_renamed_node_takes_the_nodes_inside_it_along() {
        let conn = db();
        let p = create(&conn, "One").unwrap();
        link(&conn, &p, "vault-node", "Work", "").unwrap();
        link(&conn, &p, "vault-node", "Work/Clients", "").unwrap();
        link(&conn, &p, "vault-node", "Workshop", "").unwrap();
        retarget(&conn, "vault-node", "Work", "Jobs").unwrap();
        assert_eq!(targets(&conn, "vault-node"), vec!["Jobs", "Jobs/Clients", "Workshop"]);
    }

    #[test]
    fn moving_onto_a_link_there_already_is_keeps_one() {
        let conn = db();
        let p = create(&conn, "One").unwrap();
        link(&conn, &p, "vault-node", "A", "").unwrap();
        link(&conn, &p, "vault-node", "B", "").unwrap();
        retarget(&conn, "vault-node", "A", "B").unwrap();
        assert_eq!(targets(&conn, "vault-node"), vec!["B"]);
    }

    #[test]
    fn a_deleted_node_is_forgotten_with_what_was_in_it() {
        let conn = db();
        let p = create(&conn, "One").unwrap();
        let q = create(&conn, "Two").unwrap();
        link(&conn, &p, "vault-node", "Work", "").unwrap();
        link(&conn, &q, "vault-node", "Work/Clients", "").unwrap();
        link(&conn, &q, "vault-node", "Workshop", "").unwrap();
        link(&conn, &q, "snippet", "Work", "").unwrap();
        forget(&conn, "vault-node", "Work").unwrap();
        assert_eq!(targets(&conn, "vault-node"), vec!["Workshop"]);
        assert_eq!(targets(&conn, "snippet"), vec!["Work"]);
    }

    fn folder_link(conn: &Connection, project: &str) -> ProjectLink {
        list(conn).unwrap().into_iter().find(|p| p.id == project).unwrap().links.into_iter().find(|l| l.kind == "folder").unwrap()
    }

    #[test]
    fn a_folder_can_have_its_own_path_on_this_computer() {
        let conn = db();
        let here = std::env::temp_dir().to_string_lossy().to_string();
        let p = create(&conn, "Toolkit").unwrap();
        let id = link(&conn, &p, "folder", "Z:\\only\\on\\the\\desktop", "").unwrap();

        let shared = folder_link(&conn, &p);
        assert_eq!((shared.target.as_str(), shared.shared_target.clone(), shared.missing), ("Z:\\only\\on\\the\\desktop", None, true));

        set_local_path(&conn, &id, Some(&here)).unwrap();
        let local = folder_link(&conn, &p);
        assert_eq!(local.target, here);
        assert_eq!(local.shared_target.as_deref(), Some("Z:\\only\\on\\the\\desktop"));
        assert!(!local.missing);
        // The shared row, which syncs, is as it was.
        let stored: String = conn.query_row("SELECT target FROM project_links WHERE id = ?1", [&id], |r| r.get(0)).unwrap();
        assert_eq!(stored, "Z:\\only\\on\\the\\desktop");
        // Linking the local path again finds the same link.
        assert_eq!(link(&conn, &p, "folder", &here, "").unwrap(), id);

        set_local_path(&conn, &id, None).unwrap();
        assert_eq!(folder_link(&conn, &p).shared_target, None);
    }

    #[test]
    fn a_local_path_moves_and_goes_on_this_computer_only() {
        let conn = db();
        let p = create(&conn, "Toolkit").unwrap();
        let id = link(&conn, &p, "folder", "D:\\work", "").unwrap();
        set_local_path(&conn, &id, Some("C:\\work")).unwrap();

        // The folder on this computer is renamed: the local path follows, the shared one stays.
        retarget(&conn, "folder", "C:\\work", "C:\\jobs").unwrap();
        let moved = folder_link(&conn, &p);
        assert_eq!((moved.target.as_str(), moved.shared_target.as_deref()), ("C:\\jobs", Some("D:\\work")));
        // A folder at the shared path on this computer isn't this link's folder.
        retarget(&conn, "folder", "D:\\work", "D:\\other").unwrap();
        assert_eq!(folder_link(&conn, &p).shared_target.as_deref(), Some("D:\\work"));

        // It's deleted here: only this computer's path goes, and the link stays for the others.
        forget(&conn, "folder", "C:\\jobs").unwrap();
        let left = folder_link(&conn, &p);
        assert_eq!((left.target.as_str(), left.shared_target), ("D:\\work", None));

        // Unlinking takes the local path with it.
        set_local_path(&conn, &id, Some("C:\\work")).unwrap();
        unlink(&conn, &id).unwrap();
        let paths: i64 = conn.query_row("SELECT COUNT(*) FROM local_paths", [], |r| r.get(0)).unwrap();
        assert_eq!(paths, 0);
    }

    #[test]
    fn projects_are_listed_a_to_z_with_their_links() {
        let conn = db();
        let b = create(&conn, "beta").unwrap();
        create(&conn, "Alpha").unwrap();
        link(&conn, &b, "gantt", "g1", "Launch plan").unwrap();
        let all = list(&conn).unwrap();
        assert_eq!(all.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), vec!["Alpha", "beta"]);
        assert_eq!(all[1].links[0].label, "Launch plan");
        assert!(!all[1].links[0].main);
    }
}
