<script lang="ts">
  import { confirmAction } from '$lib/utils/confirmDialog';
  import { palettes } from '$lib/stores/paletteStore';
  import { isSettingsOpen } from '$lib/stores/settingsStore';
  import { currentView } from '$lib/stores/viewStore';
  import {
    createTheme,
    customThemes,
    deleteTheme,
    duplicateTheme,
    renameTheme,
    setThemeColor,
    theme,
  } from '$lib/stores/theme';
  import {
    ADVANCED_SLOTS,
    MAIN_SLOTS,
    linkedColor,
    opaqueHex,
    parseColor,
    readabilityWarnings,
    resolveTheme,
    type CustomTheme,
    type ThemeSlot,
  } from '$lib/themes/themeModel';

  let editingId = $state<string | null>(null);
  let selectedVar = $state(MAIN_SLOTS[0].cssVar);
  let chosenPaletteId = $state<string | null>(null);
  let showAdvanced = $state(false);

  const editing = $derived($customThemes.find((t) => t.id === editingId) ?? null);
  const colors = $derived<Record<string, string>>(editing ? resolveTheme(editing, $palettes) : {});
  const warnings = $derived(editing ? readabilityWarnings(colors) : []);
  const sourcePalette = $derived($palettes.find((p) => p.id === chosenPaletteId) ?? $palettes[0] ?? null);
  const selectedLabel = $derived([...MAIN_SLOTS, ...ADVANCED_SLOTS].find((s) => s.cssVar === selectedVar)?.label ?? '');

  /** Editing shows on the whole app as it happens, so the theme being edited is put on. */
  function edit(id: string) {
    editingId = id;
    theme.set(id);
  }

  function create() {
    edit(createTheme());
    selectedVar = MAIN_SLOTS[0].cssVar;
  }

  function duplicate(t: CustomTheme) {
    const id = duplicateTheme(t.id);
    if (id) edit(id);
  }

  async function remove(t: CustomTheme) {
    if (!(await confirmAction(`Delete the theme “${t.name}”?\n\nThis can't be undone.`, { title: 'Delete theme', confirm: 'Delete', danger: true }))) return;
    if (editingId === t.id) editingId = null;
    deleteTheme(t.id);
  }

  function typeColor(slot: ThemeSlot, input: HTMLInputElement) {
    const value = input.value.trim();
    if (editing && value && parseColor(value)) setThemeColor(editing.id, slot.cssVar, { value });
    else input.value = colors[slot.cssVar]; // Not a color, so it goes back to what it was.
  }

  function usePaletteColor(paletteId: string, colorId: string, value: string) {
    if (editing) setThemeColor(editing.id, selectedVar, { value, paletteId, colorId });
  }

  function unlink(slot: ThemeSlot) {
    if (editing) setThemeColor(editing.id, slot.cssVar, { value: editing.colors[slot.cssVar].value });
  }

  function openPalettes() {
    $isSettingsOpen = false;
    $currentView = 'utils';
  }
</script>

