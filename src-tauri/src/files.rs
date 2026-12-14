use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;
use serde::Serialize;
use tauri::command;
use base64::{Engine as _, engine::general_purpose};
use std::sync::{Arc, Mutex, OnceLock};
use tokio::sync::Semaphore;
use crate::ffmpeg::{create_ffmpeg_command, find_ffmpeg};
use crate::file_settings::{get_cache_dir, get_preview_cache_dir};

#[derive(Serialize, Debug, Clone)]
pub struct FileEntry {
    name: String,
    path: String,
    is_dir: bool,
    size: Option<u64>,
    modified: Option<u64>,
    hidden: bool,
}

#[derive(Serialize, Debug, Clone)]
pub struct DriveInfo {
    letter: String,
    path: String,
    label: Option<String>,
    drive_type: String,
}

/// Default for the "skip folder size if more than N files" setting.
const MAX_FILES_FOR_SIZE_CALC: usize = 1000;

/// Total size of a folder, or None if it holds more than `max_files` entries
/// (so huge folders don't freeze the file manager) or can't be opened at all
/// (e.g. "Application Data" or "System Volume Information"). Unreadable
/// subfolders are skipped, as Explorer does. Symlinks and junctions are not
/// followed, so linked folders aren't counted twice and can't loop.
fn calculate_dir_size(path: &Path, max_files: usize) -> Option<u64> {
    let mut total_size: u64 = 0;
    let mut file_count: usize = 0;

    fn calc_recursive(path: &Path, total_size: &mut u64, file_count: &mut usize, max_files: usize) -> bool {
        let Ok(entries) = fs::read_dir(path) else {
            return true; // no access: skip this subfolder
        };
        for entry in entries.flatten() {
            *file_count += 1;
            if *file_count > max_files {
                return false;
            }
            // file_type() comes from the directory listing (no extra disk call) and,
            // unlike Path::is_dir(), doesn't follow links.
            let Ok(file_type) = entry.file_type() else { continue };
            if file_type.is_symlink() {
                continue;
            }
            if file_type.is_dir() {
                if !calc_recursive(&entry.path(), total_size, file_count, max_files) {
                    return false;
                }
            } else if let Ok(metadata) = entry.metadata() {
                *total_size += metadata.len();
            }
        }
        true
    }

    // A folder we can't open isn't empty; report it as unknown rather than 0 B.
    if fs::read_dir(path).is_err() {
        return None;
    }

    if calc_recursive(path, &mut total_size, &mut file_count, max_files) {
        Some(total_size)
    } else {
        None
    }
}

fn get_unique_path(path: PathBuf) -> PathBuf {
    if !path.exists() {
        return path;
    }

    let file_stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
    let extension = path.extension().and_then(|s| s.to_str()).map(|e| format!(".{}", e)).unwrap_or_default();
    let parent = path.parent().unwrap_or(Path::new("."));

    let mut i = 1;
    loop {
        let new_name = format!("{} ({}){}", file_stem, i, extension);
        let new_path = parent.join(new_name);
        if !new_path.exists() {
            return new_path;
        }
        i += 1;
    }
}

#[command]
pub async fn get_available_drives() -> Result<Vec<DriveInfo>, String> {
    tokio::task::spawn_blocking(|| {
        let mut drives = Vec::new();
        
        #[cfg(target_os = "windows")]
        {
            for letter in b'A'..=b'Z' {
                let drive_letter = (letter as char).to_string();
                let drive_path = format!("{}:\\", drive_letter);
                
                if Path::new(&drive_path).exists() {
                    let label = get_drive_label(&drive_path);
                    let drive_type = get_drive_type(&drive_path);
                    
                    drives.push(DriveInfo {
                        letter: drive_letter,
                        path: drive_path,
                        label,
                        drive_type,
                    });
                }
            }
        }
        
        #[cfg(not(target_os = "windows"))]
        {
            drives.push(DriveInfo {
                letter: "/".to_string(),
                path: "/".to_string(),
                label: Some("Root".to_string()),
                drive_type: "fixed".to_string(),
            });
        }
        
        Ok(drives)
    })
    .await
    .map_err(|e| format!("Task join error: {}", e))?
}

#[derive(Serialize)]
pub struct Place {
    id: &'static str,
    name: &'static str,
    path: String,
}

/// The folders people keep their things in, for the side bar. Asked of Windows, as they
/// can be moved, to OneDrive for one.
#[command]
pub async fn get_places() -> Vec<Place> {
    [
        ("desktop", "Desktop", dirs::desktop_dir()),
        ("downloads", "Downloads", dirs::download_dir()),
        ("documents", "Documents", dirs::document_dir()),
        ("pictures", "Pictures", dirs::picture_dir()),
        ("music", "Music", dirs::audio_dir()),
        ("videos", "Videos", dirs::video_dir()),
    ]
    .into_iter()
    .filter_map(|(id, name, path)| {
        let path = path.filter(|path| path.is_dir())?;
        Some(Place { id, name, path: path.to_string_lossy().into_owned() })
    })
    .collect()
}

