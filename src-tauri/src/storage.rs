//! What a drive's space is going to, the way a phone shows it: photos, videos, games
//! and so on, with the biggest folders in each.
//!
//! System files aren't added up. There are a great many of them, and `C:\Windows` is
//! full of hard links that would be counted more than once. Instead, everything that
//! is counted is taken away from the drive's used space, and what's left is shown as
//! "System". That also takes in anything that couldn't be read.

use serde::Serialize;
use std::collections::{BinaryHeap, HashMap, HashSet};
use std::cmp::Reverse;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};

const EVENT_PROGRESS: &str = "storage://progress";
const PROGRESS_EVERY: Duration = Duration::from_millis(200);
const TOP_PER_CATEGORY: usize = 12;

/// Left out at the top of the Windows drive: they're the system, and are what "System" stands for.
const SYSTEM_FOLDERS: &[&str] = &["windows", "system volume information", "$windows.~bt", "$windows.~ws", "recovery"];
const SYSTEM_FILES: &[&str] = &["pagefile.sys", "hiberfil.sys", "swapfile.sys", "dumpstack.log", "dumpstack.log.tmp"];

// Windows file attributes.
const ATTR_OFFLINE: u32 = 0x1000;
const ATTR_REPARSE_POINT: u32 = 0x400;
const ATTR_RECALL_ON_OPEN: u32 = 0x4_0000;
const ATTR_RECALL_ON_DATA_ACCESS: u32 = 0x40_0000;
const ATTR_COMPRESSED: u32 = 0x800;
const ATTR_SPARSE: u32 = 0x200;

/// Files this big are checked for hard links, so a file in two folders is counted once.
/// Smaller ones aren't worth opening: there would have to be millions to make a difference.
const LINK_CHECK_FROM: u64 = 1024 * 1024;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Category {
    Photos,
    Videos,
    Music,
    Documents,
    Games,
    Apps,
    Developer,
    RecycleBin,
    Other,
}

impl Category {
    const ALL: [Category; 9] = [
        Category::Photos,
        Category::Videos,
        Category::Music,
        Category::Documents,
        Category::Games,
        Category::Apps,
        Category::Developer,
        Category::RecycleBin,
        Category::Other,
    ];

    fn id(self) -> &'static str {
        match self {
            Category::Photos => "photos",
            Category::Videos => "videos",
            Category::Music => "music",
            Category::Documents => "documents",
            Category::Games => "games",
            Category::Apps => "apps",
            Category::Developer => "developer",
            Category::RecycleBin => "recycle",
            Category::Other => "other",
        }
    }
}

const PHOTOS: &[&str] = &[
    "jpg", "jpeg", "png", "gif", "bmp", "webp", "heic", "heif", "tif", "tiff", "raw", "cr2", "cr3", "nef", "arw", "dng",
    "orf", "rw2", "psd", "avif", "jxl",
];
const VIDEOS: &[&str] = &["mp4", "mkv", "mov", "avi", "wmv", "webm", "flv", "m4v", "mpg", "mpeg", "3gp", "m2ts", "mts", "vob"];
const MUSIC: &[&str] = &["mp3", "flac", "wav", "aac", "ogg", "m4a", "wma", "opus", "aiff", "aif", "alac", "mid", "midi"];
const DOCUMENTS: &[&str] = &[
    "pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "odt", "ods", "odp", "txt", "md", "rtf", "csv", "epub", "pages",
    "numbers", "key", "one",
];
const CODE: &[&str] = &[
    "rs", "ts", "tsx", "js", "jsx", "mjs", "cjs", "py", "java", "kt", "c", "cc", "cpp", "h", "hpp", "cs", "go", "rb",
    "php", "swift", "svelte", "vue", "lua", "sh", "ps1",
];
/// Folders that only hold what tools have fetched or built.
const DEVELOPER_FOLDERS: &[&str] = &[
    "node_modules", ".git", ".venv", "venv", "__pycache__", ".gradle", ".m2", ".cargo", ".rustup", ".nuget", ".npm",
    ".pnpm-store", ".bun", ".yarn",
];

