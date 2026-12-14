<script lang="ts">
  // A tile on the Project page: a colored header with the tool's icon, and what's in it. It
  // fills its place on the page's grid. While the page is being customized, it has a Hide
  // button, and the page lets it be dragged and resized.
  import type { Snippet } from 'svelte';
  import { iconPaths } from '$lib/navIcons';
  import TileColorMenu from './TileColorMenu.svelte';

  let {
    title,
    icon,
    color,
    usual = true,
    oncolor,
    count = null,
    customizing = false,
    dragging = false,
    onhide,
    actions,
    footer,
    children,
  }: {
    title: string;
    icon: string;
    color: string;
    usual?: boolean;
    oncolor?: (color: string | null, save: boolean) => void;
    count?: number | null;
    customizing?: boolean;
    dragging?: boolean;
    onhide?: () => void;
    actions?: Snippet;
    footer?: Snippet;
    children: Snippet;
  } = $props();

  /** Where the color menu opens, while it's open. */
  let menuAt = $state<{ x: number; y: number } | null>(null);

  function openColors(e: MouseEvent) {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    menuAt = menuAt ? null : { x: r.right - 236, y: r.bottom + 6 };
  }
</script>

<section class="tile" class:customizing class:dragging style:--accent={color} aria-label={title}>
  <header>
    {#if customizing}
      <span class="grip" title="Drag to move it" aria-hidden="true">⋮⋮</span>
    {/if}
    <span class="icon" aria-hidden="true">
      <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
        {@html iconPaths[icon] ?? ''}
      </svg>
    </span>
    <h3>{title}</h3>
    {#if count !== null}<span class="count">{count}</span>{/if}
    <span class="grow"></span>
    {#if customizing}
      {#if oncolor}
        <button class="chip paint" onclick={openColors} aria-expanded={!!menuAt} title="Change its color">
          <span class="dot" aria-hidden="true"></span>Color
        </button>
      {/if}
      <button class="chip" onclick={onhide}>Hide</button>
    {:else if actions}
      {@render actions()}
    {/if}
  </header>
  <div class="body">
    {@render children()}
  </div>
  {#if footer && !customizing}
    <footer>{@render footer()}</footer>
  {/if}
</section>

{#if menuAt && oncolor}
  <TileColorMenu {title} {color} {usual} x={menuAt.x} y={menuAt.y} onchoose={oncolor} onclose={() => (menuAt = null)} />
{/if}

<style>
  .tile {
    --accent-soft: color-mix(in srgb, var(--accent) 14%, transparent);
    display: flex;
    flex-direction: column;
    min-width: 0;
    height: 100%;
    box-sizing: border-box;
    background: linear-gradient(180deg, color-mix(in srgb, var(--accent) 8%, transparent), transparent 120px), var(--bg-panel);
    border: 1px solid var(--border);
    border-top: 3px solid var(--accent);
    border-radius: 10px;
    overflow: hidden;
  }
  .tile.customizing {
    cursor: grab;
    user-select: none;
    outline: 1px dashed color-mix(in srgb, var(--accent) 60%, transparent);
    outline-offset: 2px;
  }
  .tile.dragging {
    cursor: grabbing;
    box-shadow: 0 14px 34px rgba(0, 0, 0, 0.5);
  }
  .tile.customizing .body {
    pointer-events: none;
  }
  header {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 10px 12px 8px;
  }
  .icon {
    display: grid;
    place-items: center;
    width: 26px;
    height: 26px;
    border-radius: 7px;
    background: var(--accent-soft);
    color: var(--accent);
    flex: none;
  }
  h3 {
    margin: 0;
    font-size: 13px;
    font-weight: 600;
    white-space: nowrap;
  }
  .count {
    font-size: 11px;
    font-weight: 600;
    min-width: 18px;
    text-align: center;
    padding: 1px 6px;
    border-radius: 9px;
    background: var(--accent-soft);
    color: var(--accent);
  }
  .grow {
    flex: 1;
  }
  .grip {
    color: var(--text-muted);
    letter-spacing: -2px;
    font-size: 12px;
  }
  .chip {
    font: inherit;
    font-size: 11px;
    padding: 2px 8px;
    border-radius: 4px;
    border: 1px solid var(--border);
    background: var(--bg-input);
    color: var(--text-main);
    cursor: pointer;
  }
  .chip:hover {
    border-color: var(--accent);
  }
  .paint {
    display: flex;
    align-items: center;
    gap: 5px;
  }
  .dot {
    width: 10px;
    height: 10px;
    border-radius: 50%;
    background: var(--accent);
  }
  .body {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 0 12px 10px;
  }
  footer {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 8px 12px;
    border-top: 1px solid var(--border);
    background: color-mix(in srgb, var(--accent) 4%, transparent);
  }
</style>
