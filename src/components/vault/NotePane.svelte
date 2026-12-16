<script module lang="ts">
  // Shared by both panes: the next link is probably to somewhere near the last one.
  let lastLinkFolder = '';
  // A tab being dragged, which could end up in either pane.
  let draggedTab: { paneId: number; tabId: number } | null = null;
</script>

<script lang="ts">
  import { open as openDialog } from '@tauri-apps/plugin-dialog';
  import NoteEditor from './NoteEditor.svelte';
  import { notePresence, presenceText } from '$lib/stores/teamServerStore';
  import GraphView from './GraphView.svelte';
  import FileIcon from '../ui/FileIcon.svelte';
  import {
    GRAPH_TAB, activateTab, activeTab, closeTab, focusPane, moveEntry, moveTab, openNote, splitPane, stepHistory,
    tabPath, unsplitPane, vaultColors, vaultLayout, type VaultPane, type VaultTab,
  } from '$lib/stores/vaultStore';
  import { dailyNotes, dayOfNote, today } from '$lib/stores/dailyNoteStore';
  import { longDay, nearDay, tabDay } from '$lib/utils/days';
  import { pathName } from '$lib/utils/fileLinks';
  import { BUILT_IN_COLORS, isHexColor } from '$lib/utils/vaultLinks';
  import { isSettingsOpen } from '$lib/stores/settingsStore';
  import { noteName, parentOf } from '$lib/utils/vaultLinks';

  let {
    pane,
    focused = false,
    active = false,
    blocked = false,
    last = false,
    panelOpen = false,
    attempt,
    onerror,
    onlink,
    onurl,
    ontag,
    ontogglepanel,
  }: {
    pane: VaultPane;
    focused?: boolean;
    /** Whether the Vault is the tool on screen. */
    active?: boolean;
    /** Something else, such as a dialog, has the keyboard. */
    blocked?: boolean;
    /** The rightmost pane, which holds the buttons for the whole view. */
    last?: boolean;
    panelOpen?: boolean;
    attempt: (work: () => Promise<unknown>) => void;
    onerror: (message: string) => void;
    onlink: (target: string, from: string, toTheSide: boolean) => void;
    onurl: (url: string) => void;
    ontag: (tag: string) => void;
    ontogglepanel: () => void;
  } = $props();

  let saveStatus = $state<'saved' | 'saving' | 'unsaved' | 'failed'>('saved');
  let titleDraft = $state('');
  let noteEditor = $state<NoteEditor>();
  let dropIndex = $state<number | null>(null);
  let colorOpen = $state(false);
  let hexDraft = $state('');
  const hexValue = $derived(hexDraft.trim().startsWith('#') ? hexDraft.trim() : `#${hexDraft.trim()}`);
  const hexGood = $derived(isHexColor(hexValue));

  const customColors = $derived(Object.fromEntries($vaultColors.map((color) => [color.name, color.value])));
  const builtInColors = $derived(Object.entries(BUILT_IN_COLORS).map(([name, value]) => [name, customColors[name] ?? value]));
  const ownColors = $derived($vaultColors.filter((color) => !(color.name in BUILT_IN_COLORS)));

  function editColors() {
    colorOpen = false;
    $isSettingsOpen = true;
  }

  function pickColor(color: string | null) {
    colorOpen = false;
    noteEditor?.setColor(color);
  }

  const tab = $derived(activeTab(pane));
  const current = $derived(tab ? tabPath(tab) : null);
  const isGraph = $derived(current === GRAPH_TAB);
  const notePath = $derived(current && !isGraph ? current : null);
  const openName = $derived(notePath ? noteName(notePath) : '');
  /** The day the open note is for, if it's a daily note. */
  const noteDay = $derived(notePath ? dayOfNote(notePath) : null);
  const notedDays = $derived([...$dailyNotes.keys()].sort());
  const dayBefore = $derived(noteDay ? (notedDays.findLast((day) => day < noteDay) ?? null) : null);
  const dayAfter = $derived(noteDay ? (notedDays.find((day) => day > noteDay) ?? null) : null);
  const openPaths = $derived(pane.tabs.map(tabPath));
  const canGoBack = $derived(!!tab && tab.index > 0);
  const canGoForward = $derived(!!tab && tab.index < tab.history.length - 1);
  const split = $derived($vaultLayout.panes.length > 1);

  $effect(() => {
    titleDraft = openName;
  });

  async function commitTitle() {
    const path = notePath;
    const name = titleDraft.trim();
    if (!path || name === noteName(path)) {
      titleDraft = openName;
      return;
    }
    try {
      await moveEntry(path, parentOf(path), name);
    } catch (e) {
      onerror(String(e));
      titleDraft = openName;
    }
  }

  async function addPathLink(directory: boolean) {
    const picked = await openDialog({
      directory,
      multiple: false,
      title: directory ? 'Link to a folder' : 'Link to a file',
      defaultPath: lastLinkFolder || undefined,
    });
    if (typeof picked !== 'string') return;
    lastLinkFolder = directory ? picked : picked.slice(0, picked.length - pathName(picked).length);
    noteEditor?.insertFileLink(picked);
  }

  function closeColorsOnClickAway(e: MouseEvent) {
    if (colorOpen && !(e.target as Element).closest?.('.color-holder')) colorOpen = false;
  }

  function onkeydown(e: KeyboardEvent) {
    if (colorOpen && e.key === 'Escape') {
      e.preventDefault();
      e.stopPropagation();
      colorOpen = false;
      noteEditor?.focus();
      return;
    }
    if (!active || blocked || !focused || !notePath) return;
    if ((e.ctrlKey || e.metaKey) && e.shiftKey && !e.altKey && e.key.toLowerCase() === 'k') {
      e.preventDefault();
      colorOpen = !colorOpen;
      return;
    }
    if ((e.ctrlKey || e.metaKey) && !e.altKey && e.key.toLowerCase() === 'l') {
      e.preventDefault();
      attempt(() => addPathLink(e.shiftKey));
    }
  }

  function tabName(t: VaultTab): string {
    const path = tabPath(t);
    if (path === GRAPH_TAB) return 'Graph';
    const day = dayOfNote(path);
    return day ? tabDay(day) : noteName(path);
  }

  function goToDay(day: string | null) {
    const path = day && $dailyNotes.get(day);
    if (!path) return;
    focusPane(pane.id);
    attempt(() => openNote(path));
  }

  function dropTab(e: DragEvent, index: number) {
    if (!draggedTab) return;
    e.preventDefault();
    e.stopPropagation();
    const { paneId, tabId } = draggedTab;
    draggedTab = null;
    dropIndex = null;
    // Taking it out of its own pane moves everything after it along by one.
    const from = pane.tabs.findIndex((t) => t.id === tabId);
    attempt(() => moveTab(paneId, tabId, pane.id, paneId === pane.id && from >= 0 && from < index ? index - 1 : index));
  }

  function dragOverTab(e: DragEvent, index: number) {
    if (!draggedTab) return;
    e.preventDefault();
    e.stopPropagation();
    dropIndex = index;
  }
