import { clipboard } from '$lib/stores/clipboardStore';
import { isAudioFile } from './fileUtils';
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
        { label: 'Open with Default App', action: 'open_default' },
        { label: 'SEPARATOR', action: '' },
        { label: 'Cut', action: 'cut', shortcut: 'Ctrl+X' },
        { label: 'Copy', action: 'copy', shortcut: 'Ctrl+C' },
        { label: 'Paste Into', action: 'paste_into', disabled: !hasClipboard, shortcut: 'Ctrl+V' },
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
        { label: 'Open with Default App', action: 'open_default' },
        { label: 'SEPARATOR', action: '' },
        { label: 'Cut', action: 'cut', shortcut: 'Ctrl+X' },
        { label: 'Copy', action: 'copy', shortcut: 'Ctrl+C' },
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
      { label: 'Refresh', action: 'refresh', shortcut: 'F5' },
    ];
  }
}