//! Syncing Vault notes: the notes in a Vault node linked to a project sync with
//! that project, shared or in the personal space, as rows of projects.db's
//! `vault_notes` (see sync_store's `Table` for it). The whole node goes,
//! subfolders included. See docs/team-server-plan.md, Phase 3.
//!
//! The files are what people edit, so [`reconcile`] keeps the rows and the
//! files in step, before each push and after each pull:
//! - A file changed here becomes an edit of its row; a row changed by the server
//!   is written to its file. `vault_disk` keeps the text each file had when last
//!   read or written, which tells the two apart.
//! - When both changed, the two are merged line by line (`sync_store::merge_text`).
//!   If both changed the same lines, the file's text stays and the other is saved
//!   beside it as `Note (conflict from Sam).md`, a note of its own. Two edits that
//!   meet on the server are merged the same way (`sync_store::settle`).
//! - A note deleted elsewhere goes to the Recycle Bin here, unless it was changed
//!   here meanwhile, when it comes back. A note deleted here is deleted everywhere.
//! - Nothing is deleted because a whole folder is missing, as when the node was
//!   renamed or the vault moved: the notes wait until it's there again.
//! - Each computer remembers which folder holds a node's notes (`vault_folders`),
//!   so renaming it on another computer doesn't move it here. A node from someone
//!   else goes beside a folder of the same name here that has other notes in it,
//!   as "Name (synced)", so their notes and yours don't mix.
//! - In a project this account can only look at, nothing goes from the files to
//!   the rows, and only files left as they were are written.
//!
//! Pictures don't sync, on purpose: the server never holds images, so nobody
//! running one has to look after them. Only `.md` notes up to [`MAX_NOTE_BYTES`]
//! sync, and a note with a picture written into its text (`data:image/...`) is
//! left out until it's taken out: see [`holds_picture`]. Pictures go in shared
//! notes as links to wherever they're kept instead.

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::Path;

use rusqlite::{params, Connection, OptionalExtension};
use sha2::{Digest, Sha256};

use crate::sync_store::{self, merge_text, PERSONAL};
use crate::vault;

/// Bigger notes aren't synced: they stay on the computer.
pub const MAX_NOTE_BYTES: u64 = 1024 * 1024;

/// Whether a note's text has a picture written into it, as `![](data:image/png;base64,...)`.
/// Such a note doesn't sync, and one from the server isn't written here, so a
/// picture can't travel inside the text either.
pub fn holds_picture(text: &str) -> bool {
    text.to_ascii_lowercase().contains("data:image/")
}

/// A note's row ID: the same on every computer, from its node's link and its
/// path in it, so a note made on two computers at once is one note.
pub fn note_id(link_id: &str, path: &str) -> String {
    let digest = Sha256::digest(format!("{link_id}\u{1f}{path}").as_bytes());
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

/// What a reconcile did.
#[derive(Debug, Default, PartialEq)]
pub struct Reconciled {
    /// Rows changed from the files: edits to send.
    pub rows: usize,
    /// Files written, made or sent to the Recycle Bin: the page should read the vault again.
    pub files: usize,
    /// Notes left out because they have a picture in their text, by path in the vault.
    pub with_pictures: Vec<String>,
}

/// A note's path is relative and stays in its node: no hidden folders, nothing
/// Windows can't name, and it ends in `.md`. Paths from the server are checked
/// too, as someone else wrote them.
fn safe_path(path: &str, note: bool) -> bool {
    !path.is_empty()
        && path.len() <= 1000
        && (!note || path.to_ascii_lowercase().ends_with(".md"))
        && path.split('/').all(|part| vault::check_name(part).is_ok())
}

/// The notes under `dir`, by path relative to it. Notes that can't be read as
/// text, or are too big, are left out of the map but listed in `unreadable`,
/// so their rows aren't taken for deleted.
fn notes_in(dir: &Path) -> (BTreeMap<String, String>, Vec<String>) {
    fn walk(dir: &Path, relative: &str, notes: &mut BTreeMap<String, String>, unreadable: &mut Vec<String>) {
        let Ok(entries) = fs::read_dir(dir) else { return };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            let Ok(kind) = entry.file_type() else { continue };
            if name.starts_with('.') || kind.is_symlink() {
                continue;
            }
            let path = if relative.is_empty() { name.clone() } else { format!("{relative}/{name}") };
            if kind.is_dir() {
                walk(&entry.path(), &path, notes, unreadable);
            } else if safe_path(&path, true) {
                let small = entry.metadata().map(|m| m.len() <= MAX_NOTE_BYTES).unwrap_or(false);
                match fs::read_to_string(entry.path()) {
                    Ok(text) if small && !holds_picture(&text) => {
                        notes.insert(path, text);
                    }
                    _ => unreadable.push(path),
                }
            }
        }
    }
    let mut notes = BTreeMap::new();
    let mut unreadable = Vec::new();
    walk(dir, "", &mut notes, &mut unreadable);
    (notes, unreadable)
}

