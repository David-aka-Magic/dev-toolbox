<script lang="ts">
  // The project's folders: what's in one, with Git's marks, to look around in and open files.
  import { invoke } from '@tauri-apps/api/core';
  import Tile from '../Tile.svelte';
  import type { TileChrome } from '$lib/projects/projectLayout';
  import { activeProject, linkToProject, linksOf } from '$lib/stores/projectStore';
  import { locateFolder, pickFolder } from '$lib/projects/switchProject';
  import { openLinked } from '$lib/projects/projectItems';
  import { openTerminalIn } from '$lib/stores/terminalStore';
  import { openFileInEditor } from '$lib/stores/editorStore';
  import { settings } from '$lib/stores/settingsStore';
  import { DECORATION_LABELS, decorationFor, gitDecorations, refreshGitDecorations, watchFolder } from '$lib/stores/gitDecorationStore';
  import { goTo } from '$lib/commands/goTo';
  import { isSamePath } from '../../filesystem/hooks/fileUtils';

  type Entry = { name: string; path: string; is_dir: boolean; hidden: boolean };

  let { tile, active }: { tile: TileChrome; active: boolean } = $props();

  const folders = $derived(linksOf($activeProject, 'folder'));
  let picked = $state<string | null>(null);
  const root = $derived(folders.find((f) => picked && isSamePath(f.target, picked))?.target ?? (folders.find((f) => f.main) ?? folders[0])?.target ?? null);

  /** The link shown, for when its folder isn't on this computer. */
  const rootLink = $derived(folders.find((f) => root && isSamePath(f.target, root)) ?? null);

  let path = $state<string | null>(null);
  let entries = $state<Entry[]>([]);
  let error = $state('');

  // Back to the top of the folder when another one is picked.
  $effect(() => {
    path = root;
  });

  const nameOf = (p: string) => p.split(/[\\/]/).filter(Boolean).pop() ?? p;

  async function read(folder: string) {
    error = '';
    try {
      const all = await invoke<Entry[]>('read_directory', { path: folder });
      if (path !== folder) return;
      entries = all
        .filter((e) => $settings.fileShowHidden || !e.hidden)
        .sort((a, b) => Number(b.is_dir) - Number(a.is_dir) || a.name.localeCompare(b.name, undefined, { numeric: true, sensitivity: 'base' }));
    } catch (e) {
      entries = [];
      error = String(e);
    }
  }

  $effect(() => {
    if (!path || !active || rootLink?.missing) return;
    read(path);
    const stop = watchFolder(path);
    refreshGitDecorations();
    return stop;
  });

  /** The part of the path below the folder, like "src / lib". */
  const below = $derived(root && path && !isSamePath(root, path) ? path.slice(root.length).split(/[\\/]/).filter(Boolean) : []);

  function up() {
    if (!path || !root || isSamePath(path, root)) return;
    path = path.replace(/[\\/][^\\/]+[\\/]?$/, '');
  }

  function goToPart(i: number) {
    if (!root) return;
    const sep = root.includes('/') ? '/' : '\\';
    path = [root.replace(/[\\/]$/, ''), ...below.slice(0, i + 1)].join(sep);
  }

  async function open(entry: Entry) {
    if (entry.is_dir) {
      path = entry.path;
      return;
    }
    try {
      await openFileInEditor(entry.path, entry.name);
      goTo('editor');
    } catch (e) {
      error = String(e);
    }
  }

  async function addFolder() {
    const project = $activeProject;
    const folder = await pickFolder();
    if (!project || !folder || folders.some((f) => isSamePath(f.target, folder))) return;
    try {
      await linkToProject(project.id, 'folder', folder);
    } catch (e) {
      error = String(e);
    }
  }
</script>

