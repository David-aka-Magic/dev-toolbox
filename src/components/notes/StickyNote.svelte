<script lang="ts">
  import { onDestroy, tick, untrack } from 'svelte';
  import { confirmAction } from '$lib/utils/confirmDialog';
  import { fitsDimensions, overflows, trimToFit } from '$lib/utils/noteFit';
  import { parseNote } from '$lib/utils/noteMarkup';
  import { settings } from '$lib/stores/settingsStore';
  import {
    NOTE_COLORS,
    NOTE_SIZES,
    deleteStickyNote,
    popOutStickyNote,
    returnStickyNote,
    sendNoteCommand,
    updateStickyNote,
    type StickyNote,
    type StickyNoteSize,
  } from '$lib/stores/stickyNoteStore';
  import './notePaper.css';
  import 'highlight.js/styles/vs2015.css';

  /** How far the mouse has to move before a press counts as a drag and not a click. */
  const DRAG_THRESHOLD = 4;
  const SAVE_DELAY = 400;

  let {
    note,
    floating = false,
    ondragbegin,
    ondragmove,
    ondragend,
    onsize,
  }: {
    note: StickyNote;
    /** Shown in its own window rather than on the board. */
    floating?: boolean;
    ondragbegin?: (start: PointerEvent) => void;
    ondragmove?: (e: PointerEvent) => void;
    ondragend?: (e: PointerEvent) => void;
    onsize?: (size: StickyNoteSize) => void;
  } = $props();

  let text = $state(untrack(() => note.text));
  let editing = $state(false);
  let textarea = $state<HTMLTextAreaElement>();
  let rendered = $state<HTMLElement>();

  // While reading, ``` fences show as code; click in and the note is plain text again.
  // The text box stays in place underneath, since it decides how much a note can hold.
  let segments = $derived(editing ? [] : parseNote(text));
  let showsCode = $derived(segments.some((segment) => segment.kind === 'code'));

  // ---- Text --------------------------------------------------------------------
  let saveTimer: ReturnType<typeof setTimeout> | undefined;

  function saveText() {
    clearTimeout(saveTimer);
    if (text !== note.text) {
      updateStickyNote(note.id, { text }).catch((e) => console.error('Could not save note:', e));
    }
  }

  function onInput(e: Event) {
    const el = e.currentTarget as HTMLTextAreaElement;
    trimToFit(el, text);
    text = el.value;
    clearTimeout(saveTimer);
    saveTimer = setTimeout(saveText, SAVE_DELAY);
  }

  // Take in a change from outside, but never while it could overwrite typing.
  $effect(() => {
    const saved = note.text;
    if (!untrack(() => editing)) text = saved;
  });

  // A bigger font can leave a note holding more than it has room for. Its text is
  // kept: the note says there's more, and it can be scrolled and cut down while editing.
  let overfull = $state(false);

  $effect(() => {
    void [text, editing, showsCode, note.size, $settings.notesFontFamily, $settings.notesFontSize];
    tick().then(() => {
      const el = rendered ?? textarea;
      if (el) overfull = overflows(el);
    });
  });

  async function beginEditing() {
    editing = true;
    await tick();
    textarea?.focus();
    textarea?.setSelectionRange(text.length, text.length);
  }

  function stopEditing() {
    saveText();
    editing = false;
  }

  onDestroy(saveText);

  // ---- Pressing and dragging ---------------------------------------------------
  let press: PointerEvent | null = null;
  let dragging = false;

  function onPointerDown(e: PointerEvent) {
    const el = e.currentTarget as HTMLElement;
    if (e.button !== 0) return;
    const target = e.target as HTMLElement;
    if (target.closest('button') || (editing && target === textarea)) return;

    press = e;
    dragging = false;
    el.setPointerCapture(e.pointerId);
    // Keep focus where it is until we know this is a click and not a drag.
    e.preventDefault();
    if (editing) textarea?.blur();
  }

  function onPointerMove(e: PointerEvent) {
    if (!press) return;
    if (e.buttons === 0) {
      press = null; // The release happened somewhere we couldn't see it.
      return;
    }
    if (!dragging) {
      if (Math.hypot(e.clientX - press.clientX, e.clientY - press.clientY) < DRAG_THRESHOLD) return;
      dragging = true;
      ondragbegin?.(press);
    }
    ondragmove?.(e);
  }

  function onPointerUp(e: PointerEvent) {
    if (!press) return;
    press = null;
    if (dragging) ondragend?.(e);
    else beginEditing();
  }

  function onPointerCancel() {
    press = null;
  }

  // ---- Toolbar -----------------------------------------------------------------
  function report(what: string) {
    return (e: unknown) => console.error(`Could not ${what} note:`, e);
  }

  const SIZE_ORDER: StickyNoteSize[] = ['small', 'medium', 'large'];

  /** Step to the next size, passing over any the text wouldn't fit on. */
  function nextSize() {
    const from = SIZE_ORDER.indexOf(note.size);
    for (let step = 1; step < SIZE_ORDER.length; step++) {
      const size = SIZE_ORDER[(from + step) % SIZE_ORDER.length];
      if (!textarea || fitsDimensions(textarea, NOTE_SIZES[size].width, NOTE_SIZES[size].height)) {
        onsize?.(size);
        return;
      }
    }
  }

  function setColor(color: string) {
    updateStickyNote(note.id, { color }).catch(report('recolor'));
  }

  function toggleOnTop() {
    updateStickyNote(note.id, { on_top: !note.on_top }).catch(report('update'));
  }

  function popOut() {
    saveText();
    popOutStickyNote(note.id).catch(report('pop out'));
  }

  function backToBoard() {
    saveText();
    returnStickyNote(note.id).catch(report('return'));
  }

  async function remove() {
    if (text.trim() && !(await confirmAction('Delete this sticky note?', { title: 'Delete note', danger: true }))) return;
    clearTimeout(saveTimer);
    deleteStickyNote(note.id).catch(report('delete'));
  }
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
  class="note note-paper"
  class:floating
  class:editing
  class:overfull
  class:shows-code={showsCode}
  style:background-color={note.color}
  onpointerdown={onPointerDown}
  onpointermove={onPointerMove}
  onpointerup={onPointerUp}
  onpointercancel={onPointerCancel}
