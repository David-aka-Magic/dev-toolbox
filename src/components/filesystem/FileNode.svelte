<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { tick, onDestroy, onMount } from "svelte";
  import { fileTabs } from "$lib/stores/fileTabStore";
  import { fileDragDrop } from './hooks/useFileDragDrop';
  import { isSamePath, isInsidePath, isShown, parentPath } from './hooks/fileUtils';
  import { getSideBarMenu } from './hooks/sideBarMenu';
  import { refreshIfShown, renameFile } from './hooks/useFileActions';
  import { onFolderChange } from '$lib/stores/directoryCacheStore';
  import { watchFolder } from '$lib/stores/gitDecorationStore';
  import { settings } from '$lib/stores/settingsStore';
  import GitDot from './GitDot.svelte';
  import FileIcon from '../ui/FileIcon.svelte';

  export let name: string;
  export let path: string;
  export let isDir: boolean;
  export let depth: number = 0;
  export let isRoot: boolean = false;
  /**
   * The folder this tree should follow (the file manager's folder, or the terminal's).
   * Folders on the way to it open automatically and it gets highlighted and scrolled to.
   */
  export let trackPath: string = '';
  /**
   * Also open the tracked folder itself, so its files show (the terminal's tree:
   * cd into a folder and see what's in it without ls). The file manager leaves
   * it closed, since its main view already shows those files.
   */
  export let openTracked: boolean = false;

  let isOpen = isRoot;
  let children: any[] = [];
  let loading = false;
  let isDragOver = false;
  let rowEl: HTMLElement;
  // True when this folder was opened by tracking (not by the user clicking it),
  // so it can be closed again when the tracked folder moves elsewhere.
  let autoOpened = false;

  // Git dots for this folder's children, only while it's open.
  let unwatchGit: (() => void) | null = null;
  $: if (isDir && isOpen && !unwatchGit) {
    unwatchGit = watchFolder(path);
  } else if (!(isDir && isOpen) && unwatchGit) {
    unwatchGit();
    unwatchGit = null;
  }
  onDestroy(() => unwatchGit?.());

  // A hidden folder still shows while you're in it.
  $: shownChildren = children.filter(c => isShown(c, $settings.fileShowHidden) || isSamePath(trackPath, c.path) || isInsidePath(trackPath, c.path));

  $: isCurrent = isSamePath(trackPath, path);
  $: isActive = isCurrent || (isDir && isInsidePath(trackPath, path));

  // Re-run whenever the tracked folder changes.
  $: syncWithTrackPath(trackPath);

  // Bring the current folder into view once it's rendered.
  // When the folder is opened too (terminal), put it at the top of the side bar
  // so its files show below it; otherwise just scroll it into view.
  $: if (isCurrent && rowEl) {
    tick().then(() => (openTracked ? scrollToTop() : rowEl?.scrollIntoView({ block: 'nearest' })));
  }

  /** Scroll the side bar (not the whole page) so this row sits at its top. */
  function scrollToTop() {
    let box = rowEl?.parentElement;
    while (box && !(box.scrollHeight > box.clientHeight && /auto|scroll/.test(getComputedStyle(box).overflowY))) {
      box = box.parentElement;
    }
    if (!box || !rowEl) return;
    const offset = rowEl.getBoundingClientRect().top - box.getBoundingClientRect().top;
    box.scrollTop += offset - 4;
  }

  $: if (isRoot && children.length === 0 && !loading) {
    loadChildren();
  }

  async function syncWithTrackPath(target: string) {
    if (!isDir || !target) return;

    if (isInsidePath(target, path)) {
      // The tracked folder is somewhere below this one: open it.
      if (!isOpen) {
        isOpen = true;
        autoOpened = true;
      }
      // Load children if we haven't yet, or reload if the next folder on the way
      // isn't in our list (e.g. it was created after we last loaded).
      const hasNextStep = children.some(c => c.is_dir && (isSamePath(target, c.path) || isInsidePath(target, c.path)));
      if (!loading && (children.length === 0 || !hasNextStep)) {
        await loadChildren();
      }
    } else if (openTracked && isSamePath(target, path)) {
      // This is the tracked folder: open it and show what's in it now.
      if (!isOpen) {
        isOpen = true;
        autoOpened = true;
      }
      if (!loading) await loadChildren();
      // Its files are in now, so there's room to bring it to the top.
      await tick();
      if (isSamePath(trackPath, path)) scrollToTop();
    } else if (autoOpened && !isSamePath(target, path)) {
      // We only opened to show the way to the tracked folder, and it's no longer
      // below us: close again so the tree keeps mirroring where you are.
      isOpen = false;
      autoOpened = false;
    }
  }

  async function loadChildren() {
    if (!isDir) return;
    loading = true;
    try {
      children = await invoke("read_directory", { path });
    } catch (err) {
      console.error(err);
    }
    loading = false;
  }

  // Keeps up with changes made here or in the main view. Without showing that it's
  // loading, as that would close the folders that are open in this one.
  onMount(() => {
    if (!isDir) return;
    return onFolderChange(async (folder) => {
      if (folder !== null && !isSamePath(folder, path)) return;
      if (!isOpen && children.length === 0) return;
      try {
        children = await invoke("read_directory", { path });
      } catch {
        // It's gone, and so will this be.
      }
    });
  });

  // ---- The right-click menu, and renaming from it
  const { open: openMenu, target: menuTarget, renaming } = getSideBarMenu();

  function selectName(input: HTMLInputElement) {
    input.focus();
    const dot = name.lastIndexOf('.');
    input.setSelectionRange(0, isDir || dot <= 0 ? name.length : dot);
  }

  function endRename(newName: string) {
    // Taking the text box away also ends it.
    if ($renaming !== path) return;
    $renaming = null;
    renameFile(name, newName.trim(), parentPath(path), refreshIfShown);
  }

  function handleRenameKeydown(event: KeyboardEvent) {
    // The main view has keys of its own.
    event.stopPropagation();
    if (event.key === 'Enter') endRename(event.currentTarget instanceof HTMLInputElement ? event.currentTarget.value : name);
    if (event.key === 'Escape') $renaming = null;
  }

  async function handleClick(event: MouseEvent) {
    if (event.ctrlKey || event.metaKey) {
      event.preventDefault();
      event.stopPropagation();
      
      if (isDir) {
        fileTabs.updateActivePath(path);
      } else {
        const parentPath = path.split(/[\\/]/).slice(0, -1).join('\\');
        if (parentPath) {
          fileTabs.updateActivePath(parentPath);
        }
      }
      return;
    }

    if (isDir) {
      isOpen = !isOpen;
      // A manual toggle wins: tracking won't close this folder on its own.
      autoOpened = false;
      if (isOpen && children.length === 0) {
        await loadChildren();
      }
    }
  }

  function handleDragEnter(event: DragEvent) {
    if (!isDir) return;
    
    const state = $fileDragDrop;
    if (!state.draggedFile) return;
    
    event.preventDefault();
    event.stopPropagation();
    isDragOver = true;
  }

  function handleDragOver(event: DragEvent) {
    if (!isDir) return;
    
    const state = $fileDragDrop;
    if (!state.draggedFile) return;
    
    event.preventDefault();
    event.stopPropagation();
  }

  function handleDragLeave(event: DragEvent) {
    isDragOver = false;
  }

  async function handleDrop(event: DragEvent) {
    event.preventDefault();
    event.stopPropagation();
    isDragOver = false;

    if (!isDir) return;

    const state = $fileDragDrop;
    if (!state.draggedFile) return;

    const sourcePath = state.draggedFilePath;
    const targetPath = `${path}\\${state.draggedFile}`;

    if (sourcePath === targetPath) return;

    try {
      await invoke('move_item', { src: sourcePath, dest: path });
      await loadChildren();
    } catch (err) {
      console.error('Drop failed:', err);
    }
  }
