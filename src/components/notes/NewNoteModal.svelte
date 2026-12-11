<script lang="ts">
  import { tick, untrack } from 'svelte';
  import Modal from '../ui/Modal.svelte';
  import { continueChecklist } from '$lib/utils/checklist';
  import { fitsDimensions, fullNotice, trimToFit } from '$lib/utils/noteFit';
  import { settings } from '$lib/stores/settingsStore';
  import { NOTE_COLORS, NOTE_SIZES, type StickyNoteSize } from '$lib/stores/stickyNoteStore';
  import './notePaper.css';

  const SIZES = Object.entries(NOTE_SIZES) as [StickyNoteSize, (typeof NOTE_SIZES)[StickyNoteSize]][];

  let {
    open = false,
    defaultColor = NOTE_COLORS[0],
    onclose,
    onadd,
  }: {
    open?: boolean;
    defaultColor?: string;
    onclose: () => void;
    onadd: (note: { text: string; color: string; size: StickyNoteSize }) => void;
  } = $props();

  let size = $state<StickyNoteSize>('small');
  let color = $state(NOTE_COLORS[0]);
  let text = $state('');
  let textarea = $state<HTMLTextAreaElement>();
  let sizesThatFit = $state<Record<string, boolean>>({ small: true, medium: true, large: true });

  $effect(() => {
    if (!open) return;
    untrack(() => {
      size = $settings.notesDefaultSize;
      color = defaultColor;
      text = '';
    });
  });

  // The box only exists while the modal is open, so this runs each time it opens.
  $effect(() => {
    textarea?.focus();
  });

  // A size too small for what's written can't be picked until some of it is removed.
  $effect(() => {
    const el = textarea;
    if (!el) return;
    void text;
    void size;
    // After the page has caught up, or this would measure the text from before the change.
    tick().then(() => {
      if (!el.isConnected) return;
      sizesThatFit = Object.fromEntries(SIZES.map(([name, { width, height }]) => [name, fitsDimensions(el, width, height)]));
    });
  });

  // "Note is full" for a moment when typing is cut off.
  let full = $state(false);
  const fullSign = fullNotice((showing) => (full = showing));
  $effect(() => fullSign.stop);

  function onInput(e: Event) {
    const el = e.currentTarget as HTMLTextAreaElement;
    if (trimToFit(el, text) !== null) fullSign.show();
    text = el.value;
  }

  function add() {
    onadd({ text, color, size });
  }

  function onKeydown(e: KeyboardEvent) {
    if (e.key === 'Enter' && e.ctrlKey) {
      e.preventDefault();
      add();
    }
  }
</script>

<Modal {open} title="New Note" width="660px" on:close={onclose}>
  <div class="layout" onkeydown={onKeydown} role="presentation">
    <div class="options">
      <div class="field" role="group" aria-label="Size">
        <span class="label">Size</span>
        <div class="sizes">
          {#each SIZES as [name, { label }]}
            <button
              class:selected={size === name}
              aria-pressed={size === name}
              disabled={!sizesThatFit[name]}
              title={sizesThatFit[name] ? undefined : 'Too small for what you have written'}
              onclick={() => (size = name)}
            >{label}</button>
          {/each}
        </div>
      </div>

      <div class="field" role="group" aria-label="Color">
        <span class="label">Color</span>
        <div class="colors">
          {#each NOTE_COLORS as swatch}
            <button
              class="swatch"
              class:selected={color === swatch}
              style:background-color={swatch}
              aria-label="Color {swatch}"
              aria-pressed={color === swatch}
              onclick={() => (color = swatch)}
            ></button>
          {/each}
        </div>
      </div>
    </div>

    <div class="preview">
      <div
        class="note-paper"
        style:background-color={color}
        style:width="{NOTE_SIZES[size].width}px"
        style:height="{NOTE_SIZES[size].height}px"
      >
        <div class="note-paper-tools"></div>
        <textarea
          class="note-paper-text"
          bind:this={textarea}
          value={text}
          oninput={onInput}
          onkeydown={(e) => continueChecklist(e, e.currentTarget)}
          placeholder={'Write your note...\n\nStart a line with - [ ] to make a checklist.'}
          aria-label="Note text"
          spellcheck="false"
        ></textarea>
        {#if full}<span class="note-paper-full" role="status">Note is full</span>{/if}
      </div>
    </div>
  </div>

  <div slot="footer" class="footer">
    <button class="cancel" onclick={onclose}>Cancel</button>
    <button class="add" onclick={add} title="Ctrl+Enter">Add note</button>
  </div>
</Modal>

<style>
  .layout {
    display: flex;
    gap: 20px;
    user-select: none;
  }

  .options {
    display: flex;
    flex: 0 0 180px;
    flex-direction: column;
    gap: 20px;
  }

  .field {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .label {
    color: var(--text-muted);
    font-size: 12px;
    font-weight: 600;
  }

  .sizes {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .sizes button {
    padding: 7px 10px;
    border: 1px solid var(--border);
    border-radius: 4px;
    background: var(--bg-input);
    color: var(--text-main);
    font: inherit;
    font-size: 13px;
    text-align: left;
    cursor: pointer;
  }

  .sizes button:hover:not(:disabled) {
    border-color: var(--text-muted);
  }

  .sizes button.selected {
    border-color: var(--border-focus);
    background: var(--selection);
  }

  .sizes button:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }

  .colors {
    display: grid;
    grid-template-columns: repeat(6, 1fr);
    gap: 6px;
  }

  .swatch {
    aspect-ratio: 1;
    padding: 0;
    border: 1px solid rgba(0, 0, 0, 0.35);
    border-radius: 50%;
    cursor: pointer;
  }

  .swatch.selected {
    outline: 2px solid var(--border-focus);
    outline-offset: 2px;
  }

  /* Always room for the largest note, so the modal doesn't jump when the size changes. */
  .preview {
    display: flex;
    flex: 1;
    box-sizing: border-box;
    min-width: 0;
    height: 384px;
    overflow: auto;
    border-radius: 4px;
    background: var(--bg-main);
  }

  .preview .note-paper {
    flex: none;
    margin: auto;
  }

  .footer {
    display: flex;
    gap: 10px;
  }

  .footer button {
    padding: 7px 16px;
    border: 1px solid var(--border);
    border-radius: 4px;
    font: inherit;
    font-size: 13px;
    cursor: pointer;
  }

  .cancel {
    background: transparent;
    color: var(--text-main);
  }

  .cancel:hover {
    background: var(--hover-bg);
  }

  .add {
    border-color: var(--border-focus) !important;
    background: var(--border-focus);
    color: var(--accent-text);
  }

  .add:hover {
    filter: brightness(1.1);
  }
</style>
