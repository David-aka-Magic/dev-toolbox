<script lang="ts">
  import { diffText, type DiffResult } from '$lib/devutils/diff';

  let before = $state('');
  let after = $state('');
  let ignoreWhitespace = $state(false);
  let ignoreCase = $state(false);
  let changesOnly = $state(false);
  let result = $state<DiffResult | null>(null);

  // Diff shortly after typing stops (big texts take a moment).
  $effect(() => {
    const a = before;
    const b = after;
    const opts = { ignoreWhitespace, ignoreCase };
    const t = setTimeout(() => {
      result = a || b ? diffText(a, b, opts) : null;
    }, 200);
    return () => clearTimeout(t);
  });

  /** With "changes only", keep 2 lines of context around each change. */
  let shown = $derived.by(() => {
    if (!result) return [];
    const lines = result.lines;
    if (!changesOnly) return lines.map((l) => ({ ...l, gap: 0 }));
    const keep = new Set<number>();
    lines.forEach((l, i) => {
      if (l.op !== 'same') for (let j = i - 2; j <= i + 2; j++) keep.add(j);
    });
    const out: ((typeof lines)[number] & { gap: number })[] = [];
    let skipped = 0;
    lines.forEach((l, i) => {
      if (keep.has(i)) {
        out.push({ ...l, gap: skipped });
        skipped = 0;
      } else skipped++;
    });
    return out;
  });

  function swap() {
    [before, after] = [after, before];
  }
</script>

<div class="du-head">
  <h2>Text Diff</h2>
  <label class="du-check"><input type="checkbox" bind:checked={ignoreWhitespace} /> Ignore whitespace</label>
  <label class="du-check"><input type="checkbox" bind:checked={ignoreCase} /> Ignore case</label>
  <label class="du-check"><input type="checkbox" bind:checked={changesOnly} /> Changes only</label>
  <span class="du-spacer"></span>
  <button class="du-btn" onclick={swap}>⇄ Swap</button>
</div>

<div class="du-panes inputs">
  <div class="du-pane">
    <div class="du-label">Before</div>
    <textarea class="du-text" bind:value={before} placeholder="Original text" spellcheck="false"></textarea>
  </div>
  <div class="du-pane">
    <div class="du-label">After</div>
    <textarea class="du-text" bind:value={after} placeholder="Changed text" spellcheck="false"></textarea>
  </div>
</div>

{#if result}
  <div class="du-status">
    {#if result.tooBig}
      <span class="du-warn">These are too different to compare quickly.</span>
    {:else if result.added === 0 && result.removed === 0}
      <span class="du-ok">✓ No differences{ignoreWhitespace || ignoreCase ? ' (with the options above)' : ''}</span>
    {:else}
      <span class="add-c">+{result.added}</span> <span class="del-c">−{result.removed}</span> lines
    {/if}
  </div>
  {#if !result.tooBig && (result.added || result.removed)}
    <div class="diff" role="table" aria-label="Differences">
      {#each shown as l, i (i)}
        {#if l.gap}<div class="gap">⋯ {l.gap} unchanged line{l.gap === 1 ? '' : 's'}</div>{/if}
        <div class="line {l.op}" role="row">
          <span class="ln">{l.left ?? ''}</span>
          <span class="ln">{l.right ?? ''}</span>
          <span class="sign">{l.op === 'add' ? '+' : l.op === 'del' ? '−' : ' '}</span>
          <span class="code">{#if l.pieces}{#each l.pieces as p, j (j)}{#if p.changed}<em>{p.text}</em>{:else}{p.text}{/if}{/each}{:else}{l.text || ' '}{/if}</span>
        </div>
      {/each}
    </div>
  {/if}
{/if}

<style>
  .inputs {
    flex: none;
    height: 220px;
  }
  .add-c {
    color: #3fb950;
    font-weight: 600;
  }
  .del-c {
    color: #f85149;
    font-weight: 600;
  }
  .diff {
    flex: 1;
    min-height: 120px;
    overflow: auto;
    border: 1px solid var(--border);
    border-radius: 4px;
    font-family: 'Cascadia Mono', Consolas, monospace;
    font-size: 12.5px;
    line-height: 1.5;
  }
  .line {
    display: flex;
    min-width: max-content;
  }
  .ln {
    width: 44px;
    flex-shrink: 0;
    text-align: right;
    padding-right: 8px;
    color: var(--text-muted);
    opacity: 0.7;
    user-select: none;
  }
  .sign {
    width: 16px;
    flex-shrink: 0;
    color: var(--text-muted);
    user-select: none;
  }
  .code {
    white-space: pre;
    padding-right: 12px;
  }
  .line.add {
    background: rgba(63, 185, 80, 0.13);
  }
  .line.del {
    background: rgba(248, 81, 73, 0.13);
  }
  .line.add .sign {
    color: #3fb950;
  }
  .line.del .sign {
    color: #f85149;
  }
  .line.add em {
    font-style: normal;
    background: rgba(63, 185, 80, 0.4);
    border-radius: 2px;
  }
  .line.del em {
    font-style: normal;
    background: rgba(248, 81, 73, 0.4);
    border-radius: 2px;
  }
  .gap {
    padding: 2px 0 2px 70px;
    color: var(--text-muted);
    background: var(--bg-panel);
    font-family: var(--font-global);
    font-size: 11px;
  }
</style>
