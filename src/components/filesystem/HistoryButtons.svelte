<script lang="ts">
  // The button for the left side bar, then back and forward through the folders a tab
  // has been in. On the left of every view's top bar.
  import { fileTabs, activeTab } from '$lib/stores/fileTabStore';
  import { sidebarSections } from '$lib/stores/sidebarSectionStore';

  const canGoBack = $derived(!!$activeTab && $activeTab.historyIndex > 0);
  const canGoForward = $derived(!!$activeTab && $activeTab.historyIndex < $activeTab.history.length - 1);
  const narrow = $derived($sidebarSections.narrow);

  /** Turns the arrow once, so a click shows it did something even when nothing changed. */
  let spinning = $state(false);
  function refresh() {
    window.dispatchEvent(new CustomEvent('force-file-refresh'));
    spinning = false;
    requestAnimationFrame(() => (spinning = true));
  }
</script>

<div class="history">
  <button
    class="side-bar"
    onclick={() => sidebarSections.setNarrow(!narrow)}
    title={narrow ? 'Widen the side bar to show names' : 'Shrink the side bar to icons'}
    aria-label={narrow ? 'Widen the side bar to show names' : 'Shrink the side bar to icons'}
  >
    <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linejoin="round" aria-hidden="true">
      <rect x="3" y="4" width="18" height="16" rx="2.5" />
      <!-- Filled in as far as the side bar is wide. -->
      <rect x="3" y="4" width={narrow ? 4 : 7.5} height="16" rx="2" fill="currentColor" />
    </svg>
  </button>
  <button disabled={!canGoBack} onclick={() => fileTabs.goBack()} title="Back (Backspace, Alt+Left, or the mouse's back button)" aria-label="Back">
    <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><line x1="20" y1="12" x2="4" y2="12" /><polyline points="11 5 4 12 11 19" /></svg>
  </button>
  <button disabled={!canGoForward} onclick={() => fileTabs.goForward()} title="Forward (Alt+Right, or the mouse's forward button)" aria-label="Forward">
    <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><line x1="4" y1="12" x2="20" y2="12" /><polyline points="13 5 20 12 13 19" /></svg>
  </button>
  <button class="refresh" onclick={refresh} title="Refresh (F5)" aria-label="Refresh">
    <svg class:spinning onanimationend={() => (spinning = false)} width="17" height="17" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M20 11a8 8 0 1 0-2.3 5.7" /><polyline points="20 4 20 11 13 11" /></svg>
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
  .side-bar { width: 30px; margin-right: 4px; border-color: transparent; background: transparent; color: var(--text-muted); }
  .side-bar:hover:not(:disabled) { background: var(--hover-bg); color: var(--text-main); filter: none; }
  /* Always there, so quieter than back and forward. */
  .refresh { border-color: var(--border); background: transparent; color: var(--text-muted); }
  .refresh:hover { background: var(--hover-bg); color: var(--text-main); filter: none; }
  .spinning { animation: spin 0.5s ease-out; }
  @keyframes spin { to { transform: rotate(360deg); } }
  button:focus-visible { outline: 2px solid var(--border-focus); outline-offset: 1px; }
  /* Nowhere to go, but still easy to find. */
  button:disabled { border-color: var(--border); background: transparent; color: var(--text-muted); opacity: 0.5; cursor: default; }
</style>
