//! Files for the Vault: a folder of Markdown notes, in subfolders called nodes.
//!
//! Paths given to and from the page are relative to the vault's folder and use `/`.
//! Every one is checked, so that nothing here can reach outside the vault.

use base64::{engine::general_purpose, Engine as _};
use serde::Serialize;
use std::fs;
use std::path::{Component, Path, PathBuf};

const NOTE_EXTENSION: &str = "md";
const MAX_NAME_LENGTH: usize = 200;
/// Pictures added to notes go here. It's left out of the node tree.
const ATTACHMENTS_FOLDER: &str = "attachments";
const IMAGE_EXTENSIONS: [&str; 7] = ["png", "jpg", "jpeg", "gif", "webp", "bmp", "svg"];
/// The vault's own named text colors. Starting with a dot keeps it out of the notes.
const COLORS_FILE: &str = ".vault-colors.json";
/// The colors chosen for circles in the graph.
const GRAPH_FILE: &str = ".vault-graph.json";

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VaultNote {
    path: String,
    /// None when the file isn't text, so that it can't be opened and overwritten.
    content: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VaultContents {
    root: String,
    nodes: Vec<String>,
    notes: Vec<VaultNote>,
    /// Pictures anywhere in the vault, for ![[picture.png]] to find.
    images: Vec<String>,
    /// What's in the colors file, if there is one.
    colors: Option<String>,
    /// The same for the graph's file.
    graph: Option<String>,
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|e| format!("Task join error: {e}"))?
}

/// Names become file names and `[[links]]`, so they have to work as both.
pub(crate) fn check_name(name: &str) -> Result<(), String> {
    if name.trim().is_empty() {
        return Err("A name can't be empty.".into());
    }
    if name.len() > MAX_NAME_LENGTH {
        return Err("That name is too long.".into());
    }
    if let Some(c) = name.chars().find(|c| "<>:\"/\\|?*[]#^".contains(*c) || c.is_control()) {
        return Err(format!("A name can't contain {c}"));
    }
    if name.starts_with('.') || name.ends_with('.') || name.starts_with(' ') || name.ends_with(' ') {
        return Err("A name can't start or end with a dot or a space.".into());
    }
    let stem = name.split('.').next().unwrap_or(name).to_ascii_uppercase();
    let reserved = ["CON", "PRN", "AUX", "NUL"].contains(&stem.as_str())
        || ((stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.len() == 4
            && stem.ends_with(|c: char| c.is_ascii_digit()));
    if reserved {
        return Err(format!("Windows doesn't allow the name {name}."));
    }
    Ok(())
}

/// The full path of something in the vault. An empty path is the vault's folder.
pub(crate) fn resolve(root: &str, relative: &str) -> Result<PathBuf, String> {
    let path = Path::new(relative);
    let inside = path.components().all(|c| matches!(c, Component::Normal(_)));
    if !inside || relative.contains('\\') {
        return Err(format!("{relative} is outside the vault."));
    }
    Ok(Path::new(root).join(path))
}

fn join_relative(parent: &str, name: &str) -> String {
    if parent.is_empty() {
        name.to_string()
    } else {
        format!("{parent}/{name}")
    }
}

fn is_image(name: &str) -> bool {
    Path::new(name)
        .extension()
        .is_some_and(|e| IMAGE_EXTENSIONS.iter().any(|known| e.eq_ignore_ascii_case(known)))
}

/// Saves a picture under its name, or a numbered version of it if that's taken.
pub(crate) fn save_attachment(root: &str, name: &str, bytes: &[u8]) -> Result<String, String> {
    check_name(name)?;
    if !is_image(name) {
        return Err(format!("{name} isn't a picture."));
    }
    let folder = resolve(root, ATTACHMENTS_FOLDER)?;
    fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    let (stem, extension) = name.rsplit_once('.').unwrap_or((name, ""));
    let mut candidate = name.to_string();
    let mut number = 1;
    while folder.join(&candidate).exists() {
        candidate = format!("{stem} {number}.{extension}");
        number += 1;
    }
    fs::write(folder.join(&candidate), bytes).map_err(|e| e.to_string())?;
    Ok(join_relative(ATTACHMENTS_FOLDER, &candidate))
}

fn walk(root: &Path, relative: &str, contents: &mut VaultContents) -> Result<(), String> {
    let folder = if relative.is_empty() { root.to_path_buf() } else { root.join(relative) };
    for entry in fs::read_dir(&folder).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let name = entry.file_name().to_string_lossy().to_string();
        // Hidden folders belong to other tools, and following a link could leave the vault.
        let kind = entry.file_type().map_err(|e| e.to_string())?;
        if name.starts_with('.') || kind.is_symlink() {
            continue;
        }
        let path = join_relative(relative, &name);
        if kind.is_dir() {
            if !(relative.is_empty() && name.eq_ignore_ascii_case(ATTACHMENTS_FOLDER)) {
                contents.nodes.push(path.clone());
            }
            walk(root, &path, contents)?;
        } else if entry.path().extension().is_some_and(|e| e.eq_ignore_ascii_case(NOTE_EXTENSION)) {
            let content = fs::read_to_string(entry.path()).ok();
            contents.notes.push(VaultNote { path, content });
        } else if is_image(&name) {
            contents.images.push(path);
        }
    }
    Ok(())
}

