<script lang="ts">
  import { invoke } from '@tauri-apps/api/core';
  import { open as openDialog } from '@tauri-apps/plugin-dialog';
  import { onMount, untrack } from 'svelte';
  import { currentView } from '$lib/stores/viewStore';
  import { activeTab, fileTabs } from '$lib/stores/fileTabStore';
  import { gitTarget } from '$lib/stores/gitStore';
  import { canOpenInEditor, openInEditor } from '../filesystem/hooks/useFileActions';
  import { markSeen } from '$lib/stores/gitDecorationStore';

  // ---- Types (match src-tauri/src/git.rs) ---------------------------------
  interface FileChange {
    path: string;
    orig_path: string | null;
    index: string;
    worktree: string;
    untracked: boolean;
    conflicted: boolean;
    added: number | null;
    removed: number | null;
    staged_added: number | null;
    staged_removed: number | null;
  }
  interface Status {
    is_repo: boolean;
    root: string;
    branch: string | null;
    upstream: string | null;
    ahead: number;
    behind: number;
    files: FileChange[];
    truncated: boolean;
  }
  interface Diff {
    text: string;
    binary: boolean;
    truncated: boolean;
  }
  type Group = 'conflicts' | 'staged' | 'changes' | 'untracked';
  interface Row {
    key: string;
    group: Group;
    file: FileChange;
    letter: string;
    added: number | null;
    removed: number | null;
  }
  interface DiffLine {
    kind: 'add' | 'del' | 'ctx' | 'hunk' | 'meta' | 'note';
    text: string;
    old?: number;
    new?: number;
  }

  const GROUPS: { id: Group; label: string }[] = [
    { id: 'conflicts', label: 'Merge conflicts' },
    { id: 'staged', label: 'Staged' },
    { id: 'changes', label: 'Changes' },
    { id: 'untracked', label: 'Untracked' },
  ];
  const LETTER_NAMES: Record<string, string> = {
    M: 'Modified',
    A: 'Added',
    D: 'Deleted',
    R: 'Renamed',
    C: 'Copied',
    T: 'Type changed',
    U: 'Untracked',
    '!': 'Conflict',
  };
  /** Refresh this often while the panel is on screen and the window has focus. */
  const REFRESH_MS = 5000;
  /** Diffs longer than this show a "Show all" button instead of rendering everything. */
  const MAX_LINES = 3000;

  // ---- State ----------------------------------------------------------------
  let status = $state<Status | null>(null);
  let error = $state<string | null>(null);
  let loading = $state(false);
  let selectedKey = $state<string | null>(null);
  let collapsed = $state<Record<Group, boolean>>({
    conflicts: false,
    staged: false,
    changes: false,
    untracked: false,
  });

  let diff = $state<Diff | null>(null);
  let diffError = $state<string | null>(null);
  let showAllLines = $state(false);

  let visible = $derived($currentView === 'git');
  let targetPath = $derived($gitTarget.follow ? ($activeTab?.path ?? '') : $gitTarget.path);

  let rows = $derived.by(() => {
    const out: Row[] = [];
    if (!status?.is_repo) return out;
    for (const f of status.files) {
      if (f.conflicted) {
        out.push(makeRow('conflicts', f, '!', f.added, f.removed));
        continue;
      }
      if (f.untracked) {
        out.push(makeRow('untracked', f, 'U', null, null));
        continue;
      }
      if (f.index !== '.') out.push(makeRow('staged', f, f.index, f.staged_added, f.staged_removed));
      if (f.worktree !== '.') out.push(makeRow('changes', f, f.worktree, f.added, f.removed));
    }
    return out;
  });

  let rowsByGroup = $derived.by(() => {
    const m: Record<Group, Row[]> = { conflicts: [], staged: [], changes: [], untracked: [] };
    for (const r of rows) m[r.group].push(r);
    return m;
  });

  let selectedRow = $derived(rows.find((r) => r.key === selectedKey) ?? null);
  let diffLines = $derived(diff ? parseDiff(diff.text) : []);
  let shownLines = $derived(showAllLines ? diffLines : diffLines.slice(0, MAX_LINES));
  let repoName = $derived(status?.root ? status.root.split(/[\\/]/).filter(Boolean).pop() ?? status.root : '');

  function makeRow(group: Group, file: FileChange, letter: string, added: number | null, removed: number | null): Row {
    return { key: `${group}:${file.path}`, group, file, letter, added, removed };
  }

  // ---- Loading --------------------------------------------------------------
  let statusRun = 0;
  let statusInFlight = false;

  /**
   * `force`: start even if a refresh is still running (the folder changed). Timed
   * refreshes skip instead, so a slow repository never gets a queue of git calls.
   */
  async function refresh(force = true) {
    const path = targetPath;
    if (!path) {
      status = null;
      return;
    }
    if (statusInFlight && !force) return;
    const run = ++statusRun;
    statusInFlight = true;
    loading = true;
    try {
      const s = await invoke<Status>('git_status', { path });
      if (run !== statusRun) return;
      status = s;
      error = null;
    } catch (e) {
      if (run !== statusRun) return;
      error = String(e);
      status = null;
    } finally {
      if (run === statusRun) {
        loading = false;
        statusInFlight = false;
      }
    }
  }

  let diffRun = 0;

  async function loadDiff(row: Row, root: string) {
    const run = ++diffRun;
    try {
      const d = await invoke<Diff>('git_diff', {
        root,
        file: row.file.path,
        staged: row.group === 'staged',
        untracked: row.group === 'untracked',
      });
      if (run !== diffRun) return;
      diffError = null;
      // Keep the old object when nothing changed, so the view (and scroll) stay put
      // during background refreshes.
      if (!diff || diff.text !== d.text || diff.truncated !== d.truncated) diff = d;
    } catch (e) {
      if (run !== diffRun) return;
      diffError = String(e);
      diff = null;
    }
  }

  // Refresh when the panel is shown or the folder changes.
  $effect(() => {
    targetPath;
    if (visible) untrack(() => refresh(true));
  });

  // Keep a valid selection: if the selected file is gone, pick the first one.
  $effect(() => {
    const list = rows;
    untrack(() => {
      if (!list.some((r) => r.key === selectedKey)) {
        select(list[0]?.key ?? null);
      }
    });
  });

  // (Re)load the diff whenever the selection or the status changes.
  $effect(() => {
    const row = selectedRow;
    const root = status?.root;
    if (!row || !root || !visible || isFolder(row)) return;
    untrack(() => loadDiff(row, root));
  });

  onMount(() => {
    const onFocus = () => {
      if (visible) refresh(false);
    };
    window.addEventListener('focus', onFocus);
    const timer = window.setInterval(() => {
      if (visible && !document.hidden && document.hasFocus()) refresh(false);
    }, REFRESH_MS);
    return () => {
      window.removeEventListener('focus', onFocus);
      clearInterval(timer);
    };
  });

  // ---- Actions --------------------------------------------------------------
  function select(key: string | null) {
    if (key === selectedKey) return;
    selectedKey = key;
    diff = null;
    diffError = null;
    showAllLines = false;
  }

  /** You picked this file to look at its diff: clear its dot in the File Manager. */
  function pick(row: Row) {
    select(row.key);
    if (status) markSeen([absPath(row.file.path)]);
  }

  function markAllSeen() {
    if (status?.root) markSeen([status.root]);
  }

  function absPath(rel: string) {
    return `${status!.root}\\${rel.replace(/\//g, '\\')}`;
  }

  /** Untracked folders are listed as one "folder/" entry, like plain `git status`. */
  function isFolder(row: Row) {
    return row.file.path.endsWith('/');
  }

  function baseName(p: string) {
    const trimmed = p.endsWith('/') ? p.slice(0, -1) : p;
    const i = trimmed.lastIndexOf('/');
    const name = i >= 0 ? trimmed.slice(i + 1) : trimmed;
    return p.endsWith('/') ? `${name}/` : name;
  }

  function dirName(p: string) {
    const trimmed = p.endsWith('/') ? p.slice(0, -1) : p;
    const i = trimmed.lastIndexOf('/');
    return i >= 0 ? trimmed.slice(0, i) : '';
  }

  function canOpen(row: Row) {
    return row.letter !== 'D' && !isFolder(row);
  }

  // Files the editor can't open, by path. Checked when a row is pointed at, which is when
  // its buttons show, since there can be thousands of rows.
  let notText = $state<Record<string, boolean>>({});

  async function checkText(row: Row) {
    if (!status || !canOpen(row)) return;
    const path = absPath(row.file.path);
    notText[path] = !(await canOpenInEditor({ path, name: baseName(row.file.path) }));
  }

  function openRow(row: Row) {
    if (!status || !canOpen(row)) return;
    openInEditor({ path: absPath(row.file.path), name: baseName(row.file.path) });
  }

  function revealRow(row: Row) {
    if (!status) return;
    // For an untracked folder, open the folder itself; otherwise the file's folder.
    const dir = isFolder(row) ? row.file.path.slice(0, -1) : dirName(row.file.path);
    const folder = dir ? absPath(dir) : status.root;
    fileTabs.updateActivePath(folder);
    currentView.set('files');
  }

  async function chooseFolder() {
    const picked = await openDialog({
      directory: true,
      defaultPath: status?.root || targetPath || undefined,
      title: 'Choose a Git repository',
    });
    if (typeof picked === 'string' && picked) {
      gitTarget.set({ follow: false, path: picked });
    }
  }

  function followFileManager() {
    gitTarget.update((t) => ({ ...t, follow: true }));
  }

  function handleRowKey(e: KeyboardEvent, row: Row) {
    if (e.key === 'Enter') {
      e.preventDefault();
      openRow(row);
    } else if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      e.preventDefault();
      const visibleRows = rows.filter((r) => !collapsed[r.group]);
      const i = visibleRows.findIndex((r) => r.key === row.key);
      const next = visibleRows[i + (e.key === 'ArrowDown' ? 1 : -1)];
      if (next) {
        pick(next);
        document.getElementById(`git-row-${next.key}`)?.focus();
      }
    }
  }

  // ---- Diff parsing -----------------------------------------------------------
  function parseDiff(text: string): DiffLine[] {
    const out: DiffLine[] = [];
    if (!text) return out;
    const lines = text.split('\n');
    if (lines[lines.length - 1] === '') lines.pop();
    // Merge conflicts produce a "combined" diff with two prefix columns.
    const combined = text.startsWith('diff --cc');
    let inHunk = false;
    let oldNo = 0;
    let newNo = 0;
    for (const raw of lines) {
      const line = raw.endsWith('\r') ? raw.slice(0, -1) : raw;
      if (line.startsWith('@@')) {
        inHunk = true;
        const m = /-(\d+)(?:,\d+)?.*?\+(\d+)/.exec(line);
        if (m) {
          oldNo = Number(m[1]);
          newNo = Number(m[2]);
        }
        out.push({ kind: 'hunk', text: line });
        continue;
      }
      if (!inHunk) {
        if (/^(new file mode|deleted file mode|rename from|rename to|old mode|new mode)/.test(line)) {
          out.push({ kind: 'meta', text: line });
        }
        continue;
      }
      if (line.startsWith('\\')) {
        out.push({ kind: 'note', text: line.slice(2) });
        continue;
      }
      if (combined) {
        const prefix = line.slice(0, 2);
        const kind = prefix.includes('+') ? 'add' : prefix.includes('-') ? 'del' : 'ctx';
        out.push({ kind, text: line.slice(2) });
        continue;
      }
      const c = line[0];
      const body = line.slice(1);
      if (c === '+') out.push({ kind: 'add', text: body, new: newNo++ });
      else if (c === '-') out.push({ kind: 'del', text: body, old: oldNo++ });
      else out.push({ kind: 'ctx', text: body, old: oldNo++, new: newNo++ });
    }
    return out;
  }
