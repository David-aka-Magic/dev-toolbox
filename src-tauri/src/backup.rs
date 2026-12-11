//! Daily backups of the Vault: the whole folder zipped into one file a day, kept in a
//! folder of its own next to the vault (not inside it), with old ones cleared away.
//!
//! Nothing here runs on a timer. The page asks once when the app starts and then every
//! hour; a backup is only made if there isn't one for today and the vault has changed
//! since the last one, so leaving the vault alone for a month doesn't pile up copies.

use chrono::{Local, NaiveDate};
use serde::Serialize;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use zip::write::SimpleFileOptions;
use zip::CompressionMethod;

const FOLDER_NAME: &str = "Vault Backups";
const DATE_FORMAT: &str = "%Y-%m-%d";
/// Already squeezed, so deflating them again only costs time.
const STORED_EXTENSIONS: [&str; 9] = ["png", "jpg", "jpeg", "gif", "webp", "zip", "7z", "mp4", "mp3"];
const ATTR_REPARSE_POINT: u32 = 0x400;

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct BackupInfo {
    path: String,
    name: String,
    bytes: u64,
    /// When it was made, in milliseconds since 1970.
    made: i64,
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct BackupStatus {
    folder: String,
    latest: Option<BackupInfo>,
    count: usize,
    /// A backup was made just now.
    made: bool,
    /// Old backups cleared away just now.
    removed: usize,
    /// Why no backup was made, when one wasn't.
    skipped: Option<String>,
}

struct Found {
    date: NaiveDate,
    path: PathBuf,
    metadata: fs::Metadata,
}

async fn blocking<T: Send + 'static>(work: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
    tokio::task::spawn_blocking(work).await.map_err(|e| format!("Task join error: {e}"))?
}

/// Backups are named after the vault's folder, so two vaults can share a backups folder.
fn vault_name(root: &Path) -> String {
    root.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_else(|| "Vault".into())
}

fn backup_name(vault: &str, date: NaiveDate) -> String {
    format!("{vault} {}.zip", date.format(DATE_FORMAT))
}

fn default_folder() -> Result<PathBuf, String> {
    dirs::document_dir().map(|documents| documents.join(FOLDER_NAME)).ok_or_else(|| "Couldn't find your Documents folder.".into())
}

fn folder_or_default(folder: &str) -> Result<PathBuf, String> {
    if folder.trim().is_empty() {
        default_folder()
    } else {
        Ok(PathBuf::from(folder))
    }
}

/// This vault's backups, oldest first.
fn list(folder: &Path, vault: &str) -> Vec<Found> {
    let prefix = format!("{vault} ");
    let mut found: Vec<Found> = fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            let date = name.strip_prefix(&prefix)?.strip_suffix(".zip")?;
            let date = NaiveDate::parse_from_str(date, DATE_FORMAT).ok()?;
            let metadata = entry.metadata().ok().filter(|m| m.is_file())?;
            Some(Found { date, path: entry.path(), metadata })
        })
        .collect();
    found.sort_by_key(|f| f.date);
    found
}

fn info(found: &Found) -> BackupInfo {
    let made = found
        .metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(SystemTime::UNIX_EPOCH).ok())
        .map(|age| age.as_millis() as i64)
        .unwrap_or(0);
    BackupInfo {
        path: found.path.to_string_lossy().into_owned(),
        name: found.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
        bytes: found.metadata.len(),
        made,
    }
}

#[cfg(windows)]
fn is_link(metadata: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    metadata.file_attributes() & ATTR_REPARSE_POINT != 0
}

#[cfg(not(windows))]
fn is_link(metadata: &fs::Metadata) -> bool {
    metadata.file_type().is_symlink()
}

