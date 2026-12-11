//! File Manager search: name matching that forgives separators, case and
//! accents, plus a background "search subfolders" walk that streams results.
//!
//! Matching (one rule for both the current-folder filter and the deep search):
//! - Spaces, `-`, `_`, `.` and other punctuation are ignored, so `my-file`,
//!   `my_file`, `my file` and `myfile` all match each other.
//! - Case and common accents are ignored (`resume` finds `Résumé.pdf`).
//! - Each space-separated word must appear somewhere in the name, in any order.
//! - `*.mp4` or `ext:mp4` only keeps files with that extension.

use serde::Serialize;
use std::collections::VecDeque;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, UNIX_EPOCH};
use tauri::{Emitter, WebviewWindow};
use crate::files::is_hidden;

/// Stop collecting after this many results; the UI says the list was cut short.
const MAX_HITS: usize = 2000;
/// Send results (and progress) to the window this often.
const BATCH_EVERY: Duration = Duration::from_millis(150);

/// Bumped by every new search and by cancel; a running walk stops when it no
/// longer matches its own id.
static CURRENT: AtomicU64 = AtomicU64::new(0);

// ---- Matching ------------------------------------------------------------------

/// Lowercase and drop accents from common Latin letters.
fn fold(c: char, out: &mut String) {
    let base = match c {
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' | 'ă' | 'ą' | 'À' | 'Á' | 'Â' | 'Ã' | 'Ä' | 'Å' | 'Ā' | 'Ă' | 'Ą' => 'a',
        'ç' | 'ć' | 'č' | 'Ç' | 'Ć' | 'Č' => 'c',
        'ď' | 'đ' | 'Ď' | 'Đ' => 'd',
        'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ę' | 'ě' | 'È' | 'É' | 'Ê' | 'Ë' | 'Ē' | 'Ę' | 'Ě' => 'e',
        'ğ' | 'Ğ' => 'g',
        'ì' | 'í' | 'î' | 'ï' | 'ī' | 'Ì' | 'Í' | 'Î' | 'Ï' | 'Ī' => 'i',
        'ł' | 'ľ' | 'Ł' | 'Ľ' => 'l',
        'ñ' | 'ń' | 'ň' | 'Ñ' | 'Ń' | 'Ň' => 'n',
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' | 'ő' | 'Ò' | 'Ó' | 'Ô' | 'Õ' | 'Ö' | 'Ø' | 'Ō' | 'Ő' => 'o',
        'ř' | 'Ř' => 'r',
        'ś' | 'š' | 'ş' | 'Ś' | 'Š' | 'Ş' => 's',
        'ť' | 'ţ' | 'Ť' | 'Ţ' => 't',
        'ù' | 'ú' | 'û' | 'ü' | 'ū' | 'ů' | 'ű' | 'Ù' | 'Ú' | 'Û' | 'Ü' | 'Ū' | 'Ů' | 'Ű' => 'u',
        'ý' | 'ÿ' | 'Ý' | 'Ÿ' => 'y',
        'ź' | 'ż' | 'ž' | 'Ź' | 'Ż' | 'Ž' => 'z',
        'ß' => {
            out.push_str("ss");
            return;
        }
        'æ' | 'Æ' => {
            out.push_str("ae");
            return;
        }
        _ => {
            out.extend(c.to_lowercase());
            return;
        }
    };
    out.push(base);
}

/// A name with separators removed, plus where each word starts in it.
/// Words split at punctuation/spaces and at camelCase humps ("MyFile").
struct Compact {
    text: String,
    word_starts: Vec<usize>,
}

fn compact(s: &str) -> Compact {
    let mut text = String::with_capacity(s.len());
    let mut word_starts = Vec::new();
    let mut prev: Option<char> = None;
    for c in s.chars() {
        if !c.is_alphanumeric() {
            prev = None;
            continue;
        }
        let new_word = match prev {
            None => true,
            Some(p) => (p.is_lowercase() && c.is_uppercase()) || (p.is_alphabetic() != c.is_alphabetic()),
        };
        if new_word {
            word_starts.push(text.len());
        }
        fold(c, &mut text);
        prev = Some(c);
    }
    Compact { text, word_starts }
}

pub struct Query {
    /// Each typed word with separators removed; all must be found.
    tokens: Vec<String>,
    /// Allowed extensions (lowercase, no dot); empty means any.
    exts: Vec<String>,
}

