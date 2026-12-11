import { invoke } from '@tauri-apps/api/core';
import { pinnedItems } from '$lib/stores/pinnedStore';
import { savedCommands } from '$lib/stores/savedCommandStore';
import { playlists } from '$lib/stores/playlistStore';
import { get } from 'svelte/store';
import { openFileInEditor } from '$lib/stores/editorStore';
import { currentView } from '$lib/stores/viewStore';
import { fileDragDrop } from './useFileDragDrop';
import { RECYCLE_BIN, folderName, isAudioFile, isImageFile, isPdfFile, isSamePath, isVideoFile, joinPath, parentPath } from './fileUtils';
import { confirmAction, showMessage } from '$lib/utils/confirmDialog';
import { openWithApps, type App, type OpenWithItem } from '$lib/stores/openWithStore';
import { clearSearch } from '$lib/stores/fileSearchStore';
import { activeTab, fileTabs, fileToShow } from '$lib/stores/fileTabStore';
import { openMediaInNewWindow } from '$lib/utils/openMediaWindow';
import { directoryCache } from '$lib/stores/directoryCacheStore';
import { explorerRecentFiles } from '$lib/stores/recentFileStore';
import { settings } from '$lib/stores/settingsStore';
import { markSeen } from '$lib/stores/gitDecorationStore';
/** Add a file to the Explorer side bar's Recent list, and clear its Git dot (you've seen it). */
export function rememberOpened(file: { path: string; name: string }) {
  explorerRecentFiles.addFile(file.path, file.name);
  markSeen([file.path]);
}

/** Open a file the way double-click does, based on the "Double-click Action" setting. */
export async function openWithDoubleClickAction(file: any) {
  switch (get(settings).fileDoubleClickAction) {
    case 'preview':
      openInPreview(file);
      break;
    case 'editor':
      // Pictures, videos, sounds and PDFs go to the viewer instead.
      if (await canOpenInEditor(file)) await openInEditor(file);
      else openFile(file);
      break;
    case 'open':
    default:
      openFile(file);
      break;
  }
}

/** Whether the text editor can open a file, going by what's in it. */
export async function canOpenInEditor(file: { path: string; name: string }): Promise<boolean> {
  // What's in some of them is text, but not anything that could be read or changed.
  if (isPdfFile(file.name)) return false;
  // For a file that can't be looked into, or not quickly (a slow network drive, say).
  const guess = /\.svg$/i.test(file.name) || !(isImageFile(file.name) || isVideoFile(file.name) || isAudioFile(file.name));
  const slow = new Promise<null>((resolve) => setTimeout(() => resolve(null), 250));
  const check = invoke<boolean | null>('is_text_file', { path: file.path }).catch(() => null);
  return (await Promise.race([check, slow])) ?? guess;
}

/** Opens a file or folder in an app from the Open With window. */
export async function openInApp(app: App, item: OpenWithItem) {
  try {
    await invoke('open_with_app', { app: app.path, path: item.path });
    if (item.is_dir) openWithApps.setLast(app);
    else rememberOpened(item);
  } catch (e) {
    showMessage(String(e), { title: `Couldn't open it in ${app.name}` });
  }
}

/** Opens a file in one of the apps that Windows has for its type. */
export async function openInFileApp(app: { id: string; name: string }, item: OpenWithItem) {
  try {
    await invoke('open_with_file_app', { id: app.id, path: item.path });
    rememberOpened(item);
  } catch (e) {
    showMessage(String(e), { title: `Couldn't open it in ${app.name}` });
  }
}

/** Opens a folder in the app that the last one was opened in, which the menus show. */
export function openInLastApp(folder: string) {
  const { last } = get(openWithApps);
  if (last) openInApp(last, { path: folder, name: folderName(folder), is_dir: true });
}

export async function openWithDefaultApp(file: { path: string; name: string }) {
  try {
    // In Rust: the opener plugin's permissions only let the page open web links.
    await invoke('open_with_default_app', { path: file.path });
    rememberOpened(file);
  } catch (e) {
    alert(`Failed to open with default app: ${e}`);
  }
}

export function openFile(file: any) {
  if (isImageFile(file.name)) {
    openMediaInNewWindow(file.path, file.name, 'image');
    rememberOpened(file);
  } else if (isVideoFile(file.name)) {
    openMediaInNewWindow(file.path, file.name, 'video');
    rememberOpened(file);
  } else if (isAudioFile(file.name)) {
    openMediaInNewWindow(file.path, file.name, 'audio');
    rememberOpened(file);
  } else if (isPdfFile(file.name)) {
    openMediaInNewWindow(file.path, file.name, 'pdf');
    rememberOpened(file);
  } else {
    openInEditor(file);
  }
}

export function openInPreview(file: any) {
  openFile(file);
}

export async function openInEditor(file: any) {
  try {
    await openFileInEditor(file.path, file.name);
    currentView.set('editor');
    rememberOpened(file);
  } catch (err) {
    alert(`Failed to open file: ${err}`);
  }
}

