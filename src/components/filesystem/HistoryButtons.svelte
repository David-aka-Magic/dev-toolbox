<script lang="ts">
  // Back and forward through the folders a tab has been in. On the left of every view's top bar.
  import { fileTabs, activeTab } from '$lib/stores/fileTabStore';

  const canGoBack = $derived(!!$activeTab && $activeTab.historyIndex > 0);
  const canGoForward = $derived(!!$activeTab && $activeTab.historyIndex < $activeTab.history.length - 1);
</script>

<div class="history">
  <button disabled={!canGoBack} onclick={() => fileTabs.goBack()} title="Back (Backspace)" aria-label="Back">
    <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><line x1="20" y1="12" x2="4" y2="12" /><polyline points="11 5 4 12 11 19" /></svg>
  </button>
  <button disabled={!canGoForward} onclick={() => fileTabs.goForward()} title="Forward" aria-label="Forward">
    <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><line x1="4" y1="12" x2="20" y2="12" /><polyline points="13 5 20 12 13 19" /></svg>
  </button>
</div>

<style>
  .history { display: flex; flex-shrink: 0; gap: 4px; margin-right: 10px; }
  button {
    display: flex;
    align-items: center;
    justify-content: center;
    width: 38px;
    height: 30px;
    padding: 0;
    border: 1px solid var(--border-focus);
    border-radius: 5px;
    background: var(--border-focus);
    color: var(--accent-text);
    cursor: pointer;
  }
  button:hover:not(:disabled) { filter: brightness(1.15); }
  button:focus-visible { outline: 2px solid var(--border-focus); outline-offset: 1px; }
  /* Nowhere to go, but still easy to find. */
  button:disabled { border-color: var(--border); background: transparent; color: var(--text-muted); opacity: 0.5; cursor: default; }
</style>