</script>

<div class="file-node">
  {#if $renaming === path}
  <div bind:this={rowEl} class="node-row" style="padding-left: {depth * 12 + 8}px">
    <span class="chevron-placeholder"></span>
    <FileIcon {name} {isDir} open={isOpen} />
    <input
      class="rename-input"
      value={name}
      aria-label="New name"
      spellcheck="false"
      use:selectName
      on:keydown={handleRenameKeydown}
      on:blur={(e) => endRename(e.currentTarget.value)}
      on:contextmenu|stopPropagation
    />
  </div>
  {:else}
  <button
    bind:this={rowEl}
    class="node-row"
    class:active={isActive}
    class:current={isCurrent}
    class:drag-over={isDragOver}
    class:menu-open={$menuTarget?.kind === 'tree' && $menuTarget.path === path}
    style="padding-left: {depth * 12 + 8}px"
    on:click={handleClick}
    on:contextmenu={(e) => openMenu(e, { path, name, is_dir: isDir, kind: 'tree' })}
    on:dragenter={handleDragEnter}
    on:dragover={handleDragOver}
    on:dragleave={handleDragLeave}
    on:drop={handleDrop}
    title="Ctrl+Click to open in file manager, right-click for more"
  >
    {#if isDir}
      <svg class="chevron" class:open={isOpen} viewBox="0 0 12 12" aria-hidden="true"><path d="M4.5 2.5 8 6 4.5 9.5" /></svg>
    {:else}
      <span class="chevron-placeholder"></span>
    {/if}
    <FileIcon {name} {isDir} open={isOpen} />
    <span class="name">{name}</span>
    <GitDot {path} {name} {isDir} />
  </button>
  {/if}

  {#if isDir && isOpen}
    <div class="children" style="--guide-x: {depth * 12 + 14}px">
      {#if loading}
        <div class="loading" style="padding-left: {(depth + 1) * 12 + 8}px">Loading...</div>
      {:else}
        {#each shownChildren as child (child.path)}
          <svelte:self 
            name={child.name} 
            path={child.path} 
            isDir={child.is_dir}
            depth={depth + 1}
            {trackPath}
            {openTracked}
          />
        {/each}
      {/if}
    </div>
  {/if}
</div>

<style>
  .file-node {
    user-select: none;
  }

  .node-row {
    display: flex;
    box-sizing: border-box;
    align-items: center;
    gap: 5px;
    padding: 4px 8px;
    cursor: pointer;
    border: none;
    background: transparent;
    color: var(--text-muted);
    font-size: 12px;
    width: 100%;
    text-align: left;
    border-radius: 3px;
    transition: background-color 0.1s;
  }

  .node-row:hover {
    background-color: var(--hover-bg);
    color: var(--text-main);
  }

  .node-row.active {
    background-color: var(--selection);
    color: var(--text-main);
  }

  /* The folder you're actually in (not just a parent on the way to it) */
  .node-row.current {
    box-shadow: inset 2px 0 0 var(--border-focus);
    font-weight: 600;
  }

  .node-row.drag-over {
    background-color: rgba(59, 130, 246, 0.3);
    outline: 2px dashed #3b82f6;
  }

  /* What the right-click menu is for */
  .node-row.menu-open {
    background-color: var(--hover-bg);
    color: var(--text-main);
    outline: 1px solid var(--border-focus);
    outline-offset: -1px;
  }

  .rename-input {
    flex: 1;
    min-width: 0;
    padding: 1px 4px;
    border: 1px solid var(--border-focus);
    border-radius: 2px;
    outline: none;
    background: var(--bg-input);
    color: var(--text-main);
    font: inherit;
    user-select: text;
  }

  .chevron {
    flex: none;
    width: 12px;
    height: 12px;
    fill: none;
    stroke: var(--text-muted);
    stroke-width: 1.3;
    stroke-linecap: round;
    stroke-linejoin: round;
    transition: transform 0.15s;
  }

  .chevron.open {
    transform: rotate(90deg);
  }

  .chevron-placeholder {
    flex: none;
    width: 12px;
  }

  .name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .children {
    position: relative;
    display: flex;
    flex-direction: column;
  }

  /* The line showing what's in this folder */
  .children::before {
    content: '';
    position: absolute;
    top: 0;
    bottom: 0;
    left: var(--guide-x);
    width: 1px;
    background: color-mix(in srgb, var(--text-muted) 35%, transparent);
    pointer-events: none;
  }

  .loading {
    font-size: 11px;
    color: var(--text-muted);
    padding: 4px 8px;
  }
</style>