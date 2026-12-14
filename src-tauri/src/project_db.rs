//! Projects: a name, and links to what belongs to it. A project isn't a folder of its
//! own; it ties together folders, and later Gantt projects, Vault nodes, snippets,
//! database connections and containers, which stay where they are.
//!
//! A link is a kind and a target: for a folder, its path. One folder can be the main
//! one, which the terminal, File Manager, Editor and Git start in.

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
    pub target: String,
    /// What to call it, when its target isn't enough, like a Gantt project's name.
    pub label: String,
    pub main: bool,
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

fn create_tables(conn: &Connection) -> Result<()> {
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
        ",
    )?;
    crate::sync_track::track(conn, "projects", &["id"])?;
    crate::sync_track::track(conn, "project_links", &["id"])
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

    let mut stmt =
        conn.prepare("SELECT id, project_id, kind, target, label, main FROM project_links ORDER BY position, rowid")?;
    let links = stmt.query_map([], |row| {
        let project: String = row.get(1)?;
        let link = ProjectLink {
            id: row.get(0)?,
            kind: row.get(2)?,
            target: row.get(3)?,
            label: row.get(4)?,
            main: row.get::<_, i64>(5)? != 0,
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
    let existing: Option<String> = conn
        .query_row(
            "SELECT id FROM project_links WHERE project_id = ?1 AND kind = ?2 AND target = ?3",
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
pub fn retarget(conn: &Connection, kind: &str, old: &str, new: &str) -> Result<()> {
    conn.execute(
        "UPDATE OR IGNORE project_links SET target = ?3 || substr(target, length(?2) + 1)
         WHERE kind = ?1 AND (target = ?2 OR substr(target, 1, length(?2) + 1) = ?2 || '/')",
        params![kind, old, new],
    )?;
    // A project that already linked to the new place keeps that one.
    forget(conn, kind, old)
}

/// Something linked is gone: it's taken out of every project, with what was inside it.
pub fn forget(conn: &Connection, kind: &str, target: &str) -> Result<()> {
    conn.execute(
        "DELETE FROM project_links WHERE kind = ?1 AND (target = ?2 OR substr(target, 1, length(?2) + 1) = ?2 || '/')",
        params![kind, target],
    )?;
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

#[tauri::command]
pub fn project_link(db: State<ProjectDb>, project_id: String, kind: String, target: String, label: Option<String>) -> Result<String, String> {
    with_db(&db, |c| link(c, &project_id, &kind, &target, label.as_deref().unwrap_or("")))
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
