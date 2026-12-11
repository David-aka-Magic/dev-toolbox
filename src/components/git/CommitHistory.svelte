<script lang="ts">
  import { invoke } from '@tauri-apps/api/core';
  import { untrack } from 'svelte';
  import ContextMenu from '../ui/ContextMenu.svelte';
  import DiffText from './DiffText.svelte';
  import { layOutGraph, type GraphLine } from '$lib/utils/commitGraph';
  import type { Diff } from '$lib/utils/gitDiff';
  import {
    fullTime, shortTime, type Branch, type Commit, type CommitDetails, type CommitFile, type SwitchTarget,
  } from '$lib/utils/gitHistory';

  let {
    root,
    fingerprint,
    visible,
    branches,
    onswitch,
    onnew,
  }: {
    root: string;
    /** Changes when there's something new to show. */
    fingerprint: string;
    visible: boolean;
    branches: Branch[];
    onswitch: (target: SwitchTarget) => void;
    onnew: (from: Commit) => void;
  } = $props();

  const ROW = 28;
  const LANE = 14;
  /** More lanes than this would leave no room for the messages. */
  const MAX_LANES = 14;
  const COLORS = ['#58a6ff', '#3fb950', '#d29922', '#db61a2', '#a371f7', '#39c5cf', '#f0883e', '#f85149'];
  const PAGE = 500;

  let all = $state(localStorage.getItem('git-history-all') !== 'false');
  let limit = $state(PAGE);
  let commits = $state.raw<Commit[]>([]);
  let more = $state(false);
  let loading = $state(false);
  let loadedRoot = $state('');
  let error = $state('');

  let scroller = $state<HTMLElement>();
  let scrollTop = $state(0);
  let height = $state(0);

  let selected = $state<string | null>(null);
  let details = $state.raw<CommitDetails | null>(null);
  let detailsError = $state('');
  let file = $state.raw<CommitFile | null>(null);
  let diff = $state.raw<Diff | null>(null);
  let diffError = $state('');
  let menu = $state.raw<{ x: number; y: number; commit: Commit; options: { label: string; action: string }[] } | null>(null);
  let copied = $state(false);

  const graph = $derived(layOutGraph(commits));
  const selectedCommit = $derived(commits.find((c) => c.hash === selected) ?? null);
  // Only the rows on screen are there, as there can be thousands.
  const first = $derived(Math.max(0, Math.floor(scrollTop / ROW) - 10));
  const shown = $derived(commits.slice(first, Math.ceil((scrollTop + height) / ROW) + 10));

  let run = 0;

  async function load(root: string, all: boolean, limit: number) {
    const mine = ++run;
    loading = true;
    try {
      const history = await invoke<{ commits: Commit[]; more: boolean }>('git_history', { root, all, limit });
      if (mine !== run) return;
      ({ commits, more } = history);
      error = '';
      if (selected && !commits.some((c) => c.hash === selected)) select(null);
    } catch (e) {
      if (mine !== run) return;
      error = String(e);
      commits = [];
      select(null);
    } finally {
      if (mine === run) {
        loading = false;
        loadedRoot = root;
      }
    }
  }

  $effect(() => {
    void fingerprint;
    if (!visible) return;
    if (root !== untrack(() => loadedRoot)) {
      untrack(() => {
        commits = [];
        limit = PAGE;
        select(null);
        scroller?.scrollTo(0, 0);
      });
    }
    load(root, all, limit);
  });

  $effect(() => localStorage.setItem('git-history-all', String(all)));

  function onscroll() {
    scrollTop = scroller?.scrollTop ?? 0;
    if (more && !loading && scrollTop + height > (commits.length - 40) * ROW) limit += PAGE;
  }

  async function select(hash: string | null) {
    if (hash === selected && hash) return;
    selected = hash;
    details = null;
    detailsError = '';
    copied = false;
    pickFile(null);
    if (!hash) return;
    try {
      const found = await invoke<CommitDetails>('git_commit_details', { root, hash });
      if (selected !== hash) return;
      details = found;
      pickFile(found.files[0] ?? null);
    } catch (e) {
      if (selected === hash) detailsError = String(e);
    }
  }

  async function pickFile(which: CommitFile | null) {
    file = which;
    diff = null;
    diffError = '';
    if (!which) return;
    try {
      const found = await invoke<Diff>('git_commit_diff', { root, hash: selected, file: which.path, origPath: which.orig_path });
      if (file === which) diff = found;
    } catch (e) {
      if (file === which) diffError = String(e);
    }
  }

  function onkeydown(e: KeyboardEvent) {
    const step = { ArrowDown: 1, ArrowUp: -1, PageDown: 10, PageUp: -10 }[e.key];
    if (e.key === 'Escape') select(null);
    if (!step || !commits.length) return;
    e.preventDefault();
    const now = commits.findIndex((c) => c.hash === selected);
    const next = now < 0 ? 0 : Math.max(0, Math.min(commits.length - 1, now + step));
    select(commits[next].hash);
    showSelected();
  }

  function showSelected() {
    const at = commits.findIndex((c) => c.hash === selected);
    if (at < 0 || !scroller) return;
    if (at * ROW < scroller.scrollTop) scroller.scrollTop = at * ROW;
    else if ((at + 1) * ROW > scroller.scrollTop + height) scroller.scrollTop = (at + 1) * ROW - height;
  }

  // Opening the details takes half of the list away, which can be where the commit is.
  $effect(() => {
    if (height) untrack(showSelected);
  });

  function openMenu(e: MouseEvent, commit: Commit) {
    e.preventDefault();
    select(commit.hash);
    const local = new Set(branches.filter((b) => !b.remote).map((b) => b.name));
    const canSwitch = commit.refs.filter(
      (r) => (r.kind === 'branch' && !r.current && !branches.find((b) => b.name === r.name)?.elsewhere)
        || (r.kind === 'remote' && !local.has(r.name.slice(r.name.indexOf('/') + 1)))
    );
    menu = {
      x: e.clientX,
      y: e.clientY,
      commit,
      options: [
        ...canSwitch.map((r) => ({ label: `Switch to ${r.name}`, action: `${r.kind}:${r.name}` })),
        { label: 'New Branch Here…', action: 'new' },
        { label: 'SEPARATOR', action: '' },
        { label: 'Copy Hash', action: 'hash' },
        { label: 'Copy Message', action: 'message' },
      ],
    };
  }

  function act(action: string) {
    const commit = menu?.commit;
    menu = null;
    if (!commit) return;
    if (action === 'new') onnew(commit);
    else if (action === 'hash') navigator.clipboard.writeText(commit.hash);
    else if (action === 'message') navigator.clipboard.writeText(commit.subject);
    else {
      const at = action.indexOf(':');
      onswitch({ kind: action.slice(0, at) as 'branch' | 'remote', name: action.slice(at + 1) });
    }
  }

  async function copyHash(hash: string) {
    await navigator.clipboard.writeText(hash);
    copied = true;
    setTimeout(() => (copied = false), 1500);
  }

  const x = (lane: number) => lane * LANE + 10;
  const colorOf = (n: number) => COLORS[n % COLORS.length];

  function path(line: GraphLine, dot: number): string {
    const [from, to, middle] = [x(line.lane), x(dot), ROW / 2];
    if (line.part === 'through') return `M${from} 0V${ROW}`;
    const end = line.part === 'in' ? 0 : ROW;
    return from === to ? `M${to} ${middle}V${end}` : `M${to} ${middle}C${to} ${end} ${from} ${middle} ${from} ${end}`;
  }

  const nameOf = (path: string) => path.slice(path.lastIndexOf('/') + 1);
  const folderOf = (path: string) => path.slice(0, Math.max(0, path.lastIndexOf('/')));