/** Goes to the folder something is in, with it selected. */
export function showInFolder(path: string) {
  // Or a search could be hiding it.
  clearSearch();
  fileToShow.set(path);
  const folder = parentPath(path);
  if (!isSamePath(folder, get(activeTab)?.path ?? '')) fileTabs.updateActivePath(folder);
}

/**
 * Shows what's in a folder now, if it's the one on screen. For changes made outside of
 * the main view, which is told to with an event. The Recycle Bin gets what's deleted.
 */
export async function refreshIfShown(folder: string) {
  const shown = get(activeTab)?.path ?? '';
  if (shown === RECYCLE_BIN || isSamePath(shown, folder)) window.dispatchEvent(new CustomEvent('force-file-refresh'));
}

export async function deleteFiles(
  filesToDelete: string[],
  currentPath: string,
  reloadFn: (path: string, target: string | null, force: boolean) => Promise<void>
) {
  if (filesToDelete.length === 0) return;

  // No confirmation: items go to the Recycle Bin (see delete_item in files.rs),
  // so a mistake can be undone from there.

  // Delete each item on its own so one failure doesn't stop the rest,
  // and always refresh afterwards so the view matches what's on disk.
  const failures: string[] = [];
  for (const fileName of filesToDelete) {
    try {
      await invoke('delete_item', { path: joinPath(currentPath, fileName) });
      pinnedItems.deleted(joinPath(currentPath, fileName));
      playlists.deleted(joinPath(currentPath, fileName));
      fileTabs.deleted(joinPath(currentPath, fileName));
    } catch (err) {
      failures.push(`${fileName}: ${err}`);
    }
  }

  directoryCache.invalidate(currentPath);
  await reloadFn(currentPath, null, true);

  if (failures.length > 0) {
    alert('Could not delete:\n' + failures.join('\n'));
  }
}

/** Deletes what's being dragged out of a folder, when it's let go over the Recycle Bin. */
export async function deleteDragged(folder: string | undefined) {
  const names = get(fileDragDrop).draggedFiles;
  fileDragDrop.handleDragEnd();
  if (!folder) return;
  await deleteFiles(names, folder, async () => {
    window.dispatchEvent(new CustomEvent('force-file-refresh'));
  });
}

/** Deletes everything in the Recycle Bin for good, after asking. */
export async function emptyRecycleBin() {
  const title = 'Empty Recycle Bin';
  try {
    const items = await invoke<{ id: string }[]>('recycle_bin_list');
    if (!items.length) return void showMessage('The Recycle Bin is already empty.', { title });
    const what = items.length === 1 ? 'the 1 item' : `all ${items.length} items`;
    const sure = await confirmAction(`Delete ${what} in the Recycle Bin for good?\n\nThis can't be undone.`, { title, confirm: 'Empty', danger: true });
    if (!sure) return;
    const problems = await invoke<string[]>('recycle_bin_delete', { ids: items.map((item) => item.id) });
    if (problems.length) showMessage(problems.join('\n'), { title: "Some things couldn't be deleted" });
  } catch (err) {
    showMessage(String(err), { title: "The Recycle Bin couldn't be emptied" });
  }
  refreshIfShown(RECYCLE_BIN);
}

export async function createItem(
  type: 'folder' | 'file',
  name: string,
  currentPath: string,
  reloadFn: (path: string, target: string | null, force: boolean) => Promise<void>
) {
  if (!name || !currentPath) return;

  try {
    const existingFiles = await invoke<any[]>('read_directory', { path: currentPath });
    let finalName = name;

    if (existingFiles.some(f => f.name === name)) {
      let counter = 1;
      const ext = name.includes('.') ? '.' + name.split('.').pop() : '';
      const baseName = ext && type === 'file' ? name.slice(0, -ext.length) : name;

      while (existingFiles.some(f => f.name === finalName)) {
        finalName = type === 'file' && ext
          ? `${baseName} (${counter})${ext}`
          : `${baseName} (${counter})`;
        counter++;
      }
    }

    // The Rust commands take the parent folder and the new name separately
    // (see create_directory / create_file in files.rs).
    if (type === 'folder') {
      await invoke('create_directory', { path: currentPath, name: finalName });
    } else {
      await invoke('create_file', { path: currentPath, name: finalName });
    }

    directoryCache.invalidate(currentPath);
    await reloadFn(currentPath, finalName, true);
  } catch (err) {
    alert(`Error creating ${type}: ${err}`);
  }
}

export async function renameFile(
  oldName: string,
  newName: string,
  currentPath: string,
  reloadFn: (path: string, target: string | null, force: boolean) => Promise<void>
) {
  if (!newName || newName === oldName) return;

  const oldPath = joinPath(currentPath, oldName);

  try {
    await invoke('rename_item', { path: oldPath, newName });
    pinnedItems.renamed(oldPath, newName);
    savedCommands.renamed(oldPath, newName);
    playlists.renamed(oldPath, newName);
    fileTabs.renamed(oldPath, joinPath(currentPath, newName));
    directoryCache.invalidate(currentPath);
    await reloadFn(currentPath, newName, true);
  } catch (err) {
    alert('Rename failed: ' + err);
  }
}