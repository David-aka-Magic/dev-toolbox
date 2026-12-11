<script lang="ts">
  import { invoke } from '@tauri-apps/api/core';
  import { onMount } from 'svelte';
  import { writable } from 'svelte/store';
  import { directoryCache, onFolderChange } from '$lib/stores/directoryCacheStore';
  import { fileTabs } from '$lib/stores/fileTabStore';
  import { fileDragDrop } from './hooks/useFileDragDrop';
  import Sidebar from '../ui/SideBar.svelte';
  import FileNode from './FileNode.svelte';
  import FileIcon from '../ui/FileIcon.svelte';
  import SideBarMenu from './SideBarMenu.svelte';
  import SavedCommands from '../terminal/SavedCommands.svelte';
  import { setSideBarMenu, type SideBarItem } from './hooks/sideBarMenu';
  import { isSamePath, isInsidePath, isShown } from './hooks/fileUtils';
  import { openWithDoubleClickAction } from './hooks/useFileActions';
  import { explorerRecentFiles, type RecentFile } from '$lib/stores/recentFileStore';
  import { settings } from '$lib/stores/settingsStore';
  import { sidebarSections, type SidebarSection } from '$lib/stores/sidebarSectionStore';

  /**
   * The folder the tree should follow. Leave unset to follow the file manager's
   * active tab; the terminal side bar passes the terminal's current folder.
   */
  export let trackPath: string | null = null;
  /** What's under the drives. */
  export let below: 'recent' | 'commands' = 'recent';

  interface DriveInfo {
    letter: string;
    path: string;
    label: string | null;
    drive_type: string;
  }

  interface FileEntry {
    name: string;
    path: string;
    is_dir: boolean;
    hidden: boolean;
  }

  let drives: DriveInfo[] = [];
  let loading = true;
  let expandedDrives: Set<string> = new Set();
  let driveContents: Map<string, FileEntry[]> = new Map();
  let dragOverDrive: string | null = null;

  $: fileManagerPath = $fileTabs.tabs.find(t => t.id === $fileTabs.activeId)?.path || '';
  $: currentPath = trackPath ?? fileManagerPath;

  // Drives opened by tracking (not by the user), so they can close again.
  let autoExpandedDrives: Set<string> = new Set();

  // Open the drive that contains the tracked folder, and close drives
  // that were only opened for an earlier folder.
  $: syncDrives(currentPath, drives);

  async function syncDrives(target: string, driveList: DriveInfo[]) {
    if (!target) return;
    for (const drive of driveList) {
      const contains = isInsidePath(target, drive.path);
      if (contains && !expandedDrives.has(drive.path)) {
        autoExpandedDrives.add(drive.path);
        await toggleDrive(drive.path);
      } else if (!contains && autoExpandedDrives.has(drive.path) && expandedDrives.has(drive.path)) {
        autoExpandedDrives.delete(drive.path);
        await toggleDrive(drive.path);
      }
    }
  }

  function handleDriveToggleClick(drivePath: string) {
    // A manual toggle wins: tracking won't close this drive on its own.
    autoExpandedDrives.delete(drivePath);
    toggleDrive(drivePath);
  }

  let menu: SideBarMenu;
  const menuTarget = writable<SideBarItem | null>(null);
  const renaming = writable<string | null>(null);
  setSideBarMenu({ open: (event, item) => menu.open(event, item), target: menuTarget, renaming });

  async function loadDrives() {
    try {
      drives = await invoke<DriveInfo[]>('get_available_drives');
    } catch (err) {
      console.error('Failed to get drives:', err);
    } finally {
      loading = false;
    }
  }

  function refresh() {
    loadDrives();
    directoryCache.invalidateAll();
  }

  onMount(() => {
    loadDrives();
    // The folders in the drives do this themselves (see FileNode).
    return onFolderChange(async (folder) => {
      for (const path of [...driveContents.keys()]) {
        if (folder !== null && !isSamePath(folder, path)) continue;
        try {
          driveContents.set(path, await invoke<FileEntry[]>('read_directory', { path }));
          driveContents = driveContents;
        } catch {
          // Such as a USB stick that was taken out.
        }
      }
    });
  });

  async function toggleDrive(drivePath: string) {
    if (expandedDrives.has(drivePath)) {
      expandedDrives.delete(drivePath);
      expandedDrives = expandedDrives;
    } else {
      expandedDrives.add(drivePath);
      expandedDrives = expandedDrives;
      
      if (!driveContents.has(drivePath)) {
        try {
          const contents = await invoke<FileEntry[]>("read_directory", { path: drivePath });
          driveContents.set(drivePath, contents);
          driveContents = driveContents;
        } catch (err) {
          console.error('Failed to load drive contents:', err);
        }
      }
    }
  }

  function navigateToDrive(drive: DriveInfo) {
    fileTabs.updateActivePath(drive.path);
  }

  // Single click: go to the folder the file is in.
  function showRecentFileFolder(file: RecentFile) {
    const parentPath = file.path.split(/[\\/]/).slice(0, -1).join('\\');
    if (parentPath) {
      // "C:" on its own means the current folder on C:, so make it the drive root.
      fileTabs.updateActivePath(parentPath.endsWith(':') ? parentPath + '\\' : parentPath);
    }
  }

  // Double click: open the file, same as double-clicking it in the file manager.
  function openRecentFile(file: RecentFile) {
    openWithDoubleClickAction({ path: file.path, name: file.name, is_dir: false });
  }

  // ── Sizes of the sections ──

  /** The smallest an open section gets: its header and about one row. */
  const MIN_HEIGHT = 64;
  const USUAL_SHARES: Partial<Record<SidebarSection, number>> = { drives: 0.75, recent: 0.25, terminalDrives: 0.65, commands: 0.35 };
  const LABELS: Partial<Record<SidebarSection, string>> = { terminalDrives: 'drives' };

  let content: HTMLDivElement;
  let resizing: SidebarSection | null = null;

  // The terminal's drives have their own size, and can be closed on their own.
  const drivesId: SidebarSection = below === 'commands' ? 'terminalDrives' : 'drives';
  const sections: SidebarSection[] = [drivesId, below];

  let commands: SavedCommands;
  $: isOpen = Object.fromEntries(sections.map((id) => [id, !$sidebarSections.closed.includes(id)])) as Record<SidebarSection, boolean>;
  $: openSections = sections.filter((id) => isOpen[id]);
  $: shares = { ...USUAL_SHARES, ...$sidebarSections.shares };

  function sectionStyle(open: boolean, share: number | undefined): string {
    if (!open) return 'flex: none';
    // Times 1000, as shares that add up to less than 1 wouldn't fill the side bar.
    return `flex: ${(share ?? 0.5) * 1000} 1 0px; min-height: ${MIN_HEIGHT}px`;
  }

  function heightOf(id: SidebarSection): number {
    return content.querySelector(`[data-section="${id}"]`)?.getBoundingClientRect().height ?? 0;
  }

  /** For moving the line above a section, by a distance from where it is now. */
  function getResizer(below: SidebarSection): (distance: number) => void {
    const above = openSections[openSections.indexOf(below) - 1];
    if (!above) return () => {};
    // Shares of the whole side bar, so a closed section still gets its part when it's opened.
    // From the heights on screen, as a small window can keep some taller than their share.
    const perPixel = 1 / content.clientHeight;
    const current = Object.fromEntries(openSections.map((id) => [id, heightOf(id) * perPixel]));
    const aboveHeight = heightOf(above);
    const height = aboveHeight + heightOf(below);
    return (distance) => {
      if (height < MIN_HEIGHT * 2) return;
      const wanted = Math.min(height - MIN_HEIGHT, Math.max(MIN_HEIGHT, aboveHeight + distance));
      // What the two have together stays the same, so the other sections don't move.
      sidebarSections.setShares({ ...current, [above]: wanted * perPixel, [below]: (height - wanted) * perPixel });
    };
  }

  function startResize(e: PointerEvent, below: SidebarSection) {
    if (e.button !== 0) return;
    const line = e.currentTarget as HTMLElement;
    const resize = getResizer(below);
    const startY = e.clientY;
    const move = (event: PointerEvent) => {
      // Not for the tiny movements in a double-click.
      if (!resizing && Math.abs(event.clientY - startY) < 3) return;
      resizing = below;
      resize(event.clientY - startY);
    };
    line.setPointerCapture(e.pointerId);
    line.addEventListener('pointermove', move);
    line.addEventListener('lostpointercapture', () => {
      line.removeEventListener('pointermove', move);
      resizing = null;
    }, { once: true });
  }

  function resizeWithKeys(e: KeyboardEvent, below: SidebarSection) {
    if (e.key !== 'ArrowUp' && e.key !== 'ArrowDown') return;
    e.preventDefault();
    // Or the file manager would change the selected file too.
    e.stopPropagation();
    getResizer(below)(e.key === 'ArrowDown' ? 24 : -24);
  }

  // Outlines on the same 16 by 16 grid as the file icons.
  function getDriveIcon(driveType: string): string {
    switch (driveType) {
      case 'removable': return '<path d="M5.5 1.5h5v4h-5z"/><rect x="4" y="5.5" width="8" height="9" rx="1.5"/>';
      case 'network': return '<circle cx="8" cy="8" r="6.5"/><path d="M1.5 8h13M8 1.5c2 2 2.7 4.2 2.7 6.5s-.7 4.5-2.7 6.5c-2-2-2.7-4.2-2.7-6.5s.7-4.5 2.7-6.5"/>';
      case 'cdrom': return '<circle cx="8" cy="8" r="6.5"/><circle cx="8" cy="8" r="1.5"/>';
      default: return '<rect x="1.5" y="4.5" width="13" height="7" rx="1.5"/><path d="M4.5 8h.01M7 8h.01"/>';
    }
  }

  function getDriveLabel(drive: DriveInfo): string {
    if (drive.label) {
      return `${drive.letter}: (${drive.label})`;
    }
    return `${drive.letter}:`;
  }

  function formatTimestamp(timestamp: number): string {
    const now = Date.now();
    const diff = now - timestamp;
    const minutes = Math.floor(diff / 60000);
    const hours = Math.floor(diff / 3600000);
    const days = Math.floor(diff / 86400000);

    if (minutes < 1) return 'Just now';
    if (minutes < 60) return `${minutes}m ago`;
    if (hours < 24) return `${hours}h ago`;
    return `${days}d ago`;
  }

  function shownInDrive(contents: FileEntry[], showHidden: boolean, current: string): FileEntry[] {
    // A hidden folder still shows while you're in it.
    return contents.filter((f) => isShown(f, showHidden) || isSamePath(current, f.path) || isInsidePath(current, f.path));
  }

  function handleDriveDragEnter(event: DragEvent, drive: DriveInfo) {
    const state = $fileDragDrop;
    if (!state.draggedFile) return;
    
    event.preventDefault();
    event.stopPropagation();
    dragOverDrive = drive.path;
  }

  function handleDriveDragOver(event: DragEvent, drive: DriveInfo) {
    const state = $fileDragDrop;
    if (!state.draggedFile) return;
    
    event.preventDefault();
    event.stopPropagation();
    
    // Ensure dragOverDrive stays set during dragging
    dragOverDrive = drive.path;
    
    if (event.dataTransfer) {
      event.dataTransfer.dropEffect = "move";
    }
  }

  function handleDriveDragLeave(event: DragEvent) {
    // Only clear if we're actually leaving this element
    const relatedTarget = event.relatedTarget as HTMLElement;
    const currentTarget = event.currentTarget as HTMLElement;
    
    // Check if we're leaving to a child element
    if (relatedTarget && currentTarget.contains(relatedTarget)) {
      return;
    }
    
    dragOverDrive = null;
  }

  async function handleDriveDrop(event: DragEvent, drive: DriveInfo) {
    event.preventDefault();
    event.stopPropagation();
    dragOverDrive = null;

    const state = $fileDragDrop;
    if (!state.draggedFile) return;

    const destPath = drive.path;
    
    const activeTab = $fileTabs.tabs.find(t => t.id === $fileTabs.activeId);
    const currentPath = activeTab?.path;
    
    if (!currentPath) return;
    
    if (destPath === currentPath) {
      console.log("⚠️ Cannot drop into the same folder");
      return;
    }

    console.log(`📦 Moving ${state.draggedFiles.length} file(s) to drive:`, destPath);
    console.log('Source directory:', currentPath);
    console.log('Destination directory:', destPath);

    try {
      for (const fileName of state.draggedFiles) {
        // Always construct the source path from current directory + filename
        // Don't trust the cached path in draggedFilePaths since the file might have moved
        const sourcePath = `${currentPath}\\${fileName}`;
        
        console.log(`📦 MOVE_ITEM: source="${sourcePath}" destination="${destPath}"`);
        const result = await invoke('move_item', { src: sourcePath, dest: destPath });
        console.log('Move result:', result);
      }
      
      // Invalidate cache for both source and destination
      const { directoryCache } = await import('$lib/stores/directoryCacheStore');
      directoryCache.invalidate(currentPath);
      directoryCache.invalidate(destPath);
      
      // Trigger immediate reload
      window.dispatchEvent(new CustomEvent('force-file-refresh'));
      
      // Clear the drag state since files have moved
      fileDragDrop.handleDragEnd();
      
      if (expandedDrives.has(destPath)) {
        const contents = await invoke<FileEntry[]>("read_directory", { path: destPath });
        driveContents.set(destPath, contents);
        driveContents = driveContents;
      }
    } catch (err) {
      console.error("❌ Move error:", err);
      alert("Move failed: " + err);
    }
  }
