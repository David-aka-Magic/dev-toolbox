//! The Log Viewer's logs: files, pasted text and Docker containers' logs.
//!
//! A log can be far bigger than a page can hold, so only where each line starts, and what
//! level it is (error, warning, ...), is kept here. The page asks for the lines it shows, and
//! for the numbers of the lines that match a filter or a search. A file isn't kept in memory:
//! its lines are read from it when they're asked for. Files and containers are read again
//! from where they ended, for new lines, when the page asks to refresh them.

use std::collections::HashMap;
use std::fs::File;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::sync::Mutex;

use regex::RegexBuilder;
use serde::Serialize;
use tauri::State;

/// Levels, which are also where each is counted in `Log::counts`.
pub const NONE: u8 = 0;
pub const TRACE: u8 = 1;
pub const DEBUG: u8 = 2;
pub const INFO: u8 = 3;
pub const WARN: u8 = 4;
pub const ERROR: u8 = 5;
pub const FATAL: u8 = 6;

/// Longest a line is sent to the page; a longer one is cut there.
const LONGEST: usize = 10_000;
/// The most line numbers a filter or search returns.
const MOST_FOUND: usize = 2_000_000;
/// How many of a container's last lines are read when it's opened.
const DOCKER_TAIL: usize = 50_000;

#[derive(Default)]
pub struct LogState(Mutex<HashMap<String, Log>>);

enum Source {
    File { path: String },
    /// Pasted text, or a container's logs, which are kept here as they aren't in a file.
    Memory { bytes: Vec<u8>, container: Option<Container> },
}

struct Container {
    id: String,
    /// The time of the last line read, to read from next time.
    last: Option<String>,
}

struct Log {
    name: String,
    source: Source,
    /// Where each line starts.
    starts: Vec<u64>,
    levels: Vec<u8>,
    /// How many bytes have been read: where the next ones start.
    len: u64,
    /// Whether the last line has ended: if not, more may come on it.
    ended: bool,
    counts: [u32; 7],
}

#[derive(Serialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct LogInfo {
    id: String,
    name: String,
    /// "file", "text" or "docker".
    kind: &'static str,
    /// The file's path, or the container's id.
    target: String,
    lines: u32,
    bytes: u64,
    counts: [u32; 7],
    /// The file got shorter, as when it's started again: everything was read anew.
    reset: bool,
}

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct LogLine {
    text: String,
    level: u8,
}

impl Log {
    fn new(name: String, source: Source) -> Log {
        Log { name, source, starts: Vec::new(), levels: Vec::new(), len: 0, ended: true, counts: [0; 7] }
    }

    fn info(&self, id: &str, reset: bool) -> LogInfo {
        let (kind, target) = match &self.source {
            Source::File { path } => ("file", path.clone()),
            Source::Memory { container: Some(c), .. } => ("docker", c.id.clone()),
            Source::Memory { container: None, .. } => ("text", String::new()),
        };
        LogInfo {
            id: id.to_string(),
            name: self.name.clone(),
            kind,
            target,
            lines: self.starts.len() as u32,
            bytes: self.len,
            counts: self.counts,
            reset,
        }
    }

    /// Where reading carries on from. A last line that hadn't ended is read again, whole.
    fn resume(&mut self) -> u64 {
        if !self.ended {
            if let (Some(start), Some(level)) = (self.starts.pop(), self.levels.pop()) {
                self.counts[level as usize] -= 1;
                self.len = start;
                self.ended = true;
            }
        }
        self.len
    }

    /// Adds the lines read from `from` on.
    fn add(&mut self, from: u64, reader: impl Read) -> std::io::Result<()> {
        let mut reader = BufReader::with_capacity(1 << 20, reader);
        let mut line = Vec::new();
        let mut at = from;
        loop {
            line.clear();
            let read = reader.read_until(b'\n', &mut line)?;
            if read == 0 {
                break;
            }
            let ended = line.last() == Some(&b'\n');
            let previous = self.levels.last().copied().unwrap_or(NONE);
            let level = level_of(trim_end(&line), previous);
            self.starts.push(at);
            self.levels.push(level);
            self.counts[level as usize] += 1;
            self.ended = ended;
            at += read as u64;
        }
        self.len = at;
        Ok(())
    }

