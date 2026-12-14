<script lang="ts">
  import { onMount, tick, untrack } from 'svelte';
  import { invoke } from '@tauri-apps/api/core';
  import { listen } from '@tauri-apps/api/event';
  import { getCurrentWebviewWindow } from '@tauri-apps/api/webviewWindow';
  import { openUrl } from '@tauri-apps/plugin-opener';
  import ContextMenu from '../ui/ContextMenu.svelte';
  import Modal from '../ui/Modal.svelte';
  import NotePane from './NotePane.svelte';
  import VaultSidePanel from './VaultSidePanel.svelte';
  import VaultFinder from './VaultFinder.svelte';
  import PictureZoom from './PictureZoom.svelte';
  import VaultHelp from './VaultHelp.svelte';
  import { registerToolCommands } from '$lib/stores/commandStore';
  import FileIcon from '../ui/FileIcon.svelte';
  import { dayOfNote, dayPanelWanted, openDay, pickedDay, today } from '$lib/stores/dailyNoteStore';
  import { openTask, startTaskSync, taskLinkError } from '$lib/stores/vaultTaskLinks';
  import { taskIdFromUrl } from '$lib/utils/taskLinks';
  import {
    GRAPH_TAB, activeTab, appendToNote, closeTab, createNode, createNote, cycleTab, ensureVaultLoaded, loadVault, moveEntry, openNote,
    openNotePath, pictureToMove, pictureToView,
    splitPane, stepHistory, trashEntry, unsplitPane, vaultLayout, vaultNodeToShow, vaultNodes, vaultNotes, vaultRoot,
  } from '$lib/stores/vaultStore';
  import { settings } from '$lib/stores/settingsStore';
  import { fileTabs } from '$lib/stores/fileTabStore';
  import { currentView } from '$lib/stores/viewStore';
  import { filePathFromUrl, pathName } from '$lib/utils/fileLinks';
  import { openWithDoubleClickAction } from '../filesystem/hooks/useFileActions';
  import { confirmAction } from '$lib/utils/confirmDialog';
  import { activeProject, linksOf, projectLinks, toggleProjectLink } from '$lib/stores/projectStore';
  import { putFocusedSelectionOnStickyNote, showStickyNote, stickyIdFromUrl } from '$lib/stores/vaultStickyLinks';
  import { noteName, parentOf, resolveLink } from '$lib/utils/vaultLinks';

  type TreeEntry = { path: string; name: string; isNode: boolean; children: TreeEntry[] };

  const EXPANDED_KEY = 'vault-expanded-nodes';
  const PANEL_KEY = 'vault-side-panel';
  const SECTION_KEY = 'vault-side-section';
  const SECTIONS = ['day', 'outline', 'links', 'tags'] as const;

  let { active = false }: { active?: boolean } = $props();

  // ── The project's nodes ─────────────────────────────────────────────────
  // In a project, its nodes are listed first, and new notes go in its main node.
  const projectNodes = $derived(linksOf($activeProject, 'vault-node').map((l) => l.target).filter((n) => $vaultNodes.includes(n)));

  function showNode(path: string) {
    selectedNode = path;
    const next = new Set(expanded);
    let part = '';
    for (const name of path.split('/')) {
      part = part ? `${part}/${name}` : name;
      next.add(part);
    }
    setExpanded(next);
  }

  // Going into a project selects its main node, once the vault has been read.
  let shownFor: string | null = null;
  $effect(() => {
    const id = $activeProject?.id ?? null;
    const main = $projectLinks.main('vault-node');
    const ready = loaded && (!main || $vaultNodes.includes(main));
    if (!ready || id === shownFor) return;
    shownFor = id;
    if (main) untrack(() => showNode(main));
  });

  // Asked for from elsewhere, like the Project page, once the vault has been read.
  $effect(() => {
    const node = $vaultNodeToShow;
    if (!node || !loaded || !$vaultNodes.includes(node)) return;
    untrack(() => {
      vaultNodeToShow.set(null);
      showNode(node);
    });
  });

  let message = $state('');
  let loaded = $state(false);
  let selectedNode = $state('');
  let expanded = $state<Set<string>>(new Set(JSON.parse(localStorage.getItem(EXPANDED_KEY) ?? '[]')));
  let dragging = $state<string | null>(null);
  let dropTarget = $state<string | null>(null);
  let menu = $state<{ x: number; y: number; path: string; isNode: boolean } | null>(null);
  let prompt = $state<{ title: string; label: string; value: string; onsubmit: (name: string) => Promise<void> } | null>(null);
  let promptError = $state('');
  let finder = $state<{ mode: 'switch' | 'search'; query: string } | null>(null);
  let showHelp = $state(false);
  let panelOpen = $state(localStorage.getItem(PANEL_KEY) !== 'closed');
  let panelSection = $state(SECTIONS.find((name) => name === localStorage.getItem(SECTION_KEY)) ?? 'outline');
  let expandedTag = $state('');
  let splitAt = $state(50);
  let panesBox = $state<HTMLDivElement>();
  let loadedFrom = '';

  const tree = $derived(buildTree($vaultNodes, $vaultNotes.map((note) => note.path)));

  // Blank until first opened, so that nothing appears in Documents until it's wanted.
  $effect(() => {
    const where = $settings.vaultPath;
    if (active && (!loaded || where !== loadedFrom)) {
      loaded = true;
      loadedFrom = where;
      attempt(loadVault);
    }
  });

  startTaskSync();

  $effect(() => {
    localStorage.setItem(SECTION_KEY, panelSection);
  });

  $effect(() => {
    if (!$dayPanelWanted) return;
    dayPanelWanted.set(false);
    panelSection = 'day';
    if (!panelOpen) togglePanel();
  });

  // The side panel follows along to the day of whichever daily note is open.
  $effect(() => {
    const day = $openNotePath && dayOfNote($openNotePath);
    if (day) pickedDay.set(day);
  });

  $effect(() => {
    if (!$taskLinkError) return;
    message = $taskLinkError;
    taskLinkError.set('');
  });

  // Picks up changes made outside the app, such as in another editor.
  $effect(() => {
    if (!active) return;
    const refresh = () => attempt(loadVault);
    window.addEventListener('focus', refresh);
    return () => window.removeEventListener('focus', refresh);
  });

  // Keeps the open note visible in the tree.
  $effect(() => {
    const open = $openNotePath;
    if (!open) return;
    // Only opening a note should do this, not clicking around in the tree afterward.
    untrack(() => {
      const next = new Set(expanded);
      let path = '';
      for (const part of open.split('/').slice(0, -1)) {
        path = path ? `${path}/${part}` : part;
        next.add(path);
      }
      if (next.size !== expanded.size) setExpanded(next);
      selectedNode = parentOf(open);
    });
  });

  function buildTree(nodes: string[], notes: string[]): TreeEntry[] {
    const top: TreeEntry[] = [];
    const byPath = new Map<string, TreeEntry>();
    const place = (entry: TreeEntry) => {
      const parent = byPath.get(parentOf(entry.path));
      (parent ? parent.children : top).push(entry);
    };
    // Shallowest first, so that a node's parent is always there before it is.
    for (const path of [...nodes].sort((a, b) => a.split('/').length - b.split('/').length)) {
      const entry: TreeEntry = { path, name: noteName(path), isNode: true, children: [] };
      byPath.set(path, entry);
      place(entry);
    }
    for (const path of notes) place({ path, name: noteName(path), isNode: false, children: [] });

    const order = (entries: TreeEntry[]) => {
      entries.sort((a, b) => {
        if (a.isNode !== b.isNode) return a.isNode ? -1 : 1;
        // Daily notes have the latest first.
        const bothDays = !a.isNode && dayOfNote(a.path) && dayOfNote(b.path);
        return bothDays ? b.name.localeCompare(a.name) : a.name.localeCompare(b.name);
      });
      entries.forEach((entry) => order(entry.children));
    };
    order(top);
    return top;
  }

  function setExpanded(next: Set<string>) {
    expanded = next;
    localStorage.setItem(EXPANDED_KEY, JSON.stringify([...next]));
  }

  async function attempt(work: () => Promise<unknown>) {
    message = '';
    try {
      await work();
    } catch (e) {
      message = e instanceof Error ? e.message : String(e);
    }
  }

  function clickNode(path: string) {
    selectedNode = path;
    const next = new Set(expanded);
    if (next.has(path)) next.delete(path);
    else next.add(path);
    setExpanded(next);
  }

  // ── Naming things ───────────────────────────────────────────────────────

  function askForName(title: string, label: string, value: string, onsubmit: (name: string) => Promise<void>) {
    promptError = '';
    prompt = { title, label, value, onsubmit };
  }

  async function submitPrompt(e: Event) {
    e.preventDefault();
    if (!prompt) return;
    try {
      await prompt.onsubmit(prompt.value.trim());
      prompt = null;
    } catch (err) {
      promptError = String(err);
    }
  }

  const whereName = (node: string) => (node ? noteName(node) : 'the top of the vault');

  function newNote(node = selectedNode) {
    askForName(`New note in ${whereName(node)}`, 'Name', '', async (name) => {
      await createNote(node, name);
    });
  }

  function newNode(parent = selectedNode) {
    askForName(`New node in ${whereName(parent)}`, 'Name', '', async (name) => {
      const path = await createNode(parent, name);
      selectedNode = path;
      setExpanded(new Set([...expanded, parent].filter(Boolean)));
    });
  }

  function rename(path: string) {
    const isNode = $vaultNodes.includes(path);
    askForName(`Rename ${isNode ? 'node' : 'note'}`, 'Name', noteName(path), async (name) => {
      await moveEntry(path, parentOf(path), name);
    });
  }

  async function remove(path: string) {
    const isNode = $vaultNodes.includes(path);
    const inside = $vaultNotes.filter((note) => note.path.startsWith(`${path}/`)).length;
    if (isNode && (inside || $vaultNodes.some((node) => node.startsWith(`${path}/`)))) {
      const sure = await confirmAction(
        `Delete "${noteName(path)}" and everything in it (${inside} note${inside === 1 ? '' : 's'})? It goes to the Recycle Bin.`,
        { title: 'Delete node', confirm: 'Delete', danger: true },
      );
      if (!sure) return;
    }
    if (selectedNode === path || selectedNode.startsWith(`${path}/`)) selectedNode = parentOf(path);
    attempt(() => trashEntry(path));
  }

  function menuOptions(isNode: boolean, path = '') {
    const project = $activeProject;
    const linked = $projectLinks.has('vault-node', path);
    return [
      ...(isNode
        ? [{ label: 'New note here', action: 'new-note' }, { label: 'New node here', action: 'new-node' }]
        : []),
      ...(isNode && project
        ? [{ label: linked ? `Take out of ${project.name}` : `Add to ${project.name}`, action: 'toggle-project' }]
        : []),
      ...(isNode
        ? []
        : [{ label: 'Open in a new tab', action: 'open-tab' }, { label: 'Open to the side', action: 'open-side' }]),
      { label: 'Rename', action: 'rename' },
      { label: 'Delete', action: 'delete', danger: true },
    ];
  }

  function menuAction(action: string) {
    const target = menu;
    menu = null;
    if (!target) return;
    if (action === 'new-note') newNote(target.path);
    else if (action === 'new-node') newNode(target.path);
    else if (action === 'open-tab') attempt(() => openNote(target.path, null, 'tab'));
    else if (action === 'open-side') attempt(() => openNote(target.path, null, 'side'));
    else if (action === 'rename') rename(target.path);
    else if (action === 'delete') remove(target.path);
    else if (action === 'toggle-project') attempt(() => toggleProjectLink('vault-node', target.path));
  }

  // ── Dragging to move ────────────────────────────────────────────────────

  function canDropOn(node: string): boolean {
    if (dragging === null) return false;
    return parentOf(dragging) !== node && node !== dragging && !node.startsWith(`${dragging}/`);
  }

  function dragOver(e: DragEvent, node: string) {
    if (!canDropOn(node)) return;
    e.preventDefault();
    e.stopPropagation();
    dropTarget = node;
  }

  function drop(e: DragEvent, node: string) {
    if (!canDropOn(node) || dragging === null) return;
    e.preventDefault();
    e.stopPropagation();
    const path = dragging;
    dragging = null;
    dropTarget = null;
    attempt(() => moveEntry(path, node, noteName(path)));
    if (node) setExpanded(new Set([...expanded, node]));
  }

  // ── Following links ─────────────────────────────────────────────────────

  function followLink(target: string, from: string, toTheSide: boolean) {
    const paths = $vaultNotes.map((note) => note.path);
    const result = resolveLink(target, from, paths);
    const where = toTheSide ? 'side' : 'current';
    if (result.status === 'ok') {
      attempt(() => openNote(result.path, null, where));
    } else if (result.status === 'ambiguous') {
      finder = { mode: 'switch', query: noteName(target) };
    } else {
      // A link to a note that doesn't exist yet makes the note, like in Obsidian.
      const clean = target.trim().replace(/\\/g, '/').replace(/\.md$/i, '');
      const hasPath = clean.includes('/');
      attempt(() => createNote(hasPath ? parentOf(clean) : parentOf(from), noteName(clean), where));
    }
  }

  /** A folder opens in the File Manager and a file opens as it does from there. */
  async function openLinkedPath(path: string) {
    const [kind] = await invoke<string[]>('vault_path_kinds', { paths: [path] });
    if (kind === 'missing') throw new Error(`Couldn't find ${path}`);
    if (kind === 'dir') {
      fileTabs.updateActivePath(path);
      currentView.set('files');
    } else {
      await openWithDoubleClickAction({ path, name: pathName(path), is_dir: false });
    }
  }

  /**
   * A link followed from a sticky note. Unlike a link in a note, one that doesn't lead
   * anywhere doesn't make a note: it may be meant for a vault that isn't the open one.
   */
  async function openFromSticky(target: string) {
    $currentView = 'vault';
    const win = getCurrentWebviewWindow();
    Promise.all([win.show(), win.unminimize(), win.setFocus()]).catch((e) => console.error('Could not show the Vault:', e));
    await attempt(async () => {
      await ensureVaultLoaded();
      const result = resolveLink(target, '', $vaultNotes.map((note) => note.path));
      if (result.status === 'ok') await openNote(result.path, null, 'tab');
      else finder = { mode: 'switch', query: noteName(target) };
    });
  }

  onMount(() => {
    const listening = listen<string>('sticky-notes://open-vault-link', (e) => openFromSticky(e.payload));
    return () => {
      listening.then((stop) => stop());
    };
  });

  function followUrl(url: string) {
    const stickyId = stickyIdFromUrl(url);
    if (stickyId) {
      attempt(() => showStickyNote(stickyId));
      return;
    }
    const taskId = taskIdFromUrl(url);
    if (taskId) {
      attempt(() => openTask(taskId));
      return;
    }
    const path = filePathFromUrl(url);
    if (path) {
      attempt(() => openLinkedPath(path));
    } else if (/^https?:\/\//i.test(url.replace(/^</, ''))) {
      attempt(() => openUrl(url.replace(/^<(.*)>$/, '$1')));
    } else {
      message = `Only web links and links to files or folders can be opened from a note: ${url}`;
    }
  }

  function showTag(tag: string) {
    panelOpen = true;
    panelSection = 'tags';
    expandedTag = tag;
  }

  function togglePanel() {
    panelOpen = !panelOpen;
    localStorage.setItem(PANEL_KEY, panelOpen ? 'open' : 'closed');
  }

  function startResize(e: PointerEvent) {
    const handle = e.currentTarget as HTMLElement;
    handle.setPointerCapture(e.pointerId);
    const move = (event: PointerEvent) => {
      if (!panesBox) return;
      const box = panesBox.getBoundingClientRect();
      splitAt = Math.min(80, Math.max(20, ((event.clientX - box.left) / box.width) * 100));
    };
    const stop = () => {
      handle.removeEventListener('pointermove', move);
      handle.removeEventListener('pointerup', stop);
    };
    handle.addEventListener('pointermove', move);
    handle.addEventListener('pointerup', stop);
  }

  function pickFromFinder(path: string, line: number | null) {
    finder = null;
    const moving = $pictureToMove;
    if (moving) {
      pictureToMove.set(null);
      attempt(() => movePictureTo(moving, path));
      return;
    }
    attempt(() => openNote(path, line, 'tab'));
  }

  // "Move to note…" on a picture: pick the note, and it goes on the end of that one.
  $effect(() => {
    if ($pictureToMove) untrack(() => (finder = { mode: 'switch', query: '' }));
  });

  function closeFinder() {
    finder = null;
    pictureToMove.set(null);
  }

  let notice = $state('');
  let noticeTimer: ReturnType<typeof setTimeout> | undefined;

  async function movePictureTo(moving: { note: string; text: string; remove: () => boolean }, target: string) {
    if (target === moving.note) throw new Error(`The picture is already in ${noteName(target)}.`);
    // Added first, so it's never in neither note if something goes wrong.
    await appendToNote(target, moving.text);
    if (!moving.remove()) {
      throw new Error(`The picture was added to ${noteName(target)}, but couldn't be taken out of ${noteName(moving.note)}. Delete it there by hand.`);
    }
    notice = `Picture moved to ${noteName(target)}`;
    clearTimeout(noticeTimer);
    noticeTimer = setTimeout(() => (notice = ''), 4000);
  }

  function closeCurrentTab() {
    const pane = $vaultLayout.panes.find((candidate) => candidate.id === $vaultLayout.focused);
    const tab = pane && activeTab(pane);
    if (pane && tab) attempt(() => closeTab(pane.id, tab.id));
  }

  async function onkeydown(e: KeyboardEvent) {
    if (!active || prompt || finder || showHelp || $pictureToView) return;
    const ctrl = e.ctrlKey || e.metaKey;
    const key = e.key.toLowerCase();
    if (ctrl && e.shiftKey && key === 'f') {
      e.preventDefault();
      e.stopPropagation();
      finder = { mode: 'search', query: '' };
    } else if (ctrl && !e.shiftKey && key === 'o') {
      e.preventDefault();
      e.stopPropagation();
      finder = { mode: 'switch', query: '' };
    } else if (ctrl && !e.shiftKey && key === 'n') {
      e.preventDefault();
      e.stopPropagation();
      newNote();
    } else if (ctrl && !e.shiftKey && !e.altKey && key === 'd') {
      e.preventDefault();
      e.stopPropagation();
      attempt(() => openDay($today));
    } else if (ctrl && !e.shiftKey && key === 'g') {
      e.preventDefault();
      e.stopPropagation();
      attempt(() => openNote(GRAPH_TAB, null, 'tab'));
    } else if (ctrl && !e.shiftKey && key === 'w') {
      e.preventDefault();
      e.stopPropagation();
      closeCurrentTab();
    } else if (ctrl && e.key === 'Tab') {
      e.preventDefault();
      e.stopPropagation();
      cycleTab(e.shiftKey ? -1 : 1);
    } else if (ctrl && !e.shiftKey && e.key === '\\') {
      e.preventDefault();
      e.stopPropagation();
      attempt($vaultLayout.panes.length > 1 ? unsplitPane : splitPane);
    } else if (e.altKey && (e.key === 'ArrowLeft' || e.key === 'ArrowRight')) {
      e.preventDefault();
      e.stopPropagation();
      attempt(() => stepHistory(e.key === 'ArrowLeft' ? -1 : 1));
    }
  }

  $effect(() =>
    registerToolCommands('vault', [
      { id: 'vault:new-note', title: 'New note', group: 'Vault', keywords: 'create page', shortcut: 'Ctrl+N', anywhere: true, run: () => newNote() },
      { id: 'vault:go-to', title: 'Go to a note', group: 'Vault', keywords: 'find open switch', shortcut: 'Ctrl+O', anywhere: true, run: () => { finder = { mode: 'switch', query: '' }; } },
      { id: 'vault:search', title: 'Search notes', group: 'Vault', keywords: 'find text', shortcut: 'Ctrl+Shift+F', anywhere: true, run: () => { finder = { mode: 'search', query: '' }; } },
      { id: 'vault:graph', title: 'Graph view', group: 'Vault', keywords: 'map links', shortcut: 'Ctrl+G', anywhere: true, run: () => attempt(() => openNote(GRAPH_TAB, null, 'tab')) },
      { id: 'vault:split', title: 'Split or unsplit panes', group: 'Vault', keywords: 'side by side', shortcut: 'Ctrl+\\', run: () => attempt($vaultLayout.panes.length > 1 ? unsplitPane : splitPane) },
      { id: 'vault:close-tab', title: 'Close tab', group: 'Vault', shortcut: 'Ctrl+W', run: () => closeCurrentTab() },
      { id: 'vault:to-sticky', title: 'Put selection on a sticky note', group: 'Vault', keywords: 'code command block copy', run: () => putFocusedSelectionOnStickyNote() },
      { id: 'vault:help', title: 'Vault help', group: 'Vault', keywords: 'markdown', run: () => { showHelp = true; } },
    ]),
  );

  // Waits for the name box to exist before putting the cursor in it.