struct Link {
    id: String,
    project_id: String,
    target: String,
    folder: Option<String>,
}

struct Row {
    id: String,
    path: String,
    content: String,
}

type Result<T> = std::result::Result<T, String>;

fn db<T>(result: rusqlite::Result<T>) -> Result<T> {
    result.map_err(|e| e.to_string())
}

/// The folder for a node's notes on this computer, chosen the first time and
/// then remembered. `None` when its path isn't one a node can have.
fn folder_for(conn: &Connection, root: &Path, link: &Link, me: &str) -> Result<Option<String>> {
    if let Some(folder) = &link.folder {
        return Ok(safe_path(folder, false).then(|| folder.clone()));
    }
    if !safe_path(&link.target, false) {
        return Ok(None);
    }
    // Whose node it is: made here or by this account, or from the personal space.
    let space = db(sync_store::space_of(conn, &link.project_id))?;
    let changed_by: Option<Option<String>> = db(conn
        .query_row(
            "SELECT changed_by FROM sync_shadow WHERE tbl = 'project_links' AND row_key = ?1 LIMIT 1",
            [&link.id],
            |r| r.get(0),
        )
        .optional())?;
    let ours = space == PERSONAL || matches!(&changed_by, None | Some(None)) || changed_by.flatten().as_deref() == Some(me);
    let rows: Vec<String> = db(conn
        .prepare("SELECT path FROM vault_notes WHERE link_id = ?1")
        .and_then(|mut s| s.query_map([&link.id], |r| r.get(0))?.collect()))?;
    let (here, _) = notes_in(&root.join(&link.target));
    let chosen = if ours || here.keys().all(|p| rows.contains(p)) {
        link.target.clone()
    } else {
        let mut n = 1;
        loop {
            let candidate = if n == 1 { format!("{} (synced)", link.target) } else { format!("{} (synced {n})", link.target) };
            if !root.join(&candidate).exists() {
                break candidate;
            }
            n += 1;
        }
    };
    db(conn.execute("INSERT OR REPLACE INTO vault_folders (link_id, path) VALUES (?1, ?2)", params![link.id, chosen]))?;
    Ok(Some(chosen))
}

fn write(root: &Path, folder: &str, path: &str, text: &str) -> Result<()> {
    let relative = format!("{folder}/{path}");
    let full = vault::resolve(&root.to_string_lossy(), &relative)?;
    if let Some(parent) = full.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    vault::write_note(&root.to_string_lossy(), &relative, text)
}

/// A free name beside `path` for the text that lost a conflict.
fn copy_path(dir: &Path, path: &str, label: &str) -> String {
    let stem = path.strip_suffix(".md").or_else(|| path.strip_suffix(".MD")).unwrap_or(path);
    let mut n = 1;
    loop {
        let candidate = if n == 1 { format!("{stem} ({label}).md") } else { format!("{stem} ({label} {n}).md") };
        if !dir.join(&candidate).exists() {
            return candidate;
        }
        n += 1;
    }
}

/// Who last changed a row on the server, for naming a conflict copy.
fn changed_by(conn: &Connection, id: &str) -> Option<String> {
    conn.query_row(
        "SELECT changed_by FROM sync_shadow WHERE tbl = 'vault_notes' AND row_key = ?1 AND changed_by IS NOT NULL LIMIT 1",
        [id],
        |r| r.get(0),
    )
    .ok()
}

/// Sends a note deleted elsewhere to the Recycle Bin. The tests delete it instead.
#[cfg(not(test))]
fn discard(path: &Path) -> std::result::Result<(), String> {
    trash::delete(path).map_err(|e| e.to_string())
}

