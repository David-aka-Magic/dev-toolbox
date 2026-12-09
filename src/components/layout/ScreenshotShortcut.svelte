<script lang="ts">
  // Ctrl+Alt+S anywhere in the main window: a picture of the tool showing goes into the
  // last Vault note that was open, and a note pops up saying where it went.
  import { tick } from 'svelte';
  import { currentView } from '$lib/stores/viewStore';
  import { openNote } from '$lib/stores/vaultStore';
  import { noteName } from '$lib/utils/vaultLinks';
  import { screenshotToVault } from '$lib/services/vaultScreenshotService';

  /** The part of the window the tool fills, leaving out the title bar and the left bar. */
  let { area }: { area: HTMLElement | undefined } = $props();

  type Shown = { kind: 'saved'; note: string } | { kind: 'failed'; message: string };
  let shown = $state<Shown | null>(null);
  let busy = false;
  let hideTimer: ReturnType<typeof setTimeout> | undefined;

  const frame = () => new Promise<void>((resolve) => requestAnimationFrame(() => resolve()));

  function show(next: Shown) {
    shown = next;
    clearTimeout(hideTimer);
    hideTimer = setTimeout(() => (shown = null), 5000);
  }

  async function take() {
    if (busy || !area) return;
    busy = true;
    try {
      // The last popup shouldn't end up in the picture.
      shown = null;
      await tick();
      await frame();
      await frame();
      const { note } = await screenshotToVault(area.getBoundingClientRect());
      show({ kind: 'saved', note });
    } catch (e) {
      show({ kind: 'failed', message: e instanceof Error ? e.message : String(e) });
    } finally {
      busy = false;
    }
  }

  function onkeydown(e: KeyboardEvent) {
    if (!e.ctrlKey || !e.altKey || e.shiftKey || e.metaKey || e.repeat) return;
    if (e.code !== 'KeyS') return;
    // Before the terminal or an editor sees it.
    e.preventDefault();
    e.stopPropagation();
    take();
  }

  async function openIt(note: string) {
    shown = null;
    currentView.set('vault');
    await openNote(note);
  }
</script>

<svelte:window onkeydowncapture={onkeydown} />

{#if shown}
  <div class="shot-toast" class:failed={shown.kind === 'failed'} role="status">
    {#if shown.kind === 'saved'}
      {@const note = shown.note}
      <span>Screenshot saved to <strong>{noteName(note)}</strong></span>
      <button type="button" onclick={() => openIt(note)}>Open</button>
    {:else}
      <span>Screenshot not saved: {shown.message}</span>
    {/if}
    <button type="button" class="close" aria-label="Close" onclick={() => (shown = null)}>×</button>
  </div>
{/if}

<style>
  .shot-toast {
    position: fixed;
    right: 20px;
    bottom: 20px;
    z-index: 1000;
    display: flex;
    align-items: center;
    gap: 10px;
    max-width: 420px;
    padding: 10px 12px 10px 14px;
    border-radius: 8px;
    border: 1px solid var(--border);
    background: var(--bg-panel);
    color: var(--text-main);
    box-shadow: 0 6px 24px rgba(0, 0, 0, 0.3);
    font-size: 13px;
  }
  .shot-toast.failed { border-color: #ef4444; }
  .shot-toast button {
    border: 1px solid var(--border);
    background: transparent;
    color: var(--border-focus);
    border-radius: 5px;
    padding: 3px 10px;
    cursor: pointer;
    font: inherit;
  }
  .shot-toast button:hover { background: var(--hover-bg); }
  .shot-toast .close {
    border: none;
    padding: 0 4px;
    color: var(--text-muted);
    font-size: 16px;
    line-height: 1;
  }
</style>
