<script lang="ts">
  import { onMount, type Component } from 'svelte';
  import { invoke } from '@tauri-apps/api/core';
  import { currentView } from '$lib/stores/viewStore';
  import { currentPath as terminalPath } from '$lib/stores/path';
  import { isSettingsOpen } from '$lib/stores/settingsStore';
  import { saveBackground } from '$lib/stores/theme';
  import { reportRestore } from '$lib/services/dataBackup';
  import { watchTeamServer } from '$lib/stores/teamServerStore';
  import { watchTimeTracker } from '$lib/stores/timeTrackerStore';
  // Layout Components
  import TitleBar from '../components/layout/TitleBar.svelte';
  import NavBar from '../components/layout/NavBar.svelte';
  import CommandPalette from '../components/layout/CommandPalette.svelte';
  import ProjectEditor from '../components/layout/ProjectEditor.svelte';
  import SetupWizard from '../components/layout/SetupWizard.svelte';
  import ScreenshotShortcut from '../components/layout/ScreenshotShortcut.svelte';
  // The terminal is what the app opens on
  import TerminalView from '../components/terminal/TerminalView.svelte';
  import FileNavigator from '../components/filesystem/FileNavigator.svelte';
  import NoticeBox from '../components/layout/NoticeBox.svelte';
  import OpenWith from '../components/filesystem/OpenWith.svelte';
  import IdlePrompt from '../components/time/IdlePrompt.svelte';

  // The part of the window the tools fill; Ctrl+Alt+S takes a picture of it.
  let viewport = $state<HTMLElement>();

  // Everything else is loaded once the window is up, so that the app opens right away.
  // All of it does get loaded, even tools that are never opened: the Planner's reminders,
  // links between sticky notes and the Vault, and the tools' shortcuts depend on it. Those
  // others rely on come first. A tool that's opened before its turn jumps the queue.
  type Part = Component<{ active?: boolean }>;
  const parts: Record<string, () => Promise<{ default: unknown }>> = {
    project: () => import('../components/project/ProjectView.svelte'),
    notes: () => import('../components/notes/NoteBoard.svelte'),
    vault: () => import('../components/vault/VaultView.svelte'),
    files: () => import('../components/filesystem/FilesView.svelte'),
    planner: () => import('../components/planner/PlannerView.svelte'),
    time: () => import('../components/time/TimeTrackerView.svelte'),
    settings: () => import('../components/layout/SettingsModal.svelte'),
    editor: () => import('../components/editor/EditorView.svelte'),
    git: () => import('../components/git/GitView.svelte'),
    gantt: () => import('../components/gantt/GanttView.svelte'),
    snippets: () => import('../components/snippets/SnippetsView.svelte'),
    api: () => import('../components/apitester/ApiTester.svelte'),
    sql: () => import('../components/sql/SqlView.svelte'),
    docker: () => import('../components/docker/DockerView.svelte'),
    system: () => import('../components/system/SystemMonitor.svelte'),
    utils: () => import('../components/utils/DevUtils.svelte'),
  };
  const TOOLS = Object.keys(parts).filter((id) => id !== 'settings');

  let loaded = $state.raw<Record<string, Part>>({});
  const SettingsModal = $derived(loaded.settings);

  async function load(id: string) {
    if (loaded[id] || !parts[id]) return;
    try {
      const part = (await parts[id]()).default as Part;
      if (!loaded[id]) loaded = { ...loaded, [id]: part };
    } catch (e) {
      console.error(`Could not load ${id}:`, e);
    }
  }

  $effect(() => {
    load($currentView);
  });
  $effect(() => {
    if ($isSettingsOpen) load('settings');
  });

  /** Waits for a quiet moment, so that typing in the terminal isn't held up. */
  const quiet = () => new Promise<void>((done) => requestIdleCallback(() => done(), { timeout: 1000 }));

  onMount(() => {
    // Only there to cover the time before the theme's own styles are in place.
    document.documentElement.style.removeProperty('background');
    saveBackground();
    reportRestore().catch((e) => console.error('Could not say what the restore did:', e));
    const stopTeamServer = watchTeamServer();
    const stopTimeTracker = watchTimeTracker();

    let gone = false;
    const timer = setTimeout(async () => {
      invoke('restore_floating_sticky_notes').catch((e) => console.error('Could not reopen sticky notes:', e));
      for (const id of Object.keys(parts)) {
        await quiet();
        if (gone) return;
        await load(id);
      }
    }, 200);
    return () => {
      gone = true;
      clearTimeout(timer);
      stopTeamServer();
      stopTimeTracker();
    };
  });
</script>

{#if SettingsModal}
  <SettingsModal />
{/if}
<SetupWizard />
<CommandPalette />
<ProjectEditor />
<OpenWith />
<NoticeBox />
<IdlePrompt />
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
      <!-- The command palette puts the focus in a tool it goes to, so that Tab carries on from there. -->
      <div class="view-layer terminal-layout" data-view="terminal" tabindex="-1" style:display={$currentView === 'terminal' ? 'flex' : 'none'}>
        <div class="terminal-area">
          <TerminalView />
        </div>
        <div class="sidebar-panel">
           <!-- Same drive tree as the file manager, but following the terminal's folder, and with saved commands -->
           <FileNavigator trackPath={$terminalPath} below="commands" />
        </div>
      </div>

      {#each TOOLS as id (id)}
        {@const Tool = loaded[id]}
        <div class="view-layer" data-view={id} tabindex="-1" style:display={$currentView === id ? 'block' : 'none'}>
          {#if Tool}
            <Tool active={$currentView === id} />
          {/if}
        </div>
      {/each}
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

  .view-layer:focus { outline: none; }

  .terminal-layout { 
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