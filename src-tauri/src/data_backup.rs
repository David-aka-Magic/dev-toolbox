//! Backups of what the app saves, in zip files. A backup holds some or all of these items:
//!
//! - `vault`: the Vault's notes, in a `vault/` folder
//! - `gantt`, `planner`, `saved`, `projects`, `notes`: the databases (`saved` is the saved
//!   commands, snippets, API and SQL lists in toolkit.db; `notes` the sticky notes)
//! - `settings`: what the page keeps in its own storage, like settings and the theme
//!
//! Automatic backups go in one folder, each item on its own schedule (every day, every
//! week or never), and only when it has changed since its last backup. Old ones are
//! cleared away, but never the newest backup of any item.
//!
//! The databases are copied with SQLite's backup API, so a copy is whole even while the
//! app is using them. Restoring puts back only the items asked for.

use chrono::{Local, NaiveDate};
use rusqlite::{Connection, DatabaseName};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::MutexGuard;
use tauri::{AppHandle, Manager};
use zip::write::SimpleFileOptions;

use crate::{gantt_db::GanttDb, local_data::LocalData, planner_db::PlannerDb, project_db::ProjectDb, sticky_db::StickyDb};

/// Bumped if what's in a backup changes so much that an older app can't read it.
const FORMAT: u32 = 1;
const ABOUT_FILE: &str = "backup.json";
const STORAGE_FILE: &str = "page-storage.json";
const VAULT_FOLDER: &str = "vault/";

/// Every item, in the order they're shown, with its database if it has one.
const ITEMS: [(&str, Option<&str>); 7] = [
    ("vault", None),
    ("gantt", Some("gantt.db")),
    ("planner", Some("planner.db")),
    ("saved", Some("toolkit.db")),
    ("projects", Some("projects.db")),
    ("notes", Some("sticky_notes.db")),
    ("settings", None),
];

fn database_of(item: &str) -> Option<&'static str> {
    ITEMS.iter().find(|(i, _)| *i == item).and_then(|(_, db)| *db)
}

fn item_of(database: &str) -> Option<&'static str> {
    ITEMS.iter().find(|(_, db)| *db == Some(database)).map(|(i, _)| *i)
}

#[derive(Serialize, Deserialize)]
struct About {
    format: u32,
    app_version: String,
    /// When it was made, in milliseconds since 1970.
    made: i64,
    /// Whether the Vault's notes are in it.
    #[serde(default)]
    vault: bool,
    /// What's in it. Backups from before items had no list; it's worked out from their files.
    #[serde(default)]
    items: Option<Vec<String>>,
}

/// Every database, by its file name, locked while it's copied.
fn lock_all(app: &AppHandle) -> Result<Vec<(&'static str, MutexGuard<'_, Connection>)>, String> {
    let busy = |_| "A database is busy after an error. Restart the app and try again.".to_string();
    Ok(vec![
        ("toolkit.db", app.state::<LocalData>().inner().0.lock().map_err(busy)?),
        ("planner.db", app.state::<PlannerDb>().inner().0.lock().map_err(busy)?),
        ("gantt.db", app.state::<GanttDb>().inner().0.lock().map_err(busy)?),
        ("sticky_notes.db", app.state::<StickyDb>().inner().0.lock().map_err(busy)?),
        ("projects.db", app.state::<ProjectDb>().inner().0.lock().map_err(busy)?),
    ])
}

/// A folder of its own in the temp folder, gone again when this is dropped.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Result<Self, String> {
        let dir = std::env::temp_dir().join(format!("dev-toolkit-backup-{}", uuid::Uuid::new_v4().simple()));
        fs::create_dir_all(&dir).map_err(|e| format!("Could not make a scratch folder: {e}"))?;
        Ok(Scratch(dir))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// What's to go in a backup.
struct Contents<'a> {
    /// Databases, by file name.
    dbs: Vec<(&'a str, &'a Connection)>,
    /// What the page keeps, as JSON: the settings item.
    storage: Option<&'a str>,
    /// The vault's folder: the vault item.
    vault: Option<&'a Path>,
}

impl<'a> Contents<'a> {
    /// The items in `items` out of everything there is.
    fn pick(all: &[(&'a str, &'a Connection)], storage: &'a str, vault: Option<&'a Path>, items: &[String]) -> Self {
        let wanted = |item: &str| items.iter().any(|i| i == item);
        Contents {
            dbs: all.iter().filter(|(db, _)| item_of(db).is_some_and(wanted)).copied().collect(),
            storage: wanted("settings").then_some(storage),
            vault: vault.filter(|root| wanted("vault") && root.is_dir()),
        }
    }