    fn reset(&mut self) {
        self.starts.clear();
        self.levels.clear();
        self.len = 0;
        self.ended = true;
        self.counts = [0; 7];
    }

    /// The bytes of lines `first` to `last`, with where they start in them.
    fn span(&self, first: usize, last: usize) -> std::io::Result<(Vec<u8>, u64)> {
        let start = self.starts[first];
        let end = self.starts.get(last + 1).copied().unwrap_or(self.len);
        match &self.source {
            Source::Memory { bytes, .. } => Ok((bytes[start as usize..end as usize].to_vec(), start)),
            Source::File { path } => {
                let mut file = File::open(path)?;
                file.seek(SeekFrom::Start(start))?;
                let mut bytes = Vec::with_capacity((end - start) as usize);
                file.take(end - start).read_to_end(&mut bytes)?;
                Ok((bytes, start))
            }
        }
    }

    /// Lines `first` on, `count` of them at most.
    fn lines(&self, first: usize, count: usize) -> std::io::Result<Vec<LogLine>> {
        if first >= self.starts.len() || count == 0 {
            return Ok(Vec::new());
        }
        let last = (first + count).min(self.starts.len()) - 1;
        let (bytes, base) = self.span(first, last)?;
        Ok((first..=last)
            .map(|i| {
                let from = (self.starts[i] - base) as usize;
                let to = self.starts.get(i + 1).map_or(bytes.len(), |s| (s - base) as usize).min(bytes.len());
                LogLine { text: text_of(trim_end(&bytes[from.min(to)..to])), level: self.levels[i] }
            })
            .collect())
    }

    /// The lines with these numbers, which needn't be next to each other, as when filtered.
    fn lines_at(&self, numbers: &[usize]) -> std::io::Result<Vec<LogLine>> {
        let mut file = match &self.source {
            Source::File { path } => Some(File::open(path)?),
            Source::Memory { .. } => None,
        };
        let mut out = Vec::with_capacity(numbers.len());
        for &i in numbers {
            if i >= self.starts.len() {
                break;
            }
            let start = self.starts[i];
            let end = self.starts.get(i + 1).copied().unwrap_or(self.len).min(start + (LONGEST as u64) * 4 + 2);
            let bytes = match (&self.source, file.as_mut()) {
                (Source::Memory { bytes, .. }, _) => bytes[start as usize..end as usize].to_vec(),
                (_, Some(file)) => {
                    file.seek(SeekFrom::Start(start))?;
                    let mut bytes = Vec::with_capacity((end - start) as usize);
                    file.by_ref().take(end - start).read_to_end(&mut bytes)?;
                    bytes
                }
                _ => Vec::new(),
            };
            out.push(LogLine { text: text_of(trim_end(&bytes)), level: self.levels[i] });
        }
        Ok(out)
    }

    /// Reads every line from `from` on in turn, for searching.
    fn each_line(&self, from: usize, mut visit: impl FnMut(usize, &[u8]) -> bool) -> std::io::Result<()> {
        if from >= self.starts.len() {
            return Ok(());
        }
        let start = self.starts[from];
        let reader: Box<dyn Read> = match &self.source {
            Source::Memory { bytes, .. } => Box::new(&bytes[start as usize..self.len as usize]),
            Source::File { path } => {
                let mut file = File::open(path)?;
                file.seek(SeekFrom::Start(start))?;
                Box::new(file.take(self.len - start))
            }
        };
        let mut reader = BufReader::with_capacity(1 << 20, reader);
        let mut line = Vec::new();
        for i in from..self.starts.len() {
            line.clear();
            if reader.read_until(b'\n', &mut line)? == 0 || !visit(i, trim_end(&line)) {
                break;
            }
        }
        Ok(())
    }
}

fn trim_end(line: &[u8]) -> &[u8] {
    let mut end = line.len();
    while end > 0 && matches!(line[end - 1], b'\n' | b'\r') {
        end -= 1;
    }
    &line[..end]
}

