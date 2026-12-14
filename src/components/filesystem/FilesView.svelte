<script lang="ts">
  import { registerToolCommands } from '$lib/stores/commandStore';
  import { searchFocusRequest } from '$lib/stores/fileSearchStore';
  import { activeTab, fileTabs } from '$lib/stores/fileTabStore';
  import { settings } from '$lib/stores/settingsStore';
  import { viewMode } from '$lib/stores/viewModeStore';
  import FileManager from './FileManager.svelte';
  import FileNavigator from './FileNavigator.svelte';
  import FileShortcuts from './FileShortcuts.svelte';
  import RecycleBin from './RecycleBin.svelte';
  import { RECYCLE_BIN, parentPath } from './hooks/fileUtils';

  let { active = false }: { active?: boolean } = $props();

  // The mouse's side buttons (3 is back, 4 is forward) and Alt+Left and Alt+Right go back and
  // forward through the folders, as in Windows' File Explorer, anywhere in the window while
  // the File Manager is shown.
  const BACK = 3;
  const FORWARD = 4;
  const sideButton = (e: MouseEvent) => e.button === BACK || e.button === FORWARD;

  function onMouseDown(e: MouseEvent) {
    // Otherwise the window itself may take it as going back a page.
    if (active && sideButton(e)) e.preventDefault();
  }

  function onMouseUp(e: MouseEvent) {
    if (!active || !sideButton(e)) return;
    e.preventDefault();
    if (e.button === BACK) fileTabs.goBack();
    else fileTabs.goForward();
  }

  function onKeyDown(e: KeyboardEvent) {
    if (!active || !e.altKey || e.ctrlKey || e.shiftKey || e.metaKey) return;
    if (e.key !== 'ArrowLeft' && e.key !== 'ArrowRight') return;
    const target = e.target as HTMLElement;
    if (document.querySelector('.modal-window') || target.matches?.('input, textarea, [contenteditable="true"]')) return;
    e.preventDefault();
    if (e.key === 'ArrowLeft') fileTabs.goBack();
    else fileTabs.goForward();
  }

  function goUp() {
    const path = $activeTab?.path;
    if (path && path !== RECYCLE_BIN && parentPath(path) !== path) fileTabs.updateActivePath(parentPath(path));
  }

  function closeTab() {
    if ($fileTabs.tabs.length > 1) fileTabs.closeTab($fileTabs.activeId);
  }

  $effect(() =>
    registerToolCommands('files', [
      { id: 'files:search', title: 'Search files', group: 'File Manager', keywords: 'find folder', shortcut: 'Ctrl+F', anywhere: true, run: () => searchFocusRequest.update((n) => n + 1) },
      { id: 'files:new-tab', title: 'New folder tab', group: 'File Manager', keywords: 'open', run: () => fileTabs.addTab() },
      { id: 'files:close-tab', title: 'Close folder tab', group: 'File Manager', run: closeTab },
      { id: 'files:back', title: 'Back', group: 'File Manager', keywords: 'previous folder', shortcut: 'Alt+Left', run: fileTabs.goBack },
      { id: 'files:forward', title: 'Forward', group: 'File Manager', keywords: 'next folder', shortcut: 'Alt+Right', run: fileTabs.goForward },
      { id: 'files:up', title: 'Up to the folder this is in', group: 'File Manager', keywords: 'parent', run: goUp },
      { id: 'files:grid', title: 'Show files as a grid', group: 'File Manager', keywords: 'view icons', run: () => viewMode.set('grid') },
      { id: 'files:list', title: 'Show files as a list', group: 'File Manager', keywords: 'view', run: () => viewMode.set('list') },
      { id: 'files:details', title: 'Show files with details', group: 'File Manager', keywords: 'view size date', run: () => viewMode.set('details') },
      { id: 'files:hidden', title: 'Show or hide hidden files', group: 'File Manager', keywords: 'dot', run: () => { $settings.fileShowHidden = !$settings.fileShowHidden; } },
    ]),
  );
</script>

<svelte:window onmousedown={onMouseDown} onmouseup={onMouseUp} onauxclick={(e) => { if (active && sideButton(e)) e.preventDefault(); }} onkeydown={onKeyDown} />

<div class="files-layout">
  <div class="files-area">
    <!-- Filled by whichever view is open (see hooks/topBar.ts). -->
    <div class="top-bar" role="presentation" oncontextmenu={(e) => e.preventDefault()}></div>
    <div class="below">
      <FileShortcuts />
      <div class="files">
        {#if $activeTab?.path === RECYCLE_BIN}
          <RecycleBin />
        {:else}
          <FileManager />
        {/if}
      </div>
    </div>
  </div>
  <div class="sidebar-panel">
    <FileNavigator />
  </div>
</div>

<style>
  .files-layout {
    display: flex;
    height: 100%;
  }

  .files-area {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-width: 0;
    height: 100%;
  }

  .top-bar {
    flex: none;
    background: var(--bg-main);
    color: var(--text-main);
  }
  /* The same height in every view, so the side bar under it doesn't jump. */
  .top-bar > :global(*) { box-sizing: border-box; min-height: 41px; }

  .below {
    display: flex;
    flex: 1;
    min-height: 0;
  }

  .files {
    flex: 1;
    min-width: 0;
    height: 100%;
  }

  .sidebar-panel {
    flex: 0 0 auto;
    height: 100%;
    border-left: 1px solid var(--border);
    background: var(--bg-panel);
    overflow: hidden;
  }
</style>
