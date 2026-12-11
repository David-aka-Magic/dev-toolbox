//! Read-only Git commands for the Git panel: which files changed, and their diffs.
//! History and branches are in git_history.rs.
//!
//! These shell out to the user's own `git` (so behaviour, config and .gitignore all
//! match the command line). `GIT_OPTIONAL_LOCKS=0` keeps `git status` from taking
//! the index lock, so the panel refreshing in the background never collides with a
//! commit or rebase the user is running in a terminal.

use serde::Serialize;
use std::collections::HashMap;
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use tauri::command;

/// More changed files than this and the list is cut short (e.g. a build folder
/// that isn't in .gitignore). The panel says so.
const MAX_ENTRIES: usize = 5000;
/// Diffs longer than this are cut off; the panel says so.
const MAX_DIFF_BYTES: usize = 2 * 1024 * 1024;

fn git_command(cwd: &Path) -> Command {
    let mut cmd = Command::new("git");
    cmd.current_dir(cwd)
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_TERMINAL_PROMPT", "0")
        // Some of its messages are looked into, so they're always in English.
        .env("LC_ALL", "C.UTF-8")
        // Paths with non-ASCII characters come back as-is instead of "\303\251"-quoted.
        .args(["-c", "core.quotepath=false", "-c", "color.ui=false"]);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// Give up on a git call after this long (e.g. a repository covering a huge folder),
/// so the panel's background refresh can never pile up stuck processes.
const GIT_TIMEOUT: Duration = Duration::from_secs(20);

/// Run git and return stdout. `ok_codes` lists exit codes that count as success
/// (`git diff --no-index` exits 1 when the files differ).
pub(crate) fn run_git(cwd: &Path, args: &[&str], ok_codes: &[i32]) -> Result<Vec<u8>, String> {
    run_git_for(cwd, args, ok_codes, GIT_TIMEOUT)
}

pub(crate) fn run_git_for(
    cwd: &Path,
    args: &[&str],
    ok_codes: &[i32],
    timeout: Duration,
) -> Result<Vec<u8>, String> {
    let mut child = git_command(cwd)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                "Git isn't installed or isn't on PATH.".to_string()
            } else {
                format!("Couldn't run git: {}", e)
            }
        })?;

    // Read both pipes on their own threads so a large output can't block git.
    let mut stdout = child.stdout.take().unwrap();
    let mut stderr = child.stderr.take().unwrap();
    let out_reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stdout.read_to_end(&mut buf);
        buf
    });
    let err_reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stderr.read_to_end(&mut buf);
        buf
    });

    let deadline = Instant::now() + timeout;
    let exit = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!(
                    "git took longer than {} seconds here, so it was stopped. \
                     This usually means the repository covers a very large folder.",
                    timeout.as_secs()
                ));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(15)),
            Err(e) => return Err(format!("Couldn't wait for git: {}", e)),
        }
    };

    let out = out_reader.join().unwrap_or_default();
    let err = err_reader.join().unwrap_or_default();
    let code = exit.code().unwrap_or(-1);
    if ok_codes.contains(&code) {
        Ok(out)
    } else {
        let msg = String::from_utf8_lossy(&err).trim().to_string();
        Err(if msg.is_empty() {
            format!("git exited with code {}", code)
        } else {
            msg
        })
    }
}

#[derive(Serialize)]
pub struct GitFileChange {
    /// Path relative to the repository root, with forward slashes.
    path: String,
    /// For renames and copies: the old path.
    orig_path: Option<String>,
    /// Status in the index (staged): one of M A D R C T U, or '.' for none.
    index: char,
    /// Status in the working tree (not staged): same letters, or '.' for none.
    worktree: char,
    untracked: bool,
    conflicted: bool,
    /// Lines added / removed in the working tree (not staged). None for binary files.
    added: Option<u32>,
    removed: Option<u32>,
    /// Lines added / removed in the index (staged). None for binary files.
    staged_added: Option<u32>,
    staged_removed: Option<u32>,
}

