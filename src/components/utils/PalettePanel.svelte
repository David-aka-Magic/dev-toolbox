<script lang="ts">
  import { tick } from 'svelte';
  import { invoke } from '@tauri-apps/api/core';
  import { save, open } from '@tauri-apps/plugin-dialog';
  import { confirmAction } from '$lib/utils/confirmDialog';
  import { EXPORT_FORMATS, exportPalette, toFile, fromFile, slug, type ExportFormat, type Palette } from '$lib/devutils/palettes';
  import {
    palettes,
    activePaletteId,
    createPalette,
    renamePalette,
    deletePalette,
    addColor,
    updateColor,
    removeColor,
    moveColor,
    importPalettes,
  } from '$lib/stores/paletteStore';

  /**
   * Named palettes ("folders" of colors, e.g. one per project).
   * `current`: the color in the tool now (#hex), for "Add" and "Replace".
   * `onpick`: load a saved color back into the tool.
   */
  let { current, onpick }: { current: string | null; onpick: (value: string) => void } = $props();

  let renaming = $state<string | null>(null);
  let renameValue = $state('');
  let renameInput = $state<HTMLInputElement>();
  let selected = $state<{ pid: string; cid: string } | null>(null);
  let copyMenu = $state<string | null>(null);
  let notice = $state<{ pid: string | null; text: string; error?: boolean } | null>(null);
  let noticeTimer: ReturnType<typeof setTimeout> | undefined;

  function flash(pid: string | null, text: string, error = false) {
    notice = { pid, text, error };
    clearTimeout(noticeTimer);
    noticeTimer = setTimeout(() => (notice = null), error ? 5000 : 1800);
  }

  async function startRename(p: Palette) {
    renaming = p.id;
    renameValue = p.name;
    await tick();
    renameInput?.focus();
    renameInput?.select();
  }

  function finishRename() {
    if (renaming) renamePalette(renaming, renameValue);
    renaming = null;
  }

  async function newPalette() {
    const id = createPalette();
    const p = $palettes.find((x) => x.id === id);
    if (p) await startRename(p);
  }

  async function remove(p: Palette) {
    const msg = p.colors.length
      ? `Delete the palette “${p.name}” and its ${p.colors.length} color${p.colors.length === 1 ? '' : 's'}?\n\nThis can't be undone (unless you exported it).`
      : `Delete the empty palette “${p.name}”?`;
    if (!(await confirmAction(msg, { title: 'Delete palette', confirm: 'Delete', danger: true }))) return;
    if (selected?.pid === p.id) selected = null;
    deletePalette(p.id);
  }

  function add(pid: string) {
    if (!current) return;
    const r = addColor(current, pid);
    activePaletteId.set(r.paletteId);
    if (r.colorId) selected = { pid: r.paletteId, cid: r.colorId };
    flash(r.paletteId, r.added ? 'Added' : 'Already in this palette');
  }

  function pick(pid: string, cid: string, value: string) {
    selected = selected?.cid === cid ? null : { pid, cid };
    activePaletteId.set(pid);
    onpick(value);
  }

  async function copyAs(p: Palette, f: ExportFormat) {
    copyMenu = null;
    try {
      await navigator.clipboard.writeText(exportPalette(p, f));
      flash(p.id, `Copied as ${EXPORT_FORMATS.find((x) => x.id === f)?.label}`);
    } catch {
      flash(p.id, 'Couldn’t copy', true);
    }
  }

  async function exportToFile(list: Palette[], name: string) {
    copyMenu = null;
    try {
      const path = await save({ filters: [{ name: 'Palette (JSON)', extensions: ['json'] }], defaultPath: `${name}.json` });
      if (!path) return;
      await invoke('write_file', { path, content: toFile(list) });
      flash(list.length === 1 ? list[0].id : null, 'Saved to file');
    } catch (e) {
      flash(null, `Couldn’t save: ${e}`, true);
    }
  }

  async function importFile() {
    try {
      const path = await open({ multiple: false, filters: [{ name: 'Palette (JSON)', extensions: ['json'] }] });
      if (!path || Array.isArray(path)) return;
      const text = await invoke<string>('read_file', { path });
      const base = path.split(/[\\/]/).pop()?.replace(/\.json$/i, '') ?? 'Imported';
      const n = importPalettes(fromFile(text, base));
      flash(null, `Imported ${n} palette${n === 1 ? '' : 's'}`);
    } catch (e) {
      flash(null, e instanceof Error ? e.message : `Couldn’t import: ${e}`, true);
    }
  }

  let sel = $derived.by(() => {
    if (!selected) return null;
    const p = $palettes.find((x) => x.id === selected!.pid);
    const c = p?.colors.find((x) => x.id === selected!.cid);
    return p && c ? { p, c, index: p.colors.indexOf(c) } : null;
  });
