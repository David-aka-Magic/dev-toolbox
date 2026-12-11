//! "Open With" in the file manager. For a file, the apps that Windows has for its type. For
//! a folder, which Windows has no such list for, the code editors on this computer.

use serde::Serialize;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[derive(Serialize)]
pub struct App {
    name: &'static str,
    path: String,
    /// As a data URL.
    icon: Option<String>,
    /// Whether it can open a whole folder, and not only files.
    folders: bool,
}

/// An app that Windows can open a type of file with.
#[derive(Serialize)]
pub struct FileApp {
    /// What Windows tells them apart by: where the program is, or the id of a Store app.
    id: String,
    name: String,
    icon: Option<String>,
    /// Whether it's the one that files of this type open in.
    is_default: bool,
}

/// Editors and where they get installed, with `*` for a folder whose name differs (by version,
/// say). Looked for in the folders that apps are put in, for one user or for everyone.
const EDITORS: &[(&str, bool, &[&str])] = &[
    ("VS Code", true, &[r"Microsoft VS Code\Code.exe"]),
    ("VS Code Insiders", true, &[r"Microsoft VS Code Insiders\Code - Insiders.exe"]),
    ("VSCodium", true, &[r"VSCodium\VSCodium.exe"]),
    ("Zed", true, &[r"Zed\Zed.exe"]),
    ("Cursor", true, &[r"cursor\Cursor.exe"]),
    ("Windsurf", true, &[r"Windsurf\Windsurf.exe"]),
    ("Sublime Text", true, &[r"Sublime Text\sublime_text.exe"]),
    ("Visual Studio", true, &[r"Microsoft Visual Studio\*\*\Common7\IDE\devenv.exe"]),
    ("IntelliJ IDEA", true, &[r"*\bin\idea64.exe", r"JetBrains\*\bin\idea64.exe"]),
    ("PyCharm", true, &[r"*\bin\pycharm64.exe", r"JetBrains\*\bin\pycharm64.exe"]),
    ("WebStorm", true, &[r"*\bin\webstorm64.exe", r"JetBrains\*\bin\webstorm64.exe"]),
    ("RustRover", true, &[r"*\bin\rustrover64.exe", r"JetBrains\*\bin\rustrover64.exe"]),
    ("Rider", true, &[r"*\bin\rider64.exe", r"JetBrains\*\bin\rider64.exe"]),
    ("CLion", true, &[r"*\bin\clion64.exe", r"JetBrains\*\bin\clion64.exe"]),
    ("GoLand", true, &[r"*\bin\goland64.exe", r"JetBrains\*\bin\goland64.exe"]),
    ("PhpStorm", true, &[r"*\bin\phpstorm64.exe", r"JetBrains\*\bin\phpstorm64.exe"]),
    ("Android Studio", true, &[r"Android\Android Studio\bin\studio64.exe"]),
    // Given a folder, it opens every file in it.
    ("Notepad++", false, &[r"Notepad++\notepad++.exe"]),
];

/// The files at a path in which a part can be `*`.
fn matching(root: &Path, pattern: &str) -> Vec<PathBuf> {
    let mut found = vec![root.to_path_buf()];
    for part in pattern.split('\\') {
        found = found
            .into_iter()
            .flat_map(|folder| match part {
                "*" => std::fs::read_dir(folder).into_iter().flatten().flatten().map(|entry| entry.path()).collect(),
                name => vec![folder.join(name)],
            })
            .collect();
    }
    found.retain(|path| path.is_file());
    found
}

fn find_editors(roots: &[PathBuf]) -> Vec<App> {
    EDITORS
        .iter()
        .filter_map(|(name, folders, patterns)| {
            // The newest, when there are several versions.
            let path = roots
                .iter()
                .flat_map(|root| patterns.iter().flat_map(move |pattern| matching(root, pattern)))
                .max_by_key(|path| path.metadata().and_then(|meta| meta.modified()).ok())?;
            Some(App { name, path: path.to_string_lossy().into_owned(), icon: None, folders: *folders })
        })
        .collect()
}

