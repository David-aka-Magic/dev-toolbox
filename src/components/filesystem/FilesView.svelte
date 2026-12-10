<script lang="ts">
  import FileManager from './FileManager.svelte';
  import FileNavigator from './FileNavigator.svelte';
</script>

<div class="files-layout">
  <FileManager />
  <div class="sidebar-panel">
    <FileNavigator />
  </div>
</div>

<style>
  .files-layout {
    display: flex;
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