#[derive(Serialize)]
pub struct GitStatus {
    is_repo: bool,
    /// Absolute path of the repository root (Windows separators).
    root: String,
    branch: Option<String>,
    /// e.g. "origin/master"
    upstream: Option<String>,
    ahead: u32,
    behind: u32,
    files: Vec<GitFileChange>,
    truncated: bool,
}

fn find_repo_root(path: &Path) -> Option<String> {
    let out = run_git(path, &["rev-parse", "--show-toplevel"], &[0]).ok()?;
    let root = String::from_utf8_lossy(&out).trim().to_string();
    if root.is_empty() {
        return None;
    }
    // git prints C:/Users/...; the rest of the app uses backslashes.
    Some(if cfg!(target_os = "windows") {
        root.replace('/', "\\")
    } else {
        root
    })
}

/// Split NUL-separated output into fields.
pub(crate) fn nul_fields(bytes: &[u8]) -> Vec<String> {
    bytes
        .split(|b| *b == 0)
        .filter(|s| !s.is_empty())
        .map(|s| String::from_utf8_lossy(s).into_owned())
        .collect()
}

/// `git diff --numstat -z` → path → (added, removed); None for binary files.
fn numstat(root: &Path, cached: bool) -> HashMap<String, Option<(u32, u32)>> {
    let mut args = vec!["diff", "--numstat", "-z", "--no-renames"];
    if cached {
        args.push("--cached");
    }
    let mut map = HashMap::new();
    let Ok(out) = run_git(root, &args, &[0]) else {
        return map;
    };
    for field in nul_fields(&out) {
        // "added\tremoved\tpath"; binary files show "-\t-\tpath"
        let mut parts = field.splitn(3, '\t');
        let (Some(a), Some(r), Some(p)) = (parts.next(), parts.next(), parts.next()) else {
            continue;
        };
        let counts = match (a.parse::<u32>(), r.parse::<u32>()) {
            (Ok(a), Ok(r)) => Some((a, r)),
            _ => None,
        };
        map.insert(p.to_string(), counts);
    }
    map
}

#[command]
pub async fn git_status(path: String) -> Result<GitStatus, String> {
    tokio::task::spawn_blocking(move || {
        let start = Path::new(&path);
        if !start.is_dir() {
            return Err(format!("Folder not found: {}", path));
        }
        let Some(root) = find_repo_root(start) else {
            return Ok(GitStatus {
                is_repo: false,
                root: String::new(),
                branch: None,
                upstream: None,
                ahead: 0,
                behind: 0,
                files: vec![],
                truncated: false,
            });
        };
        read_status(&root, true)
    })
    .await
    .map_err(|e| format!("Task join error: {}", e))?
}