function focusOnMount(input: HTMLInputElement) {
    tick().then(() => {
      input.focus();
      input.select();
    });
  }
</script>

<svelte:window onkeydowncapture={onkeydown} />

{#snippet rows(entries: TreeEntry[], depth: number)}
  {#each entries as entry (entry.path)}
    {#if entry.isNode}
      <button
        class="row node"
        class:selected={selectedNode === entry.path}
        class:in-project={$projectLinks.has('vault-node', entry.path)}
        class:drop-target={dropTarget === entry.path}
        style:padding-left="{10 + depth * 14}px"
        draggable="true"
        title={entry.path}
        onclick={() => clickNode(entry.path)}
        oncontextmenu={(e) => { e.preventDefault(); menu = { x: e.clientX, y: e.clientY, path: entry.path, isNode: true }; }}
        ondragstart={(e) => { dragging = entry.path; e.dataTransfer?.setData('text/plain', entry.path); }}
        ondragend={() => { dragging = null; dropTarget = null; }}
        ondragover={(e) => dragOver(e, entry.path)}
        ondrop={(e) => drop(e, entry.path)}
      >
        <svg class="arrow" class:open={expanded.has(entry.path)} viewBox="0 0 12 12" aria-hidden="true"><path d="M4.5 2.5 8 6 4.5 9.5" /></svg>
        <FileIcon name={entry.name} isDir open={expanded.has(entry.path)} />
        <span class="row-name">{entry.name}</span>
      </button>
      {#if expanded.has(entry.path)}
        <div class="children" style:--guide-x="{16 + depth * 14}px">
          {@render rows(entry.children, depth + 1)}
        </div>
      {/if}
    {:else}
      <button
        class="row note"
        class:open={$openNotePath === entry.path}
        style:padding-left="{26 + depth * 14}px"
        draggable="true"
        title={entry.path}
        onclick={() => attempt(() => openNote(entry.path, null, 'tab'))}
        oncontextmenu={(e) => { e.preventDefault(); menu = { x: e.clientX, y: e.clientY, path: entry.path, isNode: false }; }}
        ondragstart={(e) => { dragging = entry.path; e.dataTransfer?.setData('text/plain', entry.path); }}
        ondragend={() => { dragging = null; dropTarget = null; }}
      >
        <FileIcon name="note.md" />
        <span class="row-name">{entry.name}</span>
      </button>
    {/if}
  {/each}
{/snippet}

<div class="vault">
  <aside>
    <div class="side-actions">
      <button onclick={() => newNote()} title="New note (Ctrl+N)">New note</button>
      <button onclick={() => newNode()}>New node</button>
      <button class="help-button" onclick={() => (showHelp = true)} title="Markdown and Vault help" aria-label="Markdown and Vault help">?</button>
    </div>
    <button class="find" onclick={() => attempt(() => openDay($today))}>Today's note <kbd>Ctrl+D</kbd></button>
    <button class="find" onclick={() => (finder = { mode: 'switch', query: '' })}>Go to a note <kbd>Ctrl+O</kbd></button>
    <button class="find" onclick={() => (finder = { mode: 'search', query: '' })}>Search notes <kbd>Ctrl+Shift+F</kbd></button>
    <button class="find" onclick={() => attempt(() => openNote(GRAPH_TAB, null, 'tab'))}>Graph view <kbd>Ctrl+G</kbd></button>
    {#if $activeProject && projectNodes.length}
      <div class="project-nodes">
        <span class="project-nodes-title">In {$activeProject.name}</span>
        {#each projectNodes as node (node)}
          <button class="find" class:current={selectedNode === node} onclick={() => showNode(node)} title={node}>
            <FileIcon name={noteName(node)} isDir />
            <span class="row-name">{node}</span>
          </button>
        {/each}
      </div>
    {/if}
    <div
      class="tree"
      class:drop-target={dropTarget === ''}
      role="tree"
      tabindex="-1"
      ondragover={(e) => dragOver(e, '')}
      ondrop={(e) => drop(e, '')}
      onclick={(e) => { if (e.target === e.currentTarget) selectedNode = ''; }}
      onkeydown={() => {}}
    >
      {@render rows(tree, 0)}
      {#if loaded && !tree.length}
        <p class="empty">Nothing here yet. Your notes will be kept in {$vaultRoot}.</p>
      {/if}
    </div>
  </aside>

  <main>
    {#if message}<pre class="message" role="alert">{message}</pre>{/if}
    {#if notice && !message}<div class="notice" role="status">{notice}</div>{/if}
    <div class="panes" bind:this={panesBox}>
      {#each $vaultLayout.panes as pane, i (pane.id)}
        {#if i > 0}
          <div class="divider" role="separator" aria-orientation="vertical" onpointerdown={startResize}></div>
        {/if}
        <div class="pane-box" style:flex-basis={$vaultLayout.panes.length > 1 ? `${i === 0 ? splitAt : 100 - splitAt}%` : '100%'}>
          <NotePane
            {pane}
            focused={pane.id === $vaultLayout.focused}
            {active}
            blocked={!!prompt || !!finder || showHelp || !!$pictureToView}
            last={i === $vaultLayout.panes.length - 1}
            {panelOpen}
            {attempt}
            onerror={(text) => (message = text)}
            onlink={followLink}
            onurl={followUrl}
            ontag={showTag}
            ontogglepanel={togglePanel}
          />
        </div>
      {/each}
    </div>
  </main>

  {#if panelOpen}
    <VaultSidePanel bind:section={panelSection} bind:expandedTag {active} {attempt} />
  {/if}

  {#if $pictureToView}
    <PictureZoom src={$pictureToView.src} name={$pictureToView.name} onclose={() => pictureToView.set(null)} />
  {/if}

  {#if finder}
    <VaultFinder
      mode={finder.mode}
      initialQuery={finder.query}
      placeholder={$pictureToMove ? 'Move the picture to…' : ''}
      onpick={pickFromFinder}
      onclose={closeFinder}
    />
  {/if}
</div>

<VaultHelp open={showHelp} onclose={() => (showHelp = false)} />

{#if menu}
  {#key menu}
    <ContextMenu
      x={menu.x}
      y={menu.y}
      options={menuOptions(menu.isNode, menu.path)}
      targetFile={menu.path}
      onclose={() => (menu = null)}
      onclick={menuAction}
    />
  {/key}
{/if}

<Modal open={!!prompt} title={prompt?.title ?? ''} width="380px" on:close={() => (prompt = null)}>
  {#if prompt}
    <form class="name-form" onsubmit={submitPrompt}>
      <label>
        {prompt.label}
        <input bind:value={prompt.value} use:focusOnMount spellcheck="false" required />
      </label>
      {#if promptError}<p class="prompt-error" role="alert">{promptError}</p>{/if}
      <div class="form-buttons">
        <button type="button" onclick={() => (prompt = null)}>Cancel</button>
        <button type="submit" class="primary">OK</button>
      </div>
    </form>
  {/if}
</Modal>

<style>
  .vault { position: relative; display: flex; height: 100%; }
  button { color: var(--text-main); cursor: pointer; font-size: 12px; }
  aside {
    flex: 0 0 250px;
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 10px 10px 0;
    box-sizing: border-box;
    background: var(--bg-panel);
    border-right: 1px solid var(--border);
    min-height: 0;
    user-select: none;
  }
  .side-actions { display: flex; gap: 6px; }
  .side-actions button {
    flex: 1;
    padding: 5px 6px;
    background: var(--bg-input);
    border: 1px solid var(--border);
    border-radius: 4px;
  }
  .side-actions button:hover { border-color: var(--border-focus); }
  .side-actions .help-button { flex: none; width: 28px; padding: 5px 0; font-weight: 700; }
  .find {
    display: flex;
    justify-content: space-between;
    align-items: center;
    padding: 5px 8px;
    background: none;
    border: 1px solid transparent;
    border-radius: 4px;
    color: var(--text-muted);
  }
  .find:hover { background: var(--hover-bg); }
  kbd { font-family: inherit; font-size: 10px; opacity: 0.8; }
  .tree { flex: 1; min-height: 0; overflow-y: auto; margin: 4px -10px 0; padding-bottom: 20px; }
  .tree.drop-target { box-shadow: inset 0 0 0 1px var(--border-focus); }
  .row {
    display: flex;
    align-items: center;
    gap: 4px;
    width: 100%;
    padding: 3px 10px;
    background: none;
    border: none;
    text-align: left;
    font-size: 13px;
  }
  .row:hover { background: var(--hover-bg); }
  .row.selected { background: var(--hover-bg); }
  .row.open { background: var(--selection); }
  .row.drop-target { box-shadow: inset 0 0 0 1px var(--border-focus); }
  .row.node { font-weight: 600; }
  .row-name { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .arrow {
    flex: none;
    width: 12px;
    height: 12px;
    fill: none;
    stroke: var(--text-muted);
    stroke-width: 1.3;
    stroke-linecap: round;
    stroke-linejoin: round;
    transition: transform 0.15s;
  }
  .arrow.open { transform: rotate(90deg); }
  /* The line showing what's in this node */
  .children { position: relative; }
  .children::before {
    content: '';
    position: absolute;
    top: 0;
    bottom: 0;
    left: var(--guide-x);
    width: 1px;
    background: color-mix(in srgb, var(--text-muted) 35%, transparent);
    pointer-events: none;
  }
  .empty { padding: 10px 12px; margin: 0; color: var(--text-muted); font-size: 12px; overflow-wrap: anywhere; }

  main { flex: 1; min-width: 0; display: flex; flex-direction: column; }
  .notice {
    padding: 8px 14px;
    background: rgba(34, 197, 94, 0.12);
    color: #4ade80;
    font-size: 12px;
  }
  .message {
    margin: 0;
    padding: 8px 14px;
    background: rgba(239, 68, 68, 0.12);
    color: #f87171;
    font-size: 12px;
    white-space: pre-wrap;
  }
  .panes { flex: 1; min-height: 0; display: flex; }
  .pane-box { flex: 1 1 0; min-width: 0; min-height: 0; }
  .divider { flex: none; width: 5px; margin: 0 -2px; z-index: 1; cursor: col-resize; position: relative; }
  .divider::after { content: ''; position: absolute; left: 2px; top: 0; bottom: 0; width: 1px; background: var(--border); }
  .divider:hover::after { background: var(--border-focus); width: 2px; }

  .name-form { display: flex; flex-direction: column; gap: 12px; }
  .name-form label { display: flex; flex-direction: column; gap: 4px; font-size: 12px; color: var(--text-muted); }
  .name-form input {
    padding: 7px 8px;
    background: var(--bg-input);
    color: var(--text-main);
    border: 1px solid var(--border);
    border-radius: 4px;
    font-size: 13px;
    outline: none;
  }
  .name-form input:focus { border-color: var(--border-focus); }
  .prompt-error { margin: 0; color: #f87171; font-size: 12px; }
  .form-buttons { display: flex; justify-content: flex-end; gap: 8px; }
  .form-buttons button {
    padding: 6px 14px;
    background: var(--bg-input);
    border: 1px solid var(--border);
    border-radius: 4px;
    font-size: 13px;
  }
  .form-buttons .primary { background: var(--border-focus); border-color: var(--border-focus); color: var(--accent-text); }
  /* The active project's nodes, above the tree. */
  .project-nodes {
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 6px 0;
    border-top: 1px solid var(--border);
  }
  .project-nodes-title {
    padding: 2px 10px;
    font-size: 11px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--text-muted);
  }
  .project-nodes .find {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .project-nodes .find.current {
    background: var(--selection);
  }
  .row.node.in-project .row-name::after {
    content: '';
    display: inline-block;
    width: 6px;
    height: 6px;
    margin-left: 6px;
    border-radius: 50%;
    background: var(--border-focus);
    vertical-align: middle;
  }
</style>
