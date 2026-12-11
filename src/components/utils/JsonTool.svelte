<script lang="ts">
  import { formatJson, describe, type Indent } from '$lib/devutils/json';
  import CopyButton from './CopyButton.svelte';

  let input = $state('');
  let minify = $state(false);
  let indent = $state<Indent>(2);
  let sortKeys = $state(false);
  let allowJsonc = $state(false);
  let inputEl = $state<HTMLTextAreaElement>();

  // Formats live as you type.
  let result = $derived(input.trim() ? formatJson(input, { minify, indent, sortKeys, allowJsonc }) : null);

  /** Put the cursor where the error is. */
  function goToError() {
    if (!result || result.ok || result.line === null || !inputEl) return;
    const lines = input.split('\n');
    const offset = lines.slice(0, result.line - 1).reduce((n, l) => n + l.length + 1, 0) + (result.column ?? 1) - 1;
    inputEl.focus();
    inputEl.setSelectionRange(offset, offset + 1);
    // Scroll the line into view: roughly line height × line.
    inputEl.scrollTop = Math.max(0, (result.line - 4) * 18.75);
  }

  function useOutput() {
    if (result?.ok) input = result.output;
  }
</script>

<div class="du-head">
  <h2>JSON</h2>
  <div class="du-seg">
    <button class:on={!minify} onclick={() => (minify = false)}>Pretty</button>
    <button class:on={minify} onclick={() => (minify = true)}>Minify</button>
  </div>
  {#if !minify}
    <select class="du-input" bind:value={indent} aria-label="Indent">
      <option value={2}>2 spaces</option>
      <option value={4}>4 spaces</option>
      <option value="tab">Tabs</option>
    </select>
  {/if}
  <label class="du-check"><input type="checkbox" bind:checked={sortKeys} /> Sort keys</label>
  <label class="du-check" title="Accept // and /* */ comments and trailing commas, as in tsconfig.json or VS Code settings">
    <input type="checkbox" bind:checked={allowJsonc} /> Allow comments
  </label>
</div>

<div class="du-panes">
  <div class="du-pane">
    <div class="du-label">
      Input
      <span class="du-spacer"></span>
      {#if input}<button class="du-btn small" onclick={() => (input = '')}>Clear</button>{/if}
    </div>
    <textarea class="du-text" bind:this={inputEl} bind:value={input} placeholder="Paste JSON here" spellcheck="false"></textarea>
  </div>
  <div class="du-pane">
    <div class="du-label">
      Output
      <span class="du-spacer"></span>
      {#if result?.ok}
        <button class="du-btn small" onclick={useOutput} title="Replace the input with this">Use as input</button>
        <CopyButton text={result.output} />
      {/if}
    </div>
    <textarea class="du-text" readonly value={result?.ok ? result.output : ''} placeholder="Formatted JSON appears here" spellcheck="false"></textarea>
  </div>
</div>

<div class="du-status">
  {#if !result}
    Paste or type JSON to check it.
  {:else if result.ok}
    <span class="du-ok">✓ Valid JSON</span> · {describe(result.value)} · {result.output.length.toLocaleString()} characters
  {:else}
    <span class="du-err">✗ {result.error}</span>
    {#if result.line !== null}
      <button class="du-btn small" onclick={goToError}>Go to line {result.line}, column {result.column}</button>
    {/if}
  {/if}
</div>
