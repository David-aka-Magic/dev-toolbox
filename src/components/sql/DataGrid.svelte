<script lang="ts">
  import { tick } from 'svelte';

  // undefined is a cell of a new row that hasn't been filled in, so the database's default applies.
  type Cell = string | null | undefined;

  let {
    columns,
    rows,
    columnHint = () => '',
    order = null,
    editable = false,
    changed = () => false,
    rowState = () => '',
    selected = new Set<number>(),
    onsort,
    onedit,
    onselect,
  }: {
    columns: string[];
    rows: Cell[][];
    columnHint?: (column: number) => string;
    order?: { column: string; descending: boolean } | null;
    editable?: boolean;
    changed?: (row: number, column: number) => boolean;
    rowState?: (row: number) => '' | 'added' | 'deleted';
    selected?: Set<number>;
    onsort?: (column: string) => void;
    onedit?: (row: number, column: number, value: string | null) => void;
    onselect?: (row: number, extend: boolean) => void;
  } = $props();

  let editing = $state<{ row: number; column: number } | null>(null);
  let draft = $state('');
  let editor = $state<HTMLTextAreaElement>();

  async function startEdit(row: number, column: number) {
    if (!editable || rowState(row) === 'deleted') return;
    editing = { row, column };
    draft = rows[row][column] ?? '';
    await tick();
    editor?.focus();
    editor?.select();
  }

  function finishEdit(value: string | null) {
    if (!editing) return;
    const { row, column } = editing;
    editing = null;
    if (value !== (rows[row][column] ?? null) || rows[row][column] === undefined) onedit?.(row, column, value);
  }

  function onEditorKey(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      e.stopPropagation();
      editing = null;
    } else if (e.key === 'Enter' && !e.shiftKey) {
      e.preventDefault();
      finishEdit(draft);
    }
  }
</script>

<div class="grid-scroll">
  <table>
    <thead>
      <tr>
        <th class="row-number"></th>
        {#each columns as name, c}
          <th title={columnHint(c) ? `${name}: ${columnHint(c)}` : name}>
            {#if onsort}
              <button class="sort" onclick={() => onsort?.(name)}>
                {name}
                {#if order?.column === name}<span class="arrow">{order.descending ? '▼' : '▲'}</span>{/if}
              </button>
            {:else}
              {name}
            {/if}
            {#if columnHint(c)}<span class="type">{columnHint(c)}</span>{/if}
          </th>
        {/each}
      </tr>
    </thead>
    <tbody>
      {#each rows as row, r}
        <tr class={rowState(r)} class:selected={selected.has(r)}>
          <td class="row-number">
            {#if onselect}
              <button class="pick" title="Select this row. Shift-click selects a range." onclick={(e) => onselect?.(r, e.shiftKey)}>{r + 1}</button>
            {:else}
              {r + 1}
            {/if}
          </td>
          {#each row as cell, c}
            <td class:changed={changed(r, c)} class:is-editing={editing?.row === r && editing?.column === c} ondblclick={() => startEdit(r, c)}>
              {#if editing?.row === r && editing?.column === c}
                <div class="cell-editor">
                  <textarea
                    bind:this={editor}
                    bind:value={draft}
                    rows={Math.min(draft.split('\n').length, 8)}
                    onkeydown={onEditorKey}
                    onblur={() => finishEdit(draft)}
                    aria-label="Value of {columns[c]}"
                  ></textarea>
                  <!-- Keeps focus in the box until the click has landed. -->
                  <button class="set-null" onmousedown={(e) => { e.preventDefault(); finishEdit(null); }}>NULL</button>
                </div>
              {:else if cell === null}
                <span class="empty">NULL</span>
              {:else if cell === undefined}
                <span class="empty">default</span>
              {:else}
                <span class="value" title={cell.length > 40 ? cell : undefined}>{cell}</span>
              {/if}
            </td>
          {/each}
        </tr>
      {/each}
    </tbody>
  </table>
</div>

<style>
  .grid-scroll { flex: 1; min-height: 0; overflow: auto; }
  table { border-collapse: separate; border-spacing: 0; font-size: 13px; }
  th, td {
    border-right: 1px solid var(--border);
    border-bottom: 1px solid var(--border);
    padding: 4px 8px;
    text-align: left;
    white-space: nowrap;
  }
  th {
    position: sticky;
    top: 0;
    z-index: 2;
    background: var(--bg-header);
    font-weight: 600;
    user-select: none;
  }
  .type { display: block; color: var(--text-muted); font-weight: 400; font-size: 11px; }
  .sort { all: unset; cursor: pointer; }
  .sort:hover { color: var(--border-focus); }
  .sort:focus-visible { outline: 1px solid var(--border-focus); }
  .arrow { font-size: 9px; margin-left: 2px; }
  .row-number {
    position: sticky;
    left: 0;
    z-index: 1;
    background: var(--bg-panel);
    color: var(--text-muted);
    text-align: right;
    font-size: 12px;
    user-select: none;
  }
  th.row-number { z-index: 3; background: var(--bg-header); }
  .pick { all: unset; cursor: pointer; display: block; min-width: 20px; }
  .pick:hover { color: var(--text-main); }
  .pick:focus-visible { outline: 1px solid var(--border-focus); }
  .value { display: block; max-width: 360px; overflow: hidden; text-overflow: ellipsis; }
  .empty { color: var(--text-muted); font-style: italic; }
  tr:hover td { background: var(--hover-bg); }
  tr.selected td, tr.selected .row-number { background: var(--selection); }
  td.changed { background: rgba(234, 179, 8, 0.18); }
  tr.added td { background: rgba(34, 197, 94, 0.14); }
  tr.deleted td { background: rgba(239, 68, 68, 0.14); text-decoration: line-through; }
  td.is-editing { padding: 0; }
  .cell-editor { display: flex; align-items: flex-start; min-width: 240px; }
  textarea {
    flex: 1;
    min-width: 0;
    resize: none;
    border: 1px solid var(--border-focus);
    background: var(--bg-input);
    color: var(--text-main);
    font: inherit;
    padding: 3px 7px;
    outline: none;
  }
  .set-null {
    border: 1px solid var(--border-focus);
    border-left: none;
    background: var(--bg-panel);
    color: var(--text-muted);
    font-size: 11px;
    padding: 5px 6px;
    cursor: pointer;
  }
  .set-null:hover { color: var(--text-main); }
</style>