    fn items(&self) -> Vec<String> {
        ITEMS
            .iter()
            .filter(|(item, db)| match (item, db) {
                (_, Some(db)) => self.dbs.iter().any(|(d, _)| d == db),
                (&"vault", _) => self.vault.is_some(),
                _ => self.storage.is_some(),
            })
            .map(|(item, _)| item.to_string())
            .collect()
    }
}

/// Writes the backup to `out`, and says how big it is.
fn save(contents: &Contents, out: &Path) -> Result<u64, String> {
    let scratch = Scratch::new()?;
    let part = out.with_extension("zip.part");
    let result = (|| {
        let file = fs::File::create(&part).map_err(|e| format!("Could not write {}: {e}", part.display()))?;
        let mut zip = zip::ZipWriter::new(std::io::BufWriter::new(file));
        let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated).large_file(true);
        let fail = |e: &dyn std::fmt::Display| format!("Could not write the backup: {e}");

        let about = About {
            format: FORMAT,
            app_version: env!("CARGO_PKG_VERSION").into(),
            made: Local::now().timestamp_millis(),
            vault: contents.vault.is_some(),
            items: Some(contents.items()),
        };
        zip.start_file(ABOUT_FILE, options).map_err(|e| fail(&e))?;
        zip.write_all(serde_json::to_string_pretty(&about).unwrap_or_default().as_bytes()).map_err(|e| fail(&e))?;
        if let Some(storage) = contents.storage {
            zip.start_file(STORAGE_FILE, options).map_err(|e| fail(&e))?;
            zip.write_all(storage.as_bytes()).map_err(|e| fail(&e))?;
        }
        for (name, conn) in &contents.dbs {
            let copy = scratch.0.join(name);
            conn.backup(DatabaseName::Main, &copy, None).map_err(|e| format!("Could not copy {name}: {e}"))?;
            zip.start_file(*name, options).map_err(|e| fail(&e))?;
            let bytes = fs::read(&copy).map_err(|e| fail(&e))?;
            zip.write_all(&bytes).map_err(|e| fail(&e))?;
        }
        if let Some(root) = contents.vault {
            zip.add_directory(VAULT_FOLDER, options).map_err(|e| fail(&e))?;
            crate::backup::add_vault(&mut zip, root, VAULT_FOLDER)?;
        }
        zip.finish().map_err(|e| fail(&e))?;
        Ok(())
    })();
    if let Err(e) = result {
        let _ = fs::remove_file(&part);
        return Err(e);
    }
    fs::rename(&part, out).map_err(|e| format!("Could not write {}: {e}", out.display()))?;
    fs::metadata(out).map(|m| m.len()).map_err(|e| e.to_string())
}

fn open_zip(backup: &Path) -> Result<zip::ZipArchive<fs::File>, String> {
    let file = fs::File::open(backup).map_err(|e| format!("Could not open {}: {e}", backup.display()))?;
    zip::ZipArchive::new(file).map_err(|_| "That isn't a Dev Toolkit backup.".to_string())
}

fn read_entry(zip: &mut zip::ZipArchive<fs::File>, name: &str) -> Option<Vec<u8>> {
    let mut entry = zip.by_name(name).ok()?;
    let mut bytes = Vec::new();
    entry.read_to_end(&mut bytes).ok()?;
    Some(bytes)
}

/// When a backup was made and what's in it.
fn read_about(zip: &mut zip::ZipArchive<fs::File>) -> Result<(i64, Vec<String>), String> {
    let about: About = read_entry(zip, ABOUT_FILE)
        .and_then(|b| serde_json::from_slice(&b).ok())
        .ok_or("That isn't a Dev Toolkit backup.")?;
    if about.format > FORMAT {
        return Err(format!("That backup was made by a newer Dev Toolkit ({}). Update the app first.", about.app_version));
    }
    let items = about.items.unwrap_or_else(|| {
        let names: HashSet<&str> = zip.file_names().collect();
        ITEMS
            .iter()
            .filter(|(item, db)| match (item, db) {
                (_, Some(db)) => names.contains(db),
                (&"vault", _) => about.vault,
                _ => names.contains(STORAGE_FILE),
            })
            .map(|(item, _)| item.to_string())
            .collect()
    });
    Ok((about.made, items))
}

fn label(item: &str) -> &'static str {
    match item {
        "vault" => "Vault notes",
        "gantt" => "Gantt charts",
        "planner" => "the Planner",
        "saved" => "saved commands and lists",
        "projects" => "Projects",
        "notes" => "sticky notes",
        "settings" => "settings",
        _ => "that",
    }
}

