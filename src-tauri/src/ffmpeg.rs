// Finding FFmpeg, and installing it for people who don't have it.
//
// FFmpeg isn't bundled: the build the app needs (with the x264 encoder) is under the GPL, and
// would add about 120 MB to the installer. Instead, the app downloads it when asked to, from
// the builds ffmpeg.org links to for Windows, and keeps it in a folder of its own. That needs
// no administrator rights, changes nothing else on the computer, and works without a restart.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use log::{error, info};
use serde::Serialize;
use sha2::{Digest, Sha256};
use tauri::{AppHandle, Emitter};

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

/// One exact build, so that what's downloaded can be checked against a known hash. To move to
/// a newer one, change both: GitHub shows the SHA-256 next to each file of a release.
const DOWNLOAD_URL: &str =
    "https://github.com/GyanD/codexffmpeg/releases/download/9.1/ffmpeg-9.1-essentials_build.zip";
const DOWNLOAD_SHA256: &str = "b9bbbb3acece000cbeec994f856649354e52c773807841e78908374b24d658fd";

const EVENT_STATE: &str = "ffmpeg-state";

/// The frontend looks for this text, to offer to install FFmpeg.
const NOT_FOUND: &str = "FFmpeg not found";

/// Matches FfmpegState in src/lib/stores/ffmpegStore.ts
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(tag = "stage", rename_all = "lowercase")]
pub enum FfmpegState {
    Missing { error: Option<String> },
    Downloading { received: u64, total: Option<u64> },
    Unpacking,
    Installed { path: String },
}

/// How far the install has got, while there is one.
static INSTALLING: Mutex<Option<FfmpegState>> = Mutex::new(None);
static CANCELLED: AtomicBool = AtomicBool::new(false);

// ─── Finding it ──────────────────────────────────────────────────────────────

/// Where FFmpeg is. Remembered once it's been found, as looking starts a process. Not finding
/// it isn't remembered, so it can be installed while the app is open.
pub(crate) fn find_ffmpeg() -> Result<String, String> {
    static FOUND: Mutex<Option<String>> = Mutex::new(None);
    let mut found = FOUND.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(path) = found.as_ref() {
        // It could have been uninstalled since. Just "ffmpeg" is one that's on the PATH.
        if path == "ffmpeg" || Path::new(path).exists() {
            return Ok(path.clone());
        }
    }
    *found = locate_ffmpeg();
    found.clone().ok_or_else(|| NOT_FOUND.to_string())
}

fn locate_ffmpeg() -> Option<String> {
    let own = own_folder().map(|folder| folder.join("ffmpeg.exe"));

    // For trying out the setup on a computer that has FFmpeg.
    if cfg!(debug_assertions) && std::env::var_os("DEV_TOOLKIT_IGNORE_FFMPEG").is_some() {
        return own.filter(|path| path.exists()).map(|path| path.to_string_lossy().to_string());
    }

    if runs("ffmpeg") {
        return Some("ffmpeg".to_string());
    }
    let mut places: Vec<PathBuf> = [
        "C:\\ffmpeg\\ffmpeg.exe",
        "C:\\ffmpeg\\bin\\ffmpeg.exe",
        "C:\\Program Files\\ffmpeg\\bin\\ffmpeg.exe",
        "C:\\Program Files (x86)\\ffmpeg\\bin\\ffmpeg.exe",
    ]
    .iter()
    .map(PathBuf::from)
    .collect();
    // winget adds this folder to the PATH, but apps that are already open don't see that.
    places.extend(dirs::data_local_dir().map(|local| local.join("Microsoft\\WinGet\\Links\\ffmpeg.exe")));
    places.extend(own);
    places
        .into_iter()
        .find(|path| path.exists())
        .map(|path| path.to_string_lossy().to_string())
}

