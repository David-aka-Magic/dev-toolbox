import { clipboard } from '$lib/stores/clipboardStore';
import { isAudioFile, isImageFile, isVideoFile } from './fileUtils';
import { get } from 'svelte/store';
import { openWithApps } from '$lib/stores/openWithStore';
import { pinnedItems } from '$lib/stores/pinnedStore';

export interface MenuOption {
  label: string;
  action: string;
  danger?: boolean;
  disabled?: boolean;
  shortcut?: string;
}

/**
 * `hasGitDot`: whether the right-clicked item (or, on empty space, anything in the
 * folder) has a Git dot. Adds the "mark as seen" option only then.
 * `canEdit`: whether the text editor can open the right-clicked file.
 */
export function getMenuOptions(
  menuTargetFile: string | null,
  files: any[],
  hasGitDot = false,
  currentPath = '',
  canEdit = true
): MenuOption[] {
  const options = baseMenuOptions(menuTargetFile, files).filter(o => canEdit || o.action !== 'open_in_editor');
  const target = menuTargetFile ? files.find(f => f.name === menuTargetFile) : null;
  const pinPath = target ? target.path : currentPath;
  if (pinPath) {
    const pinned = pinnedItems.isPinned(pinPath);
    if (target) {
      // Right after the "Open" group.
      const at = options.findIndex(o => o.label === 'SEPARATOR');
      if (!target.is_dir && isAudioFile(target.name)) {
        options.splice(at, 0, { label: 'Add to Playlist…', action: 'add_to_playlist' });
      }
      if (!target.is_dir && isImageFile(target.name)) {
        options.splice(at, 0, { label: 'Edit Picture', action: 'edit_picture' });
      }
      if (!target.is_dir && isAudioFile(target.name)) {
        options.splice(at, 0, { label: 'Edit Audio', action: 'edit_audio' });
      }
      if (!target.is_dir && isVideoFile(target.name)) {
        options.splice(at, 0, { label: 'Edit Video', action: 'edit_video' });
      }
      options.splice(at, 0, { label: pinned ? 'Unpin' : 'Pin to Sidebar', action: 'toggle_pin' });
    } else {
      options.push(
        { label: 'SEPARATOR', action: '' },
        { label: pinned ? 'Unpin This Folder' : 'Pin This Folder', action: 'toggle_pin' }
      );
    }
  }
  if (hasGitDot) {
    const label = menuTargetFile ? 'Mark Changes as Seen' : 'Mark All Changes Here as Seen';
    const action = menuTargetFile ? 'mark_seen' : 'mark_all_seen';
    options.push({ label: 'SEPARATOR', action: '' }, { label, action });
  }
  return options;
}

/** For a folder: the app the last one was opened in, if any, and choosing one. */
export function openWithOptions(label = 'Open With…'): MenuOption[] {
  const { last } = get(openWithApps);
  return [...(last ? [{ label: `Open in ${last.name}`, action: 'open_in_last_app' }] : []), { label, action: 'open_with' }];
}

function baseMenuOptions(
  menuTargetFile: string | null,
  files: any[]
): MenuOption[] {
  const clipboardState = clipboard.getState();
  const hasClipboard = clipboardState.files.length > 0;

  if (menuTargetFile) {
    const targetFile = files.find(f => f.name === menuTargetFile);

    if (targetFile?.is_dir) {
      return [
        { label: 'Open', action: 'open' },
        { label: 'Open in New Tab', action: 'open_new_tab' },
        { label: 'Open Terminal Here', action: 'open_terminal' },
        ...openWithOptions(),
        { label: 'SEPARATOR', action: '' },
        { label: 'Cut', action: 'cut', shortcut: 'Ctrl+X' },
        { label: 'Copy', action: 'copy', shortcut: 'Ctrl+C' },
        { label: 'Paste Into', action: 'paste_into', disabled: !hasClipboard, shortcut: 'Ctrl+V' },
        { label: 'Copy Path', action: 'copy_path' },
        { label: 'SEPARATOR', action: '' },
        { label: 'Rename', action: 'rename', shortcut: 'F2' },
        { label: 'Delete', action: 'delete', danger: true, shortcut: 'Del' },
        { label: 'SEPARATOR', action: '' },
        { label: 'Details', action: 'details' },
      ];
    } else {
      return [
        { label: 'Open', action: 'open' },
        { label: 'Open in Editor', action: 'open_in_editor' },
        { label: 'Open With…', action: 'open_with' },
        { label: 'SEPARATOR', action: '' },
        { label: 'Cut', action: 'cut', shortcut: 'Ctrl+X' },
        { label: 'Copy', action: 'copy', shortcut: 'Ctrl+C' },
        { label: 'Copy Path', action: 'copy_path' },
        { label: 'SEPARATOR', action: '' },
        { label: 'Rename', action: 'rename', shortcut: 'F2' },
        { label: 'Delete', action: 'delete', danger: true, shortcut: 'Del' },
        { label: 'SEPARATOR', action: '' },
        { label: 'Details', action: 'details' },
      ];
    }
  } else {
    return [
      { label: 'New Folder', action: 'new_folder' },
      { label: 'New File', action: 'new_file' },
      { label: 'SEPARATOR', action: '' },
      { label: 'Paste', action: 'paste', disabled: !hasClipboard, shortcut: 'Ctrl+V' },
      { label: 'SEPARATOR', action: '' },
      { label: 'Open Terminal Here', action: 'open_terminal' },
      ...openWithOptions('Open This Folder With…'),
      { label: 'Copy Path of This Folder', action: 'copy_path' },
      { label: 'Refresh', action: 'refresh', shortcut: 'F5' },
    ];
  }
}