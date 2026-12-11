<script lang="ts">
  import { onDestroy, tick, untrack } from 'svelte';
  import { get } from 'svelte/store';
  import { confirmAction } from '$lib/utils/confirmDialog';
  import { continueChecklist, toggleItem } from '$lib/utils/checklist';
  import { fitsDimensions, fullNotice, overflows, trimToFit } from '$lib/utils/noteFit';
  import { parseNote, type NoteTextPart } from '$lib/utils/noteMarkup';
  import { linkTargetFor, matchNotes, noteName, parentOf } from '$lib/utils/vaultLinks';
  import { linkablePaths, stickyLinkStatus, wantLinkablePaths } from '$lib/stores/vaultStickyLinks';
  import { settings } from '$lib/stores/settingsStore';
  import {
    NOTE_COLORS,
    NOTE_SIZES,
    deleteStickyNote,
    openVaultLink,
    popOutStickyNote,
    returnStickyNote,
    sendNoteCommand,
    stickyNoteToEdit,
    stickyNotes,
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
    oncontinue,
  }: {
    note: StickyNote;
    /** Makes a new note beside this one to keep writing on, starting with this text. */
    oncontinue?: (text: string) => void;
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

  // While reading, ``` fences show as code and - [ ] lines as checkboxes; click in and the note is plain text again.
  // The text box stays in place underneath, since it decides how much a note can hold.
  let segments = $derived(editing ? [] : parseNote(text));
  let formatted = $derived(segments.some((segment) => segment.kind === 'code' || segment.lines.some((line) => line.kind === 'task' || line.parts.some((part) => part.target))));

  // Whether a link leads anywhere can only be told from the vault, which isn't read until a note has one.
  $effect(() => {
    if (text.includes('[[')) wantLinkablePaths();
  });

  // ---- Text --------------------------------------------------------------------
  let saveTimer: ReturnType<typeof setTimeout> | undefined;

  /**
   * The note this was opened on. On a stack the board can hand a closing editor the next
   * note just before it goes, and what was typed must still go to the note it was typed on.
   */
  const ownId = untrack(() => note.id);

  function saveText() {
    clearTimeout(saveTimer);
    const saved = get(stickyNotes).find((n) => n.id === ownId);
    if (saved && text !== saved.text) {
      updateStickyNote(ownId, { text }).catch((e) => console.error('Could not save note:', e));
    }
  }

  // "Note is full" for a moment when typing is cut off, with a way to carry on writing on
  // a new note. What didn't fit is kept to start that note with.
  let full = $state(false);
  let carry = '';
  const fullSign = fullNotice((showing) => {
    full = showing;
    if (!showing) carry = '';
  }, 5000);

  function cutOff(rest: string | null) {
    if (rest === null) return;
    carry += rest;
    fullSign.show();
  }

  function continueOnNewNote() {
    let rest = carry;
    // A word cut in half at the end of this note moves over whole.
    const half = /^\S/.test(rest) ? text.match(/\S+$/)?.[0] : undefined;
    if (half && half.length < text.length) {
      text = text.slice(0, -half.length).replace(/\s+$/, '');
      rest = half + rest;
      saveText();
    }
    rest = rest.replace(/^\s+/, '');
    fullSign.stop();
    full = false;
    carry = '';
    oncontinue?.(rest);
  }

  /**
   * Once a note is cutting off, everything typed after goes along to the new note, even a
   * space or a narrow letter that would still squeeze onto the last line, so the words
   * stay together. Deleting something makes room again and starts over.
   */
  function carryOn(el: HTMLTextAreaElement, previous: string): boolean {
    const added = el.value.length - previous.length;
    if (added < 0 && carry) {
      fullSign.stop();
      full = false;
      carry = '';
      return false;
    }
    const caret = el.selectionStart;
    if (!carry || added <= 0 || caret < added) return false;
    const typed = el.value.slice(caret - added, caret);
    if (el.value.slice(0, caret - added) + el.value.slice(caret) !== previous) return false;
    el.value = previous;
    el.setSelectionRange(caret - added, caret - added);
    cutOff(typed);
    return true;
  }

  function onInput(e: Event) {
    const el = e.currentTarget as HTMLTextAreaElement;
    if (!carryOn(el, text)) cutOff(trimToFit(el, text));
    text = el.value;
    clearTimeout(saveTimer);
    saveTimer = setTimeout(saveText, SAVE_DELAY);
    suggestLinks();
  }

  // ---- Suggesting Vault notes after [[ -----------------------------------------
  const MAX_SUGGESTIONS = 4;
  let linkQuery = $state<string | null>(null);
  let suggestion = $state(0);
  let suggestions = $derived(linkQuery === null ? [] : matchNotes(linkQuery, $linkablePaths ?? []).slice(0, MAX_SUGGESTIONS));

  function suggestLinks() {
    if (!textarea) return;
    const typed = textarea.value.slice(0, textarea.selectionStart).match(/\[\[([^[\]\n|#]*)$/);
    linkQuery = typed ? typed[1] : null;
    suggestion = 0;
  }

  function pickLink(path: string) {
    if (!textarea || linkQuery === null) return;
    const before = textarea.value.slice(0, textarea.selectionStart - linkQuery.length);
    let after = textarea.value.slice(textarea.selectionStart);
    if (after.startsWith(']]')) after = after.slice(2);
    const link = `${linkTargetFor('', path, $linkablePaths ?? [])}]]`;
    const previous = text;
    textarea.value = before + link + after;
    textarea.setSelectionRange(before.length + link.length, before.length + link.length);
    cutOff(trimToFit(textarea, previous));
    text = textarea.value;
    linkQuery = null;
    saveText();
  }

  function onTextKeydown(e: KeyboardEvent) {
    if (suggestions.length) {
      if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
        e.preventDefault();
        suggestion = (suggestion + (e.key === 'ArrowDown' ? 1 : -1) + suggestions.length) % suggestions.length;
        return;
      }
      if (e.key === 'Enter' || e.key === 'Tab') {
        e.preventDefault();
        pickLink(suggestions[suggestion]);
        return;
      }
      if (e.key === 'Escape') {
        linkQuery = null;
        return;
      }
    }
    if (textarea && continueChecklist(e, textarea)) return;
    if (e.key === 'Escape') textarea?.blur();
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
    void [text, editing, formatted, note.size, $settings.notesFontFamily, $settings.notesFontSize];
    tick().then(() => {
      const el = rendered ?? textarea;
      if (el) overfull = overflows(el);
    });
  });

  // A note made to continue another opens ready to type in.
  $effect(() => {
    if ($stickyNoteToEdit !== note.id) return;
    $stickyNoteToEdit = null;
    tick().then(beginEditing);
  });

  async function beginEditing() {
    editing = true;
    await tick();
    textarea?.focus();
    textarea?.setSelectionRange(text.length, text.length);
  }

  function stopEditing() {
    saveText();
    linkQuery = null;
    editing = false;
  }

  function tickOff(mark: number) {
    text = toggleItem(text, mark);
    saveText();
  }

  onDestroy(() => {
    saveText();
    fullSign.stop();
  });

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
    if (text.trim() && !(await confirmAction('Delete this sticky note?', { title: 'Delete note', confirm: 'Delete', danger: true }))) return;
    clearTimeout(saveTimer);
    deleteStickyNote(note.id).catch(report('delete'));
  }
</script>

{#snippet words(parts: NoteTextPart[])}{#each parts as part}{#if part.target}{@const status = stickyLinkStatus(part.target, $linkablePaths)}<button
  class="vault-link"
  class:missing={status === 'missing'}
  title={status === 'missing' ? `No note called ${part.target} in the Vault` : `Open ${part.target} in the Vault`}
  onclick={() => part.target && openVaultLink(part.target).catch(report('follow a link from'))}
>{part.text}</button>{:else}{part.text}{/if}{/each}{/snippet}

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
  class="note note-paper"
  class:floating
  class:editing
  class:overfull
  class:formatted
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
    onkeydown={onTextKeydown}
    placeholder="Click to write..."
    tabindex={editing ? 0 : -1}
    spellcheck="false"
  ></textarea>

  {#if formatted}
    <div class="note-paper-text rendered" bind:this={rendered}>
      {#each segments as segment}
        {#if segment.kind === 'text'}
          <div class="plain">
            {#each segment.lines as line}
              {#if line.kind === 'task'}
                <div class="task" class:done={line.done} style:padding-left="{line.indent * 0.6}em">
                  <button class="check" role="checkbox" aria-checked={line.done} aria-label={line.words || 'Empty item'} onclick={() => tickOff(line.mark)}>
                    <span class="box">{#if line.done}<svg viewBox="0 0 24 24" aria-hidden="true"><polyline points="5 13 10 18 19 7"></polyline></svg>{/if}</span>
                  </button>
                  <div class="task-words">{@render words(line.parts)}</div>
                </div>
              {:else}
                <div>{@render words(line.parts)}</div>
              {/if}
            {/each}
          </div>
        {:else}
          <div class="code" class:command={segment.isCommand}>
            <pre><code class="hljs">{@html segment.html}</code></pre>
            {#if segment.isCommand}
              <button class="send" onclick={() => sendNoteCommand(segment.code, segment.language).catch(report('send a command from'))} title="Send to terminal" aria-label="Send to terminal">
                <svg viewBox="0 0 24 24"><polygon points="7 4 20 12 7 20"></polygon></svg>
              </button>
            {/if}
          </div>
        {/if}
      {/each}
    </div>
  {/if}

  {#if suggestions.length}
    <div class="suggestions" role="listbox" aria-label="Vault notes">
      {#each suggestions as path, i (path)}
        <button
          class="suggestion"
          class:picked={i === suggestion}
          role="option"
          aria-selected={i === suggestion}
          tabindex="-1"
          onmousedown={(e) => e.preventDefault()}
          onclick={() => pickLink(path)}
        >
          <span class="suggestion-name">{noteName(path)}</span>
          <span class="suggestion-node">{parentOf(path)}</span>
        </button>
      {/each}
    </div>
  {/if}

  {#if full && editing}
    <span class="note-paper-full" role="status">
      Note is full
      {#if oncontinue}
        <!-- Pressing it mustn't take the cursor out of the note first. -->
        <button type="button" onmousedown={(e) => e.preventDefault()} onclick={continueOnNewNote} title="Make a note beside this one and keep writing there">New note →</button>
      {/if}
    </span>
  {:else if overfull && !editing}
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

  .formatted textarea {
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
    /* Only the words' own spaces and line breaks count, not those of the markup around them. */
    white-space: normal;
  }

  .plain > div {
    white-space: pre-wrap;
  }

  .plain > .task {
    display: flex;
    white-space: normal;
  }

  /* As tall as a line of text, so a ticked list takes up no more room than it did while typing it. */
  .check {
    flex: none;
    display: grid;
    width: 1.5em;
    height: 1.35em;
    padding: 0;
    border: none;
    background: none;
    color: inherit;
    font: inherit;
    cursor: pointer;
    place-items: center start;
  }

  .box {
    display: block;
    box-sizing: border-box;
    width: 1em;
    height: 1em;
    border: 1.5px solid rgba(43, 36, 24, 0.6);
    border-radius: 3px;
    background: rgba(255, 255, 255, 0.35);
  }

  .check:hover .box {
    border-color: #2b2418;
    background: rgba(255, 255, 255, 0.65);
  }

  .box svg {
    display: block;
    width: 100%;
    height: 100%;
    fill: none;
    stroke: #2b2418;
    stroke-linecap: round;
    stroke-linejoin: round;
    stroke-width: 4;
  }

  .task-words {
    flex: 1;
    min-width: 0;
    min-height: 1.35em;
    white-space: pre-wrap;
  }

  .done .task-words {
    opacity: 0.55;
    text-decoration: line-through;
  }

  .vault-link {
    display: inline;
    padding: 0;
    border: none;
    background: none;
    color: #1d4ed8;
    font: inherit;
    text-align: left;
    text-decoration: underline;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    cursor: pointer;
  }

  .vault-link:hover {
    color: #1e3a8a;
  }

  .vault-link.missing {
    color: rgba(43, 36, 24, 0.6);
    text-decoration-style: dashed;
  }

  /* Inside the note, since a floating note's window ends at its edge. */
  .suggestions {
    position: absolute;
    right: 6px;
    bottom: 6px;
    left: 6px;
    z-index: 1;
    overflow: hidden;
    border-radius: 4px;
    background: #2b2418;
    box-shadow: 0 2px 8px rgba(0, 0, 0, 0.35);
  }

  .suggestion {
    display: flex;
    gap: 8px;
    align-items: baseline;
    width: 100%;
    padding: 4px 8px;
    border: none;
    background: none;
    color: #f5efe3;
    font-family: var(--font-global);
    font-size: 12px;
    text-align: left;
    cursor: pointer;
  }

  .suggestion.picked,
  .suggestion:hover {
    background: rgba(255, 255, 255, 0.16);
  }

  .suggestion-name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .suggestion-node {
    flex: 1 1 0;
    overflow: hidden;
    color: rgba(245, 239, 227, 0.6);
    font-size: 11px;
    text-align: right;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .code {
    position: relative;
    flex: none;
    /* Or the gap before the send button shows as an empty line. */
    white-space: normal;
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