/// Takes the `items` out of a backup into `scratch`, checking that its databases are
/// whole. The notes go in `scratch/vault`. Gives back what the page had kept, if the
/// settings were asked for.
fn unpack(backup: &Path, scratch: &Path, items: &[String]) -> Result<Option<String>, String> {
    let mut zip = open_zip(backup)?;
    let (_, has) = read_about(&mut zip)?;
    if let Some(missing) = items.iter().find(|item| !has.contains(item)) {
        return Err(format!("That backup doesn't have {} in it.", label(missing)));
    }
    let wanted = |item: &str| items.iter().any(|i| i == item);

    let storage = if wanted("settings") {
        Some(read_entry(&mut zip, STORAGE_FILE).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default())
    } else {
        None
    };

    for item in items {
        let Some(name) = database_of(item) else { continue };
        let bytes = read_entry(&mut zip, name).ok_or_else(|| format!("{name} in the backup can't be read."))?;
        let path = scratch.join(name);
        fs::write(&path, bytes).map_err(|e| format!("Could not unpack {name}: {e}"))?;
        let ok: String = Connection::open(&path)
            .and_then(|c| c.query_row("PRAGMA quick_check", [], |r| r.get(0)))
            .map_err(|e| format!("{name} in the backup can't be read: {e}"))?;
        if ok != "ok" {
            return Err(format!("{name} in the backup is damaged."));
        }
    }

    if wanted("vault") {
        let notes = scratch.join("vault");
        fs::create_dir_all(&notes).map_err(|e| format!("Could not unpack the notes: {e}"))?;
        for i in 0..zip.len() {
            let mut entry = zip.by_index(i).map_err(|e| format!("Could not unpack the notes: {e}"))?;
            // A name that would climb out of the folder, like `../x`, is no note of ours.
            let Some(name) = entry.enclosed_name() else { continue };
            let Ok(inside) = name.strip_prefix("vault") else { continue };
            if inside.as_os_str().is_empty() {
                continue;
            }
            let target = notes.join(inside);
            if entry.is_dir() {
                fs::create_dir_all(&target).map_err(|e| format!("Could not unpack the notes: {e}"))?;
            } else {
                if let Some(parent) = target.parent() {
                    fs::create_dir_all(parent).map_err(|e| format!("Could not unpack the notes: {e}"))?;
                }
                let mut file = fs::File::create(&target).map_err(|e| format!("Could not unpack {}: {e}", inside.display()))?;
                std::io::copy(&mut entry, &mut file).map_err(|e| format!("Could not unpack {}: {e}", inside.display()))?;
            }
        }
    }
    Ok(storage)
}

/// Copies the unpacked databases over the ones in use. One that wasn't unpacked is left
/// as it is.
fn restore(dbs: &mut [(&str, &mut Connection)], scratch: &Path) -> Result<(), String> {
    for (name, conn) in dbs.iter_mut() {
        let path = scratch.join(*name);
        if path.exists() {
            conn.restore(DatabaseName::Main, &path, None::<fn(rusqlite::backup::Progress)>)
                .map_err(|e| format!("Could not put back {name}: {e}"))?;
        }
    }
    Ok(())
}

/// Makes the vault at `root` what's in `notes`: notes the backup has are written back, and
/// ones made since are removed. They're all in the backup made just before, if wanted.
fn put_back_vault(notes: &Path, root: &Path) -> Result<(), String> {
    fs::create_dir_all(root).map_err(|e| format!("Could not make the vault folder: {e}"))?;
    let wanted = crate::backup::vault_entries(notes);
    let keep: HashSet<&str> = wanted.iter().map(|(inside, _, _)| inside.as_str()).collect();
    let fail = |path: &Path, e: std::io::Error| format!("Could not put back {}: {e}", path.display());

    // Deepest first, so a folder is emptied before it's removed.
    let mut current = crate::backup::vault_entries(root);
    current.sort_by_key(|(inside, _, _)| std::cmp::Reverse(inside.matches('/').count()));
    for (inside, path, is_folder) in current {
        if keep.contains(inside.as_str()) {
            continue;
        }
        if is_folder {
            fs::remove_dir_all(&path).map_err(|e| fail(&path, e))?;
        } else {
            fs::remove_file(&path).map_err(|e| fail(&path, e))?;
        }
    }

    for (inside, from, is_folder) in &wanted {
        let to = root.join(inside);
        if *is_folder {
            fs::create_dir_all(&to).map_err(|e| fail(&to, e))?;
        } else {
            if let Some(parent) = to.parent() {
                fs::create_dir_all(parent).map_err(|e| fail(parent, e))?;
            }
            fs::copy(from, &to).map_err(|e| fail(&to, e))?;
        }
    }
    Ok(())
}

fn default_name() -> String {
    format!("{BEFORE_RESTORE_PREFIX}{}.zip", Local::now().format("%Y-%m-%d %H%M"))
}

// ── Automatic backups ─────────────────────────────────────────────────────

