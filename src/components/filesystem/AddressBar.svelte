<script lang="ts">
  import { activeTab, fileTabs } from "$lib/stores/fileTabStore";
  import { fileDragDrop } from './hooks/useFileDragDrop';
  import { tick, onDestroy } from "svelte";
  import ViewModeSelector from './ViewModeSelector.svelte';
  import PinnedButton from './PinnedButton.svelte';
  import { searchQuery, deepSearch, searchFocusRequest, setQuery, startDeepSearch, clearSearch } from '$lib/stores/fileSearchStore';

  /**
   * One box for both: it shows the path as breadcrumbs; click it (or Ctrl+F)
   * to type. Text that looks like a path is a path (Enter goes there);
   * anything else searches: the folder is filtered as you type, Enter
   * searches subfolders too.
   */
  let isInputMode = false;
  let inputElement: HTMLInputElement;
  let text = "";
  let dragOverCrumb: number | null = null;

  $: currentPath = $activeTab?.path ?? "";
  $: parts = currentPath ? currentPath.split(/[\\/]/).filter(p => p !== "") : [];
  $: folderName = parts.length ? parts[parts.length - 1] : "this folder";
  $: searching = $searchQuery.trim() !== "";
  $: typedPath = isInputMode && looksLikePath(text);

  /** C:\..., \\server\..., /..., ~ or anything with a backslash: a path, not a search. */
  function looksLikePath(t: string) {
    const v = t.trim();
    return /^([a-zA-Z]:|\\\\|\/|~)/.test(v) || v.includes("\\");
  }

  // ---- Fitting the path: like Explorer, folders at the start are tucked
  // behind "…" until the rest fits, so the current folder stays readable.
  let crumbsEl: HTMLDivElement | null = null;
  let hiddenCount = 0;
  let fitRun = 0;
  let observer: ResizeObserver | null = null;
  $: visibleCrumbs = parts.map((part, i) => ({ part, i })).slice(hiddenCount);
  $: parts, crumbsEl, fitCrumbs();
  $: if (crumbsEl && !observer) {
    observer = new ResizeObserver(() => fitCrumbs());
    observer.observe(crumbsEl);
  } else if (!crumbsEl && observer) {
    observer.disconnect();
    observer = null;
  }
  onDestroy(() => observer?.disconnect());

  async function fitCrumbs() {
    const run = ++fitRun;
    hiddenCount = 0;
    await tick();
    while (run === fitRun && crumbsEl && crumbsEl.scrollWidth > crumbsEl.clientWidth && hiddenCount < parts.length - 1) {
      hiddenCount++;
      await tick();
    }
  }

  // Ctrl+F in the File Manager asks for the box (the counter starts at 0).
  $: if ($searchFocusRequest) openForSearch();

  function navigateTo(index: number) {
    let newPath = parts.slice(0, index + 1).join("\\");
    if (index === 0 && newPath.endsWith(":")) newPath += "\\";
    fileTabs.updateActivePath(newPath);
  }

  function getPathUpTo(index: number): string {
    let newPath = parts.slice(0, index + 1).join("\\");
    if (index === 0 && newPath.endsWith(":")) newPath += "\\";
    return newPath;
  }

  async function focusInput() {
    isInputMode = true;
    await tick();
    inputElement?.focus();
    inputElement?.select();
  }

  /** Click on the bar: edit the search if there is one, otherwise the path (all selected, so typing replaces it). */
  function enableInput() {
    text = searching ? $searchQuery : currentPath;
    focusInput();
  }

  function openForSearch() {
    text = $searchQuery;
    focusInput();
  }

  function handleInput() {
    // Typing a path never filters the folder.
    setQuery(looksLikePath(text) ? "" : text);
  }

  function handleKey(e: KeyboardEvent) {
    if (e.key === "Enter") {
      e.preventDefault();
      const v = text.trim();
      if (!v || v === currentPath) {
        isInputMode = false;
      } else if (looksLikePath(v)) {
        clearSearch();
        fileTabs.updateActivePath(v);
        isInputMode = false;
      } else if (currentPath) {
        startDeepSearch(currentPath);
      }
    } else if (e.key === "Escape") {
      e.preventDefault();
      clearSearch();
      text = "";
      isInputMode = false;
      inputElement?.blur();
    }
  }

  function handleBlur() { setTimeout(() => { isInputMode = false; }, 150); }

  function handleCrumbDragEnter(event: DragEvent, index: number) {
    const state = $fileDragDrop;
    if (!state.draggedFile) return;
    
    event.preventDefault();
    event.stopPropagation();
    dragOverCrumb = index;
  }

  function handleCrumbDragOver(event: DragEvent, index: number) {
    const state = $fileDragDrop;
    if (!state.draggedFile) return;
    
    event.preventDefault();
    event.stopPropagation();
    
    if (event.dataTransfer) {
      event.dataTransfer.dropEffect = "move";
    }
  }

  function handleCrumbDragLeave(event: DragEvent) {
    dragOverCrumb = null;
  }

  async function handleCrumbDrop(event: DragEvent, index: number) {
    event.preventDefault();
    event.stopPropagation();
    dragOverCrumb = null;

    const state = $fileDragDrop;
    if (!state.draggedFile) return;

    const destPath = getPathUpTo(index);
    const currentPath = $activeTab?.path;
    
    if (!currentPath) return;
    
    if (destPath === currentPath) {
      console.log("⚠️ Cannot drop into the same folder");
      return;
    }

    console.log(`📦 Moving ${state.draggedFiles.length} file(s) to breadcrumb:`, destPath);

    try {
      const { invoke } = await import('@tauri-apps/api/core');
      const { directoryCache } = await import('$lib/stores/directoryCacheStore');
      
      for (const fileName of state.draggedFiles) {
        const sourcePath = `${currentPath}\\${fileName}`;
        
        if (destPath.startsWith(sourcePath + '\\') || destPath.startsWith(sourcePath + '/')) {
          alert(`Cannot move "${fileName}" into its own subdirectory`);
          continue;
        }
        
        console.log(`📦 Moving: ${sourcePath} -> ${destPath}`);
        await invoke('move_item', { src: sourcePath, dest: destPath });
      }
      
      directoryCache.invalidate(currentPath);
      directoryCache.invalidate(destPath);
      window.dispatchEvent(new CustomEvent('force-file-refresh'));
      fileDragDrop.handleDragEnd();
    } catch (err) {
      console.error("❌ Move error:", err);
      alert("Move failed: " + err);
    }
  }