/// A game library, as the folders leading to where each game is installed.
const GAME_LIBRARIES: &[&[&str]] = &[
    &["steamapps", "common"],
    &["epic games"],
    &["xboxgames"],
    &["gog galaxy", "games"],
    &["gog games"],
    &["riot games"],
    &["ea games"],
    &["ubisoft game launcher", "games"],
    &["battle.net"],
];
/// Where programs are installed, as the folders leading to each program.
const APP_FOLDERS: &[&[&str]] = &[
    &["program files"],
    &["program files (x86)"],
    &["programdata"],
    &["appdata", "local", "programs"],
];

fn find_sequence(parts: &[String], sequence: &[&str]) -> Option<usize> {
    parts.windows(sequence.len()).position(|window| window.iter().zip(sequence).all(|(a, b)| a == b))
}

/// The category of a file, and the folder it's listed under: the game, program or
/// tool folder it belongs to, or else the folder it's in. `parts` are the lowercased
/// folders from the root down to the file's own folder, and `folders` the same as written.
fn categorize(parts: &[String], folders: &[&str], extension: &str) -> (Category, usize) {
    let in_folder = |depth: usize| depth.min(folders.len());

    if parts.first().is_some_and(|first| first == "$recycle.bin") {
        return (Category::RecycleBin, in_folder(1));
    }
    for library in GAME_LIBRARIES {
        if let Some(at) = find_sequence(parts, library) {
            let end = at + library.len();
            if end < parts.len() {
                return (Category::Games, end + 1);
            }
        }
    }
    if let Some(at) = parts.iter().position(|part| DEVELOPER_FOLDERS.contains(&part.as_str())) {
        return (Category::Developer, at + 1);
    }
    for apps in APP_FOLDERS {
        if let Some(at) = find_sequence(parts, apps) {
            return (Category::Apps, in_folder(at + apps.len() + 1));
        }
    }
    let category = if PHOTOS.contains(&extension) {
        Category::Photos
    } else if VIDEOS.contains(&extension) {
        Category::Videos
    } else if MUSIC.contains(&extension) {
        Category::Music
    } else if DOCUMENTS.contains(&extension) {
        Category::Documents
    } else if CODE.contains(&extension) {
        Category::Developer
    } else {
        Category::Other
    };
    (category, folders.len())
}

// ─── Scanning ────────────────────────────────────────────────────────────────

#[derive(Serialize, Clone, Debug)]
pub struct StorageFolder {
    path: String,
    bytes: u64,
}

#[derive(Serialize, Clone, Debug)]
pub struct StorageCategory {
    id: &'static str,
    bytes: u64,
    files: u64,
    top: Vec<StorageFolder>,
    /// The biggest single files, with the same shape as the folders.
    top_files: Vec<StorageFolder>,
}

#[derive(Serialize, Clone, Debug)]
pub struct StorageReport {
    root: String,
    total: u64,
    used: u64,
    /// Used space not in any category: the system, and anything that couldn't be read.
    system: u64,
    files: u64,
    /// Folders that couldn't be opened, usually for want of administrator rights.
    unreadable: u64,
    /// How far what was counted goes past the used space. Should be nothing; if it isn't,
    /// something was counted twice that couldn't be told apart.
    overcounted: u64,
    seconds: f64,
    categories: Vec<StorageCategory>,
}

#[derive(Serialize, Clone)]
struct Progress<'a> {
    scan_id: &'a str,
    files: u64,
    bytes: u64,
}

#[derive(Default)]
struct Tally {
    bytes: u64,
    files: u64,
    folders: HashMap<String, u64>,
    big_files: BinaryHeap<Reverse<(u64, String)>>,
}

impl Tally {
    fn add_file(&mut self, size: u64, path: impl FnOnce() -> String) {
        let smallest = self.big_files.peek().map(|Reverse((bytes, _))| *bytes);
        if self.big_files.len() < TOP_PER_CATEGORY || smallest.is_some_and(|bytes| size > bytes) {
            self.big_files.push(Reverse((size, path())));
            if self.big_files.len() > TOP_PER_CATEGORY {
                self.big_files.pop();
            }
        }
    }
}

