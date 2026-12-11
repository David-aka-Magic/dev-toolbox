<script lang="ts">
  // The side bar on the left of the file manager, with places to go straight to. The one
  // on the right (FileNavigator) is for looking around in the drives.
  import { fileTabs, activeTab } from '$lib/stores/fileTabStore';
  import { pinnedItems, type PinnedItem } from '$lib/stores/pinnedStore';
  import { places } from '$lib/stores/placesStore';
  import { playlists, type Playlist } from '$lib/stores/playlistStore';
  import { settings } from '$lib/stores/settingsStore';
  import { SIDEBAR_WIDTH, sidebarSections, type SidebarSection } from '$lib/stores/sidebarSectionStore';
  import { confirmAction } from '$lib/utils/confirmDialog';
  import { openPlaylist } from '$lib/utils/openMediaWindow';
  import { writable } from 'svelte/store';
  import FileIcon from '../ui/FileIcon.svelte';
  import SideBarMenu from './SideBarMenu.svelte';
  import { RECYCLE_BIN, isSamePath, parentPath } from './hooks/fileUtils';
  import { SEPARATOR, type OwnOption, type SideBarItem } from './hooks/sideBarMenu';
  import { deleteDragged, emptyRecycleBin, openWithDoubleClickAction } from './hooks/useFileActions';
  import { fileDragDrop } from './hooks/useFileDragDrop';

  // Outlines on the same 16 by 16 grid as the file icons.
  const PLACE_ICONS: Record<string, string> = {
    desktop: '<rect x="1.5" y="2.5" width="13" height="8.5" rx="1.5"/><path d="M8 11v3M5 14h6"/>',
    downloads: '<path d="M8 2v8M4.5 7 8 10.5 11.5 7M2.5 13.5h11"/>',
    documents: '<path d="M4 1.5h5.5l3 3v10H4zM9.5 1.5v3h3M6 8h4.5M6 11h4.5"/>',
    pictures: '<rect x="1.5" y="2.5" width="13" height="11" rx="1.5"/><circle cx="5.2" cy="6" r="1.2"/><path d="m2 12 4-3.5 2.5 2 2.5-2.5 3.5 3.5"/>',
    music: '<path d="M6 12.5V3l7.5-1.5V11"/><circle cx="4" cy="12.5" r="2"/><circle cx="11.5" cy="11" r="2"/>',
    videos: '<rect x="1.5" y="3" width="13" height="10" rx="1.5"/><path d="m6.5 5.8 3.8 2.2-3.8 2.2z"/>',
    'recycle-bin': '<path d="M2.5 4h11M6 4V2h4v2M4 4l.7 10.5h6.6L12 4M6.7 6.8v5M9.3 6.8v5"/>',
  };
  const PLAYLIST_ICON = '<path d="M2 4h8M2 8h5M2 12h5"/><circle cx="10" cy="12" r="1.8"/><path d="M11.8 12V5.5l2.7-.8"/>';

  const currentPath = $derived($activeTab?.path ?? '');
  /** The size while its edge is being dragged. It's only remembered once that's done. */
  let dragged = $state.raw<{ narrow: boolean; width: number } | null>(null);
  /** Only the icons, to leave more room for the files. */
  const narrow = $derived(dragged ? dragged.narrow : $sidebarSections.narrow);
  const width = $derived(dragged ? dragged.width : $sidebarSections.width);
  // There are no names to click when it's narrow, so nothing is closed then.
  const isOpen = (id: SidebarSection) => narrow || !$sidebarSections.closed.includes(id);

  // Pinned folders open here; pinned files show their folder.
  const openPin = (pin: PinnedItem) => fileTabs.updateActivePath(pin.is_dir ? pin.path : parentPath(pin.path));

  function openPinnedFile(pin: PinnedItem) {
    if (!pin.is_dir) openWithDoubleClickAction({ path: pin.path, name: pin.name, is_dir: false });
  }

  async function deletePlaylist(playlist: Playlist) {
    if (await confirmAction(`Delete the playlist "${playlist.name}"? The songs themselves are kept.`, { title: 'Delete Playlist', confirm: 'Delete' })) {
      playlists.remove(playlist.id);
    }
  }

  function playlistTitle(playlist: Playlist) {
    const count = playlist.songs.length;
    return count ? `Play ${playlist.name} (${count} song${count === 1 ? '' : 's'})` : `${playlist.name}: no songs in it yet`;
  }

  // ---- The right-click menu ----------------------------------------------------
  let menu: SideBarMenu;
  const menuTarget = writable<SideBarItem | null>(null);
  const hasMenu = (kind: SideBarItem['kind'], path: string) => $menuTarget?.kind === kind && $menuTarget.path === path;

  function placeMenu(e: MouseEvent, place: { path: string; name: string }) {
    const item: SideBarItem = { path: place.path, name: place.name, is_dir: true, kind: 'place' };
    if (place.path !== RECYCLE_BIN) return menu.open(e, item);
    menu.openOther(e, [
      { label: 'Open', action: 'open', run: () => fileTabs.updateActivePath(RECYCLE_BIN) },
      { label: 'Open in New Tab', action: 'open_new_tab', run: () => fileTabs.addTab(RECYCLE_BIN) },
      SEPARATOR,
      { label: 'Empty Recycle Bin', action: 'empty', danger: true, run: emptyRecycleBin },
    ], item);
  }

  function pinMenu(e: MouseEvent, pin: PinnedItem, i: number) {
    const own: OwnOption[] = [
      { label: 'Move Up', action: 'up', disabled: i === 0, run: () => pinnedItems.move(pin.path, -1) },
      { label: 'Move Down', action: 'down', disabled: i === $pinnedItems.length - 1, run: () => pinnedItems.move(pin.path, 1) },
    ];
    menu.open(e, { ...pin, kind: 'pin' }, own);
  }

  function playlistMenu(e: MouseEvent, playlist: Playlist) {
    menu.openOther(e, [
      { label: 'Play', action: 'play', disabled: !playlist.songs.length, run: () => openPlaylist(playlist) },
      SEPARATOR,
      { label: 'Delete Playlist', action: 'delete', danger: true, run: () => deletePlaylist(playlist) },
    ], { path: playlist.id, name: playlist.name, is_dir: false, kind: 'playlist' });
  }

  function emptyMenu(e: MouseEvent) {
    menu.openOther(e, [{ label: narrow ? 'Show Names' : 'Show Only Icons', action: 'narrow', run: () => sidebarSections.setNarrow(!narrow) }]);
  }

  // ---- Dragging the edge -------------------------------------------------------
  /** How wide it is with only icons. */
  const NARROW = 44;
  let nav: HTMLElement;

  /** The size for a width: only icons when there's no room for names, and never so wide that it crowds the files. */
  function sizeFor(wanted: number) {
    if (wanted < (NARROW + SIDEBAR_WIDTH.min) / 2) return { narrow: true, width: $sidebarSections.width };
    const most = Math.min(SIDEBAR_WIDTH.max, nav.parentElement!.clientWidth * 0.4);
    return { narrow: false, width: Math.round(Math.max(SIDEBAR_WIDTH.min, Math.min(most, wanted))) };
  }

  function keep(size: { narrow: boolean; width: number }) {
    if (size.narrow) sidebarSections.setNarrow(true);
    else sidebarSections.setWidth(size.width);
  }

  function startResize(e: PointerEvent) {
    if (e.button !== 0) return;
    const edge = e.currentTarget as HTMLElement;
    const startX = e.clientX;
    const startWidth = nav.offsetWidth;

    const move = (event: PointerEvent) => {
      // A click, or a hand that isn't quite still, changes nothing.
      if (!dragged && Math.abs(event.clientX - startX) < 3) return;
      dragged = sizeFor(startWidth + event.clientX - startX);
    };
    edge.setPointerCapture(e.pointerId);
    edge.addEventListener('pointermove', move);
    edge.addEventListener('lostpointercapture', () => {
      edge.removeEventListener('pointermove', move);
      if (dragged) keep(dragged);
      dragged = null;
    }, { once: true });
  }

  function resizeWithKeys(e: KeyboardEvent) {
    if (e.key !== 'ArrowLeft' && e.key !== 'ArrowRight') return;
    e.preventDefault();
    // The files have arrow keys of their own.
    e.stopPropagation();
    const wider = e.key === 'ArrowRight';
    if (narrow) {
      if (wider) sidebarSections.setWidth(SIDEBAR_WIDTH.min);
    } else if (!wider && width <= SIDEBAR_WIDTH.min) sidebarSections.setNarrow(true);
    else keep(sizeFor(Math.max(SIDEBAR_WIDTH.min, width + (wider ? 20 : -20))));
  }

  // ---- Dragging files onto the Recycle Bin -------------------------------------
  let overBin = $state(false);

  function dragOverBin(e: DragEvent) {
    if (!$fileDragDrop.draggedFile) return;
    e.preventDefault();
    e.stopPropagation();
    overBin = true;
    if (e.dataTransfer) e.dataTransfer.dropEffect = 'move';
  }

  function dropOnBin(e: DragEvent) {
    if (!$fileDragDrop.draggedFile) return;
    e.preventDefault();
    e.stopPropagation();
    overBin = false;
    deleteDragged(currentPath);
  }
