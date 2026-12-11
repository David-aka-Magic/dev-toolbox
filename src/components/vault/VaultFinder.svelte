<script lang="ts">
  import { tick, untrack } from 'svelte';
  import { vaultNotes } from '$lib/stores/vaultStore';
  import { matchNotes, noteName, parentOf, searchNotes } from '$lib/utils/vaultLinks';

  type Result = { path: string; line: number | null; text: string };

  let {
    mode,
    initialQuery = '',
    placeholder = '',
    onpick,
    onclose,
  }: {
    /** What the box says while it's empty, if not the usual. */
    placeholder?: string;
    /** 'switch' jumps to a note by name. 'search' looks through what's in the notes. */
    mode: 'switch' | 'search';
    initialQuery?: string;
    onpick: (path: string, line: number | null) => void;
    onclose: () => void;
  } = $props();

  let query = $state(untrack(() => initialQuery));
  let highlighted = $state(0);
  let input = $state<HTMLInputElement>();
  let list = $state<HTMLDivElement>();

  const results = $derived.by((): Result[] => {
    if (mode === 'switch') {
      return matchNotes(query, $vaultNotes.map((note) => note.path)).slice(0, 100)
        .map((path) => ({ path, line: null, text: '' }));
    }
    return searchNotes(query, $vaultNotes);
  });

  $effect(() => {
    input?.focus();
    input?.select();
  });

  $effect(() => {
    query;
    highlighted = 0;
  });

  async function move(by: number) {
    if (!results.length) return;
    highlighted = (highlighted + by + results.length) % results.length;
    await tick();
    list?.querySelector('.highlighted')?.scrollIntoView({ block: 'nearest' });
  }

  function onkeydown(e: KeyboardEvent) {
    if (e.key === 'ArrowDown') {
      e.preventDefault();
      move(1);
    } else if (e.key === 'ArrowUp') {
      e.preventDefault();
      move(-1);
    } else if (e.key === 'Enter') {
      e.preventDefault();
      const result = results[highlighted];
      if (result) onpick(result.path, result.line);
    } else if (e.key === 'Escape') {
      e.preventDefault();
      e.stopPropagation();
      onclose();
    }
  }
</script>

<div class="backdrop" role="presentation" onclick={onclose}>
  <div class="finder" role="dialog" aria-label={mode === 'switch' ? 'Go to a note' : 'Search notes'} tabindex="-1" onclick={(e) => e.stopPropagation()} onkeydown={(e) => e.stopPropagation()}>
    <input
      bind:this={input}
      bind:value={query}
      {onkeydown}
      spellcheck="false"
      placeholder={placeholder || (mode === 'switch' ? 'Go to a note' : 'Search all notes')}
    />
    <div class="results" bind:this={list}>
      {#each results as result, i (`${result.path}:${result.line}:${i}`)}
        <button class="result" class:highlighted={i === highlighted} onclick={() => onpick(result.path, result.line)} onmousemove={() => (highlighted = i)}>
          <span class="name">{noteName(result.path)}</span>
          {#if parentOf(result.path)}<span class="node">{parentOf(result.path)}</span>{/if}
          {#if result.text}<span class="line">{result.text}</span>{/if}
        </button>
      {:else}
        <p class="nothing">{query.trim() || mode === 'switch' ? 'Nothing found.' : 'Type to search.'}</p>
      {/each}
    </div>
  </div>
</div>

<style>
  .backdrop {
    position: absolute;
    inset: 0;
    z-index: 50;
    display: flex;
    justify-content: center;
    padding-top: 60px;
    background: rgba(0, 0, 0, 0.35);
  }
  .finder {
    width: min(560px, 90%);
    max-height: 70%;
    display: flex;
    flex-direction: column;
    background: var(--bg-panel);
    border: 1px solid var(--border);
    border-radius: 8px;
    overflow: hidden;
    align-self: flex-start;
  }
  input {
    padding: 12px 14px;
    background: transparent;
    border: none;
    border-bottom: 1px solid var(--border);
    color: var(--text-main);
    font-size: 15px;
    outline: none;
  }
  .results { overflow-y: auto; min-height: 0; }
  .result {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: 2px 8px;
    width: 100%;
    padding: 7px 14px;
    background: none;
    border: none;
    color: var(--text-main);
    font-size: 13px;
    text-align: left;
    cursor: pointer;
  }
  .highlighted { background: var(--selection); }
  .node { color: var(--text-muted); font-size: 12px; }
  .line {
    flex-basis: 100%;
    color: var(--text-muted);
    font-size: 12px;
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .nothing { margin: 0; padding: 14px; color: var(--text-muted); font-size: 13px; }
</style>
