<script lang="ts">
  import type { Component } from 'svelte';
  import JsonTool from './JsonTool.svelte';
  import EncodeTool from './EncodeTool.svelte';
  import JwtTool from './JwtTool.svelte';
  import UuidTool from './UuidTool.svelte';
  import HashTool from './HashTool.svelte';
  import TimeTool from './TimeTool.svelte';
  import RegexTool from './RegexTool.svelte';
  import DiffTool from './DiffTool.svelte';
  import ColorTool from './ColorTool.svelte';
  import LogView from '../logs/LogView.svelte';
  import { DEV_UTILITIES } from '$lib/devutils/tools';
  import { devUtilsTool } from '$lib/stores/viewStore';

  let { active = false }: { active?: boolean } = $props();

  /** Small offline helpers. Everything runs in the app; nothing is sent anywhere. */
  // The Log Viewer is drawn on its own below, as it needs to know when it's on screen.
  const COMPONENTS: Record<Exclude<(typeof DEV_UTILITIES)[number]['id'], 'logs'>, Component> = {
    json: JsonTool,
    encode: EncodeTool,
    jwt: JwtTool,
    uuid: UuidTool,
    hash: HashTool,
    time: TimeTool,
    regex: RegexTool,
    diff: DiffTool,
    color: ColorTool,
  };
  /** Those that fill the whole space, with no margin around them. */
  const FULL = new Set(['logs']);
  const TOOLS = DEV_UTILITIES.map((tool) => ({ ...tool, component: tool.id === 'logs' ? null : COMPONENTS[tool.id] }));

  const current = $derived($devUtilsTool);
// Every tool stays mounted once opened, so switching back keeps what you typed.
  let opened = $state<string[]>([]);

  $effect(() => {
    localStorage.setItem('devutils-tool', current);
    if (!opened.includes(current)) opened = [...opened, current];
  });
</script>