</script>

<svelte:window onclick={() => (copyMenu = null)} onkeydown={(e) => e.key === 'Escape' && (copyMenu = null)} />

<aside class="panel">
  <div class="du-label">
    Palettes
    <span class="du-spacer"></span>
    <button class="du-btn small" onclick={newPalette} title="Make a new palette, e.g. for a project">+ New</button>
    <button class="du-btn small" onclick={importFile} title="Add palettes from a JSON file">Import</button>
    <button class="du-btn small" onclick={() => exportToFile($palettes, 'palettes')} disabled={!$palettes.length} title="Save every palette to one file">Export all</button>
  </div>

  {#if notice && notice.pid === null}
    <div class="du-status" class:du-err={notice.error} class:du-ok={!notice.error}>{notice.text}</div>
  {/if}

  {#if !$palettes.length}
    <div class="empty">
      <p>Keep the colors for each project together.</p>
      <p class="du-note">Make a palette, then pick a color and press <strong>+</strong> to add it. Click a saved color to load it back.</p>
      <button class="du-btn primary" onclick={newPalette}>Make a palette</button>
    </div>
  {/if}

  <div class="list">
    {#each $palettes as p (p.id)}
      <div class="pal" class:active={$activePaletteId === p.id}>
        <div class="pal-head">
          {#if renaming === p.id}
            <input
              class="du-input rename"
              bind:this={renameInput}
              bind:value={renameValue}
              onkeydown={(e) => {
                if (e.key === 'Enter') finishRename();
                if (e.key === 'Escape') renaming = null;
              }}
              onblur={finishRename}
              aria-label="Palette name"
            />
          {:else}
            <button class="pal-name" onclick={() => activePaletteId.set(p.id)} ondblclick={() => startRename(p)} title="Double-click to rename">
              {p.name}
            </button>
            <span class="du-note">{p.colors.length}</span>
          {/if}
          <span class="du-spacer"></span>
          <button class="icon" onclick={() => add(p.id)} disabled={!current} title="Add the current color{current ? ` (${current})` : ''}">+</button>
          <div class="menu-wrap">
            <button class="icon" onclick={(e) => { e.stopPropagation(); copyMenu = copyMenu === p.id ? null : p.id; }} disabled={!p.colors.length} title="Copy as code or save to a file" aria-haspopup="menu">⧉</button>
            {#if copyMenu === p.id}
              <div class="menu" role="menu">
                {#each EXPORT_FORMATS as f (f.id)}
                  <button role="menuitem" onclick={() => copyAs(p, f.id)}>Copy as {f.label}</button>
                {/each}
                <div class="sep"></div>
                <button role="menuitem" onclick={() => exportToFile([p], slug(p.name))}>Save to file…</button>
              </div>
            {/if}
          </div>
          <button class="icon" onclick={() => startRename(p)} title="Rename">✎</button>
          <button class="icon danger" onclick={() => remove(p)} title="Delete palette">✕</button>
        </div>

        {#if p.colors.length}
          <div class="swatches">
            {#each p.colors as c (c.id)}
              <button
                class="swatch checker"
                class:selected={selected?.cid === c.id}
                onclick={() => pick(p.id, c.id, c.value)}
                title="{c.name ? c.name + ' · ' : ''}{c.value}"
                aria-label="{c.name || c.value}"
              ><span style:background={c.value}></span></button>
            {/each}
          </div>
        {:else}
          <p class="du-note">Empty. Pick a color and press + to add it.</p>
        {/if}

        {#if notice && notice.pid === p.id}
          <div class="du-status" class:du-err={notice.error} class:du-ok={!notice.error}>{notice.text}</div>
        {/if}

        {#if sel && sel.p.id === p.id}
          <div class="editor">
            <input
              class="du-input"
              value={sel.c.name}
              placeholder="Name, e.g. primary"
              onchange={(e) => updateColor(p.id, sel!.c.id, { name: e.currentTarget.value.trim() })}
              aria-label="Color name"
              spellcheck="false"
            />
            <code>{sel.c.value}</code>
            <div class="editor-btns">
              <button class="icon" onclick={() => moveColor(p.id, sel!.c.id, -1)} disabled={sel.index === 0} title="Move left">◀</button>
              <button class="icon" onclick={() => moveColor(p.id, sel!.c.id, 1)} disabled={sel.index === p.colors.length - 1} title="Move right">▶</button>
              <button
                class="du-btn small"
                onclick={() => current && updateColor(p.id, sel!.c.id, { value: current })}
                disabled={!current || current.toLowerCase() === sel.c.value.toLowerCase()}
                title="Change this saved color to the one in the tool now"
              >Replace with current</button>
              <button class="du-btn small" onclick={() => { removeColor(p.id, sel!.c.id); selected = null; }}>Remove</button>
            </div>
          </div>
        {/if}
      </div>
    {/each}
  </div>
  <p class="du-note">Palettes are saved in the app. Export keeps a copy as a file.</p>
</aside>

<style>
  .panel {
    display: flex;
    flex-direction: column;
    gap: 8px;
    min-width: 0;
  }
  .empty {
    border: 1px dashed var(--border);
    border-radius: 6px;
    padding: 14px;
    display: flex;
    flex-direction: column;
    gap: 6px;
    align-items: flex-start;
  }
  .empty p {
    margin: 0;
  }
  .list {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .pal {
    border: 1px solid var(--border);
    border-radius: 6px;
    background: var(--bg-panel);
    padding: 8px 10px;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .pal.active {
    border-color: var(--border-focus);
  }
  .pal-head {
    display: flex;
    align-items: center;
    gap: 4px;
    min-width: 0;
  }
  .pal-name {
    background: none;
    border: none;
    padding: 0;
    color: var(--text-main);
    font-weight: 600;
    font-size: 13px;
    cursor: pointer;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    min-width: 0;
    text-align: left;
  }
  .rename {
    flex: 1;
    padding: 2px 6px;
    font-family: inherit;
  }
  .icon {
    width: 22px;
    height: 22px;
    flex-shrink: 0;
    border: none;
    border-radius: 4px;
    background: transparent;
    color: var(--text-muted);
    cursor: pointer;
    font-size: 12px;
    line-height: 1;
  }
  .icon:hover:not(:disabled) {
    background: var(--hover-bg);
    color: var(--text-main);
  }
  .icon:disabled {
    opacity: 0.35;
    cursor: default;
  }
  .icon.danger:hover:not(:disabled) {
    color: #f85149;
  }
  .menu-wrap {
    position: relative;
  }
  .menu {
    position: absolute;
    right: 0;
    top: 24px;
    z-index: 30;
    min-width: 180px;
    background: var(--bg-panel);
    border: 1px solid var(--border);
    border-radius: 6px;
    box-shadow: 0 8px 24px rgba(0, 0, 0, 0.35);
    padding: 4px;
    display: flex;
    flex-direction: column;
  }
  .menu button {
    background: none;
    border: none;
    text-align: left;
    color: var(--text-main);
    font-size: 12px;
    padding: 6px 10px;
    border-radius: 4px;
    cursor: pointer;
  }
  .menu button:hover {
    background: var(--hover-bg);
  }
  .sep {
    height: 1px;
    background: var(--border);
    margin: 4px 0;
  }
  .swatches {
    display: flex;
    flex-wrap: wrap;
    gap: 5px;
  }
  .swatch {
    width: 30px;
    height: 30px;
    padding: 0;
    border-radius: 5px;
    border: 1px solid var(--border);
    overflow: hidden;
    cursor: pointer;
  }
  .swatch span {
    display: block;
    width: 100%;
    height: 100%;
  }
  .swatch.selected {
    outline: 2px solid var(--border-focus);
    outline-offset: 1px;
  }
  .checker {
    background: repeating-conic-gradient(#808080 0 25%, #c0c0c0 0 50%) 0 0 / 10px 10px;
  }
  .editor {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
    border-top: 1px solid var(--border);
    padding-top: 8px;
  }
  .editor .du-input {
    flex: 1;
    min-width: 120px;
    padding: 3px 6px;
  }
  .editor code {
    font-family: 'Cascadia Mono', Consolas, monospace;
    font-size: 12px;
    color: var(--text-muted);
  }
  .editor-btns {
    display: flex;
    align-items: center;
    gap: 4px;
  }
</style>
