<script lang="ts">
  // The Project page: tiles showing what the active project links to, from its folder to its
  // containers, laid out on a grid where they can be dragged anywhere, resized and hidden
  // (see projectLayout). Without a project, it lists them. The ? button explains what a project does.
  import './tiles.css';
  import type { Component } from 'svelte';
  import { activeProject, linksOf, mainFolder, mainFolderMissing, projects, type LinkKind, type Project } from '$lib/stores/projectStore';
  import { locateFolder, projectEditor, switchProject } from '$lib/projects/switchProject';
  import { linkSections, readLinkables } from '$lib/projects/projectItems';
  import {
    COLUMNS,
    DEFAULT_COLORS,
    MAX_H,
    MIN_H,
    MIN_W,
    hideTile,
    layoutOf,
    pageLayouts,
    colorTile,
    placeTile,
    resetPlaces,
    saveLayout,
    showTile,
    shownTiles,
    tidy,
    type Box,
    type PageLayout,
    type TileChrome,
    type TileId,
  } from '$lib/projects/projectLayout';
  import { tagHue } from '$lib/stores/snippetStore';
  import { sharedProjects } from '$lib/stores/teamServerStore';
  import FolderTile from './tiles/FolderTile.svelte';
  import GanttTile from './tiles/GanttTile.svelte';
  import VaultTile from './tiles/VaultTile.svelte';
  import SnippetsTile from './tiles/SnippetsTile.svelte';
  import SqlTile from './tiles/SqlTile.svelte';
  import DockerTile from './tiles/DockerTile.svelte';
  import LogsTile from './tiles/LogsTile.svelte';
  import TimeTile from './tiles/TimeTile.svelte';

  let { active = false }: { active?: boolean } = $props();

  type TileComponent = Component<{ tile: TileChrome; active: boolean }>;
  const TILES: Record<TileId, { component: TileComponent; title: string }> = {
    folder: { component: FolderTile, title: 'Folder' },
    gantt: { component: GanttTile, title: 'Gantt' },
    vault: { component: VaultTile, title: 'Vault' },
    snippets: { component: SnippetsTile, title: 'Snippets' },
    sql: { component: SqlTile, title: 'Databases' },
    docker: { component: DockerTile, title: 'Docker' },
    logs: { component: LogsTile, title: 'Logs' },
    time: { component: TimeTile, title: 'Time' },
  };

  // Read fresh each time the page is opened, as things may have been made since.
  $effect(() => {
    if (active) readLinkables();
  });

  const project = $derived($activeProject);
  const mainLink = $derived(project?.links.find((l) => l.kind === 'folder' && l.main) ?? null);
  const saved = $derived(project ? layoutOf($pageLayouts, project.id) : null);

  /** The layout while a tile is being dragged or resized, saved when it's let go. */
  let draft = $state<PageLayout | null>(null);
  const layout = $derived(draft ?? saved);
  const shown = $derived(layout ? shownTiles(layout) : []);

  let customizing = $state(false);
  let helpOpen = $state(false);

  // ── The grid ────────────────────────────────────────────────────────────
  const ROW = 56;
  const GAP = 14;
  let grid = $state<HTMLElement>();
  let scroller = $state<HTMLElement>();
  let gridWidth = $state(1000);
  /** Too narrow for columns: the tiles go one under another, at their own heights. */
  const narrow = $derived(gridWidth < 720);
  const column = $derived((gridWidth - GAP * (COLUMNS - 1)) / COLUMNS);
  const pitchX = $derived(column + GAP);
  const pitchY = ROW + GAP;

  $effect(() => {
    if (!grid) return;
    const observer = new ResizeObserver(([entry]) => (gridWidth = entry.contentRect.width));
    observer.observe(grid);
    return () => observer.disconnect();
  });

  /** In narrow windows, in the order they're in from the top. */
  const stacked = $derived(layout ? [...shown].sort((a, b) => layout.boxes[a].y - layout.boxes[b].y || layout.boxes[a].x - layout.boxes[b].x) : []);
  /** Where the lowest tile ends, in rows. */
  const bottom = $derived(layout ? Math.max(0, ...shown.map((id) => layout.boxes[id].y + layout.boxes[id].h)) : 0);

  // While customizing, the grid fills what's left of the window, so that there's room to
  // drop a tile anywhere on screen without the page changing size under it. It only grows
  // once a tile is taken down to the last row, which is when the page has to scroll.
  const PAD_BOTTOM = 40;
  let fitRows = $state(0);

  function measure() {
    if (!grid || !scroller) return;
    const top = grid.getBoundingClientRect().top - scroller.getBoundingClientRect().top + scroller.scrollTop;
    fitRows = Math.max(0, Math.floor((scroller.clientHeight - top - PAD_BOTTOM + GAP) / pitchY));
  }

  $effect(() => {
    if (!scroller) return;
    const observer = new ResizeObserver(measure);
    observer.observe(scroller);
    return () => observer.disconnect();
  });
  // The bar above the grid comes and goes with Customize.
  $effect(() => {
    void customizing;
    requestAnimationFrame(measure);
  });


  type Gesture = {
    id: TileId;
    kind: 'move' | 'resize';
    base: PageLayout;
    start: Box;
    /** Where the mouse went down, and how far the page was scrolled then. */
    x: number;
    y: number;
    scroll: number;
    /** Where in the tile it was picked up. */
    dx: number;
    dy: number;
  };
  let gesture = $state<Gesture | null>(null);
  /** Where the mouse is now, kept for scrolling the page while it stays still. */
  let pointer = { x: 0, y: 0 };

  // Tiles are placed in pixels rather than as CSS grid areas, so that they can slide from
  // one cell to another, and the one being dragged can follow the mouse between them.
  type Rect = { left: number; top: number; width: number; height: number };
  const rectOf = (b: Box): Rect => ({ left: b.x * pitchX, top: b.y * pitchY, width: b.w * pitchX - GAP, height: b.h * pitchY - GAP });

  /** Where the tile being dragged or resized is drawn: under the mouse, not snapped. */
  let held = $state<Rect | null>(null);
  /** Where it will go when it's let go: a shadow on the grid. */
  const landing = $derived(gesture && layout ? rectOf(layout.boxes[gesture.id]) : null);

  /**
   * How many rows tall the grid is. While customizing it fills the window, and while a tile
   * is held there's always a row below it, so that the page can scroll to take it further.
   */
  const gridRows = $derived.by(() => {
    if (!customizing) return bottom;
    const base = Math.max(fitRows, bottom);
    if (!held) return base;
    const reach = Math.ceil((held.top + held.height + GAP) / pitchY);
    return reach >= base ? reach + 1 : base;
  });

  function begin(e: PointerEvent, id: TileId, kind: Gesture['kind']) {
    if (!customizing || narrow || !saved || e.button !== 0) return;
    if (kind === 'move' && (e.target as HTMLElement).closest('button, select, input, a, .resize')) return;
    e.preventDefault();
    e.stopPropagation();
    const cell = (e.currentTarget as HTMLElement).closest('.cell') as HTMLElement;
    const rect = cell.getBoundingClientRect();
    // The mouse stays the tile's while it's held, even outside the window.
    cell.setPointerCapture(e.pointerId);
    pointer = { x: e.clientX, y: e.clientY };
    gesture = {
      id,
      kind,
      base: saved,
      start: saved.boxes[id],
      x: e.clientX,
      y: e.clientY,
      scroll: scroller?.scrollTop ?? 0,
      dx: e.clientX - rect.left,
      dy: e.clientY - rect.top,
    };
    held = rectOf(saved.boxes[id]);
    requestAnimationFrame(autoScroll);
  }

  /** Puts the held tile under the mouse, and the others where that leaves room for them. */
  function follow() {
    if (!gesture || !grid) return;
    const g = gesture;
    const start = rectOf(g.start);
    let box: Box;
    if (g.kind === 'move') {
      const area = grid.getBoundingClientRect();
      const left = Math.min(Math.max(pointer.x - g.dx - area.left, -GAP), gridWidth - start.width + GAP);
      const top = Math.max(pointer.y - g.dy - area.top, -GAP);
      held = { ...start, left, top };
      box = { ...g.start, x: Math.round(left / pitchX), y: Math.round(top / pitchY) };
    } else {
      // What the page has scrolled since counts too, so a tile keeps growing as it scrolls.
      const scrolled = (scroller?.scrollTop ?? 0) - g.scroll;
      const width = Math.min(Math.max(start.width + pointer.x - g.x, MIN_W * pitchX - GAP), gridWidth - start.left);
      const height = Math.min(Math.max(start.height + pointer.y - g.y + scrolled, MIN_H * pitchY - GAP), MAX_H * pitchY - GAP);
      held = { ...start, width, height };
      box = { ...g.start, w: Math.round((width + GAP) / pitchX), h: Math.round((height + GAP) / pitchY) };
    }
    const now = (draft ?? g.base).boxes[g.id];
    const next = placeTile(g.base, g.id, box);
    const b = next.boxes[g.id];
    if (b.x !== now.x || b.y !== now.y || b.w !== now.w || b.h !== now.h || !draft) draft = next;
  }

  function onPointerMove(e: PointerEvent) {
    if (!gesture) return;
    pointer = { x: e.clientX, y: e.clientY };
    follow();
  }

  /**
   * While a tile is held near the top or bottom of the window, the page keeps scrolling, the
   * faster the closer it is to the edge, and the tile goes along with it.
   */
  const EDGE = 70;
  /** Pixels a second at the very edge: about six rows. */
  const TOP_SPEED = 420;
  let lastFrame = 0;
  let carry = 0;
  function autoScroll(time: number) {
    if (!gesture) {
      lastFrame = 0;
      return;
    }
    const seconds = lastFrame ? Math.min((time - lastFrame) / 1000, 0.05) : 0;
    lastFrame = time;
    if (scroller && seconds) {
      const view = scroller.getBoundingClientRect();
      // From 0 where the edge zone starts to 1 at the edge of the window, or past it.
      const below = Math.min((pointer.y - (view.bottom - EDGE)) / EDGE, 1);
      const above = Math.min((view.top + EDGE - pointer.y) / EDGE, 1);
      const speed = below > 0 ? below * TOP_SPEED : above > 0 ? -above * TOP_SPEED : 0;
      // The page scrolls in whole pixels; what's left over carries on to the next frame.
      carry = speed ? carry + speed * seconds : 0;
      const whole = Math.trunc(carry);
      if (whole) {
        carry -= whole;
        const before = scroller.scrollTop;
        scroller.scrollTop += whole;
        if (scroller.scrollTop !== before) follow();
      }
    }
    requestAnimationFrame(autoScroll);
  }

  function onPointerUp() {
    if (!gesture) return;
    if (draft && project) saveLayout(project.id, tidy(draft));
    draft = null;
    gesture = null;
    held = null;
  }

  /** A color being tried out in the color picker, before it's chosen. */
  let trying = $state<{ id: TileId; color: string | null } | null>(null);

  function chrome(id: TileId): TileChrome {
    const chosen = trying?.id === id ? trying.color : layout?.colors[id];
    return {
      customizing,
      dragging: gesture?.id === id,
      color: chosen ?? DEFAULT_COLORS[id],
      usual: !chosen,
      onhide: () => project && saved && saveLayout(project.id, hideTile(saved, id)),
      oncolor: (color, save) => {
        if (!save) {
          trying = { id, color };
          return;
        }
        trying = null;
        if (project && saved) saveLayout(project.id, colorTile(saved, id, color));
      },
    };
  }

  const show = (id: TileId) => project && saved && saveLayout(project.id, showTile(saved, id));

  function place(id: TileId) {
    const b = layout!.boxes[id];
    if (narrow) return `grid-row: span ${b.h}`;
    const r = gesture?.id === id && held ? held : rectOf(b);
    return `transform: translate(${r.left}px, ${r.top}px); width: ${r.width}px; height: ${r.height}px`;
  }

  const KIND_WORDS: Record<LinkKind, [string, string]> = {
    folder: ['folder', 'folders'],
    gantt: ['chart', 'charts'],
    'vault-node': ['node', 'nodes'],
    snippet: ['snippet', 'snippets'],
    sql: ['connection', 'connections'],
    container: ['container', 'containers'],
    log: ['log', 'logs'],
    command: ['command', 'commands'],
  };

  /** Like "2 folders · 1 chart · 3 snippets". */
  function summary(p: Project) {
    const parts = (Object.keys(KIND_WORDS) as LinkKind[])
      .map((kind) => [kind, p.links.filter((l) => l.kind === kind).length] as const)
      .filter(([, n]) => n > 0)
      .map(([kind, n]) => `${n} ${KIND_WORDS[kind][n === 1 ? 0 : 1]}`);
    return parts.join(' · ') || 'Nothing linked yet';
  }

  const initials = (name: string) =>
    name
      .split(/\s+/)
      .filter(Boolean)
      .slice(0, 2)
      .map((w) => w[0].toUpperCase())
      .join('');

  const edit = (id: string) => projectEditor.set({ mode: 'edit', id });

  function onWindowKeydown(e: KeyboardEvent) {
    if (e.key === 'Escape' && helpOpen) helpOpen = false;
    if (e.key === 'Escape' && gesture) {
      draft = null;
      gesture = null;
      held = null;
    }
  }
