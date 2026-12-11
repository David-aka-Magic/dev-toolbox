//! What the command palette lists under "Open project" and "Open file".

use serde::Serialize;
use std::collections::{HashSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use tauri::command;

use crate::files::is_hidden;
use crate::git::{nul_fields, run_git};
use crate::search::skip_dir;

/// How deep under the home folder projects are looked for: far enough for
/// `source\repos\app` and `Documents\GitHub\app`.
const PROJECT_DEPTH: u32 = 3;
/// A list this long is enough to find something in, and quick to search on every key.
const MAX_FILES: usize = 50_000;
/// The list is for someone who's waiting, so a huge folder or a slow drive gives what
/// was found by then.
const TIME_LIMIT: Duration = Duration::from_secs(3);

#[derive(Serialize)]
pub struct ProjectFiles {
    /// The repository the folder is in, or the folder itself.
    root: String,
    /// Relative to `root`, with forward slashes.
    files: Vec<String>,
    /// There are more than this.
    truncated: bool,
}

fn home_folder() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).map(PathBuf::from)
}

/// The repository a folder is in. Without asking Git, as there can be many to check. Some
/// keep their settings files in one that is their whole home folder, which isn't a project.
fn repo_above<'a>(folder: &'a Path, home: Option<&Path>) -> Option<&'a Path> {
    folder.ancestors().find(|dir| dir.join(".git").exists()).filter(|root| !home.is_some_and(|home| key(home) == key(root)))
}

fn key(path: &Path) -> String {
    path.to_string_lossy().trim_end_matches('\\').to_lowercase()
}

/// The folders in a folder, without hidden ones and links.
fn folders_in(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(dir) else { return Vec::new() };
    entries
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|t| t.is_dir()))
        .filter(|entry| {
            let name = entry.file_name().to_string_lossy().to_string();
            !is_hidden(&name, entry.metadata().ok().as_ref()) && !skip_dir(&name, &entry.path())
        })
        .map(|entry| entry.path())
        .collect()
}

/// The Git repositories around here: those that `folders` are in, the ones next to them,
/// and those under the home folder.
fn projects_near(folders: &[String], home: Option<&Path>) -> Vec<String> {
    let until = Instant::now() + TIME_LIMIT;
    let mut seen = HashSet::new();
    let mut found = Vec::new();
    let mut add = |path: &Path| {
        if home.is_none_or(|home| key(home) != key(path)) && seen.insert(key(path)) {
            found.push(path.to_string_lossy().to_string());
        }
    };

    let mut parents = HashSet::new();
    for folder in folders {
        let Some(root) = repo_above(Path::new(folder), home) else { continue };
        add(root);
        let Some(parent) = root.parent() else { continue };
        if !parents.insert(key(parent)) || Instant::now() > until {
            continue;
        }
        folders_in(parent).iter().filter(|dir| dir.join(".git").exists()).for_each(|dir| add(dir));
    }

    let mut queue: VecDeque<(PathBuf, u32)> = home.map(|home| (home.to_path_buf(), 0)).into_iter().collect();
    while let Some((dir, depth)) = queue.pop_front() {
        if Instant::now() > until {
            break;
        }
        for child in folders_in(&dir) {
            if child.join(".git").exists() {
                add(&child);
            } else if depth + 1 < PROJECT_DEPTH {
                queue.push_back((child, depth + 1));
            }
        }
    }
    found
}

#[command]
pub async fn find_projects(folders: Vec<String>) -> Result<Vec<String>, String> {
    tauri::async_runtime::spawn_blocking(move || projects_near(&folders, home_folder().as_deref()))
        .await
        .map_err(|e| e.to_string())
}

/// What Git knows of and what it would add, so without what's in .gitignore.
fn files_in_repo(root: &Path) -> Result<Vec<String>, String> {
    let list = |args: &[&str]| run_git(root, args, &[0]).map(|out| nul_fields(&out));
    let files = list(&["ls-files", "-z", "--cached", "--others", "--exclude-standard"])?;
    let deleted: HashSet<String> = list(&["ls-files", "-z", "--deleted"])?.into_iter().collect();
    let mut seen = HashSet::new();
    Ok(files
        .into_iter()
        // One with a merge conflict is listed more than once, and a repository inside this
        // one as a folder.
        .filter(|file| !file.ends_with('/') && !deleted.contains(file) && seen.insert(file.clone()))
        .collect())
}