#[tauri::command]
pub async fn find_editor_apps() -> Result<Vec<App>, String> {
    shell::run(|| {
        let mut roots: Vec<PathBuf> = ["ProgramFiles", "ProgramFiles(x86)"].iter().filter_map(std::env::var_os).map(PathBuf::from).collect();
        roots.extend(dirs::data_local_dir().map(|folder| folder.join("Programs")));
        let mut apps = find_editors(&roots);
        for app in &mut apps {
            app.icon = shell::icon(&app.path);
        }
        Ok(apps)
    })
    .await
}

/// The icon of a program that was added by hand.
#[tauri::command]
pub async fn app_icon(path: String) -> Result<Option<String>, String> {
    shell::run(move || Ok(shell::icon(&path))).await
}

/// The apps for a file's type, the default one first. With `all`, every app that says it can open files.
#[tauri::command]
pub async fn find_file_apps(path: String, all: bool) -> Result<Vec<FileApp>, String> {
    shell::run(move || shell::apps_for(&path, all)).await
}

#[tauri::command]
pub async fn open_with_file_app(id: String, path: String) -> Result<(), String> {
    if !Path::new(&path).is_file() {
        return Err(format!("Couldn't find {path}"));
    }
    shell::run(move || shell::open(&id, &path)).await
}

#[tauri::command]
pub fn open_with_app(app: String, path: String) -> Result<(), String> {
    let app = Path::new(&app);
    if !app.is_file() {
        return Err(format!("{} isn't there anymore.", app.display()));
    }
    if !Path::new(&path).exists() {
        return Err(format!("Couldn't find {path}"));
    }
    let mut command = Command::new(app);
    command.arg(&path).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    // Left by VS Code when Dev Toolkit was started from its terminal. VS Code wouldn't open with it.
    command.env_remove("ELECTRON_RUN_AS_NODE");
    // An app's own folder, as the folder that a program is started in can't be deleted while it runs.
    if let Some(folder) = app.parent() {
        command.current_dir(folder);
    }
    command.spawn().map(|_| ()).map_err(|e| e.to_string())
}

/// Asking Windows.
#[cfg(target_os = "windows")]
mod shell {
    use super::FileApp;
    use base64::{engine::general_purpose::STANDARD, Engine as _};
    use std::collections::HashMap;
    use std::sync::{LazyLock, Mutex};
    use windows::core::{HSTRING, PCWSTR, PWSTR};
    use windows::Win32::Foundation::SIZE;
    use windows::Win32::Graphics::Gdi::{DeleteObject, GetDC, GetDIBits, ReleaseDC, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS};
    use windows::Win32::System::Com::{CoInitializeEx, CoTaskMemFree, CoUninitialize, IDataObject, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE};
    use windows::Win32::UI::Shell::*;

    /// The icons' width and height. Shown at half of it at most, so they stay sharp on any screen.
    const ICON: i32 = 64;