struct Scan {
    tallies: HashMap<Category, Tally>,
    files: u64,
    bytes: u64,
    unreadable: u64,
    /// Files with more than one name that have been counted, by volume and file number.
    linked: HashSet<(u32, u64)>,
}

fn cancelled_scans() -> &'static Mutex<HashSet<String>> {
    static CANCELLED: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    CANCELLED.get_or_init(|| Mutex::new(HashSet::new()))
}

fn is_cancelled(scan_id: &str) -> bool {
    cancelled_scans().lock().map(|set| set.contains(scan_id)).unwrap_or(false)
}

#[cfg(windows)]
fn attributes(metadata: &std::fs::Metadata) -> u32 {
    use std::os::windows::fs::MetadataExt;
    metadata.file_attributes()
}

#[cfg(not(windows))]
fn attributes(_metadata: &std::fs::Metadata) -> u32 {
    0
}

/// The room a compressed or sparse file really takes, which can be far less than its size.
#[cfg(windows)]
fn size_on_disk(path: &Path, attrs: u32, size: u64) -> u64 {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::GetCompressedFileSizeW;
    if attrs & (ATTR_COMPRESSED | ATTR_SPARSE) == 0 {
        return size;
    }
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    let mut high = 0u32;
    let low = unsafe { GetCompressedFileSizeW(wide.as_ptr(), &mut high) };
    if low == u32::MAX && std::io::Error::last_os_error().raw_os_error().unwrap_or(0) != 0 {
        return size;
    }
    ((high as u64) << 32 | low as u64).min(size)
}

#[cfg(not(windows))]
fn size_on_disk(_path: &Path, _attrs: u32, size: u64) -> u64 {
    size
}

/// Which file this is on its volume, if it has more than one name (a hard link).
#[cfg(windows)]
fn linked_identity(path: &Path) -> Option<(u32, u64)> {
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION};
    const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
    // Opened with no access at all: enough to ask about it, and works on files in use.
    let file = std::fs::OpenOptions::new()
        .access_mode(0)
        .share_mode(0x7)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
        .open(path)
        .ok()?;
    let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
    let ok = unsafe { GetFileInformationByHandle(file.as_raw_handle() as _, &mut info) };
    (ok != 0 && info.nNumberOfLinks > 1)
        .then(|| (info.dwVolumeSerialNumber, (info.nFileIndexHigh as u64) << 32 | info.nFileIndexLow as u64))
}

#[cfg(not(windows))]
fn linked_identity(_path: &Path) -> Option<(u32, u64)> {
    None
}

