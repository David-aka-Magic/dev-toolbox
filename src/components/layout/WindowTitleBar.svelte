<script lang="ts">
  // The title bar for the app's other windows, like the media viewer, in place of the
  // Windows one so it follows the theme. It hides while the window is full screen.
  import { onMount } from 'svelte';
  import { getCurrentWindow } from '@tauri-apps/api/window';

  let { title }: { title: string } = $props();

  const appWindow = getCurrentWindow();
  let maximized = $state(false);
  let fullscreen = $state(false);

  onMount(() => {
    const check = async () => {
      maximized = await appWindow.isMaximized();
      fullscreen = await appWindow.isFullscreen();
    };
    check();
    const stop = appWindow.onResized(check);
    return () => {
      stop.then((unlisten) => unlisten());
    };
  });
</script>

{#if !fullscreen}
  <div class="titlebar" data-tauri-drag-region>
    <span class="logo" data-tauri-drag-region>DT</span>
    <span class="title" data-tauri-drag-region title={title}>{title}</span>
    <div class="controls">
      <button class="control" onclick={() => appWindow.minimize()} aria-label="Minimize" title="Minimize">
        <svg width="10" height="1" viewBox="0 0 10 1"><path d="M0 0h10v1H0z" fill="currentColor" /></svg>
      </button>
      <button class="control" onclick={() => appWindow.toggleMaximize()} aria-label={maximized ? 'Restore' : 'Maximize'} title={maximized ? 'Restore' : 'Maximize'}>
        {#if maximized}
          <svg width="10" height="10" viewBox="0 0 10 10"><path d="M3 1h6v6H8V2H3V1zM1 3h6v6H1V3zm1 1v4h4V4H2z" fill="currentColor" /></svg>
        {:else}
          <svg width="10" height="10" viewBox="0 0 10 10"><path d="M1 1h8v8H1V1zm1 1v6h6V2H2z" fill="currentColor" /></svg>
        {/if}
      </button>
      <button class="control close" onclick={() => appWindow.close()} aria-label="Close" title="Close">
        <svg width="10" height="10" viewBox="0 0 10 10"><path d="M1 0L0 1l4 4-4 4 1 1 4-4 4 4 1-1-4-4 4-4-1-1-4 4-4-4z" fill="currentColor" /></svg>
      </button>
    </div>
  </div>
{/if}

<style>
  .titlebar {
    flex: none;
    height: 34px;
    display: flex;
    align-items: stretch;
    background: var(--bg-header);
    border-bottom: 1px solid var(--border);
    color: var(--text-main);
    user-select: none;
    box-sizing: border-box;
  }
  .logo {
    display: flex;
    align-items: center;
    justify-content: center;
    width: 44px;
    flex: none;
    font-weight: bold;
    font-size: 12px;
    color: var(--border-focus);
  }
  .title {
    flex: 1;
    min-width: 0;
    align-self: center;
    font-size: 12px;
    color: var(--text-muted);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .controls { display: flex; flex: none; }
  .control {
    width: 46px;
    height: 100%;
    display: flex;
    align-items: center;
    justify-content: center;
    background: transparent;
    border: none;
    color: var(--text-muted);
    cursor: pointer;
  }
  .control:hover { background: var(--hover-bg); color: var(--text-main); }
  .control.close:hover { background: #ef4444; color: white; }
</style>