/// Everything in the vault, as (path inside the vault with `/`, full path, is a folder).
/// Links to other folders aren't followed: what they point at isn't part of the vault.
fn vault_entries(root: &Path) -> Vec<(String, PathBuf, bool)> {
    let mut entries = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(folder) = stack.pop() {
        let Ok(read) = fs::read_dir(&folder) else { continue };
        for entry in read.flatten() {
            let Ok(metadata) = fs::symlink_metadata(entry.path()) else { continue };
            if is_link(&metadata) {
                continue;
            }
            let path = entry.path();
            let inside = path.strip_prefix(root).unwrap_or(&path).iter().map(|p| p.to_string_lossy()).collect::<Vec<_>>().join("/");
            if metadata.is_dir() {
                stack.push(path.clone());
                entries.push((inside, path, true));
            } else if metadata.is_file() {
                entries.push((inside, path, false));
            }
        }
    }
    entries.sort();
    entries
}

/// The last time anything in the vault changed. Folders count too: deleting or renaming
/// a note changes its folder's time, not any file's.
fn last_change(root: &Path) -> Option<SystemTime> {
    let mut latest = fs::metadata(root).and_then(|m| m.modified()).ok();
    for (_, path, _) in vault_entries(root) {
        if let Ok(time) = fs::metadata(&path).and_then(|m| m.modified()) {
            latest = Some(latest.map_or(time, |l| l.max(time)));
        }
    }
    latest
}

/// Zips the vault into `target`, written under another name first so a backup cut short
/// never looks like a whole one. Returns its size.
fn zip_vault(root: &Path, target: &Path) -> Result<u64, String> {
    let part = target.with_extension("zip.part");
    let result = (|| -> Result<(), String> {
        let file = fs::File::create(&part).map_err(|e| format!("Couldn't create the backup: {e}"))?;
        let mut zip = zip::ZipWriter::new(io::BufWriter::new(file));
        let deflated = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated).large_file(true);
        let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored).large_file(true);
        for (inside, path, is_folder) in vault_entries(root) {
            if is_folder {
                // Kept even when empty, so empty nodes come back too.
                zip.add_directory(format!("{inside}/"), stored).map_err(|e| e.to_string())?;
                continue;
            }
            let extension = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
            let options = if STORED_EXTENSIONS.contains(&extension.as_str()) { stored } else { deflated };
            // A file in use or locked is left out rather than failing the whole backup.
            let Ok(mut source) = fs::File::open(&path) else { continue };
            zip.start_file(inside, options).map_err(|e| e.to_string())?;
            io::copy(&mut source, &mut zip).map_err(|e| format!("Couldn't read {}: {e}", path.display()))?;
        }
        zip.finish().map_err(|e| e.to_string())?;
        Ok(())
    })();
    if let Err(error) = result {
        let _ = fs::remove_file(&part);
        return Err(error);
    }
    fs::rename(&part, target).map_err(|e| {
        let _ = fs::remove_file(&part);
        format!("Couldn't finish the backup: {e}")
    })?;
    fs::metadata(target).map(|m| m.len()).map_err(|e| e.to_string())
}

/// Is `inner` the same folder as `outer`, or somewhere inside it?
fn is_inside(inner: &Path, outer: &Path) -> bool {
    match (inner.canonicalize(), outer.canonicalize()) {
        (Ok(inner), Ok(outer)) => inner.starts_with(outer),
        _ => false,
    }
}

fn status(folder: &Path, vault: &str, made: bool, removed: usize, skipped: Option<String>) -> BackupStatus {
    let backups = list(folder, vault);
    BackupStatus {
        folder: folder.to_string_lossy().into_owned(),
        latest: backups.last().map(info),
        count: backups.len(),
        made,
        removed,
        skipped,
    }
}

