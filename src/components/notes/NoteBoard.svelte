<script lang="ts">
  import { onMount } from 'svelte';
  import { listen } from '@tauri-apps/api/event';
  import { getCurrentWebviewWindow } from '@tauri-apps/api/webviewWindow';
  import NewNoteModal from './NewNoteModal.svelte';
  import StickyNote from './StickyNote.svelte';
  import { settings } from '$lib/stores/settingsStore';
  import { sendCommandToTerminal } from '$lib/stores/terminalStore';
  import { currentView } from '$lib/stores/viewStore';
  import {
    NOTE_COLORS,
    NOTE_SIZES,
    createStickyNote,
    popOutStickyNote,
    previewStickyNote,
    returnStickyNote,
    showFloatingStickyNotes,
    stickyNotes,
    updateStickyNote,
    watchStickyNotes,
    type StickyNote as Note,
    type StickyNoteDrop,
    type StickyNoteSize,
  } from '$lib/stores/stickyNoteStore';

  /** Keeps tilted notes at the far edge from causing scrollbars. */
  const EDGE_MARGIN = 8;

  let { active = true }: { active?: boolean } = $props();

  let board = $state<HTMLElement>();
  let onBoard = $derived($stickyNotes.filter((n) => !n.popped_out));
  let floatingCount = $derived($stickyNotes.length - onBoard.length);
  let creating = $state(false);
  /** Where a double-click asked for the new note: the middle of the top edge, on the board. */
  let requestedSpot: { x: number; y: number } | null = null;

  function nextZ() {
    return Math.max(0, ...$stickyNotes.map((n) => n.z)) + 1;
  }

  function clampToBoard(note: Pick<Note, 'width' | 'height'>, x: number, y: number) {
    if (!board) return { x, y };
    const maxX = board.scrollLeft + board.clientWidth - note.width - EDGE_MARGIN;
    const maxY = board.scrollTop + board.clientHeight - note.height - EDGE_MARGIN;
    return {
      x: Math.max(EDGE_MARGIN, Math.min(x, maxX)),
      y: Math.max(EDGE_MARGIN, Math.min(y, maxY)),
    };
  }

  // ---- Adding notes ------------------------------------------------------------
  let nextColor = $derived(
    $settings.notesDefaultColor === 'rotate'
      ? NOTE_COLORS[$stickyNotes.length % NOTE_COLORS.length]
      : $settings.notesDefaultColor,
  );

  function openNewNote(spot: { x: number; y: number } | null) {
    requestedSpot = spot;
    creating = true;
  }

  async function addNote({ text, color, size }: { text: string; color: string; size: StickyNoteSize }) {
    creating = false;
    if (!board) return;
    const { width, height } = NOTE_SIZES[size];
    // Around the middle of what's in view unless asked for, a little apart so notes don't stack exactly.
    const x = requestedSpot
      ? requestedSpot.x - width / 2
      : board.scrollLeft + (board.clientWidth - width) / 2 + (Math.random() - 0.5) * 120;
    const y = requestedSpot ? requestedSpot.y : board.scrollTop + (board.clientHeight - height) / 2 + (Math.random() - 0.5) * 120;
    const spot = clampToBoard({ width, height }, x, y);
    try {
      await createStickyNote(text, spot.x, spot.y, color, size);
    } catch (e) {
      console.error('Could not create note:', e);
    }
  }

  function onBoardDoubleClick(e: MouseEvent) {
    if (e.target !== board || !board) return;
    const rect = board.getBoundingClientRect();
    openNewNote({ x: e.clientX - rect.left + board.scrollLeft, y: e.clientY - rect.top + board.scrollTop - 15 });
  }

  // ---- Dragging on the board, and off it ---------------------------------------
  let draggingId = $state<string | null>(null);
  /** Where on the note it is held, measured from its top-left corner. */
  let grab = { x: 0, y: 0 };

  function isOutsideBoard(e: PointerEvent) {
    if (!board) return false;
    const rect = board.getBoundingClientRect();
    return e.clientX < rect.left || e.clientX >= rect.right || e.clientY < rect.top || e.clientY >= rect.bottom;
  }

  function beginDrag(note: Note, start: PointerEvent) {
    if (!board) return;
    const rect = board.getBoundingClientRect();
    draggingId = note.id;
    grab = {
      x: start.clientX - rect.left + board.scrollLeft - note.x,
      y: start.clientY - rect.top + board.scrollTop - note.y,
    };
    previewStickyNote(note.id, { z: nextZ() });
  }

  function moveDrag(note: Note, e: PointerEvent) {
    if (draggingId !== note.id || !board) return;

    if (isOutsideBoard(e)) {
      // Past the edge of the board: from here the note is its own window, which
      // keeps following the mouse. Letting go over the board puts it back.
      draggingId = null;
      popOutStickyNote(note.id, grab).catch((err) => console.error('Could not take note off the board:', err));
      return;
    }

    const rect = board.getBoundingClientRect();
    const spot = clampToBoard(
      note,
      e.clientX - rect.left + board.scrollLeft - grab.x,
      e.clientY - rect.top + board.scrollTop - grab.y,
    );
    previewStickyNote(note.id, spot);
  }

  function endDrag(note: Note) {
    if (draggingId !== note.id) return;
    draggingId = null;
    updateStickyNote(note.id, { x: note.x, y: note.y, z: note.z }).catch((e) =>
      console.error('Could not save note position:', e),
    );
  }

  function changeSize(note: Note, size: StickyNoteSize) {
    // A note growing near the edge of the board moves in to stay on it.
    const spot = clampToBoard(NOTE_SIZES[size], note.x, note.y);
    updateStickyNote(note.id, { size, ...spot }).catch((e) => console.error('Could not change note size:', e));
  }

  // ---- A floating note let go over this window ---------------------------------
  function onDropped({ id, x, y, grab_x, grab_y }: StickyNoteDrop) {
    if (!active || !board) return;
    const rect = board.getBoundingClientRect();
    if (x < rect.left || x >= rect.right || y < rect.top || y >= rect.bottom) return;

    const note = $stickyNotes.find((n) => n.id === id);
    if (!note) return;
    const spot = clampToBoard(note, x - rect.left + board.scrollLeft - grab_x, y - rect.top + board.scrollTop - grab_y);
    returnStickyNote(id, spot).catch((e) => console.error('Could not put note back:', e));
  }

  // ---- A command sent from a note, here or in a floating window ----------------
  function onCommand(command: string) {
    $currentView = 'terminal';
    const win = getCurrentWebviewWindow();
    Promise.all([win.show(), win.unminimize(), win.setFocus()]).catch((e) => console.error('Could not show the terminal:', e));
    sendCommandToTerminal(command, $settings.notesPressEnter);
  }

  onMount(() => {
    const stopWatching = watchStickyNotes();
    const listening = [
      listen<StickyNoteDrop>('sticky-notes://dropped', (e) => onDropped(e.payload)),
      listen<string>('sticky-notes://send-to-terminal', (e) => onCommand(e.payload)),
    ];
    return () => {
      stopWatching();
      listening.forEach((stop) => stop.then((unlisten) => unlisten()));
    };
  });
