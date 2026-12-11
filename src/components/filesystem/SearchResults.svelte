<script lang="ts">
  import { settings } from '$lib/stores/settingsStore';
  import { fileTabs } from '$lib/stores/fileTabStore';
  import { openTerminalIn } from '$lib/stores/terminalStore';
  import { stopDeepSearch, clearSearch, type DeepSearch, type SearchHit } from '$lib/stores/fileSearchStore';
  import { getDisplayName, isAudioFile } from './hooks/fileUtils';
  import FileIcon from '../ui/FileIcon.svelte';
  import HistoryButtons from './HistoryButtons.svelte';
  import { topBar } from './hooks/topBar';
  import { copyPaths } from './hooks/useClipboardActions';
  import { canOpenInEditor, openInEditor, openInLastApp } from './hooks/useFileActions';
  import { openWithOptions } from './hooks/useContextMenu';
  import { openWithItem } from '$lib/stores/openWithStore';
  import ContextMenu from '../ui/ContextMenu.svelte';

  /**
   * Results of "search subfolders". Results come from many folders, so they get
   * their own list rather than the folder views (which identify items by name
   * within one folder).
   */
  let {
    search,
    onopen,
    onreveal,
    ondetails,
    onaddtoplaylist,
  }: {
    search: DeepSearch;
    /** Double-click / Enter: a folder is opened, a file opened like a double-click in the folder view. */
    onopen: (hit: SearchHit) => void;
    /** Go to the folder holding this item, with it selected. */
    onreveal: (hit: SearchHit) => void;
    ondetails: (hit: SearchHit) => void;
    onaddtoplaylist: (hit: SearchHit) => void;
  } = $props();

  let selected = $state(0);
  let list = $state<HTMLDivElement>();
  let menu = $state<{ x: number; y: number; hit: SearchHit; canEdit: boolean } | null>(null);
  let menuRequest = 0;

  // A new search starts back at the top.
  $effect(() => {
    void search.id;
    selected = 0;
  });

  const rootName = $derived(search.root.split(/[\\/]/).filter(Boolean).pop() ?? search.root);

  function formatSize(bytes: number | null): string {
    if (bytes === null) return '';
    if (bytes === 0) return '0 B';
    const sizes = ['B', 'KB', 'MB', 'GB', 'TB'];
    const i = Math.min(Math.floor(Math.log(bytes) / Math.log(1024)), sizes.length - 1);
    return parseFloat((bytes / Math.pow(1024, i)).toFixed(1)) + ' ' + sizes[i];
  }

  function formatDate(ts: number | null): string {
    if (!ts) return '';
    return new Date(ts * 1000).toLocaleDateString(undefined, {
      year: 'numeric', month: 'short', day: 'numeric', hour: '2-digit', minute: '2-digit',
    });
  }

  function onKey(e: KeyboardEvent) {
    const n = search.hits.length;
    if (!n) return;
    if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      e.preventDefault();
      selected = Math.max(0, Math.min(n - 1, selected + (e.key === 'ArrowDown' ? 1 : -1)));
      list?.querySelector<HTMLElement>(`[data-i="${selected}"]`)?.scrollIntoView({ block: 'nearest' });
    } else if (e.key === 'Enter') {
      e.preventDefault();
      onopen(search.hits[selected]);
    }
  }

  async function openMenu(e: MouseEvent, hit: SearchHit, i: number) {
    e.preventDefault();
    e.stopPropagation();
    selected = i;
    const { clientX: x, clientY: y } = e;
    const request = ++menuRequest;
    menu = null;
    const canEdit = !hit.is_dir && (await canOpenInEditor(hit));
    if (request === menuRequest) menu = { x, y, hit, canEdit };
  }

  const menuOptions = $derived(
    menu
      ? [
          { label: 'Open', action: 'open' },
          ...(menu.hit.is_dir
            ? [
                { label: 'Open in New Tab', action: 'open_new_tab' },
                { label: 'Open Terminal Here', action: 'open_terminal' },
                ...openWithOptions(),
              ]
            : [
                ...(menu.canEdit ? [{ label: 'Open in Editor', action: 'open_in_editor' }] : []),
                { label: 'Open With…', action: 'open_with' },
                ...(isAudioFile(menu.hit.name) ? [{ label: 'Add to Playlist…', action: 'add_to_playlist' }] : []),
              ]),
          { label: 'Show in Folder', action: 'reveal' },
          { label: 'SEPARATOR', action: '' },
          { label: 'Copy Path', action: 'copy_path' },
          { label: 'Details', action: 'details' },
        ]
      : []
  );

  async function onMenu(action: string) {
    const hit = menu?.hit;
    menu = null;
    if (!hit) return;
    if (action === 'open') onopen(hit);
    else if (action === 'open_new_tab') fileTabs.addTab(hit.path);
    else if (action === 'open_terminal') openTerminalIn(hit.path);
    else if (action === 'open_in_editor') openInEditor(hit);
    else if (action === 'open_with') openWithItem.set(hit);
    else if (action === 'open_in_last_app') openInLastApp(hit.path);
    else if (action === 'reveal') onreveal(hit);
    else if (action === 'copy_path') await copyPaths([hit.path]);
    else if (action === 'add_to_playlist') onaddtoplaylist(hit);
    else if (action === 'details') ondetails(hit);
  }
</script>

