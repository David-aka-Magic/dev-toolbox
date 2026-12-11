<script lang="ts">
  // The colors to choose from when a circle in the graph is right-clicked. A note's circle can
  // be colored by itself, or along with everything else in its node.
  import { onMount, untrack } from 'svelte';
  import { graphColors, setGraphColor } from '$lib/stores/vaultStore';
  import { noteName, parentOf } from '$lib/utils/vaultLinks';
  import { GRAPH_PALETTE, graphColorOf } from '$lib/utils/graphColors';
  import type { GraphNode } from '$lib/utils/graphForce';

  let {
    node,
    x,
    y,
    automatic,
    onclose,
  }: {
    node: GraphNode;
    x: number;
    y: number;
    /** The color it has when none is chosen, as a hex code. */
    automatic: string;
    onclose: () => void;
  } = $props();

  let menu: HTMLDivElement;
  let left = $state(untrack(() => x));
  let top = $state(untrack(() => y));
  let wholeNode = $state(false);
  let error = $state('');

  const parent = $derived(node.kind === 'note' ? parentOf(node.id) : '');
  const target = $derived(wholeNode && parent ? parent : node.id);
  const chosen = $derived($graphColors.get(target));
  const shown = $derived(graphColorOf($graphColors, target) ?? automatic);

  /** Saves a color that was still being picked. */
  let finish: (() => void) | null = null;

  async function choose(color: string | null, save = true) {
    error = '';
    const path = target;
    finish = save ? null : () => setGraphColor(path, color).catch(() => {});
    try {
      await setGraphColor(target, color, save);
    } catch (e) {
      error = `The color couldn't be saved. ${e}`;
    }
  }

  // Kept inside the window, also when a hint or an error makes it taller.
  $effect(() => {
    void wholeNode;
    void error;
    const box = menu.getBoundingClientRect();
    left = Math.max(8, Math.min(x, window.innerWidth - box.width - 8));
    top = Math.max(8, Math.min(y, window.innerHeight - box.height - 8));
  });

  onMount(() => {
    const before = document.activeElement as HTMLElement | SVGElement | null;
    menu.focus();

    const outside = (e: Event) => {
      if (!menu.contains(e.target as Node)) onclose();
    };
    window.addEventListener('pointerdown', outside, true);
    window.addEventListener('wheel', outside, true);
    window.addEventListener('resize', onclose);
    window.addEventListener('blur', onblur);
    return () => {
      finish?.();
      window.removeEventListener('pointerdown', outside, true);
      window.removeEventListener('wheel', outside, true);
      window.removeEventListener('resize', onclose);
      window.removeEventListener('blur', onblur);
      if (menu.contains(document.activeElement)) before?.focus();
    };
  });

  /** Going to another window closes it, but the color picker is a window of its own. */
  function onblur() {
    if (!(document.activeElement instanceof HTMLInputElement)) onclose();
  }

  function onkeydown(e: KeyboardEvent) {
    e.stopPropagation();
    if (e.key === 'Escape') onclose();
  }
</script>

<div
  class="menu"
  bind:this={menu}
  style:left="{left}px"
  style:top="{top}px"
  role="dialog"
  aria-label="Color of {node.name}"
  tabindex="-1"
  {onkeydown}
  oncontextmenu={(e) => e.preventDefault()}
>
  <p class="title">Color of <strong>{wholeNode && parent ? noteName(parent) : node.name}</strong></p>

  {#if parent}
    <div class="scope">
      <label><input type="radio" bind:group={wholeNode} value={false} /> Just this note</label>
      <label><input type="radio" bind:group={wholeNode} value={true} /> Everything in {noteName(parent)}</label>
    </div>
  {/if}
  {#if wholeNode || node.kind === 'folder'}
    <p class="hint">{node.kind === 'folder' ? 'Also colors everything in it. ' : ''}Notes with a color of their own keep it.</p>
  {/if}

  <div class="swatches">
    {#each GRAPH_PALETTE as color (color.value)}
      <button
        class="swatch"
        class:chosen={chosen === color.value}
        style:background={color.value}
        title={color.name}
        aria-label={color.name}
        aria-pressed={chosen === color.value}
        onclick={() => choose(color.value)}
      ></button>
    {/each}
  </div>

  <div class="row">
    <label class="custom">
      <input
        type="color"
        value={shown}
        oninput={(e) => choose(e.currentTarget.value, false)}
        onchange={(e) => choose(e.currentTarget.value)}
      />
      Any color…
    </label>
    <button class="automatic" disabled={!chosen} onclick={() => choose(null)} title="Go back to the color it had">Automatic</button>
  </div>

  {#if error}<p class="error" role="alert">{error}</p>{/if}
</div>

<style>
  .menu {
    position: fixed;
    z-index: 1000;
    box-sizing: border-box;
    width: 230px;
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 12px;
    border: 1px solid var(--border);
    border-radius: 6px;
    background: var(--bg-panel);
    box-shadow: 0 4px 12px rgba(0, 0, 0, 0.5);
    color: var(--text-main);
    font-size: 12px;
    outline: none;
    user-select: none;
  }
  p { margin: 0; overflow-wrap: anywhere; }
  .hint { color: var(--text-muted); }
  .error { color: #f85149; }
  .scope { display: flex; flex-direction: column; gap: 5px; }
  label { display: flex; align-items: center; gap: 6px; cursor: pointer; overflow-wrap: anywhere; }
  input[type='radio'] { flex: none; margin: 0; accent-color: var(--border-focus); }
  .swatches { display: grid; grid-template-columns: repeat(6, 1fr); gap: 8px; }
  .swatch { aspect-ratio: 1; padding: 0; border: none; border-radius: 50%; cursor: pointer; }
  .swatch:hover, .swatch:focus-visible, .swatch.chosen { outline: 2px solid var(--text-main); outline-offset: 2px; }
  .row { display: flex; align-items: center; justify-content: space-between; gap: 8px; }
  input[type='color'] { flex: none; width: 26px; height: 22px; padding: 0; border: 1px solid var(--border); border-radius: 4px; background: none; cursor: pointer; }
  input[type='color']::-webkit-color-swatch-wrapper { padding: 0; }
  input[type='color']::-webkit-color-swatch { border: none; }
  .automatic { padding: 4px 10px; border: 1px solid var(--border); border-radius: 4px; background: var(--bg-input); color: var(--text-main); font-size: 12px; cursor: pointer; }
  .automatic:hover:not(:disabled) { border-color: var(--border-focus); }
  .automatic:disabled { opacity: 0.45; cursor: default; }
</style>
