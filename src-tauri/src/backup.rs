//! Reading the Vault's folder for backups: what's in it, when it last changed, and adding
//! it to a zip. The backups themselves, of the Vault and everything else, are made in
//! data_backup.rs.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use zip::write::SimpleFileOptions;
use zip::CompressionMethod;

/// Already squeezed, so deflating them again only costs time.
const STORED_EXTENSIONS: [&str; 9] = ["png", "jpg", "jpeg", "gif", "webp", "zip", "7z", "mp4", "mp3"];

#[cfg(windows)]
fn is_link(metadata: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const ATTR_REPARSE_POINT: u32 = 0x400;
    metadata.file_attributes() & ATTR_REPARSE_POINT != 0
}

#[cfg(not(windows))]
fn is_link(metadata: &fs::Metadata) -> bool {
    metadata.file_type().is_symlink()
}

/// Everything in the vault, as (path inside the vault with `/`, full path, is a folder).
/// Links to other folders aren't followed: what they point at isn't part of the vault.
pub(crate) fn vault_entries(root: &Path) -> Vec<(String, PathBuf, bool)> {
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

/// The last time anything in the vault changed, in milliseconds since 1970. Folders count
/// too: deleting or renaming a note changes its folder's time, not any file's.
pub(crate) fn last_change(root: &Path) -> i64 {
    let ms = |time: SystemTime| time.duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0);
    let mut latest = fs::metadata(root).and_then(|m| m.modified()).map(ms).unwrap_or(0);
    for (_, path, _) in vault_entries(root) {
        if let Ok(time) = fs::metadata(&path).and_then(|m| m.modified()) {
            latest = latest.max(ms(time));
        }
    }
    latest
}

/// Adds everything in the vault to `zip`, each path starting with `prefix`.
pub(crate) fn add_vault<W: io::Write + io::Seek>(zip: &mut zip::ZipWriter<W>, root: &Path, prefix: &str) -> Result<(), String> {
    let deflated = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated).large_file(true);
    let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored).large_file(true);
    for (inside, path, is_folder) in vault_entries(root) {
        if is_folder {
            // Kept even when empty, so empty nodes come back too.
            zip.add_directory(format!("{prefix}{inside}/"), stored).map_err(|e| e.to_string())?;
            continue;
        }
        let extension = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        let options = if STORED_EXTENSIONS.contains(&extension.as_str()) { stored } else { deflated };
        // A file in use or locked is left out rather than failing the whole backup.
        let Ok(mut source) = fs::File::open(&path) else { continue };
        zip.start_file(format!("{prefix}{inside}"), options).map_err(|e| e.to_string())?;
        io::copy(&mut source, zip).map_err(|e| format!("Couldn't read {}: {e}", path.display()))?;
    }
    Ok(())
}

/// Is `inner` the same folder as `outer`, or somewhere inside it?
pub(crate) fn is_inside(inner: &Path, outer: &Path) -> bool {
    match (inner.canonicalize(), outer.canonicalize()) {
        (Ok(inner), Ok(outer)) => inner.starts_with(outer),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_whole_vault() {
        let base = std::env::temp_dir().join(format!("dev-toolkit-vault-test-{}", uuid::Uuid::new_v4()));
        let root = base.join("My Vault");
        fs::create_dir_all(root.join("Projects")).unwrap();
        fs::create_dir_all(root.join("Empty node")).unwrap();
        fs::write(root.join("Inbox.md"), "# Inbox\n".repeat(200)).unwrap();
        fs::write(root.join("Projects").join("Plan.md"), "- [ ] Ship it\n").unwrap();

        let names: Vec<String> = vault_entries(&root).into_iter().map(|(inside, _, _)| inside).collect();
        assert_eq!(names, ["Empty node", "Inbox.md", "Projects", "Projects/Plan.md"]);
        assert!(last_change(&root) > 1_700_000_000_000);

        let out = base.join("vault.zip");
        let mut zip = zip::ZipWriter::new(fs::File::create(&out).unwrap());
        add_vault(&mut zip, &root, "vault/").unwrap();
        zip.finish().unwrap();
        let mut archive = zip::ZipArchive::new(fs::File::open(&out).unwrap()).unwrap();
        let mut zipped: Vec<String> = (0..archive.len()).map(|i| archive.by_index(i).unwrap().name().to_string()).collect();
        zipped.sort();
        assert_eq!(zipped, ["vault/Empty node/", "vault/Inbox.md", "vault/Projects/", "vault/Projects/Plan.md"]);

        assert!(is_inside(&root.join("Projects"), &root));
        assert!(!is_inside(&base, &root));
        fs::remove_dir_all(&base).unwrap();
    }
}