</script>

<svelte:window onkeydowncapture={onkeydown} onmousedowncapture={closeColorsOnClickAway} />

<div class="pane" class:focused onfocusin={() => focusPane(pane.id)} onmousedown={() => focusPane(pane.id)} role="presentation">
  <div class="strip">
    <div
      class="tabs"
      role="tablist"
      tabindex="-1"
      ondragover={(e) => dragOverTab(e, pane.tabs.length)}
      ondragleave={() => (dropIndex = null)}
      ondrop={(e) => dropTab(e, pane.tabs.length)}
    >
      {#each pane.tabs as t, i (t.id)}
        <div
          class="tab"
          class:on={t.id === pane.active}
          class:drop-before={dropIndex === i}
          role="tab"
          tabindex="0"
          aria-selected={t.id === pane.active}
          title={tabPath(t) === GRAPH_TAB ? 'Graph view' : tabPath(t)}
          draggable="true"
          onclick={() => activateTab(pane.id, t.id)}
          onkeydown={(e) => { if (e.key === 'Enter') activateTab(pane.id, t.id); }}
          onauxclick={(e) => { if (e.button === 1) { e.preventDefault(); attempt(() => closeTab(pane.id, t.id)); } }}
          ondragstart={(e) => { draggedTab = { paneId: pane.id, tabId: t.id }; e.dataTransfer?.setData('text/plain', tabName(t)); }}
          ondragend={() => { draggedTab = null; dropIndex = null; }}
          ondragover={(e) => dragOverTab(e, i)}
          ondrop={(e) => dropTab(e, i)}
        >
          {#if tabPath(t) === GRAPH_TAB}
            <svg class="graph-icon" viewBox="0 0 16 16" aria-hidden="true"><circle cx="8" cy="3" r="2" /><circle cx="3.5" cy="12.5" r="2" /><circle cx="12.5" cy="12.5" r="2" /><path d="M7 4.8 4.4 10.700M9 4.800l2.6 5.9" /></svg>
          {:else}
            <FileIcon name="note.md" size={14} />
          {/if}
          <span class="tab-name">{tabName(t)}</span>
          <button
            class="tab-close"
            title="Close (Ctrl+W)"
            aria-label="Close {tabName(t)}"
            onclick={(e) => { e.stopPropagation(); attempt(() => closeTab(pane.id, t.id)); }}
          >×</button>
        </div>
      {/each}
      {#if dropIndex === pane.tabs.length}<span class="drop-end"></span>{/if}
    </div>
    {#if last}
      <button
        class="strip-button"
        title={split ? 'Back to one pane' : 'Split into two panes (Ctrl+\\)'}
        aria-label={split ? 'Back to one pane' : 'Split into two panes'}
        onclick={() => attempt(split ? unsplitPane : splitPane)}
      >
        <svg viewBox="0 0 16 16" aria-hidden="true"><rect x="1.5" y="2.5" width="13" height="11" rx="1.5" />{#if !split}<path d="M8 2.500v11" />{/if}</svg>
      </button>
      <button class="strip-button" class:on={panelOpen} title="Day, outline, links and tags" aria-label="Day, outline, links and tags" onclick={ontogglepanel}>
        <svg viewBox="0 0 16 16" aria-hidden="true"><rect x="1.5" y="2.5" width="13" height="11" rx="1.5" /><path d="M10.5 2.500v11" /></svg>
      </button>
    {/if}
  </div>

  {#if notePath}
    <div class="note-head">
      <button class="nav" title="Back (Alt+Left)" aria-label="Back" disabled={!canGoBack} onclick={() => { focusPane(pane.id); attempt(() => stepHistory(-1)); }}>←</button>
      <button class="nav" title="Forward (Alt+Right)" aria-label="Forward" disabled={!canGoForward} onclick={() => { focusPane(pane.id); attempt(() => stepHistory(1)); }}>→</button>
      <span class="crumbs">{parentOf(notePath).replaceAll('/', ' / ')}</span>
      <div class="color-holder">
        <!-- Keeps the editor's selection when the mouse goes down here. -->
        <button class="link-button" title="Color the selected text (Ctrl+Shift+K)" aria-expanded={colorOpen} onmousedown={(e) => e.preventDefault()} onclick={() => (colorOpen = !colorOpen)}>Color</button>
        {#if colorOpen}
          <div class="colors" role="dialog" aria-label="Text color">
            <div class="swatches">
              {#each builtInColors as [name, value] (name)}
                <button class="swatch" style:background={value} title={name} aria-label={name} onmousedown={(e) => e.preventDefault()} onclick={() => pickColor(name)}></button>
              {/each}
            </div>
            {#if ownColors.length}
              <div class="swatches own">
                {#each ownColors as color (color.name)}
                  <button class="swatch" style:background={color.value} title={color.name} aria-label={color.name} onmousedown={(e) => e.preventDefault()} onclick={() => pickColor(color.name)}></button>
                {/each}
              </div>
            {/if}
            <form class="hex" onsubmit={(e) => { e.preventDefault(); if (hexGood) pickColor(hexValue); }}>
              <span class="hex-preview" style:background={hexGood ? hexValue : 'transparent'}></span>
              <input bind:value={hexDraft} placeholder="#ff8800" aria-label="Hex code" spellcheck="false" class:bad={hexDraft.trim() !== '' && !hexGood} />
              <button type="submit" class="link-button" disabled={!hexGood}>Use</button>
            </form>
            <button class="no-color" onmousedown={(e) => e.preventDefault()} onclick={() => pickColor(null)}>Remove color</button>
            <button class="no-color" onmousedown={(e) => e.preventDefault()} onclick={editColors}>Edit this vault's colors</button>
          </div>
        {/if}
      </div>
      <button class="link-button" title="Link to a file (Ctrl+L)" onclick={() => attempt(() => addPathLink(false))}>Link file</button>
      <button class="link-button" title="Link to a folder (Ctrl+Shift+L)" onclick={() => attempt(() => addPathLink(true))}>Link folder</button>
      <span class="status" class:failed={saveStatus === 'failed'}>
        {saveStatus === 'saved' ? 'Saved' : saveStatus === 'failed' ? "Couldn't save" : 'Saving...'}
      </span>
    </div>
    {#if noteDay}
      <!-- Its name is its day, so it isn't for typing over. -->
      <div class="title day-title">
        <h1>{longDay(noteDay)}</h1>
        {#if noteDay === $today}<span class="today">Today</span>{/if}
        <button class="nav" disabled={!dayBefore} title={dayBefore ? `Earlier note: ${nearDay(dayBefore, $today)}` : 'No earlier daily note'} aria-label="Earlier daily note" onclick={() => goToDay(dayBefore)}>‹</button>
        <button class="nav" disabled={!dayAfter} title={dayAfter ? `Later note: ${nearDay(dayAfter, $today)}` : 'No later daily note'} aria-label="Later daily note" onclick={() => goToDay(dayAfter)}>›</button>
      </div>
    {:else}
      <input
        class="title"
        aria-label="Note name"
        spellcheck="false"
        bind:value={titleDraft}
        onblur={commitTitle}
        onkeydown={(e) => { if (e.key === 'Enter') e.currentTarget.blur(); if (e.key === 'Escape') { titleDraft = openName; e.currentTarget.blur(); } }}
      />
    {/if}
  {/if}

  {#if notePath && $notePresence[notePath]?.length}
    <div class="presence" title="Their edits come in a moment after they make them, and yours go to them. Changes to different lines are combined; the same lines changed by both at once are kept in a conflict copy beside the note.">
      <span class="presence-dot" aria-hidden="true"></span>{presenceText($notePresence[notePath])}
    </div>
  {/if}

  <div class="editor-area" style:display={notePath ? 'block' : 'none'}>
    <NoteEditor
      bind:this={noteEditor}
      path={notePath}
      {focused}
      {openPaths}
      openLink={(target, toTheSide) => { focusPane(pane.id); onlink(target, notePath ?? '', toTheSide); }}
      openUrl={(url) => onurl(url)}
      openTag={(tag) => ontag(tag)}
      {onerror}
      onstatus={(status, error) => {
        saveStatus = status;
        if (error) onerror(`Couldn't save: ${error}`);
      }}
    />
  </div>

  {#if isGraph}
    <GraphView onopen={(path, toTheSide) => attempt(() => openNote(path, null, toTheSide || split ? 'side' : 'tab'))} />
  {:else if !notePath}
    <div class="no-note">
      <p>Pick a note on the left, or make a new one.</p>
      <p class="tips">Link notes by typing <code>[[</code>, and Ctrl+click a link to follow it.</p>
    </div>
  {/if}
</div>

<style>
  .presence { display: flex; align-items: center; gap: 6px; margin: 0 0 6px; padding: 0 2px; font-size: 12px; color: var(--text-muted); }
  .presence-dot { width: 7px; height: 7px; border-radius: 50%; background: #3fb950; flex: none; }
  .pane { flex: 1; min-width: 0; min-height: 0; height: 100%; display: flex; flex-direction: column; }
  button { color: var(--text-main); cursor: pointer; font-size: 12px; }
  .strip {
    flex: none;
    display: flex;
    align-items: stretch;
    height: 32px;
    background: var(--bg-panel);
    border-bottom: 1px solid var(--border);
    user-select: none;
  }
  .tabs { flex: 1; min-width: 0; display: flex; overflow-x: auto; scrollbar-width: none; }
  .tab {
    position: relative;
    flex: 0 1 170px;
    min-width: 90px;
    display: flex;
    align-items: center;
    gap: 5px;
    padding: 0 4px 0 10px;
    border-right: 1px solid var(--border);
    color: var(--text-muted);
    font-size: 12px;
    cursor: pointer;
  }
  .tab:hover { background: var(--hover-bg); }
  .tab.on { background: var(--bg-main, transparent); color: var(--text-main); }
  /* The line across the top marks where typing goes when there are two panes. */
  .pane.focused .tab.on { box-shadow: inset 0 2px 0 var(--border-focus); }
  .tab.drop-before::before, .drop-end {
    content: '';
    position: absolute;
    left: -1px;
    top: 4px;
    bottom: 4px;
    width: 2px;
    background: var(--border-focus);
  }
  .drop-end { position: relative; left: 0; top: 0; bottom: 0; margin: 4px 0; flex: none; }
  .tab-name { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .tab-close {
    flex: none;
    width: 18px;
    height: 18px;
    padding: 0;
    background: none;
    border: none;
    border-radius: 3px;
    color: var(--text-muted);
    font-size: 14px;
    line-height: 1;
    opacity: 0;
  }
  .tab:hover .tab-close, .tab.on .tab-close, .tab-close:focus-visible { opacity: 1; }
  .tab-close:hover { background: var(--hover-bg); color: var(--text-main); }
  .graph-icon { flex: none; width: 14px; height: 14px; fill: none; stroke: var(--border-focus); stroke-width: 1.3; }
  .strip-button {
    flex: none;
    width: 30px;
    padding: 0;
    background: none;
    border: none;
    border-left: 1px solid var(--border);
    color: var(--text-muted);
    display: flex;
    align-items: center;
    justify-content: center;
  }
  .strip-button:hover { background: var(--hover-bg); color: var(--text-main); }
  .strip-button.on { color: var(--border-focus); }
  .strip-button svg { width: 14px; height: 14px; fill: none; stroke: currentColor; stroke-width: 1.2; }
  .note-head {
    flex: none;
    display: flex;
    align-items: center;
    gap: 4px;
    padding: 6px 10px;
    color: var(--text-muted);
    font-size: 12px;
    user-select: none;
  }
  .nav { background: none; border: none; font-size: 14px; padding: 0 6px; }
  .nav:disabled { opacity: 0.3; cursor: default; }
  .link-button {
    flex: none;
    padding: 2px 8px;
    background: none;
    border: 1px solid var(--border);
    border-radius: 4px;
    color: var(--text-muted);
    font-size: 11px;
  }
  .link-button:hover { color: var(--text-main); border-color: var(--border-focus); }
  .color-holder { position: relative; flex: none; }
  .colors {
    position: absolute;
    top: calc(100% + 4px);
    right: 0;
    z-index: 20;
    width: 176px;
    padding: 8px;
    background: var(--bg-panel);
    border: 1px solid var(--border);
    border-radius: 6px;
    box-shadow: 0 6px 18px rgba(0, 0, 0, 0.35);
  }
  .swatches { display: grid; grid-template-columns: repeat(5, 1fr); gap: 6px; }
  .swatches.own { margin-top: 8px; padding-top: 8px; border-top: 1px solid var(--border); }
  .swatch { aspect-ratio: 1; padding: 0; border: 1px solid transparent; border-radius: 50%; }
  .swatch:hover { border-color: var(--text-main); }
  .hex { display: flex; align-items: center; gap: 6px; margin-top: 8px; }
  .hex-preview { flex: none; width: 14px; height: 14px; border: 1px solid var(--border); border-radius: 50%; }
  .hex input {
    flex: 1;
    min-width: 0;
    padding: 2px 6px;
    background: var(--bg-input);
    border: 1px solid var(--border);
    border-radius: 4px;
    color: var(--text-main);
    font-size: 12px;
    outline: none;
  }
  .hex input:focus { border-color: var(--border-focus); }
  .hex input.bad { border-color: #f87171; }
  .hex .link-button:disabled { opacity: 0.4; cursor: default; }
  .no-color {
    width: 100%;
    margin-top: 8px;
    padding: 3px;
    background: none;
    border: 1px solid var(--border);
    border-radius: 4px;
    color: var(--text-muted);
    font-size: 11px;
  }
  .no-color:hover { color: var(--text-main); border-color: var(--border-focus); }
  .crumbs { flex: 1; min-width: 0; margin-left: 6px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .status { flex: none; }
  .status.failed { color: #f87171; }
  .title {
    flex: none;
    align-self: center;
    box-sizing: border-box;
    width: min(760px, 100%);
    padding: 4px 26px 4px 30px;
    background: transparent;
    border: none;
    outline: none;
    color: var(--text-main);
    font-size: 26px;
    font-weight: 700;
    font-family: inherit;
  }
  .day-title { display: flex; align-items: center; gap: 8px; user-select: none; }
  .day-title h1 { margin: 0 4px 0 0; min-width: 0; font: inherit; }
  .day-title .nav { flex: none; padding: 0 8px; border-radius: 4px; font-size: 22px; line-height: 28px; color: var(--text-muted); }
  .day-title .nav:hover:not(:disabled) { background: var(--hover-bg); color: var(--text-main); }
  .today {
    flex: none;
    margin-right: auto;
    padding: 2px 9px;
    border-radius: 10px;
    background: color-mix(in srgb, var(--border-focus) 14%, transparent);
    color: var(--border-focus);
    font-size: 12px;
    font-weight: 600;
  }
  .day-title h1:not(:has(+ .today)) { margin-right: auto; }
  .editor-area { flex: 1; min-height: 0; }
  .no-note {
    flex: 1;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    color: var(--text-muted);
    font-size: 14px;
    text-align: center;
    padding: 0 16px;
    user-select: none;
  }
  .no-note p { margin: 4px; }
  .tips { font-size: 12px; }
</style>