#[cfg(test)]
fn discard(path: &Path) -> std::result::Result<(), String> {
    fs::remove_file(path).map_err(|e| e.to_string())
}

fn remember(conn: &Connection, id: &str, link: &str, text: &str) -> Result<()> {
    db(conn.execute("INSERT OR REPLACE INTO vault_disk (note_id, link_id, text) VALUES (?1, ?2, ?3)", params![id, link, text]))?;
    Ok(())
}

/// Brings the rows and the files of every linked node into step. `root` is the
/// vault's folder, `viewing` the shared projects this account can only look at,
/// and `me` its username.
pub fn reconcile(conn: &Connection, root: &Path, viewing: &[String], me: &str) -> Result<Reconciled> {
    db(sync_store::prepare(conn))?;
    let mut done = Reconciled::default();
    if !root.is_dir() {
        return Ok(done);
    }
    let links: Vec<Link> = db(conn
        .prepare(
            "SELECT l.id, l.project_id, l.target, f.path FROM project_links l
               LEFT JOIN vault_folders f ON f.link_id = l.id
              WHERE l.kind = 'vault-node'",
        )
        .and_then(|mut s| {
            s.query_map([], |r| Ok(Link { id: r.get(0)?, project_id: r.get(1)?, target: r.get(2)?, folder: r.get(3)? }))?
                .collect()
        }))?;
    // What's remembered of nodes no longer linked goes; their files stay.
    db(conn.execute("DELETE FROM vault_disk WHERE link_id NOT IN (SELECT id FROM project_links)", []))?;

    for link in links {
        let Some(folder) = folder_for(conn, root, &link, me)? else { continue };
        let dir = root.join(&folder);
        let space = db(sync_store::space_of(conn, &link.project_id))?;
        let viewer = space != PERSONAL && viewing.contains(&space);
        let rows: Vec<Row> = db(conn
            .prepare("SELECT id, path, content FROM vault_notes WHERE link_id = ?1")
            .and_then(|mut s| s.query_map([&link.id], |r| Ok(Row { id: r.get(0)?, path: r.get(1)?, content: r.get(2)? }))?.collect()))?;
        let disk: HashMap<String, String> = db(conn
            .prepare("SELECT note_id, text FROM vault_disk WHERE link_id = ?1")
            .and_then(|mut s| s.query_map([&link.id], |r| Ok((r.get(0)?, r.get(1)?)))?.collect()))?;
        if !dir.is_dir() && rows.iter().any(|r| disk.contains_key(&r.id)) {
            // Its notes were here, and the folder has gone: wait for it.
            continue;
        }
        let (mut files, unreadable) = notes_in(&dir);
        for path in &unreadable {
            let text = fs::read_to_string(dir.join(path)).unwrap_or_default();
            if holds_picture(&text) {
                done.with_pictures.push(format!("{folder}/{path}"));
            }
        }

        // Text that lost a conflict on the server, saved beside its note.
        let lost: Vec<(i64, String, String, bool)> = db(conn
            .prepare(
                "SELECT c.rowid, n.path, c.value, c.mine FROM sync_conflicts c JOIN vault_notes n ON n.id = c.row_key
                  WHERE c.tbl = 'vault_notes' AND n.link_id = ?1",
            )
            .and_then(|mut s| s.query_map([&link.id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get::<_, i64>(3)? != 0)))?.collect()))?;
        for (rowid, path, text, mine) in lost {
            if !viewer && safe_path(&path, true) {
                let copy = copy_path(&dir, &path, if mine { "my version from a conflict" } else { "conflict from another computer" });
                write(root, &folder, &copy, &text)?;
                files.insert(copy, text);
                done.files += 1;
            }
            db(conn.execute("DELETE FROM sync_conflicts WHERE rowid = ?1", [rowid]))?;
        }

        for row in &rows {
            if !safe_path(&row.path, true) || unreadable.contains(&row.path) || holds_picture(&row.content) {
                continue;
            }
            let on_disk = disk.get(&row.id);
            match files.remove(&row.path) {
                Some(text) if text == row.content => {
                    if on_disk != Some(&text) {
                        remember(conn, &row.id, &link.id, &text)?;
                    }
                }
                // Changed in the file only.
                Some(text) if on_disk == Some(&row.content) => {
                    if !viewer {
                        db(conn.execute("UPDATE vault_notes SET content = ?2 WHERE id = ?1", params![row.id, text]))?;
                        remember(conn, &row.id, &link.id, &text)?;
                        done.rows += 1;
                    }
                }
                // Changed by the server only.
                Some(text) if on_disk == Some(&text) => {
                    write(root, &folder, &row.path, &row.content)?;
                    remember(conn, &row.id, &link.id, &row.content)?;
                    done.files += 1;
                }
                // Both: merge them, from what the file had before.
                Some(text) => {
                    if viewer {
                        continue;
                    }
                    let base = on_disk.cloned().unwrap_or_default();
                    let merged = match merge_text(&base, &text, &row.content) {
                        Some(merged) => merged,
                        None => {
                            let who = changed_by(conn, &row.id).unwrap_or_else(|| "another computer".into());
                            let copy = copy_path(&dir, &row.path, &format!("conflict from {who}"));
                            write(root, &folder, &copy, &row.content)?;
                            files.insert(copy, row.content.clone());
                            done.files += 1;
                            text.clone()
                        }
                    };
                    if merged != text {
                        write(root, &folder, &row.path, &merged)?;
                        done.files += 1;
                    }
                    if merged != row.content {
                        db(conn.execute("UPDATE vault_notes SET content = ?2 WHERE id = ?1", params![row.id, merged]))?;
                        done.rows += 1;
                    }
                    remember(conn, &row.id, &link.id, &merged)?;
                }
                // The file was deleted here, and the row is as it left it.
                None if on_disk == Some(&row.content) => {
                    if !viewer {
                        db(conn.execute("DELETE FROM vault_notes WHERE id = ?1", [&row.id]))?;
                        db(conn.execute("DELETE FROM vault_disk WHERE note_id = ?1", [&row.id]))?;
                        done.rows += 1;
                    }
                }
                // New from the server, or changed there after it was deleted here: it's written.
                None => {
                    if viewer && on_disk.is_some() {
                        continue;
                    }
                    write(root, &folder, &row.path, &row.content)?;
                    remember(conn, &row.id, &link.id, &row.content)?;
                    done.files += 1;
                }
            }
        }

        // Files with no row: new here, or deleted elsewhere.
        for (path, text) in files {
            let id = note_id(&link.id, &path);
            match disk.get(&id) {
                // Deleted elsewhere and not changed here since.
                Some(was) if *was == text => {
                    if let Ok(full) = vault::resolve(&root.to_string_lossy(), &format!("{folder}/{path}")) {
                        discard(&full).map_err(|e| format!("Couldn't move {path} to the Recycle Bin: {e}"))?;
                    }
                    db(conn.execute("DELETE FROM vault_disk WHERE note_id = ?1", [&id]))?;
                    done.files += 1;
                }
                _ if viewer => {}
                _ => {
                    db(conn.execute(
                        "INSERT OR REPLACE INTO vault_notes (id, project_id, link_id, path, content) VALUES (?1, ?2, ?3, ?4, ?5)",
                        params![id, link.project_id, link.id, path, text],
                    ))?;
                    remember(conn, &id, &link.id, &text)?;
                    done.rows += 1;
                }
            }
        }
    }
    Ok(done)
}