fn load(root: &str) -> Result<VaultContents, String> {
    fs::create_dir_all(root).map_err(|e| format!("Couldn't open the vault at {root}: {e}"))?;
    let mut contents = VaultContents { root: root.to_string(), nodes: vec![], notes: vec![], images: vec![], colors: None, graph: None };
    walk(Path::new(root), "", &mut contents)?;
    contents.colors = fs::read_to_string(Path::new(root).join(COLORS_FILE)).ok();
    contents.graph = fs::read_to_string(Path::new(root).join(GRAPH_FILE)).ok();
    Ok(contents)
}

/// Writes to a temporary file first, so that a crash can't leave half a note.
pub(crate) fn write_note(root: &str, path: &str, content: &str) -> Result<(), String> {
    let target = resolve(root, path)?;
    let file_name = target
        .file_name()
        .ok_or_else(|| format!("{path} isn't a note."))?
        .to_string_lossy()
        .to_string();
    let temporary = target.with_file_name(format!(".{file_name}.{}.tmp", uuid::Uuid::new_v4()));
    fs::write(&temporary, content).map_err(|e| e.to_string())?;
    fs::rename(&temporary, &target).map_err(|e| {
        let _ = fs::remove_file(&temporary);
        e.to_string()
    })
}

fn create_note(root: &str, node: &str, name: &str, content: &str) -> Result<String, String> {
    check_name(name)?;
    let folder = resolve(root, node)?;
    for part in node.split('/').filter(|p| !p.is_empty()) {
        check_name(part)?;
    }
    fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    let file = format!("{name}.{NOTE_EXTENSION}");
    let target = folder.join(&file);
    let mut created = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&target)
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::AlreadyExists => format!("There's already a note called {name} here."),
            _ => e.to_string(),
        })?;
    std::io::Write::write_all(&mut created, content.as_bytes()).map_err(|e| e.to_string())?;
    Ok(join_relative(node, &file))
}

fn create_node(root: &str, parent: &str, name: &str) -> Result<String, String> {
    check_name(name)?;
    let target = resolve(root, parent)?.join(name);
    fs::create_dir(&target).map_err(|e| match e.kind() {
        std::io::ErrorKind::AlreadyExists => format!("There's already something called {name} here."),
        _ => e.to_string(),
    })?;
    Ok(join_relative(parent, name))
}

/// Renames and moves a note or node. `name` leaves off a note's extension.
fn move_entry(root: &str, path: &str, parent: &str, name: &str) -> Result<String, String> {
    check_name(name)?;
    if path.is_empty() {
        return Err("The vault itself can't be moved.".into());
    }
    let source = resolve(root, path)?;
    if !source.exists() {
        return Err(format!("{path} is no longer there."));
    }
    let file = if source.is_dir() { name.to_string() } else { format!("{name}.{NOTE_EXTENSION}") };
    let new_path = join_relative(parent, &file);
    if parent == path || parent.starts_with(&format!("{path}/")) {
        return Err("A node can't be moved inside itself.".into());
    }
    let target = resolve(root, parent)?.join(&file);
    // On Windows, "note" and "Note" are the same file, so changing only the case is fine.
    let same_entry = path.eq_ignore_ascii_case(&new_path);
    if target.exists() && !same_entry {
        return Err(format!("There's already something called {name} there."));
    }
    fs::rename(&source, &target).map_err(|e| e.to_string())?;
    Ok(new_path)
}