/// The name given to a drive, if it has one.
#[cfg(target_os = "windows")]
fn get_drive_label(path: &str) -> Option<String> {
    let path_wide: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
    let mut name = [0u16; 261];
    let found = unsafe {
        windows_sys::Win32::Storage::FileSystem::GetVolumeInformationW(
            path_wide.as_ptr(),
            name.as_mut_ptr(),
            name.len() as u32,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            0,
        )
    };
    let end = name.iter().position(|&c| c == 0).unwrap_or(name.len());
    (found != 0 && end > 0).then(|| String::from_utf16_lossy(&name[..end]))
}

#[cfg(target_os = "windows")]
fn get_drive_type(path: &str) -> String {
    use std::os::windows::ffi::OsStrExt;
    use std::ffi::OsStr;
    
    let path_wide: Vec<u16> = OsStr::new(path)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    
    unsafe {
        match windows_sys::Win32::Storage::FileSystem::GetDriveTypeW(path_wide.as_ptr()) {
            2 => "removable".to_string(),
            3 => "fixed".to_string(),
            4 => "network".to_string(),
            5 => "cdrom".to_string(),
            _ => "unknown".to_string(),
        }
    }
}

/// Opens a file with whatever Windows opens it with, or a folder in Explorer. Done here
/// rather than with the opener plugin from the page, whose permissions only cover web links.
#[command]
pub fn open_with_default_app(path: String) -> Result<(), String> {
    if !Path::new(&path).exists() {
        return Err(format!("Couldn't find {path}"));
    }
    tauri_plugin_opener::open_path(&path, None::<&str>).map_err(|e| format!("Couldn't open {path}: {e}"))
}

/// Whether something only shows with "Show Hidden Files" on: names that start with a dot,
/// and what Windows has marked as hidden, like AppData.
pub fn is_hidden(name: &str, meta: Option<&fs::Metadata>) -> bool {
    name.starts_with('.') || meta.is_some_and(marked_hidden)
}

#[cfg(target_os = "windows")]
fn marked_hidden(meta: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    meta.file_attributes() & 0x2 != 0
}

#[cfg(not(target_os = "windows"))]
fn marked_hidden(_: &fs::Metadata) -> bool {
    false
}

/// Everything in a folder. Hidden files are included, for the page to show or leave out.
#[command]
pub async fn read_directory(path: String) -> Result<Vec<FileEntry>, String> {
    tokio::task::spawn_blocking(move || {
        let mut entries = Vec::new();
        let paths = fs::read_dir(&path).map_err(|e| e.to_string())?;

        for path_result in paths {
            if let Ok(entry) = path_result {
                let path_buf = entry.path();
                if let Some(name_os) = path_buf.file_name() {
                    let name = name_os.to_string_lossy().to_string();
                    
                    let path_str = path_buf.to_string_lossy().to_string();

                    // Windows lists these details along with the names, so nothing has to be
                    // opened to get them, except for what a link leads to.
                    let is_link = entry.file_type().is_ok_and(|kind| kind.is_symlink());
                    let own_meta = entry.metadata();
                    // A link is hidden itself, whatever it leads to.
                    let hidden = is_hidden(&name, own_meta.as_ref().ok());
                    let meta = if is_link { fs::metadata(&path_buf) } else { own_meta };
                    let is_dir = meta.as_ref().is_ok_and(|meta| meta.is_dir());
                    let (size, modified) = match meta {
                        Ok(meta) => {
                            let size = if is_dir { None } else { Some(meta.len()) };
                            let modified = meta.modified().ok().and_then(|time| {
                                time.duration_since(UNIX_EPOCH).ok().map(|d| d.as_secs())
                            });
                            (size, modified)
                        }
                        Err(_) => (None, None),
                    };

                    entries.push(FileEntry { 
                        name, 
                        path: path_str, 
                        is_dir,
                        size,
                        modified,
                        hidden,
                    });
                }
            }
        }

        entries.sort_by_cached_key(|entry| (!entry.is_dir, entry.name.to_lowercase()));
        Ok(entries)
    })
    .await
    .map_err(|e| format!("Task join error: {}", e))?
}

#[command]
pub async fn get_directory_size(path: String, max_files: Option<usize>) -> Result<Option<u64>, String> {
    tokio::task::spawn_blocking(move || {
        let p = Path::new(&path);
        if !p.is_dir() {
            return Err("Path is not a directory".to_string());
        }
        Ok(calculate_dir_size(p, max_files.unwrap_or(MAX_FILES_FOR_SIZE_CALC)))
    })
    .await
    .map_err(|e| format!("Task join error: {}", e))?
}