/// A folder of the vault whose notes sync, for the page.
#[derive(Debug, serde::Serialize)]
pub struct SyncedFolder {
    /// Where it is in the vault on this computer.
    pub folder: String,
    pub project_id: String,
    /// It syncs with a shared project, not only between this account's computers.
    pub shared: bool,
}

/// The folders of the vault whose notes sync, as of the last reconcile.
pub fn synced_folders(conn: &Connection) -> rusqlite::Result<Vec<SyncedFolder>> {
    sync_store::prepare(conn)?;
    let rows: Vec<(String, String)> = conn
        .prepare(
            "SELECT f.path, l.project_id FROM vault_folders f JOIN project_links l ON l.id = f.link_id
              WHERE l.kind = 'vault-node'",
        )?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    rows.into_iter()
        .map(|(folder, project_id)| {
            let shared = sync_store::space_of(conn, &project_id)? != PERSONAL;
            Ok(SyncedFolder { folder, project_id, shared })
        })
        .collect()
}

/// Whether any of `open`, paths in the vault, is a note of a node linked to a
/// shared project.
pub fn open_in_shared(conn: &Connection, open: &[String]) -> rusqlite::Result<bool> {
    let folders: Vec<(String, String)> = conn
        .prepare(
            "SELECT f.path, l.project_id FROM vault_folders f JOIN project_links l ON l.id = f.link_id
              WHERE l.kind = 'vault-node'",
        )?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    for (folder, project) in folders {
        let inside = open.iter().any(|p| p.starts_with(&format!("{folder}/")));
        if inside && sync_store::space_of(conn, &project)? != PERSONAL {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The notes among `open`, paths in the vault, that are in a node linked to a
/// shared project, as (shared project, note ID): what the server is told is
/// open, for "Sam has this note open".
pub fn shared_note_ids(conn: &Connection, open: &[String]) -> rusqlite::Result<Vec<(String, String)>> {
    let folders: Vec<(String, String, String)> = conn
        .prepare(
            "SELECT f.path, f.link_id, l.project_id FROM vault_folders f JOIN project_links l ON l.id = f.link_id
              WHERE l.kind = 'vault-node'",
        )?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let mut found = Vec::new();
    for (folder, link, project) in folders {
        let space = sync_store::space_of(conn, &project)?;
        if space == PERSONAL {
            continue;
        }
        let prefix = format!("{folder}/");
        for path in open.iter().filter_map(|p| p.strip_prefix(&prefix)) {
            found.push((space.clone(), note_id(&link, path)));
        }
    }
    found.sort();
    found.dedup();
    Ok(found)
}

/// Where notes are in the vault on this computer, by note ID. Notes whose node
/// has no folder here yet are left out.
pub fn note_paths(conn: &Connection, ids: &[&str]) -> rusqlite::Result<HashMap<String, String>> {
    let mut paths = HashMap::new();
    let mut find = conn.prepare(
        "SELECT f.path || '/' || n.path FROM vault_notes n JOIN vault_folders f ON f.link_id = n.link_id WHERE n.id = ?1",
    )?;
    for id in ids {
        if let Some(path) = find.query_row([id], |r| r.get::<_, String>(0)).optional()? {
            paths.insert(id.to_string(), path);
        }
    }
    Ok(paths)
}

#[cfg(test)]
mod tests {
    //! Computers with a projects.db and a vault folder each, syncing a linked
    //! Vault node through sync_store's pretend server.

    use super::*;
    use crate::project_db;
    use crate::sync_store::tests::Server;
    use crate::sync_store::{absorb, collect, cursor, pending, settle, PROJECT_TABLES};
    use std::path::PathBuf;

    struct Pc {
        db: Connection,
        vault: PathBuf,
        me: &'static str,
        space: &'static str,
        viewing: Vec<String>,
    }

    impl Pc {
        fn new(me: &'static str) -> Self {
            let db = Connection::open_in_memory().unwrap();
            project_db::create_tables(&db).unwrap();
            sync_store::bind(&db, PROJECT_TABLES, &format!("http://server:8787 {me}")).unwrap();
            let vault = std::env::temp_dir().join(format!("vault-sync-test-{}", uuid::Uuid::new_v4()));
            fs::create_dir_all(&vault).unwrap();
            Pc { db, vault, me, space: PERSONAL, viewing: vec![] }
        }

        /// A round as team_sync does it: notes into rows, push, pull, rows into notes.
        fn sync(&self, server: &mut Server) -> Reconciled {
            let mut done = reconcile(&self.db, &self.vault, &self.viewing, self.me).unwrap();
            let (changes, sent) = collect(&self.db, PROJECT_TABLES, self.space).unwrap();
            server.pusher = Some(self.me.into());
            let results = server.push(&changes);
            settle(&self.db, PROJECT_TABLES, self.space, &sent, &results).unwrap();
            let (items, next) = server.pull(cursor(&self.db, self.space).unwrap());
            absorb(&self.db, PROJECT_TABLES, self.space, &items, next).unwrap();
            let after = reconcile(&self.db, &self.vault, &self.viewing, self.me).unwrap();
            done.rows += after.rows;
            done.files += after.files;
            done.with_pictures = after.with_pictures;
            done
        }

        fn write(&self, path: &str, text: &str) {
            let full = self.vault.join(path);
            fs::create_dir_all(full.parent().unwrap()).unwrap();
            fs::write(full, text).unwrap();
        }

        fn read(&self, path: &str) -> Option<String> {
            fs::read_to_string(self.vault.join(path)).ok()
        }

        /// Every note in the vault, by path, linked or not.
        fn notes(&self) -> BTreeMap<String, String> {
            notes_in(&self.vault).0
        }

        fn pending(&self) -> i64 {
            pending(&self.db, PROJECT_TABLES).unwrap()
        }
    }

    impl Drop for Pc {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.vault);
        }
    }

    /// The edits in these tests happen within the same millisecond; this makes
    /// sure the one meant to be later has a later time.
    fn later() {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }

    /// A project on `desk` with its "Team" node linked, holding a note.
    fn team(desk: &Pc) -> String {
        desk.write("Team/plan.md", "one\ntwo\nthree\n");
        desk.write("Team/ideas/later.md", "maybe\n");
        desk.write("Elsewhere/private.md", "not shared\n");
        let p = project_db::create(&desk.db, "Toolkit").unwrap();
        project_db::link(&desk.db, &p, "vault-node", "Team", "").unwrap();
        p
    }

    #[test]
    fn a_linked_nodes_notes_reach_the_other_computer() {
        let mut server = Server::default();
        let (desk, laptop) = (Pc::new("me"), Pc::new("me"));
        team(&desk);
        desk.sync(&mut server);
        let done = laptop.sync(&mut server);
        assert_eq!(done.files, 2);
        assert_eq!(laptop.read("Team/plan.md").unwrap(), "one\ntwo\nthree\n");
        assert_eq!(laptop.read("Team/ideas/later.md").unwrap(), "maybe\n");
        assert_eq!(laptop.read("Elsewhere/private.md"), None);
        // Nothing to send back, and nothing more to write.
        assert_eq!(laptop.pending(), 0);
        assert_eq!(laptop.sync(&mut server), Reconciled::default());
    }

    #[test]
    fn edits_to_different_lines_on_two_computers_are_merged() {
        let mut server = Server::default();
        let (desk, laptop) = (Pc::new("me"), Pc::new("me"));
        team(&desk);
        desk.sync(&mut server);
        laptop.sync(&mut server);

        desk.write("Team/plan.md", "ONE\ntwo\nthree\n");
        later();
        laptop.write("Team/plan.md", "one\ntwo\nTHREE\n");
        desk.sync(&mut server);
        laptop.sync(&mut server);
        laptop.sync(&mut server);
        desk.sync(&mut server);
        assert_eq!(laptop.read("Team/plan.md").unwrap(), "ONE\ntwo\nTHREE\n");
        assert_eq!(desk.read("Team/plan.md").unwrap(), "ONE\ntwo\nTHREE\n");
        assert_eq!((desk.pending(), laptop.pending()), (0, 0));
    }

    #[test]
    fn the_same_line_changed_twice_keeps_both_as_two_notes() {
        let mut server = Server::default();
        let (desk, laptop) = (Pc::new("me"), Pc::new("me"));
        team(&desk);
        desk.sync(&mut server);
        laptop.sync(&mut server);

        desk.write("Team/plan.md", "one\nTWO from the desk\nthree\n");
        later();
        laptop.write("Team/plan.md", "one\nTWO from the laptop\nthree\n");
        for _ in 0..3 {
            desk.sync(&mut server);
            laptop.sync(&mut server);
        }
        let team = |pc: &Pc| pc.notes().into_iter().filter(|(p, _)| p.starts_with("Team/")).collect::<BTreeMap<_, _>>();
        let notes = team(&desk);
        assert_eq!(notes, team(&laptop));
        let texts: Vec<&String> = notes.iter().filter(|(p, _)| p.starts_with("Team/plan")).map(|(_, t)| t).collect();
        assert_eq!(texts.len(), 2, "{notes:?}");
        assert!(texts.iter().any(|t| t.contains("from the desk")));
        assert!(texts.iter().any(|t| t.contains("from the laptop")));
    }

    #[test]
    fn a_note_deleted_on_one_computer_goes_from_the_other() {
        let mut server = Server::default();
        let (desk, laptop) = (Pc::new("me"), Pc::new("me"));
        team(&desk);
        desk.sync(&mut server);
        laptop.sync(&mut server);
        fs::remove_file(desk.vault.join("Team/ideas/later.md")).unwrap();
        desk.sync(&mut server);
        laptop.sync(&mut server);
        assert_eq!(laptop.read("Team/ideas/later.md"), None);
        assert!(laptop.read("Team/plan.md").is_some());
    }

    #[test]
    fn a_note_changed_here_after_it_was_deleted_elsewhere_comes_back() {
        let mut server = Server::default();
        let (desk, laptop) = (Pc::new("me"), Pc::new("me"));
        team(&desk);
        desk.sync(&mut server);
        laptop.sync(&mut server);
        fs::remove_file(desk.vault.join("Team/plan.md")).unwrap();
        desk.sync(&mut server);
        laptop.write("Team/plan.md", "one\ntwo\nthree\nand more\n");
        laptop.sync(&mut server);
        desk.sync(&mut server);
        assert_eq!(desk.read("Team/plan.md").unwrap(), "one\ntwo\nthree\nand more\n");
    }

    #[test]
    fn a_missing_folder_deletes_nothing() {
        let mut server = Server::default();
        let (desk, laptop) = (Pc::new("me"), Pc::new("me"));
        team(&desk);
        desk.sync(&mut server);
        laptop.sync(&mut server);
        // Renamed outside the app, so the link still names the old folder.
        fs::rename(desk.vault.join("Team"), desk.vault.join("Team old")).unwrap();
        desk.sync(&mut server);
        assert_eq!(desk.pending(), 0);
        laptop.sync(&mut server);
        assert!(laptop.read("Team/plan.md").is_some());
        // Back again, it carries on.
        fs::rename(desk.vault.join("Team old"), desk.vault.join("Team")).unwrap();
        desk.write("Team/plan.md", "one\n");
        desk.sync(&mut server);
        laptop.sync(&mut server);
        assert_eq!(laptop.read("Team/plan.md").unwrap(), "one\n");
    }

    #[test]
    fn a_node_renamed_on_another_computer_stays_where_it_is_here() {
        let mut server = Server::default();
        let (desk, laptop) = (Pc::new("me"), Pc::new("me"));
        team(&desk);
        desk.sync(&mut server);
        laptop.sync(&mut server);
        fs::rename(desk.vault.join("Team"), desk.vault.join("Our team")).unwrap();
        project_db::retarget(&desk.db, "vault-node", "Team", "Our team").unwrap();
        desk.write("Our team/plan.md", "renamed and edited\n");
        desk.sync(&mut server);
        laptop.sync(&mut server);
        assert_eq!(laptop.read("Team/plan.md").unwrap(), "renamed and edited\n");
        assert_eq!(laptop.read("Our team/plan.md"), None);
    }

    /// `owner`'s project, shared as space "s1", joined by `friend`.
    fn shared(owner: &mut Pc, friend: &mut Pc) -> String {
        let p = team(owner);
        owner.db.execute("INSERT INTO sync_space (root, space) VALUES (?1, 's1')", [&p]).unwrap();
        owner.space = "s1";
        friend.space = "s1";
        sync_store::assign(&friend.db, PROJECT_TABLES, &p, "s1").unwrap();
        p
    }

    #[test]
    fn a_friends_folder_of_the_same_name_isnt_mixed_in() {
        let mut server = Server::default();
        let (mut owner, mut friend) = (Pc::new("sam"), Pc::new("alex"));
        shared(&mut owner, &mut friend);
        friend.write("Team/my own.md", "alex's private note\n");
        owner.sync(&mut server);
        friend.sync(&mut server);
        friend.sync(&mut server);
        assert_eq!(friend.read("Team (synced)/plan.md").unwrap(), "one\ntwo\nthree\n");
        assert_eq!(friend.read("Team/my own.md").unwrap(), "alex's private note\n");
        owner.sync(&mut server);
        assert_eq!(owner.read("Team/my own.md"), None);
        assert_eq!(owner.read("Team (synced)/my own.md"), None);
    }

    #[test]
    fn an_open_note_has_the_same_id_on_both_computers_wherever_its_folder_is() {
        let mut server = Server::default();
        let (mut owner, mut friend) = (Pc::new("sam"), Pc::new("alex"));
        shared(&mut owner, &mut friend);
        friend.write("Team/my own.md", "alex's private note\n");
        owner.sync(&mut server);
        friend.sync(&mut server);
        friend.sync(&mut server);
        let open = |pc: &Pc, path: &str| shared_note_ids(&pc.db, &[path.to_string(), "Elsewhere/private.md".into()]).unwrap();
        let mine = open(&owner, "Team/ideas/later.md");
        let theirs = open(&friend, "Team (synced)/ideas/later.md");
        assert_eq!(mine.len(), 1);
        assert_eq!(mine, theirs);
        assert_eq!(mine[0].0, "s1");
        // And back to where it is on each computer.
        let id = mine[0].1.as_str();
        assert_eq!(note_paths(&friend.db, &[id]).unwrap()[id], "Team (synced)/ideas/later.md");
        assert_eq!(note_paths(&owner.db, &[id]).unwrap()[id], "Team/ideas/later.md");
        // A node that only syncs between your own computers says nothing.
        let solo = Pc::new("me");
        team(&solo);
        reconcile(&solo.db, &solo.vault, &[], "me").unwrap();
        assert!(shared_note_ids(&solo.db, &["Team/plan.md".into()]).unwrap().is_empty());
    }

    #[test]
    fn a_viewers_edits_stay_in_their_file_and_arent_sent() {
        let mut server = Server::default();
        let (mut owner, mut friend) = (Pc::new("sam"), Pc::new("alex"));
        shared(&mut owner, &mut friend);
        friend.viewing = vec!["s1".into()];
        owner.sync(&mut server);
        friend.sync(&mut server);
        friend.write("Team/plan.md", "the viewer's notes\n");
        friend.write("Team/new.md", "new\n");
        friend.sync(&mut server);
        assert_eq!(friend.pending(), 0);
        assert_eq!(friend.read("Team/plan.md").unwrap(), "the viewer's notes\n");
        // Notes left as they were still follow the owner's.
        owner.write("Team/ideas/later.md", "decided\n");
        owner.sync(&mut server);
        friend.sync(&mut server);
        assert_eq!(friend.read("Team/ideas/later.md").unwrap(), "decided\n");
    }

    #[test]
    fn a_note_with_a_picture_in_its_text_doesnt_sync_until_its_taken_out() {
        let mut server = Server::default();
        let (desk, laptop) = (Pc::new("me"), Pc::new("me"));
        team(&desk);
        desk.sync(&mut server);
        laptop.sync(&mut server);

        let picture = "one\n![](data:image/png;base64,iVBORw0KGgo=)\nthree\n";
        desk.write("Team/plan.md", picture);
        desk.write("Team/photo.md", "![](DATA:IMAGE/jpeg;base64,/9j/)\n");
        let done = desk.sync(&mut server);
        assert_eq!(done.with_pictures, ["Team/photo.md", "Team/plan.md"]);
        assert_eq!(desk.pending(), 0);
        laptop.sync(&mut server);
        // The old text stays on the other computer, and the new note doesn't come.
        assert_eq!(laptop.read("Team/plan.md").unwrap(), "one\ntwo\nthree\n");
        assert_eq!(laptop.read("Team/photo.md"), None);
        // Nothing was taken for deleted, here or there.
        assert_eq!(desk.read("Team/plan.md").unwrap(), picture);

        desk.write("Team/plan.md", "one\n![](https://example.com/p.png)\nthree\n");
        desk.sync(&mut server);
        laptop.sync(&mut server);
        assert_eq!(laptop.read("Team/plan.md").unwrap(), "one\n![](https://example.com/p.png)\nthree\n");
    }

    #[test]
    fn paths_from_the_server_stay_in_the_node() {
        assert!(safe_path("ideas/later.md", true));
        assert!(!safe_path("../outside.md", true));
        assert!(!safe_path(".git/config.md", true));
        assert!(!safe_path("C:/x.md", true));
        assert!(!safe_path("ideas/later.txt", true));
        assert!(!safe_path("a\\b.md", true));
    }
}