impl Query {
    pub fn parse(raw: &str) -> Query {
        let mut tokens = Vec::new();
        let mut exts = Vec::new();
        for piece in raw.split_whitespace() {
            let lower = piece.to_lowercase();
            if let Some(ext) = lower.strip_prefix("ext:") {
                exts.extend(ext.split(',').map(|e| e.trim_start_matches('.').to_string()).filter(|e| !e.is_empty()));
                continue;
            }
            if let Some(ext) = lower.strip_prefix("*.") {
                if !ext.is_empty() && !ext.contains(['*', '.']) {
                    exts.push(ext.to_string());
                    continue;
                }
            }
            let t = compact(piece).text;
            if !t.is_empty() {
                tokens.push(t);
            }
        }
        Query { tokens, exts }
    }

    pub fn is_empty(&self) -> bool {
        self.tokens.is_empty() && self.exts.is_empty()
    }

    /// None = no match. Otherwise lower is better:
    /// 0 the whole name (without extension) is what was typed,
    /// 1 the name starts with the first word typed,
    /// 2 every word typed starts a word in the name,
    /// 3 found somewhere inside.
    pub fn score(&self, name: &str, is_dir: bool) -> Option<u32> {
        if !self.exts.is_empty() {
            if is_dir {
                return None;
            }
            let lower = name.to_lowercase();
            if !self.exts.iter().any(|e| lower.ends_with(&format!(".{e}"))) {
                return None;
            }
        }
        if self.tokens.is_empty() {
            return Some(0);
        }
        let c = compact(name);
        if !self.tokens.iter().all(|t| c.text.contains(t.as_str())) {
            return None;
        }
        let stem = match name.rfind('.') {
            Some(i) if i > 0 && !is_dir => &name[..i],
            _ => name,
        };
        if compact(stem).text == self.tokens.concat() {
            return Some(0);
        }
        if c.text.starts_with(self.tokens[0].as_str()) {
            return Some(1);
        }
        let at_word_start = |t: &str| c.text.match_indices(t).any(|(i, _)| c.word_starts.binary_search(&i).is_ok());
        if self.tokens.iter().all(|t| at_word_start(t)) {
            return Some(2);
        }
        Some(3)
    }
}

/// Current-folder filter: a score per name (same order), None where it doesn't match.
#[tauri::command]
pub fn rank_file_names(query: String, names: Vec<(String, bool)>) -> Vec<Option<u32>> {
    let q = Query::parse(&query);
    names.iter().map(|(n, d)| if q.is_empty() { Some(0) } else { q.score(n, *d) }).collect()
}

// ---- Deep search -----------------------------------------------------------------

#[derive(Serialize, Clone)]
struct Hit {
    name: String,
    path: String,
    is_dir: bool,
    size: Option<u64>,
    modified: Option<u64>,
    /// Containing folder, relative to where the search started ("" = right there).
    folder: String,
    depth: u32,
    score: u32,
}

#[derive(Serialize, Clone)]
struct Batch {
    id: u64,
    hits: Vec<Hit>,
    /// Folders looked through so far.
    scanned: u64,
    done: bool,
    /// Stopped at MAX_HITS.
    truncated: bool,
    /// Stopped because a newer search started or it was cancelled.
    cancelled: bool,
}

/// Folders never worth searching: huge, generated, or system-only.
pub(crate) fn skip_dir(name: &str, path: &Path) -> bool {
    let lower = name.to_lowercase();
    // AppData is mostly caches and temp files (often 100,000+ folders). It's only
    // skipped when met along the way: starting a search inside it still works.
    matches!(lower.as_str(), "appdata" | ".git" | "node_modules" | "__pycache__" | "$recycle.bin" | "system volume information")
        // Build output folders (Rust's target/, many caches) mark themselves with this file.
        || (lower == "target" && path.join("CACHEDIR.TAG").exists())
}

/// Start searching below `root`; results arrive as `file-search://batch` events
/// in the calling window. Returns the search id the events carry.
#[tauri::command]
pub fn file_search_start(window: WebviewWindow, root: String, query: String, show_hidden: bool) -> Result<u64, String> {
    let q = Query::parse(&query);
    if q.is_empty() {
        return Err("Type something to search for.".into());
    }
    let root_path = PathBuf::from(&root);
    if !root_path.is_dir() {
        return Err(format!("{root} is not a folder."));
    }
    let id = CURRENT.fetch_add(1, Ordering::SeqCst) + 1;
    std::thread::Builder::new()
        .name("file-search".into())
        .spawn(move || {
            let label = window.label().to_string();
            walk(root_path, q, show_hidden, id, |b| {
                let _ = window.emit_to(label.as_str(), "file-search://batch", b);
            })
        })
        .map_err(|e| e.to_string())?;
    Ok(id)
}

