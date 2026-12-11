<script lang="ts">
  import DataGrid from './DataGrid.svelte';
  import {
    applyChanges, countRows, fetchRows, tableColumns,
    type ColumnInfo, type RowKey, type SqlCell, type TableChanges,
  } from '$lib/stores/sqlStore';
  import { confirmAction } from '$lib/utils/confirmDialog';

  const PAGE_SIZE = 100;

  let {
    sessionId,
    schema,
    table,
    kind,
    onpendingchange,
  }: {
    sessionId: string;
    schema: string;
    table: string;
    kind: string;
    onpendingchange?: (pending: boolean) => void;
  } = $props();

  let columns = $state<ColumnInfo[]>([]);
  let loaded = $state<SqlCell[][]>([]);
  let total = $state<number | null>(null);
  let offset = $state(0);
  let filter = $state('');
  let appliedFilter = $state('');
  let order = $state<{ column: string; descending: boolean } | null>(null);
  let showStructure = $state(false);
  let busy = $state(false);
  let error = $state('');

  // Changes not yet applied. Rows of the page are numbered by their place in `loaded`,
  // and new rows follow them.
  let edits = $state<Record<number, Record<string, SqlCell>>>({});
  let deleted = $state<Set<number>>(new Set());
  let added = $state<Record<string, SqlCell>[]>([]);
  let selected = $state<Set<number>>(new Set());
  let lastPicked = $state<number | null>(null);

  const names = $derived(columns.map((c) => c.name));
  const hasKey = $derived(columns.some((c) => c.primaryKey));
  const editable = $derived(kind === 'table' && hasKey);
  const pendingCount = $derived(Object.keys(edits).length + deleted.size + added.length);
  const rows = $derived([
    ...loaded.map((row, r) => row.map((cell, c) => {
      const edit = edits[r];
      return edit && names[c] in edit ? edit[names[c]] : cell;
    })),
    ...added.map((row) => names.map((name) => row[name])),
  ]);

  $effect(() => onpendingchange?.(pendingCount > 0));

  function clearChanges() {
    edits = {};
    deleted = new Set();
    added = [];
    selected = new Set();
    lastPicked = null;
  }

  async function load() {
    busy = true;
    error = '';
    try {
      if (!columns.length) columns = await tableColumns(sessionId, schema, table);
      loaded = await fetchRows(sessionId, schema, table, appliedFilter, order, PAGE_SIZE, offset);
      clearChanges();
      total = await countRows(sessionId, schema, table, appliedFilter);
    } catch (e) {
      error = String(e);
    } finally {
      busy = false;
    }
  }

  load();

  /** Anything that reloads the page throws away what hasn't been applied, so ask first. */
  async function okToLeavePage(): Promise<boolean> {
    if (!pendingCount) return true;
    return confirmAction(`Discard ${pendingCount} change${pendingCount === 1 ? '' : 's'} that haven't been applied?`, {
      title: 'Unapplied changes',
      confirm: 'Discard',
      danger: true,
    });
  }

  async function goTo(newOffset: number) {
    if (await okToLeavePage()) {
      offset = Math.max(0, newOffset);
      await load();
    }
  }

  async function refresh() {
    if (await okToLeavePage()) await load();
  }

  async function runFilter() {
    if (await okToLeavePage()) {
      appliedFilter = filter;
      offset = 0;
      await load();
    } else {
      filter = appliedFilter;
    }
  }

  async function sortBy(column: string) {
    if (!(await okToLeavePage())) return;
    if (order?.column !== column) order = { column, descending: false };
    else if (!order.descending) order = { column, descending: true };
    else order = null;
    offset = 0;
    await load();
  }

  function onedit(row: number, column: number, value: string | null) {
    const name = names[column];
    if (row >= loaded.length) {
      const index = row - loaded.length;
      added[index] = { ...added[index], [name]: value };
      return;
    }
    const edit = { ...edits[row] };
    if (value === loaded[row][column]) delete edit[name];
    else edit[name] = value;
    const next = { ...edits };
    if (Object.keys(edit).length) next[row] = edit;
    else delete next[row];
    edits = next;
  }

  function onselect(row: number, extend: boolean) {
    const next = new Set(extend ? selected : []);
    if (extend && lastPicked !== null) {
      for (let r = Math.min(lastPicked, row); r <= Math.max(lastPicked, row); r++) next.add(r);
    } else if (selected.has(row) && selected.size === 1) {
      next.delete(row);
    } else {
      next.add(row);
    }
    selected = next;
    lastPicked = row;
  }

  function addRow() {
    added = [...added, {}];
  }

  /** Marks the selected rows for deletion, or takes the mark off if they all have it. */
  function toggleDelete() {
    const existing = [...selected].filter((r) => r < loaded.length);
    const newOnes = new Set([...selected].filter((r) => r >= loaded.length).map((r) => r - loaded.length));
    const allMarked = existing.length > 0 && existing.every((r) => deleted.has(r));
    const next = new Set(deleted);
    for (const r of existing) {
      if (allMarked) next.delete(r);
      else next.add(r);
    }
    deleted = next;
    added = added.filter((_, i) => !newOnes.has(i));
    selected = new Set();
    lastPicked = null;
  }

  function keyOf(row: SqlCell[]): RowKey {
    return Object.fromEntries(
      columns.flatMap((column, c) => (column.primaryKey ? [[column.name, row[c]]] : []))
    );
  }

  async function apply() {
    const changes: TableChanges = {
      deletes: [...deleted].map((r) => keyOf(loaded[r])),
      updates: Object.entries(edits)
        .filter(([r]) => !deleted.has(Number(r)))
        .map(([r, set]) => ({ key: keyOf(loaded[Number(r)]), set })),
      inserts: added,
    };
    busy = true;
    error = '';
    try {
      await applyChanges(sessionId, schema, table, changes);
      await load();
    } catch (e) {
      error = `Nothing was changed. ${e}`;
    } finally {
      busy = false;
    }
  }

  const pageEnd = $derived(offset + loaded.length);
  const readOnlyReason = $derived(
    kind !== 'table' ? `This is a ${kind}, so it can only be viewed here.`
      : columns.length && !hasKey ? "This table has no primary key, so its rows can't be edited here."
      : ''
  );