const AUTO_FOLDER: &str = "Dev Toolkit Backups";
/// Automatic backups are named this. Only they are ever cleared away, never a backup saved
/// by hand. The second is what they were called before items had schedules.
const AUTO_PREFIXES: [&str; 2] = ["Backup ", "Daily backup "];
const BEFORE_RESTORE_PREFIX: &str = "Dev Toolkit backup ";
const DATE_FORMAT: &str = "%Y-%m-%d";

/// An automatic backup in the folder.
struct Found {
    date: NaiveDate,
    path: PathBuf,
    bytes: u64,
    /// When it was made, in milliseconds since 1970.
    made: i64,
    items: Vec<String>,
}

fn auto_folder(folder: &str) -> Result<PathBuf, String> {
    if !folder.trim().is_empty() {
        return Ok(PathBuf::from(folder));
    }
    dirs::document_dir().map(|d| d.join(AUTO_FOLDER)).ok_or_else(|| "Couldn't find your Documents folder.".into())
}

/// The backups in `folder` named `{prefix}{date}…zip`, oldest first, with their dates.
fn dated(folder: &Path, prefixes: &[&str]) -> Vec<(NaiveDate, PathBuf, fs::Metadata)> {
    let mut found: Vec<_> = fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            let rest = prefixes.iter().find_map(|p| name.strip_prefix(p))?.strip_suffix(".zip")?;
            let date = NaiveDate::parse_from_str(rest.get(..10)?, DATE_FORMAT).ok()?;
            let metadata = entry.metadata().ok().filter(|m| m.is_file())?;
            Some((date, entry.path(), metadata))
        })
        .collect();
    found.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)));
    found
}

/// The automatic backups in `folder`, oldest first. One that can't be read is skipped.
fn automatic(folder: &Path) -> Vec<Found> {
    let mut found: Vec<Found> = dated(folder, &AUTO_PREFIXES)
        .into_iter()
        .filter_map(|(date, path, metadata)| {
            let (made, items) = read_about(&mut open_zip(&path).ok()?).ok()?;
            Some(Found { date, path, bytes: metadata.len(), made, items })
        })
        .collect();
    found.sort_by_key(|f| (f.date, f.made));
    found
}

/// The newest backup with `item` in it.
fn newest_with<'a>(found: &'a [Found], item: &str) -> Option<&'a Found> {
    found.iter().rev().find(|f| f.items.iter().any(|i| i == item))
}

/// The last time anything in a database changed or was deleted, in milliseconds.
fn last_change(conn: &Connection) -> i64 {
    let tables: Vec<String> = conn
        .prepare("SELECT name FROM sqlite_master WHERE type = 'table'")
        .and_then(|mut s| s.query_map([], |r| r.get(0))?.collect())
        .unwrap_or_default();
    let mut latest = 0;
    for table in tables {
        let sql = if table == "sync_tombstones" {
            "SELECT MAX(deleted_at) FROM sync_tombstones".to_string()
        } else {
            format!("SELECT MAX(sync_updated_at) FROM \"{table}\"")
        };
        // Tables that aren't tracked have no such column, and are skipped.
        if let Ok(Some(at)) = conn.query_row(&sql, [], |r| r.get::<_, Option<i64>>(0)) {
            latest = latest.max(at);
        }
    }
    latest
}

/// Deletes automatic backups older than `keep_days` (none, when it's 0). The newest backup
/// of each item is kept whatever its age, so something left alone for months still has one.
fn clear_old(folder: &Path, keep_days: u32, today: NaiveDate) -> usize {
    if keep_days == 0 {
        return 0;
    }
    let cutoff = today - chrono::Duration::days(keep_days as i64);
    let found = automatic(folder);
    let mut keep: HashSet<&Path> = ITEMS.iter().filter_map(|(item, _)| newest_with(&found, item)).map(|f| f.path.as_path()).collect();
    if let Some(last) = found.last() {
        keep.insert(&last.path);
    }
    found
        .iter()
        .filter(|f| f.date < cutoff && !keep.contains(f.path.as_path()))
        .filter(|f| fs::remove_file(&f.path).is_ok())
        .count()
}

