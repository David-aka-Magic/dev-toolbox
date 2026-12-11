<script lang="ts">
  import { activeTab } from '$lib/stores/fileTabStore';
  import FileManager from './FileManager.svelte';
  import FileNavigator from './FileNavigator.svelte';
  import FileShortcuts from './FileShortcuts.svelte';
  import RecycleBin from './RecycleBin.svelte';
  import { RECYCLE_BIN } from './hooks/fileUtils';
</script>

<div class="files-layout">
  <div class="files-area">
    <!-- Filled by whichever view is open (see hooks/topBar.ts). -->
    <div class="top-bar" role="presentation" oncontextmenu={(e) => e.preventDefault()}></div>
    <div class="below">
      <FileShortcuts />
      <div class="files">
        {#if $activeTab?.path === RECYCLE_BIN}
          <RecycleBin />
        {:else}
          <FileManager />
        {/if}
      </div>
    </div>
  </div>
  <div class="sidebar-panel">
    <FileNavigator />
  </div>
</div>

<style>
  .files-layout {
    display: flex;
    height: 100%;
  }

  .files-area {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-width: 0;
    height: 100%;
  }

  .top-bar {
    flex: none;
    background: var(--bg-main);
    color: var(--text-main);
  }
  /* The same height in every view, so the side bar under it doesn't jump. */
  .top-bar > :global(*) { box-sizing: border-box; min-height: 41px; }

  .below {
    display: flex;
    flex: 1;
    min-height: 0;
  }

  .files {
    flex: 1;
    min-width: 0;
    height: 100%;
  }

  .sidebar-panel {
    flex: 0 0 auto;
    height: 100%;
    border-left: 1px solid var(--border);
    background: var(--bg-panel);
    overflow: hidden;
  }
</style>