{#snippet slotRow(slot: ThemeSlot, advanced: boolean)}
  {@const ref = editing?.colors[slot.cssVar]}
  {@const link = linkedColor(ref, $palettes)}
  <div class="slot" class:selected={selectedVar === slot.cssVar}>
    <button class="slot-name" onclick={() => (selectedVar = slot.cssVar)} title="Select, then click a palette color to link it">
      <span class="label">{slot.label}</span>
      <span class="hint">{advanced && !ref ? `Automatic: ${slot.hint.toLowerCase()}` : advanced ? 'Set by you' : slot.hint}</span>
    </button>
    {#if link}
      <span class="link-chip" title="Follows this color in the {link.palette.name} palette">
        {link.color.name || link.color.value} · {link.palette.name}
      </span>
      <button class="mini" onclick={() => unlink(slot)} title="Keep this color, but stop following the palette">Unlink</button>
    {:else}
      <input
        class="code"
        value={colors[slot.cssVar]}
        spellcheck="false"
        aria-label="{slot.label} color"
        onchange={(e) => typeColor(slot, e.currentTarget)}
      />
    {/if}
    <span class="checker">
      <input
        type="color"
        value={opaqueHex(colors[slot.cssVar] ?? '#000000')}
        aria-label="Pick the {slot.label} color"
        title="Pick a color"
        style:opacity={parseColor(colors[slot.cssVar] ?? '')?.a === 0 ? 0 : 1}
        oninput={(e) => editing && setThemeColor(editing.id, slot.cssVar, { value: e.currentTarget.value })}
      />
    </span>
    {#if advanced && ref}
      <button class="mini" onclick={() => editing && setThemeColor(editing.id, slot.cssVar, null)} title="Go back to working this color out">Auto</button>
    {/if}
  </div>
{/snippet}

<div class="themes">
  {#if $customThemes.length === 0}
    <p class="empty">You don't have any themes of your own yet. A new theme starts from the colors you're using now.</p>
  {/if}

  {#each $customThemes as t (t.id)}
    {@const shown = resolveTheme(t, $palettes)}
    <div class="theme-row" class:active={$theme === t.id}>
      <span class="strip" aria-hidden="true">
        {#each MAIN_SLOTS as slot (slot.cssVar)}
          <span style:background={shown[slot.cssVar]}></span>
        {/each}
      </span>
      <span class="theme-name">{t.name}</span>
      {#if $theme === t.id}
        <span class="in-use">In use</span>
      {:else}
        <button class="mini" onclick={() => theme.set(t.id)}>Use</button>
      {/if}
      <button class="mini" aria-expanded={editingId === t.id} onclick={() => (editingId === t.id ? (editingId = null) : edit(t.id))}>
        {editingId === t.id ? 'Done' : 'Edit'}
      </button>
      <button class="mini" onclick={() => duplicate(t)}>Duplicate</button>
      <button class="mini danger" onclick={() => remove(t)}>Delete</button>
    </div>
  {/each}

  <button class="new-theme" onclick={create}>+ New theme</button>

  {#if editing}
    <div class="editor">
      <label class="name">
        <span>Name</span>
        <input class="code plain" value={editing.name} onchange={(e) => renameTheme(editing!.id, e.currentTarget.value)} />
      </label>

      <div class="palette">
        {#if $palettes.length === 0}
          <p class="hint">
            Colors from a palette stay linked, so changing the palette changes the theme.
            <button class="text-link" onclick={openPalettes}>Make a palette in Dev Utilities</button>
          </p>
        {:else}
          <div class="palette-head">
            <span class="palette-title">Set <strong>{selectedLabel}</strong> from</span>
            <select
              aria-label="Palette"
              value={sourcePalette?.id}
              onchange={(e) => (chosenPaletteId = e.currentTarget.value)}
            >
              {#each $palettes as p (p.id)}
                <option value={p.id}>{p.name}</option>
              {/each}
            </select>
          </div>
          {#if sourcePalette?.colors.length}
            <div class="swatches">
              {#each sourcePalette.colors as c (c.id)}
                <button
                  class="swatch"
                  class:linked={editing.colors[selectedVar]?.colorId === c.id}
                  style:background={c.value}
                  title="{c.name ? `${c.name} · ` : ''}{c.value}"
                  aria-label="Use {c.name || c.value} for {selectedLabel}"
                  onclick={() => usePaletteColor(sourcePalette.id, c.id, c.value)}
                ></button>
              {/each}
            </div>
          {:else}
            <p class="hint">This palette has no colors yet. <button class="text-link" onclick={openPalettes}>Add some in Dev Utilities</button></p>
          {/if}
        {/if}
      </div>

      {#each warnings as warning (warning)}
        <p class="warning" role="status">{warning}</p>
      {/each}

      <div class="slots">
        {#each MAIN_SLOTS as slot (slot.cssVar)}
          {@render slotRow(slot, false)}
        {/each}
      </div>

      <button class="advanced-toggle" aria-expanded={showAdvanced} onclick={() => (showAdvanced = !showAdvanced)}>
        {showAdvanced ? '▾' : '▸'} Advanced
      </button>
      {#if showAdvanced}
        <div class="slots">
          {#each ADVANCED_SLOTS as slot (slot.cssVar)}
            {@render slotRow(slot, true)}
          {/each}
        </div>
      {/if}
    </div>
  {/if}
</div>

<style>
  .themes { display: flex; flex-direction: column; gap: 8px; }
  .empty, .hint { margin: 0; font-size: 0.8rem; line-height: 1.4; color: var(--text-muted); }

  .theme-row {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 7px 10px;
    background: var(--bg-input);
    border: 1px solid var(--border);
    border-radius: 6px;
  }
  .theme-row.active { border-color: var(--border-focus); }
  .strip { flex: none; display: flex; height: 18px; border: 1px solid var(--border); border-radius: 3px; overflow: hidden; }
  .strip span { width: 9px; }
  .theme-name { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-size: 0.875rem; color: var(--text-main); }
  .in-use { font-size: 0.75rem; color: var(--text-muted); padding: 0 6px; }

  .mini, .new-theme, .advanced-toggle {
    flex: none;
    padding: 3px 8px;
    font-size: 0.75rem;
    color: var(--text-main);
    background: transparent;
    border: 1px solid var(--border);
    border-radius: 4px;
    cursor: pointer;
  }
  .mini:hover, .new-theme:hover, .advanced-toggle:hover { background: var(--hover-bg); }
  .mini.danger:hover { color: #f85149; border-color: #f85149; }
  .new-theme { align-self: flex-start; padding: 6px 12px; font-size: 0.8rem; }

  .editor {
    display: flex;
    flex-direction: column;
    gap: 10px;
    margin-top: 4px;
    padding: 12px;
    border: 1px solid var(--border);
    border-radius: 6px;
  }
  .name { display: flex; align-items: center; gap: 10px; font-size: 0.85rem; color: var(--text-main); }
  .name input { flex: 1; }

  .palette { display: flex; flex-direction: column; gap: 8px; }
  .palette-head { display: flex; align-items: center; gap: 8px; }
  .palette-title { font-size: 0.8rem; color: var(--text-muted); }
  .palette-title strong { color: var(--text-main); }
  .palette select {
    min-width: 0;
    padding: 3px 6px;
    font-size: 0.8rem;
    color: var(--text-main);
    background: var(--bg-input);
    border: 1px solid var(--border);
    border-radius: 4px;
  }
  .swatches { display: flex; flex-wrap: wrap; gap: 5px; }
  .swatch { width: 26px; height: 26px; padding: 0; border: 1px solid var(--border); border-radius: 5px; cursor: pointer; }
  .swatch:hover { border-color: var(--text-main); }
  .swatch.linked { outline: 2px solid var(--border-focus); outline-offset: 1px; }
  .text-link { padding: 0; font: inherit; color: var(--border-focus); background: none; border: none; text-decoration: underline; cursor: pointer; }

  .warning {
    margin: 0;
    padding: 6px 10px;
    font-size: 0.8rem;
    color: var(--text-main);
    background: rgba(217, 119, 6, 0.18);
    border-left: 3px solid #d97706;
    border-radius: 3px;
  }

  .slots { display: flex; flex-direction: column; gap: 2px; }
  .slot {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 4px 6px;
    border-left: 3px solid transparent;
    border-radius: 3px;
  }
  .slot.selected { background: var(--hover-bg); border-left-color: var(--border-focus); }
  .slot-name { flex: 1; min-width: 0; display: flex; flex-direction: column; padding: 0; text-align: left; background: none; border: none; cursor: pointer; }
  .label { font-size: 0.85rem; color: var(--text-main); }
  .slot-name .hint { font-size: 0.72rem; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }

  .code {
    box-sizing: border-box;
    width: 150px;
    padding: 3px 6px;
    font-family: 'Fira Code', monospace;
    font-size: 0.75rem;
    color: var(--text-main);
    background: var(--bg-input);
    border: 1px solid var(--border);
    border-radius: 4px;
    outline: none;
  }
  .code.plain { width: auto; font-family: inherit; font-size: 0.85rem; }
  .code:focus { border-color: var(--border-focus); }
  .link-chip {
    max-width: 180px;
    padding: 2px 8px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: 0.75rem;
    color: var(--text-main);
    border: 1px solid var(--border-focus);
    border-radius: 10px;
  }
  .checker {
    flex: none;
    display: block;
    width: 26px;
    height: 22px;
    border-radius: 4px;
    background: repeating-conic-gradient(#808080 0 25%, #c0c0c0 0 50%) 0 0 / 8px 8px;
    overflow: hidden;
  }
  .checker input { display: block; width: 100%; height: 100%; padding: 0; border: 1px solid var(--border); border-radius: 4px; background: none; cursor: pointer; }
  .checker input::-webkit-color-swatch-wrapper { padding: 0; }
  .checker input::-webkit-color-swatch { border: none; }
  .advanced-toggle { align-self: flex-start; border: none; padding: 3px 0; color: var(--text-muted); }
  .advanced-toggle:hover { background: none; color: var(--text-main); }
</style>
