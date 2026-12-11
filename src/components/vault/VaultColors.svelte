<script lang="ts">
  import { onMount } from 'svelte';
  import { confirmAction } from '$lib/utils/confirmDialog';
  import { palettes } from '$lib/stores/paletteStore';
  import { settings } from '$lib/stores/settingsStore';
  import {
    addVaultColors,
    deleteVaultColor,
    ensureVaultLoaded,
    recolorVaultColor,
    renameVaultColor,
    vaultColors,
    vaultNotes,
  } from '$lib/stores/vaultStore';
  import {
    BUILT_IN_COLORS,
    colorNameFrom,
    colorUses,
    isColorName,
    isHexColor,
    type VaultColor,
  } from '$lib/utils/vaultLinks';
  import { opaqueHex, parseColor } from '$lib/themes/themeModel';
  import { toHex } from '$lib/devutils/color';

  let newName = $state('');
  let newValue = $state('#ff8800');
  let chosenPaletteId = $state('');
  let message = $state<{ text: string; error: boolean } | null>(null);
  let ready = $state(false);

  const nameReady = $derived(isColorName(newName.trim().toLowerCase()));
  const importable = $derived($palettes.filter((p) => p.colors.length > 0));
  const chosenPalette = $derived(importable.find((p) => p.id === chosenPaletteId) ?? importable[0] ?? null);

  function report(text: string, error = false) {
    message = { text, error };
  }

  async function attempt(work: () => Promise<void>) {
    message = null;
    try {
      await work();
    } catch (e) {
      report(e instanceof Error ? e.message : String(e), true);
    }
  }

  async function open() {
    ready = false;
    await attempt(async () => {
      await ensureVaultLoaded();
      ready = true;
    });
  }

  onMount(open);

  // A different vault folder has different colors.
  let lastPath = $settings.vaultPath;
  $effect(() => {
    if ($settings.vaultPath !== lastPath) {
      lastPath = $settings.vaultPath;
      open();
    }
  });

  function add(event: SubmitEvent) {
    event.preventDefault();
    const name = newName.trim().toLowerCase();
    if (!isColorName(name)) return;
    attempt(async () => {
      if ($vaultColors.some((c) => c.name === name)) throw new Error(`You already have a color called ${name}.`);
      await addVaultColors([{ name, value: newValue }]);
      newName = '';
    });
  }

  function rename(color: VaultColor, input: HTMLInputElement) {
    const name = input.value.trim().toLowerCase();
    input.value = color.name;
    if (name === color.name) return;
    attempt(async () => {
      if (!isColorName(name)) throw new Error('A color name uses letters, numbers and dashes, and starts with a letter.');
      const uses = await renameVaultColor(color.name, name);
      if (uses) report(`Renamed, and updated ${uses} note${uses === 1 ? '' : 's'}.`);
    });
  }

  function typeValue(color: VaultColor, input: HTMLInputElement) {
    const typed = input.value.trim();
    const value = typed.startsWith('#') ? typed : `#${typed}`;
    input.value = color.value;
    if (!isHexColor(value)) {
      report('Use a hex code, like #ff8800.', true);
      return;
    }
    attempt(() => recolorVaultColor(color.name, value));
  }

  async function remove(color: VaultColor) {
    const uses = colorUses($vaultNotes, color.name);
    const builtIn = color.name in BUILT_IN_COLORS;
    const result = builtIn
      ? `Text colored ${color.name} goes back to the normal ${color.name}.`
      : uses
        ? `It's used in ${uses} note${uses === 1 ? '' : 's'}. That text will show as you typed it, braces included, until a color with this name is added again.`
        : `It isn't used in any note.`;
    if (!(await confirmAction(`Delete the color “${color.name}”?\n\n${result}`, { title: 'Delete color', confirm: 'Delete', danger: true }))) return;
    attempt(() => deleteVaultColor(color.name));
  }

  /** Copies a palette's colors. Each gets a name that isn't taken, and any that aren't solid are skipped. */
  function importPalette() {
    const palette = chosenPalette;
    if (!palette) return;
    attempt(async () => {
      const taken = $vaultColors.map((c) => c.name);
      const adding: VaultColor[] = [];
      for (const [i, color] of palette.colors.entries()) {
        const parsed = parseColor(color.value);
        if (!parsed) continue;
        const value = toHex(parsed);
        if ($vaultColors.some((c) => c.value.toLowerCase() === value.toLowerCase())) continue;
        const name = colorNameFrom(color.name || `${palette.name} ${i + 1}`, taken);
        taken.push(name);
        adding.push({ name, value });
      }
      await addVaultColors(adding);
      report(adding.length ? `Added ${adding.length} color${adding.length === 1 ? '' : 's'}.` : 'All of those colors are already here.');
    });
  }
