<script lang="ts">
  import { tick } from 'svelte';
  import {
    clearSqlHistory, nameSqlFavorite, removeSqlEntry, setSqlFavorite, sqlHistory, type SqlHistoryEntry,
  } from '$lib/stores/sqlHistoryStore';
  import { confirmAction } from '$lib/utils/confirmDialog';
  import { dayString, nearDay } from '$lib/utils/days';

  let {
    connectionId,
    connectionName,
    database,
    onopen,
    onrun,
  }: {
    connectionId: string;
    connectionName: string;
    /** The database that's open now. */
    database: string;
    /** Puts a query in a tab, to look at or change. */
    onopen: (entry: SqlHistoryEntry) => void;
    onrun: (entry: SqlHistoryEntry) => void;
  } = $props();

  const LIST_KEY = 'sql-history-list';
  const PREVIEW_LENGTH = 300;

  let list = $state<'recent' | 'favorites'>(localStorage.getItem(LIST_KEY) === 'favorites' ? 'favorites' : 'recent');
  let search = $state('');
  let naming = $state<string | null>(null);
  let nameDraft = $state('');
  let error = $state('');

  const entries = $derived($sqlHistory[connectionId] ?? []);
  const favorites = $derived(
    entries.filter((entry) => entry.favoriteAt !== null).sort((a, b) => b.favoriteAt! - a.favoriteAt!),
  );
  const shown = $derived.by(() => {
    const words = search.toLowerCase().split(/\s+/).filter(Boolean);
    return (list === 'recent' ? entries : favorites).filter((entry) => {
      const text = `${entry.name} ${entry.sql}`.toLowerCase();
      return words.every((word) => text.includes(word));
    });
  });

  function pickList(next: 'recent' | 'favorites') {
    list = next;
    localStorage.setItem(LIST_KEY, next);
  }

  function attempt(work: () => void) {
    error = '';
    try {
      work();
    } catch (e) {
      error = `That couldn't be saved: ${e instanceof Error ? e.message : e}`;
    }
  }

  async function clear() {
    const sure = await confirmAction(
      `Clear the query history of "${connectionName}"?${favorites.length ? ' Your favorites are kept.' : ''}`,
      { title: 'Clear history', confirm: 'Clear', danger: true },
    );
    if (sure) attempt(() => clearSqlHistory(connectionId));
  }

  function startNaming(entry: SqlHistoryEntry) {
    naming = entry.id;
    nameDraft = entry.name;
  }

  function saveName(entry: SqlHistoryEntry) {
    // Leaving the box after Esc or Enter comes here again.
    if (naming !== entry.id) return;
    naming = null;
    if (nameDraft.trim() !== entry.name) attempt(() => nameSqlFavorite(connectionId, entry.id, nameDraft));
  }

  function focusOnMount(input: HTMLInputElement) {
    tick().then(() => {
      input.focus();
      input.select();
    });
  }

  function when(entry: SqlHistoryEntry): string {
    const date = new Date(entry.ranAt);
    return `${nearDay(dayString(date))}, ${date.toLocaleTimeString([], { hour: 'numeric', minute: '2-digit' })}`;
  }

  function outcome(entry: SqlHistoryEntry): string {
    const rows = entry.rows === null ? '' : `${entry.rows.toLocaleString()} row${entry.rows === 1 ? '' : 's'}`;
    return [rows, entry.elapsedMs === null ? '' : `${entry.elapsedMs.toLocaleString()} ms`].filter(Boolean).join(' in ');
  }

  const preview = (sql: string) => (sql.length > PREVIEW_LENGTH ? `${sql.slice(0, PREVIEW_LENGTH)}…` : sql);
</script>

