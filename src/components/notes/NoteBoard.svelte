<script lang="ts">
  import { onMount, tick } from 'svelte';
  import { listen } from '@tauri-apps/api/event';
  import { getCurrentWebviewWindow } from '@tauri-apps/api/webviewWindow';
  import NewNoteModal from './NewNoteModal.svelte';
  import StickyNote from './StickyNote.svelte';
  import { registerToolCommands } from '$lib/stores/commandStore';
  import { settings } from '$lib/stores/settingsStore';
  import { runCodeInTerminal } from '$lib/stores/terminalStore';
  import { currentView } from '$lib/stores/viewStore';
  import {
    NOTE_COLORS,
    NOTE_SIZES,
    createStickyNote,
    newStickyNoteWanted,
    popOutStickyNote,
    previewStickyNote,
    returnStickyNote,
    showFloatingStickyNotes,
    stickyNotes,
    stackNotesAgain,
    stickyNoteToEdit,
    stickyNoteToShow,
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

  /**
   * Notes on the board, with stacked ones piled together. The top of a pile is the one
   * raised last; `order` is the order they were stacked in, for "2 / 3". Notes of a
   * stack that's spread out are piles of their own until it's stacked again.
   */
  type Pile = { key: string; top: Note; order: Note[]; behind: Note[] };
  let piles = $derived.by((): Pile[] => {
    const byKey = new Map<string, Note[]>();
    for (const note of onBoard) {
      const key = note.stack && !note.spread ? note.stack : note.id;
      const notes = byKey.get(key);
      if (notes) notes.push(note);
      else byKey.set(key, [note]);
    }
    return [...byKey].map(([key, notes]) => {
      const byZ = [...notes].sort((a, b) => a.z - b.z);
      return {
        key,
        top: byZ[byZ.length - 1],
        order: [...notes].sort((a, b) => a.stack_pos - b.stack_pos || a.z - b.z),
        behind: byZ.slice(0, -1).reverse(),
      };
    });
  });

  /** For each stack, how many notes are in it, on the board, floating, set aside or not. */
  let spreadCounts = $derived.by(() => {
    const counts = new Map<string, number>();
    for (const note of $stickyNotes) if (note.stack) counts.set(note.stack, (counts.get(note.stack) ?? 0) + 1);
    return counts;
  });
  const spreadCount = (note: Note) => (note.stack && note.spread ? spreadCounts.get(note.stack) ?? 0 : 0);
  /** The spread-out stack under the mouse, whose notes light up together. */
  let hoveredStack = $state<string | null>(null);

  /** How far each note under the top of a pile peeks out, and how many show. */
  const PEEK = 5;
  const PEEKING = 3;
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

  $effect(() => {
    if (!$newStickyNoteWanted) return;
    $newStickyNoteWanted = false;
    openNewNote(null);
  });

  $effect(() =>
    registerToolCommands('notes', [
      { id: 'notes:floating', title: 'Bring floating sticky notes to the front', group: 'Sticky Notes', keywords: 'show popped out desktop', run: showFloatingStickyNotes },
    ]),
  );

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

  // ---- Stacks -----------------------------------------------------------------
  const BESIDE_GAP = 20;

  const save = (id: string, patch: Parameters<typeof updateStickyNote>[1]) =>
    updateStickyNote(id, patch).catch((e) => console.error('Could not save note:', e));

  /** A free spot next to a pile for a note of this size: right, left, below, above. */
  function besideSpot(pile: Pile, size: Pick<Note, 'width' | 'height'>) {
    const { x, y } = pile.top;
    const { width, height } = size;
    const others = onBoard.filter((n) => (n.stack ?? n.id) !== pile.key);
    const overlaps = (sx: number, sy: number) =>
      others.some((n) => sx < n.x + n.width && sx + width > n.x && sy < n.y + n.height && sy + height > n.y);
    const inView = (sx: number, sy: number) => {
      const spot = clampToBoard(size, sx, sy);
      return spot.x === sx && spot.y === sy;
    };
    const tries = [
      { x: x + pile.top.width + BESIDE_GAP, y },
      { x: x - width - BESIDE_GAP, y },
      { x, y: y + pile.top.height + BESIDE_GAP },
      { x, y: y - height - BESIDE_GAP },
    ];
    const free = tries.find((t) => inView(t.x, t.y) && !overlaps(t.x, t.y)) ?? tries.find((t) => inView(t.x, t.y)) ?? tries[0];
    return clampToBoard(size, free.x, free.y);
  }

  /**
   * The stack a pile is, making a new one of its top note if it isn't one yet. A note from
   * a spread-out stack starts a new stack, leaving the old one.
   */
  function stackOf(pile: Pile): { key: string; nextPos: number } {
    if (pile.top.stack && !pile.top.spread) {
      return { key: pile.top.stack, nextPos: Math.max(0, ...pile.order.map((n) => n.stack_pos)) + 1 };
    }
    const key = crypto.randomUUID();
    save(pile.top.id, { stack: key, stack_pos: 0, spread: false });
    return { key, nextPos: 1 };
  }

  /** Puts a pile on top of another, keeping its own order and its top note on top. */
  function stackOnto(moving: Pile, target: Pile) {
    const { key, nextPos } = stackOf(target);
    const { x, y } = target.top;
    let z = nextZ();
    moving.order.forEach((note, i) => save(note.id, { stack: key, stack_pos: nextPos + i, spread: false, x, y }));
    for (const note of [...moving.behind].reverse()) save(note.id, { z: z++ });
    save(moving.top.id, { z });
  }

  /** Brings the next or previous note in the stack to the top. */
  function flip(pile: Pile, step: 1 | -1) {
    const at = pile.order.findIndex((n) => n.id === pile.top.id);
    const next = pile.order[(at + step + pile.order.length) % pile.order.length];
    save(next.id, { z: nextZ() });
  }

  /** Sets the top note aside, beside the stack and still tied to it, to stack again later. */
  function takeOut(pile: Pile) {
    const note = pile.top;
    const spot = besideSpot(pile, note);
    save(note.id, { spread: true, ...spot, z: nextZ() });
  }

  /**
   * Lays every note in the stack out in rows, in the order they were stacked. They stay
   * tied together, so Stack again on any of them puts the stack back.
   */
  function spreadOut(pile: Pile) {
    if (!board) return;
    const right = board.scrollLeft + board.clientWidth - EDGE_MARGIN;
    let { x, y } = pile.top;
    let rowHeight = 0;
    for (const note of pile.order) {
      if (x + note.width > right && x !== pile.top.x) {
        x = pile.top.x;
        y += rowHeight + BESIDE_GAP;
        rowHeight = 0;
      }
      save(note.id, { spread: true, ...clampToBoard(note, x, y) });
      x += note.width + BESIDE_GAP;
      rowHeight = Math.max(rowHeight, note.height);
    }
  }

  /** Puts the note's whole stack back together where it is, with it on top. */
  function stackAgain(note: Note) {
    hoveredStack = null;
    stackNotesAgain(note.id).catch((e) => console.error('Could not stack the notes again:', e));
  }

  // ---- Carrying on from a full note -------------------------------------------

  /** A new note on top of a full one, same color and size, started with what didn't fit. */
  async function continueNote(pile: Pile, text: string) {
    const note = pile.top;
    const { key, nextPos } = stackOf(pile);
    try {
      const added = await createStickyNote(text, note.x, note.y, note.color, note.size);
      await updateStickyNote(added.id, { stack: key, stack_pos: nextPos });
      $stickyNoteToEdit = added.id;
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

  /** The pile being dragged, and the one it would be stacked on if let go now. */
  let draggingPile: Pile | null = null;
  let dropKey = $state<string | null>(null);

  function pileUnder(e: PointerEvent): Pile | null {
    if (!board || !draggingPile) return null;
    const rect = board.getBoundingClientRect();
    const x = e.clientX - rect.left + board.scrollLeft;
    const y = e.clientY - rect.top + board.scrollTop;
    // The highest one under the mouse, other than the one being dragged.
    let best: Pile | null = null;
    for (const pile of piles) {
      const { top } = pile;
      if (pile.key === draggingPile.key || x < top.x || x >= top.x + top.width || y < top.y || y >= top.y + top.height) continue;
      if (!best || top.z > best.top.z) best = pile;
    }
    return best;
  }

  function beginDrag(pile: Pile, start: PointerEvent) {
    if (!board) return;
    const note = pile.top;
    const rect = board.getBoundingClientRect();
    draggingPile = pile;
    draggingId = note.id;
    grab = {
      x: start.clientX - rect.left + board.scrollLeft - note.x,
      y: start.clientY - rect.top + board.scrollTop - note.y,
    };
    previewStickyNote(note.id, { z: nextZ() });
  }

  function moveDrag(note: Note, e: PointerEvent) {
    if (draggingId !== note.id || !board || !draggingPile) return;
    const pile = draggingPile;

    if (isOutsideBoard(e)) {
      // Past the edge of the board: from here the note is its own window, which
      // keeps following the mouse. Letting go over the board puts it back. A stack
      // goes with it, as one window showing its top note.
      draggingId = null;
      draggingPile = null;
      dropKey = null;
      popOutStickyNote(note.id, grab).catch((err) => console.error('Could not take note off the board:', err));
      return;
    }

    const rect = board.getBoundingClientRect();
    const spot = clampToBoard(
      note,
      e.clientX - rect.left + board.scrollLeft - grab.x,
      e.clientY - rect.top + board.scrollTop - grab.y,
    );
    for (const member of pile.order) previewStickyNote(member.id, spot);
    dropKey = pileUnder(e)?.key ?? null;
  }

  function endDrag(note: Note, e: PointerEvent) {
    if (draggingId !== note.id || !draggingPile) return;
    const pile = draggingPile;
    const target = pileUnder(e);
    draggingId = null;
    draggingPile = null;
    dropKey = null;
    // Let go on another note: they stack.
    if (target) {
      stackOnto(piles.find((p) => p.key === pile.key) ?? pile, target);
      return;
    }
    for (const member of pile.order) {
      const now = $stickyNotes.find((n) => n.id === member.id) ?? member;
      save(member.id, member.id === note.id ? { x: now.x, y: now.y, z: now.z } : { x: now.x, y: now.y });
    }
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
  function onCommand({ command, language }: { command: string; language: string }) {
    $currentView = 'terminal';
    const win = getCurrentWebviewWindow();
    Promise.all([win.show(), win.unminimize(), win.setFocus()]).catch((e) => console.error('Could not show the terminal:', e));
    runCodeInTerminal(command, $settings.notesPressEnter, language).catch((e) => console.error('Could not run the code:', e));
  }

  // ---- A note something else asked to see, like a link in the Vault ------------
  const SHOWN_FOR_MS = 1600;
  let shownId = $state<string | null>(null);
  let shownTimer: ReturnType<typeof setTimeout> | undefined;

  $effect(() => {
    const id = $stickyNoteToShow;
    if (!id) return;
    $stickyNoteToShow = null;
    updateStickyNote(id, { z: nextZ() }).catch((e) => console.error('Could not raise note:', e));
    shownId = id;
    clearTimeout(shownTimer);
    shownTimer = setTimeout(() => (shownId = null), SHOWN_FOR_MS);
    // The board has only just come on screen, so it can't scroll until it has been drawn.
    tick().then(() => {
      board?.querySelector(`[data-note="${CSS.escape(id)}"]`)?.scrollIntoView({ block: 'nearest', inline: 'nearest' });
    });
  });

  onMount(() => {
    const stopWatching = watchStickyNotes();
    const listening = [
      listen<StickyNoteDrop>('sticky-notes://dropped', (e) => onDropped(e.payload)),
      listen<{ command: string; language: string }>('sticky-notes://send-to-terminal', (e) => onCommand(e.payload)),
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
    <span class="hint">Drop a note on another to stack them. Drag one past the edge of the board to take it anywhere on your screen.</span>
    {#if floatingCount > 0}
      <button class="floating" onclick={() => showFloatingStickyNotes().catch((e) => console.error(e))}>
        Show {floatingCount} floating {floatingCount === 1 ? 'note' : 'notes'}
      </button>
    {/if}
  </div>

  <div class="frame">
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div class="board" bind:this={board} ondblclick={onBoardDoubleClick}>
      {#each piles as pile (pile.key)}
        {@const note = pile.top}
        {@const count = pile.order.length}
        <div
          class="slot"
          class:dragging={draggingId === note.id}
          class:shown={shownId === note.id}
          class:drop-target={dropKey === pile.key}
          class:stack-mate={hoveredStack !== null && note.spread && note.stack === hoveredStack}
          data-note={note.id}
          style:left="{note.x}px"
          style:top="{note.y}px"
          style:width="{note.width}px"
          style:height="{note.height}px"
          style:z-index={note.z}
          style:--tilt="{$settings.notesTilt ? note.rotation : 0}deg"
        >
          {#each pile.behind.slice(0, PEEKING) as under, i (under.id)}
            <div
              class="note-paper under"
              style:background-color={under.color}
              style:width="{under.width}px"
              style:height="{under.height}px"
              style:--peek="{(i + 1) * PEEK}px"
              style:--turn="{$settings.notesTilt ? under.rotation - note.rotation : (i % 2 ? -1.2 : 1.2)}deg"
              style:z-index={-1 - i}
            ></div>
          {/each}
          <!-- Keyed by note, so each note in a stack gets its own editor when it comes to the top. -->
          {#each [note] as top (top.id)}
            <StickyNote
              note={top}
              ondragbegin={(start) => beginDrag(pile, start)}
              ondragmove={(e) => moveDrag(top, e)}
              ondragend={(e) => endDrag(top, e)}
              onsize={(size) => changeSize(top, size)}
              oncontinue={(text) => continueNote(pile, text)}
            />
          {/each}
          {#if count > 1}
            {@const at = pile.order.findIndex((n) => n.id === note.id) + 1}
            <div class="stack-bar" style:--below="{Math.min(count - 1, PEEKING) * PEEK + 6}px">
              <button onclick={() => flip(pile, -1)} title="Previous note in the stack" aria-label="Previous note in the stack">‹</button>
              <span class="stack-count" title="{count} notes in this stack">{at} / {count}</span>
              <button onclick={() => flip(pile, 1)} title="Next note in the stack" aria-label="Next note in the stack">›</button>
              <span class="stack-gap"></span>
              <button onclick={() => takeOut(pile)} title="Take this note out of the stack">Take out</button>
              <button onclick={() => spreadOut(pile)} title="Lay all the notes in the stack out side by side">Spread out</button>
            </div>
          {:else if spreadCount(note) > 1}
            <!-- svelte-ignore a11y_no_static_element_interactions -->
            <div
              class="stack-bar spread-bar"
              style:--below="6px"
              onmouseenter={() => (hoveredStack = note.stack)}
              onmouseleave={() => (hoveredStack = null)}
            >
              <button onclick={() => stackAgain(note)} title="Put the {spreadCount(note)} notes of this stack back together here">
                Stack again ({spreadCount(note)})
              </button>
            </div>
          {/if}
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
  .slot.shown {
    animation: note-shown 0.8s ease-in-out 2;
  }

  @keyframes note-shown {
    50% {
      filter: drop-shadow(0 0 12px var(--border-focus));
    }
  }

  .slot.dragging {
    transform: rotate(0deg) scale(1.03);
    filter: drop-shadow(4px 10px 10px rgba(0, 0, 0, 0.35));
  }

  /* Let go here and the dragged note goes on this one's stack. */
  .slot.drop-target {
    filter: drop-shadow(0 0 10px var(--border-focus));
  }

  /* The notes under the top of a stack, peeking out below and to the right. */
  .under {
    position: absolute;
    top: 0;
    left: 0;
    transform: translate(var(--peek), var(--peek)) rotate(var(--turn));
    pointer-events: none;
  }

  .stack-bar {
    position: absolute;
    top: calc(100% + var(--below));
    left: 50%;
    display: flex;
    align-items: center;
    gap: 2px;
    padding: 2px;
    border-radius: 6px;
    background: rgba(20, 20, 24, 0.82);
    color: #fff;
    font-family: var(--font-global);
    font-size: 11px;
    white-space: nowrap;
    transform: translateX(-50%) rotate(calc(-1 * var(--tilt)));
    opacity: 0.55;
    transition: opacity 0.12s;
  }

  .slot:hover .stack-bar,
  .stack-bar:focus-within {
    opacity: 1;
  }

  .slot.dragging .stack-bar {
    display: none;
  }

  /* The other notes of a spread-out stack, while its Stack again button is pointed at. */
  .slot.stack-mate {
    filter: drop-shadow(0 0 8px var(--border-focus));
  }

  .stack-bar button {
    padding: 2px 7px;
    border: none;
    border-radius: 4px;
    background: transparent;
    color: inherit;
    font: inherit;
    cursor: pointer;
  }

  .stack-bar button:hover {
    background: rgba(255, 255, 255, 0.16);
  }

  .stack-count {
    min-width: 34px;
    text-align: center;
    font-variant-numeric: tabular-nums;
  }

  .stack-gap {
    width: 1px;
    height: 14px;
    margin: 0 3px;
    background: rgba(255, 255, 255, 0.25);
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
