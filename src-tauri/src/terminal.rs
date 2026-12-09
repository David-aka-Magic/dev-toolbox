use portable_pty::{native_pty_system, CommandBuilder, PtySize, MasterPty};
use std::sync::{Arc, Mutex};
use std::io::{Read, Write};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;
use tauri::{AppHandle, Emitter, State};
use uuid::Uuid;

pub struct TerminalSession {
    pub pty_master: Box<dyn MasterPty + Send>,
    pub writer: Box<dyn Write + Send>,
}

pub struct TerminalState {
    pub sessions: Arc<Mutex<HashMap<String, TerminalSession>>>,
}

impl Default for TerminalState {
    fn default() -> Self {
        Self {
            sessions: Arc::new(Mutex::new(HashMap::new())),
        }
    }
}

fn command_exists(cmd: &str) -> bool {
    if cfg!(target_os = "windows") {
        std::process::Command::new("where")
            .arg(cmd)
            .output()
            .map(|output| output.status.success())
            .unwrap_or(false)
    } else {
        std::process::Command::new("which")
            .arg(cmd)
            .output()
            .map(|output| output.status.success())
            .unwrap_or(false)
    }
}

// ─── Running code from a note ─────────────────────────────────────────────────
// Lines typed at a prompt run one at a time, and Python's own prompt treats a blank line
// as the end of a block, so a script has to go in a file for it to run as written.

const SCRIPT_FOLDER: &str = "dev-toolkit-scripts";
/// Long enough that nothing still running loses its file.
const SCRIPT_MAX_AGE: Duration = Duration::from_secs(24 * 60 * 60);