#[command]
pub async fn get_directory_sizes(paths: Vec<String>) -> Result<Vec<(String, Option<u64>)>, String> {
    tokio::task::spawn_blocking(move || {
        let results: Vec<(String, Option<u64>)> = paths
            .into_iter()
            .map(|path| {
                let p = Path::new(&path);
                let size = if p.is_dir() {
                    calculate_dir_size(p, MAX_FILES_FOR_SIZE_CALC)
                } else {
                    None
                };
                (path, size)
            })
            .collect();
        Ok(results)
    })
    .await
    .map_err(|e| format!("Task join error: {}", e))?
}

#[command]
pub async fn delete_item(path: String) -> Result<(), String> {
    // Send to the Recycle Bin instead of deleting permanently, so it can be restored.
    // Works for both files and folders.
    tokio::task::spawn_blocking(move || {
        trash::delete(&path).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("Task join error: {}", e))?
}

#[command]
pub async fn rename_item(path: String, new_name: String) -> Result<(), String> {
    tokio::task::spawn_blocking(move || {
        let p = Path::new(&path);
        let parent = p.parent().ok_or("Cannot rename root directory or invalid path")?;
        let new_path = parent.join(&new_name);
        // Windows would replace the other file. The same name in other letters is this one itself.
        let same_name = p.file_name().is_some_and(|name| name.to_string_lossy().to_lowercase() == new_name.to_lowercase());
        if !same_name && new_path.exists() {
            return Err(format!("There's already something named \"{new_name}\" here."));
        }
        fs::rename(&path, new_path).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("Task join error: {}", e))?
}

#[command]
pub async fn create_directory(path: String, name: String) -> Result<(), String> {
    tokio::task::spawn_blocking(move || {
        let full_path = Path::new(&path).join(&name);
        fs::create_dir_all(full_path).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("Task join error: {}", e))?
}

#[command]
pub async fn create_file(path: String, name: String) -> Result<(), String> {
    tokio::task::spawn_blocking(move || {
        let full_path = Path::new(&path).join(&name);
        if full_path.exists() {
            return Err("File already exists".to_string());
        }
        fs::write(full_path, "").map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("Task join error: {}", e))?
}

#[command]
// Parameter names must match the keys the frontend sends: invoke('move_item', { src, dest }).
// `dest` is the destination folder; the item keeps its name.
pub async fn move_item(src: String, dest: String) -> Result<(), String> {
    tokio::task::spawn_blocking(move || {
        let src_path = Path::new(&src);
        let dest_folder = Path::new(&dest);
        
        if !src_path.exists() || !dest_folder.is_dir() {
            return Err("Invalid source or destination".to_string());
        }

        let file_name = src_path.file_name().ok_or("Invalid source filename")?;
        let dest_path = dest_folder.join(file_name);
        let final_dest = get_unique_path(dest_path);

        fs::rename(&src, final_dest).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("Task join error: {}", e))?
}

#[command]
// Called as invoke('copy_item', { src, dest, newName? }); `dest` is the destination folder.
pub async fn copy_item(src: String, dest: String, new_name: Option<String>) -> Result<(), String> {
    tokio::task::spawn_blocking(move || {
        let src_path = Path::new(&src);
        let dest_folder = Path::new(&dest);
        
        if !src_path.exists() || !dest_folder.is_dir() {
            return Err("Invalid source or destination".to_string());
        }

        let file_name = match &new_name {
            Some(name) => name.as_str(),
            None => src_path.file_name().and_then(|n| n.to_str()).ok_or("Invalid source filename")?
        };
        
        let dest_path = dest_folder.join(file_name);
        let final_dest = if new_name.is_some() { dest_path } else { get_unique_path(dest_path) };

        if src_path.is_dir() {
            copy_dir_recursive(src_path, &final_dest)?;
        } else {
            fs::copy(src_path, final_dest).map_err(|e| e.to_string())?;
        }

        Ok(())
    })
    .await
    .map_err(|e| format!("Task join error: {}", e))?
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<(), String> {
    fs::create_dir_all(dst).map_err(|e| e.to_string())?;
    
    for entry in fs::read_dir(src).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let src_path = entry.path();
        let dst_path = dst.join(entry.file_name());
        
        if src_path.is_dir() {
            copy_dir_recursive(&src_path, &dst_path)?;
        } else {
            fs::copy(&src_path, &dst_path).map_err(|e| e.to_string())?;
        }
    }
    
    Ok(())
}

#[command]
pub async fn read_file(path: String) -> Result<String, String> {
    tokio::task::spawn_blocking(move || {
        fs::read_to_string(&path).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("Task join error: {}", e))?
}

/// How much of a file is_text reads to tell what it is.
const TEXT_CHECK_BYTES: u64 = 64 * 1024;

/// Whether a file looks like text the editor can open, going by what's in it rather than its name.
fn is_text(path: &Path) -> Result<bool, String> {
    use std::io::Read;
    let file = fs::File::open(path).map_err(|e| e.to_string())?;
    let mut start = Vec::new();
    file.take(TEXT_CHECK_BYTES).read_to_end(&mut start).map_err(|e| e.to_string())?;
    if start.contains(&0) {
        return Ok(false);
    }
    Ok(match std::str::from_utf8(&start) {
        Ok(_) => true,
        // Reading only the start can cut the last character in half, which is fine.
        Err(e) => e.error_len().is_none() && start.len() as u64 == TEXT_CHECK_BYTES,
    })
}

/// Files kept online only (OneDrive, say) would be downloaded just by looking inside.
#[cfg(target_os = "windows")]
fn is_online_only(path: &Path) -> bool {
    use std::os::windows::fs::MetadataExt;
    // FILE_ATTRIBUTE_OFFLINE, _RECALL_ON_OPEN and _RECALL_ON_DATA_ACCESS
    const ONLINE_ONLY: u32 = 0x1000 | 0x4_0000 | 0x40_0000;
    fs::metadata(path).is_ok_and(|m| m.file_attributes() & ONLINE_ONLY != 0)
}

#[cfg(not(target_os = "windows"))]
fn is_online_only(_path: &Path) -> bool {
    false
}

/// Whether the editor can open a file, or None if that can't be told without downloading it.
#[command]
pub async fn is_text_file(path: String) -> Result<Option<bool>, String> {
    tokio::task::spawn_blocking(move || {
        let path = Path::new(&path);
        if is_online_only(path) {
            return Ok(None);
        }
        is_text(path).map(Some)
    })
    .await
    .map_err(|e| format!("Task join error: {}", e))?
}

#[command]
pub async fn write_file(path: String, content: String) -> Result<(), String> {
    tokio::task::spawn_blocking(move || {
        fs::write(&path, content).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("Task join error: {}", e))?
}

#[command]
pub async fn read_file_base64(path: String) -> Result<String, String> {
    tokio::task::spawn_blocking(move || {
        let bytes = fs::read(&path).map_err(|e| e.to_string())?;
        Ok(general_purpose::STANDARD.encode(&bytes))
    })
    .await
    .map_err(|e| format!("Task join error: {}", e))?
}

// ─── Video thumbnails & previews ─────────────────────────────────────────────
//
// Both are made once with ffmpeg and saved in the app's cache folder
// (%LOCALAPPDATA%\com.devtoolkit.app\{thumbnails,video_previews}), which the
// "Thumbnail Cache" settings measure, limit and clear. The file name is a hash of
// the video's path, size and modified time, so an edited video gets a fresh one.

/// Stable 64-bit FNV-1a hash (std's DefaultHasher may change between Rust versions,
/// which would throw the whole cache away).
fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf29ce484222325;
    for b in bytes {
        hash ^= *b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

/// Cache file name stem for a video plus the settings that affect the output.
pub(crate) fn cache_key(video: &Path, variant: &str) -> Result<String, String> {
    let meta = fs::metadata(video).map_err(|e| format!("Cannot read video: {}", e))?;
    let modified = meta.modified().ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let id = format!("{}|{}|{}|{}", video.to_string_lossy().to_lowercase(), meta.len(), modified, variant);
    Ok(format!("{:016x}", fnv1a(id.as_bytes())))
}

/// Run ffmpeg into a temporary file, then move it into place, so a half-written
/// file is never picked up from the cache.
pub(crate) fn ffmpeg_to_cache(ffmpeg: &str, args: &[String], final_path: &Path) -> Result<(), String> {
    let part = final_path.with_extension(format!("{}.part", uuid::Uuid::new_v4().simple()));
    let mut full_args = args.to_vec();
    full_args.push("-y".into());
    full_args.push(part.to_string_lossy().to_string());

    let status = create_ffmpeg_command(ffmpeg)
        .args(&full_args)
        .stderr(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .status()
        .map_err(|e| format!("FFmpeg execution failed: {}", e))?;

    if !status.success() {
        let _ = fs::remove_file(&part);
        return Err("FFmpeg failed".to_string());
    }
    if fs::rename(&part, final_path).is_err() {
        // Another request finished the same file first; keep theirs.
        let _ = fs::remove_file(&part);
    }
    Ok(())
}

#[command]
pub async fn extract_video_thumbnail(path: String) -> Result<String, String> {
    tokio::task::spawn_blocking(move || {
        let video = Path::new(&path);
        let cached = get_cache_dir()?.join(format!("{}.png", cache_key(video, "thumb128")?));

        if !cached.exists() {
            let ffmpeg = find_ffmpeg()?;
            let args: Vec<String> = [
                "-i", &path,
                "-vframes", "1",
                "-vf", "scale=128:128:force_original_aspect_ratio=decrease,pad=128:128:(ow-iw)/2:(oh-ih)/2",
                "-f", "image2", "-c:v", "png",
            ].iter().map(|s| s.to_string()).collect();
            ffmpeg_to_cache(&ffmpeg, &args, &cached)
                .map_err(|_| "FFmpeg failed to extract thumbnail".to_string())?;
        }

        let bytes = fs::read(&cached).map_err(|e| e.to_string())?;
        Ok(general_purpose::STANDARD.encode(&bytes))
    })
    .await
    .map_err(|e| format!("Task join error: {}", e))?
}

/// At most this many previews are encoded at the same time (the rest wait),
/// so opening a folder full of videos can't flood the CPU with ffmpeg processes.
const MAX_PREVIEW_ENCODES: usize = 2;

fn preview_slots() -> &'static Semaphore {
    static SLOTS: OnceLock<Semaphore> = OnceLock::new();
    SLOTS.get_or_init(|| Semaphore::new(MAX_PREVIEW_ENCODES))
}

/// GPU video decoders to try, best first. Decoding the source (often 1080p/4K)
/// is the expensive part, so moving it to the GPU saves the most CPU.
const GPU_DECODERS: [&str; 2] = ["cuda", "d3d11va"];

/// Which GPU decoder works on this machine: not yet known, none, or one of GPU_DECODERS.
static WORKING_DECODER: Mutex<Option<Option<&'static str>>> = Mutex::new(None);

fn preview_args(video: &str, decoder: Option<&str>, max_duration: u32, resolution: u32, fps: u32) -> Vec<String> {
    let mut args: Vec<String> = Vec::new();
    if let Some(d) = decoder {
        args.extend(["-hwaccel".into(), d.into()]);
    }
    args.extend([
        "-i".into(), video.into(),
        "-t".into(), max_duration.to_string(),
        // -2 keeps the height even, which H.264 requires
        "-vf".into(), format!("scale={}:-2,fps={}", resolution, fps),
        "-an".into(),
        // H.264 at this tiny size is quick on the CPU (a GPU encoder's start-up costs more
        // than it saves), and WebView2 plays H.264 on the GPU. Two threads keeps it light.
        "-c:v".into(), "libx264".into(),
        "-preset".into(), "veryfast".into(),
        "-crf".into(), "30".into(),
        "-threads".into(), "2".into(),
        "-pix_fmt".into(), "yuv420p".into(),
        "-movflags".into(), "+faststart".into(),
        "-f".into(), "mp4".into(),
    ]);
    args
}

#[command]
pub async fn generate_video_preview(
    path: String,
    max_duration: u32,
    resolution: u32,
    fps: u32,
    use_hardware_accel: bool
) -> Result<String, String> {
    let variant = format!("prev-{}s-{}px-{}fps", max_duration, resolution, fps);
    let cached = get_preview_cache_dir()?.join(format!("{}.mp4", cache_key(Path::new(&path), &variant)?));
    if cached.exists() {
        return Ok(cached.to_string_lossy().to_string());
    }

    // Wait for a free encoding slot.
    let _slot = preview_slots().acquire().await.map_err(|e| e.to_string())?;

    tokio::task::spawn_blocking(move || {
        // It may have been made while we were waiting.
        if cached.exists() {
            return Ok(cached.to_string_lossy().to_string());
        }
        let ffmpeg = find_ffmpeg()?;
        let encode = |decoder: Option<&str>| {
            ffmpeg_to_cache(&ffmpeg, &preview_args(&path, decoder, max_duration, resolution, fps), &cached)
        };

        if !use_hardware_accel {
            encode(None).map_err(|_| "FFmpeg failed to generate preview".to_string())?;
            return Ok(cached.to_string_lossy().to_string());
        }

        let known = *WORKING_DECODER.lock().unwrap();
        match known {
            // Already know which GPU decoder works: use it, falling back to the CPU
            // for files it can't handle.
            Some(Some(decoder)) => {
                if encode(Some(decoder)).is_err() {
                    encode(None).map_err(|_| "FFmpeg failed to generate preview".to_string())?;
                }
            }
            // Already know there's no working GPU decoder.
            Some(None) => {
                encode(None).map_err(|_| "FFmpeg failed to generate preview".to_string())?;
            }
            // First preview: find a GPU decoder that works.
            None => {
                let found = GPU_DECODERS.iter().copied().find(|d| encode(Some(d)).is_ok());
                if found.is_none() {
                    // Only conclude "no GPU decoder" if the CPU can do this file;
                    // otherwise the file itself is the problem.
                    encode(None).map_err(|_| "FFmpeg failed to generate preview".to_string())?;
                }
                *WORKING_DECODER.lock().unwrap() = Some(found);
            }
        }
        Ok(cached.to_string_lossy().to_string())
    })
    .await
    .map_err(|e| format!("Task join error: {}", e))?
}

#[command]
pub async fn save_screenshot(path: String, data: String) -> Result<(), String> {
    tokio::task::spawn_blocking(move || {
        let bytes = general_purpose::STANDARD
            .decode(&data)
            .map_err(|e| format!("Failed to decode base64: {}", e))?;
        
        // Ensure parent directory exists
        if let Some(parent) = Path::new(&path).parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create directory: {}", e))?;
        }
        
        fs::write(&path, bytes)
            .map_err(|e| format!("Failed to write file: {}", e))?;
        
        Ok(())
    })
    .await
    .map_err(|e| format!("Task join error: {}", e))?
}

/// Held while a file is converted, so that going away from it in the viewer and back again
/// waits for the first conversion instead of starting another.
pub(crate) fn conversion_lock(output: &Path) -> Arc<Mutex<()>> {
    static LOCKS: Mutex<BTreeMap<PathBuf, Arc<Mutex<()>>>> = Mutex::new(BTreeMap::new());
    LOCKS.lock().unwrap().entry(output.to_path_buf()).or_default().clone()
}

/// A copy of a sound file that the player can play, for the kinds it can't, such as Apple
/// Lossless. FLAC, so nothing is lost. Kept with the previews, which have a size limit.
#[command]
pub async fn convert_audio(path: String) -> Result<String, String> {
    tokio::task::spawn_blocking(move || {
        let cached = get_preview_cache_dir()?.join(format!("{}.flac", cache_key(Path::new(&path), "audio")?));
        let lock = conversion_lock(&cached);
        let _converting = lock.lock().unwrap_or_else(|e| e.into_inner());
        if cached.exists() {
            return Ok(cached.to_string_lossy().to_string());
        }
        let args = ["-v", "error", "-i", &path, "-map", "0:a:0", "-f", "flac"].map(String::from);
        ffmpeg_to_cache(&find_ffmpeg()?, &args, &cached)?;
        Ok(cached.to_string_lossy().to_string())
    })
    .await
    .map_err(|e| format!("Task join error: {}", e))?
}

#[command]
pub async fn get_playable_video(path: String) -> Result<String, String> {
    tokio::task::spawn_blocking(move || {
        let path_lower = path.to_lowercase();
        
        // Common web-compatible formats - return as-is
        if path_lower.ends_with(".mp4") 
            || path_lower.ends_with(".webm") 
            || path_lower.ends_with(".ogg") {
            return Ok(path);
        }
        
        let ffmpeg_path = find_ffmpeg()?;
        
        // Create temp directory for transcoded videos
        let temp_dir = std::env::temp_dir().join("dev-toolkit-video-transcode");
        fs::create_dir_all(&temp_dir)
            .map_err(|e| format!("Failed to create temp dir: {}", e))?;
        
        // Create a hash of the original path + modified time for cache
        use std::collections::hash_map::DefaultHasher;
        use std::hash::{Hash, Hasher};
        
        let source_modified = fs::metadata(&path)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .unwrap_or(0);
        
        let mut hasher = DefaultHasher::new();
        path.hash(&mut hasher);
        source_modified.hash(&mut hasher);
        let hash = hasher.finish();
        
        let output_path = temp_dir.join(format!("{}.mp4", hash));
        
        let lock = conversion_lock(&output_path);
        let _converting = lock.lock().unwrap_or_else(|e| e.into_inner());

        // If already transcoded with same hash, return cached version
        if output_path.exists() {
            return Ok(output_path.to_string_lossy().to_string());
        }
        
        // Under another name until it's finished, so that half a video is never played.
        let unfinished = output_path.with_extension(format!("{}.part", uuid::Uuid::new_v4().simple()));

        // MKV and MOV recordings usually hold a picture the player can show, only in a box it
        // can't open. Moving it into an MP4 without converting it takes seconds; only the
        // sound is converted, in case it's a kind MP4 can't hold.
        let codec = crate::video_edit::video_codec(&ffmpeg_path, &path).unwrap_or_default();
        if matches!(codec.as_str(), "h264" | "hevc" | "av1" | "vp9") {
            let remuxed = create_ffmpeg_command(&ffmpeg_path)
                .args(["-v", "error", "-i", &path, "-map", "0:v:0", "-map", "0:a:0?", "-c:v", "copy"])
                .args(["-c:a", "aac", "-b:a", "192k", "-movflags", "+faststart", "-f", "mp4", "-y"])
                .arg(&unfinished)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status()
                .map(|s| s.success())
                .unwrap_or(false);
            if remuxed && fs::rename(&unfinished, &output_path).is_ok() {
                return Ok(output_path.to_string_lossy().to_string());
            }
            let _ = fs::remove_file(&unfinished);
        }

        // Transcode to H.264 MP4 (web compatible)
        // Key fixes for ProRes:
        // - pix_fmt yuv420p: Convert from ProRes 4:2:2/4:4:4 to 4:2:0 (browser compatible)
        // - vf scale: Ensure dimensions are even (required for H.264)
        // - colorspace filters: Handle ProRes color space properly
        let output = create_ffmpeg_command(&ffmpeg_path)
            .args([
                "-i", &path,
                "-c:v", "libx264",
                "-preset", "fast",
                "-crf", "18",
                "-vf", "scale=trunc(iw/2)*2:trunc(ih/2)*2,format=yuv420p",  // Ensure even dimensions + convert pixel format
                "-color_primaries", "bt709",
                "-color_trc", "bt709", 
                "-colorspace", "bt709",
                "-c:a", "aac",
                "-b:a", "192k",
                "-movflags", "+faststart",
                "-f", "mp4",
                "-y",
            ])
            .arg(&unfinished)
            .stderr(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .output()
            .map_err(|e| format!("FFmpeg execution failed: {}", e))?;
        
        if !output.status.success() {
            let _ = fs::remove_file(&unfinished);
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(format!("FFmpeg transcoding failed: {}", stderr));
        }
        fs::rename(&unfinished, &output_path).map_err(|e| e.to_string())?;
        
        Ok(output_path.to_string_lossy().to_string())
    })
    .await
    .map_err(|e| format!("Task join error: {}", e))?
}


#[derive(Serialize, Debug, Clone)]
pub struct FileInfoResult {
    name: String,
    path: String,
    is_dir: bool,
    size: Option<u64>,
    created: Option<u64>,
    modified: Option<u64>,
    accessed: Option<u64>,
    readonly: bool,
    hidden: bool,
    item_count: Option<u64>,
}

#[command]
pub async fn get_file_info(path: String) -> Result<FileInfoResult, String> {
    tokio::task::spawn_blocking(move || {
        let p = Path::new(&path);
        let meta = fs::metadata(&p).map_err(|e| format!("Failed to get metadata: {}", e))?;

        let name = p.file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| path.clone());

        let is_dir = meta.is_dir();

        let size = if is_dir {
            calculate_dir_size(&p, MAX_FILES_FOR_SIZE_CALC)
        } else {
            Some(meta.len())
        };

        let created = meta.created().ok().and_then(|time| {
            time.duration_since(UNIX_EPOCH).ok().map(|d| d.as_secs())
        });

        let modified = meta.modified().ok().and_then(|time| {
            time.duration_since(UNIX_EPOCH).ok().map(|d| d.as_secs())
        });

        let accessed = meta.accessed().ok().and_then(|time| {
            time.duration_since(UNIX_EPOCH).ok().map(|d| d.as_secs())
        });

        let readonly = meta.permissions().readonly();

        let hidden = {
            #[cfg(target_os = "windows")]
            {
                use std::os::windows::fs::MetadataExt;
                meta.file_attributes() & 0x2 != 0
            }
            #[cfg(not(target_os = "windows"))]
            {
                name.starts_with('.')
            }
        };

        let item_count = if is_dir {
            fs::read_dir(&p).ok().map(|entries| entries.count() as u64)
        } else {
            None
        };

        Ok(FileInfoResult {
            name,
            path: p.to_string_lossy().to_string(),
            is_dir,
            size,
            created,
            modified,
            accessed,
            readonly,
            hidden,
            item_count,
        })
    })
    .await
    .map_err(|e| format!("Task join error: {}", e))?
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(content: &[u8]) -> bool {
        let path = std::env::temp_dir().join(format!("dev-toolkit-text-test-{}", uuid::Uuid::new_v4()));
        fs::write(&path, content).unwrap();
        let result = is_text(&path);
        fs::remove_file(&path).unwrap();
        result.unwrap()
    }

    #[test]
    fn renaming_does_not_replace_another_file() {
        let folder = std::env::temp_dir().join(format!("dev-toolkit-test-rename-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("a.txt"), "a").unwrap();
        fs::write(folder.join("b.txt"), "b").unwrap();
        let rename = |to: &str| tauri::async_runtime::block_on(rename_item(folder.join("a.txt").to_string_lossy().into_owned(), to.into()));
        let taken = rename("B.txt");
        let kept = fs::read_to_string(folder.join("b.txt")).unwrap();
        let other_letters = rename("A.txt");
        let free = rename("c.txt");
        let moved = fs::read_to_string(folder.join("c.txt"));
        fs::remove_dir_all(&folder).unwrap();
        assert!(taken.is_err());
        assert_eq!(kept, "b");
        assert!(other_letters.is_ok() && free.is_ok());
        assert_eq!(moved.unwrap(), "a");
    }

    #[test]
    fn a_folder_is_listed_with_its_links_followed() {
        let folder = std::env::temp_dir().join(format!("dev-toolkit-test-list-{}", std::process::id()));
        fs::create_dir_all(folder.join("Zoo")).unwrap();
        fs::write(folder.join("b.txt"), "12345").unwrap();
        fs::write(folder.join("A.txt"), "").unwrap();
        // A junction needs no special rights, unlike a symlink.
        let made = std::process::Command::new("cmd").args(["/C", "mklink", "/J", "link", "Zoo"]).current_dir(&folder).output().unwrap();
        assert!(made.status.success());
        let listed = tauri::async_runtime::block_on(read_directory(folder.to_string_lossy().into_owned())).unwrap();
        let found: Vec<_> = listed.iter().map(|e| (e.name.as_str(), e.is_dir, e.size, e.modified.is_some())).collect();
        fs::remove_dir(folder.join("link")).unwrap();
        fs::remove_dir_all(&folder).unwrap();
        assert_eq!(
            found,
            [("link", true, None, true), ("Zoo", true, None, true), ("A.txt", false, Some(0), true), ("b.txt", false, Some(5), true)]
        );
    }

    #[test]
    fn hidden_files_are_listed_and_marked() {
        let folder = std::env::temp_dir().join(format!("dev-toolkit-test-hidden-{}", std::process::id()));
        fs::create_dir_all(folder.join(".git")).unwrap();
        for name in [".env", "marked.txt", "plain.txt"] {
            fs::write(folder.join(name), "").unwrap();
        }
        let marked = std::process::Command::new("attrib").args(["+h", "marked.txt"]).current_dir(&folder).status().unwrap();
        assert!(marked.success());
        let listed = tauri::async_runtime::block_on(read_directory(folder.to_string_lossy().into_owned())).unwrap();
        let found: Vec<_> = listed.iter().map(|e| (e.name.as_str(), e.hidden)).collect();
        fs::remove_dir_all(&folder).unwrap();
        assert_eq!(found, [(".git", true), (".env", true), ("marked.txt", true), ("plain.txt", false)]);
    }

    /// Compares with opening every file: cargo test --release --lib listing_speed -- --ignored --nocapture
    #[test]
    #[ignore]
    fn listing_speed() {
        let path = "C:\\Windows\\System32";
        for _ in 0..2 {
            let start = std::time::Instant::now();
            let listed = tauri::async_runtime::block_on(read_directory(path.into())).unwrap();
            let new = start.elapsed();
            let start = std::time::Instant::now();
            let mut old = 0;
            for entry in fs::read_dir(path).unwrap().flatten() {
                let path = entry.path();
                old += usize::from(path.is_dir()) + usize::from(fs::metadata(&path).is_ok());
            }
            println!("{} items: {new:?}, opening each one: {:?} ({old})", listed.len(), start.elapsed());
        }
    }

    #[test]
    fn text_is_told_apart_by_content() {
        assert!(check(b""));
        assert!(check("plain text, é, 日本語\r\n".as_bytes()));
        assert!(check(b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>"));
        assert!(!check(b"GIF89a\x10\x00\x10\x00\xf7\x00"));
        assert!(!check(b"\x89PNG\r\n\x1a\n"));
        assert!(!check(b"ID3\x04\xff\xfb\x90"));
        // UTF-16, which the editor can't read.
        assert!(!check(b"\xff\xfeh\x00i\x00"));
        // Half a character at the very end of the file.
        assert!(!check(b"caf\xc3"));
    }

    /// Needs FFmpeg, so it only runs when asked for: cargo test -- --ignored
    #[test]
    #[ignore]
    fn apple_lossless_is_converted() {
        let folder = std::env::temp_dir().join(format!("dev-toolkit-audio-test-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&folder).unwrap();
        let sound = folder.join("tone é.m4a");
        let made = create_ffmpeg_command(&find_ffmpeg().unwrap())
            .args(["-v", "error", "-f", "lavfi", "-i", "sine=duration=1", "-c:a", "alac"])
            .arg(&sound)
            .status()
            .unwrap();
        assert!(made.success());
        let convert = |path: &Path| tauri::async_runtime::block_on(convert_audio(path.to_string_lossy().to_string()));

        let converted = convert(&sound).unwrap();
        assert!(fs::read(&converted).unwrap().starts_with(b"fLaC"));
        assert_eq!(convert(&sound).unwrap(), converted);
        fs::remove_file(&converted).unwrap();

        let broken = folder.join("broken.mp3");
        fs::write(&broken, "not a sound").unwrap();
        assert!(convert(&broken).is_err());
        fs::remove_dir_all(&folder).unwrap();
    }

    /// Needs FFmpeg too.
    #[test]
    #[ignore]
    fn a_video_asked_for_twice_is_converted_once() {
        let folder = std::env::temp_dir().join(format!("dev-toolkit-video-test-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&folder).unwrap();
        let video = folder.join("clip.mov");
        let made = create_ffmpeg_command(&find_ffmpeg().unwrap())
            .args(["-v", "error", "-f", "lavfi", "-i", "testsrc=duration=5:size=640x360", "-pix_fmt", "yuv420p"])
            .arg(&video)
            .status()
            .unwrap();
        assert!(made.success());

        let ask = || {
            let path = video.to_string_lossy().to_string();
            std::thread::spawn(move || {
                let converted = tauri::async_runtime::block_on(get_playable_video(path)).unwrap();
                let modified = fs::metadata(&converted).unwrap().modified().unwrap();
                (converted, modified)
            })
        };
        let (first, second) = (ask(), ask());
        let first = first.join().unwrap();
        assert_eq!(first, second.join().unwrap());
        assert_eq!(&fs::read(&first.0).unwrap()[4..8], b"ftyp");
        fs::remove_file(&first.0).unwrap();
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_character_cut_by_the_check_is_still_text() {
        let mut long = vec![b'a'; TEXT_CHECK_BYTES as usize - 1];
        long.extend_from_slice("é and more".as_bytes());
        assert!(check(&long));
    }
}