</script>

<div class="table-tab">
  <div class="toolbar">
    <div class="switch" role="group" aria-label="View">
      <button class:on={!showStructure} onclick={() => (showStructure = false)}>Data</button>
      <button class:on={showStructure} onclick={() => (showStructure = true)}>Structure</button>
    </div>
    {#if !showStructure}
      <input
        class="filter"
        placeholder="Filter, such as: age > 30 AND name ILIKE 'a%'"
        spellcheck="false"
        bind:value={filter}
        onkeydown={(e) => e.key === 'Enter' && runFilter()}
      />
      <button onclick={refresh} disabled={busy}>Refresh</button>
      {#if editable}
        <button onclick={addRow}>Add row</button>
        <button onclick={toggleDelete} disabled={!selected.size}>Delete selected</button>
      {/if}
      <span class="spacer"></span>
      {#if pendingCount}
        <button onclick={() => clearChanges()} disabled={busy}>Discard</button>
        <button class="primary" onclick={apply} disabled={busy}>
          Apply {pendingCount} change{pendingCount === 1 ? '' : 's'}
        </button>
      {/if}
    {/if}
  </div>

  {#if error}<pre class="error" role="alert">{error}</pre>{/if}

  {#if showStructure}
    <DataGrid
      columns={['Column', 'Type', 'Nullable', 'Default', 'Primary key']}
      rows={columns.map((c) => [c.name, c.dataType, c.nullable ? 'yes' : 'no', c.defaultValue, c.primaryKey ? 'yes' : ''])}
    />
  {:else}
    <DataGrid
      columns={names}
      {rows}
      columnHint={(c) => columns[c]?.dataType ?? ''}
      {order}
      {editable}
      {selected}
      changed={(r, c) => !!edits[r] && names[c] in edits[r]}
      rowState={(r) => (r >= loaded.length ? 'added' : deleted.has(r) ? 'deleted' : '')}
      onsort={sortBy}
      {onedit}
      onselect={editable ? onselect : undefined}
    />
    <div class="footer">
      <span>
        {#if readOnlyReason}{readOnlyReason}
        {:else if editable}Double-click a cell to edit it. Nothing changes until you apply.{/if}
      </span>
      <span class="spacer"></span>
      <span>
        {#if loaded.length}{offset + 1}–{pageEnd}{:else}0{/if}
        {#if total !== null} of {total.toLocaleString()}{/if}
      </span>
      <button onclick={() => goTo(offset - PAGE_SIZE)} disabled={busy || offset === 0}>Previous</button>
      <button onclick={() => goTo(offset + PAGE_SIZE)} disabled={busy || total === null || pageEnd >= total}>Next</button>
    </div>
  {/if}
</div>

<style>
  .table-tab { display: flex; flex-direction: column; height: 100%; min-height: 0; }
  .toolbar, .footer {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 8px 10px;
    flex-wrap: wrap;
    font-size: 12px;
    color: var(--text-muted);
  }
  .toolbar { border-bottom: 1px solid var(--border); }
  .footer { border-top: 1px solid var(--border); user-select: none; }
  .spacer { flex: 1; }
  button {
    background: var(--bg-input);
    color: var(--text-main);
    border: 1px solid var(--border);
    border-radius: 4px;
    padding: 4px 10px;
    font-size: 12px;
    cursor: pointer;
  }
  button:hover:not(:disabled) { border-color: var(--border-focus); }
  button:disabled { opacity: 0.5; cursor: default; }
  .primary { background: var(--border-focus); border-color: var(--border-focus); color: var(--accent-text); }
  .switch { display: flex; }
  .switch button { border-radius: 0; }
  .switch button:first-child { border-radius: 4px 0 0 4px; }
  .switch button:last-child { border-radius: 0 4px 4px 0; border-left: none; }
  .switch .on { background: var(--selection); color: var(--text-main); }
  .filter {
    flex: 1;
    min-width: 180px;
    background: var(--bg-input);
    color: var(--text-main);
    border: 1px solid var(--border);
    border-radius: 4px;
    padding: 4px 8px;
    font-size: 12px;
    outline: none;
  }
  .filter:focus { border-color: var(--border-focus); }
  .error {
    margin: 0;
    padding: 8px 12px;
    background: rgba(239, 68, 68, 0.12);
    color: #f87171;
    font-size: 12px;
    white-space: pre-wrap;
    user-select: text;
  }
</style>
