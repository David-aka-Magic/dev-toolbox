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

/// Whether a program is in one of the PATH's folders. Looked up here because asking
/// `where` starts a process, which held up every new PowerShell terminal.
fn command_exists(cmd: &str) -> bool {
    let Some(folders) = std::env::var_os("PATH") else { return false };
    let names = if cfg!(target_os = "windows") && Path::new(cmd).extension().is_none() {
        let endings = std::env::var("PATHEXT").unwrap_or_else(|_| ".EXE;.CMD;.BAT".into());
        endings.split(';').filter(|ending| !ending.is_empty()).map(|ending| format!("{cmd}{ending}")).collect()
    } else {
        vec![cmd.to_string()]
    };
    std::env::split_paths(&folders).any(|folder| {
        // Not exists(), which can't follow the links that Store apps put in the PATH.
        names.iter().any(|name| folder.join(name).symlink_metadata().is_ok_and(|found| !found.is_dir()))
    })
}

/// Takes the whole characters off the front of what's been read, leaving any that the end
/// of a read has cut in half to be finished by the next one.
fn take_text(bytes: &mut Vec<u8>) -> String {
    let half = (1..=bytes.len().min(3)).find(|back| {
        std::str::from_utf8(&bytes[bytes.len() - back..]).is_err_and(|e| e.valid_up_to() == 0 && e.error_len().is_none())
    });
    let rest = bytes.split_off(bytes.len() - half.unwrap_or(0));
    String::from_utf8_lossy(&std::mem::replace(bytes, rest)).into_owned()
}

// ─── Running code from a note ─────────────────────────────────────────────────
// Lines typed at a prompt run one at a time, and Python's own prompt treats a blank line
// as the end of a block, so a script has to go in a file for it to run as written.

const SCRIPT_FOLDER: &str = "dev-toolkit-scripts";
/// Long enough that nothing still running loses its file.
const SCRIPT_MAX_AGE: Duration = Duration::from_secs(24 * 60 * 60);

/// How to run a script with a program, when it isn't just `program file`.
fn run_command(program: &str, path: &Path) -> String {
    let file = format!("\"{}\"", path.display());
    match program {
        "deno" => format!("deno run {file}"),
        _ => format!("{program} {file}"),
    }
}

