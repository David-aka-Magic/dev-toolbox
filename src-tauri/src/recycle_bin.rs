//! The Recycle Bin in the file manager: what's in it, putting things back and deleting
//! them for good. Things get into it through `delete_item` in files.rs.

use serde::Serialize;
use std::collections::HashSet;
use std::path::Path;
use trash::{os_limited, TrashItem};

#[derive(Serialize)]
pub struct RecycledItem {
    /// Where Windows keeps it while it's in the bin. Also what it's told apart by.
    id: String,
    name: String,
    /// The folder it was deleted from.
    folder: String,
    is_dir: bool,
    /// Not known for folders.
    size: Option<u64>,
    /// In seconds since 1970.
    deleted: i64,
}

fn id_of(item: &TrashItem) -> String {
    item.id.to_string_lossy().into_owned()
}

fn list() -> Result<Vec<RecycledItem>, String> {
    let mut items: Vec<_> = os_limited::list()
        .map_err(|e| e.to_string())?
        .into_iter()
        .map(|item| {
            let meta = std::fs::metadata(&item.id).ok();
            RecycledItem {
                id: id_of(&item),
                name: item.name.to_string_lossy().into_owned(),
                folder: item.original_parent.to_string_lossy().into_owned(),
                is_dir: meta.as_ref().is_some_and(|m| m.is_dir()),
                size: meta.filter(|m| !m.is_dir()).map(|m| m.len()),
                deleted: item.time_deleted,
            }
        })
        .collect();
    items.sort_by_key(|item| std::cmp::Reverse(item.deleted));
    Ok(items)
}

/// The items with these ids that are really in the bin. Looked up again, rather than taken
/// from the page, so nothing outside the bin can ever be deleted for good here.
fn find(ids: Vec<String>) -> Result<Vec<TrashItem>, String> {
    let wanted: HashSet<String> = ids.into_iter().collect();
    let all = os_limited::list().map_err(|e| e.to_string())?;
    Ok(all.into_iter().filter(|item| wanted.contains(&id_of(item))).collect())
}

fn restore_one(item: TrashItem) -> Result<(), String> {
    let path = item.original_path();
    // Never over something that has taken its place since.
    if path.exists() {
        return Err(format!("there is already something with that name in {}", item.original_parent.display()));
    }
    // The folder it was in may have been deleted as well.
    std::fs::create_dir_all(&item.original_parent).map_err(|e| e.to_string())?;
    os_limited::restore_all([item]).map_err(|e| e.to_string())?;
    // Windows can give up on it without calling that an error.
    if path.exists() { Ok(()) } else { Err("Windows didn't put it back".into()) }
}

/// One at a time, so that one that can't be put back doesn't stop the rest. Returns what went wrong.
fn restore(ids: Vec<String>) -> Result<Vec<String>, String> {
    Ok(find(ids)?
        .into_iter()
        .filter_map(|item| {
            let name = item.name.to_string_lossy().into_owned();
            restore_one(item).err().map(|e| format!("{name}: {e}"))
        })
        .collect())
}

/// Returns what went wrong.
fn purge(ids: Vec<String>) -> Result<Vec<String>, String> {
    let items = find(ids)?;
    // All together, as a full bin would take very long one by one.
    let result = os_limited::purge_all(&items);
    let left: Vec<_> = items.iter().filter(|item| Path::new(&item.id).exists()).collect();
    if left.is_empty() {
        return Ok(Vec::new());
    }
    let reason = result.err().map_or("it may be in use".to_string(), |e| e.to_string());
    Ok(left.iter().map(|item| format!("{}: {reason}", item.name.to_string_lossy())).collect())
}

async fn blocking<T: Send + 'static>(work: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
    tokio::task::spawn_blocking(work).await.map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn recycle_bin_list() -> Result<Vec<RecycledItem>, String> {
    blocking(list).await
}

#[tauri::command]
pub async fn recycle_bin_restore(ids: Vec<String>) -> Result<Vec<String>, String> {
    blocking(move || restore(ids)).await
}

#[tauri::command]
pub async fn recycle_bin_delete(ids: Vec<String>) -> Result<Vec<String>, String> {
    blocking(move || purge(ids)).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    /// A folder of its own, so only what the test made is ever touched in the real bin.
    fn folder() -> PathBuf {
        let folder = std::env::temp_dir().join(format!("dev-toolkit-bin-test-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&folder).unwrap();
        // Windows may know the temp folder by a short name.
        PathBuf::from(plain(&fs::canonicalize(folder).unwrap()))
    }

    fn plain(path: &Path) -> String {
        path.to_string_lossy().trim_start_matches(r"\\?\").to_string()
    }

    fn in_bin(folder: &Path) -> Vec<RecycledItem> {
        let folder = folder.to_string_lossy().to_lowercase();
        list().unwrap().into_iter().filter(|item| item.folder.to_lowercase() == folder).collect()
    }

    #[test]
    fn things_can_be_put_back_or_deleted_for_good() {
        let folder = folder();
        fs::write(folder.join("note.txt"), "12345").unwrap();
        fs::create_dir(folder.join("Photos")).unwrap();
        fs::write(folder.join("Photos").join("a.txt"), "a").unwrap();
        trash::delete(folder.join("note.txt")).unwrap();
        trash::delete(folder.join("Photos")).unwrap();

        let items = in_bin(&folder);
        assert_eq!(items.len(), 2);
        let note = items.iter().find(|i| i.name == "note.txt").unwrap();
        let photos = items.iter().find(|i| i.name == "Photos").unwrap();
        assert_eq!((note.is_dir, note.size), (false, Some(5)));
        assert_eq!((photos.is_dir, photos.size), (true, None));

        // Something else has its name now, which is left alone.
        fs::write(folder.join("note.txt"), "new").unwrap();
        assert_eq!(restore(vec![note.id.clone()]).unwrap().len(), 1);
        assert_eq!(fs::read_to_string(folder.join("note.txt")).unwrap(), "new");

        // Even when the folder it was in is gone.
        fs::remove_dir_all(&folder).unwrap();
        assert!(restore(vec![note.id.clone(), photos.id.clone()]).unwrap().is_empty());
        assert_eq!(fs::read_to_string(folder.join("note.txt")).unwrap(), "12345");
        assert_eq!(fs::read_to_string(folder.join("Photos").join("a.txt")).unwrap(), "a");

        // Only what's in the bin can be deleted for good.
        assert!(purge(vec![folder.join("note.txt").to_string_lossy().into_owned()]).unwrap().is_empty());
        assert!(folder.join("note.txt").exists());

        trash::delete(folder.join("note.txt")).unwrap();
        trash::delete(folder.join("Photos")).unwrap();
        let ids: Vec<_> = in_bin(&folder).into_iter().map(|i| i.id).collect();
        assert_eq!(ids.len(), 2);
        assert!(purge(ids).unwrap().is_empty());
        assert!(in_bin(&folder).is_empty());
        fs::remove_dir_all(&folder).unwrap();
    }

    /// cargo test --lib bin_speed -- --ignored --nocapture
    #[test]
    #[ignore]
    fn bin_speed() {
        let start = std::time::Instant::now();
        let count = list().unwrap().len();
        println!("{count} items in {:?}", start.elapsed());
    }
}