<Tile title="Folder" icon="files" count={folders.length || null} {...tile}>
  {#snippet actions()}
    {#if path && !rootLink?.missing}
      <button class="pt-btn" onclick={() => openLinked('folder', path!)} title="Open it in the File Manager">Files</button>
      <button class="pt-btn" onclick={() => openTerminalIn(path!)} title="Open a terminal here">Terminal</button>
    {/if}
  {/snippet}

  {#if folders.length > 1}
    <div class="pt-tabs">
      {#each folders as folder (folder.id)}
        <button class="pt-tab" class:on={root && isSamePath(root, folder.target)} onclick={() => (picked = folder.target)} title={folder.target}>
          {#if folder.main}<span aria-label="Main folder">★</span>{/if}{nameOf(folder.target)}
        </button>
      {/each}
    </div>
  {/if}

  {#if !root}
    <p class="pt-empty">No folder linked. The main folder is where the terminal, File Manager, Editor and Git start.</p>
  {:else if rootLink?.missing}
    <p class="pt-empty">
      {nameOf(root)} isn't on this computer at {root}.
      <button class="pt-btn" onclick={() => locateFolder(rootLink).catch((e) => (error = String(e)))}>Choose where it is…</button>
    </p>
    {#if error}<p class="pt-error">{error}</p>{/if}
  {:else}
    <div class="crumbs">
      <button class="crumb" onclick={() => (path = root)} title={root}>{nameOf(root)}</button>
      {#each below as part, i (i)}
        <span class="sep">/</span>
        <button class="crumb" onclick={() => goToPart(i)}>{part}</button>
      {/each}
      {#if below.length}
        <span class="grow"></span>
        <button class="pt-btn" onclick={up} aria-label="Up a folder" title="Up a folder">↑</button>
      {/if}
    </div>
    {#if error}<p class="pt-error">{error}</p>{/if}
    <ul class="pt-list">
      {#each entries as entry (entry.path)}
        {@const mark = decorationFor($gitDecorations, entry.path, entry.name)}
        <li class="pt-row">
          <button class="pt-open" onclick={() => open(entry)} title={entry.is_dir ? 'Go into it' : 'Open it in the Editor'}>
            <span class="kind" class:dir={entry.is_dir} aria-hidden="true">{entry.is_dir ? '▸' : '·'}</span>
            <span class="pt-name" class:dir={entry.is_dir}>{entry.name}</span>
            {#if mark}<span class="git {mark}" title={DECORATION_LABELS[mark]}>{mark === 'new' ? 'U' : mark === 'modified' ? 'M' : mark === 'deleted' ? 'D' : '!'}</span>{/if}
          </button>
        </li>
      {:else}
        {#if !error}<li class="pt-empty">It's empty.</li>{/if}
      {/each}
    </ul>
  {/if}

  {#snippet footer()}
    <button class="pt-btn" onclick={addFolder}>+ Link a folder…</button>
  {/snippet}
</Tile>

<style>
  .crumbs {
    display: flex;
    align-items: center;
    gap: 2px;
    margin-bottom: 6px;
    font-size: 12px;
    min-width: 0;
    overflow: hidden;
  }
  .crumb {
    border: none;
    background: transparent;
    color: var(--accent);
    font: inherit;
    padding: 1px 3px;
    cursor: pointer;
    white-space: nowrap;
  }
  .crumb:hover {
    text-decoration: underline;
  }
  .sep {
    color: var(--text-muted);
  }
  .grow {
    flex: 1;
  }
  .kind {
    width: 10px;
    color: var(--text-muted);
    flex: none;
  }
  .kind.dir {
    color: var(--accent);
  }
  .pt-name.dir {
    font-weight: 500;
  }
  .git {
    margin-left: auto;
    font-size: 10.5px;
    font-weight: 700;
    font-family: var(--font-mono, monospace);
  }
  .git.new {
    color: #4ade80;
  }
  .git.modified {
    color: #fbbf24;
  }
  .git.deleted {
    color: #f87171;
  }
  .git.conflict {
    color: #c084fc;
  }
</style>
