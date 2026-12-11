<script lang="ts">
  import hljs from 'highlight.js/lib/core';
  import sqlLanguage from 'highlight.js/lib/languages/sql';
  import DataGrid from './DataGrid.svelte';
  import { recordSqlRun } from '$lib/stores/sqlHistoryStore';
  import { cancelQuery, runQuery, type QueryOutcome } from '$lib/stores/sqlStore';

  hljs.registerLanguage('sql', sqlLanguage);

  let {
    sessionId,
    connectionId,
    database,
    sql = $bindable(''),
  }: { sessionId: string; connectionId: string; database: string; sql?: string } = $props();

  let running = $state(false);
  let error = $state('');
  let outcome = $state<QueryOutcome | null>(null);
  let shown = $state(0);
  let editor = $state<HTMLTextAreaElement>();
  let backdrop = $state<HTMLPreElement>();

  const highlighted = $derived(hljs.highlight(sql + '\n', { language: 'sql' }).value);
  const result = $derived(outcome?.results[shown]);

  function run() {
    if (!editor) return;
    const { selectionStart, selectionEnd } = editor;
    runText(selectionStart !== selectionEnd ? sql.slice(selectionStart, selectionEnd) : sql);
  }

  /** Runs everything in the tab, whatever is selected. */
  export function runAll() {
    runText(sql);
  }

  export function focus() {
    editor?.focus();
  }

  /** The query has run either way, so trouble with the list is only worth a line in the log. */
  function record(run: Parameters<typeof recordSqlRun>[1], id: string) {
    try {
      recordSqlRun(id, run);
    } catch (e) {
      console.error('Could not save the query history:', e);
    }
  }

  async function runText(text: string) {
    if (running || !text.trim()) return;
    // As they are now: another database may be open by the time it's done.
    const ranOn = connectionId;
    const started = { sql: text, database };
    running = true;
    error = '';
    outcome = null;
    shown = 0;
    try {
      outcome = await runQuery(sessionId, text);
      // The last statement is usually the one being asked about.
      shown = Math.max(0, outcome.results.length - 1);
      record({ ...started, elapsedMs: outcome.elapsedMs, rows: outcome.results.at(-1)?.affected ?? null, error: null }, ranOn);
    } catch (e) {
      error = String(e);
      record({ ...started, elapsedMs: null, rows: null, error }, ranOn);
    } finally {
      running = false;
    }
  }

  function onkeydown(e: KeyboardEvent) {
    if (e.key === 'Enter' && (e.ctrlKey || e.metaKey)) {
      e.preventDefault();
      run();
    } else if (e.key === 'Tab') {
      e.preventDefault();
      document.execCommand('insertText', false, '  ');
    }
  }

  function followScroll() {
    if (editor && backdrop) {
      backdrop.scrollTop = editor.scrollTop;
      backdrop.scrollLeft = editor.scrollLeft;
    }
  }

  function plural(count: number, word: string) {
    return `${count.toLocaleString()} ${word}${count === 1 ? '' : 's'}`;
  }
</script>

<div class="query-tab">
  <div class="toolbar">
    <button class="primary" onclick={run} disabled={running}>Run</button>
    {#if running}<button onclick={() => cancelQuery(sessionId)}>Cancel</button>{/if}
    <span>Ctrl+Enter runs the selected text, or everything if nothing is selected.</span>
  </div>

  <div class="sql-editor">
    <pre bind:this={backdrop} aria-hidden="true">{@html highlighted}</pre>
    <textarea
      bind:this={editor}
      bind:value={sql}
      {onkeydown}
      onscroll={followScroll}
      spellcheck="false"
      wrap="off"
      placeholder="SELECT * FROM ..."
      aria-label="SQL"
    ></textarea>
  </div>

  <div class="results">
    {#if error}
      <pre class="error" role="alert">{error}</pre>
    {:else if running}
      <p class="status">Running...</p>
    {:else if outcome}
      {#if outcome.results.length > 1}
        <div class="result-tabs">
          {#each outcome.results as _, i}
            <button class:on={shown === i} onclick={() => (shown = i)}>Result {i + 1}</button>
          {/each}
        </div>
      {/if}
      {#if result?.columns}
        <DataGrid columns={result.columns} rows={result.rows} />
        <p class="status">
          {plural(result.affected, 'row')} in {outcome.elapsedMs} ms{result.truncated ? `, showing the first ${plural(result.rows.length, 'row')}` : ''}
        </p>
      {:else if result}
        <p class="status">Done. {plural(result.affected, 'row')} affected in {outcome.elapsedMs} ms.</p>
      {:else}
        <p class="status">Done in {outcome.elapsedMs} ms.</p>
      {/if}
    {/if}
  </div>
</div>

<style>
  .query-tab { display: flex; flex-direction: column; height: 100%; min-height: 0; }
  .toolbar {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 8px 10px;
    font-size: 12px;
    color: var(--text-muted);
    user-select: none;
  }
  button {
    background: var(--bg-input);
    color: var(--text-main);
    border: 1px solid var(--border);
    border-radius: 4px;
    padding: 4px 12px;
    font-size: 12px;
    cursor: pointer;
  }
  button:hover:not(:disabled) { border-color: var(--border-focus); }
  button:disabled { opacity: 0.5; cursor: default; }
  .primary { background: var(--border-focus); border-color: var(--border-focus); color: var(--accent-text); }

  .sql-editor {
    position: relative;
    flex: 0 0 38%;
    min-height: 90px;
    border-top: 1px solid var(--border);
    border-bottom: 1px solid var(--border);
    background: var(--bg-input);
  }
  .sql-editor pre, .sql-editor textarea {
    position: absolute;
    inset: 0;
    margin: 0;
    padding: 10px 12px;
    box-sizing: border-box;
    width: 100%;
    height: 100%;
    border: none;
    font-family: 'Fira Code', monospace;
    font-size: 13px;
    line-height: 1.5;
    white-space: pre;
    tab-size: 2;
    overflow: auto;
  }
  .sql-editor pre { pointer-events: none; color: var(--text-main); overflow: hidden; }
  .sql-editor textarea {
    background: transparent;
    color: transparent;
    caret-color: var(--text-main);
    resize: none;
    outline: none;
  }
  .sql-editor textarea::placeholder { color: var(--text-muted); }
  .sql-editor textarea::selection { background: var(--selection); color: transparent; }
  /* Middle tones, to read on both light and dark themes. */
  .sql-editor :global(.hljs-keyword), .sql-editor :global(.hljs-built_in), .sql-editor :global(.hljs-type) { color: #4f8fe8; }
  .sql-editor :global(.hljs-string) { color: #d0764e; }
  .sql-editor :global(.hljs-number), .sql-editor :global(.hljs-literal) { color: #4fa873; }
  .sql-editor :global(.hljs-comment) { color: #7f8a93; font-style: italic; }

  .results { flex: 1; min-height: 0; display: flex; flex-direction: column; }
  .result-tabs { display: flex; gap: 4px; padding: 6px 10px; border-bottom: 1px solid var(--border); }
  .result-tabs .on { background: var(--selection); }
  .status { margin: 0; padding: 8px 12px; font-size: 12px; color: var(--text-muted); user-select: none; border-top: 1px solid var(--border); }
  .error {
    margin: 0;
    padding: 10px 12px;
    color: #f87171;
    font-size: 13px;
    white-space: pre-wrap;
    user-select: text;
    overflow: auto;
  }
</style>
