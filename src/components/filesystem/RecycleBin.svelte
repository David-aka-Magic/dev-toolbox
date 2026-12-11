<script lang="ts">
  // What the file manager shows in place of a folder when its tab is at the Recycle Bin.
  import { invoke } from '@tauri-apps/api/core';
  import { onDestroy } from 'svelte';
  import { directoryCache } from '$lib/stores/directoryCacheStore';
  import { clearSearch, searchFocusRequest, searchQuery } from '$lib/stores/fileSearchStore';
  import { fileTabs } from '$lib/stores/fileTabStore';
  import { currentView } from '$lib/stores/viewStore';
  import { confirmAction, showMessage } from '$lib/utils/confirmDialog';
  import ContextMenu from '../ui/ContextMenu.svelte';
  import FileIcon from '../ui/FileIcon.svelte';
  import HistoryButtons from './HistoryButtons.svelte';
  import { topBar } from './hooks/topBar';
  import { folderName, formatFileSize } from './hooks/fileUtils';

  /** Matches RecycledItem in src-tauri/src/recycle_bin.rs */
  type RecycledItem = { id: string; name: string; folder: string; is_dir: boolean; size: number | null; deleted: number };
  type SortField = 'name' | 'folder' | 'deleted' | 'size';

  const COLUMNS: { field: SortField; label: string }[] = [
    { field: 'name', label: 'Name' },
    { field: 'folder', label: 'Was in' },
    { field: 'deleted', label: 'Deleted' },
    { field: 'size', label: 'Size' },
  ];

  let items = $state.raw<RecycledItem[]>([]);
  let loading = $state(true);
  let error = $state('');
  /** What's being done to the items, when that takes a while. */
  let busy = $state('');
  let restored = $state.raw<RecycledItem[]>([]);

  let selected = $state.raw(new Set<string>());
  /** Where a Shift+click selects from. */
  let anchor = '';
  let menu = $state.raw<{ x: number; y: number } | null>(null);

  let sortField = $state<SortField>('deleted');
  let descending = $state(true);

  const shown = $derived.by(() => {
    const words = $searchQuery.trim().toLowerCase();
    const matching = words ? items.filter((item) => item.name.toLowerCase().includes(words)) : [...items];
    const direction = descending ? -1 : 1;
    return matching.sort((a, b) => {
      const order =
        sortField === 'deleted' ? a.deleted - b.deleted
        : sortField === 'size' ? (a.size ?? -1) - (b.size ?? -1)
        : a[sortField].localeCompare(b[sortField], undefined, { numeric: true });
      return order * direction || a.name.localeCompare(b.name);
    });
  });
  /** Only what's on screen, so a search never acts on something it hides. */
  const chosen = $derived(shown.filter((item) => selected.has(item.id)));

  let loads = 0;

  async function load() {
    const run = ++loads;
    try {
      const found = await invoke<RecycledItem[]>('recycle_bin_list');
      if (run !== loads) return;
      items = found;
      error = '';
    } catch (e) {
      if (run !== loads) return;
      error = String(e);
    }
    loading = false;
  }

  // Again each time the file manager comes back on screen, as the other tools delete things too.
  $effect(() => {
    if ($currentView === 'files') load();
  });

  // Something was deleted from the side bar.
  $effect(() => {
    window.addEventListener('force-file-refresh', load);
    return () => window.removeEventListener('force-file-refresh', load);
  });

  // A search belongs to the folder it was typed in.
  clearSearch();
  onDestroy(clearSearch);

  const things = (list: RecycledItem[]) => (list.length === 1 ? `"${list[0].name}"` : `${list.length} items`);

  /** Does something to the items, says what went wrong, and shows what's in the bin after it. */
  async function act(doing: string, command: string, list: RecycledItem[], failed: string): Promise<boolean> {
    busy = doing;
    restored = [];
    let problems: string[];
    try {
      problems = await invoke<string[]>(command, { ids: list.map((item) => item.id) });
    } catch (e) {
      problems = [String(e)];
    }
    selected = new Set();
    await load();
    busy = '';
    // Not waited for, so the bin is already up to date behind it.
    if (problems.length) showMessage(problems.join('\n'), { title: failed });
    return !problems.length;
  }

  async function restore(list: RecycledItem[]) {
    if (!list.length || busy) return;
    const ok = await act('Putting back…', 'recycle_bin_restore', list, "Some things couldn't be put back");
    // The folders they're in again have changed.
    directoryCache.invalidateAll();
    if (ok) restored = list;
  }

  async function deleteForGood(list: RecycledItem[], everything = false) {
    if (!list.length || busy) return;
    const sure = await confirmAction(
      `Delete ${everything && list.length > 1 ? `all ${list.length} items` : things(list)} for good?\n\nThis can't be undone.`,
      { title: everything ? 'Empty Recycle Bin' : 'Delete for good', confirm: everything ? 'Empty' : 'Delete', danger: true },
    );
    if (sure) await act('Deleting…', 'recycle_bin_delete', list, "Some things couldn't be deleted");
  }

  function select(e: MouseEvent, item: RecycledItem) {
    e.stopPropagation();
    if (e.shiftKey && anchor) {
      const from = shown.findIndex((other) => other.id === anchor);
      const to = shown.indexOf(item);
      if (from >= 0) {
        selected = new Set(shown.slice(Math.min(from, to), Math.max(from, to) + 1).map((other) => other.id));
        return;
      }
    }
    const next = new Set(e.ctrlKey || e.metaKey ? selected : []);
    if (next.has(item.id)) next.delete(item.id);
    else next.add(item.id);
    selected = next;
    anchor = item.id;
  }

  function openMenu(e: MouseEvent, item: RecycledItem) {
    e.preventDefault();
    e.stopPropagation();
    if (!selected.has(item.id)) {
      selected = new Set([item.id]);
      anchor = item.id;
    }
    menu = { x: e.clientX, y: e.clientY };
  }

  function sortBy(field: SortField) {
    if (sortField === field) descending = !descending;
    else {
      sortField = field;
      // Newest and biggest first, but names from A.
      descending = field === 'deleted' || field === 'size';
    }
  }

  function onkeydown(e: KeyboardEvent) {
    if ($currentView !== 'files') return;
    const key = e.key.toLowerCase();
    if ((e.ctrlKey || e.metaKey) && key === 'f') {
      e.preventDefault();
      searchFocusRequest.update((n) => n + 1);
      return;
    }
    if ((e.target as HTMLElement).closest?.('input, textarea, select, [contenteditable="true"]')) return;
    if ((e.ctrlKey || e.metaKey) && key === 'a') {
      e.preventDefault();
      selected = new Set(shown.map((item) => item.id));
    } else if (key === 'delete') deleteForGood(chosen);
    else if (key === 'backspace') fileTabs.goBack();
    else if (key === 'f5') {
      e.preventDefault();
      load();
    } else if (key === 'escape') {
      if ($searchQuery) clearSearch();
      else selected = new Set();
    }
  }

  const when = (seconds: number) => new Date(seconds * 1000).toLocaleString(undefined, { dateStyle: 'medium', timeStyle: 'short' });
