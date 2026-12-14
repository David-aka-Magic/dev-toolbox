<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { listen } from '@tauri-apps/api/event';
  import { tick } from "svelte";
  import { onMount, onDestroy } from 'svelte';
  import { get } from 'svelte/store';

  import { activeTab, fileTabs, fileToShow } from "$lib/stores/fileTabStore";
  import { viewMode, sortConfig, sortFiles } from '$lib/stores/viewModeStore';
  import { settings } from '$lib/stores/settingsStore';
  import { directoryCache } from '$lib/stores/directoryCacheStore';
  import { watchFolder, refreshGitDecorations, markSeen, gitDecorations, decorationFor, folderKey } from '$lib/stores/gitDecorationStore';
  import { searchQuery, deepSearch, searchFocusRequest, clearSearch, startDeepSearch, type SearchHit } from '$lib/stores/fileSearchStore';
  import { currentView } from '$lib/stores/viewStore';
  import { registerToolCommands } from '$lib/stores/commandStore';
  import { whenFfmpegArrives } from '$lib/stores/ffmpegStore';
  import { pinnedItems } from '$lib/stores/pinnedStore';
  import { openWithItem } from '$lib/stores/openWithStore';

  import FileGrid from './FileGrid.svelte';
  import FileListView from './FileListView.svelte';
  import FileDetailsView from './FileDetailsView.svelte';
  import ContextMenu from '../ui/ContextMenu.svelte';
  import FileDetailsModal from './FileDetailsModal.svelte';
  import SearchResults from './SearchResults.svelte';

  import { fileSelection, selectedFiles } from './hooks/useFileSelection';
  import { fileDragDrop } from './hooks/useFileDragDrop';
  import { thumbnailLoader } from './hooks/useThumbnailLoader';
  import { openTerminalIn } from '$lib/stores/terminalStore';
  import AddToPlaylist from '../media/AddToPlaylist.svelte';
  import { openAudioEditor, openImageEditor, openVideoEditor } from '$lib/utils/openMediaWindow';
  import { folderName as pathName, isAudioFile, isSamePath, isShown, joinPath, parentPath } from './hooks/fileUtils';

  import { getMenuOptions } from './hooks/useContextMenu';
  import { canOpenInEditor, openFile, openInEditor, openInLastApp, openWithDoubleClickAction, showInFolder, createItem, renameFile, deleteFiles } from './hooks/useFileActions';
  import { copyPaths, copySelectedFiles, cutSelectedFiles, pasteFiles } from './hooks/useClipboardActions';
  import { handleKeyDown as onKeyDown } from './hooks/useKeyboardShortcuts';
  import type { KeyboardContext } from './hooks/useKeyboardShortcuts';

  let files: any[] = [];
  let isLoading = false;
  let fileGridRef: any;

  let showMenu = false;
  let menuX = 0;
  let menuY = 0;
  let menuTargetFile: string | null = null;
  let menuSelection: Set<string> = new Set();
  // Bumped on every right-click so the menu is rebuilt for the new target,
  // even when a menu is already open.
  let menuKey = 0;
  let menuCanEdit = false;

  let renamingFile: string | null = null;
  let creationType: 'folder' | 'file' | null = null;

  let songsToAdd: { path: string; name: string }[] = [];

  let showDetailsModal = false;
  let detailsModalFile: any = null;

  let folderSizes: Map<string, number | null> = new Map();

  let lastLoadedPath: string | null = null;
  let lastRefreshCounter: number | undefined = undefined;
  let forceRefreshListener: (() => void) | null = null;

  $: visibleFiles = files.filter(f => isShown(f, $settings.fileShowHidden));

  // What's selected could be out of sight now, and Delete would still delete it.
  let hiddenShown = $settings.fileShowHidden;
  $: if ($settings.fileShowHidden !== hiddenShown) {
    hiddenShown = $settings.fileShowHidden;
    fileSelection.reset();
  }

  $: allSortedFiles = sortFiles(visibleFiles, $sortConfig);

  // ---- Search: typing filters this folder (best matches first, then the
  // chosen sort); Enter shows SearchResults for every subfolder instead.
  // Matching lives in Rust (search.rs) so both kinds of search agree.
  let ranks: Map<string, number> | null = null;
  let rankRun = 0;
  $: updateRanks($searchQuery.trim(), visibleFiles);

  async function updateRanks(query: string, list: any[]) {
    const run = ++rankRun;
    if (!query) {
      ranks = null;
      return;
    }
    try {
      const scores = await invoke<(number | null)[]>('rank_file_names', {
        query,
        names: list.map(f => [f.name, f.is_dir]),
      });
      if (run !== rankRun) return;
      const m = new Map<string, number>();
      list.forEach((f, i) => { if (scores[i] !== null) m.set(f.name, scores[i] as number); });
      ranks = m;
    } catch (err) {
      console.error('Search failed:', err);
    }
  }

  $: sortedFiles = ranks
    ? allSortedFiles.filter(f => ranks!.has(f.name)).sort((a, b) => ranks!.get(a.name)! - ranks!.get(b.name)!)
    : allSortedFiles;

  // Leaving the folder (or switching tabs) ends the search.
  let searchPath: string | null = null;
  $: if (($activeTab?.path ?? null) !== searchPath) {
    if (searchPath !== null && ($searchQuery || $deepSearch)) clearSearch();
    searchPath = $activeTab?.path ?? null;
  }

  $: if ($activeTab?.path && ($activeTab.path !== lastLoadedPath || $activeTab.refreshCounter !== lastRefreshCounter)) {
    loadFiles($activeTab.path, takeFileToShow($activeTab.path));
    lastRefreshCounter = $activeTab.refreshCounter;
  }

  // "Show in Folder": select that item once its folder loads, or now if it's the one on screen.
  // Rust watches the folder on screen, and says when something in it changes (see
  // folder_watch.rs). Places like the Recycle Bin aren't folders it can watch.
  $: invoke('watch_folder', { path: lastLoadedPath && !lastLoadedPath.startsWith('shell:') ? lastLoadedPath : null }).catch(() => {});

  /**
   * Reads the folder on screen again without starting over: what's selected stays selected,
   * and nothing jumps, for changes made by other windows and programs.
   */
  async function quietRefresh(path: string) {
    if (path !== lastLoadedPath || isLoading) return;
    try {
      const fresh: any[] = await invoke('read_directory', { path });
      if (path !== lastLoadedPath) return;
      files = fresh;
      directoryCache.set(path, fresh);
      thumbnailLoader.queueThumbnails(fresh);
      fileSelection.retain(new Set(fresh.map((f) => f.name)));
      refreshGitDecorations();
    } catch {
      // Gone, or can't be read now: what's there stays until it's gone to again.
    }
  }

  $: if ($fileToShow && $activeTab && $activeTab.path === lastLoadedPath) {
    const name = takeFileToShow($activeTab.path);
    if (name) loadFiles($activeTab.path, name);
  }

  function takeFileToShow(folder: string): string | null {
    const path = get(fileToShow);
    if (!path || !isSamePath(parentPath(path), folder)) return null;
    fileToShow.set(null);
    return pathName(path);
  }

  function openHit(hit: SearchHit) {
    if (hit.is_dir) fileTabs.updateActivePath(hit.path);
    else openWithDoubleClickAction(hit);
  }

  function revealHit(hit: SearchHit) {
    showInFolder(hit.path);
  }

  // Whether the right-clicked item (or, on empty space, anything here) has a Git dot.
  $: menuHasGitDot = (() => {
    const here = $activeTab?.path;
    if (!here) return false;
    if (menuTargetFile) return !!decorationFor($gitDecorations, joinPath(here, menuTargetFile), menuTargetFile);
    const map = $gitDecorations.get(folderKey(here));
    return !!map && Object.keys(map).length > 0;
  })();

  // Git dots for the folder on screen.
  let unwatchGit: (() => void) | null = null;
  let gitWatchedPath = '';
  $: if (($activeTab?.path ?? '') !== gitWatchedPath) {
    unwatchGit?.();
    gitWatchedPath = $activeTab?.path ?? '';
    unwatchGit = gitWatchedPath ? watchFolder(gitWatchedPath) : null;
  }

  $: if ($settings.fileShowFolderSize && visibleFiles.length > 0) {
    calculateFolderSizes();
  }

  onMount(() => {
    forceRefreshListener = () => {
      const currentPath = $activeTab?.path;
      if (currentPath) {
        directoryCache.invalidate(currentPath);
        loadFiles(currentPath, null, true);
      }
    };
    window.addEventListener('force-file-refresh', forceRefreshListener);
    const stopListening = listen<string>('folder-changed', (event) => {
      if (lastLoadedPath && isSamePath(event.payload, lastLoadedPath)) {
        // The side bar's folder tree reads it again too.
        directoryCache.invalidate(lastLoadedPath);
        quietRefresh(lastLoadedPath);
      }
    });
    const here = () => $activeTab?.path ?? '';
    const removeCommands = registerToolCommands('files', [
      { id: 'files:new-folder', title: 'New folder', group: 'File Manager', keywords: 'create directory', run: () => { creationType = 'folder'; } },
      { id: 'files:new-file', title: 'New file', group: 'File Manager', keywords: 'create', run: () => { creationType = 'file'; } },
      { id: 'files:terminal', title: 'Open a terminal in this folder', group: 'File Manager', keywords: 'shell console', run: () => openTerminalIn(here()) },
      { id: 'files:open-with', title: 'Open this folder in an app…', group: 'File Manager', keywords: 'code editor with', run: () => { $openWithItem = { path: here(), name: pathName(here()), is_dir: true }; } },
      { id: 'files:copy-path', title: "Copy this folder's path", group: 'File Manager', run: () => copyPaths([here()]) },
      { id: 'files:refresh', title: 'Refresh', group: 'File Manager', keywords: 'reload', shortcut: 'F5', run: () => forceRefreshListener?.() },
    ]);
    // Videos that were listed without a thumbnail can have one now.
    const stopWaiting = whenFfmpegArrives(() => thumbnailLoader.queueThumbnails(files));
    return () => {
      removeCommands();
      stopWaiting();
      stopListening.then((stop) => stop());
      invoke('watch_folder', { path: null }).catch(() => {});
    };
  });

  onDestroy(() => {
    unwatchGit?.();
    if (forceRefreshListener) {
      window.removeEventListener('force-file-refresh', forceRefreshListener);
    }
  });

  let folderSizeRun = 0;

  async function calculateFolderSizes() {
    // Each new folder (or refresh) starts a new run; an older run stops at its
    // next step instead of measuring folders that are no longer on screen.
    const run = ++folderSizeRun;
    const sizes = folderSizes;
    const folders = visibleFiles.filter(f => f.is_dir);
    for (const folder of folders) {
      if (run !== folderSizeRun) return;
      if (sizes.has(folder.path)) continue;
      let size: number | null = null;
      try {
        size = await invoke<number | null>("get_directory_size", {
          path: folder.path,
          maxFiles: $settings.fileFolderSizeThreshold,
        });
      } catch {
        size = null;
      }
      if (run !== folderSizeRun) return;
      sizes.set(folder.path, size);
      folderSizes = sizes;
    }
  }

  async function loadFiles(path: string, targetSelect: string | null = null, forceRefresh: boolean = false) {
    if (path === lastLoadedPath && !targetSelect && !forceRefresh) return;
    // Something changed in this folder (create, rename, delete...): update the dots now.
    if (forceRefresh || targetSelect) refreshGitDecorations(true);

    if (!forceRefresh && !targetSelect) {
      const cached = directoryCache.get(path);
      if (cached) {
        const justOpened = lastLoadedPath === null;
        lastLoadedPath = path;
        if (justOpened) {
          // Coming from the Recycle Bin. Files set while this is still being put on the
          // page wouldn't be shown.
          await tick();
          if (path !== lastLoadedPath) return;
        }
        files = cached;
        fileSelection.reset();
        thumbnailLoader.queueThumbnails(files);
        folderSizes = new Map();
        return;
      }
    }

    isLoading = true;
    lastLoadedPath = path;

    if (!targetSelect) {
      fileSelection.reset();
    }

    renamingFile = null;
    creationType = null;
    folderSizes = new Map();

    try {
      files = await invoke("read_directory", { path });
      directoryCache.set(path, files);
      thumbnailLoader.queueThumbnails(files);

      if (targetSelect) {
        await tick();
        const index = sortedFiles.findIndex(f => f.name === targetSelect);
        if (index !== -1) {
          fileSelection.selectFile(targetSelect, index);
          await tick();
          const el = document.getElementById(`file-btn-${index}`);
          el?.scrollIntoView({ block: 'center' });
        }
      }
    } catch (err) {
      console.error("Failed to load directory:", err);
    } finally {
      isLoading = false;
    }
  }

  function handleBackgroundClick() {
    if (creationType || renamingFile) return;
    fileSelection.clearSelection();
    showMenu = false;
  }

  function handleItemDblClick(detail: any) {
    const { file } = detail;
    if (renamingFile || creationType) return;

    if (file.is_dir) {
      fileTabs.updateActivePath(file.path);
    } else {
      openWithDoubleClickAction(file);
    }
  }

  async function handleItemContextMenu(detail: any) {
    const { event: mouseEvent, fileName } = detail;
    // Stop the event here so it doesn't also reach the background handler
    // (handleContextMenu), which would reset the target and show the background menu.
    mouseEvent.stopPropagation();
    if (creationType) return;

    menuKey++;
    menuX = mouseEvent.clientX;
    menuY = mouseEvent.clientY;
    menuTargetFile = fileName;

    const currentSelection = get(selectedFiles);
    if (fileName && !currentSelection.has(fileName)) {
      fileSelection.clearSelection();
      const index = sortedFiles.findIndex(f => f.name === fileName);
      if (index !== -1) {
        fileSelection.selectFile(fileName, index);
      }
      menuSelection = new Set([fileName]);
    } else {
      menuSelection = new Set(currentSelection);
    }

    // The menu waits for this, so that its options don't move once it's open.
    showMenu = false;
    const opening = menuKey;
    const file = files.find(f => f.name === fileName);
    const canEdit = !!file && !file.is_dir && await canOpenInEditor(file);
    // Something else was right-clicked in the meantime.
    if (opening !== menuKey) return;
    menuCanEdit = canEdit;
    showMenu = true;
  }

  function handleContextMenu(event: MouseEvent) {
    event.preventDefault();
    event.stopPropagation();
    if (creationType) return;

    menuKey++;
    menuX = event.clientX;
    menuY = event.clientY;
    menuTargetFile = null;
    menuSelection = get(selectedFiles);
    showMenu = true;
  }

  async function handleItemDrop(detail: any) {
    const { event: dropEvent, file: targetFolder } = detail;
    const currentPath = $activeTab?.path;
    if (!currentPath) return;

    await fileDragDrop.handleItemDrop(dropEvent, targetFolder, currentPath, () => {
      directoryCache.invalidate(currentPath);
      loadFiles(currentPath, null, true);
    });
  }

  async function handleRenameSubmit(detail: any) {
    if (!renamingFile) return;
    const { newName } = detail;
    const currentPath = $activeTab?.path;
    if (currentPath && newName && newName !== renamingFile) {
      await renameFile(renamingFile, newName, currentPath, loadFiles);
    }
    renamingFile = null;
  }

  async function handleCreationConfirm(detail: any) {
    if (!creationType) return;
    const { name } = detail;
    if (!name) {
      creationType = null;
      return;
    }

    const currentPath = $activeTab?.path;
    const type = creationType;
    creationType = null;

    if (currentPath) {
      await createItem(type, name, currentPath, loadFiles);
    }
  }

  function handleCreationCancel() {
    creationType = null;
  }

  async function handleMenuAction(action: string, targetFileFromMenu: string | null) {
    const currentPath = $activeTab?.path;
    const targetFileName = targetFileFromMenu;
    const targetFile = targetFileName ? files.find(f => f.name === targetFileName) : null;
    const currentSelection = menuSelection;

    showMenu = false;

    if (!currentPath) return;

    if (action === 'refresh') {
      directoryCache.invalidate(currentPath);
      loadFiles(currentPath, null, true);
      return;
    }

    if (action === 'paste') {
      pasteFiles(currentPath, undefined, loadFiles);
      return;
    }

    if (action === 'copy') {
      copySelectedFiles(currentPath);
      return;
    }

    if (action === 'cut') {
      cutSelectedFiles(currentPath);
      return;
    }

    if (action === 'copy_path') {
      // With several items selected (including this one), all of them, in the order they're shown.
      const names = !targetFileName ? []
        : currentSelection.has(targetFileName) ? sortedFiles.map(f => f.name).filter(n => currentSelection.has(n))
        : [targetFileName];
      copyPaths(targetFileName ? names.map(n => joinPath(currentPath, n)) : [currentPath]);
      return;
    }

    if (action === 'new_folder') {
      creationType = 'folder';
      return;
    }

    if (action === 'new_file') {
      creationType = 'file';
      return;
    }

    if (action === 'mark_all_seen') {
      markSeen([currentPath]);
      return;
    }

    if (action === 'mark_seen' && targetFileName) {
      // With several items selected (including this one), mark them all.
      const names = currentSelection.size > 1 && currentSelection.has(targetFileName)
        ? [...currentSelection]
        : [targetFileName];
      markSeen(names.map(n => joinPath(currentPath, n)));
      return;
    }

    if (action === 'toggle_pin') {
      if (targetFile) pinnedItems.toggle(targetFile.path, targetFile.is_dir);
      else if (!targetFileName) pinnedItems.toggle(currentPath, true);
      return;
    }

    if (action === 'open_terminal') {
      openTerminalIn(targetFile?.is_dir ? targetFile.path : currentPath);
      return;
    }

    if (action === 'open_with') {
      openWithItem.set(targetFile ?? { path: currentPath, name: pathName(currentPath), is_dir: true });
      return;
    }

    if (action === 'open_in_last_app') {
      openInLastApp(targetFile?.path ?? currentPath);
      return;
    }

    if (!targetFileName) return;

    if (action === 'paste_into' && targetFile?.is_dir) {
      pasteFiles(currentPath, targetFile.path, loadFiles);
      return;
    }

    if (action === 'open') {
      if (targetFile?.is_dir) {
        fileTabs.updateActivePath(targetFile.path);
      } else if (targetFile) {
        openFile(targetFile);
      }
      return;
    }

    if (action === 'open_new_tab' && targetFile?.is_dir) {
      fileTabs.addTab(targetFile.path);
      return;
    }

    if (action === 'add_to_playlist') {
      // With several files selected (including this one), all the songs among them.
      const several = currentSelection.has(targetFileName);
      songsToAdd = sortedFiles.filter(f => !f.is_dir && isAudioFile(f.name) && (several ? currentSelection.has(f.name) : f.name === targetFileName));
      return;
    }

    if (action === 'edit_picture' && targetFile) {
      openImageEditor(targetFile.path, targetFile.name);
      return;
    }

    if (action === 'edit_audio' && targetFile) {
      openAudioEditor(targetFile.path, targetFile.name);
      return;
    }

    if (action === 'edit_video' && targetFile) {
      openVideoEditor(targetFile.path, targetFile.name);
      return;
    }

    if (action === 'open_in_editor' && targetFile) {
      openInEditor(targetFile);
      return;
    }

    if (action === 'rename') {
      renamingFile = targetFileName;
      return;
    }

    if (action === 'delete') {
      let filesToDelete: string[];
      if (currentSelection.size > 0 && currentSelection.has(targetFileName)) {
        filesToDelete = Array.from(currentSelection);
      } else {
        filesToDelete = [targetFileName];
      }

      if (filesToDelete.length === 0) return;

      await deleteFiles(filesToDelete, currentPath, loadFiles);
      return;
    }

    if (action === 'details') {
      if (targetFile) {
        detailsModalFile = targetFile;
        showDetailsModal = true;
      }
      return;
    }
  }

  function isTyping(target: EventTarget | null) {
    const el = target as HTMLElement | null;
    return !!el && (el.tagName === 'INPUT' || el.tagName === 'TEXTAREA' || el.tagName === 'SELECT' || el.isContentEditable);
  }

  function handleKeyDown(event: KeyboardEvent) {
    // This listens on the whole window: only act while the File Manager is on
    // screen, and never while typing in a text box (Backspace, Delete, Ctrl+A...).
    if ($currentView !== 'files') return;
    if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'f') {
      event.preventDefault();
      searchFocusRequest.update(n => n + 1);
      return;
    }
    // (Renaming/creating still gets through: Escape there is handled below.)
    if (isTyping(event.target) && !renamingFile && !creationType) return;
    if (event.key === 'Escape' && ($searchQuery || $deepSearch) && !renamingFile && !creationType) {
      clearSearch();
      return;
    }
    // Search results have their own keys; the folder shortcuts don't apply to them.
    if ($deepSearch) return;
    const ctx: KeyboardContext = {
      renamingFile,
      creationType,
      currentPath: $activeTab?.path,
      sortedFiles,
      fileGridRef,
      setRenamingFile: (name) => { renamingFile = name; },
      setCreationType: (type) => { creationType = type; },
      loadFiles,
      goBack: () => fileTabs.goBack(),
    };
    onKeyDown(event, ctx);
  }