</script>

<div class="board-view">
  <div class="toolbar">
    <button class="add" onclick={() => openNewNote(null)}>+ New note</button>
    <span class="hint">Drag a note past the edge of the board to take it anywhere on your screen.</span>
    {#if floatingCount > 0}
      <button class="floating" onclick={() => showFloatingStickyNotes().catch((e) => console.error(e))}>
        Show {floatingCount} floating {floatingCount === 1 ? 'note' : 'notes'}
      </button>
    {/if}
  </div>

  <div class="frame">
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div class="board" bind:this={board} ondblclick={onBoardDoubleClick}>
      {#each onBoard as note (note.id)}
        <div
          class="slot"
          class:dragging={draggingId === note.id}
          style:left="{note.x}px"
          style:top="{note.y}px"
          style:width="{note.width}px"
          style:height="{note.height}px"
          style:z-index={note.z}
          style:--tilt="{$settings.notesTilt ? note.rotation : 0}deg"
        >
          <StickyNote
            {note}
            ondragbegin={(start) => beginDrag(note, start)}
            ondragmove={(e) => moveDrag(note, e)}
            ondragend={() => endDrag(note)}
            onsize={(size) => changeSize(note, size)}
          />
        </div>
      {:else}
        <p class="empty">No notes yet.<br />Double-click anywhere to add a note.</p>
      {/each}
    </div>
  </div>
</div>

<NewNoteModal open={creating} defaultColor={nextColor} onclose={() => (creating = false)} onadd={addNote} />

<style>
  /* Nothing on this page is text to copy; dragging notes shouldn't highlight it. */
  .board-view {
    user-select: none;
    display: flex;
    flex-direction: column;
    width: 100%;
    height: 100%;
    background: var(--bg-main);
  }

  .toolbar {
    display: flex;
    flex: 0 0 auto;
    align-items: center;
    gap: 12px;
    padding: 8px 12px;
    border-bottom: 1px solid var(--border);
    background: var(--bg-panel);
    font-family: var(--font-global);
    font-size: 13px;
  }

  .toolbar button {
    padding: 5px 12px;
    border: 1px solid var(--border);
    border-radius: 4px;
    background: var(--bg-input);
    color: var(--text-main);
    font: inherit;
    white-space: nowrap;
    cursor: pointer;
  }

  .toolbar button:hover {
    border-color: var(--border-focus);
  }

  .toolbar .floating {
    margin-left: auto;
  }

  .hint {
    overflow: hidden;
    color: var(--text-muted);
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  /* The gap around the grid lets a note be pulled past its edge even when maximized. */
  .frame {
    display: flex;
    flex: 1;
    min-height: 0;
    padding: 8px;
    background: var(--bg-panel);
  }

  .board {
    position: relative;
    /* Keeps the stacking order of notes, which keeps climbing, from reaching the app around it. */
    isolation: isolate;
    flex: 1;
    min-width: 0;
    overflow: auto;
    border-radius: 4px;
    background-color: #4a4b50;
    background-image:
      linear-gradient(rgba(255, 255, 255, 0.11) 1px, transparent 1px),
      linear-gradient(90deg, rgba(255, 255, 255, 0.11) 1px, transparent 1px),
      linear-gradient(rgba(255, 255, 255, 0.05) 1px, transparent 1px),
      linear-gradient(90deg, rgba(255, 255, 255, 0.05) 1px, transparent 1px);
    background-size:
      120px 120px,
      120px 120px,
      24px 24px,
      24px 24px;
    background-attachment: local;
    scrollbar-color: rgba(255, 255, 255, 0.3) transparent;
  }

  .slot {
    position: absolute;
    transform: rotate(var(--tilt));
    transition: transform 0.12s ease-out;
  }

  /* Picked up: straightens out and lifts off the board. */
  .slot.dragging {
    transform: rotate(0deg) scale(1.03);
    filter: drop-shadow(4px 10px 10px rgba(0, 0, 0, 0.35));
  }

  .empty {
    position: absolute;
    top: 50%;
    left: 50%;
    margin: 0;
    transform: translate(-50%, -50%);
    color: rgba(255, 255, 255, 0.6);
    font-family: var(--font-global);
    font-size: 15px;
    text-align: center;
    pointer-events: none;
  }
</style>
