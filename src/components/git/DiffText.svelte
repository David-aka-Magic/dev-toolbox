<script lang="ts">
  import { parseDiff, type Diff } from '$lib/utils/gitDiff';

  let { diff, error = null }: { diff: Diff | null; error?: string | null } = $props();

  /** Diffs longer than this show a "Show all" button instead of rendering everything. */
  const MAX_LINES = 3000;

  let showAllLines = $state(false);
  let diffLines = $derived(diff ? parseDiff(diff.text) : []);
  let shownLines = $derived(showAllLines ? diffLines : diffLines.slice(0, MAX_LINES));
</script>

{#if error}
  <div class="empty"><p>Couldn't load the diff.</p><p class="muted small">{error}</p></div>
{:else if !diff}
  <div class="empty"><p class="muted">Loading…</p></div>
{:else if diff.binary}
  <div class="empty"><p class="muted">Binary file, no text diff.</p></div>
{:else if diffLines.length === 0}
  <div class="empty"><p class="muted">No text changes (for example, only file mode changed).</p></div>
{:else}
  <div class="diff-lines">
    {#each shownLines as line, i (i)}
      <div class="line {line.kind}">
        <span class="ln">{line.old ?? ''}</span>
        <span class="ln">{line.new ?? ''}</span>
        <span class="sign">{line.kind === 'add' ? '+' : line.kind === 'del' ? '−' : ''}</span>
        <span class="code">{line.text}</span>
      </div>
    {/each}
  </div>
  {#if !showAllLines && diffLines.length > MAX_LINES}
    <div class="notice">
      Showing {MAX_LINES.toLocaleString()} of {diffLines.length.toLocaleString()} lines.
      <button class="btn" onclick={() => (showAllLines = true)}>Show all</button>
    </div>
  {/if}
  {#if diff.truncated}
    <div class="notice">This diff is very large and was cut off at 2 MB.</div>
  {/if}
{/if}

<style>
  .diff-lines {
    font-family: 'Cascadia Mono', Consolas, monospace;
    font-size: 12px;
    line-height: 18px;
    min-width: max-content;
    tab-size: 4;
  }
  .line {
    display: flex;
    white-space: pre;
  }
  .ln {
    width: 44px;
    flex-shrink: 0;
    padding-right: 8px;
    text-align: right;
    color: var(--text-muted);
    opacity: 0.7;
    user-select: none;
  }
  .sign {
    width: 16px;
    flex-shrink: 0;
    text-align: center;
    user-select: none;
  }
  .code {
    padding-right: 16px;
  }
  .line.add {
    background: rgba(46, 160, 67, 0.15);
  }
  .line.add .sign { color: #3fb950; }
  .line.del {
    background: rgba(248, 81, 73, 0.15);
  }
  .line.del .sign { color: #f85149; }
  .line.hunk {
    background: rgba(56, 139, 253, 0.1);
    color: var(--text-muted);
  }
  .line.hunk .ln,
  .line.hunk .sign {
    visibility: hidden;
  }
  .line.meta,
  .line.note {
    color: var(--text-muted);
    font-style: italic;
  }


  .empty {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 6px;
    padding: 40px 20px;
    text-align: center;
  }
  .empty p { margin: 0; }
  .notice {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 8px 12px;
    font-size: 12px;
    color: var(--text-muted);
  }
  .muted { color: var(--text-muted); }
  .small { font-size: 12px; word-break: break-all; }
  .btn {
    background: var(--bg-main);
    color: var(--text-main);
    border: 1px solid var(--border);
    border-radius: 4px;
    padding: 4px 10px;
    font-size: 12px;
    cursor: pointer;
  }
  .btn:hover { background: var(--hover-bg); }
</style>