>
  <div class="tools note-paper-tools">
    <div class="swatches">
      {#each NOTE_COLORS as color}
        <button
          class="swatch"
          class:current={color === note.color}
          style:background-color={color}
          onclick={() => setColor(color)}
          title="Change color"
          aria-label="Change color to {color}"
        ></button>
      {/each}
    </div>
    <div class="actions">
      <button class="action size" onclick={nextSize} title="Size: {NOTE_SIZES[note.size].label} (click to change)" aria-label="Change size, now {NOTE_SIZES[note.size].label}">
        {NOTE_SIZES[note.size].label[0]}
      </button>
      {#if floating}
        <button class="action" class:on={note.on_top} onclick={toggleOnTop} title={note.on_top ? 'Staying on top (click to turn off)' : 'Stay on top'} aria-label="Stay on top" aria-pressed={note.on_top}>
          <svg viewBox="0 0 24 24"><path d="M9 3h6l-1 7 4 4v2H6v-2l4-4z"></path><line x1="12" y1="16" x2="12" y2="22"></line></svg>
        </button>
        <button class="action" onclick={backToBoard} title="Put back on the board" aria-label="Put back on the board">
          <svg viewBox="0 0 24 24"><polyline points="9 14 4 9 9 4"></polyline><path d="M4 9h11a5 5 0 0 1 0 11h-3"></path></svg>
        </button>
      {:else}
        <button class="action" onclick={popOut} title="Take off the board" aria-label="Take off the board">
          <svg viewBox="0 0 24 24"><path d="M14 4h6v6"></path><line x1="20" y1="4" x2="11" y2="13"></line><path d="M19 14v5a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1V6a1 1 0 0 1 1-1h5"></path></svg>
        </button>
      {/if}
      <button class="action" onclick={remove} title="Delete note" aria-label="Delete note">
        <svg viewBox="0 0 24 24"><line x1="6" y1="6" x2="18" y2="18"></line><line x1="18" y1="6" x2="6" y2="18"></line></svg>
      </button>
    </div>
  </div>

  <textarea
    class="note-paper-text"
    bind:this={textarea}
    value={text}
    oninput={onInput}
    onblur={stopEditing}
    onkeydown={(e) => e.key === 'Escape' && textarea?.blur()}
    placeholder="Click to write..."
    tabindex={editing ? 0 : -1}
    spellcheck="false"
  ></textarea>

  {#if showsCode}
    <div class="note-paper-text rendered" bind:this={rendered}>
      {#each segments as segment}
        {#if segment.kind === 'text'}
          <div class="plain">{segment.text}</div>
        {:else}
          <div class="code" class:command={segment.isCommand}>
            <pre><code class="hljs">{@html segment.html}</code></pre>
            {#if segment.isCommand}
              <button class="send" onclick={() => sendNoteCommand(segment.code).catch(report('send a command from'))} title="Send to terminal" aria-label="Send to terminal">
                <svg viewBox="0 0 24 24"><polygon points="7 4 20 12 7 20"></polygon></svg>
              </button>
            {/if}
          </div>
        {/if}
      {/each}
    </div>
  {/if}

  {#if overfull && !editing}
    <span class="more">more...</span>
  {/if}

</div>

<style>
  .note {
    width: 100%;
    height: 100%;
    cursor: grab;
    user-select: none;
    touch-action: none;
  }

  .note.floating {
    box-shadow: none;
  }

  .note.editing {
    cursor: default;
  }

  .tools {
    display: flex;
    align-items: center;
    justify-content: space-between;
    opacity: 0;
    transition: opacity 0.12s;
  }

  .note:hover .tools,
  .tools:focus-within {
    opacity: 1;
  }

  .swatches,
  .actions {
    display: flex;
    align-items: center;
  }

  .swatches {
    gap: 3px;
  }

  .swatch {
    width: 10px;
    height: 10px;
    padding: 0;
    border: 1px solid rgba(0, 0, 0, 0.35);
    border-radius: 50%;
    cursor: pointer;
  }

  .swatch.current {
    border: 2px solid rgba(0, 0, 0, 0.7);
  }

  .action {
    display: grid;
    width: 18px;
    height: 18px;
    padding: 2px;
    border: none;
    border-radius: 3px;
    background: none;
    color: rgba(43, 36, 24, 0.65);
    cursor: pointer;
    place-items: center;
  }

  .action:hover {
    background: rgba(0, 0, 0, 0.12);
    color: #2b2418;
  }

  .action.on {
    background: rgba(0, 0, 0, 0.16);
    color: #2b2418;
  }

  .action.size {
    font-family: var(--font-global);
    font-size: 11px;
    font-weight: 700;
    line-height: 1;
  }

  .action svg {
    width: 100%;
    height: 100%;
    fill: none;
    stroke: currentColor;
    stroke-linecap: round;
    stroke-linejoin: round;
    stroke-width: 2.2;
  }

  /* Until clicked, the text is part of the paper: pressing it drags the note. */
  textarea {
    pointer-events: none;
  }

  .editing textarea {
    pointer-events: auto;
  }

  .shows-code textarea {
    visibility: hidden;
  }

  /* Exactly over the text box: the paper's padding, then its tools and their gap. */
  .rendered {
    position: absolute;
    top: 26px;
    right: 8px;
    bottom: 8px;
    left: 8px;
    display: flex;
    flex-direction: column;
    gap: 4px;
    width: auto;
    height: auto;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }

  .overfull .rendered {
    overflow-y: auto;
    scrollbar-width: thin;
    scrollbar-color: rgba(0, 0, 0, 0.3) transparent;
  }

  .plain {
    flex: none;
  }

  .code {
    position: relative;
    flex: none;
  }

  pre {
    margin: 0;
  }

  code.hljs {
    display: block;
    padding: 6px 8px;
    border-radius: 4px;
    font-size: 0.82em;
    line-height: 1.35;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }

  /* Room for the button, so it never sits on top of the code. */
  .command code.hljs {
    padding-right: 30px;
  }

  .send {
    position: absolute;
    top: 3px;
    right: 3px;
    display: grid;
    width: 22px;
    height: 22px;
    padding: 5px;
    border: none;
    border-radius: 3px;
    background: rgba(255, 255, 255, 0.12);
    color: #7ee787;
    cursor: pointer;
    place-items: center;
  }

  .send:hover {
    background: rgba(255, 255, 255, 0.24);
  }

  .send svg {
    width: 100%;
    height: 100%;
    fill: currentColor;
  }

  .overfull.editing textarea {
    overflow-y: auto;
    scrollbar-width: thin;
    scrollbar-color: rgba(0, 0, 0, 0.3) transparent;
  }

  .more {
    position: absolute;
    right: 8px;
    bottom: 4px;
    padding: 0 4px;
    border-radius: 3px;
    background: rgba(0, 0, 0, 0.14);
    font-family: var(--font-global);
    font-size: 11px;
    pointer-events: none;
  }

</style>