/// A line without the codes that color terminal output, which programs often write to their
/// logs too, and Docker always shows.
fn plain(line: &[u8]) -> std::borrow::Cow<'_, [u8]> {
    if !line.contains(&0x1b) {
        return std::borrow::Cow::Borrowed(line);
    }
    let mut out = Vec::with_capacity(line.len());
    let mut i = 0;
    while i < line.len() {
        if line[i] != 0x1b {
            out.push(line[i]);
            i += 1;
            continue;
        }
        match line.get(i + 1) {
            // CSI, like ESC[31m: up to a byte from @ to ~.
            Some(b'[') => {
                i += 2;
                while i < line.len() && !(0x40..=0x7e).contains(&line[i]) {
                    i += 1;
                }
                i += 1;
            }
            // OSC, like a window title or a link: up to BEL or ESC\.
            Some(b']') => {
                i += 2;
                while i < line.len() && line[i] != 0x07 && !(line[i] == 0x1b && line.get(i + 1) == Some(&b'\\')) {
                    i += 1;
                }
                i += if line.get(i) == Some(&0x07) { 1 } else { 2 };
            }
            _ => i += 2,
        }
    }
    std::borrow::Cow::Owned(out)
}

fn text_of(line: &[u8]) -> String {
    let line = &*plain(line);
    let cut = &line[..line.len().min(LONGEST * 4)];
    let text = String::from_utf8_lossy(cut);
    if text.chars().count() > LONGEST || cut.len() < line.len() {
        let mut short: String = text.chars().take(LONGEST).collect();
        short.push('…');
        short
    } else {
        text.into_owned()
    }
}

// ── Levels ──────────────────────────────────────────────────────────────

/// What level a word names, when it's in capitals or set off like one ("[error]", "warn:").
fn level_word(word: &str) -> Option<u8> {
    Some(match word.to_ascii_uppercase().as_str() {
        "FATAL" | "CRITICAL" | "CRIT" | "PANIC" | "EMERG" | "EMERGENCY" | "ALERT" => FATAL,
        "ERROR" | "ERR" | "SEVERE" | "FAIL" | "FAILURE" => ERROR,
        "WARN" | "WARNING" => WARN,
        "INFO" | "NOTICE" | "INFORMATION" => INFO,
        "DEBUG" | "DBG" | "FINE" => DEBUG,
        "TRACE" | "VERBOSE" | "FINER" | "FINEST" => TRACE,
        _ => return None,
    })
}

/// A line's level, from the first word in its start that names one. A line that names none
/// but is part of an error or warning above it, like a stack trace's, gets that one's.
pub fn level_of(line: &[u8], previous: u8) -> u8 {
    let line = &*plain(line);
    let head = String::from_utf8_lossy(&line[..line.len().min(300)]);
    let bytes = head.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if !bytes[i].is_ascii_alphanumeric() {
            i += 1;
            continue;
        }
        let start = i;
        while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
            i += 1;
        }
        let word = &head[start..i];
        let before = if start > 0 { bytes[start - 1] } else { b' ' };
        let after = bytes.get(i).copied().unwrap_or(b' ');
        if let Some(level) = level_word(word) {
            let capitals = word.bytes().all(|b| b.is_ascii_uppercase());
            // In small letters it's only a level when it's set off like one, so that
            // "no error found" isn't an error.
            let set_off = matches!(before, b'[' | b'<' | b'(' | b'=' | b'"' | b'|' | b'\'')
                || matches!(after, b':' | b']' | b'>' | b')' | b'|')
                || (start == 0 && after == b' ');
            if capitals || set_off {
                return level;
            }
        }
        if word == "panicked" || word == "Traceback" || (word.ends_with("Exception") && word.len() > 9) {
            return if word == "panicked" { FATAL } else { ERROR };
        }
    }
    let continues = line.first().is_some_and(|b| *b == b' ' || *b == b'\t')
        || line.starts_with(b"Caused by")
        || line.starts_with(b"at ");
    if continues && previous >= WARN {
        previous
    } else {
        NONE
    }
}

// ── Commands ────────────────────────────────────────────────────────────

fn new_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

fn file_name(path: &str) -> String {
    std::path::Path::new(path).file_name().map_or(path.to_string(), |n| n.to_string_lossy().into_owned())
}

async fn blocking<T: Send + 'static>(work: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(work).await.map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn log_open_file(path: String, state: State<'_, LogState>) -> Result<LogInfo, String> {
    let log = blocking(move || {
        let file = File::open(&path).map_err(|e| format!("{path} can't be opened: {e}"))?;
        let mut log = Log::new(file_name(&path), Source::File { path });
        log.add(0, file).map_err(|e| e.to_string())?;
        Ok(log)
    })
    .await?;
    let id = new_id();
    let info = log.info(&id, false);
    state.0.lock().unwrap().insert(id, log);
    Ok(info)
}

