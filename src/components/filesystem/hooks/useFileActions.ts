import { invoke } from '@tauri-apps/api/core';
import { pinnedItems } from '$lib/stores/pinnedStore';
import { playlists } from '$lib/stores/playlistStore';
import { get } from 'svelte/store';
import { openFileInEditor } from '$lib/stores/editorStore';
import { currentView } from '$lib/stores/viewStore';
import { isAudioFile, isImageFile, isPdfFile, isVideoFile, joinPath } from './fileUtils';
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
    playlists.renamed(oldPath, newName);
    directoryCache.invalidate(currentPath);
    await reloadFn(currentPath, newName, true);
  } catch (err) {
    alert('Rename failed: ' + err);
  }
}