</script>

<svelte:window
  on:keydown={handleKeyDown}
  on:dragover={(e) => { e.preventDefault(); }}
/>

<div
  class="file-manager"
  on:contextmenu={handleContextMenu}
  role="presentation"
>
  {#if $deepSearch}
    <SearchResults
      search={$deepSearch}
      onopen={openHit}
      onreveal={revealHit}
      ondetails={(hit) => { detailsModalFile = hit; showDetailsModal = true; }}
      onaddtoplaylist={(hit) => { songsToAdd = [hit]; }}
    />
  {:else}
  {#if $searchQuery.trim() && ranks}
    <div class="filter-bar">
      <span>
        {sortedFiles.length} match{sortedFiles.length === 1 ? '' : 'es'} in this folder
      </span>
      <button class="link" on:click={() => $activeTab && startDeepSearch($activeTab.path)}>
        Search subfolders too <kbd>Enter</kbd>
      </button>
      <span class="spacer"></span>
      <button class="link" on:click={clearSearch}>Clear <kbd>Esc</kbd></button>
    </div>
  {/if}
  {#if $viewMode === 'grid'}
    <FileGrid
      bind:this={fileGridRef}
      files={sortedFiles}
      {isLoading}
      {renamingFile}
      {creationType}
      {folderSizes}
      onbackgroundclick={handleBackgroundClick}
      onitemdblclick={handleItemDblClick}
      onitemcontextmenu={handleItemContextMenu}
      onitemdrop={handleItemDrop}
      onrenamesubmit={handleRenameSubmit}
      oncreationconfirm={handleCreationConfirm}
      oncreationcancel={handleCreationCancel}
    />
  {:else if $viewMode === 'list'}
    <FileListView
      bind:this={fileGridRef}
      files={sortedFiles}
      {isLoading}
      {renamingFile}
      {creationType}
      onbackgroundclick={handleBackgroundClick}
      onitemdblclick={handleItemDblClick}
      onitemcontextmenu={handleItemContextMenu}
      onitemdrop={handleItemDrop}
      onrenamesubmit={handleRenameSubmit}
      oncreationconfirm={handleCreationConfirm}
      oncreationcancel={handleCreationCancel}
    />
  {:else if $viewMode === 'details'}
    <FileDetailsView
      bind:this={fileGridRef}
      files={sortedFiles}
      {isLoading}
      {renamingFile}
      {creationType}
      onbackgroundclick={handleBackgroundClick}
      onitemdblclick={handleItemDblClick}
      onitemcontextmenu={handleItemContextMenu}
      onitemdrop={handleItemDrop}
      onrenamesubmit={handleRenameSubmit}
      oncreationconfirm={handleCreationConfirm}
      oncreationcancel={handleCreationCancel}
    />
  {/if}
  {/if}

  {#if showMenu}
    {#key menuKey}
      <ContextMenu
        x={menuX}
        y={menuY}
        options={getMenuOptions(menuTargetFile, files, menuHasGitDot, $activeTab?.path ?? '', menuCanEdit)}
        targetFile={menuTargetFile}
        onclose={() => { showMenu = false; }}
        onclick={handleMenuAction}
      />
    {/key}
  {/if}

  {#if songsToAdd.length}
    <AddToPlaylist songs={songsToAdd} onclose={() => { songsToAdd = []; }} />
  {/if}

  <FileDetailsModal
    open={showDetailsModal}
    filePath={detailsModalFile?.path || ''}
    fileName={detailsModalFile?.name || ''}
    isDir={detailsModalFile?.is_dir || false}
    onclose={() => { showDetailsModal = false; detailsModalFile = null; }}
  />
</div>

<style>
  .file-manager {
    height: 100%;
    width: 100%;
    display: flex;
    flex-direction: column;
    background-color: var(--bg-main);
    color: var(--text-main);
    position: relative;
  }
  .filter-bar {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 5px 12px;
    font-size: 12px;
    color: var(--text-muted);
    background: var(--bg-panel);
    border-bottom: 1px solid var(--border);
    flex-shrink: 0;
  }
  .filter-bar .spacer {
    flex: 1;
  }
  .link {
    background: none;
    border: none;
    padding: 0;
    color: var(--text-main);
    cursor: pointer;
    font-size: 12px;
  }
  .link:hover {
    text-decoration: underline;
  }
  kbd {
    font-family: inherit;
    font-size: 10px;
    padding: 0 4px;
    border: 1px solid var(--border);
    border-radius: 3px;
    color: var(--text-muted);
    margin-left: 2px;
  }
</style>