#[tauri::command]
pub fn log_open_text(name: String, text: String, state: State<'_, LogState>) -> Result<LogInfo, String> {
    let bytes = text.into_bytes();
    let mut log = Log::new(name, Source::Memory { bytes: Vec::new(), container: None });
    log.add(0, &bytes[..]).map_err(|e| e.to_string())?;
    log.source = Source::Memory { bytes, container: None };
    let id = new_id();
    let info = log.info(&id, false);
    state.0.lock().unwrap().insert(id, log);
    Ok(info)
}

#[tauri::command]
pub async fn log_open_docker(container: String, name: String, state: State<'_, LogState>) -> Result<LogInfo, String> {
    let (text, last) = blocking({
        let container = container.clone();
        move || crate::docker::read_logs(&container, None, DOCKER_TAIL)
    })
    .await?;
    let bytes = text.into_bytes();
    let mut log = Log::new(name, Source::Memory { bytes: Vec::new(), container: None });
    log.add(0, &bytes[..]).map_err(|e| e.to_string())?;
    log.source = Source::Memory { bytes, container: Some(Container { id: container, last }) };
    let id = new_id();
    let info = log.info(&id, false);
    state.0.lock().unwrap().insert(id, log);
    Ok(info)
}

#[tauri::command]
pub fn log_lines(id: String, start: u32, count: u32, state: State<'_, LogState>) -> Result<Vec<LogLine>, String> {
    let logs = state.0.lock().unwrap();
    let log = logs.get(&id).ok_or("That log isn't open.")?;
    log.lines(start as usize, count.min(5_000) as usize).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn log_lines_at(id: String, lines: Vec<u32>, state: State<'_, LogState>) -> Result<Vec<LogLine>, String> {
    let logs = state.0.lock().unwrap();
    let log = logs.get(&id).ok_or("That log isn't open.")?;
    let numbers: Vec<usize> = lines.iter().take(5_000).map(|n| *n as usize).collect();
    log.lines_at(&numbers).map_err(|e| e.to_string())
}

/// The numbers of the lines from `from` on with one of `levels` (all levels when there are
/// none) that have `query` in them, as text or a regular expression.
#[tauri::command]
pub async fn log_find(
    id: String,
    levels: Vec<u8>,
    query: String,
    regex: bool,
    match_case: bool,
    from: Option<u32>,
    state: State<'_, LogState>,
) -> Result<Vec<u32>, String> {
    let from = from.unwrap_or(0) as usize;
    let wanted = |level: u8| levels.is_empty() || levels.contains(&level);
    let matcher: Option<Box<dyn Fn(&str) -> bool + Send>> = if query.is_empty() {
        None
    } else if regex {
        let re = RegexBuilder::new(&query)
            .case_insensitive(!match_case)
            .build()
            .map_err(|e| format!("That isn't a regular expression that works: {e}"))?;
        Some(Box::new(move |line: &str| re.is_match(line)))
    } else if match_case {
        Some(Box::new(move |line: &str| line.contains(&query)))
    } else {
        let query = query.to_lowercase();
        Some(Box::new(move |line: &str| line.to_lowercase().contains(&query)))
    };
    let logs = state.0.lock().unwrap();
    let log = logs.get(&id).ok_or("That log isn't open.")?;
    let mut found = Vec::new();
    match matcher {
        None => {
            for (i, level) in log.levels.iter().enumerate().skip(from) {
                if wanted(*level) {
                    found.push(i as u32);
                    if found.len() >= MOST_FOUND {
                        break;
                    }
                }
            }
        }
        Some(matches) => {
            log.each_line(from, |i, line| {
                if wanted(log.levels[i]) && matches(&String::from_utf8_lossy(&plain(line))) {
                    found.push(i as u32);
                }
                found.len() < MOST_FOUND
            })
            .map_err(|e| e.to_string())?;
        }
    }
    Ok(found)
}

/// Reads what's been added to a file or a container's logs since the last time.
#[tauri::command]
pub async fn log_refresh(id: String, state: State<'_, LogState>) -> Result<LogInfo, String> {
    // A container is asked outside the lock, as that takes a while.
    let container = {
        let logs = state.0.lock().unwrap();
        let log = logs.get(&id).ok_or("That log isn't open.")?;
        match &log.source {
            Source::Memory { container: Some(c), .. } => Some((c.id.clone(), c.last.clone())),
            _ => None,
        }
    };
    if let Some((container, last)) = container {
        let (text, last) = blocking(move || crate::docker::read_logs(&container, last.as_deref(), DOCKER_TAIL)).await?;
        let mut logs = state.0.lock().unwrap();
        let log = logs.get_mut(&id).ok_or("That log isn't open.")?;
        if !text.is_empty() {
            let from = log.len;
            log.add(from, text.as_bytes()).map_err(|e| e.to_string())?;
            if let Source::Memory { bytes, container: Some(c) } = &mut log.source {
                bytes.extend_from_slice(text.as_bytes());
                c.last = last;
            }
        }
        return Ok(log.info(&id, false));
    }

    let mut logs = state.0.lock().unwrap();
    let log = logs.get_mut(&id).ok_or("That log isn't open.")?;
    let Source::File { path } = &log.source else {
        return Ok(log.info(&id, false));
    };
    let mut file = File::open(path).map_err(|e| format!("{} can't be read any more: {e}", log.name))?;
    let size = file.metadata().map_err(|e| e.to_string())?.len();
    if size == log.len && log.ended {
        return Ok(log.info(&id, false));
    }
    let reset = size < log.len;
    if reset {
        log.reset();
    }
    let from = log.resume();
    file.seek(SeekFrom::Start(from)).map_err(|e| e.to_string())?;
    log.add(from, file).map_err(|e| e.to_string())?;
    Ok(log.info(&id, reset))
}

#[tauri::command]
pub fn log_close(id: String, state: State<'_, LogState>) {
    state.0.lock().unwrap().remove(&id);
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FoundPath {
    path: String,
    is_dir: bool,
}

/// Where a path written in a log is, if it's there: as it is, or for a relative one, in one
/// of `bases` (like the log's own folder and the project's), first found first. "~" is the
/// home folder.
#[tauri::command]
pub async fn log_find_path(path: String, bases: Vec<String>) -> Option<FoundPath> {
    tauri::async_runtime::spawn_blocking(move || {
        let path = match path.strip_prefix("~/").or_else(|| path.strip_prefix("~\\")) {
            Some(rest) => dirs::home_dir()?.join(rest),
            None => std::path::PathBuf::from(&path),
        };
        let tries: Vec<std::path::PathBuf> = if path.is_absolute() {
            vec![path]
        } else {
            bases.iter().map(|b| std::path::Path::new(b).join(&path)).collect()
        };
        tries.into_iter().find_map(|p| {
            let meta = std::fs::metadata(&p).ok()?;
            let p = dunce_like(p.canonicalize().unwrap_or(p));
            Some(FoundPath { path: p.to_string_lossy().into_owned(), is_dir: meta.is_dir() })
        })
    })
    .await
    .ok()
    .flatten()
}

/// Takes the \\?\ off what canonicalize gives on Windows, which the other tools don't expect.
fn dunce_like(p: std::path::PathBuf) -> std::path::PathBuf {
    match p.to_str().and_then(|s| s.strip_prefix(r"\\?\")) {
        Some(rest) if !rest.starts_with("UNC\\") => rest.into(),
        _ => p,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn memory(text: &str) -> Log {
        let mut log = Log::new("test".into(), Source::Memory { bytes: Vec::new(), container: None });
        log.add(0, text.as_bytes()).unwrap();
        log.source = Source::Memory { bytes: text.as_bytes().to_vec(), container: None };
        log
    }

    #[test]
    fn levels_from_common_formats() {
        let level = |line: &str| level_of(line.as_bytes(), NONE);
        assert_eq!(level("2024-01-02 10:00:00 ERROR Something broke"), ERROR);
        assert_eq!(level("[warn] disk is almost full"), WARN);
        assert_eq!(level("level=info msg=\"started\""), INFO);
        assert_eq!(level("{\"level\":\"debug\",\"msg\":\"x\"}"), DEBUG);
        assert_eq!(level("error: cannot find module"), ERROR);
        assert_eq!(level("thread 'main' panicked at src/main.rs:3:5"), FATAL);
        assert_eq!(level("java.lang.NullPointerException: oops"), ERROR);
        assert_eq!(level("Traceback (most recent call last):"), ERROR);
        assert_eq!(level("CRITICAL out of memory"), FATAL);
        assert_eq!(level("trace: entering"), TRACE);
        // Words that only look like levels.
        assert_eq!(level("Build finished with no error found"), NONE);
        assert_eq!(level("0 errors, 2 warnings"), NONE);
        assert_eq!(level("NO_ERROR returned"), NONE);
    }

    #[test]
    fn stack_traces_keep_the_level_above() {
        assert_eq!(level_of(b"    at Foo.bar(Foo.java:10)", ERROR), ERROR);
        assert_eq!(level_of(b"Caused by: the disk is full", WARN), WARN);
        assert_eq!(level_of(b"    indented but after info", INFO), NONE);
        assert_eq!(level_of(b"\x1b[2m12:00:01\x1b[0m \x1b[31mERROR\x1b[0m boom", NONE), ERROR);
        assert_eq!(text_of(b"\x1b[33mwarn\x1b[0m: \x1b]8;;http://x\x07link\x1b]8;;\x07 done"), "warn: link done");
    }

    #[test]
    fn reads_lines_and_counts_levels() {
        let log = memory("INFO a\r\nWARN b\nERROR c\n  at x\nplain");
        assert_eq!(log.starts.len(), 5);
        assert_eq!(log.counts[INFO as usize], 1);
        assert_eq!(log.counts[ERROR as usize], 2);
        assert_eq!(log.counts[NONE as usize], 1);
        let lines = log.lines(1, 3).unwrap();
        assert_eq!(lines[0], LogLine { text: "WARN b".into(), level: WARN });
        assert_eq!(lines[2], LogLine { text: "  at x".into(), level: ERROR });
        assert_eq!(log.lines(4, 10).unwrap()[0].text, "plain");
        assert!(!log.ended);
    }

    #[test]
    fn carries_on_a_line_that_had_not_ended() {
        let dir = std::env::temp_dir().join(format!("dt-log-{}", new_id()));
        std::fs::write(&dir, "INFO one\nWARN tw").unwrap();
        let path = dir.to_string_lossy().into_owned();
        let mut log = Log::new("f".into(), Source::File { path: path.clone() });
        log.add(0, File::open(&path).unwrap()).unwrap();
        assert_eq!(log.starts.len(), 2);

        std::fs::write(&dir, "INFO one\nWARN two\nERROR three\n").unwrap();
        let from = log.resume();
        let mut file = File::open(&path).unwrap();
        file.seek(SeekFrom::Start(from)).unwrap();
        log.add(from, file).unwrap();
        assert_eq!(log.starts.len(), 3);
        assert_eq!(log.counts[WARN as usize], 1);
        let lines = log.lines(0, 3).unwrap();
        assert_eq!(lines[1].text, "WARN two");
        assert_eq!(lines[2].text, "ERROR three");
        std::fs::remove_file(&dir).unwrap();
    }

    #[test]
    fn finds_lines_by_text() {
        let log = memory("INFO alpha\nERROR beta\nWARN Alpha beta\n");
        let mut found = Vec::new();
        log.each_line(0, |i, line| {
            if String::from_utf8_lossy(line).to_lowercase().contains("alpha") {
                found.push(i);
            }
            true
        })
        .unwrap();
        assert_eq!(found, vec![0, 2]);
        let mut later = Vec::new();
        log.each_line(1, |i, _| {
            later.push(i);
            true
        })
        .unwrap();
        assert_eq!(later, vec![1, 2]);
        let picked = log.lines_at(&[2, 0]).unwrap();
        assert_eq!(picked[0].text, "WARN Alpha beta");
        assert_eq!(picked[1].text, "INFO alpha");
    }

    #[test]
    fn cuts_very_long_lines() {
        let long = "x".repeat(LONGEST + 50);
        let log = memory(&long);
        let text = &log.lines(0, 1).unwrap()[0].text;
        assert_eq!(text.chars().count(), LONGEST + 1);
        assert!(text.ends_with('…'));
    }
}