/// Walks everything under `root`, leaving out the system at its top when `skip_system`.
/// Links to other folders aren't followed, so nothing is counted twice or looped through.
fn walk(root: &Path, skip_system: bool, mut on_progress: impl FnMut(u64, u64) -> bool) -> Option<Scan> {
    let mut scan = Scan { tallies: HashMap::new(), files: 0, bytes: 0, unreadable: 0, linked: HashSet::new() };
    let mut stack: Vec<PathBuf> = vec![root.to_path_buf()];
    let mut last_report = Instant::now();

    while let Some(folder) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&folder) else {
            scan.unreadable += 1;
            continue;
        };
        let at_top = folder == root;
        let relative = folder.strip_prefix(root).unwrap_or(&folder);
        let folders: Vec<String> = relative.iter().map(|part| part.to_string_lossy().into_owned()).collect();
        let parts: Vec<String> = folders.iter().map(|part| part.to_lowercase()).collect();

        for entry in entries.flatten() {
            let Ok(metadata) = entry.metadata() else { continue };
            let attrs = attributes(&metadata);
            let name = entry.file_name().to_string_lossy().to_lowercase();

            if metadata.is_dir() {
                let system = skip_system && at_top && SYSTEM_FOLDERS.contains(&name.as_str());
                if attrs & ATTR_REPARSE_POINT == 0 && !system {
                    stack.push(entry.path());
                }
                continue;
            }
            if skip_system && at_top && SYSTEM_FILES.contains(&name.as_str()) {
                continue;
            }
            // In the cloud only, so it takes no room here. A link to a file isn't the file.
            if attrs & (ATTR_OFFLINE | ATTR_RECALL_ON_OPEN | ATTR_RECALL_ON_DATA_ACCESS | ATTR_REPARSE_POINT) != 0 {
                continue;
            }

            let size = size_on_disk(&entry.path(), attrs, metadata.len());
            // Another name for a file already counted takes no more room.
            if size >= LINK_CHECK_FROM {
                if let Some(identity) = linked_identity(&entry.path()) {
                    if !scan.linked.insert(identity) {
                        continue;
                    }
                }
            }
            let extension = name.rsplit_once('.').map(|(_, ext)| ext).unwrap_or("");
            let written: Vec<&str> = folders.iter().map(String::as_str).collect();
            let (category, depth) = categorize(&parts, &written, extension);
            let listed = root.join(written[..depth].iter().collect::<PathBuf>());

            let tally = scan.tallies.entry(category).or_default();
            tally.bytes += size;
            tally.files += 1;
            *tally.folders.entry(listed.to_string_lossy().into_owned()).or_default() += size;
            tally.add_file(size, || entry.path().to_string_lossy().into_owned());
            scan.files += 1;
            scan.bytes += size;
        }

        if last_report.elapsed() >= PROGRESS_EVERY {
            last_report = Instant::now();
            if !on_progress(scan.files, scan.bytes) {
                return None;
            }
        }
    }
    Some(scan)
}

fn biggest(folders: HashMap<String, u64>) -> Vec<StorageFolder> {
    let mut heap = BinaryHeap::new();
    for (path, bytes) in folders {
        heap.push(Reverse((bytes, path)));
        if heap.len() > TOP_PER_CATEGORY {
            heap.pop();
        }
    }
    largest_first(heap)
}

fn largest_first(heap: BinaryHeap<Reverse<(u64, String)>>) -> Vec<StorageFolder> {
    let mut top: Vec<StorageFolder> = heap.into_iter().map(|Reverse((bytes, path))| StorageFolder { path, bytes }).collect();
    top.sort_by(|a, b| b.bytes.cmp(&a.bytes));
    top
}

#[cfg(windows)]
fn drive_space(root: &Path) -> Option<(u64, u64)> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let wide: Vec<u16> = root.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    let (mut free_to_caller, mut total, mut free) = (0u64, 0u64, 0u64);
    let ok = unsafe { GetDiskFreeSpaceExW(wide.as_ptr(), &mut free_to_caller, &mut total, &mut free) };
    (ok != 0).then_some((total, total.saturating_sub(free)))
}

#[cfg(not(windows))]
fn drive_space(_root: &Path) -> Option<(u64, u64)> {
    None
}

/// Is this the top of the drive Windows is on?
fn is_system_drive(root: &Path) -> bool {
    let drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into()).to_lowercase();
    let root = root.to_string_lossy().to_lowercase();
    root.trim_end_matches(['\\', '/']) == drive
}

fn build_report(root: &Path, scan: Scan, total: u64, used: u64, seconds: f64) -> StorageReport {
    let mut tallies = scan.tallies;
    let categories = Category::ALL
        .iter()
        .map(|category| {
            let tally = tallies.remove(category).unwrap_or_default();
            StorageCategory {
                id: category.id(),
                bytes: tally.bytes,
                files: tally.files,
                top: biggest(tally.folders),
                top_files: largest_first(tally.big_files),
            }
        })
        .collect();
    StorageReport {
        root: root.to_string_lossy().into_owned(),
        total,
        used,
        // Compressed files take less room than their size, so this can't go below nothing.
        system: used.saturating_sub(scan.bytes),
        files: scan.files,
        unreadable: scan.unreadable,
        overcounted: scan.bytes.saturating_sub(used),
        seconds,
        categories,
    }
}