</script>

{#snippet heading(id: SidebarSection)}
  {#if !narrow}
    <button class="heading" onclick={() => sidebarSections.toggle(id)} aria-expanded={isOpen(id)}>
      <svg width="10" height="10" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" class:turned={!isOpen(id)} aria-hidden="true"><polyline points="6 9 12 15 18 9"></polyline></svg>
      {id}
    </button>
  {/if}
{/snippet}

<!-- Right-clicking the empty space in it. What the button next to Back does, with the keyboard too. -->
<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<nav bind:this={nav} oncontextmenu={emptyMenu} class="shortcuts" class:narrow class:resizing={!!dragged} style:width="{narrow ? NARROW : width}px" aria-label="Shortcuts">
  <div class="list">
    <section>
      {@render heading('places')}
      {#if isOpen('places')}
        {#each $places as place (place.id)}
          {#if place.path === RECYCLE_BIN}
            <button
              class="item"
              class:active={currentPath === RECYCLE_BIN}
              class:drag-over={overBin}
              class:menu-open={hasMenu('place', place.path)}
              oncontextmenu={(e) => placeMenu(e, place)}
              onclick={() => fileTabs.updateActivePath(place.path)}
              ondragenter={dragOverBin}
              ondragover={dragOverBin}
              ondragleave={() => (overBin = false)}
              ondrop={dropOnBin}
              title="{place.name}&#10;Things you deleted, to put back or delete for good"
            >
              <svg class="icon" viewBox="0 0 16 16" aria-hidden="true">{@html PLACE_ICONS[place.id]}</svg>
              <span class="name">{place.name}</span>
            </button>
          {:else}
            <button class="item" class:active={isSamePath(currentPath, place.path)} class:menu-open={hasMenu('place', place.path)} oncontextmenu={(e) => placeMenu(e, place)} onclick={() => fileTabs.updateActivePath(place.path)} title="{place.name}&#10;{place.path}">
              <svg class="icon" viewBox="0 0 16 16" aria-hidden="true">{@html PLACE_ICONS[place.id]}</svg>
              <span class="name">{place.name}</span>
            </button>
          {/if}
        {/each}
      {/if}
    </section>

    {#if !narrow || $pinnedItems.length}
      <section>
        {@render heading('pinned')}
        {#if isOpen('pinned')}
          {#each $pinnedItems as pin, i (pin.path)}
            <div class="row" role="presentation" oncontextmenu={(e) => pinMenu(e, pin, i)}>
              <button
                class="item"
                class:menu-open={hasMenu('pin', pin.path)}
                class:active={pin.is_dir && isSamePath(currentPath, pin.path)}
                onclick={() => openPin(pin)}
                ondblclick={() => openPinnedFile(pin)}
                title={pin.is_dir ? `${pin.name}\n${pin.path}` : `${pin.name}\n${pin.path}\nClick to show in folder, double-click to open`}
              >
                <!-- With file icons turned off in Settings, there'd be nothing to see when it's narrow. -->
                <span class="icon">{#if narrow && $settings.fileIconTheme === 'none'}{pin.name.slice(0, 1).toUpperCase()}{:else}<FileIcon name={pin.name} isDir={pin.is_dir} />{/if}</span>
                <span class="name">{pin.name}</span>
              </button>
              {#if !narrow}
                <div class="actions">
                  <button disabled={i === 0} onclick={() => pinnedItems.move(pin.path, -1)} title="Move up" aria-label="Move {pin.name} up">↑</button>
                  <button disabled={i === $pinnedItems.length - 1} onclick={() => pinnedItems.move(pin.path, 1)} title="Move down" aria-label="Move {pin.name} down">↓</button>
                  <button onclick={() => pinnedItems.unpin(pin.path)} title="Unpin" aria-label="Unpin {pin.name}">✕</button>
                </div>
              {/if}
            </div>
          {:else}
            <p class="hint">Right-click a folder or file and choose Pin to Sidebar</p>
          {/each}
        {/if}
      </section>
    {/if}

    {#if $playlists.length}
      <section>
        {@render heading('playlists')}
        {#if isOpen('playlists')}
          {#each $playlists as playlist (playlist.id)}
            <div class="row" role="presentation" oncontextmenu={(e) => playlistMenu(e, playlist)}>
              <button class="item" class:menu-open={hasMenu('playlist', playlist.id)} disabled={!playlist.songs.length} onclick={() => openPlaylist(playlist)} title={playlistTitle(playlist)}>
                <svg class="icon" viewBox="0 0 16 16" aria-hidden="true">{@html PLAYLIST_ICON}</svg>
                <span class="name">{playlist.name}</span>
              </button>
              {#if !narrow}
                <div class="actions">
                  <button onclick={() => deletePlaylist(playlist)} title="Delete playlist" aria-label="Delete playlist {playlist.name}">✕</button>
                </div>
              {/if}
            </div>
          {/each}
        {/if}
      </section>
    {/if}
  </div>

  <!-- A focusable separator is a control, for resizing with the keyboard too. -->
  <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
  <div
    class="edge"
    class:active={!!dragged}
    role="separator"
    aria-orientation="vertical"
    aria-label="Resize the side bar"
    aria-valuenow={narrow ? NARROW : width}
    aria-valuemin={NARROW}
    aria-valuemax={SIDEBAR_WIDTH.max}
    tabindex="0"
    title="Drag to resize, double-click for the usual size"
    onpointerdown={startResize}
    ondblclick={() => sidebarSections.setWidth(SIDEBAR_WIDTH.usual)}
    onkeydown={resizeWithKeys}
  ></div>
</nav>

<SideBarMenu bind:this={menu} target={menuTarget} />

<style>
  .shortcuts {
    position: relative;
    display: flex;
    flex: none;
    flex-direction: column;
    box-sizing: border-box;
    /* A width from a big window doesn't crowd the files in a small one. */
    max-width: 40%;
    border-right: 1px solid var(--border);
    background: var(--bg-panel);
    color: var(--text-main);
    transition: width 0.2s cubic-bezier(0.4, 0, 0.2, 1);
  }
  /* Right under the mouse. */
  .shortcuts.resizing { transition: none; user-select: none; }

  /* Wider than the line it's on, to be easy to grab. */
  .edge {
    position: absolute;
    z-index: 5;
    top: 0;
    right: -5px;
    bottom: 0;
    width: 9px;
    outline: none;
    cursor: col-resize;
    touch-action: none;
  }
  .edge::after {
    content: '';
    position: absolute;
    top: 0;
    bottom: 0;
    left: 3px;
    width: 3px;
    background: transparent;
    transition: background-color 0.15s;
  }
  .edge:hover::after,
  .edge:focus-visible::after,
  .edge.active::after { background: var(--border-focus); }

  .list {
    flex: 1;
    min-height: 0;
    overflow: hidden auto;
    scrollbar-width: thin;
    scrollbar-color: var(--border) transparent;
  }

  section { padding: 4px; }
  section + section { border-top: 1px solid var(--border); }

  .heading {
    display: flex;
    align-items: center;
    gap: 4px;
    width: 100%;
    padding: 5px 8px;
    border: none;
    background: transparent;
    color: var(--text-main);
    font-size: 10px;
    font-weight: 600;
    letter-spacing: 0.5px;
    text-transform: uppercase;
    opacity: 0.7;
    cursor: pointer;
  }
  .heading svg { transition: transform 0.15s; }
  .heading svg.turned { transform: rotate(-90deg); }

  .row { position: relative; }

  .item {
    display: flex;
    align-items: center;
    gap: 8px;
    width: 100%;
    padding: 6px 8px;
    border: none;
    border-radius: 4px;
    background: transparent;
    color: var(--text-main);
    font-size: 13px;
    text-align: left;
    cursor: pointer;
  }
  .narrow .item { justify-content: center; padding: 8px 0; }
  .item:hover:not(:disabled) { background: var(--hover-bg); }
  .item:disabled { opacity: 0.5; cursor: default; }
  .item.active { background: rgba(59, 130, 246, 0.15); color: #3b82f6; }
  /* What the right-click menu is for */
  .item.menu-open { outline: 1px solid var(--border-focus); outline-offset: -1px; }
  .item.drag-over {
    background: rgba(59, 130, 246, 0.3);
    outline: 2px dashed #3b82f6;
    outline-offset: -2px;
  }

  .icon {
    flex: none;
    width: 16px;
    height: 16px;
    line-height: 16px;
    text-align: center;
  }
  svg.icon {
    fill: none;
    stroke: currentColor;
    stroke-linecap: round;
    stroke-linejoin: round;
  }

  .name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .narrow .name { display: none; }

  .actions {
    position: absolute;
    top: 50%;
    right: 4px;
    display: none;
    gap: 1px;
    border-radius: 4px;
    background: var(--bg-panel);
    transform: translateY(-50%);
  }
  .row:hover .actions,
  .row:focus-within .actions { display: flex; }
  .actions button {
    width: 18px;
    height: 18px;
    padding: 0;
    border: none;
    border-radius: 3px;
    background: transparent;
    color: var(--text-muted);
    font-size: 11px;
    cursor: pointer;
  }
  .actions button:hover:not(:disabled) { background: var(--hover-bg); color: var(--text-main); }
  .actions button:disabled { opacity: 0.3; cursor: default; }

  .hint {
    margin: 0;
    padding: 4px 8px 8px;
    color: var(--text-muted);
    font-size: 12px;
    font-style: italic;
  }
</style>
