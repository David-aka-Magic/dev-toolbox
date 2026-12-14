<script lang="ts">
  // The Log Viewer. Rust keeps the logs (src-tauri/src/logs.rs) and this asks only for the
  // lines on screen, so the list is "virtual": a tall empty box gives the scroll bar its
  // size, and the few rows that fit are drawn where the box is scrolled to. Past about
  // eight million pixels a browser can't make a box taller, so for logs longer than that a
  // pixel of scrolling moves more than a pixel's worth of lines.
  import { onDestroy, tick, untrack } from 'svelte';
  import { invoke } from '@tauri-apps/api/core';
  import { open as openDialog } from '@tauri-apps/plugin-dialog';
  import { openUrl } from '@tauri-apps/plugin-opener';
  import {
    LEVELS, activeLog, activeLogId, closeLog, findInLog, forgetRecent, formatBytes, logLines, logLinesAt,
    openDockerLog, openLogFile, openLogText, openLogs, recentLogFiles, refreshLog, type LogInfo, type LogLine,
  } from '$lib/stores/logStore';
  import { lineParts, searchPattern, type Part } from '$lib/utils/logText';
  import { activeProject, folderName, linksOf, mainFolder, projectLinks, toggleProjectLink } from '$lib/stores/projectStore';
  import { containers, refreshDocker, type Container } from '$lib/stores/dockerStore';
  import { openFileInEditor, openFileInEditorAt } from '$lib/stores/editorStore';
  import { fileTabs } from '$lib/stores/fileTabStore';
  import { showInFolder } from '../filesystem/hooks/useFileActions';
  import { goTo } from '$lib/commands/goTo';

  let { active = false }: { active?: boolean } = $props();

  const ROW_H = 20;
  /** About as tall as a box can be made. */
  const MOST_PX = 8_000_000;
  /** How many lines are fetched around those on screen. */
  const AROUND = 100;
  /** How many lines are kept before the cache starts over. */
  const MOST_CACHED = 20_000;

  const log = $derived($activeLog);

  // ── Filters and search ────────────────────────────────────────────────
  let levels = $state<number[]>([]);
  let query = $state('');
  let regex = $state(false);
  let matchCase = $state(false);
  let onlyMatching = $state(false);
  let searchError = $state('');
  let searchInput = $state<HTMLInputElement>();

  /** The lines shown, when not all of them are: by level, or only those matching. */
  let shown = $state<number[] | null>(null);
  /** The lines with what was searched for. */
  let matches = $state<number[]>([]);
  /** Which of the matches was gone to last. */
  let current = $state(-1);
  let searching = $state(false);

  const pattern = $derived(searchPattern(query, regex, matchCase));
  const filtering = $derived(levels.length > 0 || (onlyMatching && query !== ''));
  const count = $derived(shown ? shown.length : (log?.lines ?? 0));

  // ── Scrolling ─────────────────────────────────────────────────────────
  let scroller = $state<HTMLDivElement>();
  let rowsEl = $state<HTMLDivElement>();
  let scrollTop = $state(0);
  let viewH = $state(400);
  let viewW = $state(800);
  let widest = $state(0);
  let follow = $state(true);
  /** Lines that came in while not following, for the "new lines" button. */
  let unseen = $state(0);

  const sizerH = $derived(Math.max(Math.min(count * ROW_H, MOST_PX), viewH));
  const viewRows = $derived(Math.ceil(viewH / ROW_H));
  /** The row at the top, with the fraction of it scrolled past. */
  const topRow = $derived.by(() => {
    const room = sizerH - viewH;
    if (room <= 0) return 0;
    if (count * ROW_H <= MOST_PX) return scrollTop / ROW_H;
    return (Math.min(scrollTop, room) / room) * Math.max(count - viewH / ROW_H, 0);
  });
  const first = $derived(Math.floor(topRow));
  const last = $derived(Math.min(count, first + viewRows + 1));
  const rowsY = $derived(scrollTop - (topRow - first) * ROW_H);

  /** The log's line number of a row. */
  const lineOf = (row: number) => (shown ? shown[row] : row);

  function rowOf(line: number): number {
    if (!shown) return line;
    let lo = 0;
    let hi = shown.length;
    while (lo < hi) {
      const mid = (lo + hi) >> 1;
      if (shown[mid] < line) lo = mid + 1;
      else hi = mid;
    }
    return lo;
  }

  function scrollToRow(row: number, where: 'center' | 'top' | 'bottom' = 'center') {
    if (!scroller) return;
    const room = sizerH - viewH;
    let top = where === 'top' ? row : where === 'bottom' ? row - viewH / ROW_H + 1 : row - viewH / ROW_H / 2 + 0.5;
    top = Math.max(0, top);
    // Rounded up, as the browser would round it down to a pixel showing the line before.
    scroller.scrollTop = Math.ceil(count * ROW_H <= MOST_PX ? top * ROW_H : (top / Math.max(count - viewH / ROW_H, 1)) * room);
    scrollTop = scroller.scrollTop;
  }

  function toBottom() {
    if (!scroller) return;
    scroller.scrollTop = scroller.scrollHeight;
    scrollTop = scroller.scrollTop;
    unseen = 0;
  }

  let lastTop = 0;
  /**
   * While a log is switched to or searched, the box changes size and the browser moves
   * the scroll position by itself, which mustn't count as scrolling up.
   */
  let settling = false;

  function onScroll() {
    if (!scroller) return;
    scrollTop = scroller.scrollTop;
    if (settling) {
      lastTop = scrollTop;
      return;
    }
    const atBottom = scroller.scrollTop + scroller.clientHeight >= scroller.scrollHeight - 4;
    if (scroller.scrollTop < lastTop - 2 && !atBottom) follow = false;
    if (atBottom) unseen = 0;
    lastTop = scroller.scrollTop;
    notePlace();
  }

  function measure() {
    if (!scroller) return;
    viewH = scroller.clientHeight;
    viewW = scroller.clientWidth;
  }

  $effect(() => {
    if (!scroller) return;
    const observer = new ResizeObserver(() => {
      measure();
      if (follow) toBottom();
    });
    observer.observe(scroller);
    return () => observer.disconnect();
  });

  // ── The lines ─────────────────────────────────────────────────────────
  let cache = new Map<number, LogLine>();
  /** Bumped when the cache changes, so the rows are drawn again. */
  let cached = $state(0);
  let fetching = false;
  let fetchAgain = false;

  function dropCache() {
    cache = new Map();
    cached++;
  }

  async function fetchRows() {
    const id = log?.id;
    if (!id) return;
    if (fetching) {
      fetchAgain = true;
      return;
    }
    const from = Math.max(0, first - AROUND);
    const to = Math.min(count, last + AROUND);
    const wanted: number[] = [];
    for (let row = first; row < last; row++) if (!cache.has(lineOf(row))) wanted.push(row);
    if (!wanted.length) return;

    fetching = true;
    try {
      if (cache.size > MOST_CACHED) cache = new Map();
      if (shown) {
        const lines = shown.slice(from, to).filter((l) => !cache.has(l));
        const got = await logLinesAt(id, lines);
        if (log?.id !== id) return;
        lines.forEach((l, i) => got[i] && cache.set(l, got[i]));
      } else {
        const got = await logLines(id, from, to - from);
        if (log?.id !== id) return;
        got.forEach((line, i) => cache.set(from + i, line));
      }
      cached++;
    } catch {
      // Closed while it was asked: there's nothing to show.
    } finally {
      fetching = false;
      if (fetchAgain) {
        fetchAgain = false;
        fetchRows();
      }
    }
  }

  type Row = { row: number; line: number; level: number; parts: Part[] | null };
  const rows = $derived.by((): Row[] => {
    void cached;
    const out: Row[] = [];
    for (let row = first; row < last; row++) {
      const line = lineOf(row);
      const got = cache.get(line);
      out.push({ row, line, level: got?.level ?? 0, parts: got ? lineParts(got.text, got.level, pattern) : null });
    }
    return out;
  });

  // The rows are only as wide as the longest one seen so far, so the horizontal scroll bar
  // doesn't jump about as lines come and go.
  $effect(() => {
    void rows;
    if (!rowsEl) return;
    tick().then(() => {
      if (rowsEl) widest = Math.max(widest, rowsEl.scrollWidth);
    });
  });

  const gutter = $derived(`${String(log?.lines ?? 0).length + 1}ch`);

  // ── Switching logs ────────────────────────────────────────────────────
  /** Where each log was scrolled to, and whether it followed, for coming back to it. */
  const places = new Map<string, { line: number; follow: boolean }>();
  let shownId: string | null = null;

  $effect(() => {
    const id = log?.id ?? null;
    untrack(() => {
      if (id === shownId) return;
      shownId = id;
      settling = true;
      dropCache();
      widest = 0;
      unseen = 0;
      shown = null;
      matches = [];
      current = -1;
      const place = id ? places.get(id) : undefined;
      follow = place?.follow ?? true;
      runSearch().then(() => {
        if (follow) toBottom();
        else if (place) scrollToRow(rowOf(place.line), 'top');
        else scrollToRow(0, 'top');
      });
    });
  });

  /** Notes where the log on screen is, from its own scrolling only, not a switch's. */
  function notePlace() {
    if (log && log.id === shownId && !settling) places.set(log.id, { line: lineOf(first), follow });
  }

  $effect(() => {
    void follow;
    untrack(notePlace);
  });

  // Declared after the switch above, so that it runs after it: the switch empties the cache.
  $effect(() => {
    // Whenever what's on screen changes.
    void [first, last, shown, log?.id, log?.lines];
    untrack(fetchRows);
  });


  // ── Searching ─────────────────────────────────────────────────────────
  let searchToken = 0;
  let searchTimer: ReturnType<typeof setTimeout> | undefined;

  /** Looks again for what's shown and what matches, keeping the same line at the top. */
  async function runSearch() {
    const id = log?.id;
    const token = ++searchToken;
    searchError = '';
    if (!id) {
      settling = false;
      return;
    }
    const topLine = count ? lineOf(Math.min(first, count - 1)) : 0;
    searching = true;
    settling = true;
    try {
      const [byLevel, found] = await Promise.all([
        filtering ? findInLog(id, levels, onlyMatching ? query : '', regex, matchCase) : Promise.resolve(null),
        query ? findInLog(id, levels, query, regex, matchCase) : Promise.resolve([] as number[]),
      ]);
      if (token !== searchToken) return;
      shown = byLevel;
      matches = found;
      current = -1;
      dropCache();
      await tick();
      if (follow) toBottom();
      else scrollToRow(rowOf(topLine), 'top');
    } catch (e) {
      if (token !== searchToken) return;
      searchError = String(e).replace(/^Error:\s*/, '');
      matches = [];
    } finally {
      if (token === searchToken) {
        searching = false;
        // After whatever scrolling the caller does once this is done.
        requestAnimationFrame(() => {
          if (token !== searchToken) return;
          settling = false;
          lastTop = scroller?.scrollTop ?? 0;
          notePlace();
        });
      }
    }
  }

  $effect(() => {
    void [levels, query, regex, matchCase, onlyMatching];
    clearTimeout(searchTimer);
    if (!untrack(() => log)) return;
    searchTimer = setTimeout(() => untrack(runSearch), 200);
  });

  function toggleLevel(id: number) {
    levels = levels.includes(id) ? levels.filter((l) => l !== id) : [...levels, id];
  }

  /** Goes to the next (or last) match from where the view is. */
  function goToMatch(step: 1 | -1) {
    if (!matches.length) return;
    follow = false;
    let next: number;
    if (current >= 0 && current < matches.length) {
      next = (current + step + matches.length) % matches.length;
    } else {
      const here = lineOf(Math.min(first, Math.max(count - 1, 0)));
      const at = matches.findIndex((m) => m >= here);
      next = step === 1 ? (at < 0 ? 0 : at) : (at <= 0 ? matches.length - 1 : at - 1);
    }
    current = next;
    selected = matches[next];
    const row = rowOf(matches[next]);
    if (!shown || shown[row] === matches[next]) scrollToRow(row);
  }

  // ── Following ─────────────────────────────────────────────────────────
  let polling = false;

  async function poll() {
    const before = log;
    if (!before || before.kind === 'text' || polling) return;
    polling = true;
    try {
      const after = await refreshLog(before.id);
      if (log?.id !== after.id) return;
      if (after.reset) {
        dropCache();
        widest = 0;
        await runSearch();
        return;
      }
      if (after.lines === before.lines && after.bytes === before.bytes) return;
      // The last line may have been only half written, so it's read again with what's new.
      const from = Math.max(before.lines - 1, 0);
      for (const line of [...cache.keys()]) if (line >= from) cache.delete(line);
      cached++;
      await addFound(after.id, from);
      if (follow) {
        await tick();
        toBottom();
      } else {
        unseen += after.lines - before.lines;
      }
    } catch {
      // Gone, or Docker stopped: it's tried again next time.
    } finally {
      polling = false;
    }
  }

  /** Searches only what's new, from line `from`. */
  async function addFound(id: string, from: number) {
    const token = searchToken;
    const [byLevel, found] = await Promise.all([
      filtering ? findInLog(id, levels, onlyMatching ? query : '', regex, matchCase, from) : Promise.resolve(null),
      query ? findInLog(id, levels, query, regex, matchCase, from) : Promise.resolve(null),
    ]);
    if (token !== searchToken) return;
    if (byLevel && shown) shown = [...shown.filter((l) => l < from), ...byLevel];
    if (found) matches = [...matches.filter((l) => l < from), ...found];
  }

  $effect(() => {
    if (!active || !log || log.kind === 'text') return;
    const timer = setInterval(poll, log.kind === 'docker' ? 2000 : 1000);
    return () => clearInterval(timer);
  });

  function setFollow(on: boolean) {
    follow = on;
    if (on) toBottom();
  }

  // ── Opening ───────────────────────────────────────────────────────────
  let menuOpen = $state(false);
  let error = $state('');
  let pasting = $state(false);
  let pasted = $state('');
  let dockerList = $state<Container[] | null>(null);

  const projectLogs = $derived(linksOf($activeProject, 'log').map((l) => l.target));
  const recent = $derived($recentLogFiles.filter((p) => !projectLogs.some((q) => samePath(p, q))));

  const samePath = (a: string, b: string) => a.replace(/\//g, '\\').toLowerCase() === b.replace(/\//g, '\\').toLowerCase();

  async function attempt(what: () => Promise<unknown>) {
    error = '';
    menuOpen = false;
    try {
      await what();
    } catch (e) {
      error = String(e);
    }
  }

  async function pickFiles() {
    const picked = await openDialog({
      multiple: true,
      directory: false,
      defaultPath: mainFolder($activeProject),
      filters: [
        { name: 'Logs', extensions: ['log', 'txt', 'out', 'err', 'json', 'jsonl', 'csv'] },
        { name: 'All files', extensions: ['*'] },
      ],
    });
    if (!picked) return;
    for (const path of Array.isArray(picked) ? picked : [picked]) await attempt(() => openLogFile(path));
  }

  function openRecent(path: string) {
    attempt(async () => {
      try {
        await openLogFile(path);
      } catch (e) {
        if (!projectLogs.some((p) => samePath(p, path))) forgetRecent(path);
        throw e;
      }
    });
  }

  async function loadContainers() {
    dockerList = null;
    try {
      await refreshDocker();
      dockerList = containers();
    } catch {
      dockerList = [];
    }
  }

  // The empty page lists the containers too.
  $effect(() => {
    if (active && !log && dockerList === null) untrack(loadContainers);
  });

  function openMenu() {
    menuOpen = !menuOpen;
    if (menuOpen) loadContainers();
  }

  function submitPaste() {
    const text = pasted;
    pasting = false;
    pasted = '';
    if (text.trim()) attempt(() => openLogText(text));
  }

  // Pasting anywhere in the viewer, outside a text box, opens what's pasted.
  function onPaste(event: ClipboardEvent) {
    if (!active || pasting) return;
    if (event.target instanceof Element && event.target.closest('input, textarea, [contenteditable="true"]')) return;
    const text = event.clipboardData?.getData('text/plain');
    if (!text?.trim()) return;
    event.preventDefault();
    attempt(() => openLogText(text));
  }

  // ── Paths and addresses ───────────────────────────────────────────────
  let notice = $state('');
  let noticeTimer: ReturnType<typeof setTimeout> | undefined;

  function say(text: string) {
    notice = text;
    clearTimeout(noticeTimer);
    noticeTimer = setTimeout(() => (notice = ''), 4000);
  }

  const parentOf = (path: string) => path.replace(/[\\/][^\\/]*$/, '');

  /** Where a path in the log is: relative ones are looked for by the log and in the project. */
  async function findPath(path: string) {
    const bases: string[] = [];
    if (log?.kind === 'file') bases.push(parentOf(log.target));
    const folder = mainFolder($activeProject);
    if (folder) bases.push(folder);
    return invoke<{ path: string; isDir: boolean } | null>('log_find_path', { path, bases });
  }

  async function openPath(part: Part) {
    const found = await findPath(part.path!);
    if (!found) return say(`Couldn't find ${part.path}`);
    if (found.isDir) {
      fileTabs.updateActivePath(found.path);
      goTo('files');
      return;
    }
    try {
      if (part.line) await openFileInEditorAt(found.path, folderName(found.path), part.line);
      else await openFileInEditor(found.path, folderName(found.path));
      goTo('editor');
    } catch {
      // Not text: it's shown where it is instead.
      showInFolder(found.path);
      goTo('files');
    }
  }

  async function revealPath(path: string) {
    const found = await findPath(path);
    if (!found) return say(`Couldn't find ${path}`);
    showInFolder(found.path);
    goTo('files');
  }

  function openPart(part: Part) {
    if (part.kind === 'url') openUrl(part.path!).catch((e) => say(String(e)));
    else if (part.kind === 'path') openPath(part);
  }

  // ── Picking lines and the menu ────────────────────────────────────────
  let selected = $state<number | null>(null);
  let menu = $state<{ x: number; y: number; line: number; part: Part | null } | null>(null);

  function onRowMenu(event: MouseEvent, line: number, part: Part | null) {
    event.preventDefault();
    selected = line;
    menu = { x: event.clientX, y: event.clientY, line, part };
  }

  function copy(text: string) {
    navigator.clipboard.writeText(text).then(() => say('Copied'));
    menu = null;
  }

  const textOf = (line: number) => cache.get(line)?.text ?? '';

  /** Shows a line among all the others, as when it was found with a filter on. */
  function showInContext(line: number) {
    menu = null;
    levels = [];
    onlyMatching = false;
    follow = false;
    selected = line;
    clearTimeout(searchTimer);
    runSearch().then(() => scrollToRow(line));
  }

  // ── Keys ──────────────────────────────────────────────────────────────
  function onKey(event: KeyboardEvent) {
    if (!active) return;
    if (event.key === 'Escape') {
      menu = null;
      menuOpen = false;
    }
    if (!log || pasting) return;
    const typing = event.target instanceof Element && event.target.closest('input, textarea');
    const ctrl = event.ctrlKey || event.metaKey;
    if (ctrl && event.key.toLowerCase() === 'f') {
      event.preventDefault();
      searchInput?.focus();
      searchInput?.select();
    } else if (event.key === 'F3') {
      event.preventDefault();
      goToMatch(event.shiftKey ? -1 : 1);
    } else if (!typing && ctrl && event.key === 'End') {
      event.preventDefault();
      setFollow(true);
    } else if (!typing && ctrl && event.key === 'Home') {
      event.preventDefault();
      follow = false;
      scrollToRow(0, 'top');
    } else if (!typing && ctrl && event.key.toLowerCase() === 'c' && selected !== null && !window.getSelection()?.toString()) {
      copy(textOf(selected));
    }
  }

  function onSearchKey(event: KeyboardEvent) {
    if (event.key === 'Enter') {
      event.preventDefault();
      goToMatch(event.shiftKey ? -1 : 1);
    } else if (event.key === 'Escape') {
      query = '';
    }
  }

  const linked = $derived(log?.kind === 'file' && $projectLinks.has('log', log.target));

  function toggleLinked(info: LogInfo) {
    toggleProjectLink('log', info.target, info.name).catch((e) => say(String(e)));
  }

  const kindIcon = (kind: string) => (kind === 'docker' ? '🐳' : kind === 'text' ? '📋' : '📄');

  onDestroy(() => {
    clearTimeout(searchTimer);
    clearTimeout(noticeTimer);
  });
</script>

<svelte:window onkeydown={onKey} onpaste={onPaste} onpointerdown={(e) => {
  if (!(e.target as HTMLElement).closest('.ctx-menu')) menu = null;
  if (!(e.target as HTMLElement).closest('.open-menu, .add-btn')) menuOpen = false;
}} />

{#snippet sources(compact: boolean)}
  <div class="sources" class:compact>
    <div class="source-actions">
      <button class="primary" onclick={() => attempt(pickFiles)}>Open file…</button>
      <button onclick={() => { menuOpen = false; pasting = true; }}>Paste text…</button>
    </div>
    {#if $activeProject && projectLogs.length}
      <div class="group">{$activeProject.name}</div>
      {#each projectLogs as path (path)}
        <button class="source" title={path} onclick={() => openRecent(path)}>
          <span class="source-name">📄 {folderName(path)}</span>
          <span class="source-path">{parentOf(path)}</span>
        </button>
      {/each}
    {/if}
    {#if recent.length}
      <div class="group">Recent</div>
      {#each recent.slice(0, compact ? 8 : 15) as path (path)}
        <button class="source" title={path} onclick={() => openRecent(path)}>
          <span class="source-name">📄 {folderName(path)}</span>
          <span class="source-path">{parentOf(path)}</span>
        </button>
      {/each}
    {/if}
    <div class="group">Docker containers</div>
    {#if dockerList === null}
      <div class="hint">Looking…</div>
    {:else if dockerList.length === 0}
      <div class="hint">No containers, or Docker isn't running.</div>
    {:else}
      {#each dockerList as c (c.id)}
        <button class="source" onclick={() => attempt(() => openDockerLog(c.id, c.name))}>
          <span class="source-name">🐳 {c.name}</span>
          <span class="source-path">{c.image} · {c.state}</span>
        </button>
      {/each}
    {/if}
  </div>
{/snippet}

<div class="logs">
  <div class="tabs">
    {#each $openLogs as tab (tab.id)}
      <div
        class="tab"
        class:active={tab.id === $activeLogId}
        role="tab"
        tabindex="0"
        aria-selected={tab.id === $activeLogId}
        title={tab.kind === 'file' ? tab.target : tab.name}
        onclick={() => activeLogId.set(tab.id)}
        onkeydown={(e) => e.key === 'Enter' && activeLogId.set(tab.id)}
        onauxclick={(e) => e.button === 1 && closeLog(tab.id)}
      >
        <span class="tab-icon">{kindIcon(tab.kind)}</span>
        <span class="tab-name">{tab.name}</span>
        {#if tab.counts[5] + tab.counts[6] > 0}
          <span class="tab-errors" title="Errors">{(tab.counts[5] + tab.counts[6]).toLocaleString()}</span>
        {/if}
        <button class="tab-close" title="Close" onclick={(e) => { e.stopPropagation(); closeLog(tab.id); }}>×</button>
      </div>
    {/each}
    <button class="add-btn" title="Open a log" onclick={openMenu}>+</button>
  </div>
  {#if menuOpen}
    <div class="open-menu">{@render sources(true)}</div>
  {/if}

  {#if error}
    <div class="error-bar">
      <span>{error}</span>
      <button onclick={() => (error = '')}>×</button>
    </div>
  {/if}

  {#if !log}
    <div class="empty">
      <div class="empty-card">
        <h2>Log Viewer</h2>
        <p>Open a log file, a Docker container's logs, or paste text (Ctrl+V works anywhere here). Errors and warnings are colored, and paths and links can be clicked.</p>
        {@render sources(false)}
      </div>
    </div>
  {:else}
    <div class="toolbar">
      <div class="levels">
        {#each LEVELS as level (level.id)}
          {#if log.counts[level.id] > 0}
            <button
              class="chip"
              class:on={levels.includes(level.id)}
              style:--c={level.color}
              title={levels.includes(level.id) ? `Stop showing only these` : `Show only ${level.plural.toLowerCase()}`}
              onclick={() => toggleLevel(level.id)}
            >
              <span class="dot"></span>{level.plural}<span class="n">{log.counts[level.id].toLocaleString()}</span>
            </button>
          {/if}
        {/each}
      </div>
      <div class="search" class:bad={!!searchError}>
        <input
          bind:this={searchInput}
          bind:value={query}
          placeholder="Search (Ctrl+F)"
          spellcheck="false"
          onkeydown={onSearchKey}
        />
        <button class="toggle" class:on={matchCase} title="Match case" onclick={() => (matchCase = !matchCase)}>Aa</button>
        <button class="toggle" class:on={regex} title="Regular expression" onclick={() => (regex = !regex)}>.*</button>
        <span class="count" title={searchError}>
          {#if searching}…{:else if searchError}Bad pattern{:else if query}{current >= 0 ? `${(current + 1).toLocaleString()} of ` : ''}{matches.length.toLocaleString()}{matches.length >= 2_000_000 ? '+' : ''}{/if}
        </span>
        <button class="toggle" title="Previous (Shift+Enter)" disabled={!matches.length} onclick={() => goToMatch(-1)}>↑</button>
        <button class="toggle" title="Next (Enter)" disabled={!matches.length} onclick={() => goToMatch(1)}>↓</button>
        <button class="toggle wide" class:on={onlyMatching} title="Hide lines without it" onclick={() => (onlyMatching = !onlyMatching)}>Only matching</button>
      </div>
    </div>

    <div class="view">
      <div class="scroller" bind:this={scroller} onscroll={onScroll} style:--gutter={gutter}>
        <div class="sizer" style:height="{sizerH}px" style:width={widest > viewW ? `${widest}px` : '100%'}>
          <div class="rows" bind:this={rowsEl} style:transform="translateY({rowsY}px)">
            {#each rows as r (r.row)}
              {@const color = LEVELS.find((l) => l.id === r.level)?.color}
              <div
                class="row lvl-{r.level}"
                class:selected={selected === r.line}
                class:match={pattern && current >= 0 && matches[current] === r.line}
                style:--lc={color}
                role="presentation"
                onclick={() => (selected = r.line)}
                oncontextmenu={(e) => onRowMenu(e, r.line, null)}
              >
                <span class="num">{(r.line + 1).toLocaleString('en-US').replaceAll(',', ' ')}</span>
                <span class="text">
                  {#if r.parts}
                    {#each r.parts as part, i (i)}
                      {#if part.kind === 'path' || part.kind === 'url'}
                        <!-- svelte-ignore a11y_no_static_element_interactions -->
                        <span
                          class="link {part.kind}"
                          class:found={part.found}
                          role="link"
                          tabindex="-1"
                          title={part.kind === 'url' ? `Open ${part.path}` : `Open${part.line ? ` at line ${part.line}` : ''} · right-click for more`}
                          onclick={(e) => { e.stopPropagation(); openPart(part); }}
                          onkeydown={(e) => e.key === 'Enter' && openPart(part)}
                          oncontextmenu={(e) => { e.stopPropagation(); onRowMenu(e, r.line, part); }}
                        >{part.text}</span>
                      {:else}
                        <span class={part.kind} class:found={part.found}>{part.text}</span>
                      {/if}
                    {/each}
                  {:else}
                    <span class="loading">&nbsp;</span>
                  {/if}
                </span>
              </div>
            {/each}
          </div>
        </div>
        {#if count === 0 && !searching}
          <div class="nothing">{filtering ? 'No lines match.' : 'This log is empty.'}</div>
        {/if}
      </div>
      {#if unseen > 0 && !follow}
        <button class="new-lines" onclick={() => setFollow(true)}>↓ {unseen.toLocaleString()} new line{unseen === 1 ? '' : 's'}</button>
      {/if}
      {#if notice}<div class="notice">{notice}</div>{/if}
    </div>

    <div class="status">
      <span class="kind">{log.kind === 'docker' ? 'Container' : log.kind === 'text' ? 'Pasted' : 'File'}</span>
      {#if log.kind === 'file'}
        <button class="path-btn" title="Show in File Manager" onclick={() => revealPath(log.target)}>{log.target}</button>
      {:else}
        <span class="target">{log.name}</span>
      {/if}
      <span class="grow"></span>
      <span>{filtering ? `${count.toLocaleString()} of ` : ''}{log.lines.toLocaleString()} lines · {formatBytes(log.bytes)}</span>
      {#if log.kind === 'file' && $activeProject}
        <button class="link-btn" class:linked onclick={() => toggleLinked(log)} title={linked ? `Linked to ${$activeProject.name}: click to unlink` : `Link to ${$activeProject.name}`}>
          {linked ? '✓ In project' : '+ Project'}
        </button>
      {/if}
      {#if log.kind !== 'text'}
        <button class="follow" class:on={follow} title="Keep showing the newest lines (Ctrl+End)" onclick={() => setFollow(!follow)}>
          <span class="pulse"></span>Follow
        </button>
      {/if}
    </div>
  {/if}
</div>

{#if menu}
  <div class="ctx-menu" style:left="{menu.x}px" style:top="{menu.y}px">
    {#if menu.part?.kind === 'path'}
      {@const part = menu.part}
      <button onclick={() => { menu = null; openPath(part); }}>Open{part.line ? ` at line ${part.line}` : ''}</button>
      <button onclick={() => { menu = null; revealPath(part.path!); }}>Show in File Manager</button>
      <button onclick={() => copy(part.path!)}>Copy path</button>
      <hr />
    {:else if menu.part?.kind === 'url'}
      {@const part = menu.part}
      <button onclick={() => { menu = null; openPart(part); }}>Open link</button>
      <button onclick={() => copy(part.path!)}>Copy link</button>
      <hr />
    {/if}
    <button onclick={() => copy(textOf(menu!.line))}>Copy line</button>
    {#if filtering}
      {@const line = menu.line}
      <button onclick={() => showInContext(line)}>Show among all lines</button>
    {/if}
  </div>
{/if}

{#if pasting}
  <div class="modal-back" role="presentation" onclick={() => (pasting = false)}>
    <div class="modal" role="dialog" aria-label="Paste a log" tabindex="-1" onclick={(e) => e.stopPropagation()} onkeydown={(e) => e.key === 'Escape' && (pasting = false)}>
      <h3>Paste a log</h3>
      <!-- svelte-ignore a11y_autofocus -->
      <textarea bind:value={pasted} autofocus spellcheck="false" placeholder="Paste here (Ctrl+V)"
        onkeydown={(e) => e.key === 'Enter' && (e.ctrlKey || e.metaKey) && submitPaste()}></textarea>
      <div class="modal-actions">
        <button onclick={() => (pasting = false)}>Cancel</button>
        <button class="primary" disabled={!pasted.trim()} onclick={submitPaste}>Open (Ctrl+Enter)</button>
      </div>
    </div>
  </div>
{/if}

<style>
  .logs {
    position: relative;
    display: flex;
    flex-direction: column;
    flex: 1;
    height: 100%;
    min-height: 0;
    background: var(--bg-main);
    color: var(--text-main);
  }
  button {
    font: inherit;
    color: inherit;
    background: var(--bg-input);
    border: 1px solid var(--border);
    border-radius: 6px;
    padding: 4px 10px;
    cursor: pointer;
  }
  button:hover:not(:disabled) {
    border-color: var(--border-focus);
  }
  button:disabled {
    opacity: 0.4;
    cursor: default;
  }
  .primary {
    background: var(--border-focus);
    border-color: var(--border-focus);
    color: var(--accent-text);
  }

  /* Tabs */
  .tabs {
    position: relative;
    display: flex;
    align-items: stretch;
    gap: 2px;
    padding: 6px 8px 0;
    border-bottom: 1px solid var(--border);
    background: var(--bg-panel);
    overflow-x: auto;
    flex-shrink: 0;
  }
  .tab {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 5px 6px 5px 10px;
    max-width: 240px;
    border: 1px solid transparent;
    border-bottom: none;
    border-radius: 6px 6px 0 0;
    cursor: pointer;
    color: var(--text-muted);
    font-size: 13px;
    white-space: nowrap;
  }
  .tab:hover {
    background: var(--hover-bg);
  }
  .tab.active {
    background: var(--bg-main);
    border-color: var(--border);
    color: var(--text-main);
    margin-bottom: -1px;
  }
  .tab-name {
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .tab-errors {
    font-size: 11px;
    padding: 0 5px;
    border-radius: 8px;
    background: color-mix(in srgb, #f87171 25%, transparent);
    color: #f87171;
  }
  .tab-close {
    border: none;
    background: none;
    padding: 0 4px;
    opacity: 0.5;
  }
  .tab-close:hover {
    opacity: 1;
  }
  .add-btn {
    align-self: center;
    border: none;
    background: none;
    font-size: 18px;
    padding: 0 10px;
    color: var(--text-muted);
  }
  .add-btn:hover {
    color: var(--text-main);
  }
  .open-menu {
    position: absolute;
    top: 38px;
    left: 8px;
    z-index: 50;
    width: 340px;
    max-height: 70vh;
    overflow-y: auto;
    background: var(--bg-panel);
    border: 1px solid var(--border);
    border-radius: 8px;
    box-shadow: 0 10px 30px rgba(0, 0, 0, 0.4);
    padding: 10px;
  }

  /* Ways to open a log */
  .sources {
    display: flex;
    flex-direction: column;
    gap: 2px;
    text-align: left;
  }
  .source-actions {
    display: flex;
    gap: 8px;
    margin-bottom: 6px;
  }
  .group {
    margin: 10px 0 4px;
    font-size: 11px;
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: var(--text-muted);
  }
  .source {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 1px;
    border: none;
    background: none;
    padding: 5px 8px;
    text-align: left;
  }
  .source:hover {
    background: var(--hover-bg);
  }
  .source-name {
    font-size: 13px;
  }
  .source-path {
    font-size: 11px;
    color: var(--text-muted);
    max-width: 100%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .hint {
    font-size: 12px;
    color: var(--text-muted);
    padding: 2px 8px;
  }

  .empty {
    flex: 1;
    overflow-y: auto;
    display: flex;
    justify-content: center;
    padding: 48px 16px;
  }
  .empty-card {
    width: min(520px, 100%);
  }
  .empty-card h2 {
    margin: 0 0 6px;
    font-size: 20px;
  }
  .empty-card p {
    margin: 0 0 18px;
    color: var(--text-muted);
    line-height: 1.5;
  }

  .error-bar {
    display: flex;
    justify-content: space-between;
    align-items: center;
    padding: 6px 12px;
    background: color-mix(in srgb, #f87171 15%, var(--bg-main));
    color: #f87171;
    font-size: 13px;
  }
  .error-bar button {
    border: none;
    background: none;
  }

  /* Filters and search */
  .toolbar {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px 16px;
    padding: 8px 10px;
    border-bottom: 1px solid var(--border);
    flex-shrink: 0;
  }
  .levels {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  .chip {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 12px;
    padding: 3px 9px;
    border-radius: 999px;
    border-color: color-mix(in srgb, var(--c) 35%, var(--border));
  }
  .chip .dot {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: var(--c);
  }
  .chip .n {
    color: var(--text-muted);
    font-variant-numeric: tabular-nums;
  }
  .chip.on {
    background: color-mix(in srgb, var(--c) 22%, var(--bg-input));
    border-color: var(--c);
  }
  .chip.on .n {
    color: inherit;
  }
  .search {
    display: flex;
    align-items: center;
    gap: 4px;
    margin-left: auto;
  }
  .search input {
    width: 240px;
    padding: 5px 8px;
    border-radius: 6px;
    border: 1px solid var(--border);
    background: var(--bg-input);
    color: var(--text-main);
    font: inherit;
    font-size: 13px;
  }
  .search input:focus {
    outline: none;
    border-color: var(--border-focus);
  }
  .search.bad input {
    border-color: #f87171;
  }
  .toggle {
    padding: 3px 7px;
    font-size: 12px;
    font-family: var(--font-mono, monospace);
  }
  .toggle.wide {
    font-family: inherit;
  }
  .toggle.on {
    background: color-mix(in srgb, var(--border-focus) 25%, var(--bg-input));
    border-color: var(--border-focus);
  }
  .count {
    min-width: 64px;
    text-align: center;
    font-size: 12px;
    color: var(--text-muted);
    font-variant-numeric: tabular-nums;
  }

  /* The lines */
  .view {
    position: relative;
    flex: 1;
    min-height: 0;
  }
  .scroller {
    position: absolute;
    inset: 0;
    overflow: auto;
    /* The rows are moved by hand; the browser mustn't move the scroll position to follow them. */
    overflow-anchor: none;
    font-family: var(--font-mono, 'Cascadia Code', Consolas, monospace);
    font-size: 12.5px;
  }
  .sizer {
    position: relative;
    min-width: 100%;
  }
  .rows {
    position: absolute;
    top: 0;
    left: 0;
    min-width: 100%;
    will-change: transform;
  }
  .row {
    display: flex;
    height: 20px;
    line-height: 20px;
    white-space: pre;
    border-left: 3px solid transparent;
  }
  .row:hover {
    background: var(--hover-bg);
  }
  .row.lvl-4 {
    background: color-mix(in srgb, var(--lc) 7%, transparent);
    border-left-color: color-mix(in srgb, var(--lc) 70%, transparent);
  }
  .row.lvl-5,
  .row.lvl-6 {
    background: color-mix(in srgb, var(--lc) 11%, transparent);
    border-left-color: var(--lc);
  }
  .row.lvl-6 .text {
    font-weight: 600;
  }
  .row.selected {
    background: var(--selection);
  }
  .row.match {
    box-shadow: inset 0 0 0 1px var(--border-focus);
  }
  .num {
    position: sticky;
    left: 0;
    z-index: 1;
    flex-shrink: 0;
    width: var(--gutter);
    padding: 0 10px 0 6px;
    text-align: right;
    color: var(--text-muted);
    opacity: 0.6;
    background: var(--bg-main);
    user-select: none;
    box-sizing: content-box;
  }
  .text {
    padding-right: 24px;
  }
  .time {
    color: var(--text-muted);
  }
  .level {
    color: var(--lc);
    font-weight: 700;
  }
  .row.lvl-0 .level {
    color: inherit;
  }
  .link {
    cursor: pointer;
    text-decoration: underline;
    text-decoration-color: color-mix(in srgb, currentColor 40%, transparent);
    text-underline-offset: 2px;
  }
  .link.path {
    color: #4fd6be;
  }
  .link.url {
    color: #5b9cf0;
  }
  .link:hover {
    text-decoration-color: currentColor;
  }
  .found {
    background: color-mix(in srgb, #fbbf24 40%, transparent);
    color: var(--text-main);
    border-radius: 2px;
  }
  .nothing {
    position: absolute;
    top: 40px;
    left: 0;
    right: 0;
    text-align: center;
    color: var(--text-muted);
    font-family: system-ui, sans-serif;
  }
  .new-lines {
    position: absolute;
    bottom: 14px;
    left: 50%;
    transform: translateX(-50%);
    border-radius: 999px;
    background: var(--border-focus);
    border-color: var(--border-focus);
    color: var(--accent-text);
    box-shadow: 0 4px 14px rgba(0, 0, 0, 0.35);
  }
  .notice {
    position: absolute;
    top: 10px;
    right: 16px;
    padding: 6px 12px;
    border-radius: 6px;
    background: var(--bg-panel);
    border: 1px solid var(--border);
    font-size: 12px;
    box-shadow: 0 4px 14px rgba(0, 0, 0, 0.3);
  }

  /* Status bar */
  .status {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 4px 10px;
    border-top: 1px solid var(--border);
    background: var(--bg-panel);
    font-size: 12px;
    color: var(--text-muted);
    flex-shrink: 0;
    white-space: nowrap;
  }
  .status button {
    padding: 2px 8px;
    font-size: 12px;
  }
  .kind {
    font-weight: 600;
  }
  .path-btn {
    border: none;
    background: none;
    overflow: hidden;
    text-overflow: ellipsis;
    min-width: 0;
    flex-shrink: 1;
  }
  .path-btn:hover {
    text-decoration: underline;
  }
  .target {
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .grow {
    flex: 1;
  }
  .link-btn.linked {
    border-color: var(--border-focus);
    color: var(--border-focus);
  }
  .follow {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .follow .pulse {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--text-muted);
  }
  .follow.on {
    border-color: #4ade80;
    color: #4ade80;
  }
  .follow.on .pulse {
    background: #4ade80;
    animation: pulse 1.6s ease-in-out infinite;
  }
  @keyframes pulse {
    50% {
      opacity: 0.3;
    }
  }

  /* Menus */
  .ctx-menu {
    position: fixed;
    z-index: 100;
    min-width: 190px;
    padding: 4px;
    background: var(--bg-panel);
    border: 1px solid var(--border);
    border-radius: 8px;
    box-shadow: 0 10px 30px rgba(0, 0, 0, 0.4);
    display: flex;
    flex-direction: column;
  }
  .ctx-menu button {
    border: none;
    background: none;
    text-align: left;
    padding: 6px 10px;
    font-size: 13px;
  }
  .ctx-menu button:hover {
    background: var(--hover-bg);
  }
  .ctx-menu hr {
    border: none;
    border-top: 1px solid var(--border);
    margin: 4px 0;
  }
  .modal-back {
    position: fixed;
    inset: 0;
    z-index: 200;
    background: rgba(0, 0, 0, 0.45);
    display: flex;
    align-items: center;
    justify-content: center;
  }
  .modal {
    width: min(760px, 92vw);
    padding: 16px;
    background: var(--bg-panel);
    border: 1px solid var(--border);
    border-radius: 10px;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .modal h3 {
    margin: 0;
    font-size: 15px;
  }
  .modal textarea {
    height: 50vh;
    resize: vertical;
    padding: 8px;
    background: var(--bg-input);
    color: var(--text-main);
    border: 1px solid var(--border);
    border-radius: 6px;
    font-family: var(--font-mono, monospace);
    font-size: 12px;
    white-space: pre;
  }
  .modal-actions {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
  }
</style>