/// Add up what a drive's space is used for. Runs away from the app's other work and
/// reports its progress as it goes, and can be stopped with `storage_cancel`.
#[tauri::command]
pub async fn storage_scan(app: AppHandle, root: String, scan_id: String) -> Result<Option<StorageReport>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let root = PathBuf::from(&root);
        let (total, used) = drive_space(&root).ok_or_else(|| format!("Couldn't read the size of {}", root.display()))?;
        let started = Instant::now();
        let scan = walk(&root, is_system_drive(&root), |files, bytes| {
            let _ = app.emit(EVENT_PROGRESS, Progress { scan_id: &scan_id, files, bytes });
            !is_cancelled(&scan_id)
        });
        if let Ok(mut set) = cancelled_scans().lock() {
            set.remove(&scan_id);
        }
        Ok(scan.map(|scan| build_report(&root, scan, total, used, started.elapsed().as_secs_f64())))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn storage_cancel(scan_id: String) {
    if let Ok(mut set) = cancelled_scans().lock() {
        set.insert(scan_id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sort(path: &str, extension: &str) -> (Category, String) {
        let folders: Vec<&str> = path.split('\\').filter(|part| !part.is_empty()).collect();
        let parts: Vec<String> = folders.iter().map(|part| part.to_lowercase()).collect();
        let (category, depth) = categorize(&parts, &folders, extension);
        (category, folders[..depth].join("\\"))
    }

    #[test]
    fn games_are_listed_by_the_game_even_inside_program_files() {
        let (category, folder) = sort(r"Program Files (x86)\Steam\steamapps\common\Portal 2\bin", "dll");
        assert_eq!((category, folder.as_str()), (Category::Games, r"Program Files (x86)\Steam\steamapps\common\Portal 2"));
        assert_eq!(sort(r"XboxGames\Forza\Content", "pak").0, Category::Games);
    }

    #[test]
    fn programs_are_listed_by_the_program() {
        let (category, folder) = sort(r"Program Files\Docker\Docker\resources", "exe");
        assert_eq!((category, folder.as_str()), (Category::Apps, r"Program Files\Docker"));
        assert_eq!(sort(r"Users\me\AppData\Local\Programs\Zed", "exe").0, Category::Apps);
    }

    #[test]
    fn tool_folders_are_developer_files_wherever_they_are() {
        let (category, folder) = sort(r"Users\me\code\app\node_modules\react\cjs", "js");
        assert_eq!((category, folder.as_str()), (Category::Developer, r"Users\me\code\app\node_modules"));
        assert_eq!(sort(r"Users\me\code\app\src", "rs").0, Category::Developer);
    }

    #[test]
    fn everything_else_goes_by_its_type() {
        assert_eq!(sort(r"Users\me\Pictures\Trip", "heic"), (Category::Photos, r"Users\me\Pictures\Trip".into()));
        assert_eq!(sort(r"Users\me\Videos", "mkv").0, Category::Videos);
        assert_eq!(sort(r"Users\me\Music", "flac").0, Category::Music);
        assert_eq!(sort(r"Users\me\Documents", "pdf").0, Category::Documents);
        assert_eq!(sort(r"Users\me\Downloads", "zip").0, Category::Other);
        assert_eq!(sort(r"$Recycle.Bin\S-1-5-21", "jpg").0, Category::RecycleBin);
    }

    #[test]
    fn cancelling_one_drive_leaves_the_others_scanning() {
        storage_cancel("drive-d".into());
        assert!(is_cancelled("drive-d"));
        assert!(!is_cancelled("drive-c"));
        cancelled_scans().lock().unwrap().remove("drive-d");
    }

    #[test]
    fn two_drives_can_be_walked_at_once() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let (a, b) = (root.clone(), root.clone());
        let first = std::thread::spawn(move || walk(&a, false, |_, _| true).unwrap().files);
        let second = std::thread::spawn(move || walk(&b, false, |_, _| true).unwrap().files);
        let (first, second) = (first.join().unwrap(), second.join().unwrap());
        assert!(first > 0);
        assert_eq!(first, second);
    }

    #[test]
    fn a_walk_counts_files_and_leaves_out_the_system() {
        let root = std::env::temp_dir().join(format!("dev-toolkit-storage-test-{}", uuid::Uuid::new_v4()));
        let write = |path: &str, size: usize| {
            let full = root.join(path);
            std::fs::create_dir_all(full.parent().unwrap()).unwrap();
            std::fs::write(full, vec![0u8; size]).unwrap();
        };
        write(r"Users\me\Pictures\a.jpg", 300);
        write(r"Users\me\Pictures\b.png", 200);
        write(r"Users\me\Videos\c.mp4", 1000);
        write(r"Windows\System32\kernel.dll", 5000);
        write("pagefile.sys", 4000);

        let scan = walk(&root, true, |_, _| true).unwrap();
        assert_eq!((scan.files, scan.bytes), (3, 1500));
        assert_eq!(scan.tallies[&Category::Photos].bytes, 500);

        let report = build_report(&root, scan, 100_000, 10_500, 0.0);
        assert_eq!(report.system, 9_000);
        let photos = report.categories.iter().find(|c| c.id == "photos").unwrap();
        assert_eq!(photos.top[0].path, root.join(r"Users\me\Pictures").to_string_lossy());

        let everything = walk(&root, false, |_, _| true).unwrap();
        assert_eq!(everything.files, 5);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn the_biggest_files_are_listed_and_overcounting_is_reported() {
        let root = std::env::temp_dir().join(format!("dev-toolkit-storage-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(root.join("stuff")).unwrap();
        for (i, size) in [10usize, 50, 30].iter().enumerate() {
            std::fs::write(root.join("stuff").join(format!("{i}.bin")), vec![0u8; *size]).unwrap();
        }
        let scan = walk(&root, false, |_, _| true).unwrap();
        let report = build_report(&root, scan, 1_000, 40, 0.0);
        let other = report.categories.iter().find(|c| c.id == "other").unwrap();
        let sizes: Vec<u64> = other.top_files.iter().map(|f| f.bytes).collect();
        assert_eq!(sizes, vec![50, 30, 10]);
        assert!(other.top_files[0].path.ends_with("1.bin"));
        assert_eq!((report.system, report.overcounted), (0, 50));
        std::fs::remove_dir_all(root).unwrap();
    }
}

#[cfg(all(test, windows))]
mod real_tests {
    use super::*;

    #[test]
    fn the_drive_size_comes_from_windows() {
        let (total, used) = drive_space(Path::new("C:\\")).unwrap();
        assert!(total > 0 && used > 0 && used <= total);
        assert!(is_system_drive(Path::new("C:\\")));
    }

    #[test]
    fn a_hard_linked_file_is_counted_once() {
        let root = std::env::temp_dir().join(format!("dev-toolkit-storage-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(root.join("a")).unwrap();
        std::fs::create_dir_all(root.join("b")).unwrap();
        std::fs::write(root.join("a").join("big.bin"), vec![1u8; 2 * 1024 * 1024]).unwrap();
        std::fs::hard_link(root.join("a").join("big.bin"), root.join("b").join("big.bin")).unwrap();
        std::fs::write(root.join("b").join("small.bin"), vec![1u8; 100]).unwrap();
        let scan = walk(&root, false, |_, _| true).unwrap();
        assert_eq!((scan.files, scan.bytes), (2, 2 * 1024 * 1024 + 100));
        std::fs::remove_dir_all(root).unwrap();
    }

    /// A real folder, small enough to be quick: this project's own Rust code.
    #[test]
    fn a_real_folder_is_counted() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let scan = walk(&root, false, |_, _| true).unwrap();
        let code = &scan.tallies[&Category::Developer];
        assert!(code.files > 10 && code.bytes > 10_000, "{} files, {} bytes", code.files, code.bytes);
        assert_eq!(scan.unreadable, 0);
    }
}