/// Parse `git status` for the repository at `root`. `with_counts` also runs
/// `git diff --numstat` (twice) for per-file line counts.
fn read_status(root: &str, with_counts: bool) -> Result<GitStatus, String> {
    let root = root.to_string();
    let root_path = Path::new(&root);

    let out = run_git(
        root_path,
        // "normal" lists an untracked folder as one "folder/" entry instead of
        // every file inside it, like plain `git status`. Listing every file
        // took ~60 s on a repository at the root of a home folder.
        &[
            "status",
            "--porcelain=v2",
            "--branch",
            "-z",
            "--untracked-files=normal",
        ],
        &[0],
    )?;

    let mut status = GitStatus {
        is_repo: true,
        root: root.clone(),
        branch: None,
        upstream: None,
        ahead: 0,
        behind: 0,
        files: vec![],
        truncated: false,
    };

    let fields = nul_fields(&out);
    let mut i = 0;
    while i < fields.len() {
        let line = &fields[i];
        i += 1;

        if let Some(rest) = line.strip_prefix("# ") {
            if let Some(head) = rest.strip_prefix("branch.head ") {
                status.branch = Some(if head == "(detached)" {
                    "detached HEAD".into()
                } else {
                    head.into()
                });
            } else if let Some(up) = rest.strip_prefix("branch.upstream ") {
                status.upstream = Some(up.into());
            } else if let Some(ab) = rest.strip_prefix("branch.ab ") {
                for part in ab.split_whitespace() {
                    if let Some(n) = part.strip_prefix('+') {
                        status.ahead = n.parse().unwrap_or(0);
                    } else if let Some(n) = part.strip_prefix('-') {
                        status.behind = n.parse().unwrap_or(0);
                    }
                }
            }
            continue;
        }

        if status.files.len() >= MAX_ENTRIES {
            status.truncated = true;
            break;
        }

        let kind = line.chars().next().unwrap_or(' ');
        match kind {
            // 1 XY sub mH mI mW hH hI path
            '1' => {
                let parts: Vec<&str> = line.splitn(9, ' ').collect();
                if parts.len() == 9 {
                    status.files.push(change(parts[1], parts[8], None, false));
                }
            }
            // 2 XY sub mH mI mW hH hI Xscore path, then the original path as the next field
            '2' => {
                let parts: Vec<&str> = line.splitn(10, ' ').collect();
                let orig = fields.get(i).cloned();
                i += 1;
                if parts.len() == 10 {
                    status.files.push(change(parts[1], parts[9], orig, false));
                }
            }
            // u XY sub m1 m2 m3 mW h1 h2 h3 path
            'u' => {
                let parts: Vec<&str> = line.splitn(11, ' ').collect();
                if parts.len() == 11 {
                    status.files.push(change(parts[1], parts[10], None, true));
                }
            }
            '?' => {
                status.files.push(GitFileChange {
                    path: line[2..].to_string(),
                    orig_path: None,
                    index: '.',
                    worktree: '?',
                    untracked: true,
                    conflicted: false,
                    added: None,
                    removed: None,
                    staged_added: None,
                    staged_removed: None,
                });
            }
            _ => {}
        }
    }

    if !with_counts {
        return Ok(status);
    }

    // Line counts, kept apart for staged and unstaged changes.
    let unstaged = numstat(root_path, false);
    let staged = numstat(root_path, true);
    for f in status.files.iter_mut().filter(|f| !f.untracked) {
        if let Some(Some((a, r))) = unstaged.get(&f.path) {
            f.added = Some(*a);
            f.removed = Some(*r);
        }
        if let Some(Some((a, r))) = staged.get(&f.path) {
            f.staged_added = Some(*a);
            f.staged_removed = Some(*r);
        }
    }

    Ok(status)
}

// ---------------------------------------------------------------------------
// File Manager dots
//
// For one folder, which of its direct children have changes: a file's own state,
// or for a folder the "strongest" state of anything inside it. A child folder
// that is a repository of its own (has a .git) is summarised from its own status.

#[derive(Serialize, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "lowercase")]
pub enum Decoration {
    // Order matters: a folder shows the highest state found inside it.
    New,
    Deleted,
    Modified,
    Conflict,
}

fn decoration_of(f: &GitFileChange) -> Option<Decoration> {
    if f.conflicted {
        return Some(Decoration::Conflict);
    }
    if f.untracked {
        return Some(Decoration::New);
    }
    let (x, y) = (f.index, f.worktree);
    if x == 'A' {
        // Added then deleted again before committing: nothing to show.
        return if y == 'D' {
            None
        } else {
            Some(Decoration::New)
        };
    }
    if x == 'D' || y == 'D' {
        return Some(Decoration::Deleted);
    }
    if x == '.' && y == '.' {
        return None;
    }
    Some(Decoration::Modified)
}

/// How long one repository's status is reused. Several folders of the same repo
/// (the current folder plus expanded side bar folders) then share one `git status`.
const STATUS_TTL: Duration = Duration::from_secs(2);

struct CachedStatus {
    at: Instant,
    entries: Vec<(String, Decoration)>, // lowercased path relative to root, forward slashes
}

