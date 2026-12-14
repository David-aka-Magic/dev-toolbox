//! Tells the File Manager when something in the folder it shows changes: a file saved,
//! made, renamed or deleted there, by this app or any other. Only that one folder is
//! watched, not the ones inside it, and only one at a time.
//!
//! Changes often come in bursts, like a program writing a file in many pieces, so they're
//! gathered for a moment and sent as one "folder-changed" event with the folder's path.

use std::path::Path;
use std::sync::mpsc;
use std::sync::Mutex;
use std::time::Duration;

use notify::{EventKind, RecursiveMode, Watcher};
use tauri::{AppHandle, Emitter, State};

/// How long to wait for more changes after one, before telling the page.
const GATHER: Duration = Duration::from_millis(300);

#[derive(Default)]
pub struct FolderWatch(Mutex<Option<(String, notify::RecommendedWatcher)>>);

/// Watches `path` from now on, instead of whatever was watched before; nothing with None.
/// A folder that can't be watched, like some network drives, just isn't.
#[tauri::command]
pub fn watch_folder(path: Option<String>, app: AppHandle, state: State<'_, FolderWatch>) {
    let mut current = state.0.lock().unwrap();
    if current.as_ref().map(|(p, _)| p) == path.as_ref() {
        return;
    }
    // Dropping the old watcher stops it, and ends its thread below.
    *current = None;
    let Some(path) = path else { return };
    let folder = path.clone();
    let changed = move || {
        let _ = app.emit("folder-changed", &folder);
    };
    if let Some(watcher) = start(&path, changed) {
        *current = Some((path, watcher));
    }
}

/// Calls `changed` after each burst of changes in `path`, until the watcher it gives back is dropped.
fn start(path: &str, changed: impl Fn() + Send + 'static) -> Option<notify::RecommendedWatcher> {
    let (tx, rx) = mpsc::channel::<()>();
    let mut watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
        // Reading a file isn't a change.
        if let Ok(event) = event {
            if !matches!(event.kind, EventKind::Access(_)) {
                let _ = tx.send(());
            }
        }
    })
    .ok()?;
    watcher.watch(Path::new(path), RecursiveMode::NonRecursive).ok()?;

    std::thread::spawn(move || {
        // Ends when the watcher, and so the sender, is dropped.
        while rx.recv().is_ok() {
            std::thread::sleep(GATHER);
            while rx.try_recv().is_ok() {}
            changed();
        }
    });
    Some(watcher)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    fn wait_for(count: &AtomicUsize, at_least: usize) -> bool {
        for _ in 0..40 {
            if count.load(Ordering::SeqCst) >= at_least {
                return true;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        false
    }

    #[test]
    fn tells_of_new_files_once_per_burst_and_stops_when_dropped() {
        let dir = std::env::temp_dir().join(format!("dt-watch-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let count = Arc::new(AtomicUsize::new(0));
        let seen = count.clone();
        let watcher = start(dir.to_str().unwrap(), move || {
            seen.fetch_add(1, Ordering::SeqCst);
        })
        .expect("the folder can be watched");

        // Several files at once are one change.
        for i in 0..5 {
            std::fs::write(dir.join(format!("{i}.txt")), "x").unwrap();
        }
        assert!(wait_for(&count, 1), "the new files were noticed");
        std::thread::sleep(Duration::from_millis(500));
        assert_eq!(count.load(Ordering::SeqCst), 1);

        drop(watcher);
        std::thread::sleep(Duration::from_millis(100));
        std::fs::write(dir.join("after.txt"), "x").unwrap();
        std::thread::sleep(Duration::from_millis(600));
        assert_eq!(count.load(Ordering::SeqCst), 1, "nothing is told once it stops");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
