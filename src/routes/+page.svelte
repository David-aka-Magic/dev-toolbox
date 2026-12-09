<script lang="ts">
  import { currentView } from '$lib/stores/viewStore';
  import { currentPath as terminalPath } from '$lib/stores/path';
  // Layout Components
  import TitleBar from '../components/layout/TitleBar.svelte';
  import NavBar from '../components/layout/NavBar.svelte';
  import SettingsModal from '../components/layout/SettingsModal.svelte';
  import CommandPalette from '../components/layout/CommandPalette.svelte';
  import ScreenshotShortcut from '../components/layout/ScreenshotShortcut.svelte';

  // The part of the window the tools fill; Ctrl+Alt+S takes a picture of it.
  let viewport = $state<HTMLElement>();

  // Views
  import TerminalView from '../components/terminal/TerminalView.svelte';
  import FileManager from '../components/filesystem/FileManager.svelte';
  import FileNavigator from '../components/filesystem/FileNavigator.svelte';
  import EditorView from '../components/editor/EditorView.svelte';
  import ApiTester from '../components/apitester/ApiTester.svelte';
  import PlannerView from '../components/planner/PlannerView.svelte';
  import GanttView from '../components/gantt/GanttView.svelte';
  import GitView from '../components/git/GitView.svelte';
  import SystemMonitor from '../components/system/SystemMonitor.svelte';
  import DevUtils from '../components/utils/DevUtils.svelte';
  import NoteBoard from '../components/notes/NoteBoard.svelte';
  import SqlView from '../components/sql/SqlView.svelte';
  import VaultView from '../components/vault/VaultView.svelte';
</script>

<SettingsModal />
<CommandPalette />
<ScreenshotShortcut area={viewport} />

<div class="app-container">
  
  <div class="header">
    <TitleBar />
  </div>

  <div class="body-row">
    
    <div class="nav-panel">
      <NavBar />
    </div>

    <div class="main-viewport" bind:this={viewport}>
      <div class="view-layer terminal-layout" style:display={$currentView === 'terminal' ? 'flex' : 'none'}>
        <div class="terminal-area">
          <TerminalView />
        </div>
        <div class="sidebar-panel">
           <!-- Same drive tree as the file manager, but following the terminal's folder -->
           <FileNavigator trackPath={$terminalPath} showRecent={false} />
        </div>
      </div>

      <div class="view-layer files-layout" style:display={$currentView === 'files' ? 'flex' : 'none'}>
        <FileManager />
        <div class="sidebar-panel">
          <FileNavigator />
        </div>
      </div>

      <div class="view-layer" style:display={$currentView === 'editor' ? 'block' : 'none'}>
         <EditorView />
      </div>

      <div class="view-layer" style:display={$currentView === 'api' ? 'block' : 'none'}>
         <ApiTester />
      </div>

      <div class="view-layer" style:display={$currentView === 'sql' ? 'block' : 'none'}>
        <SqlView />
      </div>

      <div class="view-layer" style:display={$currentView === 'planner' ? 'block' : 'none'}>
        <PlannerView />
      </div>

      <div class="view-layer" style:display={$currentView === 'gantt' ? 'block' : 'none'}>
        <GanttView />
      </div>

      <div class="view-layer" style:display={$currentView === 'vault' ? 'block' : 'none'}>
        <VaultView active={$currentView === 'vault'} />
      </div>

      <div class="view-layer" style:display={$currentView === 'notes' ? 'block' : 'none'}>
        <NoteBoard active={$currentView === 'notes'} />
      </div>

      <div class="view-layer" style:display={$currentView === 'git' ? 'block' : 'none'}>
        <GitView />
      </div>

      <div class="view-layer" style:display={$currentView === 'system' ? 'block' : 'none'}>
        <SystemMonitor active={$currentView === 'system'} />
      </div>

      <div class="view-layer" style:display={$currentView === 'utils' ? 'block' : 'none'}>
        <DevUtils />
      </div>
    </div>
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

  .app-container {
    display: flex;
    flex-direction: column;
    height: 100vh;
    width: 100vw;
  }

  .header { 
    flex: 0 0 auto; 
    z-index: 20; 
  }

  .body-row {
    flex: 1;
    display: flex;
    flex-direction: row;
    min-height: 0;
  }

  .nav-panel { 
    flex: 0 0 auto; 
  }

  .main-viewport {
    flex: 1;
    position: relative;
    background: var(--bg-main);
    overflow: hidden;
  }

  .view-layer {
    width: 100%;
    height: 100%;
    position: absolute;
    top: 0;
    left: 0;
  }

  .terminal-layout { 
    flex-direction: row; 
  }

  .files-layout {
    flex-direction: row;
  }

  .terminal-area {
    flex: 1; 
    min-width: 0; 
    height: 100%; 
    position: relative;
  }

  .sidebar-panel {
    flex: 0 0 auto;
    height: 100%;
    border-left: 1px solid var(--border);
    background: var(--bg-panel);
    overflow: hidden;
  }
</style>