fn status_cache() -> &'static Mutex<HashMap<String, CachedStatus>> {
    static CACHE: OnceLock<Mutex<HashMap<String, CachedStatus>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Root of the repository containing `dir`, cached for a while (it rarely changes,
/// and `git rev-parse` per folder per refresh adds up).
fn cached_repo_root(dir: &Path) -> Option<String> {
    static ROOTS: OnceLock<Mutex<HashMap<String, (Instant, Option<String>)>>> = OnceLock::new();
    let roots = ROOTS.get_or_init(|| Mutex::new(HashMap::new()));
    let key = dir.to_string_lossy().to_lowercase();
    if let Some((at, root)) = roots.lock().unwrap().get(&key) {
        if at.elapsed() < Duration::from_secs(30) {
            return root.clone();
        }
    }
    let root = find_repo_root(dir);
    roots
        .lock()
        .unwrap()
        .insert(key, (Instant::now(), root.clone()));
    root
}

fn repo_entries(root: &str, fresh: bool) -> Result<Vec<(String, Decoration)>, String> {
    let key = root.to_lowercase();
    if let Some(c) = status_cache().lock().unwrap().get(&key) {
        if !fresh && c.at.elapsed() < STATUS_TTL {
            return Ok(c.entries.clone());
        }
    }
    let status = read_status(root, false)?;
    let entries: Vec<(String, Decoration)> = status
        .files
        .iter()
        .filter_map(|f| decoration_of(f).map(|d| (f.path.to_lowercase(), d)))
        .collect();
    status_cache().lock().unwrap().insert(
        key,
        CachedStatus {
            at: Instant::now(),
            entries: entries.clone(),
        },
    );
    Ok(entries)
}

/// After something here changed a repository, so that the next look isn't an old one.
pub(crate) fn forget_status(root: &str) {
    status_cache().lock().unwrap().remove(&root.to_lowercase());
}

fn bump(map: &mut HashMap<String, Decoration>, name: String, d: Decoration) {
    let e = map.entry(name).or_insert(d);
    if d > *e {
        *e = d;
    }
}

/// Path of `dir` relative to `root`, lowercased with forward slashes ("" for the root).
fn relative_key(root: &str, dir: &Path) -> Option<String> {
    let root_l = root.to_lowercase().replace('\\', "/");
    let dir_l = dir.to_string_lossy().to_lowercase().replace('\\', "/");
    let root_l = root_l.trim_end_matches('/');
    let dir_l = dir_l.trim_end_matches('/');
    if dir_l == root_l {
        return Some(String::new());
    }
    dir_l
        .strip_prefix(&format!("{}/", root_l))
        .map(|s| s.to_string())
}

// ---------------------------------------------------------------------------
// "Seen" changes
//
// Opening a file, or choosing "Mark changes as seen" on a file or folder, records
// the time for that path. A change then only gets a dot if it happened after the
// newest such time for the path or any folder above it. So marking a folder seen
// clears everything inside it, and editing a file afterwards brings its dot back.
// Saved in %LOCALAPPDATA%\com.devtoolkit.app\git_seen.json.

/// Keep at most this many records (the oldest are dropped first).
const MAX_SEEN_RECORDS: usize = 20_000;

fn seen_file() -> Option<std::path::PathBuf> {
    Some(
        dirs::data_local_dir()?
            .join("com.devtoolkit.app")
            .join("git_seen.json"),
    )
}

/// Lowercased absolute path (backslashes, no trailing slash) → time seen, in ns since 1970.
fn seen_store() -> &'static Mutex<HashMap<String, u64>> {
    static SEEN: OnceLock<Mutex<HashMap<String, u64>>> = OnceLock::new();
    SEEN.get_or_init(|| {
        let map = seen_file()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        Mutex::new(map)
    })
}

fn save_seen(map: &HashMap<String, u64>) {
    let Some(path) = seen_file() else { return };
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(json) = serde_json::to_string(map) {
        let tmp = path.with_extension("json.part");
        if std::fs::write(&tmp, json).is_ok() {
            let _ = std::fs::rename(&tmp, &path);
        }
    }
}