fn runs(ffmpeg: &str) -> bool {
    create_ffmpeg_command(ffmpeg)
        .arg("-version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

pub(crate) fn create_ffmpeg_command(ffmpeg_path: &str) -> Command {
    let mut cmd = Command::new(ffmpeg_path);

    #[cfg(target_os = "windows")]
    {
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    cmd
}

/// Where the app keeps the FFmpeg it installs. It's in the folder the uninstaller offers to clear.
fn own_folder() -> Option<PathBuf> {
    dirs::data_local_dir().map(|local| local.join("com.dcarl.dev-toolkit").join("ffmpeg"))
}

// ─── Installing it ───────────────────────────────────────────────────────────

/// Why an install stopped: because it was asked to, or with something to tell the user.
#[derive(Debug, PartialEq)]
enum Stopped {
    Cancelled,
    Failed(String),
}

fn failed(what: &str, e: impl std::fmt::Display) -> Stopped {
    Stopped::Failed(format!("{what} ({e})"))
}

/// Downloads the zip at `url` into `folder`, checks it and takes ffmpeg.exe out of it.
async fn install_from(
    url: &str,
    sha256: &str,
    folder: &Path,
    cancelled: &AtomicBool,
    mut report: impl FnMut(FfmpegState),
) -> Result<PathBuf, Stopped> {
    const NO_SPACE: &str = "FFmpeg couldn't be saved. Check that there's enough free disk space.";

    fs::create_dir_all(folder).map_err(|e| failed(NO_SPACE, e))?;
    let zip_path = folder.join("download.zip.part");
    let exe_part = folder.join("ffmpeg.exe.part");
    let exe = folder.join("ffmpeg.exe");

    let result = async {
        tokio::select! {
            biased;
            _ = until(cancelled) => return Err(Stopped::Cancelled),
            downloaded = download(url, sha256, &zip_path, &mut report) => downloaded?,
        }
        report(FfmpegState::Unpacking);
        let (zip_path, exe_part, exe) = (zip_path.clone(), exe_part.clone(), exe.clone());
        tokio::task::spawn_blocking(move || {
            unpack(&zip_path, &exe_part)?;
            fs::rename(&exe_part, &exe).map_err(|e| failed(NO_SPACE, e))?;
            Ok(exe)
        })
        .await
        .map_err(|e| failed("FFmpeg couldn't be unpacked.", e))?
    }
    .await;

    // Whether it worked or not, only ffmpeg.exe is worth keeping.
    let _ = fs::remove_file(&zip_path);
    let _ = fs::remove_file(&exe_part);
    result
}

/// Checked on its own, so that cancelling works even when nothing is coming in.
async fn until(cancelled: &AtomicBool) {
    while !cancelled.load(Ordering::Relaxed) {
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

async fn download(
    url: &str,
    sha256: &str,
    to: &Path,
    report: &mut impl FnMut(FfmpegState),
) -> Result<(), Stopped> {
    const NO_CONNECTION: &str = "The download didn't work. Check your internet connection and try again.";

    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(20))
        .read_timeout(Duration::from_secs(30))
        // It's a zip already, and the progress needs its real size.
        .no_gzip()
        .no_brotli()
        .no_deflate()
        .no_zstd()
        .build()
        .map_err(|e| failed(NO_CONNECTION, e))?;
    report(FfmpegState::Downloading { received: 0, total: None });
    let mut response = client
        .get(url)
        .send()
        .await
        .and_then(|response| response.error_for_status())
        .map_err(|e| failed(NO_CONNECTION, e.without_url()))?;

    let total = response.content_length();
    let mut file = fs::File::create(to).map_err(|e| failed("The download couldn't be saved.", e))?;
    let mut hash = Sha256::new();
    let mut received = 0u64;
    let mut reported = Instant::now();
    while let Some(chunk) = response.chunk().await.map_err(|e| failed(NO_CONNECTION, e.without_url()))? {
        file.write_all(&chunk)
            .map_err(|e| failed("The download couldn't be saved. Check that there's enough free disk space.", e))?;
        hash.update(&chunk);
        received += chunk.len() as u64;
        if reported.elapsed() > Duration::from_millis(100) {
            reported = Instant::now();
            report(FfmpegState::Downloading { received, total });
        }
    }

    if format!("{:x}", hash.finalize()) != sha256 {
        return Err(Stopped::Failed(
            "The download was damaged or isn't the file it should be, so it wasn't installed. Try again.".to_string(),
        ));
    }
    Ok(())
}

/// Takes ffmpeg.exe, which is in a folder named after the version, out of the zip.
fn unpack(zip_path: &Path, to: &Path) -> Result<(), Stopped> {
    const WHAT: &str = "FFmpeg couldn't be unpacked.";
    let file = fs::File::open(zip_path).map_err(|e| failed(WHAT, e))?;
    let mut archive = zip::ZipArchive::new(file).map_err(|e| failed(WHAT, e))?;
    let name = archive
        .file_names()
        .find(|name| name.ends_with("/bin/ffmpeg.exe"))
        .map(String::from)
        .ok_or_else(|| failed(WHAT, "ffmpeg.exe isn't in the download"))?;
    let mut packed = archive.by_name(&name).map_err(|e| failed(WHAT, e))?;
    let mut exe = fs::File::create(to).map_err(|e| failed(WHAT, e))?;
    std::io::copy(&mut packed, &mut exe).map_err(|e| failed(WHAT, e))?;
    Ok(())
}

// ─── Commands ────────────────────────────────────────────────────────────────

fn installing() -> std::sync::MutexGuard<'static, Option<FfmpegState>> {
    INSTALLING.lock().unwrap_or_else(|e| e.into_inner())
}

/// Whether FFmpeg is there, or how far installing it has got.
#[tauri::command]
pub async fn ffmpeg_status() -> Result<FfmpegState, String> {
    if let Some(state) = installing().clone() {
        return Ok(state);
    }
    tokio::task::spawn_blocking(|| match find_ffmpeg() {
        Ok(path) => FfmpegState::Installed { path },
        Err(_) => FfmpegState::Missing { error: None },
    })
    .await
    .map_err(|e| e.to_string())
}

/// Installs FFmpeg. Every window hears how it's going from the event, including how it ended.
#[tauri::command]
pub async fn ffmpeg_install(app: AppHandle) -> Result<(), String> {
    let folder = own_folder().ok_or("Could not find the folder for app data")?;
    {
        let mut state = installing();
        if state.is_some() {
            return Ok(()); // Another window has already asked.
        }
        CANCELLED.store(false, Ordering::Relaxed);
        *state = Some(FfmpegState::Downloading { received: 0, total: None });
    }
    info!("ffmpeg: installing from {DOWNLOAD_URL}");

    let result = install_from(DOWNLOAD_URL, DOWNLOAD_SHA256, &folder, &CANCELLED, |state| {
        *installing() = Some(state.clone());
        let _ = app.emit(EVENT_STATE, state);
    })
    .await;

    let state = match result {
        Ok(exe) => {
            let path = exe.to_string_lossy().to_string();
            let check = path.clone();
            if tokio::task::spawn_blocking(move || runs(&check)).await.unwrap_or(false) {
                info!("ffmpeg: installed at {path}");
                FfmpegState::Installed { path }
            } else {
                // Left there, it would be found and used.
                let _ = fs::remove_file(&exe);
                error!("ffmpeg: installed, but it doesn't run");
                FfmpegState::Missing {
                    error: Some("FFmpeg was downloaded, but Windows wouldn't run it. Antivirus software may be blocking it.".to_string()),
                }
            }
        }
        Err(Stopped::Cancelled) => FfmpegState::Missing { error: None },
        Err(Stopped::Failed(message)) => {
            error!("ffmpeg: {message}");
            FfmpegState::Missing { error: Some(message) }
        }
    };
    *installing() = None;
    let _ = app.emit(EVENT_STATE, state);
    Ok(())
}

#[tauri::command]
pub fn ffmpeg_cancel_install() {
    CANCELLED.store(true, Ordering::Relaxed);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    fn test_folder() -> PathBuf {
        std::env::temp_dir().join(format!("dev-toolkit-ffmpeg-test-{}", uuid::Uuid::new_v4()))
    }

    fn zip_with(name: &str, content: &[u8]) -> Vec<u8> {
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default();
        zip.start_file("ffmpeg-9.1/README.txt", options).unwrap();
        zip.write_all(b"read me").unwrap();
        zip.start_file(name, options).unwrap();
        zip.write_all(content).unwrap();
        zip.finish().unwrap().into_inner()
    }

    /// Answers one request with `body`, and returns the address to ask.
    fn serve(status: &'static str, body: Vec<u8>) -> String {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/ffmpeg.zip", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let _ = stream.read(&mut [0; 4096]);
            let _ = write!(stream, "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
            let _ = stream.write_all(&body);
        });
        url
    }

    fn install(url: &str, sha256: &str, folder: &Path, cancelled: bool) -> (Result<PathBuf, Stopped>, Vec<FfmpegState>) {
        let mut states = Vec::new();
        let cancelled = AtomicBool::new(cancelled);
        let result = tauri::async_runtime::block_on(install_from(url, sha256, folder, &cancelled, |s| states.push(s)));
        (result, states)
    }

    fn files_in(folder: &Path) -> Vec<String> {
        fs::read_dir(folder).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().to_string()).collect()
    }

    #[test]
    fn only_ffmpeg_is_kept_from_the_download() {
        let folder = test_folder();
        let zip = zip_with("ffmpeg-9.1/bin/ffmpeg.exe", b"the program");
        let hash = format!("{:x}", Sha256::digest(&zip));
        let (result, states) = install(&serve("200 OK", zip), &hash, &folder, false);
        assert_eq!(fs::read(result.unwrap()).unwrap(), b"the program");
        assert_eq!(files_in(&folder), ["ffmpeg.exe"]);
        assert_eq!(states.last(), Some(&FfmpegState::Unpacking));
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn nothing_is_installed_when_it_goes_wrong() {
        let good = zip_with("ffmpeg-9.1/bin/ffmpeg.exe", b"the program");
        let hash = format!("{:x}", Sha256::digest(&good));
        let other = zip_with("ffmpeg-9.1/bin/other.exe", b"something else");
        let other_hash = format!("{:x}", Sha256::digest(&other));

        for (url, hash, cancelled) in [
            (serve("200 OK", other.clone()), &hash, false), // not the file it should be
            (serve("200 OK", other), &other_hash, false),   // no ffmpeg.exe in it
            (serve("404 Not Found", good.clone()), &hash, false),
            (serve("200 OK", good), &hash, true),
            ("http://127.0.0.1:1/ffmpeg.zip".to_string(), &hash, false), // no connection
        ] {
            let folder = test_folder();
            let (result, _) = install(&url, hash, &folder, cancelled);
            let stopped = result.unwrap_err();
            assert_eq!(stopped == Stopped::Cancelled, cancelled, "{stopped:?}");
            assert!(files_in(&folder).is_empty());
            fs::remove_dir_all(&folder).unwrap();
        }
    }

    /// Downloads about 120 MB, so it only runs when asked for:
    /// cargo test the_real_download -- --ignored
    #[test]
    #[ignore]
    fn the_real_download_works() {
        let folder = test_folder();
        let (result, states) = install(DOWNLOAD_URL, DOWNLOAD_SHA256, &folder, false);
        assert!(runs(&result.unwrap().to_string_lossy()));
        assert!(states.iter().any(|s| matches!(s, FfmpegState::Downloading { total: Some(_), .. })));
        fs::remove_dir_all(&folder).unwrap();
    }
}
