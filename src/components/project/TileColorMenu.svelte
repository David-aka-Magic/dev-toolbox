<script lang="ts">
  // The colors a Project page tile can have: the app's usual swatches, the palettes saved in
  // Dev Utilities → Color, any color at all, or the tool's own again.
  import { onMount, untrack } from 'svelte';
  import { GRAPH_PALETTE } from '$lib/utils/graphColors';
  import { palettes } from '$lib/stores/paletteStore';
  import { goTo } from '$lib/commands/goTo';

  let {
    title,
    color,
    usual,
    x,
    y,
    onchoose,
    onclose,
  }: {
    title: string;
    color: string;
    usual: boolean;
    x: number;
    y: number;
    onchoose: (color: string | null, save: boolean) => void;
    onclose: () => void;
  } = $props();

  let menu: HTMLDivElement;
  let left = $state(untrack(() => x));
  let top = $state(untrack(() => y));

  const saved = $derived($palettes.filter((p) => p.colors.length > 0));
  const same = (a: string, b: string) => a.toLowerCase() === b.toLowerCase();

  /** Saves a color that was still being picked when the menu closed. */
  let finish: (() => void) | null = null;

  function choose(value: string | null, save = true) {
    finish = save ? null : () => onchoose(value, true);
    onchoose(value, save);
  }

  // Kept inside the window.
  $effect(() => {
    void saved.length;
    const box = menu.getBoundingClientRect();
    left = Math.max(8, Math.min(x, window.innerWidth - box.width - 8));
    top = Math.max(8, Math.min(y, window.innerHeight - box.height - 8));
  });

  onMount(() => {
    menu.focus();
    const outside = (e: Event) => {
      if (!menu.contains(e.target as Node)) onclose();
    };
    window.addEventListener('pointerdown', outside, true);
    window.addEventListener('resize', onclose);
    return () => {
      finish?.();
      window.removeEventListener('pointerdown', outside, true);
      window.removeEventListener('resize', onclose);
    };
  });

  /**
   * Shown on the page itself rather than in the tile: tiles are placed with a transform,
   * which would keep a fixed menu inside the tile, where it's cut off.
   */
  function onPage(node: HTMLElement) {
    document.body.appendChild(node);
    return { destroy: () => node.remove() };
  }

  function onkeydown(e: KeyboardEvent) {
    e.stopPropagation();
    if (e.key === 'Escape') onclose();
  }
</script>

<div class="menu" use:onPage bind:this={menu} style:left="{left}px" style:top="{top}px" role="dialog" aria-label="Color of the {title} tile" tabindex="-1" {onkeydown} onpointerdown={(e) => e.stopPropagation()}>
  <p class="title">Color of <strong>{title}</strong></p>

  <div class="swatches">
    {#each GRAPH_PALETTE as c (c.value)}
      <button
        class="swatch"
        class:chosen={!usual && same(color, c.value)}
        style:background={c.value}
        title={c.name}
        aria-label={c.name}
        onclick={() => choose(c.value)}
      ></button>
    {/each}
  </div>

  {#each saved as palette (palette.id)}
    <div class="palette">
      <p class="name">{palette.name}</p>
      <div class="swatches">
        {#each palette.colors as c (c.id)}
          <button
            class="swatch"
            class:chosen={!usual && same(color, c.value)}
            style:background={c.value}
            title={c.name ? `${c.name} · ${c.value}` : c.value}
            aria-label={c.name || c.value}
            onclick={() => choose(c.value)}
          ></button>
        {/each}
      </div>
    </div>
  {:else}
    <p class="hint">
      Your own palettes show here too. Make them in
      <button
        class="link"
        onclick={() => {
          onclose();
          goTo('utils');
        }}>Dev Utilities → Color</button
      >.
    </p>
  {/each}

  <div class="row">
    <label class="custom">
      <input type="color" value={color.slice(0, 7)} oninput={(e) => choose(e.currentTarget.value, false)} onchange={(e) => choose(e.currentTarget.value)} />
      Any color…
    </label>
    <button class="usual" disabled={usual} onclick={() => choose(null)} title="Go back to the tool's own color">Default</button>
  </div>
</div>

<style>
  .menu {
    position: fixed;
    z-index: 1000;
    box-sizing: border-box;
    width: 236px;
    max-height: calc(100vh - 16px);
    overflow-y: auto;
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
    cursor: default;
  }
  p {
    margin: 0;
    overflow-wrap: anywhere;
  }
  .name {
    margin-bottom: 6px;
    font-size: 11px;
    color: var(--text-muted);
  }
  .hint {
    color: var(--text-muted);
    line-height: 1.45;
  }
  .link {
    padding: 0;
    border: none;
    background: none;
    color: var(--border-focus);
    font: inherit;
    cursor: pointer;
  }
  .link:hover {
    text-decoration: underline;
  }
  .palette {
    padding-top: 8px;
    border-top: 1px solid var(--border);
  }
  .swatches {
    display: grid;
    grid-template-columns: repeat(6, 1fr);
    gap: 8px;
  }
  .swatch {
    aspect-ratio: 1;
    padding: 0;
    border: 1px solid rgba(255, 255, 255, 0.08);
    border-radius: 50%;
    cursor: pointer;
  }
  .swatch:hover,
  .swatch:focus-visible,
  .swatch.chosen {
    outline: 2px solid var(--text-main);
    outline-offset: 2px;
  }
  .row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding-top: 8px;
    border-top: 1px solid var(--border);
  }
  .custom {
    display: flex;
    align-items: center;
    gap: 6px;
    cursor: pointer;
  }
  input[type='color'] {
    flex: none;
    width: 26px;
    height: 22px;
    padding: 0;
    border: 1px solid var(--border);
    border-radius: 4px;
    background: none;
    cursor: pointer;
  }
  input[type='color']::-webkit-color-swatch-wrapper {
    padding: 0;
  }
  input[type='color']::-webkit-color-swatch {
    border: none;
  }
  .usual {
    padding: 4px 10px;
    border: 1px solid var(--border);
    border-radius: 4px;
    background: var(--bg-input);
    color: var(--text-main);
    font-size: 12px;
    cursor: pointer;
  }
  .usual:hover:not(:disabled) {
    border-color: var(--border-focus);
  }
  .usual:disabled {
    opacity: 0.45;
    cursor: default;
  }
</style>