</script>

<div class="vault-colors">
  <p class="hint">
    Named colors for this vault, for use as <code>{'{brand: some words}'}</code>. Changing a color changes it in every note.
    They're saved in the vault's folder, so they move with your notes. Using the name of a built-in color, like red, replaces it.
  </p>

  {#if ready}
    {#each $vaultColors as color (color.name)}
      <div class="row">
        <input
          type="color"
          value={opaqueHex(color.value)}
          aria-label="Pick the color for {color.name}"
          title="Pick a color"
          onchange={(e) => attempt(() => recolorVaultColor(color.name, e.currentTarget.value))}
        />
        <input class="text name" value={color.name} spellcheck="false" aria-label="Name of {color.name}" onchange={(e) => rename(color, e.currentTarget)} />
        <input class="text code" value={color.value} spellcheck="false" aria-label="Hex code of {color.name}" onchange={(e) => typeValue(color, e.currentTarget)} />
        <button class="action" onclick={() => remove(color)}>Delete</button>
      </div>
    {/each}

    <form class="row add" onsubmit={add}>
      <input type="color" bind:value={newValue} aria-label="Pick a color to add" title="Pick a color" />
      <input class="text name" bind:value={newName} placeholder="Name, like brand" spellcheck="false" aria-label="New color's name" />
      <button class="action" type="submit" disabled={!nameReady}>Add color</button>
    </form>

    {#if importable.length}
      <div class="row import">
        <span class="hint">Copy from a palette</span>
        <select value={chosenPalette?.id} onchange={(e) => (chosenPaletteId = e.currentTarget.value)} aria-label="Palette to copy colors from">
          {#each importable as p (p.id)}
            <option value={p.id}>{p.name} ({p.colors.length})</option>
          {/each}
        </select>
        <button class="action" onclick={importPalette}>Copy colors</button>
      </div>
    {/if}
  {/if}

  {#if message}
    <p class="message" class:error={message.error} role="status">{message.text}</p>
  {/if}
</div>

<style>
  .vault-colors { display: flex; flex-direction: column; gap: 6px; }
  .hint { margin: 0; font-size: 0.8rem; line-height: 1.4; color: var(--text-muted); }
  .hint code { font-size: 0.75rem; }
  .row { display: flex; align-items: center; gap: 6px; }
  .add { margin-top: 4px; }
  .import { margin-top: 2px; }
  input[type='color'] { flex: none; width: 26px; height: 22px; padding: 0; border: 1px solid var(--border); border-radius: 4px; background: none; cursor: pointer; }
  input[type='color']::-webkit-color-swatch-wrapper { padding: 0; }
  input[type='color']::-webkit-color-swatch { border: none; }
  .text, select {
    box-sizing: border-box;
    min-width: 0;
    padding: 4px 8px;
    font-size: 0.8rem;
    color: var(--text-main);
    background: var(--bg-input);
    border: 1px solid var(--border);
    border-radius: 4px;
    outline: none;
  }
  .text:focus, select:focus { border-color: var(--border-focus); }
  .name { flex: 1; }
  .code { width: 100px; font-family: 'Fira Code', monospace; font-size: 0.75rem; }
  select { flex: 1; }
  .action {
    flex: none;
    padding: 4px 10px;
    font-size: 0.75rem;
    color: var(--text-main);
    background: transparent;
    border: 1px solid var(--border);
    border-radius: 4px;
    cursor: pointer;
  }
  .action:hover:not(:disabled) { background: var(--hover-bg); }
  .action:disabled { opacity: 0.45; cursor: default; }
  .message { margin: 2px 0 0; font-size: 0.8rem; color: var(--text-muted); }
  .message.error { color: #f85149; }
</style>