<div class="du">
  <nav class="du-nav" aria-label="Utilities">
    {#each TOOLS as tool (tool.id)}
      <button class="du-nav-item" class:active={current === tool.id} onclick={() => ($devUtilsTool = tool.id)} title={tool.hint}>
        <span class="du-nav-name">{tool.name}</span>
        <span class="du-nav-hint">{tool.hint}</span>
      </button>
    {/each}
  </nav>

  <main class="du-main">
    {#each TOOLS as tool (tool.id)}
      {#if opened.includes(tool.id)}
        <section class="du-tool" class:full={FULL.has(tool.id)} style:display={current === tool.id ? 'flex' : 'none'} aria-label={tool.name}>
          {#if tool.component}
            <tool.component />
          {:else}
            <LogView active={active && current === 'logs'} />
          {/if}
        </section>
      {/if}
    {/each}
  </main>
</div>

<style>
  .du {
    container-type: inline-size;
    display: flex;
    height: 100%;
    width: 100%;
    background: var(--bg-main);
    color: var(--text-main);
    font-size: 13px;
    overflow: hidden;
  }
  .du-nav {
    width: 190px;
    flex-shrink: 0;
    border-right: 1px solid var(--border);
    background: var(--bg-panel);
    padding: 8px 6px;
    display: flex;
    flex-direction: column;
    gap: 2px;
    overflow-y: auto;
  }
  .du-nav-item {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 1px;
    padding: 6px 10px;
    border: none;
    border-radius: 4px;
    background: transparent;
    color: var(--text-main);
    text-align: left;
    cursor: pointer;
  }
  .du-nav-item:hover {
    background: var(--hover-bg);
  }
  .du-nav-item.active {
    background: var(--selection);
    box-shadow: inset 2px 0 0 var(--border-focus);
  }
  .du-nav-name {
    font-size: 13px;
    font-weight: 600;
  }
  .du-nav-hint {
    font-size: 11px;
    color: var(--text-muted);
  }
  .du-main {
    flex: 1;
    min-width: 0;
    display: flex;
    overflow: hidden;
  }
  .du-tool {
    flex: 1;
    min-width: 0;
    flex-direction: column;
    gap: 10px;
    padding: 14px 16px;
    overflow: auto;
  }
  .du-tool.full {
    padding: 0;
    gap: 0;
    overflow: hidden;
  }

  /* Narrow: the tool list becomes a row of tabs on top. */
  @container (max-width: 680px) {
    .du {
      flex-direction: column;
    }
    .du-nav {
      width: auto;
      flex-direction: row;
      border-right: none;
      border-bottom: 1px solid var(--border);
      overflow-x: auto;
      overflow-y: hidden;
      padding: 4px 6px;
    }
    .du-nav-item {
      flex-shrink: 0;
    }
    .du-nav-hint {
      display: none;
    }
  }

  /* ---- Shared pieces used by every tool ---- */
  .du :global(.du-head) {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }
  .du :global(.du-head h2) {
    margin: 0 8px 0 0;
    font-size: 15px;
    font-weight: 600;
  }
  .du :global(.du-spacer) {
    flex: 1;
  }
  .du :global(.du-btn) {
    background: var(--bg-input);
    border: 1px solid var(--border);
    color: var(--text-main);
    border-radius: 4px;
    padding: 4px 12px;
    font-size: 12px;
    cursor: pointer;
    white-space: nowrap;
  }
  .du :global(.du-btn:hover:not(:disabled)) {
    border-color: var(--border-focus);
  }
  .du :global(.du-btn:disabled) {
    opacity: 0.45;
    cursor: default;
  }
  .du :global(.du-btn.small) {
    padding: 2px 8px;
    font-size: 11px;
  }
  .du :global(.du-btn.primary) {
    background: var(--border-focus);
    border-color: var(--border-focus);
    color: var(--accent-text);
  }
  .du :global(.du-seg) {
    display: inline-flex;
    border: 1px solid var(--border);
    border-radius: 4px;
    overflow: hidden;
  }
  .du :global(.du-seg button) {
    background: var(--bg-input);
    border: none;
    color: var(--text-muted);
    padding: 4px 10px;
    font-size: 12px;
    cursor: pointer;
  }
  .du :global(.du-seg button + button) {
    border-left: 1px solid var(--border);
  }
  .du :global(.du-seg button.on) {
    background: var(--selection);
    color: var(--text-main);
  }
  .du :global(.du-check) {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-size: 12px;
    color: var(--text-muted);
    cursor: pointer;
    user-select: none;
  }
  .du :global(.du-label) {
    font-size: 11px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--text-muted);
    display: flex;
    align-items: center;
    gap: 8px;
    min-height: 22px;
  }
  .du :global(.du-input),
  .du :global(.du-text) {
    width: 100%;
    box-sizing: border-box;
    background: var(--bg-input);
    color: var(--text-main);
    border: 1px solid var(--border);
    border-radius: 4px;
    padding: 6px 8px;
    font-family: 'Cascadia Mono', Consolas, 'Courier New', monospace;
    font-size: 12.5px;
    outline: none;
  }
  .du :global(.du-input:focus),
  .du :global(.du-text:focus) {
    border-color: var(--border-focus);
  }
  .du :global(.du-text) {
    resize: none;
    flex: 1;
    min-height: 120px;
    line-height: 1.5;
    white-space: pre;
    tab-size: 2;
  }
  .du :global(.du-text.wrap) {
    white-space: pre-wrap;
    word-break: break-all;
  }
  .du :global(.du-panes) {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 12px;
    flex: 1;
    min-height: 0;
  }
  .du :global(.du-pane) {
    display: flex;
    flex-direction: column;
    gap: 4px;
    min-width: 0;
    min-height: 0;
  }
  @container (max-width: 760px) {
    .du :global(.du-panes) {
      grid-template-columns: 1fr;
    }
  }
  .du :global(.du-status) {
    font-size: 12px;
    color: var(--text-muted);
  }
  .du :global(.du-ok) {
    color: #3fb950;
  }
  .du :global(.du-err) {
    color: #f85149;
  }
  .du :global(.du-warn) {
    color: #d29922;
  }
  .du :global(.du-rows) {
    display: grid;
    grid-template-columns: max-content 1fr max-content;
    gap: 4px 12px;
    align-items: center;
  }
  .du :global(.du-rows .k) {
    font-size: 12px;
    color: var(--text-muted);
  }
  .du :global(.du-rows .v) {
    font-family: 'Cascadia Mono', Consolas, monospace;
    font-size: 12.5px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    user-select: text;
  }
  .du :global(.du-note) {
    font-size: 11px;
    color: var(--text-muted);
  }
  .du :global(select.du-input) {
    width: auto;
    font-family: inherit;
    padding: 3px 6px;
  }
</style>