// ── Commands ──────────────────────────────────────────────────────────────

/// Where the vault goes unless Settings says otherwise. This doesn't create it.
#[tauri::command]
pub fn vault_default_root() -> Result<String, String> {
    dirs::document_dir()
        .map(|documents| documents.join("Vault").to_string_lossy().to_string())
        .ok_or_else(|| "Couldn't find your Documents folder.".to_string())
}

/// Everything in the vault, creating its folder if needed.
/// Whether each path is a "file" or a "dir", or is "missing". These are links in notes, which
/// can lead anywhere on the computer, so they aren't held to the vault like the note paths are.
#[tauri::command]
pub async fn vault_path_kinds(paths: Vec<String>) -> Result<Vec<String>, String> {
    blocking(move || Ok(paths.iter().map(|path| path_kind(path).to_string()).collect())).await
}

fn path_kind(path: &str) -> &'static str {
    match fs::metadata(path) {
        Ok(found) if found.is_dir() => "dir",
        Ok(_) => "file",
        Err(_) => "missing",
    }
}

#[tauri::command]
pub async fn vault_save_attachment(root: String, name: String, data: String) -> Result<String, String> {
    blocking(move || {
        let bytes = general_purpose::STANDARD.decode(data).map_err(|e| e.to_string())?;
        save_attachment(&root, &name, &bytes)
    })
    .await
}

#[tauri::command]
pub async fn vault_load(root: String) -> Result<VaultContents, String> {
    blocking(move || load(&root)).await
}

/// Saves a note. With `expected`, the text the page last read from the file: if
/// the file changed since, as when a teammate's edit came in with a sync, the two
/// are merged line by line instead of one replacing the other. If both changed
/// the same lines, the page's text is saved and the file's is kept beside it as
/// "Note (conflict from a sync).md". Gives back the text saved.
#[tauri::command]
pub async fn vault_write_note(app: tauri::AppHandle, root: String, path: String, content: String, expected: Option<String>) -> Result<String, String> {
    let saved_path = path.clone();
    let saved = blocking(move || save_merging(&root, &path, content, expected)).await?;
    crate::team_sync::note_saved(&app, &saved_path);
    Ok(saved)
}

fn save_merging(root: &str, path: &str, content: String, expected: Option<String>) -> Result<String, String> {
    let on_disk = expected.as_ref().and_then(|_| fs::read_to_string(resolve(root, path).ok()?).ok());
    let text = match (expected, on_disk) {
        (Some(expected), Some(on_disk)) if on_disk != expected && on_disk != content => {
            match crate::sync_store::merge_text(&expected, &content, &on_disk) {
                Some(merged) => merged,
                None => {
                    let stem = path.strip_suffix(&format!(".{NOTE_EXTENSION}")).unwrap_or(path);
                    let mut n = 1;
                    let copy = loop {
                        let label = if n == 1 { "conflict from a sync".to_string() } else { format!("conflict from a sync {n}") };
                        let candidate = format!("{stem} ({label}).{NOTE_EXTENSION}");
                        if !resolve(root, &candidate)?.exists() {
                            break candidate;
                        }
                        n += 1;
                    };
                    write_note(root, &copy, &on_disk)?;
                    content
                }
            }
        }
        _ => content,
    };
    write_note(root, path, &text)?;
    Ok(text)
}

#[tauri::command]
pub async fn vault_create_note(root: String, node: String, name: String, content: String) -> Result<String, String> {
    blocking(move || create_note(&root, &node, &name, &content)).await
}

#[tauri::command]
pub async fn vault_create_node(root: String, parent: String, name: String) -> Result<String, String> {
    blocking(move || create_node(&root, &parent, &name)).await
}

#[tauri::command]
pub async fn vault_move(root: String, path: String, parent: String, name: String) -> Result<String, String> {
    blocking(move || move_entry(&root, &path, &parent, &name)).await
}

