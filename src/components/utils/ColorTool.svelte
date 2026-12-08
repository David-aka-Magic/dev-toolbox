<script lang="ts">
  import { toHex, toRgbString, toHslString, toOklchString, contrast, grade, shades, type Rgba } from '$lib/devutils/color';
  import { invoke } from '@tauri-apps/api/core';
  import { getCurrentWebviewWindow } from '@tauri-apps/api/webviewWindow';
  import CopyButton from './CopyButton.svelte';
  import PalettePanel from './PalettePanel.svelte';
  import { palettes, activePaletteId, addColor } from '$lib/stores/paletteStore';

  let input = $state(localStorage.getItem('devutils-color') ?? '#3b82f6');
  let against = $state('#ffffff');
  $effect(() => localStorage.setItem('devutils-color', input));

  // Let the browser read any CSS color (names, hex, rgb, hsl, oklch, …) by
  // painting one pixel and reading it back.
  const canvas = typeof document !== 'undefined' ? document.createElement('canvas') : null;
  if (canvas) canvas.width = canvas.height = 1;
  const ctx = canvas?.getContext('2d', { willReadFrequently: true }) ?? null;

  function parseCssColor(s: string): Rgba | null {
    const v = s.trim();
    if (!v || !ctx || !CSS.supports('color', v)) return null;
    ctx.clearRect(0, 0, 1, 1);
    ctx.fillStyle = v;
    ctx.fillRect(0, 0, 1, 1);
    const [r, g, b, a] = ctx.getImageData(0, 0, 1, 1).data;
    return { r, g, b, a: Math.round((a / 255) * 1000) / 1000 };
  }

  let color = $derived(parseCssColor(input));
  let other = $derived(parseCssColor(against));
  let formats = $derived(
    color
      ? [
          { label: 'HEX', value: toHex(color) },
          { label: 'RGB', value: toRgbString(color) },
          { label: 'HSL', value: toHslString(color) },
          { label: 'OKLCH', value: toOklchString(color) },
        ]
      : []
  );

  const WHITE: Rgba = { r: 255, g: 255, b: 255, a: 1 };
  const BLACK: Rgba = { r: 0, g: 0, b: 0, a: 1 };
  let checks = $derived(
    color
      ? [
          { name: 'on white', bg: WHITE, fg: color },
          { name: 'on black', bg: BLACK, fg: color },
          ...(other ? [{ name: `with ${against.trim()}`, bg: color, fg: other }] : []),
        ].map((c) => ({ ...c, ratio: contrast(c.bg, c.fg) }))
      : []
  );

  // Screen picker: native on Windows (WebView2's EyeDropper API doesn't open),
  // the web EyeDropper API elsewhere if the webview has it.
  let picking = $state(false);
  let hover = $state<string | null>(null);
  let pickError = $state('');
  let stopListening: (() => void) | null = null;
  $effect(() => () => stopListening?.());

  async function pickFromScreen() {
    if (picking) return;
    picking = true;
    hover = null;
    pickError = '';
    try {
      stopListening = await getCurrentWebviewWindow().listen<{ hex: string }>('eyedropper://move', (e) => {
        hover = e.payload.hex;
      });
      const hex = await invoke<string | null>('eyedropper_pick');
      if (hex) input = hex;
    } catch (e) {
      const msg = String(e);
      if (msg.includes('not-supported') && 'EyeDropper' in window) {
        try {
          // @ts-expect-error EyeDropper isn't in TypeScript's DOM types yet.
          const r = await new window.EyeDropper().open();
          input = r.sRGBHex;
        } catch (err) {
          if ((err as Error)?.name !== 'AbortError') pickError = `Eyedropper failed: ${err}`;
        }
      } else {
        pickError = msg.includes('not-supported') ? 'The eyedropper is not available on this system.' : `Eyedropper failed: ${msg}`;
      }
    } finally {
      stopListening?.();
      stopListening = null;
      picking = false;
      hover = null;
    }
  }

  /** The color as #hex, for saving in a palette. */
  let currentHex = $derived(color ? toHex(color) : null);
  let activeName = $derived($palettes.find((p) => p.id === $activePaletteId)?.name ?? null);
  let addedNote = $state<string | null>(null);
  let addedTimer: ReturnType<typeof setTimeout> | undefined;

  function addToActive() {
    if (!currentHex) return;
    const r = addColor(currentHex);
    const name = $palettes.find((p) => p.id === r.paletteId)?.name ?? 'palette';
    addedNote = r.added ? `Added to ${name}` : `Already in ${name}`;
    clearTimeout(addedTimer);
    addedTimer = setTimeout(() => (addedNote = null), 1800);
  }

  // The native picker only takes #rrggbb.
  let pickerValue = $derived(color ? toHex({ ...color, a: 1 }) : '#000000');
</script>