</script>

{#snippet line(id: SidebarSection)}
  {#if isOpen[id] && openSections[0] !== id}
    <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
    <div
      class="resize-line"
      class:active={resizing === id}
      role="separator"
      aria-orientation="horizontal"
      aria-label="Resize {LABELS[id] ?? id}"
      tabindex="0"
      title="Drag to resize, double-click for the usual sizes"
      on:pointerdown={(e) => startResize(e, id)}
      on:dblclick={() => sidebarSections.resetShares(sections)}
      on:keydown={(e) => resizeWithKeys(e, id)}
    ></div>
  {/if}
{/snippet}

{#snippet toggle(id: SidebarSection, count: number)}
  <button class="header-toggle" on:click={() => sidebarSections.toggle(id)} aria-expanded={isOpen[id]}>
    <svg width="10" height="10" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" class:turned={!isOpen[id]} aria-hidden="true"><polyline points="6 9 12 15 18 9"></polyline></svg>
    {LABELS[id] ?? id}{#if count}&nbsp;({count}){/if}
  </button>
{/snippet}

<div class="menu-area" role="presentation" on:contextmenu={(e) => menu.openOther(e, [{ label: 'Refresh', action: 'refresh', run: refresh }])}>
<Sidebar title="Explorer" width={250}>
  {#if loading}
    <div class="loading">Loading...</div>
  {:else}
    <!-- Split into sections that scroll on their own, and can be closed and resized. -->
    <div class="navigator-content" bind:this={content}>
      <!-- Drives Section -->
      <div class="section" data-section={drivesId} style={sectionStyle(isOpen[drivesId], shares[drivesId])}>
        <div class="section-header">
          {@render line(drivesId)}
          {@render toggle(drivesId, 0)}
        </div>
        <!-- Only hidden when closed, so the folders opened in it stay open. -->
        <div class="drives-list scroll-area" class:hidden={!isOpen[drivesId]}>
          {#each drives as drive (drive.path)}
            <div class="drive-container">
              <div class="drive-header">
                <button 
                  class="expand-btn"
                  on:click={() => handleDriveToggleClick(drive.path)}
                >
                  {#if expandedDrives.has(drive.path)}
                    <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
                      <polyline points="6 9 12 15 18 9"></polyline>
                    </svg>
                  {:else}
                    <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
                      <polyline points="9 18 15 12 9 6"></polyline>
                    </svg>
                  {/if}
                </button>
                <button 
                  class="drive-item"
                  class:drag-over={dragOverDrive === drive.path}
                  class:active={isSamePath(currentPath, drive.path) || isInsidePath(currentPath, drive.path)}
                  class:menu-open={$menuTarget?.kind === 'drive' && $menuTarget.path === drive.path}
                  on:click={() => navigateToDrive(drive)}
                  on:contextmenu={(e) => menu.open(e, { path: drive.path, name: getDriveLabel(drive), is_dir: true, kind: 'drive' })}
                  on:dragenter={(e) => handleDriveDragEnter(e, drive)}
                  on:dragover={(e) => handleDriveDragOver(e, drive)}
                  on:dragleave={handleDriveDragLeave}
                  on:drop={(e) => handleDriveDrop(e, drive)}
                  title={drive.path}
                >
                  <svg class="drive-icon" viewBox="0 0 16 16" aria-hidden="true">{@html getDriveIcon(drive.drive_type)}</svg>
                  <span class="drive-label">{getDriveLabel(drive)}</span>
                </button>
              </div>
              
              {#if expandedDrives.has(drive.path)}
                <div class="drive-contents">
                  {#if driveContents.has(drive.path)}
                    {#each shownInDrive(driveContents.get(drive.path) ?? [], $settings.fileShowHidden, currentPath) as child (child.path)}
                      <FileNode 
                        name={child.name} 
                        path={child.path} 
                        isDir={child.is_dir}
                        depth={0}
                        trackPath={currentPath}
                        openTracked={trackPath !== null}
                      />
                    {/each}
                  {:else}
                    <div class="file-loading">Loading...</div>
                  {/if}
                </div>
              {/if}
            </div>
          {/each}
        </div>
      </div>

      {#if below === 'commands'}
      <div class="section" data-section="commands" style={sectionStyle(isOpen.commands, shares.commands)}>
        <div class="section-header">
          {@render line('commands')}
          {@render toggle('commands', 0)}
          {#if isOpen.commands}
            <button class="clear-btn" on:click={() => commands.add()} title="Save a command">+ New</button>
          {/if}
        </div>
        {#if isOpen.commands}
        <div class="scroll-area">
          <SavedCommands bind:this={commands} />
        </div>
        {/if}
      </div>
      {:else}
      <!-- Recent Files Section -->
      <div class="section" data-section="recent" style={sectionStyle(isOpen.recent, shares.recent)}>
        <div class="section-header">
          {@render line('recent')}
          {@render toggle('recent', $explorerRecentFiles.length)}
          {#if isOpen.recent && $explorerRecentFiles.length > 0}
            <button class="clear-btn" on:click={() => explorerRecentFiles.clear()} title="Clear recent files">Clear</button>
          {/if}
        </div>
        {#if isOpen.recent}
        <div class="scroll-area">
          {#if $explorerRecentFiles.length === 0}
            <div class="empty-message">No recent files</div>
          {:else}
            <div class="recent-list">
              {#each $explorerRecentFiles as file (file.path)}
                <button
                  class="recent-item"
                  class:menu-open={$menuTarget?.kind === 'recent' && $menuTarget.path === file.path}
                  on:click={() => showRecentFileFolder(file)}
                  on:contextmenu={(e) => menu.open(e, { path: file.path, name: file.name, is_dir: false, kind: 'recent' }, [
                    { label: 'Remove from Recent', action: 'forget', run: () => explorerRecentFiles.removeFile(file.path) },
                  ])}
                  on:dblclick={() => openRecentFile(file)}
                  title="{file.path}&#10;Click to show in folder, double-click to open"
                >
                  <FileIcon name={file.name} />
                  <div class="recent-info">
                    <div class="recent-name">{file.name}</div>
                    <div class="recent-time">{formatTimestamp(file.lastOpened)}</div>
                  </div>
                </button>
              {/each}
            </div>
          {/if}
        </div>
        {/if}
      </div>
      {/if}
    </div>
  {/if}
</Sidebar>
</div>

<SideBarMenu bind:this={menu} target={menuTarget} {renaming} />

<style>
  .menu-area { height: 100%; }

  /* What the right-click menu is for */
  .menu-open {
    outline: 1px solid var(--border-focus);
    outline-offset: -1px;
  }

  .loading {
    padding: 16px 12px;
    color: var(--text-muted);
    font-size: 13px;
  }

  .navigator-content {
    display: flex;
    flex-direction: column;
    height: 100%;
    box-sizing: border-box;
    /* For a window too small for all of them. */
    overflow: hidden auto;
  }

  .section {
    display: flex;
    flex-direction: column;
    position: relative;
    box-sizing: border-box;
  }
  .section + .section { border-top: 1px solid var(--border); }

  /* On the edge between two sections, and easier to grab than it looks. */
  .resize-line {
    position: absolute;
    top: -5px;
    left: 0;
    right: 0;
    height: 9px;
    z-index: 2;
    cursor: row-resize;
    touch-action: none;
    outline: none;
  }
  .resize-line::after {
    content: '';
    position: absolute;
    top: 3px;
    left: 0;
    right: 0;
    height: 3px;
    background: transparent;
    transition: background 0.15s;
  }
  .resize-line:hover::after,
  .resize-line:focus-visible::after,
  .resize-line.active::after { background: var(--border-focus); }

  .header-toggle {
    display: flex;
    align-items: center;
    gap: 4px;
    background: transparent;
    border: none;
    flex: 1;
    margin: -8px 0 -8px -12px;
    padding: 8px 0 8px 12px;
    color: inherit;
    font: inherit;
    letter-spacing: inherit;
    text-transform: inherit;
    cursor: pointer;
  }
  .header-toggle svg { transition: transform 0.15s; }
  .header-toggle svg.turned { transform: rotate(-90deg); }

  /* Each part scrolls on its own; the section header stays put. */
  .scroll-area {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    overflow-x: hidden;
  }

  .scroll-area::-webkit-scrollbar { width: 8px; }
  .scroll-area::-webkit-scrollbar-thumb {
    background-color: var(--border);
    border-radius: 4px;
    border: 2px solid var(--bg-panel);
  }
  .scroll-area::-webkit-scrollbar-thumb:hover { background-color: var(--text-muted); }

  .clear-btn {
    background: transparent;
    border: none;
    color: var(--text-muted);
    font-size: 10px;
    cursor: pointer;
    padding: 2px 6px;
    border-radius: 3px;
    text-transform: none;
    letter-spacing: normal;
  }
  .clear-btn:hover {
    background: var(--hover-bg);
    color: var(--text-main);
  }

  .section-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-shrink: 0;
    padding: 8px 12px;
    font-size: 10px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.5px;
    opacity: 0.7;
    color: var(--text-main);
  }

  .drives-list {
    display: flex;
    flex-direction: column;
  }
  .drives-list.hidden { display: none; }

  .drive-container {
    display: flex;
    flex-direction: column;
  }

  .drive-header {
    display: flex;
    align-items: center;
    gap: 4px;
    padding: 0 4px;
  }

  .expand-btn {
    background: transparent;
    border: none;
    padding: 4px;
    cursor: pointer;
    color: var(--text-main);
    opacity: 0.6;
    display: flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .expand-btn:hover {
    opacity: 1;
    background: var(--hover-bg);
    border-radius: 3px;
  }

  .drive-item {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 6px 8px;
    background: transparent;
    border: none;
    border-radius: 4px;
    cursor: pointer;
    color: var(--text-main);
    font-size: 13px;
    text-align: left;
    transition: background 0.15s;
    flex: 1;
    min-width: 0;
  }

  .drive-item:hover {
    background: var(--hover-bg);
  }

  .drive-item.active {
    background: rgba(59, 130, 246, 0.15);
    color: #3b82f6;
  }

  .drive-item.drag-over {
    background: rgba(59, 130, 246, 0.3);
    outline: 2px dashed #3b82f6;
    outline-offset: -2px;
  }

  .drive-icon {
    flex: none;
    width: 16px;
    height: 16px;
    fill: none;
    stroke: currentColor;
    stroke-linecap: round;
    stroke-linejoin: round;
  }

  .drive-label {
    flex: 1;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .drive-contents {
    position: relative;
    padding-left: 8px;
  }

  /* The line showing what's on this drive */
  .drive-contents::before {
    content: '';
    position: absolute;
    top: 0;
    bottom: 0;
    left: 14px;
    width: 1px;
    background: color-mix(in srgb, var(--text-muted) 35%, transparent);
    pointer-events: none;
  }

  .file-loading {
    color: var(--text-muted);
    font-size: 11px;
    font-style: italic;
    padding: 8px 12px;
  }

  .recent-list {
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 0 4px;
  }

  .recent-item {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 6px 8px;
    background: transparent;
    border: none;
    border-radius: 4px;
    cursor: pointer;
    color: var(--text-main);
    font-size: 13px;
    text-align: left;
    transition: background 0.15s;
  }

  .recent-item:hover {
    background: var(--hover-bg);
  }

  .recent-info {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .recent-name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: 13px;
  }

  .recent-time {
    font-size: 11px;
    color: var(--text-muted);
  }

  .empty-message {
    padding: 8px 12px;
    color: var(--text-muted);
    font-size: 12px;
    font-style: italic;
  }
</style>