    /// On a thread of its own, as these parts of Windows want one that's set up for them.
    pub async fn run<T: Send + 'static>(work: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
        let (done, result) = tokio::sync::oneshot::channel();
        std::thread::spawn(move || unsafe {
            let ready = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
            let _ = done.send(work());
            if ready.is_ok() {
                CoUninitialize();
            }
        });
        result.await.map_err(|_| "Windows didn't answer.".to_string())?
    }

    /// The text that Windows made for us, which is then ours to free.
    unsafe fn take(text: PWSTR) -> String {
        let taken = text.to_string().unwrap_or_default();
        CoTaskMemFree(Some(text.0 as _));
        taken
    }

    /// The ending of a file's name, with its dot.
    fn ending(path: &str) -> Option<HSTRING> {
        let ending = std::path::Path::new(path).extension()?;
        Some(HSTRING::from(format!(".{}", ending.to_string_lossy())))
    }

    /// The apps for a type of file, with their ids and names.
    fn handlers(ending: &HSTRING, all: bool) -> Result<Vec<(String, String, IAssocHandler)>, String> {
        let filter = if all { ASSOC_FILTER_NONE } else { ASSOC_FILTER_RECOMMENDED };
        let mut found = Vec::new();
        unsafe {
            let list = SHAssocEnumHandlers(ending, filter).map_err(|e| e.to_string())?;
            loop {
                let mut next = [None];
                let mut count = 0;
                if list.Next(&mut next, Some(&mut count)).is_err() || count == 0 {
                    break;
                }
                let Some(handler) = next[0].take() else { break };
                if let (Ok(id), Ok(name)) = (handler.GetName(), handler.GetUIName()) {
                    found.push((take(id), take(name), handler));
                }
            }
        }
        Ok(found)
    }

    /// Something about the app that a type of file opens in, when it has one.
    fn about_default(ending: &HSTRING, what: ASSOCSTR) -> Option<String> {
        let mut text = [0u16; 1024];
        let mut length = text.len() as u32;
        // Without the "Pick an app" that Windows gives for a type it doesn't know.
        let result = unsafe { AssocQueryStringW(ASSOCF_INIT_IGNOREUNKNOWN, what, ending, PCWSTR::null(), Some(PWSTR(text.as_mut_ptr())), &mut length) };
        result.is_ok().then(|| String::from_utf16_lossy(&text[..(length as usize).saturating_sub(1)])).filter(|text| !text.is_empty())
    }

    pub fn apps_for(path: &str, all: bool) -> Result<Vec<FileApp>, String> {
        let Some(ending) = ending(path) else { return Ok(Vec::new()) };
        let default = about_default(&ending, ASSOCSTR_FRIENDLYAPPNAME);
        let program = about_default(&ending, ASSOCSTR_APPID).or_else(|| about_default(&ending, ASSOCSTR_EXECUTABLE));
        let mut apps: Vec<FileApp> = Vec::new();
        for (id, name, handler) in handlers(&ending, all)? {
            if name.is_empty() || apps.iter().any(|app| app.id == id && app.name == name) {
                continue;
            }
            let is_default = program.as_ref().is_some_and(|program| program.eq_ignore_ascii_case(&id)) || default.as_ref() == Some(&name);
            let icon = store_icon(&handler).or_else(|| icon(&id));
            apps.push(FileApp { icon, is_default: is_default && !apps.iter().any(|app| app.is_default), id, name });
        }
        if let (false, Some(name)) = (apps.iter().any(|app| app.is_default), default) {
            let id = program.unwrap_or_default();
            apps.push(FileApp { icon: icon(&id), is_default: true, id, name });
        }
        apps.sort_by_key(|app| !app.is_default);
        Ok(apps)
    }

    pub fn open(id: &str, path: &str) -> Result<(), String> {
        let ending = ending(path).ok_or("Windows has no apps for a file without an ending.")?;
        let (_, _, handler) = handlers(&ending, true)?.into_iter().find(|(other, _, _)| other == id).ok_or("It isn't there anymore.")?;
        unsafe {
            let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(path), None).map_err(|e| e.to_string())?;
            let data: IDataObject = item.BindToHandler(None, &BHID_DataObject).map_err(|e| e.to_string())?;
            handler.Invoke(&data).map_err(|e| e.message())
        }
    }

    /// The picture that a Store app has for its icon, as a data URL.
    fn store_icon(handler: &IAssocHandler) -> Option<String> {
        let mut text = [0u16; 1024];
        unsafe {
            let (mut place, mut index) = (PWSTR::null(), 0);
            handler.GetIconLocation(&mut place, &mut index).ok()?;
            let place = take(place);
            // Not where it is, but how to look up the one for this screen and theme.
            if !place.starts_with('@') {
                return None;
            }
            SHLoadIndirectString(&HSTRING::from(place), &mut text, None).ok()?;
        }
        let length = text.iter().position(|letter| *letter == 0)?;
        let picture = std::fs::read(String::from_utf16_lossy(&text[..length])).ok()?;
        picture.starts_with(b"\x89PNG").then(|| format!("data:image/png;base64,{}", STANDARD.encode(picture)))
    }

    /// An app's icon as a data URL, from where its program is or its id when it's a Store app.
    pub fn icon(app: &str) -> Option<String> {
        static KNOWN: LazyLock<Mutex<HashMap<String, Option<String>>>> = LazyLock::new(Default::default);
        if let Some(known) = KNOWN.lock().unwrap().get(app) {
            return known.clone();
        }
        let found = draw(app).map(|png| format!("data:image/png;base64,{}", STANDARD.encode(png)));
        KNOWN.lock().unwrap().insert(app.to_string(), found.clone());
        found
    }

    fn draw(app: &str) -> Option<Vec<u8>> {
        let place = if std::path::Path::new(app).is_absolute() { app.to_string() } else { format!("shell:AppsFolder\\{app}") };
        let mut pixels = vec![0u8; (ICON * ICON * 4) as usize];
        unsafe {
            let images: IShellItemImageFactory = SHCreateItemFromParsingName(&HSTRING::from(place), None).ok()?;
            let bitmap = images.GetImage(SIZE { cx: ICON, cy: ICON }, SIIGBF_ICONONLY).ok()?;
            let mut info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: ICON,
                    // From the top down.
                    biHeight: -ICON,
                    biPlanes: 1,
                    biBitCount: 32,
                    ..Default::default()
                },
                ..Default::default()
            };
            let screen = GetDC(None);
            let rows = GetDIBits(screen, bitmap, 0, ICON as u32, Some(pixels.as_mut_ptr() as _), &mut info, DIB_RGB_COLORS);
            ReleaseDC(None, screen);
            let _ = DeleteObject(bitmap.into());
            if rows != ICON {
                return None;
            }
        }
        // Windows has blue first, and colors already darkened by how see-through they are.
        for pixel in pixels.chunks_exact_mut(4) {
            pixel.swap(0, 2);
            let alpha = pixel[3] as u32;
            if alpha > 0 {
                for color in &mut pixel[..3] {
                    *color = (*color as u32 * 255 / alpha).min(255) as u8;
                }
            }
        }
        let mut file = Vec::new();
        let mut encoder = png::Encoder::new(&mut file, ICON as u32, ICON as u32);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.write_header().ok()?.write_image_data(&pixels).ok()?;
        Some(file)
    }
}