/// The copies made before restoring are cleared away after the same time, keeping the newest.
fn clear_before_restore(folder: &Path, keep_days: u32, today: NaiveDate) {
    if keep_days == 0 {
        return;
    }
    let cutoff = today - chrono::Duration::days(keep_days as i64);
    let found = dated(folder, &[BEFORE_RESTORE_PREFIX]);
    let keep = found.len().saturating_sub(1);
    for (_, path, _) in found.iter().take(keep).filter(|(date, _, _)| *date < cutoff) {
        let _ = fs::remove_file(path);
    }
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct AutoBackup {
    path: String,
    bytes: u64,
    made: i64,
    items: Vec<String>,
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct AutoStatus {
    folder: String,
    latest: Option<AutoBackup>,
    count: usize,
    /// When each item was last backed up, in milliseconds since 1970.
    last_by_item: HashMap<String, i64>,
    /// One was made just now.
    made: bool,
    /// Old ones cleared away just now.
    removed: usize,
    /// Why none was made, when one wasn't.
    skipped: Option<String>,
}

fn auto_status(folder: &Path, made: bool, removed: usize, skipped: Option<String>) -> AutoStatus {
    let found = automatic(folder);
    AutoStatus {
        folder: folder.to_string_lossy().into_owned(),
        latest: found.last().map(|f| AutoBackup {
            path: f.path.to_string_lossy().into_owned(),
            bytes: f.bytes,
            made: f.made,
            items: f.items.clone(),
        }),
        count: found.len(),
        last_by_item: ITEMS
            .iter()
            .filter_map(|(item, _)| newest_with(&found, item).map(|f| (item.to_string(), f.made)))
            .collect(),
        made,
        removed,
        skipped,
    }
}

/// How often each item is backed up: "daily", "weekly", or anything else for never.
type Schedule = HashMap<String, String>;

/// Backs up each item that's due and has changed since its last backup, all in one file,
/// then clears away the old ones. With `force`, every item that's on is backed up now.
#[allow(clippy::too_many_arguments)]
fn back_up_auto(
    all: &[(&str, &Connection)],
    storage: &str,
    vault: Option<&Path>,
    schedule: &Schedule,
    folder: &Path,
    keep_days: u32,
    force: bool,
    today: NaiveDate,
) -> Result<AutoStatus, String> {
    fs::create_dir_all(folder).map_err(|e| format!("Couldn't create the backups folder: {e}"))?;
    if vault.is_some_and(|root| crate::backup::is_inside(folder, root)) {
        return Err("The backups folder can't be inside the vault, or each backup would hold the ones before it.".into());
    }
    let found = automatic(folder);

    let mut on = Vec::new();
    let mut due = Vec::new();
    for (item, database) in ITEMS {
        let every = match schedule.get(item).map(String::as_str) {
            Some("daily") => 1,
            Some("weekly") => 7,
            _ => continue,
        };
        if item == "vault" && !vault.is_some_and(Path::is_dir) {
            continue;
        }
        on.push(item);
        let Some(last) = newest_with(&found, item) else {
            due.push(item.to_string());
            continue;
        };
        if force {
            due.push(item.to_string());
            continue;
        }
        if (today - last.date).num_days() < every {
            continue;
        }
        let changed = match (item, database) {
            (_, Some(db)) => all.iter().find(|(d, _)| *d == db).is_some_and(|(_, conn)| last_change(conn) > last.made),
            ("vault", _) => vault.is_some_and(|root| crate::backup::last_change(root) > last.made),
            _ => open_zip(&last.path).ok().and_then(|mut z| read_entry(&mut z, STORAGE_FILE)).as_deref() != Some(storage.as_bytes()),
        };
        if changed {
            due.push(item.to_string());
        }
    }

    let skipped = if on.is_empty() {
        Some("Nothing is set to be backed up.".to_string())
    } else if due.is_empty() {
        Some("Nothing is due, or nothing has changed since it was last backed up.".to_string())
    } else {
        None
    };
    if skipped.is_none() {
        let mut path = folder.join(format!("{}{}.zip", AUTO_PREFIXES[0], today.format(DATE_FORMAT)));
        if path.exists() {
            path = folder.join(format!("{}{} {}.zip", AUTO_PREFIXES[0], today.format(DATE_FORMAT), Local::now().format("%H%M%S%3f")));
        }
        save(&Contents::pick(all, storage, vault, &due), &path)?;
    }
    let removed = clear_old(folder, keep_days, today);
    Ok(auto_status(folder, skipped.is_none(), removed, skipped))
}

// ── Commands ──────────────────────────────────────────────────────────────

/// What to call a backup saved by hand.
#[tauri::command]
pub fn data_backup_name() -> String {
    default_name()
}

/// Saves the `items` to `out`. `storage` is what the page keeps, for the settings item;
/// `vault` is the vault's folder, for the vault item.
#[tauri::command]
pub async fn data_backup_save(app: AppHandle, out: String, items: Vec<String>, storage: String, vault: Option<String>) -> Result<u64, String> {
    tauri::async_runtime::spawn_blocking(move || {
        if items.is_empty() {
            return Err("Pick something to back up.".to_string());
        }
        let guards = lock_all(&app)?;
        let all: Vec<(&str, &Connection)> = guards.iter().map(|(n, g)| (*n, &**g)).collect();
        save(&Contents::pick(&all, &storage, vault.as_deref().map(Path::new), &items), Path::new(&out))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupSummary {
    made: i64,
    items: Vec<String>,
}

/// When a backup was made and what's in it, to choose what to put back.
#[tauri::command]
pub async fn data_backup_inspect(path: String) -> Result<BackupSummary, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let (made, items) = read_about(&mut open_zip(Path::new(&path))?)?;
        Ok(BackupSummary { made, items })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Restored {
    /// What the page had kept, as JSON, for it to put back, when settings were put back.
    storage: Option<String>,
    /// The backup of how things were just before, in case this was a mistake.
    before: String,
}

/// Puts the `items` back from a backup. A backup of how those are now is made first, in
/// the app's data folder. `storage` is what the page keeps now and `vault` the vault's
/// folder, for that backup and to put the notes back into.
#[tauri::command]
pub async fn data_backup_restore(app: AppHandle, path: String, items: Vec<String>, storage: String, vault: Option<String>) -> Result<Restored, String> {
    tauri::async_runtime::spawn_blocking(move || {
        if items.is_empty() {
            return Err("Pick something to put back.".to_string());
        }
        let with_vault = items.iter().any(|i| i == "vault");
        if with_vault && vault.is_none() {
            return Err("Couldn't find the Vault's folder.".to_string());
        }
        let scratch = Scratch::new()?;
        let kept = unpack(Path::new(&path), &scratch.0, &items)?;

        let folder = app.path().app_data_dir().map_err(|e| e.to_string())?.join("Backups before restoring");
        fs::create_dir_all(&folder).map_err(|e| format!("Could not make {}: {e}", folder.display()))?;
        let before = folder.join(default_name());

        let mut guards = lock_all(&app)?;
        {
            let all: Vec<(&str, &Connection)> = guards.iter().map(|(n, g)| (*n, &**g)).collect();
            save(&Contents::pick(&all, &storage, vault.as_deref().map(Path::new), &items), &before)?;
        }
        let mut dbs: Vec<(&str, &mut Connection)> = guards.iter_mut().map(|(n, g)| (*n, &mut **g)).collect();
        restore(&mut dbs, &scratch.0)?;
        if let (true, Some(root)) = (with_vault, &vault) {
            put_back_vault(&scratch.0.join("vault"), Path::new(root))?;
        }
        Ok(Restored { storage: kept, before: before.to_string_lossy().into_owned() })
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Makes the automatic backup if anything is due (everything that's on, with `force`), in
/// `folder` (empty for Documents\Dev Toolkit Backups), and clears away those older than
/// `keep_days`, and the copies kept from before restoring.
#[tauri::command]
pub async fn data_backup_auto(
    app: AppHandle,
    folder: String,
    keep_days: u32,
    schedule: Schedule,
    storage: String,
    vault: Option<String>,
    force: bool,
) -> Result<AutoStatus, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let folder = auto_folder(&folder)?;
        let today = Local::now().date_naive();
        let status = {
            let guards = lock_all(&app)?;
            let all: Vec<(&str, &Connection)> = guards.iter().map(|(n, g)| (*n, &**g)).collect();
            back_up_auto(&all, &storage, vault.as_deref().map(Path::new), &schedule, &folder, keep_days, force, today)?
        };
        if let Ok(data) = app.path().app_data_dir() {
            clear_before_restore(&data.join("Backups before restoring"), keep_days, today);
        }
        Ok(status)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// The automatic backups and when each item was last backed up, without making one.
#[tauri::command]
pub async fn data_backup_auto_status(folder: String) -> Result<AutoStatus, String> {
    tauri::async_runtime::spawn_blocking(move || Ok(auto_status(&auto_folder(&folder)?, false, 0, None)))
        .await
        .map_err(|e| e.to_string())?
}

/// Shows the backups folder in Explorer, making it if there are none yet.
#[tauri::command]
pub fn data_backup_open_folder(folder: String) -> Result<(), String> {
    let folder = auto_folder(&folder)?;
    fs::create_dir_all(&folder).map_err(|e| format!("Couldn't create the backups folder: {e}"))?;
    tauri_plugin_opener::open_path(&folder, None::<&str>).map_err(|e| format!("Couldn't open the folder: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    /// Every file in a folder and what's in it, with `/` between folders.
    fn files(root: &Path) -> Vec<(String, String)> {
        crate::backup::vault_entries(root)
            .into_iter()
            .filter(|(_, _, is_folder)| !is_folder)
            .map(|(inside, path, _)| (inside, fs::read_to_string(path).unwrap()))
            .collect()
    }

    /// A tracked database with one row, like the app's.
    fn db() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("CREATE TABLE things (id TEXT PRIMARY KEY, name TEXT);").unwrap();
        crate::sync_track::track(&conn, "things", &["id"]).unwrap();
        conn.execute("INSERT INTO things (id, name) VALUES ('a', 'kept')", []).unwrap();
        conn
    }

    fn names(conn: &Connection) -> Vec<String> {
        let mut stmt = conn.prepare("SELECT name FROM things ORDER BY name").unwrap();
        stmt.query_map([], |r| r.get(0)).unwrap().map(|r| r.unwrap()).collect()
    }

    fn day(d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, d).unwrap()
    }

    fn file_names(folder: &Path) -> Vec<String> {
        automatic(folder).iter().map(|f| f.path.file_name().unwrap().to_string_lossy().into_owned()).collect()
    }

    #[test]
    fn puts_back_only_what_is_asked_for() {
        let dir = Scratch::new().unwrap();
        let vault = dir.0.join("Vault");
        fs::create_dir_all(vault.join("Projects/Empty")).unwrap();
        fs::write(vault.join("Today.md"), "first").unwrap();
        fs::write(vault.join("Projects/Plan.md"), "plan").unwrap();
        let (mut gantt, mut planner) = (db(), db());

        let out = dir.0.join("backup.zip");
        {
            let all = [("gantt.db", &gantt), ("planner.db", &planner)];
            let contents = Contents::pick(&all, r#"{"theme":"dark"}"#, Some(&vault), &strings(&["vault", "gantt", "planner", "settings"]));
            save(&contents, &out).unwrap();
        }
        let (_, items) = read_about(&mut open_zip(&out).unwrap()).unwrap();
        assert_eq!(items, ["vault", "gantt", "planner", "settings"]);

        // Changed, added and deleted since.
        gantt.execute("UPDATE things SET name = 'gantt changed'", []).unwrap();
        planner.execute("UPDATE things SET name = 'planner changed'", []).unwrap();
        fs::write(vault.join("Today.md"), "changed").unwrap();
        fs::create_dir_all(vault.join("New")).unwrap();
        fs::write(vault.join("New/Idea.md"), "idea").unwrap();
        fs::remove_file(vault.join("Projects/Plan.md")).unwrap();

        // Only the Gantt chart and the notes.
        let scratch = dir.0.join("unpacked");
        fs::create_dir_all(&scratch).unwrap();
        assert_eq!(unpack(&out, &scratch, &strings(&["gantt", "vault"])).unwrap(), None);
        restore(&mut [("gantt.db", &mut gantt), ("planner.db", &mut planner)], &scratch).unwrap();
        put_back_vault(&scratch.join("vault"), &vault).unwrap();

        assert_eq!(names(&gantt), ["kept"]);
        assert_eq!(names(&planner), ["planner changed"]);
        assert_eq!(
            files(&vault),
            [("Projects/Plan.md".to_string(), "plan".to_string()), ("Today.md".to_string(), "first".to_string())]
        );
        assert!(vault.join("Projects/Empty").is_dir());
        assert!(!vault.join("New").exists());

        // Settings come back when asked for, and only what's in it can be.
        let again = dir.0.join("again");
        fs::create_dir_all(&again).unwrap();
        assert_eq!(unpack(&out, &again, &strings(&["settings"])).unwrap().as_deref(), Some(r#"{"theme":"dark"}"#));
        assert_eq!(unpack(&out, &again, &strings(&["projects"])).unwrap_err(), "That backup doesn't have Projects in it.");
    }

    #[test]
    fn reads_backups_from_before_items() {
        let dir = Scratch::new().unwrap();
        let old = dir.0.join("old.zip");
        let mut zip = zip::ZipWriter::new(fs::File::create(&old).unwrap());
        for (name, text) in [(ABOUT_FILE, r#"{"format": 1, "app_version": "0.1.0", "made": 5}"#), (STORAGE_FILE, "{}"), ("gantt.db", "")] {
            zip.start_file(name, SimpleFileOptions::default()).unwrap();
            zip.write_all(text.as_bytes()).unwrap();
        }
        zip.finish().unwrap();
        assert_eq!(read_about(&mut open_zip(&old).unwrap()).unwrap(), (5, strings(&["gantt", "settings"])));
    }

    #[test]
    fn backs_up_each_item_on_its_schedule() {
        let dir = Scratch::new().unwrap();
        let folder = dir.0.join("Dev Toolkit Backups");
        let vault = dir.0.join("Vault");
        fs::create_dir_all(&vault).unwrap();
        fs::write(vault.join("Note.md"), "one").unwrap();
        let (gantt, planner) = (db(), db());
        let all = [("gantt.db", &gantt), ("planner.db", &planner)];
        let schedule: Schedule = [("vault", "daily"), ("gantt", "daily"), ("planner", "off"), ("settings", "weekly")]
            .into_iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        let run = |storage: &str, force: bool, d: NaiveDate| back_up_auto(&all, storage, Some(&vault), &schedule, &folder, 30, force, d).unwrap();

        // The first time, everything that's on.
        let first = run("{}", false, day(1));
        assert!(first.made);
        assert_eq!(first.latest.as_ref().unwrap().items, ["vault", "gantt", "settings"]);
        assert!(first.latest.unwrap().path.ends_with("Backup 2026-12-01.zip"));

        // Once a day, and the next day only if something changed.
        assert!(!run("{}", false, day(1)).made);
        assert!(!run("{}", false, day(2)).made);

        // A note changed: only the Vault. Settings changed too, but they're weekly.
        std::thread::sleep(std::time::Duration::from_millis(20));
        fs::write(vault.join("Note.md"), "two").unwrap();
        let notes = run(r#"{"theme":"light"}"#, false, day(3));
        assert_eq!(notes.latest.unwrap().items, ["vault"]);

        // A week on, the settings are due.
        assert_eq!(run(r#"{"theme":"light"}"#, false, day(8)).latest.unwrap().items, ["settings"]);

        // A Gantt change.
        std::thread::sleep(std::time::Duration::from_millis(20));
        gantt.execute("UPDATE things SET name = 'changed'", []).unwrap();
        assert_eq!(run(r#"{"theme":"light"}"#, false, day(9)).latest.unwrap().items, ["gantt"]);

        // Back up now: everything that's on, again, without replacing today's.
        let now = run(r#"{"theme":"light"}"#, true, day(9));
        assert_eq!(now.latest.as_ref().unwrap().items, ["vault", "gantt", "settings"]);
        assert_eq!(now.count, 5);

        // Long after, old ones go but the newest of each item stays, and so does one saved by hand.
        fs::write(folder.join("Dev Toolkit backup 2026-12-01 0900.zip"), b"mine").unwrap();
        let later = run(r#"{"theme":"light"}"#, false, NaiveDate::from_ymd_opt(2027, 2, 1).unwrap());
        assert!(!later.made);
        assert_eq!(later.removed, 4);
        assert_eq!(later.count, 1);
        assert_eq!(later.last_by_item.len(), 3);
        assert!(folder.join("Dev Toolkit backup 2026-12-01 0900.zip").exists());
    }

    #[test]
    fn keeps_the_newest_of_each_item() {
        let dir = Scratch::new().unwrap();
        let (gantt, planner) = (db(), db());
        let all = [("gantt.db", &gantt), ("planner.db", &planner)];
        let make = |name: &str, items: &[&str]| save(&Contents::pick(&all, "{}", None, &strings(items)), &dir.0.join(name)).unwrap();
        make("Backup 2026-01-01.zip", &["gantt"]);
        make("Backup 2026-02-01.zip", &["planner"]);
        make("Backup 2026-03-01.zip", &["planner"]);
        make("Daily backup 2026-11-30.zip", &["planner"]);

        assert_eq!(clear_old(&dir.0, 0, day(1)), 0);
        // The Gantt chart's only backup is old, but it stays; the older Planner ones go.
        assert_eq!(clear_old(&dir.0, 30, day(1)), 2);
        assert_eq!(file_names(&dir.0), ["Backup 2026-01-01.zip", "Daily backup 2026-11-30.zip"]);
    }

    #[test]
    fn wont_back_up_into_the_vault() {
        let dir = Scratch::new().unwrap();
        let conn = db();
        let schedule: Schedule = [("vault".to_string(), "daily".to_string())].into_iter().collect();
        let err = back_up_auto(&[("gantt.db", &conn)], "{}", Some(&dir.0), &schedule, &dir.0.join("Backups"), 30, false, day(1)).unwrap_err();
        assert!(err.contains("can't be inside the vault"));
    }

    #[test]
    fn turns_away_other_files() {
        let dir = Scratch::new().unwrap();
        let other = dir.0.join("other.zip");
        fs::write(&other, b"not a zip").unwrap();
        assert_eq!(unpack(&other, &dir.0, &[]).unwrap_err(), "That isn't a Dev Toolkit backup.");

        let newer = dir.0.join("newer.zip");
        let mut zip = zip::ZipWriter::new(fs::File::create(&newer).unwrap());
        zip.start_file(ABOUT_FILE, SimpleFileOptions::default()).unwrap();
        zip.write_all(br#"{"format": 99, "app_version": "9.0.0", "made": 0}"#).unwrap();
        zip.finish().unwrap();
        assert!(unpack(&newer, &dir.0, &[]).unwrap_err().contains("newer Dev Toolkit (9.0.0)"));
    }
}
