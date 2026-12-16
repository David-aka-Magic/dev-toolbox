<script lang="ts">
  import { getCurrentWindow } from '@tauri-apps/api/window';
  import { currentView } from '$lib/stores/viewStore';
  import { settings } from '$lib/stores/settingsStore';

  import TerminalTabs from '../terminal/TerminalTabs.svelte';
  import AddressBar from '../filesystem/AddressBar.svelte';
  import FileTabs from '../filesystem/FileTabs.svelte';
  import EditorTabs from '../editor/EditorTabs.svelte';
  import ProjectSwitcher from './ProjectSwitcher.svelte';
  import TeamServerStatus from './TeamServerStatus.svelte';
  import TimeTrackerStatus from '../time/TimeTrackerStatus.svelte';

  const appWindow = getCurrentWindow();
  function minimize() { appWindow.minimize(); }
  function maximize() { appWindow.toggleMaximize(); }
  function closeWindow() {
    if ($settings.closeToTray) {
      appWindow.hide();
    } else {
      appWindow.close();
    }
  }
</script>

<div class="drag-handle-top" data-tauri-drag-region></div>

<div class="titlebar" data-tauri-drag-region>
  <div class="logo-area" data-tauri-drag-region>
    <span class="logo">DT</span>
  </div>
   
  <div class="center-content" data-tauri-drag-region>
    
    {#if $currentView === 'terminal'}
      <TerminalTabs />
      
    {:else if $currentView === 'files'}
      <div class="split-header" data-tauri-drag-region>
        <div class="tabs-section" data-tauri-drag-region>
            <FileTabs />
        </div>
        <div class="drag-spacer" data-tauri-drag-region></div>
        
        <div class="address-section" data-tauri-drag-region>
           <AddressBar />
        </div>
      </div>

    {:else if $currentView === 'editor'}
      <EditorTabs />

    {:else if $currentView === 'planner'}
      <div class="spacer" data-tauri-drag-region>
        <span class="view-title">PLANNER</span>
      </div>

    {:else if $currentView === 'gantt'}
      <div class="spacer" data-tauri-drag-region>
        <span class="view-title">GANTT</span>
      </div>

    {:else}
      <div class="spacer" data-tauri-drag-region>
        <span class="view-title">{$currentView.toUpperCase()}</span>
      </div>
    {/if}

  </div>

  <div class="project-area">
    <TimeTrackerStatus />
    <TeamServerStatus />
    <ProjectSwitcher />
  </div>

  <div class="window-controls">
    <button class="control-btn" on:click={minimize} aria-label="Minimize">
      <svg width="10" height="1" viewBox="0 0 10 1"><path d="M0 0h10v1H0z" fill="currentColor"/></svg>
    </button>
    
    <button class="control-btn" on:click={maximize} aria-label="Maximize">
     <svg width="10" height="10" viewBox="0 0 10 10"><path d="M1 1h8v8H1V1zm1 1v6h6V2H2z" fill="currentColor"/></svg>
    </button>
    
    <button class="control-btn close-btn" on:click={closeWindow} aria-label="Close">
      <svg width="10" height="10" viewBox="0 0 10 10"><path d="M1 0L0 1l4 4-4 4 1 1 4-4 4 4 1-1-4-4 4-4-1-1-4 4-4-4z" fill="currentColor"/></svg>
    </button>
  </div>
</div>

<style>
  .drag-handle-top {
    position: fixed;
    top: 0;
    left: 0;
    width: 100%;
    height: 6px;
    z-index: 9999;
    -webkit-app-region: drag;
    background: transparent;
  }

  .titlebar {
    height: 38px;
    background: var(--bg-header);
    display: flex;
    justify-content: space-between;
    align-items: stretch;
    border-bottom: 1px solid var(--border);
    width: 100%;
    position: relative; 
    z-index: 50; 
    padding-top: 4px;
    box-sizing: border-box;
  }

  .logo-area { 
    display: flex; 
    align-items: center; 
    width: 48px; 
    justify-content: center; 
    flex-shrink: 0; 
    -webkit-app-region: drag;
  }
  .logo { font-weight: bold; color: #3b82f6; }

  .project-area {
    display: flex;
    align-items: center;
    flex-shrink: 0;
    padding: 0 8px;
  }

  .center-content {
    flex: 1;
    display: flex;
    align-items: center;
    min-width: 0;
    overflow: visible; 
    -webkit-app-region: drag;
    padding-right: 10px;
  }

  .split-header {
    display: flex;
    width: 100%;
    height: 100%;
    align-items: center;
  }
  
  .tabs-section {
    flex: 0 1 auto;
    min-width: 150px;
    max-width: 50%;
    height: 100%;
    display: flex;
    align-items: flex-end;
  }
  
  .drag-spacer {
    flex: 0 0 2px;
    height: 100%;
    -webkit-app-region: drag;
  }
  
  .address-section {
    flex: 1;
    height: 100%;
    display: flex;
    align-items: center;
    /* Room for the path box (120px) plus the view and back/forward buttons. */
    min-width: 290px;
    /* .titlebar already has 4px padding-top; 4px at the bottom here balances it,
       so the controls sit centered in the full 38px bar.
       The whole section is a drag region, so the space above and below still drags. */
    padding: 0 0 4px;
  }

  .spacer { width: 100%; display: flex; align-items: center; justify-content: center; }
  /* Centered on the whole window, not on the space between the logo and the buttons on the
     right, which are wider. It's out of the way of dragging the window by it. */
  .view-title {
    position: absolute;
    top: 4px;
    bottom: 0;
    left: 50%;
    transform: translateX(-50%);
    display: flex;
    align-items: center;
    color: #52525b;
    font-size: 12px;
    font-weight: 600;
    user-select: none;
    pointer-events: none;
    white-space: nowrap;
  }
  
  .window-controls { 
    display: flex; 
    -webkit-app-region: no-drag; 
    flex-shrink: 0;
    position: relative;
    z-index: 10000; /* Higher than drag-handle-top */
  }
  
  .control-btn { 
    width: 46px; 
    height: 100%; 
    background: transparent; 
    border: none; 
    color: var(--text-muted); 
    cursor: pointer; 
    display: flex; 
    align-items: center; 
    justify-content: center; 
    -webkit-app-region: no-drag;
  }
  .control-btn:hover { background: var(--hover-bg); color:var(--text-main); }
  .close-btn:hover { background: #ef4444; color: white; }
</style>