</script>

<svelte:window onkeydown={onWindowKeydown} onpointermove={onPointerMove} onpointerup={onPointerUp} onpointercancel={onPointerUp} />

<div class="project-view" bind:this={scroller}>
  {#if project && layout}
    <header style:--hue={tagHue(project.name)}>
      <span class="avatar" aria-hidden="true">{initials(project.name)}</span>
      <div class="title">
        <h1>
          {project.name}
          {#if $sharedProjects.find((p) => p.id === project.id)}
            {@const shared = $sharedProjects.find((p) => p.id === project.id)!}
            <button
              class="shared"
              onclick={() => edit(project.id)}
              title={[
                'Shared on the team server: it, its Gantt charts and its saved commands sync with everyone in it.',
                shared.online.length ? `Online now: ${shared.online.join(', ')}` : '',
                'Click for more.',
              ].filter(Boolean).join('\n')}
            >
              {#if shared.online.length}<span class="online-dot" aria-label="{shared.online.length} online"></span>{/if}
              Shared{shared.member_count > 1 ? ` · ${shared.member_count} people` : ''}{shared.online.length ? ` · ${shared.online.length} online` : ''}
            </button>
          {/if}
        </h1>
        <span class="sub" class:missing={$mainFolderMissing || mainLink?.missing}>
          {mainFolder(project) ?? 'No folder linked'}{mainLink?.missing ? ' — not on this computer' : $mainFolderMissing ? " — can't be found" : ''}
          {#if mainLink?.missing}
            <button class="inline" onclick={() => locateFolder(mainLink)}>Choose where it is…</button>
          {/if}
        </span>
      </div>
      <span class="grow"></span>
      <div class="actions">
        <button class="round" class:on={helpOpen} onclick={() => (helpOpen = !helpOpen)} aria-expanded={helpOpen} aria-label="What a project does" title="What a project does">?</button>
        <button class:on={customizing} onclick={() => (customizing = !customizing)}>{customizing ? 'Done' : 'Customize'}</button>
        <button onclick={() => edit(project.id)}>Rename or change folders…</button>
        <button onclick={() => switchProject(null)}>Leave project</button>
      </div>

      {#if helpOpen}
        <div class="help" role="dialog" aria-label="What a project does">
          <button class="close" onclick={() => (helpOpen = false)} aria-label="Close">×</button>
          <h2>What a project does</h2>
          <p>
            A project links to the folders, charts, notes, snippets, databases, containers and log files of something you work on. They stay
            where they are; nothing is moved or copied.
          </p>
          <h3>While you're in {project.name}</h3>
          <ul>
            <li>The <strong>terminal, File Manager, Editor and Git</strong> start in its main folder.</li>
            <li>The <strong>Gantt Chart</strong> opens on its chart, and the <strong>Vault</strong> selects its main node, where new notes go.</li>
            <li>In <strong>Snippets, SQL, Docker, Gantt, the Vault, the Log Viewer and the saved commands beside the terminal</strong>, what's linked comes first, marked "In {project.name}".</li>
            <li>New snippets, Gantt charts, SQL connections, Docker databases and saved commands you make are linked to it.</li>
          </ul>
          <h3>Linking from inside the tools</h3>
          <ul>
            {#each $linkSections as section (section.kind)}
              <li><strong>{section.tool}:</strong> {section.how}</li>
            {/each}
          </ul>
          <p class="muted">Or use "+ Link more…" at the bottom of each tile here. Customize lets you drag tiles anywhere on the grid, resize them from their corner, change their colors, and hide the ones you don't need.</p>
        </div>
      {/if}
    </header>

    {#if customizing}
      <div class="customize-bar">
        <span>{narrow ? 'Make the window wider to move and resize tiles.' : 'Drag a tile to move it, and its corner to resize it. Color changes its color.'}</span>
        {#if layout.hidden.length}
          <span class="muted">Hidden:</span>
          {#each layout.hidden as id (id)}
            <button class="add" onclick={() => show(id)}>+ {TILES[id].title}</button>
          {/each}
        {/if}
        <span class="grow"></span>
        <button onclick={() => resetPlaces(project.id)} title="Put the tiles back where they start. Their colors stay.">Reset layout</button>
      </div>
    {/if}

    <div
      class="grid"
      class:narrow
      class:customizing={customizing && !narrow}
      class:busy={gesture}
      role="list"
      bind:this={grid}
      style:--row="{ROW}px"
      style:--gap="{GAP}px"
      style:--col="{column}px"
      style:height={narrow ? undefined : `${Math.max(gridRows * pitchY - GAP, 0)}px`}
    >
      {#if landing && !narrow}
        <div class="landing" style="transform: translate({landing.left}px, {landing.top}px); width: {landing.width}px; height: {landing.height}px"></div>
      {/if}
      {#each narrow ? stacked : shown as id (id)}
        {@const Tile = TILES[id].component}
        <div class="cell" class:held={gesture?.id === id} role="listitem" style={place(id)} onpointerdown={(e) => begin(e, id, 'move')}>
          <Tile tile={chrome(id)} {active} />
          {#if customizing && !narrow}
            <span class="resize" role="presentation" title="Drag to resize" onpointerdown={(e) => begin(e, id, 'resize')}></span>
          {/if}
        </div>
      {:else}
        <p class="muted">Every tile is hidden. Customize can show them again.</p>
      {/each}
    </div>
  {:else}
    <header style:--hue={210}>
      <span class="avatar" aria-hidden="true">
        <svg width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"
          ><rect x="3" y="3" width="7" height="7" rx="1"></rect><rect x="14" y="3" width="7" height="7" rx="1"></rect><rect x="3" y="14" width="7" height="7" rx="1"></rect><rect x="14" y="14" width="7" height="7" rx="1"></rect></svg
        >
      </span>
      <div class="title">
        <h1>Projects</h1>
        <span class="sub">
          A project links to the folders, charts, notes, snippets, databases, containers and log files of something you work on. Go into one
          to have the tools start in its folder and put its things first.
        </span>
      </div>
      <span class="grow"></span>
      <div class="actions">
        <button class="primary" onclick={() => projectEditor.set({ mode: 'new' })}>New project…</button>
      </div>
    </header>

    {#if $projects.length}
      <ul class="project-list">
        {#each $projects as p (p.id)}
          <li class="project-card" style:--hue={tagHue(p.name)}>
            <div class="card-head">
              <span class="avatar small" aria-hidden="true">{initials(p.name)}</span>
              <h3>{p.name}</h3>
              <span class="grow"></span>
              <button class="round" onclick={() => edit(p.id)} aria-label="Change {p.name}" title="Change it">✎</button>
            </div>
            <p class="path">{mainFolder(p) ?? 'No folder linked'}</p>
            <div class="counts">
              {#each summary(p).split(' · ') as part (part)}<span class="count">{part}</span>{/each}
            </div>
            <button class="primary go" onclick={() => switchProject(p.id)}>Go into it</button>
          </li>
        {/each}
      </ul>
    {:else}
      <p class="muted">No projects yet. Start one with New project.</p>
    {/if}
  {/if}
</div>

<style>
  .project-view {
    height: 100%;
    overflow-y: auto;
    padding: 22px 26px 40px; /* PAD_BOTTOM */
    box-sizing: border-box;
    color: var(--text-main);
    font-size: 13px;
  }
  header {
    --accent: hsl(var(--hue) 75% 62%);
    position: relative;
    display: flex;
    align-items: center;
    gap: 14px;
    flex-wrap: wrap;
    margin-bottom: 18px;
    padding: 16px 18px;
    border-radius: 12px;
    border: 1px solid var(--border);
    background:
      radial-gradient(120% 140% at 0% 0%, hsl(var(--hue) 75% 55% / 0.22), transparent 55%),
      linear-gradient(90deg, hsl(var(--hue) 70% 55% / 0.08), hsl(calc(var(--hue) + 60) 70% 55% / 0.06)),
      var(--bg-panel);
  }
  .avatar {
    display: grid;
    place-items: center;
    width: 44px;
    height: 44px;
    flex: none;
    border-radius: 12px;
    font-weight: 700;
    font-size: 16px;
    color: #fff;
    background: linear-gradient(135deg, hsl(var(--hue) 70% 55%), hsl(calc(var(--hue) + 40) 70% 45%));
    box-shadow: 0 4px 14px hsl(var(--hue) 70% 40% / 0.35);
  }
  .avatar.small {
    width: 30px;
    height: 30px;
    border-radius: 8px;
    font-size: 12px;
  }
  .title {
    display: flex;
    flex-direction: column;
    gap: 3px;
    min-width: 0;
    max-width: 680px;
  }
  h1 {
    margin: 0;
    font-size: 21px;
    font-weight: 650;
    display: flex;
    align-items: center;
    gap: 10px;
  }
  .online-dot {
    display: inline-block;
    width: 7px;
    height: 7px;
    margin-right: 5px;
    border-radius: 50%;
    background: #22c55e;
    vertical-align: 1px;
  }
  .shared {
    font-size: 11px;
    font-weight: 600;
    padding: 2px 8px;
    border-radius: 999px;
    border: 1px solid color-mix(in srgb, var(--accent, #3b82f6) 45%, transparent);
    background: color-mix(in srgb, var(--accent, #3b82f6) 14%, transparent);
    color: var(--accent, #3b82f6);
    cursor: pointer;
  }
  .sub {
    font-size: 12px;
    color: var(--text-muted);
    line-height: 1.45;
    overflow-wrap: anywhere;
  }
  .sub.missing {
    color: #f87171;
  }
  .sub .inline {
    margin-left: 6px;
    padding: 1px 8px;
    font-size: 11.5px;
  }
  .grow {
    flex: 1;
  }
  .actions {
    display: flex;
    gap: 8px;
    flex-wrap: wrap;
  }
  button {
    font: inherit;
    font-size: 12px;
    color: var(--text-main);
    background: var(--bg-input);
    border: 1px solid var(--border);
    border-radius: 6px;
    padding: 5px 12px;
    cursor: pointer;
  }
  button:hover {
    border-color: var(--accent, var(--border-focus));
  }
  button.on {
    border-color: var(--accent);
    background: hsl(var(--hue) 70% 55% / 0.18);
  }
  .round {
    width: 28px;
    height: 28px;
    padding: 0;
    border-radius: 50%;
    font-weight: 700;
  }
  .primary {
    background: var(--border-focus);
    border-color: var(--border-focus);
    color: var(--accent-text);
  }
  .help {
    position: absolute;
    top: calc(100% + 6px);
    right: 0;
    z-index: 30;
    width: min(560px, calc(100vw - 120px));
    max-height: 70vh;
    overflow-y: auto;
    padding: 16px 18px;
    border-radius: 10px;
    border: 1px solid var(--border);
    border-top: 3px solid var(--accent);
    background: var(--bg-panel);
    box-shadow: 0 12px 32px rgba(0, 0, 0, 0.45);
    line-height: 1.5;
  }
  .help h2 {
    margin: 0 0 6px;
    font-size: 14px;
  }
  .help h3 {
    margin: 12px 0 4px;
    font-size: 12px;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--accent);
  }
  .help p,
  .help ul {
    margin: 0;
    color: var(--text-muted);
  }
  .help ul {
    padding-left: 18px;
  }
  .help strong {
    color: var(--text-main);
  }
  .help .muted {
    margin-top: 10px;
  }
  .close {
    position: absolute;
    top: 8px;
    right: 8px;
    border: none;
    background: transparent;
    font-size: 16px;
    color: var(--text-muted);
  }
  .customize-bar {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 8px;
    margin-bottom: 14px;
    padding: 8px 12px;
    border-radius: 8px;
    border: 1px dashed var(--border-focus);
    background: var(--bg-panel);
  }
  .add {
    border-style: dashed;
  }
  .muted {
    color: var(--text-muted);
  }
  .grid {
    position: relative;
    border-radius: 10px;
  }
  .grid.narrow {
    display: grid;
    grid-template-columns: 1fr;
    grid-auto-rows: var(--row);
    gap: var(--gap);
  }
  /* The cells tiles snap to, while customizing. */
  .grid.customizing {
    background-image:
      linear-gradient(90deg, transparent var(--col), var(--bg-main) var(--col)),
      linear-gradient(180deg, transparent var(--row), var(--bg-main) var(--row));
    background-size:
      calc(var(--col) + var(--gap)) 100%,
      100% calc(var(--row) + var(--gap));
    background-color: hsl(0 0% 50% / 0.07);
  }
  .grid.busy {
    cursor: grabbing;
  }
  .cell {
    position: relative;
    min-width: 0;
    min-height: 0;
  }
  .grid:not(.narrow) .cell {
    position: absolute;
    top: 0;
    left: 0;
  }
  /* Tiles slide into their new places while the page is being customized. */
  .grid.customizing .cell,
  .landing {
    transition:
      transform 0.2s cubic-bezier(0.2, 0.8, 0.2, 1),
      width 0.2s cubic-bezier(0.2, 0.8, 0.2, 1),
      height 0.2s cubic-bezier(0.2, 0.8, 0.2, 1);
  }
  .grid.customizing .cell.held {
    transition: none;
    z-index: 5;
  }
  .landing {
    position: absolute;
    top: 0;
    left: 0;
    border-radius: 10px;
    border: 2px dashed var(--border-focus);
    background: color-mix(in srgb, var(--border-focus) 14%, transparent);
    pointer-events: none;
  }
  .resize {
    position: absolute;
    right: 2px;
    bottom: 2px;
    width: 18px;
    height: 18px;
    cursor: nwse-resize;
    border-radius: 0 0 9px 0;
    background: linear-gradient(135deg, transparent 50%, var(--border-focus) 50%, var(--border-focus) 60%, transparent 60%, transparent 70%, var(--border-focus) 70%, var(--border-focus) 80%, transparent 80%);
    z-index: 2;
  }
  .project-list {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(280px, 1fr));
    gap: 14px;
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .project-card {
    --accent: hsl(var(--hue) 75% 62%);
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 14px;
    border-radius: 10px;
    border: 1px solid var(--border);
    border-top: 3px solid var(--accent);
    background: linear-gradient(180deg, hsl(var(--hue) 70% 55% / 0.1), transparent 90px), var(--bg-panel);
  }
  .card-head {
    display: flex;
    align-items: center;
    gap: 10px;
  }
  .card-head h3 {
    margin: 0;
    font-size: 14px;
  }
  .path {
    margin: 0;
    font-size: 11.5px;
    color: var(--text-muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .counts {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
  }
  .count {
    font-size: 11px;
    padding: 1px 7px;
    border-radius: 9px;
    background: hsl(var(--hue) 70% 55% / 0.15);
    color: var(--accent);
  }
  .go {
    align-self: flex-start;
    margin-top: 4px;
  }
</style>