#[tauri::command]
pub fn file_search_cancel() {
    CURRENT.fetch_add(1, Ordering::SeqCst);
}

/// One folder waiting to be read: its path, its path relative to the search
/// root, and how deep it is.
type Job = (PathBuf, String, u32);

struct Work {
    queue: VecDeque<Job>,
    /// Workers reading a folder right now (they may add more jobs).
    busy: usize,
    /// Set when the walk should end: finished, cut short or cancelled.
    stop: bool,
}

/// Read folders on a few threads at once (Windows reads separate folders in
/// parallel well); this thread sends what they find in batches.
fn walk(root: PathBuf, q: Query, show_hidden: bool, id: u64, send: impl Fn(Batch)) {
    let workers = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).clamp(2, 8);
    let work = Mutex::new(Work { queue: VecDeque::from([(root, String::new(), 0)]), busy: 0, stop: false });
    let wake = Condvar::new();
    let found: Mutex<Vec<Hit>> = Mutex::new(Vec::new());
    let found_total = AtomicUsize::new(0);
    let scanned = AtomicU64::new(0);
    let truncated = AtomicBool::new(false);
    let cancelled = || CURRENT.load(Ordering::SeqCst) != id;

    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| loop {
                // Take the next folder, or finish once nothing is queued and nobody can add more.
                let (dir, rel, depth) = {
                    let mut w = work.lock().unwrap();
                    loop {
                        if w.stop {
                            return;
                        }
                        if let Some(job) = w.queue.pop_front() {
                            w.busy += 1;
                            break job;
                        }
                        if w.busy == 0 {
                            w.stop = true;
                            wake.notify_all();
                            return;
                        }
                        w = wake.wait(w).unwrap();
                    }
                };

                let mut subdirs = Vec::new();
                let mut hits = Vec::new();
                if !cancelled() {
                    read_one(&dir, &rel, depth, &q, show_hidden, &mut subdirs, &mut hits);
                }
                scanned.fetch_add(1, Ordering::Relaxed);

                let mut stop = cancelled();
                if !hits.is_empty() {
                    let total = found_total.fetch_add(hits.len(), Ordering::SeqCst) + hits.len();
                    let mut f = found.lock().unwrap();
                    let room = MAX_HITS.saturating_sub(total - hits.len());
                    hits.truncate(room);
                    f.extend(hits);
                    if total >= MAX_HITS {
                        truncated.store(true, Ordering::SeqCst);
                        stop = true;
                    }
                }

                let mut w = work.lock().unwrap();
                w.busy -= 1;
                if stop {
                    w.stop = true;
                } else {
                    w.queue.extend(subdirs);
                }
                wake.notify_all();
            });
        }

        // Send progress until the workers are done.
        loop {
            std::thread::sleep(BATCH_EVERY);
            let finished = work.lock().unwrap().stop;
            let hits = std::mem::take(&mut *found.lock().unwrap());
            if finished {
                // Put them back for the final batch below, after every worker has stopped.
                found.lock().unwrap().splice(0..0, hits);
                break;
            }
            send(Batch { id, hits, scanned: scanned.load(Ordering::Relaxed), done: false, truncated: false, cancelled: false });
        }
    });

    send(Batch {
        id,
        hits: std::mem::take(&mut *found.lock().unwrap()),
        scanned: scanned.load(Ordering::Relaxed),
        done: true,
        truncated: truncated.load(Ordering::SeqCst),
        cancelled: cancelled(),
    });
}