<div class="results" role="presentation" oncontextmenu={(e) => { e.preventDefault(); e.stopPropagation(); }}>
  <div class="status" use:topBar>
    <HistoryButtons />
    {#if search.error}
      <span class="error">{search.error}</span>
    {:else if search.running}
      <span class="spinner" aria-hidden="true"></span>
      <span>Searching <strong>{rootName}</strong>… {search.hits.length.toLocaleString()} found · {search.scanned.toLocaleString()} folders</span>
    {:else}
      <span>
        {search.hits.length.toLocaleString()} result{search.hits.length === 1 ? '' : 's'} for
        “{search.query}” in <strong title={search.root}>{rootName}</strong>
        <span class="muted">· {search.scanned.toLocaleString()} folders</span>
      </span>
    {/if}
    {#if search.truncated}
      <span class="warn">Stopped at {search.hits.length.toLocaleString()}: try a more specific search.</span>
    {/if}
    <span class="spacer"></span>
    {#if search.running}
      <button class="btn" onclick={stopDeepSearch}>Stop</button>
    {/if}
    <button class="btn" onclick={clearSearch} title="Back to the folder (Esc)">Close search</button>
  </div>

  <div class="header-row">
    <span class="col-icon"></span>
    <span class="col-name">Name</span>
    <span class="col-folder">Folder</span>
    <span class="col-modified">Date Modified</span>
    <span class="col-size">Size</span>
  </div>

  <div class="file-list" bind:this={list} tabindex="0" role="listbox" aria-label="Search results" onkeydown={onKey}>
    {#if !search.running && !search.error && search.hits.length === 0}
      <div class="empty">
        <p>No matches below this folder.</p>
        <p class="muted">Folders skipped while searching: AppData, node_modules, {$settings.fileShowHidden ? '.git and build output' : 'build output and hidden folders'}.</p>
      </div>
    {/if}
    {#each search.hits as hit, i (hit.path)}
      <div
        class="row"
        class:selected={selected === i}
        data-i={i}
        role="option"
        aria-selected={selected === i}
        tabindex="-1"
        onclick={() => (selected = i)}
        ondblclick={() => onopen(hit)}
        oncontextmenu={(e) => openMenu(e, hit, i)}
        onkeydown={onKey}
      >
        <span class="col-icon"><FileIcon name={hit.name} isDir={hit.is_dir} /></span>
        <span class="col-name" title={hit.path}>{getDisplayName(hit, $settings.fileShowExtensions)}</span>
        <button class="col-folder link" title="Show in folder: {hit.folder || rootName}" onclick={(e) => { e.stopPropagation(); onreveal(hit); }}>
          {hit.folder || rootName}
        </button>
        <span class="col-modified">{formatDate(hit.modified)}</span>
        <span class="col-size">{hit.is_dir ? '' : formatSize(hit.size)}</span>
      </div>
    {/each}
  </div>

  {#if menu}
    <ContextMenu x={menu.x} y={menu.y} options={menuOptions} targetFile={menu.hit.name} onclose={() => (menu = null)} onclick={onMenu} />
  {/if}
</div>

<style>
  .results {
    container-type: inline-size;
    flex: 1;
    display: flex;
    flex-direction: column;
    overflow: hidden;
    min-height: 0;
  }
  .status {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 4px 8px;
    font-size: 12px;
    color: var(--text-main);
    background: var(--bg-panel);
    border-bottom: 1px solid var(--border);
    flex-shrink: 0;
  }
  .spacer {
    flex: 1;
  }
  .muted {
    color: var(--text-muted);
  }
  .warn {
    color: #d29922;
  }
  .error {
    color: #f85149;
  }
  .btn {
    background: transparent;
    border: 1px solid var(--border);
    color: var(--text-main);
    border-radius: 4px;
    padding: 2px 10px;
    font-size: 12px;
    cursor: pointer;
  }
  .btn:hover {
    background: var(--hover-bg);
  }
  .spinner {
    width: 10px;
    height: 10px;
    border: 2px solid var(--border);
    border-top-color: var(--border-focus);
    border-radius: 50%;
    animation: spin 0.8s linear infinite;
  }
  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }
  .header-row {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 8px 14px;
    background: var(--bg-panel);
    border-bottom: 1px solid var(--border);
    font-size: 12px;
    font-weight: 600;
    color: var(--text-muted);
    flex-shrink: 0;
  }
  .file-list {
    flex: 1;
    overflow-y: auto;
    padding: 4px;
    outline: none;
  }
  .empty {
    padding: 24px;
    font-size: 13px;
  }
  .empty p {
    margin: 0 0 6px;
  }
  .row {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 6px 10px;
    border-radius: 4px;
    border: 1px solid transparent;
    color: var(--text-muted);
    user-select: none;
    -webkit-user-select: none;
    cursor: default;
  }
  .row:hover {
    background: var(--hover-bg);
    color: var(--text-main);
  }
  .row.selected {
    background: var(--selection);
    color: var(--text-main);
    border-color: var(--border-focus);
  }
  .col-icon {
    width: 24px;
    font-size: 16px;
    display: flex;
    justify-content: center;
    flex-shrink: 0;
  }
  .col-name {
    flex: 2;
    min-width: 140px;
    font-size: 13px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .col-folder {
    flex: 1.5;
    min-width: 100px;
    font-size: 12px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    text-align: left;
  }
  .link {
    background: none;
    border: none;
    padding: 0;
    color: var(--text-muted);
    cursor: pointer;
    font-family: inherit;
  }
  .link:hover {
    color: var(--text-main);
    text-decoration: underline;
  }
  .col-modified {
    width: 150px;
    font-size: 12px;
    flex-shrink: 0;
  }
  .col-size {
    width: 80px;
    text-align: right;
    font-size: 12px;
    flex-shrink: 0;
  }
  @container (max-width: 640px) {
    .col-modified {
      display: none;
    }
  }
</style>