/// The file extension for a language, and its programs in the order to try them. The
/// Python launcher comes first because Windows has a `python` that only offers to
/// install Python from the store.
fn script_language(language: &str) -> Option<(&'static str, &'static [&'static str])> {
    match language {
        "python" | "py" | "python3" => Some(("py", &["py", "python", "python3"])),
        "lua" => Some(("lua", &["lua", "lua54", "lua5.4", "luajit"])),
        _ => None,
    }
}

fn clear_old_scripts(folder: &Path, max_age: Duration) {
    let Ok(entries) = std::fs::read_dir(folder) else { return };
    for entry in entries.flatten() {
        let age = entry.metadata().and_then(|m| m.modified()).ok().and_then(|time| time.elapsed().ok());
        if age.is_some_and(|age| age >= max_age) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

fn write_script(folder: &Path, extension: &str, code: &str) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(folder)?;
    clear_old_scripts(folder, SCRIPT_MAX_AGE);
    let path = folder.join(format!("{}.{extension}", Uuid::new_v4()));
    std::fs::write(&path, format!("{code}\n"))?;
    Ok(path)
}

/// Save code as a script and return the command that runs it. If its language isn't
/// installed, the command is still returned, so the terminal is what says so.
#[tauri::command]
pub fn prepare_script(language: String, code: String) -> Result<String, String> {
    let (extension, programs) =
        script_language(&language).ok_or_else(|| format!("Can't run {language} as a script"))?;
    let path = write_script(&std::env::temp_dir().join(SCRIPT_FOLDER), extension, &code).map_err(|e| e.to_string())?;
    let program = programs.iter().find(|program| command_exists(program)).unwrap_or(&programs[0]);
    Ok(format!("{program} \"{}\"", path.display()))
}

#[tauri::command]
pub fn spawn_terminal(id: String, profile: String, app: AppHandle, state: State<'_, TerminalState>) -> Result<(), String> {
    let pty_system = native_pty_system();

    let cmd = if cfg!(target_os = "windows") {
            match profile.as_str() {
                "pwsh" => {
                    if command_exists("pwsh.exe") {
                        CommandBuilder::new("pwsh.exe")
                    } else {
                        CommandBuilder::new("powershell.exe")
                    }
                },
                "cmd" => CommandBuilder::new("cmd.exe"),
                "git-bash" => {
                    let path = "C:\\Program Files\\Git\\bin\\bash.exe";
                    if std::path::Path::new(path).exists() {
                         CommandBuilder::new(path)
                    } else {
                        CommandBuilder::new("powershell.exe")
                    }
                },
                "wsl" => CommandBuilder::new("wsl.exe"),
                custom_path => CommandBuilder::new(custom_path), 
            }
        } else {
            let mut c = CommandBuilder::new("bash");
            c.env("TERM", "xterm-256color");
            c
        };

    let pair = pty_system.openpty(PtySize { rows: 24, cols: 80, pixel_width: 0, pixel_height: 0 })
        .map_err(|e| e.to_string())?;

    let mut reader = pair.master.try_clone_reader().map_err(|e| e.to_string())?;
    
    let writer = pair.master.take_writer().map_err(|e| e.to_string())?;

    let session = TerminalSession {
        pty_master: pair.master,
        writer,
    };

    state.sessions.lock().unwrap().insert(id.clone(), session);

    let _child = pair.slave.spawn_command(cmd).map_err(|e| e.to_string())?;
    
    let thread_id = id.clone();
    std::thread::spawn(move || {
        let mut buffer = [0u8; 1024];
        while let Ok(n) = reader.read(&mut buffer) {
            if n == 0 { break; }
            let data = String::from_utf8_lossy(&buffer[..n]).to_string();
            
            let event_name = format!("terminal-output-{}", thread_id);
            let _ = app.emit(&event_name, data);
        }
    });

    Ok(())
}

#[tauri::command]
pub fn write_to_terminal(id: String, data: String, state: State<'_, TerminalState>) {
    if let Ok(mut sessions) = state.sessions.lock() {
        if let Some(session) = sessions.get_mut(&id) {
            let _ = write!(session.writer, "{}", data);
        }
    }
}

/// Ends a terminal's shell and whatever it's running, such as a server.
#[tauri::command]
pub fn close_terminal(id: String, state: State<'_, TerminalState>) {
    let session = state.sessions.lock().ok().and_then(|mut sessions| sessions.remove(&id));
    // Closing the console can take a moment, and this runs on the UI thread.
    std::thread::spawn(move || drop(session));
}

#[tauri::command]
pub fn resize_terminal(id: String, rows: u16, cols: u16, state: State<'_, TerminalState>) {
    if let Ok(mut sessions) = state.sessions.lock() {
        if let Some(session) = sessions.get_mut(&id) {
            let _ = session.pty_master.resize(PtySize {
                rows,
                cols,
                pixel_width: 0,
                pixel_height: 0,
            });
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    fn empty_folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("dev-toolkit-test-{name}-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    #[test]
    fn only_known_languages_become_scripts() {
        assert_eq!(script_language("python").map(|l| l.0), Some("py"));
        assert_eq!(script_language("lua").map(|l| l.0), Some("lua"));
        assert!(script_language("exe").is_none());
    }

    #[test]
    fn a_script_keeps_its_lines_and_blank_lines() {
        let folder = empty_folder("write");
        let path = write_script(&folder, "py", "def f():\n    return 1\n\nprint(f())").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "def f():\n    return 1\n\nprint(f())\n");
        assert_eq!(path.extension().unwrap(), "py");
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn old_scripts_are_cleared_and_new_ones_kept() {
        let folder = empty_folder("clear");
        let path = write_script(&folder, "py", "1").unwrap();
        clear_old_scripts(&folder, SCRIPT_MAX_AGE);
        assert!(path.exists());
        clear_old_scripts(&folder, Duration::ZERO);
        assert!(!path.exists());
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// Needs Python installed: cargo test --lib real_python -- --ignored
    #[test]
    #[ignore]
    fn real_python_runs_a_multi_line_script_from_powershell() {
        let code = "def f():\n    return 'héllo'\n\nprint(f().upper())".to_string();
        let command = prepare_script("python".into(), code).unwrap();
        let output = std::process::Command::new("powershell.exe")
            .args(["-NoProfile", "-Command", &format!("$env:PYTHONIOENCODING='utf-8'; {command}")])
            .output()
            .unwrap();
        assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "HÉLLO", "{}", String::from_utf8_lossy(&output.stderr));
    }
}