</script>

<div class="git-view">
  <!-- Header -->
  <div class="header">
    <div class="repo-info">
      {#if status?.is_repo}
        <span class="repo-name" title={status.root}>{repoName}</span>
        {#if status.branch}
          <span class="branch" title={status.upstream ? `Tracking ${status.upstream}` : 'No upstream branch'}>
            <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true">
              <line x1="6" y1="3" x2="6" y2="15"></line><circle cx="18" cy="6" r="3"></circle><circle cx="6" cy="18" r="3"></circle><path d="M18 9a9 9 0 0 1-9 9"></path>
            </svg>
            {status.branch}
          </span>
        {/if}
        {#if status.ahead > 0 || status.behind > 0}
          <span class="sync" title="Commits ahead of / behind {status.upstream}">
            {#if status.ahead > 0}↑{status.ahead}{/if}
            {#if status.behind > 0}↓{status.behind}{/if}
          </span>
        {/if}
        <span class="root" title={status.root}>{status.root}</span>
      {:else}
        <span class="repo-name muted">Git</span>
      {/if}
    </div>

    <div class="header-actions">
      <button
        class="btn"
        class:active={$gitTarget.follow}
        onclick={followFileManager}
        title="Show the repository of the File Manager's current folder"
      >
        Follow File Manager
      </button>
      <button class="btn" onclick={chooseFolder} title="Pick a repository folder">Choose folder…</button>
      {#if status?.is_repo && rows.length > 0}
        <button class="btn" onclick={markAllSeen} title="Clear every Git dot for this repository in the File Manager, until files change again">
          Mark all as seen
        </button>
      {/if}
      <button class="btn icon" onclick={() => refresh(true)} title="Refresh" aria-label="Refresh">
        <svg class:spinning={loading} width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true">
          <polyline points="23 4 23 10 17 10"></polyline><path d="M20.49 15a9 9 0 1 1-2.12-9.36L23 10"></path>
        </svg>
      </button>
    </div>
  </div>

  {#if error}
    <div class="empty">
      <p>Couldn't read Git status.</p>
      <p class="muted small">{error}</p>
    </div>
  {:else if !targetPath}
    <div class="empty"><p>No folder selected.</p></div>
  {:else if status && !status.is_repo}
    <div class="empty">
      <p>This folder isn't in a Git repository.</p>
      <p class="muted small">{targetPath}</p>
      <button class="btn" onclick={chooseFolder}>Choose folder…</button>
    </div>
  {:else if status}
    <div class="body">
      <!-- Changed files -->
      <div class="file-list" role="listbox" aria-label="Changed files">
        {#if rows.length === 0}
          <div class="empty small-empty">
            <p>No changes</p>
            <p class="muted small">Working tree is clean.</p>
          </div>
        {/if}

        {#if status.truncated}
          <div class="notice">Only the first 5,000 changes are listed.</div>
        {/if}

        {#each GROUPS as group (group.id)}
          {#if rowsByGroup[group.id].length > 0}
            <button
              class="group-header"
              onclick={() => (collapsed[group.id] = !collapsed[group.id])}
              aria-expanded={!collapsed[group.id]}
            >
              <span class="chevron" class:closed={collapsed[group.id]}>▾</span>
              {group.label}
              <span class="count">{rowsByGroup[group.id].length}</span>
            </button>

            {#if !collapsed[group.id]}
              {#each rowsByGroup[group.id] as row (row.key)}
                <div
                  id="git-row-{row.key}"
                  class="file-row"
                  class:selected={row.key === selectedKey}
                  role="option"
                  aria-selected={row.key === selectedKey}
                  tabindex="0"
                  title={row.file.orig_path ? `${row.file.orig_path} → ${row.file.path}` : row.file.path}
                  onclick={() => pick(row)}
                  ondblclick={() => openRow(row)}
                  onmouseenter={() => checkText(row)}
                  onfocus={() => checkText(row)}
                  onkeydown={(e) => handleRowKey(e, row)}
                >
                  <span class="letter l-{row.group === 'conflicts' ? 'conflict' : row.letter}" title={LETTER_NAMES[row.letter] ?? row.letter}>{row.letter}</span>
                  <span class="name">{baseName(row.file.path)}</span>
                  <span class="dir">{dirName(row.file.path)}</span>
                  {#if row.added !== null || row.removed !== null}
                    <span class="stats">
                      {#if row.added}<span class="plus">+{row.added}</span>{/if}
                      {#if row.removed}<span class="minus">−{row.removed}</span>{/if}
                    </span>
                  {/if}
                  <span class="row-actions">
                    {#if canOpen(row) && notText[absPath(row.file.path)] === false}
                      <button
                        class="mini"
                        title="Open in Editor"
                        aria-label="Open in Editor"
                        onclick={(e) => { e.stopPropagation(); openRow(row); }}
                      >
                        <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true"><path d="M11 4H4a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h14a2 2 0 0 0 2-2v-7"></path><path d="M18.5 2.5a2.121 2.121 0 0 1 3 3L12 15l-4 1 1-4 9.5-9.5z"></path></svg>
                      </button>
                    {/if}
                    <button
                      class="mini"
                      title="Show in File Manager"
                      aria-label="Show in File Manager"
                      onclick={(e) => { e.stopPropagation(); revealRow(row); }}
                    >
                      <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true"><path d="M22 19a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h5l2 3h9a2 2 0 0 1 2 2z"></path></svg>
                    </button>
                  </span>
                </div>
              {/each}
            {/if}
          {/if}
        {/each}
      </div>

      <!-- Diff -->
      <div class="diff-pane">
        {#if selectedRow}
          <div class="diff-header">
            <span class="diff-path">
              {#if selectedRow.file.orig_path}<span class="muted">{selectedRow.file.orig_path} → </span>{/if}{selectedRow.file.path}
            </span>
            <span class="diff-kind">
              {selectedRow.group === 'staged' ? 'Staged' : selectedRow.group === 'untracked' ? (isFolder(selectedRow) ? 'New folder' : 'New file') : selectedRow.group === 'conflicts' ? 'Conflict' : 'Working tree'}
            </span>
          </div>

          <div class="diff-body">
            {#if isFolder(selectedRow)}
              <div class="empty">
                <p>New folder that Git isn't tracking yet.</p>
                <p class="muted small">Its files aren't listed one by one, the same as <code>git status</code>.</p>
                <button class="btn" onclick={() => selectedRow && revealRow(selectedRow)}>Show in File Manager</button>
              </div>
            {:else if diffError}
              <div class="empty"><p>Couldn't load the diff.</p><p class="muted small">{diffError}</p></div>
            {:else if !diff}
              <div class="empty"><p class="muted">Loading…</p></div>
            {:else if diff.binary}
              <div class="empty"><p class="muted">Binary file, no text diff.</p></div>
            {:else if diffLines.length === 0}
              <div class="empty"><p class="muted">No text changes (for example, only file mode changed).</p></div>
            {:else}
              <div class="diff-lines">
                {#each shownLines as line, i (i)}
                  <div class="line {line.kind}">
                    <span class="ln">{line.old ?? ''}</span>
                    <span class="ln">{line.new ?? ''}</span>
                    <span class="sign">{line.kind === 'add' ? '+' : line.kind === 'del' ? '−' : ''}</span>
                    <span class="code">{line.text}</span>
                  </div>
                {/each}
              </div>
              {#if !showAllLines && diffLines.length > MAX_LINES}
                <div class="notice">
                  Showing {MAX_LINES.toLocaleString()} of {diffLines.length.toLocaleString()} lines.
                  <button class="btn" onclick={() => (showAllLines = true)}>Show all</button>
                </div>
              {/if}
              {#if diff.truncated}
                <div class="notice">This diff is very large and was cut off at 2 MB.</div>
              {/if}
            {/if}
          </div>
        {:else}
          <div class="empty"><p class="muted">Select a file to see its changes.</p></div>
        {/if}
      </div>
    </div>
  {:else}
    <div class="empty"><p class="muted">Loading…</p></div>
  {/if}
</div>

<style>
  .git-view {
    display: flex;
    flex-direction: column;
    height: 100%;
    color: var(--text-main);
    background: var(--bg-main);
    font-size: 13px;
  }

  /* Header */
  .header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 8px 12px;
    border-bottom: 1px solid var(--border);
    background: var(--bg-panel);
    min-height: 40px;
    box-sizing: border-box;
  }
  .repo-info {
    display: flex;
    align-items: center;
    gap: 10px;
    min-width: 0;
  }
  .repo-name {
    font-weight: 600;
    font-size: 14px;
    white-space: nowrap;
  }
  .branch {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 2px 8px;
    border-radius: 10px;
    background: var(--hover-bg);
    font-size: 12px;
    white-space: nowrap;
  }
  .sync {
    font-size: 12px;
    color: var(--text-muted);
    white-space: nowrap;
  }
  .root {
    color: var(--text-muted);
    font-size: 12px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    min-width: 0;
  }
  .header-actions {
    display: flex;
    gap: 6px;
    flex-shrink: 0;
  }

  .btn {
    background: var(--bg-main);
    color: var(--text-main);
    border: 1px solid var(--border);
    border-radius: 4px;
    padding: 4px 10px;
    font-size: 12px;
    cursor: pointer;
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }
  .btn:hover {
    background: var(--hover-bg);
  }
  .btn.active {
    border-color: var(--border-focus);
    color: var(--border-focus);
  }
  .btn.icon {
    padding: 4px 7px;
  }
  .spinning {
    animation: spin 0.8s linear infinite;
  }
  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }

  /* Layout */
  .body {
    flex: 1;
    display: flex;
    min-height: 0;
  }
  .file-list {
    width: 340px;
    min-width: 240px;
    flex-shrink: 0;
    overflow-y: auto;
    border-right: 1px solid var(--border);
    background: var(--bg-panel);
    padding-bottom: 8px;
  }
  .diff-pane {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
  }

  /* File list */
  .group-header {
    display: flex;
    align-items: center;
    gap: 6px;
    width: 100%;
    padding: 8px 10px 4px;
    background: none;
    border: none;
    color: var(--text-muted);
    font-size: 11px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    cursor: pointer;
    text-align: left;
  }
  .group-header:hover {
    color: var(--text-main);
  }
  .chevron {
    display: inline-block;
    transition: transform 0.15s;
  }
  .chevron.closed {
    transform: rotate(-90deg);
  }
  .count {
    margin-left: auto;
    background: var(--hover-bg);
    border-radius: 8px;
    padding: 0 6px;
    font-weight: 500;
  }

  .file-row {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 3px 10px 3px 16px;
    cursor: default;
    white-space: nowrap;
    outline: none;
    position: relative;
  }
  .file-row:hover {
    background: var(--hover-bg);
  }
  .file-row.selected {
    background: var(--selection);
  }
  .file-row:focus-visible {
    box-shadow: inset 0 0 0 1px var(--border-focus);
  }
  .letter {
    width: 14px;
    text-align: center;
    font-weight: 700;
    font-size: 11px;
    font-family: 'Cascadia Mono', Consolas, monospace;
    flex-shrink: 0;
  }
  .l-M { color: #d29922; }
  .l-A, .l-U { color: #3fb950; }
  .l-D { color: #f85149; }
  .l-R, .l-C { color: #58a6ff; }
  .l-T { color: #a371f7; }
  .l-conflict { color: #f0883e; }
  .name {
    flex-shrink: 0;
  }
  .dir {
    color: var(--text-muted);
    font-size: 12px;
    overflow: hidden;
    text-overflow: ellipsis;
    min-width: 0;
    flex: 1;
  }
  .stats {
    font-family: 'Cascadia Mono', Consolas, monospace;
    font-size: 11px;
    display: flex;
    gap: 4px;
    flex-shrink: 0;
  }
  .plus { color: #3fb950; }
  .minus { color: #f85149; }
  .row-actions {
    display: none;
    gap: 2px;
    flex-shrink: 0;
  }
  .file-row:hover .row-actions,
  .file-row.selected .row-actions {
    display: flex;
  }
  .file-row:hover .stats,
  .file-row.selected .stats {
    display: none;
  }
  .mini {
    background: none;
    border: none;
    color: var(--text-muted);
    padding: 2px 4px;
    border-radius: 3px;
    cursor: pointer;
    display: flex;
  }
  .mini:hover {
    color: var(--text-main);
    background: var(--hover-bg);
  }

  /* Diff */
  .diff-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 6px 12px;
    border-bottom: 1px solid var(--border);
    font-size: 12px;
  }
  .diff-path {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-family: 'Cascadia Mono', Consolas, monospace;
  }
  .diff-kind {
    color: var(--text-muted);
    flex-shrink: 0;
  }
  .diff-body {
    flex: 1;
    overflow: auto;
  }
  .diff-lines {
    font-family: 'Cascadia Mono', Consolas, monospace;
    font-size: 12px;
    line-height: 18px;
    min-width: max-content;
    tab-size: 4;
  }
  .line {
    display: flex;
    white-space: pre;
  }
  .ln {
    width: 44px;
    flex-shrink: 0;
    padding-right: 8px;
    text-align: right;
    color: var(--text-muted);
    opacity: 0.7;
    user-select: none;
  }
  .sign {
    width: 16px;
    flex-shrink: 0;
    text-align: center;
    user-select: none;
  }
  .code {
    padding-right: 16px;
  }
  .line.add {
    background: rgba(46, 160, 67, 0.15);
  }
  .line.add .sign { color: #3fb950; }
  .line.del {
    background: rgba(248, 81, 73, 0.15);
  }
  .line.del .sign { color: #f85149; }
  .line.hunk {
    background: rgba(56, 139, 253, 0.1);
    color: var(--text-muted);
  }
  .line.hunk .ln,
  .line.hunk .sign {
    visibility: hidden;
  }
  .line.meta,
  .line.note {
    color: var(--text-muted);
    font-style: italic;
  }

  /* Misc */
  .empty {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 6px;
    padding: 40px 20px;
    text-align: center;
    flex: 1;
  }
  .empty p {
    margin: 0;
  }
  .small-empty {
    padding: 24px 12px;
  }
  .notice {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 8px 12px;
    font-size: 12px;
    color: var(--text-muted);
  }
  .muted {
    color: var(--text-muted);
  }
  .small {
    font-size: 12px;
    word-break: break-all;
  }
</style>
