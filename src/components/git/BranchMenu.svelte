<script lang="ts">
  import { tick } from 'svelte';
  import { shortTime, type Branch, type SwitchTarget } from '$lib/utils/gitHistory';

  let {
    label,
    upstream,
    branches,
    busy = '',
    onswitch,
    onnew,
  }: {
    /** The branch in use, or what there is instead. */
    label: string;
    upstream: string | null;
    branches: Branch[];
    /** The branch it's switching to. */
    busy?: string;
    onswitch: (target: SwitchTarget) => void;
    /** With what was typed, as a start for the name. */
    onnew: (name: string) => void;
  } = $props();

  let open = $state(false);
  let search = $state('');
  let picked = $state(0);
  let root = $state<HTMLElement>();
  let input = $state<HTMLInputElement>();
  let list = $state<HTMLElement>();

  const matching = $derived.by(() => {
    const words = search.trim().toLowerCase();
    const matches = branches.filter((b) => b.name.toLowerCase().includes(words));
    // A remote one that's here too would only be in the way.
    const here = new Set(branches.filter((b) => !b.remote).flatMap((b) => [b.upstream, b.name]));
    return {
      local: matches.filter((b) => !b.remote),
      remote: matches.filter((b) => b.remote && !here.has(b.name) && !here.has(b.name.slice(b.name.indexOf('/') + 1))),
    };
  });
  const all = $derived([...matching.local, ...matching.remote]);

  async function show() {
    if (open) {
      open = false;
      return;
    }
    search = '';
    picked = 0;
    open = true;
    await tick();
    input?.focus();
  }

  function choose(branch: Branch | undefined) {
    if (!branch || branch.elsewhere) return;
    open = false;
    if (!branch.current) onswitch({ kind: branch.remote ? 'remote' : 'branch', name: branch.name });
  }

  function makeNew() {
    open = false;
    onnew(search.trim());
  }

  async function onKey(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      e.stopPropagation();
      open = false;
    } else if (e.key === 'Enter' && e.target === input) {
      e.preventDefault();
      if (all.length) choose(all[picked]);
      else makeNew();
    } else if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      e.preventDefault();
      picked = Math.max(0, Math.min(all.length - 1, picked + (e.key === 'ArrowDown' ? 1 : -1)));
      await tick();
      list?.querySelector('.picked')?.scrollIntoView({ block: 'nearest' });
    }
  }
</script>

<svelte:window onpointerdown={(e) => { if (open && !root?.contains(e.target as Node)) open = false; }} />

{#snippet row(branch: Branch)}
  <button
    class="item"
    class:picked={all[picked] === branch}
    class:current={branch.current}
    disabled={!!branch.elsewhere}
    title={branch.elsewhere ? `In use in ${branch.elsewhere}` : branch.subject}
    onclick={() => choose(branch)}
  >
    <span class="check">{branch.current ? '✓' : ''}</span>
    <span class="name">{branch.name}</span>
    {#if branch.gone}<span class="info" title="{branch.upstream} has been deleted">remote deleted</span>{/if}
    {#if branch.ahead || branch.behind}
      <span class="info" title="Commits ahead of / behind {branch.upstream}">{branch.ahead ? `↑${branch.ahead}` : ''} {branch.behind ? `↓${branch.behind}` : ''}</span>
    {/if}
    <span class="info">{branch.elsewhere ? 'in another folder' : shortTime(branch.time)}</span>
  </button>
{/snippet}

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="menu-root" bind:this={root} onkeydown={open ? onKey : undefined}>
  <button
    class="branch"
    aria-expanded={open}
    aria-label="Branch: {label}. Switch branch"
    title={upstream ? `Tracking ${upstream}. Click to switch branch` : 'No upstream branch. Click to switch branch'}
    disabled={!!busy}
    onclick={show}
  >
    <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true">
      <line x1="6" y1="3" x2="6" y2="15"></line><circle cx="18" cy="6" r="3"></circle><circle cx="6" cy="18" r="3"></circle><path d="M18 9a9 9 0 0 1-9 9"></path>
    </svg>
    <span class="label">{busy ? `Switching to ${busy}…` : label}</span>
    <span aria-hidden="true">▾</span>
  </button>

  {#if open}
    <div class="menu">
      <input bind:this={input} bind:value={search} oninput={() => (picked = 0)} placeholder="Find a branch" spellcheck="false" aria-label="Find a branch" />
      <div class="list" bind:this={list}>
        {#each matching.local as branch (branch.name)}{@render row(branch)}{/each}
        {#if matching.remote.length}
          <div class="heading">On the remote</div>
          {#each matching.remote as branch (branch.name)}{@render row(branch)}{/each}
        {/if}
        {#if !all.length}<p>{search.trim() ? 'No branch has that in its name.' : 'No branches yet. The first commit makes one.'}</p>{/if}
      </div>
      <button class="item new" onclick={makeNew}>
        <span class="check">+</span>
        <span class="name">New branch{search.trim() && !all.length ? ` "${search.trim()}"` : ''}…</span>
      </button>
    </div>
  {/if}
</div>

<style>
  .menu-root { position: relative; flex: none; }
  .branch {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    max-width: 260px;
    padding: 3px 9px;
    border: 1px solid var(--border);
    border-radius: 10px;
    background: var(--hover-bg);
    color: var(--text-main);
    font-size: 12px;
    cursor: pointer;
  }
  .branch svg { flex: none; }
  .branch:hover:not(:disabled), .branch[aria-expanded='true'] { border-color: var(--border-focus); }
  .label { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .menu {
    position: absolute;
    top: calc(100% + 6px);
    left: 0;
    z-index: 50;
    width: 380px;
    max-width: 80vw;
    display: flex;
    flex-direction: column;
    background: var(--bg-panel);
    border: 1px solid var(--border);
    border-radius: 6px;
    box-shadow: 0 4px 12px rgba(0, 0, 0, 0.5);
  }
  input {
    margin: 8px;
    padding: 6px 8px;
    background: var(--bg-input);
    color: var(--text-main);
    border: 1px solid var(--border);
    border-radius: 4px;
    font-size: 13px;
    outline: none;
  }
  input:focus { border-color: var(--border-focus); }
  .list { max-height: 50vh; overflow-y: auto; }
  .heading { padding: 8px 12px 4px; font-size: 11px; font-weight: 600; color: var(--text-muted); text-transform: uppercase; }
  .item {
    display: flex;
    align-items: baseline;
    gap: 8px;
    width: 100%;
    padding: 6px 12px 6px 8px;
    background: none;
    border: none;
    color: var(--text-main);
    font-size: 13px;
    text-align: left;
    cursor: pointer;
  }
  .item:hover:not(:disabled) { background: var(--hover-bg); }
  .item.picked { background: var(--selection); }
  .item:disabled { opacity: 0.5; cursor: default; }
  .current .name { font-weight: 600; }
  .check { flex: none; width: 14px; text-align: center; }
  .name { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .info { flex: none; font-size: 11px; color: var(--text-muted); }
  .new { padding-top: 9px; padding-bottom: 9px; border-top: 1px solid var(--border); }
  p { margin: 0; padding: 6px 12px 12px; font-size: 12px; color: var(--text-muted); }
</style>