/// Makes today's backup if one is due, or always when `force`, then clears away backups
/// older than `keep_days` (none, when it's 0). The newest is always kept.
fn back_up(root: &Path, folder: &Path, keep_days: u32, force: bool, today: NaiveDate) -> Result<BackupStatus, String> {
    let vault = vault_name(root);
    if !root.is_dir() {
        return Ok(status(folder, &vault, false, 0, Some("There's no vault to back up yet.".into())));
    }
    fs::create_dir_all(folder).map_err(|e| format!("Couldn't create the backups folder: {e}"))?;
    if is_inside(folder, root) {
        return Err("The backups folder can't be inside the vault, or each backup would hold the ones before it.".into());
    }

    let backups = list(folder, &vault);
    let newest = backups.last();
    let skipped = if force {
        None
    } else if newest.is_some_and(|b| b.date == today) {
        Some("Already backed up today.".to_string())
    } else {
        let backed_up = newest.and_then(|b| b.metadata.modified().ok());
        match (backed_up, last_change(root)) {
            (Some(backed_up), Some(changed)) if changed <= backed_up => Some("Nothing has changed since the last backup.".to_string()),
            _ => None,
        }
    };

    let made = skipped.is_none();
    if made {
        zip_vault(root, &folder.join(backup_name(&vault, today)))?;
    }

    let mut removed = 0;
    if keep_days > 0 {
        let cutoff = today - chrono::Duration::days(keep_days as i64);
        let backups = list(folder, &vault);
        let keep = backups.len().saturating_sub(1);
        for old in backups.iter().take(keep).filter(|b| b.date < cutoff) {
            if fs::remove_file(&old.path).is_ok() {
                removed += 1;
            }
        }
    }
    Ok(status(folder, &vault, made, removed, skipped))
}

// ── Commands ──────────────────────────────────────────────────────────────

/// Where backups go unless Settings says otherwise.
#[tauri::command]
pub fn vault_backup_default_folder() -> Result<String, String> {
    default_folder().map(|folder| folder.to_string_lossy().into_owned())
}

/// Backs the vault up if a backup is due, or right away when `force`.
#[tauri::command]
pub async fn vault_backup(root: String, folder: String, keep_days: u32, force: bool) -> Result<BackupStatus, String> {
    blocking(move || back_up(Path::new(&root), &folder_or_default(&folder)?, keep_days, force, Local::now().date_naive())).await
}

/// Shows the backups folder in Explorer, creating it if there are no backups yet.
#[tauri::command]
pub fn vault_backup_open_folder(folder: String) -> Result<(), String> {
    let folder = folder_or_default(&folder)?;
    fs::create_dir_all(&folder).map_err(|e| format!("Couldn't create the backups folder: {e}"))?;
    tauri_plugin_opener::open_path(&folder, None::<&str>).map_err(|e| format!("Couldn't open the folder: {e}"))
}