fn path_key(p: &str) -> String {
    p.replace('/', "\\").trim_end_matches('\\').to_lowercase()
}

fn nanos(t: std::time::SystemTime) -> u64 {
    t.duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0)
}

/// When this item last changed. Copying a file keeps its old "modified" time on
/// Windows, so the "created" time counts too.
fn changed_at(path: &Path) -> Option<u64> {
    let meta = std::fs::metadata(path).ok()?;
    let modified = meta.modified().map(nanos).unwrap_or(0);
    let created = meta.created().map(nanos).unwrap_or(0);
    Some(modified.max(created))
}

/// Newest "seen" time recorded for `key` or any folder above it.
fn seen_time(map: &HashMap<String, u64>, key: &str) -> Option<u64> {
    let mut best: Option<u64> = None;
    let mut cur = key;
    loop {
        if let Some(t) = map.get(cur) {
            best = Some(best.map_or(*t, |b| b.max(*t)));
        }
        match cur.rfind('\\') {
            Some(i) => cur = &cur[..i],
            None => break,
        }
    }
    best
}

/// Whether the change at `abs` (a file or folder) happened before it was last seen.
fn is_seen(map: &HashMap<String, u64>, abs: &Path, d: Decoration) -> bool {
    let key = path_key(&abs.to_string_lossy());
    let Some(seen) = seen_time(map, &key) else {
        return false; // nothing recorded: no need to touch the disk
    };
    // A deleted file has no time of its own; its folder's time changed when it went.
    let when = if d == Decoration::Deleted {
        abs.parent().and_then(changed_at)
    } else {
        changed_at(abs)
    };
    match when {
        Some(t) => t <= seen,
        None => true,
    }
}

fn entry_abs(root: &str, rel: &str) -> std::path::PathBuf {
    Path::new(root).join(rel.trim_end_matches('/').replace('/', "\\"))
}

/// Record `paths` (files or folders) as seen now.
#[command]
pub async fn git_mark_seen(paths: Vec<String>) -> Result<(), String> {
    tokio::task::spawn_blocking(move || {
        let now = nanos(std::time::SystemTime::now());
        let mut map = seen_store().lock().unwrap();
        for p in &paths {
            map.insert(path_key(p), now);
        }
        if map.len() > MAX_SEEN_RECORDS {
            let mut by_age: Vec<(String, u64)> = map.iter().map(|(k, v)| (k.clone(), *v)).collect();
            by_age.sort_by_key(|(_, t)| *t);
            for (k, _) in by_age.into_iter().take(map.len() - MAX_SEEN_RECORDS) {
                map.remove(&k);
            }
        }
        save_seen(&map);
        Ok(())
    })
    .await
    .map_err(|e| format!("Task join error: {}", e))?
}