/// The file extension for a language, and its programs in the order to try them. The
/// Python launcher comes first because Windows has a `python` that only offers to
/// install Python from the store.
fn script_language(language: &str) -> Option<(&'static str, &'static [&'static str])> {
    match language {
        "python" | "py" | "python3" => Some(("py", &["py", "python", "python3"])),
        "lua" => Some(("lua", &["lua", "lua54", "lua5.4", "luajit"])),
        "javascript" | "js" | "node" => Some(("js", &["node", "bun", "deno"])),
        // Bun and tsx run TypeScript as it is; Node does from version 23.6 on.
        "typescript" | "ts" => Some(("ts", &["bun", "tsx", "node"])),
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
    Ok(run_command(program, &path))
}

/// The shell for a profile, started in a folder if there is one, or else the home folder.
fn shell_command(profile: &str, folder: Option<&str>) -> Result<CommandBuilder, String> {
    let mut cmd = if cfg!(target_os = "windows") {
            match profile {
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

    if let Some(folder) = folder {
        // It would quietly start in the home folder instead.
        if !Path::new(folder).is_dir() {
            return Err(format!("The folder {folder} can't be found"));
        }
        cmd.cwd(folder);
    }
    Ok(cmd)
}

#[tauri::command]
pub async fn spawn_terminal(
    id: String,
    profile: String,
    folder: Option<String>,
    app: AppHandle,
    state: State<'_, TerminalState>,
) -> Result<(), String> {
    let sessions = state.sessions.clone();
    // Starting a console and its shell takes a moment, so it's kept off the UI thread.
    tauri::async_runtime::spawn_blocking(move || start_shell(id, &profile, folder.as_deref(), app, &sessions))
        .await
        .map_err(|e| e.to_string())?
}

fn start_shell(
    id: String,
    profile: &str,
    folder: Option<&str>,
    app: AppHandle,
    sessions: &Mutex<HashMap<String, TerminalSession>>,
) -> Result<(), String> {
    let pty_system = native_pty_system();
    let cmd = shell_command(profile, folder)?;

    let pair = pty_system.openpty(PtySize { rows: 24, cols: 80, pixel_width: 0, pixel_height: 0 })
        .map_err(|e| e.to_string())?;

    let mut reader = pair.master.try_clone_reader().map_err(|e| e.to_string())?;
    
    let writer = pair.master.take_writer().map_err(|e| e.to_string())?;

    let session = TerminalSession {
        pty_master: pair.master,
        writer,
    };

    let _child = pair.slave.spawn_command(cmd).map_err(|e| e.to_string())?;
    sessions.lock().unwrap().insert(id.clone(), session);
    
    std::thread::spawn(move || {
        let event_name = format!("terminal-output-{id}");
        let mut buffer = vec![0u8; 64 * 1024];
        let mut unsent = Vec::new();
        while let Ok(n @ 1..) = reader.read(&mut buffer) {
            unsent.extend_from_slice(&buffer[..n]);
            let text = take_text(&mut unsent);
            if !text.is_empty() {
                let _ = app.emit(&event_name, text);
            }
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
    fn characters_cut_in_half_wait_for_the_rest() {
        let text = "aé€😀z";
        for at in 0..=text.len() {
            let mut bytes = text.as_bytes()[..at].to_vec();
            let first = take_text(&mut bytes);
            assert!(!first.contains('\u{FFFD}'), "{first}");
            bytes.extend_from_slice(&text.as_bytes()[at..]);
            assert_eq!(first + &take_text(&mut bytes), text);
            assert!(bytes.is_empty());
        }
        // Bytes that aren't text at all are still shown, and don't hold anything up.
        let mut bytes = vec![b'a', 0xFF, b'b'];
        assert_eq!(take_text(&mut bytes), "a\u{FFFD}b");
        assert!(bytes.is_empty());
    }

    #[test]
    fn programs_are_found_in_the_path() {
        assert!(command_exists("cmd.exe"));
        assert!(command_exists("cmd"));
        assert!(!command_exists("surely-not-a-program"));
    }

    #[test]
    fn only_known_languages_become_scripts() {
        assert_eq!(script_language("python").map(|l| l.0), Some("py"));
        assert_eq!(script_language("lua").map(|l| l.0), Some("lua"));
        assert_eq!(script_language("javascript").map(|l| l.0), Some("js"));
        assert_eq!(script_language("typescript").map(|l| l.0), Some("ts"));
        assert!(script_language("exe").is_none());
    }

    #[test]
    fn deno_is_told_to_run_the_script() {
        let path = Path::new("C:\\temp\\a b.js");
        assert_eq!(run_command("node", path), "node \"C:\\temp\\a b.js\"");
        assert_eq!(run_command("deno", path), "deno run \"C:\\temp\\a b.js\"");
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

    #[test]
    fn a_terminal_is_not_started_in_a_missing_folder() {
        let folder = empty_folder("missing");
        assert!(shell_command("cmd", folder.to_str()).is_ok());
        std::fs::remove_dir(&folder).unwrap();
        assert!(shell_command("cmd", folder.to_str()).is_err());
    }

    /// Starts real shells: cargo test --lib shells_start -- --ignored
    #[test]
    #[ignore]
    fn shells_start_in_the_folder_asked_for() {
        for profile in ["pwsh", "cmd", "git-bash"] {
            let folder = empty_folder("it's a & b é");
            let pair = native_pty_system()
                .openpty(PtySize { rows: 24, cols: 80, pixel_width: 0, pixel_height: 0 })
                .unwrap();
            let mut reader = pair.master.try_clone_reader().unwrap();
            let mut writer = pair.master.take_writer().unwrap();
            let mut shell = pair.slave.spawn_command(shell_command(profile, folder.to_str()).unwrap()).unwrap();
            let shown = Arc::new(Mutex::new(String::new()));
            let shows = shown.clone();
            std::thread::spawn(move || {
                let mut buffer = [0u8; 1024];
                while let Ok(n @ 1..) = reader.read(&mut buffer) {
                    shows.lock().unwrap().push_str(&String::from_utf8_lossy(&buffer[..n]));
                }
            });
            std::thread::sleep(Duration::from_secs(4));
            write!(writer, "echo hi > here.txt\r").unwrap();
            let made = (0..50).any(|_| {
                std::thread::sleep(Duration::from_millis(100));
                folder.join("here.txt").exists()
            });
            let _ = shell.kill();
            let _ = shell.wait();
            assert!(made, "{profile}: {}", shown.lock().unwrap());
            std::thread::sleep(Duration::from_millis(300));
            std::fs::remove_dir_all(folder).unwrap();
        }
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