#[cfg(not(target_os = "windows"))]
mod shell {
    use super::FileApp;

    pub async fn run<T: Send + 'static>(work: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
        tokio::task::spawn_blocking(work).await.map_err(|e| e.to_string())?
    }
    pub fn icon(_app: &str) -> Option<String> {
        None
    }
    pub fn apps_for(_path: &str, _all: bool) -> Result<Vec<FileApp>, String> {
        Ok(Vec::new())
    }
    pub fn open(_id: &str, _path: &str) -> Result<(), String> {
        Err("Only on Windows.".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editors_are_found_where_they_get_installed() {
        let root = std::env::temp_dir().join(format!("dev-toolkit-test-editors-{}", std::process::id()));
        for file in [r"Zed\Zed.exe", r"WebStorm 2025\bin\webstorm64.exe", r"Microsoft Visual Studio\2022\Community\Common7\IDE\devenv.exe", r"Notepad++\notepad++.exe", r"Other\other.exe"] {
            let path = root.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "").unwrap();
        }
        // Only the folder is left of one that was uninstalled.
        std::fs::create_dir_all(root.join("cursor")).unwrap();
        let found: Vec<_> = find_editors(&[root.clone(), root.join("missing")]).into_iter().map(|app| (app.name, app.folders)).collect();
        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!(found, [("Zed", true), ("Visual Studio", true), ("WebStorm", true), ("Notepad++", false)]);
    }

    /// Ignored, as it needs Windows' script host, which can be turned off.
    #[test]
    #[ignore]
    fn an_app_gets_the_whole_path() {
        let folder = std::env::temp_dir().join(format!("dev-toolkit test open with {}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let script = folder.join("a script.js");
        let result = folder.join("ran.txt");
        std::fs::write(&script, "new ActiveXObject('Scripting.FileSystemObject').CreateTextFile(WScript.ScriptFullName.replace('a script.js', 'ran.txt')).Close()").unwrap();
        let app = r"C:\Windows\System32\wscript.exe".to_string();
        open_with_app(app, script.to_string_lossy().into_owned()).unwrap();
        let ran = (0..50).any(|_| {
            std::thread::sleep(std::time::Duration::from_millis(100));
            result.exists()
        });
        let _ = std::fs::remove_dir_all(&folder);
        assert!(ran);
        assert!(open_with_app(r"C:\missing.exe".into(), r"C:\".into()).is_err());
    }

    /// Ignored, as it tells Windows about a type of file for a moment, and needs its script host.
    #[test]
    #[ignore]
    fn windows_opens_a_file_in_the_app_asked_for() {
        let folder = std::env::temp_dir().join(format!("dev-toolkit test windows app {}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let script = folder.join("app.js");
        let file = folder.join("my file.dtktest");
        let result = folder.join("my file.dtktest.opened");
        std::fs::write(&script, "new ActiveXObject('Scripting.FileSystemObject').CreateTextFile(WScript.Arguments(0) + '.opened').Close()").unwrap();
        std::fs::write(&file, "").unwrap();
        let reg = |args: &[&str]| assert!(Command::new("reg").args(args).stdout(Stdio::null()).status().unwrap().success());
        let command = format!("\"C:\\Windows\\System32\\wscript.exe\" \"{}\" \"%1\"", script.display());
        reg(&["add", r"HKCU\Software\Classes\.dtktest\OpenWithProgids", "/v", "DevToolkitTest", "/f"]);
        reg(&["add", r"HKCU\Software\Classes\DevToolkitTest\shell\open\command", "/ve", "/d", &command, "/f"]);

        let path = file.to_string_lossy().into_owned();
        let apps = tauri::async_runtime::block_on(find_file_apps(path.clone(), false)).unwrap();
        let app = apps.iter().find(|app| app.id.to_lowercase().ends_with("wscript.exe")).map(|app| app.id.clone());
        let opened = app.map(|id| tauri::async_runtime::block_on(open_with_file_app(id, path.clone())));
        let ran = (0..50).any(|_| {
            std::thread::sleep(std::time::Duration::from_millis(100));
            result.exists()
        });

        reg(&["delete", r"HKCU\Software\Classes\.dtktest", "/f"]);
        reg(&["delete", r"HKCU\Software\Classes\DevToolkitTest", "/f"]);
        let _ = std::fs::remove_dir_all(&folder);
        assert_eq!(opened, Some(Ok(())));
        assert!(ran);
        assert!(tauri::async_runtime::block_on(open_with_file_app("missing".into(), path)).is_err());
    }

    /// For looking at what's found on this computer: cargo test --lib apps_here -- --ignored --nocapture
    /// With the icons in a page, when ICON_PAGE says where to put it.
    #[test]
    #[ignore]
    fn apps_here() {
        let mut page = String::from("<body style='background:#222;color:#eee;font:14px sans-serif'>");
        let mut show = |name: &str, id: &str, icon: &Option<String>| {
            println!("  {name}: {id}{}", if icon.is_some() { "" } else { " (no icon)" });
            page += &format!("<div><img width=26 src='{}'> {name}</div>", icon.as_deref().unwrap_or_default());
        };
        for app in tauri::async_runtime::block_on(find_editor_apps()).unwrap() {
            show(app.name, &app.path, &app.icon);
        }
        for (file, all) in [("a.jpg", false), ("a.txt", false), ("a.pdf", false), ("a.mp3", false), ("a.html", false), ("a.zip", false), ("a.qqqzz", false), ("a", false), ("a.jpg", true)] {
            let start = std::time::Instant::now();
            let apps = tauri::async_runtime::block_on(find_file_apps(format!(r"C:\{file}"), all)).unwrap();
            println!("{file} (all: {all}) in {:?}", start.elapsed());
            for app in apps {
                show(&format!("{file} {}{}", app.name, if app.is_default { " [default]" } else { "" }), &app.id, &app.icon);
            }
        }
        if let Some(path) = std::env::var_os("ICON_PAGE") {
            std::fs::write(path, page).unwrap();
        }
    }
}