<aside class="history" aria-label="Query history">
  <div class="switch" role="tablist">
    <button role="tab" aria-selected={list === 'recent'} class:on={list === 'recent'} onclick={() => pickList('recent')}>History</button>
    <button role="tab" aria-selected={list === 'favorites'} class:on={list === 'favorites'} onclick={() => pickList('favorites')}>
      Favorites{#if favorites.length}&nbsp;<span class="count">{favorites.length}</span>{/if}
    </button>
  </div>
  <div class="tools">
    <input bind:value={search} placeholder={list === 'recent' ? 'Search history' : 'Search favorites'} aria-label="Search queries" spellcheck="false" />
    {#if list === 'recent' && entries.length > favorites.length}<button class="plain" onclick={clear}>Clear</button>{/if}
  </div>
  {#if error}<p class="error" role="alert">{error}</p>{/if}

  <div class="list">
    {#each shown as entry (entry.id)}
      {@const favorite = entry.favoriteAt !== null}
      <div class="entry">
        {#if naming === entry.id}
          <input
            class="name-box"
            bind:value={nameDraft}
            use:focusOnMount
            placeholder="Name"
            aria-label="Name of this favorite"
            spellcheck="false"
            onblur={() => saveName(entry)}
            onkeydown={(e) => {
              if (e.key === 'Enter') saveName(entry);
              else if (e.key === 'Escape') naming = null;
            }}
          />
        {:else if favorite && entry.name}
          <div class="name" title={entry.name}>{entry.name}</div>
        {/if}
        <button class="sql" title="Open in a query tab" onclick={() => onopen(entry)}>{preview(entry.sql)}</button>
        <div class="facts">
          {when(entry)}{#if entry.database !== database}&nbsp;· <span class="other">on {entry.database}</span>{/if}
          {#if entry.error !== null}
            · <span class="failed" title={entry.error}>Failed</span>
          {:else if outcome(entry)}
            · {outcome(entry)}
          {/if}
        </div>
        <div class="actions">
          <button class="run" title="Run this again" onclick={() => onrun(entry)}>Run</button>
          <button
            class="star"
            class:on={favorite}
            aria-pressed={favorite}
            title={favorite ? 'Remove from favorites' : 'Add to favorites'}
            aria-label={favorite ? 'Remove from favorites' : 'Add to favorites'}
            onclick={() => attempt(() => setSqlFavorite(connectionId, entry.id, !favorite))}
          >
            <svg viewBox="0 0 24 24" aria-hidden="true"><path d="m12 2.800 2.850 5.780 6.370.930-4.610 4.490 1.090 6.350L12 17.350l-5.700 3 1.090-6.350L2.780 9.510l6.370-.930Z" /></svg>
          </button>
          {#if favorite}
            <button class="plain" onclick={() => startNaming(entry)}>{entry.name ? 'Rename' : 'Name'}</button>
          {:else}
            <button class="plain" onclick={() => attempt(() => removeSqlEntry(connectionId, entry.id))}>Remove</button>
          {/if}
        </div>
      </div>
    {:else}
      <p class="empty">
        {#if search.trim()}
          Nothing matches.
        {:else if list === 'recent'}
          Queries you run on this connection are listed here.
        {:else}
          Click the star on a query in the history to keep it here.
        {/if}
      </p>
    {/each}
  </div>
</aside>

<style>
  .history {
    flex: 0 0 300px;
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
    background: var(--bg-panel);
    border-left: 1px solid var(--border);
    user-select: none;
  }
  button { background: none; border: none; padding: 0; color: var(--text-main); font-size: 12px; font-family: inherit; cursor: pointer; }
  .switch { flex: none; display: flex; border-bottom: 1px solid var(--border); }
  .switch button { flex: 1; padding: 9px 0; color: var(--text-muted); }
  .switch button:hover { background: var(--hover-bg); }
  .switch .on { color: var(--text-main); box-shadow: inset 0 -2px 0 var(--border-focus); }
  .count { color: var(--text-muted); font-size: 11px; }
  .tools { flex: none; display: flex; align-items: center; gap: 10px; padding: 8px 10px; }
  .tools input, .name-box {
    flex: 1;
    min-width: 0;
    padding: 5px 7px;
    background: var(--bg-input);
    border: 1px solid var(--border);
    border-radius: 4px;
    color: var(--text-main);
    font-size: 12px;
    outline: none;
  }
  .tools input:focus, .name-box:focus { border-color: var(--border-focus); }
  .name-box { width: 100%; box-sizing: border-box; margin-bottom: 5px; }
  .list { flex: 1; min-height: 0; overflow-y: auto; }
  .entry { padding: 9px 10px; border-top: 1px solid var(--border); }
  .entry:hover { background: var(--hover-bg); }
  .name { margin-bottom: 3px; font-size: 13px; font-weight: 600; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .sql {
    display: -webkit-box;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 4;
    line-clamp: 4;
    width: 100%;
    overflow: hidden;
    text-align: left;
    font-family: 'Fira Code', monospace;
    line-height: 1.45;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
  .sql:hover { color: var(--border-focus); }
  .facts { margin-top: 4px; color: var(--text-muted); font-size: 11px; }
  .other { color: #d97706; }
  .failed { color: #f87171; cursor: help; }
  .actions { display: flex; align-items: center; gap: 10px; margin-top: 6px; }
  .run { padding: 2px 10px; background: var(--bg-input); border: 1px solid var(--border); border-radius: 4px; }
  .run:hover { border-color: var(--border-focus); }
  .star { display: flex; }
  .star svg { width: 16px; height: 16px; fill: none; stroke: var(--text-muted); stroke-width: 1.8; stroke-linejoin: round; }
  .star:hover svg { stroke: #eab308; }
  .star.on svg { fill: #eab308; stroke: #eab308; }
  .plain { color: var(--text-muted); }
  .plain:hover { color: var(--text-main); text-decoration: underline; }
  .error { margin: 0; padding: 4px 10px 8px; color: #f87171; font-size: 12px; }
  .empty { margin: 0; padding: 10px 12px; color: var(--text-muted); font-size: 12px; line-height: 1.5; }
</style>