/// The newest backup and how many there are, without making one.
#[tauri::command]
pub async fn vault_backup_status(root: String, folder: String) -> Result<BackupStatus, String> {
    blocking(move || {
        let folder = folder_or_default(&folder)?;
        Ok(status(&folder, &vault_name(Path::new(&root)), false, 0, None))
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Temp(PathBuf);
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// A vault with a note at the top, one in a node, a picture and an empty node.
    fn setup() -> (Temp, PathBuf, PathBuf) {
        let base = std::env::temp_dir().join(format!("dev-toolkit-backup-test-{}", uuid::Uuid::new_v4()));
        let root = base.join("My Vault");
        let folder = base.join("Backups");
        fs::create_dir_all(root.join("Projects")).unwrap();
        fs::create_dir_all(root.join("Empty node")).unwrap();
        fs::create_dir_all(root.join("attachments")).unwrap();
        fs::write(root.join("Inbox.md"), "# Inbox\n".repeat(200)).unwrap();
        fs::write(root.join("Projects").join("Plan.md"), "- [ ] Ship it\n").unwrap();
        fs::write(root.join("attachments").join("pic.png"), [137u8, 80, 78, 71, 1, 2, 3]).unwrap();
        (Temp(base), root, folder)
    }

    fn day(text: &str) -> NaiveDate {
        NaiveDate::parse_from_str(text, DATE_FORMAT).unwrap()
    }

    #[test]
    fn a_backup_holds_the_whole_vault() {
        let (_temp, root, folder) = setup();
        let result = back_up(&root, &folder, 30, false, day("2026-12-09")).unwrap();
        assert!(result.made);
        let latest = result.latest.unwrap();
        assert_eq!(latest.name, "My Vault 2026-12-09.zip");

        let mut archive = zip::ZipArchive::new(fs::File::open(&latest.path).unwrap()).unwrap();
        let mut names: Vec<String> = (0..archive.len()).map(|i| archive.by_index(i).unwrap().name().to_string()).collect();
        names.sort();
        assert_eq!(names, ["Empty node/", "Inbox.md", "Projects/", "Projects/Plan.md", "attachments/", "attachments/pic.png"]);
        let mut plan = String::new();
        io::Read::read_to_string(&mut archive.by_name("Projects/Plan.md").unwrap(), &mut plan).unwrap();
        assert_eq!(plan, "- [ ] Ship it\n");
        // Repeated text squeezes down well.
        assert!(latest.bytes < 1600, "{} bytes", latest.bytes);
        assert!(!folder.join("My Vault 2026-12-09.zip.part").exists());
    }

    #[test]
    fn one_a_day_and_only_when_something_changed() {
        let (_temp, root, folder) = setup();
        assert!(back_up(&root, &folder, 30, false, day("2026-12-09")).unwrap().made);

        let again = back_up(&root, &folder, 30, false, day("2026-12-09")).unwrap();
        assert!(!again.made);
        assert_eq!(again.skipped.as_deref(), Some("Already backed up today."));

        let unchanged = back_up(&root, &folder, 30, false, day("2026-12-10")).unwrap();
        assert!(!unchanged.made);
        assert_eq!(unchanged.skipped.as_deref(), Some("Nothing has changed since the last backup."));

        std::thread::sleep(std::time::Duration::from_millis(20));
        fs::write(root.join("Projects").join("Plan.md"), "- [x] Ship it\n").unwrap();
        let changed = back_up(&root, &folder, 30, false, day("2026-12-10")).unwrap();
        assert!(changed.made);
        assert_eq!(changed.count, 2);

        // Deleting a note counts as a change too.
        std::thread::sleep(std::time::Duration::from_millis(20));
        fs::remove_file(root.join("Projects").join("Plan.md")).unwrap();
        assert!(back_up(&root, &folder, 30, false, day("2026-12-11")).unwrap().made);

        // Back up now makes one even when it isn't due, replacing today's.
        let forced = back_up(&root, &folder, 30, true, day("2026-12-11")).unwrap();
        assert!(forced.made);
        assert_eq!(forced.count, 3);
    }

    #[test]
    fn old_backups_are_cleared_but_the_newest_is_kept() {
        let (_temp, root, folder) = setup();
        fs::create_dir_all(&folder).unwrap();
        for date in ["2026-10-01", "2026-11-01", "2026-11-20"] {
            fs::write(folder.join(format!("My Vault {date}.zip")), b"old").unwrap();
        }
        fs::write(folder.join("Other Vault 2026-01-01.zip"), b"not ours").unwrap();
        fs::write(folder.join("notes.txt"), b"not a backup").unwrap();
        // The vault changed after the last of those.
        std::thread::sleep(std::time::Duration::from_millis(20));
        fs::write(root.join("Inbox.md"), "# Inbox, again\n").unwrap();

        let result = back_up(&root, &folder, 30, false, day("2026-12-09")).unwrap();
        assert!(result.made);
        assert_eq!(result.removed, 2);
        assert!(folder.join("My Vault 2026-11-20.zip").exists());
        assert!(folder.join("Other Vault 2026-01-01.zip").exists());
        assert!(folder.join("notes.txt").exists());

        // With nothing new to back up for months, the last backup still stays.
        let much_later = back_up(&root, &folder, 30, false, day("2027-06-01")).unwrap();
        assert!(!much_later.made);
        assert_eq!(much_later.count, 1);
        assert_eq!(much_later.latest.unwrap().name, "My Vault 2026-12-09.zip");
    }

    #[test]
    fn the_backups_folder_cant_be_inside_the_vault() {
        let (_temp, root, _folder) = setup();
        let error = back_up(&root, &root.join("backups"), 30, false, day("2026-12-09")).unwrap_err();
        assert!(error.contains("can't be inside the vault"));
    }

    #[test]
    fn no_vault_means_nothing_to_back_up() {
        let (temp, _root, folder) = setup();
        let result = back_up(&temp.0.join("Nowhere"), &folder, 30, false, day("2026-12-09")).unwrap();
        assert!(!result.made);
        assert_eq!(result.count, 0);
    }
}