/// Decorations for the direct children of `path`, keyed by lowercased name.
/// Changes already seen (see above) are left out.
#[command]
pub async fn git_decorations(
    path: String,
    fresh: Option<bool>,
) -> Result<HashMap<String, Decoration>, String> {
    let fresh = fresh.unwrap_or(false);
    tokio::task::spawn_blocking(move || {
        let dir = Path::new(&path);
        let mut out: HashMap<String, Decoration> = HashMap::new();
        if !dir.is_dir() {
            return Ok(out);
        }
        let seen = seen_store().lock().unwrap().clone();

        // 1. Changes from the repository this folder is in (if any).
        if let Some(root) = cached_repo_root(dir) {
            if let (Some(rel), Ok(entries)) = (relative_key(&root, dir), repo_entries(&root, fresh))
            {
                let prefix = if rel.is_empty() {
                    String::new()
                } else {
                    format!("{}/", rel)
                };
                for (entry, d) in &entries {
                    // We're inside a folder git lists as untracked ("some/dir/"): git
                    // says nothing about what's inside, so every unseen child is new.
                    if entry.ends_with('/')
                        && !prefix.is_empty()
                        && prefix.starts_with(entry.as_str())
                    {
                        out.clear();
                        if let Ok(children) = std::fs::read_dir(dir) {
                            for c in children.flatten() {
                                if !is_seen(&seen, &c.path(), Decoration::New) {
                                    out.insert(
                                        c.file_name().to_string_lossy().to_lowercase(),
                                        Decoration::New,
                                    );
                                }
                            }
                        }
                        break;
                    }
                    let Some(rest) = entry.strip_prefix(prefix.as_str()) else {
                        continue;
                    };
                    let child = rest.split('/').next().unwrap_or("");
                    if child.is_empty() || is_seen(&seen, &entry_abs(&root, entry), *d) {
                        continue;
                    }
                    bump(&mut out, child.to_string(), *d);
                }
            }
        }

        // 2. Child folders that are repositories of their own.
        if let Ok(children) = std::fs::read_dir(dir) {
            for c in children.flatten() {
                let Ok(ft) = c.file_type() else { continue };
                if !ft.is_dir() || ft.is_symlink() {
                    continue;
                }
                let child_path = c.path();
                if !child_path.join(".git").exists() {
                    continue;
                }
                let name = c.file_name().to_string_lossy().to_lowercase();
                // The outer repo would only see it as "untracked"; its own status is what matters.
                out.remove(&name);
                let root = child_path.to_string_lossy().to_string();
                if let Ok(entries) = repo_entries(&root, fresh) {
                    let top = entries
                        .iter()
                        .filter(|(e, d)| !is_seen(&seen, &entry_abs(&root, e), *d))
                        .map(|(_, d)| *d)
                        .max();
                    if let Some(top) = top {
                        out.insert(name, top);
                    }
                }
            }
        }

        Ok(out)
    })
    .await
    .map_err(|e| format!("Task join error: {}", e))?
}

fn change(xy: &str, path: &str, orig_path: Option<String>, conflicted: bool) -> GitFileChange {
    let mut chars = xy.chars();
    GitFileChange {
        path: path.to_string(),
        orig_path,
        index: chars.next().unwrap_or('.'),
        worktree: chars.next().unwrap_or('.'),
        untracked: false,
        conflicted,
        added: None,
        removed: None,
        staged_added: None,
        staged_removed: None,
    }
}

#[derive(Serialize)]
pub struct GitDiff {
    /// Unified diff text. Empty if there is nothing to show.
    pub(crate) text: String,
    pub(crate) binary: bool,
    truncated: bool,
}

pub(crate) fn to_diff(out: Vec<u8>) -> GitDiff {
    let truncated = out.len() > MAX_DIFF_BYTES;
    let text = String::from_utf8_lossy(&out[..out.len().min(MAX_DIFF_BYTES)]).into_owned();
    let binary = text
        .lines()
        .any(|l| l.starts_with("Binary files ") && l.ends_with(" differ"));
    GitDiff {
        text,
        binary,
        truncated,
    }
}

/// Diff one file. `staged`: index vs HEAD; otherwise working tree vs index.
/// Untracked files are shown as entirely added.
#[command]
pub async fn git_diff(
    root: String,
    file: String,
    staged: bool,
    untracked: bool,
) -> Result<GitDiff, String> {
    tokio::task::spawn_blocking(move || {
        let root_path = Path::new(&root);
        let out = if untracked {
            // Compares against an empty file; exits 1 when there's a difference.
            run_git(
                root_path,
                &["diff", "--no-index", "--no-color", "--", "/dev/null", &file],
                &[0, 1],
            )?
        } else if staged {
            run_git(
                root_path,
                &["diff", "--cached", "--no-color", "-M", "--", &file],
                &[0],
            )?
        } else {
            run_git(root_path, &["diff", "--no-color", "--", &file], &[0])?
        };

        Ok(to_diff(out))
    })
    .await
    .map_err(|e| format!("Task join error: {}", e))?
}