</script>

<svelte:window {onkeydown} />

<div class="bin">
  <div class="toolbar" use:topBar>
    <HistoryButtons />
    <button class="primary" disabled={!chosen.length || !!busy} onclick={() => restore(chosen)} title="Put back where it was deleted from">Restore</button>
    <button disabled={!chosen.length || !!busy} onclick={() => deleteForGood(chosen)} title="Delete for good (Del)">Delete for good</button>
    <span class="count">
      {#if busy}{busy}{:else if !loading}{chosen.length ? `${chosen.length} of ` : ''}{shown.length} item{shown.length === 1 ? '' : 's'}{/if}
    </span>
    <button class="empty-bin" disabled={!items.length || !!busy} onclick={() => deleteForGood(items, true)}>Empty Recycle Bin</button>
  </div>

  {#if restored.length}
    <div class="note" role="status">
      Put {things(restored)} back{restored.length === 1 ? ` in ${folderName(restored[0].folder)}` : ''}.
      <button class="link" onclick={() => fileTabs.updateActivePath(restored[0].folder)}>Open folder</button>
    </div>
  {:else if items.length}
    <div class="note">Things you delete are kept here. Select one and click Restore to put it back where it was.</div>
  {/if}

  {#if error}
    <div class="message">
      <p>The Recycle Bin couldn't be opened: {error}</p>
      <button onclick={load}>Try again</button>
    </div>
  {:else if loading}
    <div class="message">Loading…</div>
  {:else if !items.length}
    <div class="message">The Recycle Bin is empty.</div>
  {:else if !shown.length}
    <div class="message">Nothing in the Recycle Bin matches "{$searchQuery.trim()}".</div>
  {:else}
    <div class="header">
      {#each COLUMNS as { field, label } (field)}
        <button class={field} onclick={() => sortBy(field)} title="Sort by {label.toLowerCase()}">
          {label}{#if sortField === field}&nbsp;{descending ? '↓' : '↑'}{/if}
        </button>
      {/each}
    </div>
    <!-- svelte-ignore a11y_click_events_have_key_events -->
    <div class="rows" role="listbox" aria-label="Recycle Bin" aria-multiselectable="true" tabindex="-1" onclick={() => (selected = new Set())}>
      {#each shown as item (item.id)}
        <!-- svelte-ignore a11y_click_events_have_key_events -->
        <div
          class="row"
          class:selected={selected.has(item.id)}
          role="option"
          aria-selected={selected.has(item.id)}
          tabindex="-1"
          onclick={(e) => select(e, item)}
          oncontextmenu={(e) => openMenu(e, item)}
        >
          <span class="name"><FileIcon name={item.name} isDir={item.is_dir} /><span class="text" title={item.name}>{item.name}</span></span>
          <span class="folder text" title={item.folder}>{item.folder}</span>
          <span class="deleted">{when(item.deleted)}</span>
          <span class="size">{item.size === null ? '' : formatFileSize(item.size)}</span>
        </div>
      {/each}
    </div>
  {/if}
</div>

{#if menu}
  {#key menu}
    <ContextMenu
      x={menu.x}
      y={menu.y}
      options={[
        { label: 'Restore', action: 'restore' },
        { label: 'SEPARATOR', action: '' },
        { label: 'Delete for Good', action: 'delete', danger: true, shortcut: 'Del' },
      ]}
      onclose={() => (menu = null)}
      onclick={(action) => {
        menu = null;
        if (action === 'restore') restore(chosen);
        else if (action === 'delete') deleteForGood(chosen);
      }}
    />
  {/key}
{/if}

<style>
  .bin {
    height: 100%;
    display: flex;
    flex-direction: column;
    background: var(--bg-main);
    color: var(--text-main);
  }

  .toolbar {
    display: flex;
    flex: none;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
    padding: 4px 8px;
    border-bottom: 1px solid var(--border);
  }

  .toolbar > button,
  .message button {
    padding: 5px 12px;
    border: 1px solid var(--border);
    border-radius: 5px;
    background: var(--bg-input);
    color: var(--text-main);
    font-size: 12px;
    cursor: pointer;
  }

  .toolbar > button:hover:not(:disabled),
  .message button:hover { filter: brightness(1.12); }
  .toolbar > button:disabled { opacity: 0.45; cursor: default; }
  .toolbar > .primary:not(:disabled) { border-color: transparent; background: var(--border-focus); color: var(--accent-text); }
  .toolbar > .empty-bin:not(:disabled) { color: #ef4444; }

  .count {
    flex: 1;
    color: var(--text-muted);
    font-size: 11px;
  }

  .note {
    flex: none;
    padding: 7px 12px;
    border-bottom: 1px solid var(--border);
    background: var(--bg-panel);
    color: var(--text-muted);
    font-size: 12px;
  }

  .link {
    padding: 0;
    border: none;
    background: none;
    color: var(--border-focus);
    font-size: inherit;
    cursor: pointer;
  }
  .link:hover { text-decoration: underline; }

  .message {
    padding: 24px;
    color: var(--text-muted);
    font-size: 13px;
  }
  .message p { margin: 0 0 12px; }

  .header {
    display: flex;
    flex: none;
    gap: 12px;
    padding: 4px 14px;
    border-bottom: 1px solid var(--border);
    background: var(--bg-panel);
  }
  .header button {
    padding: 4px 0;
    border: none;
    background: none;
    color: var(--text-muted);
    font-size: 12px;
    font-weight: 600;
    text-align: left;
    cursor: pointer;
  }
  .header button:hover { color: var(--text-main); }

  .rows {
    flex: 1;
    min-height: 0;
    padding: 4px;
    overflow-y: auto;
    outline: none;
  }

  .row {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 6px 10px;
    border-radius: 4px;
    font-size: 12px;
    color: var(--text-muted);
    cursor: default;
    user-select: none;
    outline: none;
    /* Rows out of sight cost nothing to draw, for a bin with thousands of things in it. */
    content-visibility: auto;
    contain-intrinsic-size: auto 30px;
  }
  .row:hover { background: var(--hover-bg); }
  .row.selected { background: var(--selection); }

  .name { flex: 3 1 0; min-width: 0; }
  .folder { flex: 3 1 0; min-width: 0; }
  .deleted { flex: 0 0 150px; }
  .size, .header .size { flex: 0 0 70px; text-align: right; }

  .row .name {
    display: flex;
    align-items: center;
    gap: 8px;
    color: var(--text-main);
    font-size: 13px;
  }

  .text {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>
