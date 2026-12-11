<script lang="ts">
  import { onMount } from 'svelte';
  import { LogicalSize } from '@tauri-apps/api/dpi';
  import { getCurrentWebviewWindow } from '@tauri-apps/api/webviewWindow';
  import StickyNote from '../../components/notes/StickyNote.svelte';
  import {
    addToFloatingStack,
    createStickyNote,
    startStickyNoteDrag,
    stickyNoteToEdit,
    stackNotesAgain,
    stickyNotes,
    takeOutOfFloatingStack,
    updateStickyNote,
    watchStickyNotes,
  } from '$lib/stores/stickyNoteStore';

  // One sticky note taken off the board, in a window of its own, or a whole stack of
  // them, showing its top note. Rust names each window after a note: "sticky-note-<id>".
  const win = getCurrentWebviewWindow();
  const id = win.label.replace('sticky-note-', '');

  let own = $derived($stickyNotes.find((n) => n.id === id));
  /**
   * The notes floating together in this window, in the order they were stacked. A note
   * taken out of a stack floats on its own, still tied to it.
   */
  let stack = $derived(
    own?.stack && !own.spread
      ? $stickyNotes
          .filter((n) => n.popped_out && !n.spread && n.stack === own!.stack)
          .sort((a, b) => a.stack_pos - b.stack_pos || a.z - b.z)
      : own
        ? [own]
        : [],
  );
  /** How many notes are in the stack this one was taken out of, wherever they are. */
  let setAsideFrom = $derived(own?.stack && own.spread ? $stickyNotes.filter((n) => n.stack === own!.stack).length : 0);
  let note = $derived(stack.reduce<(typeof stack)[number] | undefined>((top, n) => (!top || n.z > top.z ? n : top), undefined));
  let at = $derived(note ? stack.indexOf(note) + 1 : 0);

  onMount(watchStickyNotes);

  // The window is the size of the note showing, which can differ from note to note in a stack.
  $effect(() => {
    if (note) win.setSize(new LogicalSize(note.width, note.height)).catch(() => {});
  });

  const nextZ = () => Math.max(0, ...$stickyNotes.map((n) => n.z)) + 1;
  const report = (what: string) => (e: unknown) => console.error(`Could not ${what}:`, e);

  function flip(step: 1 | -1) {
    if (!note) return;
    const next = stack[(stack.indexOf(note) + step + stack.length) % stack.length];
    updateStickyNote(next.id, { z: nextZ() }).catch(report('flip the stack'));
  }

  /** A new note on top of this one, in the same stack, started with what didn't fit. */
  async function continueNote(text: string) {
    if (!note) return;
    try {
      let key = note.stack;
      if (!key) {
        key = crypto.randomUUID();
        await updateStickyNote(note.id, { stack: key, stack_pos: 0 });
      }
      const nextPos = Math.max(0, ...stack.map((n) => n.stack_pos)) + 1;
      const added = await createStickyNote(text, note.x, note.y, note.color, note.size);
      await addToFloatingStack(added.id, key, nextPos);
      $stickyNoteToEdit = added.id;
    } catch (e) {
      report('create note')(e);
    }
  }
</script>

{#if note}
  <div class="window">
    <!-- Keyed by note, so each note in a stack gets its own editor when it comes to the top. -->
    {#each [note] as top (top.id)}
      <StickyNote
        note={top}
        floating
        oncontinue={continueNote}
        onsize={(size) => updateStickyNote(top.id, { size }).catch(report('change note size'))}
        ondragbegin={(start) => startStickyNoteDrag(id, start.clientX, start.clientY).catch(report('move note'))}
      />
    {/each}
    {#if stack.length > 1}
      <div class="stack-bar">
        <button onclick={() => flip(-1)} title="Previous note in the stack" aria-label="Previous note in the stack">‹</button>
        <span class="stack-count" title="{stack.length} notes in this stack">{at} / {stack.length}</span>
        <button onclick={() => flip(1)} title="Next note in the stack" aria-label="Next note in the stack">›</button>
        <span class="stack-gap"></span>
        <button onclick={() => takeOutOfFloatingStack(note!.id).catch(report('take the note out'))} title="Take this note out of the stack, as a floating note of its own">Take out</button>
      </div>
    {:else if setAsideFrom > 1}
      <div class="stack-bar">
        <button onclick={() => stackNotesAgain(id).catch(report('stack the notes again'))} title="Put the {setAsideFrom} notes of this stack back together here">
          Stack again ({setAsideFrom})
        </button>
      </div>
    {/if}
  </div>
{/if}

<style>
  :global(html),
  :global(body) {
    margin: 0;
    padding: 0;
    overflow: hidden;
  }

  .window {
    position: relative;
    width: 100vw;
    height: 100vh;
  }

  /* The window is only as big as the note, so the stack's controls sit inside it, showing on hover. */
  .stack-bar {
    position: absolute;
    left: 50%;
    bottom: 6px;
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
    transform: translateX(-50%);
    opacity: 0;
    transition: opacity 0.12s;
  }

  .window:hover .stack-bar,
  .stack-bar:focus-within {
    opacity: 1;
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
</style>