</script>

<!-- Drag region: Tauri only drags when the clicked element itself has the attribute -->
<div class="address-container" data-tauri-drag-region>
    <div class="address-bar" class:searching={searching && !typedPath}>
      {#if isInputMode}
        <span class="lead-icon" title={typedPath ? "Enter goes to this path" : "Searching " + folderName}>
          {#if typedPath}
            <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" aria-hidden="true"><path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"></path></svg>
          {:else}
            <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" aria-hidden="true"><circle cx="11" cy="11" r="7"></circle><line x1="21" y1="21" x2="16.65" y2="16.65"></line></svg>
          {/if}
        </span>
        <input
          bind:this={inputElement}
          type="text"
          bind:value={text}
          on:input={handleInput}
          on:keydown={handleKey}
          on:blur={handleBlur}
          class="path-input"
          placeholder="Search {folderName}, or type a path"
          spellcheck="false"
          aria-label="Path or search"
        />
        {#if searching && !typedPath && !$deepSearch}
          <button class="bar-btn" on:mousedown|preventDefault on:click={() => currentPath && startDeepSearch(currentPath)} title="Search subfolders too (Enter)">↵</button>
        {/if}
      {:else if searching}
        <!-- Not typing, but a search is on: show it instead of the path. -->
        <button class="search-chip" on:click={enableInput} title="Edit search">
          <svg class="lead-icon" width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" aria-hidden="true"><circle cx="11" cy="11" r="7"></circle><line x1="21" y1="21" x2="16.65" y2="16.65"></line></svg>
          <span class="chip-query">{$searchQuery}</span>
          <span class="chip-where">in {folderName}{$deepSearch ? " and subfolders" : ""}</span>
        </button>
        <button class="bar-btn" on:click={() => { clearSearch(); text = ""; }} title="Clear search (Esc)" aria-label="Clear search">✕</button>
      {:else}
        <!-- svelte-ignore a11y-click-events-have-key-events -->
        <div class="breadcrumbs" bind:this={crumbsEl} on:click={enableInput} role="textbox" tabindex="0">
          {#if hiddenCount > 0}
            <button class="crumb more" title={parts.slice(0, hiddenCount).join("\\")} on:click|stopPropagation={() => navigateTo(hiddenCount - 1)}>…</button>
            <span class="divider">›</span>
          {/if}
          {#each visibleCrumbs as { part, i } (i)}
            <button 
              class="crumb"
              class:last={i === parts.length - 1}
              class:alone={i === parts.length - 1 && hiddenCount === parts.length - 1}
              title={part}
              class:drag-over={dragOverCrumb === i}
              on:click|stopPropagation={() => navigateTo(i)}
              on:dragenter={(e) => handleCrumbDragEnter(e, i)}
              on:dragover={(e) => handleCrumbDragOver(e, i)}
              on:dragleave={handleCrumbDragLeave}
              on:drop={(e) => handleCrumbDrop(e, i)}
            >
              {part}
            </button>
            <span class="divider">›</span>
          {/each}
          <div class="spacer"></div>
        </div>
      {/if}
    </div>

    <PinnedButton />

    <ViewModeSelector />

    <div class="nav-controls">
      <button class="nav-btn" disabled={!$activeTab || $activeTab.historyIndex <= 0} on:click={() => fileTabs.goBack()}>&lt;</button>
      <button class="nav-btn" disabled={!$activeTab || $activeTab.historyIndex >= $activeTab.history.length - 1} on:click={() => fileTabs.goForward()}>&gt;</button>
    </div>
</div>

<style>
  .address-container { 
    display: flex; 
    align-items: center; 
    width: 100%; 
    height: 100%; 
    padding-right: 10px; 
    gap: 8px;
  }
  .nav-controls { display: flex; gap: 2px; margin-left: 6px; -webkit-app-region: no-drag; }
  
  .nav-btn { 
    background: transparent; border: none; 
    color: var(--text-muted);
    width: 22px; height: 22px; border-radius: 4px; cursor: pointer; display: flex; align-items: center; justify-content: center; font-weight: bold; 
  }
  .nav-btn:hover:not(:disabled) { 
    background: var(--hover-bg);
    color: var(--text-main);
  }
  .nav-btn:disabled { color: var(--text-muted); opacity: 0.3; cursor: default; }

  .address-bar { 
    flex: 1; height: 22px;
    background: var(--bg-input);
    border: 1px solid var(--border);
    border-radius: 4px; display: flex; align-items: center; overflow: hidden; 
    color: var(--text-main);
    -webkit-app-region: no-drag; 
    min-width: 120px;
  }

  .path-input { width: 100%; height: 100%; background: transparent; border: none; color: inherit; padding: 0 8px; font-size: 13px; outline: none; }
  .breadcrumbs { display: flex; align-items: center; height: 100%; width: 100%; min-width: 0; cursor: text; padding-left: 4px; overflow: hidden; }
  
  .crumb { 
    background: transparent; border: none; 
    color: var(--text-muted);
    cursor: pointer; padding: 0 4px; font-size: 13px; height: 18px; border-radius: 3px;
    transition: all 0.15s;
    white-space: nowrap; flex-shrink: 0;
  }
  .crumb.last { color: var(--text-main); }
  /* Only once every other folder is tucked away does the current one shrink. */
  .crumb.last.alone { flex-shrink: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; }
  .crumb:hover { 
    background: var(--hover-bg);
    color: var(--text-main);
  }
  .crumb.drag-over {
    background: rgba(59, 130, 246, 0.3);
    color: var(--text-main);
    outline: 2px dashed #3b82f6;
    outline-offset: -2px;
  }
  
  .address-bar.searching { border-color: var(--border-focus); }
  .lead-icon { flex-shrink: 0; color: var(--text-muted); margin-left: 7px; display: flex; }
  .bar-btn {
    flex-shrink: 0;
    background: transparent; border: none;
    color: var(--text-muted);
    cursor: pointer; font-size: 11px; line-height: 1;
    padding: 2px 6px; margin-right: 2px; border-radius: 3px;
  }
  .bar-btn:hover { background: var(--hover-bg); color: var(--text-main); }
  .search-chip {
    flex: 1; min-width: 0; height: 100%;
    display: flex; align-items: center; gap: 6px;
    background: transparent; border: none; padding: 0 8px 0 0;
    cursor: text; font-size: 13px; text-align: left;
    color: var(--text-main);
  }
  .chip-query { white-space: nowrap; overflow: hidden; text-overflow: ellipsis; flex-shrink: 1; min-width: 20px; }
  .chip-where { white-space: nowrap; overflow: hidden; text-overflow: ellipsis; color: var(--text-muted); font-size: 12px; flex-shrink: 2; min-width: 0; }

  .divider { color: var(--text-muted); font-size: 14px; margin: 0 2px; flex-shrink: 0; }
  .spacer { flex: 1 1 8px; min-width: 8px; height: 100%; }
</style>