<div class="du-head">
  <h2>Color</h2>
  {#if addedNote}<span class="du-status du-ok">{addedNote}</span>{/if}
</div>

<div class="layout">
<div class="main">

<div class="du-head">
  <input class="du-input grow" bind:value={input} placeholder="Any CSS color: #3b82f6, rgb(…), hsl(…), oklch(…), tomato…" spellcheck="false" />
  <input class="native" type="color" value={pickerValue} oninput={(e) => (input = e.currentTarget.value)} title="Pick a color" />
  <button class="du-btn" onclick={pickFromScreen} disabled={picking} title="Pick a color from anywhere on screen">
    {picking ? 'Picking…' : 'Eyedropper'}
  </button>
  <button class="du-btn primary" onclick={addToActive} disabled={!currentHex} title={activeName ? `Add to ${activeName}` : 'Add to a new palette'}>
    + {activeName ? `Add to ${activeName}` : 'Save to palette'}
  </button>
</div>

{#if picking}
  <div class="pick-hint" role="status">
    <span class="pick-swatch" style:background={hover ?? 'transparent'}></span>
    <code>{hover ?? '—'}</code>
    <span class="du-note">Click anywhere to pick · Esc or right-click to cancel</span>
  </div>
{:else if pickError}
  <div class="du-status du-err">{pickError}</div>
{/if}

{#if !color}
  <div class="du-status du-err">✗ Not a color the browser understands.</div>
{:else}
  <div class="top">
    <div class="swatch checker"><div style:background={input}></div></div>
    <div class="du-rows formats">
      {#each formats as f (f.label)}
        <span class="k">{f.label}</span>
        <span class="v">{f.value}</span>
        <CopyButton text={f.value} />
      {/each}
    </div>
  </div>

  <div>
    <div class="du-label">Shades <span class="du-note">click to use</span></div>
    <div class="shades">
      {#each shades(color) as s (s)}
        <button class="shade" style:background={s} title={s} onclick={() => (input = toHex(parseCssColor(s)!))} aria-label="Use {s}"></button>
      {/each}
    </div>
  </div>

  <div>
    <div class="du-label">Contrast (WCAG)</div>
    <div class="checks">
      {#each checks as c (c.name)}
        <div class="check">
          <div class="sample" style:background={toRgbString(c.bg)} style:color={toRgbString(c.fg)}>Aa</div>
          <div>
            <div class="ratio">{c.ratio.toFixed(2)}:1</div>
            <div class="grade g-{grade(c.ratio).replace(' ', '-')}">{grade(c.ratio)}</div>
            <div class="du-note">{c.name}</div>
          </div>
        </div>
      {/each}
    </div>
    <div class="du-head against">
      <span class="du-note">Text color to check against it:</span>
      <input class="du-input small" bind:value={against} spellcheck="false" />
    </div>
    <p class="du-note">AA needs 4.5:1 for normal text and 3:1 for large text; AAA needs 7:1.</p>
  </div>
{/if}
</div>

<PalettePanel current={currentHex} onpick={(v) => (input = v)} />
</div>

<style>
  .layout {
    display: grid;
    grid-template-columns: minmax(0, 1fr) minmax(260px, 340px);
    gap: 20px;
    align-items: start;
  }
  .main {
    display: flex;
    flex-direction: column;
    gap: 10px;
    min-width: 0;
  }
  @container (max-width: 900px) {
    .layout {
      grid-template-columns: minmax(0, 1fr);
    }
  }
  .pick-hint {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 6px 10px;
    border: 1px dashed var(--border-color, #444);
    border-radius: 6px;
  }
  .pick-swatch {
    width: 22px;
    height: 22px;
    border-radius: 4px;
    border: 1px solid var(--border-color, #444);
  }
  .grow {
    flex: 1;
    min-width: 220px;
  }
  .native {
    width: 40px;
    height: 28px;
    padding: 0;
    border: 1px solid var(--border);
    border-radius: 4px;
    background: none;
    cursor: pointer;
  }
  .top {
    display: flex;
    gap: 16px;
    align-items: center;
    flex-wrap: wrap;
  }
  .swatch {
    width: 120px;
    height: 120px;
    border-radius: 8px;
    border: 1px solid var(--border);
    overflow: hidden;
    flex-shrink: 0;
  }
  .swatch div {
    width: 100%;
    height: 100%;
  }
  /* Shows see-through colors as see-through. */
  .checker {
    background: repeating-conic-gradient(#808080 0 25%, #c0c0c0 0 50%) 0 0 / 16px 16px;
  }
  .formats {
    flex: 1;
    min-width: 260px;
  }
  .shades {
    display: flex;
    gap: 4px;
  }
  .shade {
    width: 36px;
    height: 28px;
    border-radius: 4px;
    border: 1px solid var(--border);
    cursor: pointer;
  }
  .checks {
    display: flex;
    gap: 12px;
    flex-wrap: wrap;
  }
  .check {
    display: flex;
    gap: 10px;
    align-items: center;
    border: 1px solid var(--border);
    border-radius: 6px;
    padding: 8px 12px 8px 8px;
    background: var(--bg-panel);
  }
  .sample {
    width: 48px;
    height: 48px;
    border-radius: 4px;
    display: flex;
    align-items: center;
    justify-content: center;
    font-size: 20px;
    font-weight: 600;
    border: 1px solid var(--border);
  }
  .ratio {
    font-weight: 600;
    font-family: 'Cascadia Mono', Consolas, monospace;
  }
  .grade {
    font-size: 11px;
    font-weight: 700;
  }
  .g-AAA,
  .g-AA {
    color: #3fb950;
  }
  .g-AA-large {
    color: #d29922;
  }
  .g-Fail {
    color: #f85149;
  }
  .against {
    margin-top: 8px;
  }
  .du-input.small {
    width: 160px;
  }
</style>
