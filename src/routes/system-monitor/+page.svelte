<script lang="ts">
  import SystemMonitor from '../../components/system/SystemMonitor.svelte';
</script>

<!-- The System tool in its own small window (opened with "Pop out"). -->
<div class="popout-root">
  <SystemMonitor popout />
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
  }
</style>