/// Sends a note or node to the Recycle Bin.
#[tauri::command]
pub async fn vault_trash(root: String, path: String) -> Result<(), String> {
    blocking(move || {
        if path.is_empty() {
            return Err("The vault itself can't be deleted here.".to_string());
        }
        trash::delete(resolve(&root, &path)?).map_err(|e| e.to_string())
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn attachments_are_numbered_and_stay_out_of_the_tree() {
        let vault = TempVault::new();
        assert_eq!(save_attachment(&vault.0, "a.png", b"one").unwrap(), "attachments/a.png");
        assert_eq!(save_attachment(&vault.0, "a.png", b"two").unwrap(), "attachments/a 1.png");
        assert!(save_attachment(&vault.0, "a.exe", b"no").is_err());
        assert!(save_attachment(&vault.0, "../a.png", b"no").is_err());
        let contents = load(&vault.0).unwrap();
        assert!(contents.nodes.is_empty());
        let mut images = contents.images.clone();
        images.sort();
        assert_eq!(images, ["attachments/a 1.png", "attachments/a.png"]);
    }

    #[test]
    fn saving_over_a_file_changed_by_a_sync_merges_or_keeps_both() {
        let vault = TempVault::new();
        write_note(&vault.0, "n.md", "one\ntwo\nthree\n").unwrap();
        // A sync changed the last line while the first was being typed.
        write_note(&vault.0, "n.md", "one\ntwo\nTHREE\n").unwrap();
        let saved = save_merging(&vault.0, "n.md", "ONE\ntwo\nthree\n".into(), Some("one\ntwo\nthree\n".into())).unwrap();
        assert_eq!(saved, "ONE\ntwo\nTHREE\n");
        assert_eq!(fs::read_to_string(resolve(&vault.0, "n.md").unwrap()).unwrap(), saved);

        // The same line: what was typed is saved, and the sync's text kept beside it.
        write_note(&vault.0, "n.md", "ONE from the sync\ntwo\nTHREE\n").unwrap();
        let saved = save_merging(&vault.0, "n.md", "ONE typed\ntwo\nTHREE\n".into(), Some("ONE\ntwo\nTHREE\n".into())).unwrap();
        assert_eq!(saved, "ONE typed\ntwo\nTHREE\n");
        let copy = fs::read_to_string(resolve(&vault.0, "n (conflict from a sync).md").unwrap()).unwrap();
        assert_eq!(copy, "ONE from the sync\ntwo\nTHREE\n");

        // Without a base, it's an ordinary save.
        assert_eq!(save_merging(&vault.0, "n.md", "plain".into(), None).unwrap(), "plain");
    }

    #[test]
    fn the_color_files_load_but_arent_notes() {
        let vault = TempVault::new();
        assert_eq!(load(&vault.0).unwrap().colors, None);
        write_note(&vault.0, COLORS_FILE, "{}").unwrap();
        write_note(&vault.0, GRAPH_FILE, "{ }").unwrap();
        let contents = load(&vault.0).unwrap();
        assert_eq!(contents.colors.as_deref(), Some("{}"));
        assert_eq!(contents.graph.as_deref(), Some("{ }"));
        assert!(contents.notes.is_empty());
    }

    #[test]
    fn path_kinds() {
        let folder = std::env::temp_dir();
        let file = folder.join(format!("vault-kind-{}.txt", std::process::id()));
        fs::write(&file, "x").unwrap();
        assert_eq!(path_kind(&folder.to_string_lossy()), "dir");
        assert_eq!(path_kind(&file.to_string_lossy()), "file");
        fs::remove_file(&file).unwrap();
        assert_eq!(path_kind(&file.to_string_lossy()), "missing");
    }

    struct TempVault(String);

    impl TempVault {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!("vault-test-{}", uuid::Uuid::new_v4()));
            fs::create_dir_all(&path).unwrap();
            Self(path.to_string_lossy().to_string())
        }
    }

    impl Drop for TempVault {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn refuses_names_that_cant_be_files_or_links() {
        for bad in ["", "  ", "a/b", "a\\b", "a:b", "a[b", "a]b", "a#b", "a|b", "a^b", ".hidden", "dot.", "CON", "com1.notes", "lpt9"] {
            assert!(check_name(bad).is_err(), "{bad} should be refused");
        }
        for good in ["Server setup", "v1.2 notes", "Console", "COM", "Ünïcode 日本語"] {
            assert!(check_name(good).is_ok(), "{good} should be allowed");
        }
    }

    #[test]
    fn nothing_reaches_outside_the_vault() {
        for bad in ["../secret", "a/../../b", "C:\\Windows", "C:/Windows", "/etc/passwd", "a\\..\\..\\b", "./a"] {
            assert!(resolve("C:\\vault", bad).is_err(), "{bad} should be refused");
        }
        assert!(resolve("C:\\vault", "Work/Setup.md").is_ok());
        assert!(resolve("C:\\vault", "").is_ok());
    }

    #[test]
    fn names_are_unique_per_node_only() {
        let vault = TempVault::new();
        assert_eq!(create_note(&vault.0, "Work", "Setup", "").unwrap(), "Work/Setup.md");
        assert_eq!(create_note(&vault.0, "Home", "Setup", "").unwrap(), "Home/Setup.md");
        assert!(create_note(&vault.0, "Work", "Setup", "").is_err());
        assert!(create_note(&vault.0, "Work", "setup", "").is_err());
    }

    #[test]
    fn creating_over_a_note_leaves_it_alone() {
        let vault = TempVault::new();
        create_note(&vault.0, "", "Keep", "original").unwrap();
        assert!(create_note(&vault.0, "", "Keep", "other").is_err());
        assert_eq!(fs::read_to_string(resolve(&vault.0, "Keep.md").unwrap()).unwrap(), "original");
    }

    #[test]
    fn loads_notes_and_nodes_but_not_the_rest() {
        let vault = TempVault::new();
        create_note(&vault.0, "Work/Project A", "Plan", "text").unwrap();
        create_node(&vault.0, "", "Empty").unwrap();
        let root = Path::new(&vault.0);
        fs::write(root.join("image.png"), [0u8, 159, 146]).unwrap();
        fs::write(root.join("binary.md"), [0u8, 159, 146]).unwrap();
        fs::create_dir(root.join(".obsidian")).unwrap();
        fs::write(root.join(".obsidian").join("hidden.md"), "no").unwrap();

        let contents = load(&vault.0).unwrap();
        let mut nodes = contents.nodes.clone();
        nodes.sort();
        assert_eq!(nodes, ["Empty", "Work", "Work/Project A"]);
        assert_eq!(contents.notes.len(), 2);
        let plan = contents.notes.iter().find(|n| n.path == "Work/Project A/Plan.md").unwrap();
        assert_eq!(plan.content.as_deref(), Some("text"));
        let binary = contents.notes.iter().find(|n| n.path == "binary.md").unwrap();
        assert!(binary.content.is_none());
    }

    #[test]
    fn writing_leaves_no_temporary_files() {
        let vault = TempVault::new();
        let path = create_note(&vault.0, "", "Note", "one").unwrap();
        write_note(&vault.0, &path, "two").unwrap();
        assert_eq!(fs::read_to_string(resolve(&vault.0, &path).unwrap()).unwrap(), "two");
        assert_eq!(fs::read_dir(&vault.0).unwrap().count(), 1);
    }

    #[test]
    fn moves_and_renames() {
        let vault = TempVault::new();
        let note = create_note(&vault.0, "Work", "Setup", "text").unwrap();
        create_note(&vault.0, "Home", "Setup", "").unwrap();

        assert!(move_entry(&vault.0, &note, "Home", "Setup").is_err(), "name taken in that node");
        assert_eq!(move_entry(&vault.0, &note, "Work", "setup").unwrap(), "Work/setup.md");
        assert_eq!(move_entry(&vault.0, "Work/setup.md", "Home", "Install").unwrap(), "Home/Install.md");
        assert!(move_entry(&vault.0, "Work", "Work/Inner", "Work").is_err(), "into itself");
        assert_eq!(move_entry(&vault.0, "Work", "Home", "Work").unwrap(), "Home/Work");
        assert!(move_entry(&vault.0, "Gone.md", "", "Other").is_err());
        assert!(move_entry(&vault.0, "", "Home", "Vault").is_err());
    }
}
