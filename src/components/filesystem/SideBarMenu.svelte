<script lang="ts">
  // The right-click menu of both side bars: what the main view's has, for what's in the side bar.
  import type { Writable } from 'svelte/store';
  import { clipboard } from '$lib/stores/clipboardStore';
  import { fileTabs } from '$lib/stores/fileTabStore';
  import { decorationFor, gitDecorations, markSeen } from '$lib/stores/gitDecorationStore';
  import { openWithItem } from '$lib/stores/openWithStore';
  import { pinnedItems } from '$lib/stores/pinnedStore';
  import { openTerminalIn } from '$lib/stores/terminalStore';
  import { currentView } from '$lib/stores/viewStore';
  import AddToPlaylist from '../media/AddToPlaylist.svelte';
  import ContextMenu from '../ui/ContextMenu.svelte';
  import FileDetailsModal from './FileDetailsModal.svelte';
  import { parentPath } from './hooks/fileUtils';
  import { SEPARATOR, type OwnOption, type SideBarItem } from './hooks/sideBarMenu';
  import { copyPaths, pasteFiles } from './hooks/useClipboardActions';
  import { getMenuOptions } from './hooks/useContextMenu';
  import { canOpenInEditor, deleteFiles, openFile, openInEditor, openInLastApp, refreshIfShown, showInFolder } from './hooks/useFileActions';

  let { target, renaming }: {
    /** What the menu is open for. */
    target: Writable<SideBarItem | null>;
    /** For the tree, the only place where things can be renamed. */
    renaming?: Writable<string | null>;
  } = $props();

  let menu = $state.raw<{ x: number; y: number; options: OwnOption[] } | null>(null);
  let details = $state.raw<SideBarItem | null>(null);
  let song = $state.raw<SideBarItem | null>(null);

  // A drive can't be moved, renamed or deleted, and places like Desktop shouldn't be. Recent and
  // Pinned only point to things, so Delete there could be mistaken for taking them off the list.
  const LEFT_OUT: Record<SideBarItem['kind'], string[]> = {
    drive: ['cut', 'copy', 'rename', 'delete'],
    recent: ['cut', 'rename', 'delete'],
    pin: ['cut', 'rename', 'delete'],
    place: ['cut', 'copy', 'rename', 'delete', 'toggle_pin'],
    playlist: [],
    tree: [],
  };

  let openings = 0;

  /** For a file or folder. `own` are options to add at the end. */
  export async function open(event: MouseEvent, item: SideBarItem, own: OwnOption[] = []) {
    event.preventDefault();
    event.stopPropagation();
    const { clientX: x, clientY: y } = event;
    const opening = ++openings;
    menu = null;
    $target = item;
    // The menu waits for this, so that its options don't move once it's open.
    const canEdit = !item.is_dir && (await canOpenInEditor(item));
    // Something else was right-clicked in the meantime.
    if (opening !== openings) return;
    menu = { x, y, options: optionsFor(item, canEdit, own) };
  }

  /** For anything else, or the empty space, with only its own options. */
  export function openOther(event: MouseEvent, options: OwnOption[], item: SideBarItem | null = null) {
    event.preventDefault();
    event.stopPropagation();
    openings++;
    $target = item;
    menu = { x: event.clientX, y: event.clientY, options };
  }

  function optionsFor(item: SideBarItem, canEdit: boolean, own: OwnOption[]): OwnOption[] {
    const hasGitDot = item.kind === 'tree' && !!decorationFor($gitDecorations, item.path, item.name);
    const options: OwnOption[] = getMenuOptions(item.name, [item], hasGitDot, '', canEdit)
      .filter((option) => !LEFT_OUT[item.kind].includes(option.action))
      // The keys are for what's selected in the main view.
      .map(({ shortcut, ...option }) => option);
    if (!item.is_dir) {
      options.splice(options.findIndex((option) => option.label === 'SEPARATOR'), 0, { label: 'Show in Folder', action: 'show' });
    } else if ($currentView !== 'files') {
      // The terminal has this side bar too.
      options[0].label = 'Open in File Manager';
    }
    if (own.length) options.push(SEPARATOR, ...own);
    // Without the lines that have nothing between them anymore.
    return options.filter((option, i) => option.label !== 'SEPARATOR' || options[i - 1]?.label !== 'SEPARATOR');
  }

  function close() {
    openings++;
    menu = null;
    $target = null;
  }

  async function act(action: string) {
    const item = $target;
    const run = menu?.options.find((option) => option.action === action)?.run;
    close();
    if (run) return run();
    if (!item) return;
    const { path, name, is_dir } = item;
    const folder = parentPath(path);

    if (action === 'open' && is_dir) {
      fileTabs.updateActivePath(path);
      $currentView = 'files';
    } else if (action === 'open') openFile(item);
    else if (action === 'open_new_tab') {
      fileTabs.addTab(path);
      $currentView = 'files';
    } else if (action === 'open_terminal') openTerminalIn(path);
    else if (action === 'open_in_editor') openInEditor(item);
    else if (action === 'open_with') $openWithItem = item;
    else if (action === 'open_in_last_app') openInLastApp(path);
    else if (action === 'show') {
      showInFolder(path);
      $currentView = 'files';
    } else if (action === 'toggle_pin') pinnedItems.toggle(path, is_dir);
    else if (action === 'add_to_playlist') song = item;
    else if (action === 'cut') clipboard.cut([path], [name], folder);
    else if (action === 'copy') clipboard.copy([path], [name], folder);
    else if (action === 'paste_into') {
      // Cut files are also gone from where they were.
      const from = clipboard.getState().sourcePath;
      await pasteFiles(path);
      refreshIfShown(path);
      refreshIfShown(from);
    } else if (action === 'copy_path') copyPaths([path]);
    else if (action === 'rename') renaming?.set(path);
    else if (action === 'delete') deleteFiles([name], folder, refreshIfShown);
    else if (action === 'mark_seen') markSeen([path]);
    else if (action === 'details') details = item;
  }
</script>

{#if menu}
  {#key menu}
    <ContextMenu x={menu.x} y={menu.y} options={menu.options} onclose={close} onclick={act} />
  {/key}
{/if}

{#if song}
  <AddToPlaylist songs={[{ path: song.path, name: song.name }]} onclose={() => (song = null)} />
{/if}

<FileDetailsModal
  open={!!details}
  filePath={details?.path ?? ''}
  fileName={details?.name ?? ''}
  isDir={details?.is_dir ?? false}
  onclose={() => (details = null)}
/>