/// List one folder: queue its subfolders, keep the entries that match.
fn read_one(dir: &Path, rel: &str, depth: u32, q: &Query, show_hidden: bool, subdirs: &mut Vec<Job>, hits: &mut Vec<Hit>) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        let meta = entry.metadata().ok();
        // Same rule as the folder view.
        if !show_hidden && is_hidden(&name, meta.as_ref()) {
            continue;
        }
        let Ok(ft) = entry.file_type() else { continue };
        let path = entry.path();
        // Symlinks and junctions are listed but never followed (no loops, no double counting).
        let is_dir = ft.is_dir() || (ft.is_symlink() && path.is_dir());
        if ft.is_dir() && !skip_dir(&name, &path) {
            let child_rel = if rel.is_empty() { name.clone() } else { format!("{rel}\\{name}") };
            subdirs.push((path.clone(), child_rel, depth + 1));
        }
        let Some(score) = q.score(&name, is_dir) else { continue };
        hits.push(Hit {
            size: if is_dir { None } else { meta.as_ref().map(|m| m.len()) },
            modified: meta
                .and_then(|m| m.modified().ok())
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_secs()),
            name,
            path: path.to_string_lossy().to_string(),
            is_dir,
            folder: rel.to_string(),
            depth,
            score,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(q: &str, name: &str) -> Option<u32> {
        Query::parse(q).score(name, false)
    }

    #[test]
    fn separators_case_accents_and_order() {
        for name in ["my-file.txt", "my_file.txt", "my file.txt", "myfile.txt", "MyFile.txt"] {
            for q in ["my-file", "my_file", "my file", "myfile", "MYFILE"] {
                assert!(s(q, name).is_some(), "{q} should match {name}");
            }
        }
        assert!(s("resume", "Résumé.pdf").is_some());
        assert!(s("report final", "Final_Report-v2.docx").is_some());
        assert!(s("report pdf", "report.pdf").is_some());
        assert!(s("reprot", "report.pdf").is_none());
        assert!(s("final draft", "Final_Report.docx").is_none());
    }

    #[test]
    fn hidden_files_are_found_only_when_shown() {
        let folder = std::env::temp_dir().join(format!("dev-toolkit-test-search-{}", std::process::id()));
        for dir in [".config", ".git", "src"] {
            fs::create_dir_all(folder.join(dir)).unwrap();
        }
        fs::write(folder.join(".note.txt"), "").unwrap();
        fs::write(folder.join("note.txt"), "").unwrap();
        let search = |show_hidden| {
            let (mut subdirs, mut hits) = (Vec::new(), Vec::new());
            read_one(&folder, "", 0, &Query::parse("note"), show_hidden, &mut subdirs, &mut hits);
            let mut names: Vec<_> = hits.into_iter().map(|h| h.name).collect();
            let mut dirs: Vec<_> = subdirs.into_iter().map(|(_, rel, _)| rel).collect();
            names.sort();
            dirs.sort();
            (names.join(" "), dirs.join(" "))
        };
        let (without, with) = (search(false), search(true));
        fs::remove_dir_all(&folder).unwrap();
        assert_eq!(without, ("note.txt".into(), "src".into()));
        assert_eq!(with, (".note.txt note.txt".into(), ".config src".into()));
    }

    #[test]
    fn extensions() {
        assert!(s("*.mp4", "clip.MP4").is_some());
        assert!(s("ext:mp4", "clip.mp4").is_some());
        assert!(s("ext:.mp4,mkv", "clip.mkv").is_some());
        assert!(s("*.mp4", "clip.mkv").is_none());
        assert!(s("holiday *.mp4", "Holiday 2024.mp4").is_some());
        assert!(s("holiday *.mp4", "Holiday 2024.jpg").is_none());
        assert!(Query::parse("*.mp4").score("videos.mp4", true).is_none(), "folders don't have extensions");
    }

    #[test]
    fn ranking() {
        assert_eq!(s("report", "Report.docx"), Some(0));
        assert_eq!(s("report", "report-final.docx"), Some(1));
        assert_eq!(s("final", "Report_Final.docx"), Some(2));
        assert_eq!(s("final", "ReportFinal.docx"), Some(2), "camelCase hump counts as a word start");
        assert_eq!(s("port", "Report.docx"), Some(3));
    }

    #[test]
    #[ignore]
    fn timing_home_folder() {
        let home = std::env::var("SEARCH_ROOT").map(PathBuf::from).unwrap_or_else(|_| PathBuf::from(std::env::var("USERPROFILE").unwrap()));
        for q in ["readme", "*.mp4", "cargo toml", "*.svelte"] {
            let id = CURRENT.fetch_add(1, Ordering::SeqCst) + 1;
            let t = std::time::Instant::now();
            let total = std::cell::Cell::new(0usize);
            let info = std::cell::Cell::new((0u64, false));
            walk(home.clone(), Query::parse(q), false, id, |b| {
                total.set(total.get() + b.hits.len());
                if b.done { info.set((b.scanned, b.truncated)); }
            });
            println!("{q:>12}: {} hits, {} folders, truncated={}, {:?}", total.get(), info.get().0, info.get().1, t.elapsed());
        }
    }

    #[test]
    fn rank_names_keeps_order() {
        let r = rank_file_names("pdf".into(), vec![("a.pdf".into(), false), ("b.txt".into(), false)]);
        assert!(r[0].is_some() && r[1].is_none());
    }
}
