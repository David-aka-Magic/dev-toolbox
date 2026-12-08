<script lang="ts">
  import { onMount } from 'svelte';
  import { getCurrentWebviewWindow } from '@tauri-apps/api/webviewWindow';
  import StickyNote from '../../components/notes/StickyNote.svelte';
  import {
    startStickyNoteDrag,
    stickyNotes,
    updateStickyNote,
    watchStickyNotes,
  } from '$lib/stores/stickyNoteStore';

  // One sticky note taken off the board, in a window of its own.
  // Rust names each window after its note: "sticky-note-<id>".
  const win = getCurrentWebviewWindow();
  const id = win.label.replace('sticky-note-', '');

  let note = $derived($stickyNotes.find((n) => n.id === id));

  onMount(watchStickyNotes);
</script>

{#if note}
  <div class="window">
    <StickyNote
      {note}
      floating
      onsize={(size) => {
        updateStickyNote(id, { size }).catch((e) => console.error('Could not change note size:', e));
      }}
      ondragbegin={(start) => {
        startStickyNoteDrag(id, start.clientX, start.clientY).catch((e) => console.error('Could not move note:', e));
      }}
    />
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
    width: 100vw;
    height: 100vh;
  }
</style>