</script>

{#if menu}
  {#key menu}
    <ContextMenu x={menu.x} y={menu.y} options={menu.options} onclose={() => (menu = null)} onclick={act} />
  {/key}
{/if}

<div class="history">
  <div class="bar">
    <div class="choice" role="radiogroup" aria-label="Which commits">
      <button role="radio" aria-checked={all} class:on={all} onclick={() => (all = true)}>All branches</button>
      <button role="radio" aria-checked={!all} class:on={!all} onclick={() => (all = false)}>This branch</button>
    </div>
    <span class="hint">{commits.length ? `${commits.length.toLocaleString()}${more ? '+' : ''} commits` : ''}</span>
  </div>

  {#if error}
    <div class="empty"><p>Couldn't read the history.</p><p class="small">{error}</p></div>
  {:else if !commits.length}
    <div class="empty"><p>{loading || loadedRoot !== root ? 'Loading…' : 'No commits yet.'}</p></div>
  {:else}
    <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
    <div
      class="commits"
      role="listbox"
      aria-label="Commits"
      aria-activedescendant={selected ? `commit-${selected}` : undefined}
      tabindex="0"
      bind:this={scroller}
      bind:clientHeight={height}
      {onscroll}
      {onkeydown}
    >
      <div style:height="{commits.length * ROW}px" style:padding-top="{first * ROW}px" class="space">
        {#each shown as commit, i (commit.hash)}
          {@const row = graph[first + i]}
          <!-- svelte-ignore a11y_click_events_have_key_events -->
          <div
            id="commit-{commit.hash}"
            class="commit"
            class:selected={commit.hash === selected}
            class:merge={commit.parents.length > 1}
            role="option"
            aria-selected={commit.hash === selected}
            tabindex="-1"
            onclick={() => select(commit.hash)}
            oncontextmenu={(e) => openMenu(e, commit)}
          >
            <svg width={Math.min(row.lanes, MAX_LANES) * LANE + 8} height={ROW} aria-hidden="true">
              {#each row.lines as line}
                <path d={path(line, row.lane)} stroke={colorOf(line.color)} />
              {/each}
              <circle
                cx={x(row.lane)}
                cy={ROW / 2}
                r={commit.head ? 5 : 4}
                stroke={colorOf(row.color)}
                fill={commit.head ? 'var(--bg-main)' : colorOf(row.color)}
              />
            </svg>
            {#each commit.refs as ref}
              <span class="ref {ref.kind}" class:current={ref.current} style:--color={colorOf(row.color)}
                title={{ branch: ref.current ? 'The branch you’re on' : 'Branch', remote: 'Branch on the remote', tag: 'Tag' }[ref.kind]}>{ref.name}</span>
            {/each}
            {#if commit.head && !commit.refs.some((r) => r.current)}<span class="ref current" style:--color={colorOf(row.color)}>You're here</span>{/if}
            <span class="subject" title={commit.subject}>{commit.subject}</span>
            <span class="author">{commit.author}</span>
            <span class="time" title={fullTime(commit.time)}>{shortTime(commit.time)}</span>
          </div>
        {/each}
      </div>
    </div>

    {#if selectedCommit}
      <section class="details" aria-label="Commit">
        <header>
          <div class="message">
            <strong>{selectedCommit.subject}</strong>
            {#if details?.body}<div class="body">{details.body}</div>{/if}
            <span class="small">
              <span title={details?.email}>{selectedCommit.author}</span> · {fullTime(selectedCommit.time)} ·
              <button class="link" title="Copy the whole hash" onclick={() => copyHash(selectedCommit.hash)}>{copied ? 'Copied' : selectedCommit.hash.slice(0, 8)}</button>
              {#if selectedCommit.parents.length > 1}· Merge{/if}
            </span>
          </div>
          <button class="btn" onclick={() => onnew(selectedCommit)}>New branch here…</button>
          <button class="btn" aria-label="Close" title="Close" onclick={() => select(null)}>×</button>
        </header>
        {#if detailsError}
          <div class="empty"><p>Couldn't read this commit.</p><p class="small">{detailsError}</p></div>
        {:else if !details}
          <div class="empty"><p>Loading…</p></div>
        {:else if !details.files.length}
          <div class="empty"><p>This commit changed no files.</p></div>
        {:else}
          <div class="changes">
            <div class="files">
              {#each details.files as item (item.path)}
                <button class="file" class:selected={file === item} title={item.orig_path ? `${item.orig_path} → ${item.path}` : item.path} onclick={() => pickFile(item)}>
                  <span class="letter l-{item.status}">{item.status}</span>
                  <span class="name">{nameOf(item.path)}</span>
                  <span class="dir">{folderOf(item.path)}</span>
                  {#if item.added}<span class="plus">+{item.added}</span>{/if}
                  {#if item.removed}<span class="minus">−{item.removed}</span>{/if}
                </button>
              {/each}
            </div>
            <div class="diff">{#key file}<DiffText {diff} error={diffError} />{/key}</div>
          </div>
        {/if}
      </section>
    {/if}
  {/if}
</div>

<style>
  .history { flex: 1; min-height: 0; display: flex; flex-direction: column; }
  .bar { flex: none; display: flex; align-items: center; gap: 12px; padding: 6px 12px; border-bottom: 1px solid var(--border); }
  .choice { display: flex; }
  .choice button { padding: 3px 10px; background: none; border: 1px solid var(--border); color: var(--text-muted); font-size: 12px; cursor: pointer; }
  .choice button:first-child { border-radius: 4px 0 0 4px; border-right: none; }
  .choice button:last-child { border-radius: 0 4px 4px 0; }
  .choice .on { background: var(--selection); color: var(--text-main); }
  .hint, .small { font-size: 12px; color: var(--text-muted); }

  .commits { flex: 1; min-height: 80px; overflow-y: auto; outline: none; }
  .commits:focus-visible { box-shadow: inset 0 0 0 1px var(--border-focus); }
  .space { box-sizing: border-box; }
  .commit { display: flex; align-items: center; gap: 8px; height: 28px; padding: 0 12px 0 4px; white-space: nowrap; cursor: default; }
  .commit:hover { background: var(--hover-bg); }
  .commit.selected { background: var(--selection); }
  svg { flex: none; }
  svg path { fill: none; stroke-width: 2; }
  svg circle { stroke-width: 2; }
  .ref {
    flex: 0 1 auto;
    min-width: 30px;
    max-width: 220px;
    overflow: hidden;
    text-overflow: ellipsis;
    padding: 1px 7px;
    border: 1px solid var(--color);
    border-radius: 9px;
    font-size: 11px;
  }
  .ref.current { background: var(--color); color: #0d1117; font-weight: 600; }
  .ref.remote { border-style: dashed; color: var(--text-muted); }
  .ref.tag { border-color: var(--border); border-radius: 3px; color: var(--text-muted); }
  .subject { flex: 1 1 200px; min-width: 120px; overflow: hidden; text-overflow: ellipsis; }
  .merge .subject { color: var(--text-muted); }
  .author { flex: 0 1 130px; min-width: 0; overflow: hidden; text-overflow: ellipsis; font-size: 12px; color: var(--text-muted); }
  .time { flex: 0 0 90px; text-align: right; font-size: 12px; color: var(--text-muted); }

  .details { flex: 0 0 50%; min-height: 0; display: flex; flex-direction: column; border-top: 1px solid var(--border); }
  header { flex: none; display: flex; align-items: flex-start; gap: 8px; padding: 10px 12px; background: var(--bg-panel); border-bottom: 1px solid var(--border); }
  .message { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 4px; user-select: text; overflow-wrap: anywhere; }
  .body { max-height: 90px; overflow-y: auto; font-size: 12px; line-height: 1.5; white-space: pre-wrap; }
  .btn { flex: none; padding: 4px 10px; background: var(--bg-main); color: var(--text-main); border: 1px solid var(--border); border-radius: 4px; font-size: 12px; cursor: pointer; }
  .btn:hover { background: var(--hover-bg); }
  .link { padding: 0; background: none; border: none; color: inherit; font-family: 'Cascadia Mono', Consolas, monospace; font-size: 12px; text-decoration: underline; cursor: pointer; }

  .changes { flex: 1; min-height: 0; display: flex; }
  .files { flex: 0 1 320px; min-width: 160px; overflow-y: auto; padding: 4px 0; background: var(--bg-panel); border-right: 1px solid var(--border); }
  .file { display: flex; align-items: center; gap: 8px; width: 100%; padding: 3px 12px; background: none; border: none; color: var(--text-main); font-size: 13px; text-align: left; white-space: nowrap; cursor: default; }
  .file:hover { background: var(--hover-bg); }
  .file.selected { background: var(--selection); }
  .letter { flex: none; width: 14px; text-align: center; font: 700 11px 'Cascadia Mono', Consolas, monospace; }
  .l-M { color: #d29922; }
  .l-A { color: #3fb950; }
  .l-D { color: #f85149; }
  .l-R, .l-C { color: #58a6ff; }
  .l-T { color: #a371f7; }
  .name { flex: 0 1 auto; min-width: 60px; overflow: hidden; text-overflow: ellipsis; }
  .dir { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; font-size: 12px; color: var(--text-muted); }
  .plus, .minus { flex: none; font: 11px 'Cascadia Mono', Consolas, monospace; }
  .plus { color: #3fb950; }
  .minus { color: #f85149; }
  .diff { flex: 1; min-width: 0; overflow: auto; }

  .empty { flex: 1; display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 6px; padding: 20px; color: var(--text-muted); text-align: center; }
  .empty p { margin: 0; overflow-wrap: anywhere; }
</style>
