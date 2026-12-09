<script lang="ts">
  import SystemMonitor from '../../components/system/SystemMonitor.svelte';
  import WindowTitleBar from '../../components/layout/WindowTitleBar.svelte';
</script>

<!-- The System tool in its own small window (opened with "Pop out"). -->
<div class="popout-root">
  <WindowTitleBar title="System Monitor" />
  <div class="monitor">
    <SystemMonitor popout />
  </div>
</div>

<style>
  :global(body) {
    margin: 0;
    padding: 0;
    background: var(--bg-main);
    color: var(--text-main);
    overflow: hidden;
  }
  .popout-root {
    height: 100vh;
    width: 100vw;
    display: flex;
    flex-direction: column;
  }
  .monitor {
    flex: 1;
    min-height: 0;
  }
</style>