/// The files below a folder, nearest first, and whether there are more.
fn files_below(root: &Path) -> (Vec<String>, bool) {
    let until = Instant::now() + TIME_LIMIT;
    let mut files = Vec::new();
    let mut queue = VecDeque::from([(root.to_path_buf(), String::new())]);
    while let Some((dir, rel)) = queue.pop_front() {
        if Instant::now() > until {
            return (files, true);
        }
        let Ok(entries) = fs::read_dir(&dir) else { continue };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            let Ok(kind) = entry.file_type() else { continue };
            if is_hidden(&name, entry.metadata().ok().as_ref()) {
                continue;
            }
            let path = format!("{rel}{name}");
            if kind.is_dir() {
                if !skip_dir(&name, &entry.path()) {
                    queue.push_back((entry.path(), format!("{path}/")));
                }
            } else if files.len() == MAX_FILES {
                return (files, true);
            } else {
                files.push(path);
            }
        }
    }
    (files, false)
}

/// The files of the first of `folders` that's in a repository, or else those in the last one.
#[command]
pub async fn project_files(folders: Vec<String>) -> Result<ProjectFiles, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let home = home_folder();
        if let Some(root) = folders.iter().find_map(|folder| repo_above(Path::new(folder), home.as_deref())) {
            // Without Git, or when it doesn't trust the folder, its files are still there.
            if let Ok(mut files) = files_in_repo(root) {
                let truncated = files.len() > MAX_FILES;
                files.truncate(MAX_FILES);
                return Ok(ProjectFiles { root: root.to_string_lossy().to_string(), files, truncated });
            }
            let (files, truncated) = files_below(root);
            return Ok(ProjectFiles { root: root.to_string_lossy().to_string(), files, truncated });
        }
        let root = folders.last().filter(|folder| Path::new(folder).is_dir()).ok_or("That folder isn't there any more.")?;
        let (files, truncated) = files_below(Path::new(root));
        Ok(ProjectFiles { root: root.clone(), files, truncated })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("dev-toolkit-test-projects-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        folder
    }

    #[test]
    fn finds_projects_around_and_under_home() {
        let base = folder("find");
        for dir in [
            "home/.git", "home/code/app/.git", "home/code/app/nested/.git", "home/source/repos/tool/.git", "home/a/b/c/deep/.git",
            "home/.hidden/x/.git", "home/code/plain", "else/one/.git", "else/one/src/lib", "else/two/.git", "else/not",
        ] {
            fs::create_dir_all(base.join(dir)).unwrap();
        }
        let inside = base.join("else").join("one").join("src").join("lib").to_string_lossy().to_string();
        // Not in the temp folder, as the real home folder above that may be a repository.
        let gone = r"C:\no-such-folder\x".to_string();
        let mut names: Vec<_> = projects_near(&[inside, gone], Some(&base.join("home")))
            .iter()
            .map(|p| Path::new(p).file_name().unwrap().to_string_lossy().to_string())
            .collect();
        assert_eq!(names[0], "one");
        names.sort();
        assert_eq!(names, ["app", "one", "tool", "two"]);
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn lists_files_of_a_repository_and_of_a_plain_folder() {
        let base = folder("files");
        for dir in ["src", "node_modules/x", "build", ".secret"] {
            fs::create_dir_all(base.join(dir)).unwrap();
        }
        for file in ["a.txt", "src/b c.ts", "node_modules/x/i.js", "build/out.js", ".secret/k", ".gitignore"] {
            fs::write(base.join(file), "build\nnode_modules\n").unwrap();
        }
        let (mut plain, more) = files_below(&base);
        plain.sort();
        assert_eq!((plain, more), (vec!["a.txt".to_string(), "build/out.js".into(), "src/b c.ts".into()], false));

        run_git(&base, &["init", "-q"], &[0]).unwrap();
        run_git(&base, &["add", "a.txt"], &[0]).unwrap();
        let mut repo = files_in_repo(&base).unwrap();
        repo.sort();
        assert_eq!(repo, [".gitignore", ".secret/k", "a.txt", "src/b c.ts"]);
        fs::remove_file(base.join("a.txt")).unwrap();
        assert!(!files_in_repo(&base).unwrap().contains(&"a.txt".to_string()));
        fs::remove_dir_all(base).unwrap();
    }
}
