<script lang="ts">
  import { onMount } from 'svelte';
  import ImageViewer from '../media/ImageViewer.svelte';

  /** A picture from a note, over the whole Vault, to zoom in and out of. */
  let { src, name, onclose }: { src: string; name: string; onclose: () => void } = $props();

  let box: HTMLDivElement;
  let viewer: ImageViewer;

  const meta = $derived({ width: 0, height: 0, size: '', type: name.match(/\.(\w{1,5})$/)?.[1].toUpperCase() ?? '' });
  // Reading a picture's pixels needs permission that most websites don't give, and asking
  // for it would stop their pictures from showing at all.
  const fromWeb = $derived(/^https?:/i.test(src) && !/^https?:\/\/asset\.localhost\//i.test(src));

  // Double-clicking the picture in the note opens this on the first click. The second one
  // lands here, and shouldn't zoom in as well.
  const opened = performance.now();
  function ondblclickcapture(e: MouseEvent) {
    if (performance.now() - opened < 600) e.stopPropagation();
  }

  onMount(() => {
    // Takes the keyboard, so that typing doesn't change the note underneath. Text can still
    // go to where the cursor was, so that goes too; the note puts it back when it has focus.
    const before = document.activeElement;
    box.focus();
    window.getSelection()?.removeAllRanges();
    return () => {
      if (before instanceof HTMLElement && before.isConnected) before.focus({ preventScroll: true });
    };
  });

  function onkeydown(e: KeyboardEvent) {
    if (e.ctrlKey || e.altKey || e.metaKey) return;
    if (e.key === 'Escape') onclose();
    else if (e.key === '+' || e.key === '=') viewer.zoomBy(1.25);
    else if (e.key === '-' || e.key === '_') viewer.zoomBy(0.8);
    else if (e.key === '0') viewer.reset();
    else return;
    e.preventDefault();
    e.stopPropagation();
  }
</script>

<div
  class="picture-zoom"
  bind:this={box}
  role="dialog"
  aria-label="Picture: {name}"
  tabindex="-1"
  {onkeydown}
  {ondblclickcapture}
  onmousedown={() => box.focus()}
>
  <ImageViewer bind:this={viewer} {src} filename={name} {meta} readPixels={!fromWeb} />
  <button class="close" onclick={onclose} title="Close (Esc)" aria-label="Close">
    <svg width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true">
      <line x1="18" y1="6" x2="6" y2="18" /><line x1="6" y1="6" x2="18" y2="18" />
    </svg>
  </button>
</div>

<style>
  /* Under the note finder, which can be opened on top of it. */
  .picture-zoom { position: absolute; inset: 0; z-index: 40; outline: none; }
  .close {
    position: absolute; top: 20px; right: 20px; z-index: 101;
    display: flex; padding: 8px; border-radius: 50%; cursor: pointer;
    background: rgba(15, 15, 20, 0.85); border: 1px solid rgba(255, 255, 255, 0.2); color: #fff;
  }
  .close:hover { background: rgba(70, 70, 80, 0.95); }
</style>
