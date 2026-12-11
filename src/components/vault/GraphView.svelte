<script lang="ts">
  import { onDestroy, untrack } from 'svelte';
  import { graphColors, lastNotePath, vaultNodes, vaultNotes, vaultRoot } from '$lib/stores/vaultStore';
  import { opaqueHex } from '$lib/themes/themeModel';
  import { AUTOMATIC_COLORS, graphColorOf } from '$lib/utils/graphColors';
  import GraphColorMenu from './GraphColorMenu.svelte';
  import { buildGraph, edgeEnds, placeNodes, tick, VAULT_ID, type GraphEdge, type GraphNode } from '$lib/utils/graphForce';

  // The graph moves like a physics toy until it comes to rest. Any circle can be dragged,
  // and stays where it's put. Where everything is gets kept for each vault, so it opens
  // the way it was left; Reset lays it all out again.

  const OPTIONS_KEY = 'vault-graph-options';
  const POSITIONS_KEY = 'vault-graph-positions:';
  const MIN_ZOOM = 0.08;
  const MAX_ZOOM = 2.5;
  /** Below this the graph has come to rest and stops moving. */
  const REST = 0.005;

  let { onopen }: { onopen: (path: string, toTheSide: boolean) => void } = $props();

  type Saved = { unlinked: boolean; folders: boolean; aroundNote: boolean; depth: number };
  const saved: Saved = {
    unlinked: true,
    folders: false,
    aroundNote: false,
    depth: 2,
    ...JSON.parse(localStorage.getItem(OPTIONS_KEY) ?? '{}'),
  };

  let unlinked = $state(saved.unlinked);
  let folders = $state(saved.folders);
  let aroundNote = $state(saved.aroundNote);
  let depth = $state(saved.depth);
  let search = $state('');
  let hovered = $state<string | null>(null);
  let boxWidth = $state(0);
  let boxHeight = $state(0);
  let panX = $state(0);
  let panY = $state(0);
  let zoom = $state(1);
  let svg = $state<SVGSVGElement>();

  // What's drawn. The nodes' places change every frame, which `frame` stands for, rather
  // than the lists being copied each time.
  let graph = $state.raw<{ nodes: GraphNode[]; edges: GraphEdge[] }>({ nodes: [], edges: [] });
  let frame = $state(0);
  let byId = new Map<string, GraphNode>();
  let alpha = 0;
  let running = 0;
  /** When the last frame was, so it settles in the same time on any screen, however often it redraws. */
  let lastFrame = 0;
  let structure = '';

  type Place = { x: number; y: number; pinned?: boolean };
  let places: Record<string, Place> = {};
  let placesFor: string | null = null;

  /** Fit everything in view once it comes to rest, unless it's been moved around by hand meanwhile. */
  let fitWhenSettled = true;
  let movedByHand = false;
  let needsFit = true;

  let pan: { x: number; y: number; panX: number; panY: number; moved: boolean } | null = null;
  let held: { id: string; x: number; y: number; dx: number; dy: number; moved: boolean } | null = null;
  let wasDragged = false;

  const built = $derived(
    buildGraph($vaultNotes, $vaultNodes, {
      unlinked,
      folders,
      around: aroundNote ? $lastNotePath : null,
      depth,
    }),
  );

  const neighbors = $derived.by(() => {
    if (!hovered) return null;
    const near = new Set([hovered]);
    for (const edge of graph.edges) {
      if (edge.kind === 'vault' && hovered !== VAULT_ID) continue;
      if (edge.from === hovered) near.add(edge.to);
      if (edge.to === hovered) near.add(edge.from);
    }
    return near;
  });

  const wanted = $derived(search.trim().toLowerCase());
  const matches = (node: GraphNode) => !wanted || node.name.toLowerCase().includes(wanted);
  const nodeDimmed = (node: GraphNode) => !matches(node) || (neighbors !== null && !neighbors.has(node.id));
  const edgeLit = (edge: GraphEdge) =>
    hovered !== null && (edge.kind !== 'vault' || hovered === VAULT_ID) && (edge.from === hovered || edge.to === hovered);
  const edgeDimmed = (edge: GraphEdge) => wanted !== '' || (hovered !== null && !edgeLit(edge));

  // Each top-level node gets a color, the same one each time, unless one was chosen.
  const groupColors = $derived.by(() => {
    const names = [...new Set($vaultNodes.map((node) => node.split('/')[0]))].sort((a, b) => a.localeCompare(b));
    return new Map(names.map((name, i) => [name, AUTOMATIC_COLORS[i % AUTOMATIC_COLORS.length]]));
  });
  const automaticColor = (node: GraphNode) =>
    node.kind === 'vault' ? 'var(--border-focus)' : (groupColors.get(node.group) ?? 'var(--text-muted)');

  let coloring = $state.raw<{ node: GraphNode; x: number; y: number; automatic: string } | null>(null);

  function openColors(e: MouseEvent & { currentTarget: SVGGElement }, node: GraphNode) {
    e.preventDefault();
    hovered = null;
    // From the keyboard there's no pointer to open it at.
    const box = e.currentTarget.getBoundingClientRect();
    const byKey = e.button !== 2;
    const named = automaticColor(node).match(/^var\((.+)\)$/);
    const automatic = named ? getComputedStyle(e.currentTarget).getPropertyValue(named[1]).trim() : automaticColor(node);
    coloring = {
      node,
      x: byKey ? box.left + box.width / 2 : e.clientX,
      y: byKey ? box.top + box.height / 2 : e.clientY,
      automatic: opaqueHex(automatic),
    };
  }

  function readPlaces(root: string): Record<string, Place> {
    try {
      return JSON.parse(localStorage.getItem(POSITIONS_KEY + root) ?? '{}');
    } catch {
      return {};
    }
  }

  function savePlaces() {
    if (placesFor === null || !graph.nodes.length) return;
    for (const node of graph.nodes) {
      places[node.id] = { x: Math.round(node.x * 10) / 10, y: Math.round(node.y * 10) / 10, ...(node.pinned ? { pinned: true } : {}) };
    }
    localStorage.setItem(POSITIONS_KEY + placesFor, JSON.stringify(places));
  }

  /** Takes in a newly built graph, keeping everything that was already shown where it is. */
  function adopt(next: { nodes: GraphNode[]; edges: GraphEdge[] }, root: string) {
    if (root !== placesFor) {
      places = readPlaces(root);
      placesFor = root;
      byId = new Map();
    }
    const known = new Map<string, Place>();
    let resized = false;
    for (const node of next.nodes) {
      const old = byId.get(node.id);
      if (old) {
        known.set(node.id, { x: old.x, y: old.y, pinned: old.pinned });
        if (Math.abs(old.r - node.r) > 2) resized = true;
      } else if (places[node.id]) {
        known.set(node.id, places[node.id]);
      }
    }
    const found = placeNodes(next.nodes, next.edges, known);
    const key = next.nodes.map((node) => node.id).join('\n') + '\n\n' + next.edges.map((edge) => `${edge.from}>${edge.to}`).join('\n');

    byId = new Map(next.nodes.map((node) => [node.id, node]));
    graph = next;
    if (key !== structure) {
      structure = key;
      // Opened again just as it was left: it stays still.
      if (found < next.nodes.length) alpha = Math.max(alpha, found <= 1 ? 1 : 0.4);
    } else if (resized) {
      alpha = Math.max(alpha, 0.04);
    }
    if (needsFit) fit();
    run();
  }

  $effect(() => {
    const next = built;
    const root = $vaultRoot;
    untrack(() => adopt(next, root));
  });

  function run() {
    if (running || (alpha < REST && !held)) return;
    lastFrame = 0;
    running = requestAnimationFrame(step);
  }

  function step(now: number) {
    running = 0;
    if (held?.moved) alpha = Math.max(alpha, 0.25);
    tick(graph.nodes, graph.edges, byId, alpha, held?.moved ? held.id : null);
    // About three seconds from lively to rest.
    const elapsed = lastFrame ? Math.min(now - lastFrame, 100) : 16.7;
    lastFrame = now;
    alpha *= Math.pow(0.975, elapsed / 16.7);
    frame++;
    if (alpha >= REST || held?.moved) {
      running = requestAnimationFrame(step);
      return;
    }
    alpha = 0;
    savePlaces();
    if (fitWhenSettled && !movedByHand) fit();
    fitWhenSettled = false;
  }

  function fit() {
    if (!boxWidth || !boxHeight || !graph.nodes.length) {
      needsFit = true;
      return;
    }
    needsFit = false;
    let left = Infinity;
    let top = Infinity;
    let right = -Infinity;
    let bottom = -Infinity;
    for (const node of graph.nodes) {
      left = Math.min(left, node.x - node.r);
      right = Math.max(right, node.x + node.r);
      top = Math.min(top, node.y - node.r);
      bottom = Math.max(bottom, node.y + node.r);
    }
    const margin = 30;
    zoom = Math.max(
      MIN_ZOOM,
      Math.min((boxWidth - margin * 2) / Math.max(right - left, 1), (boxHeight - margin * 2) / Math.max(bottom - top, 1), 1.2),
    );
    panX = boxWidth / 2 - ((left + right) / 2) * zoom;
    panY = boxHeight / 2 - ((top + bottom) / 2) * zoom;
  }

  // Fits once there's room to fit into.
  $effect(() => {
    if (boxWidth && boxHeight) untrack(() => needsFit && fit());
  });

  // A different set of things shown is laid out and fitted again.
  const shape = $derived(`${unlinked}|${folders}|${aroundNote}|${depth}|${aroundNote ? $lastNotePath : ''}`);
  let shapeSeen = '';
  $effect(() => {
    const key = shape;
    if (key === shapeSeen) return;
    const first = shapeSeen === '';
    shapeSeen = key;
    if (!first) {
      fitWhenSettled = true;
      movedByHand = false;
      untrack(fit);
    }
  });

  $effect(() => {
    localStorage.setItem(OPTIONS_KEY, JSON.stringify({ unlinked, folders, aroundNote, depth }));
  });

  /** Forgets every place, including the ones put by hand, and lets it all settle again. */
  function resetLayout() {
    for (const node of graph.nodes) node.pinned = false;
    places = {};
    if (placesFor !== null) localStorage.removeItem(POSITIONS_KEY + placesFor);
    const vault = byId.get(VAULT_ID);
    if (vault) vault.x = vault.y = 0;
    placeNodes(graph.nodes, graph.edges, new Map(vault ? [[VAULT_ID, { x: 0, y: 0 }]] : []));
    alpha = 1;
    fitWhenSettled = true;
    movedByHand = false;
    fit();
    run();
  }

  /** Where a point on the screen is in the graph. */
  function toGraph(clientX: number, clientY: number) {
    const box = svg!.getBoundingClientRect();
    return { x: (clientX - box.left - panX) / zoom, y: (clientY - box.top - panY) / zoom };
  }

  function onwheel(e: WheelEvent) {
    e.preventDefault();
    if (!svg) return;
    const box = svg.getBoundingClientRect();
    const x = e.clientX - box.left;
    const y = e.clientY - box.top;
    const next = Math.min(MAX_ZOOM, Math.max(MIN_ZOOM, zoom * Math.exp(-e.deltaY * 0.0012)));
    // Keeps what's under the pointer under the pointer.
    panX = x - ((x - panX) / zoom) * next;
    panY = y - ((y - panY) / zoom) * next;
    zoom = next;
    movedByHand = true;
  }

  function listen() {
    // On the window, because a quick drag can leave the graph before the first move arrives,
    // and letting go out there still has to end it.
    window.addEventListener('pointermove', onpointermove);
    window.addEventListener('pointerup', endDrag);
    window.addEventListener('pointercancel', endDrag);
  }

  function onpointerdown(e: PointerEvent) {
    if (e.button !== 0) return;
    pan = { x: e.clientX, y: e.clientY, panX, panY, moved: false };
    wasDragged = false;
    listen();
  }

  function grab(e: PointerEvent, node: GraphNode) {
    if (e.button !== 0 || !svg) return;
    e.stopPropagation();
    const at = toGraph(e.clientX, e.clientY);
    held = { id: node.id, x: e.clientX, y: e.clientY, dx: node.x - at.x, dy: node.y - at.y, moved: false };
    wasDragged = false;
    listen();
  }

  function onpointermove(e: PointerEvent) {
    if (held) {
      if (!held.moved && Math.hypot(e.clientX - held.x, e.clientY - held.y) < 4) return;
      held.moved = true;
      const node = byId.get(held.id);
      if (!node) return;
      const at = toGraph(e.clientX, e.clientY);
      node.x = at.x + held.dx;
      node.y = at.y + held.dy;
      frame++;
      run();
      return;
    }
    if (!pan) return;
    const dx = e.clientX - pan.x;
    const dy = e.clientY - pan.y;
    if (!pan.moved && Math.hypot(dx, dy) < 4) return;
    pan.moved = true;
    movedByHand = true;
    panX = pan.panX + dx;
    panY = pan.panY + dy;
  }

  function endDrag() {
    if (held?.moved) {
      // Stays where it was put.
      const node = byId.get(held.id);
      if (node) node.pinned = true;
      wasDragged = true;
      alpha = Math.max(alpha, 0.1);
      run();
    } else {
      wasDragged = pan?.moved ?? false;
    }
    held = null;
    pan = null;
    window.removeEventListener('pointermove', onpointermove);
    window.removeEventListener('pointerup', endDrag);
    window.removeEventListener('pointercancel', endDrag);
  }

  onDestroy(() => {
    endDrag();
    if (running) cancelAnimationFrame(running);
    savePlaces();
  });

  function clickNode(e: MouseEvent, node: GraphNode) {
    // Letting go of a drag over a note isn't a click on it.
    if (node.kind === 'note' && !wasDragged) onopen(node.id, e.ctrlKey || e.metaKey);
  }

  function sizeText(chars: number): string {
    if (chars < 1024) return `${chars} B`;
    if (chars < 1024 * 1024) return `${(chars / 1024).toFixed(1)} KB`;
    return `${(chars / 1024 / 1024).toFixed(1)} MB`;
  }

  const describe = (node: GraphNode) =>
    node.kind === 'vault'
      ? `The whole vault, ${sizeText(node.size)}`
      : `${node.id}, ${sizeText(node.size)}${node.pinned ? ' (put here by hand)' : ''}`;

  // Read with `frame`, so they're worked out again as things move.
  const at = (node: GraphNode, _frame: number) => `translate(${node.x} ${node.y})`;
  const ends = (edge: GraphEdge, _frame: number) =>
    edgeEnds(byId.get(edge.from)!, byId.get(edge.to)!, edge.kind === 'link' ? 3 : 1);
</script>

<div class="graph">
  <div class="tools">
    <input class="search" type="search" placeholder="Find in graph" aria-label="Find in graph" spellcheck="false" bind:value={search} />
    <label title="Show only what's near the note you were last in">
      <input type="checkbox" bind:checked={aroundNote} /> Around this note
    </label>
    {#if aroundNote}
      <label>
        Links away
        <select bind:value={depth} aria-label="How many links away">
          {#each [1, 2, 3, 4] as option}<option value={option}>{option}</option>{/each}
        </select>
      </label>
    {/if}
    <label title="Show notes that don't link to anything"><input type="checkbox" bind:checked={unlinked} /> Unlinked notes</label>
    <label title="Show nodes, each tied to what's in it"><input type="checkbox" bind:checked={folders} /> Nodes</label>
    <button onclick={fit} title="Fit everything in view">Fit</button>
    <button onclick={resetLayout} title="Forget where everything was put, including by hand, and lay it out again">Reset layout</button>
    <span class="hint">Bigger circles are bigger files. Drag one to move it, or right-click it to change its color.</span>
  </div>

  <div class="stage" bind:clientWidth={boxWidth} bind:clientHeight={boxHeight}>
    {#if !graph.nodes.length}
      <p class="empty">Nothing to show yet. Write a note and it will appear here.</p>
    {/if}
    <svg
      bind:this={svg}
      role="img"
      aria-label="Graph of notes"
      {onwheel}
      {onpointerdown}
    >
      <defs>
        <marker id="graph-arrow" viewBox="0 0 8 8" refX="7" refY="4" markerWidth="7" markerHeight="7" orient="auto-start-reverse">
          <path d="M0 0.8 7 4 0 7.200z" class="arrow-head" />
        </marker>
      </defs>
      <g transform="translate({panX} {panY}) scale({zoom})">
        {#each graph.edges as edge (`${edge.from}\n${edge.to}`)}
          {@const line = ends(edge, frame)}
          <line
            class="line {edge.kind}"
            class:dimmed={edgeDimmed(edge)}
            class:lit={edgeLit(edge)}
            x1={line.x1}
            y1={line.y1}
            x2={line.x2}
            y2={line.y2}
            marker-end={edge.kind === 'link' ? 'url(#graph-arrow)' : undefined}
            marker-start={edge.both ? 'url(#graph-arrow)' : undefined}
          />
        {/each}
        {#each graph.nodes as node (node.id)}
          {@const color = graphColorOf($graphColors, node.id)}
          <g
            class="node {node.kind}"
            class:current={node.id === $lastNotePath}
            class:dimmed={nodeDimmed(node)}
            class:found={wanted !== '' && matches(node)}
            class:pinned={node.pinned}
            class:colored={color !== undefined}
            data-path={node.id}
            transform={at(node, frame)}
            role="button"
            tabindex="0"
            aria-label={node.name}
            style:--node-color={color ?? automaticColor(node)}
            onpointerdown={(e) => grab(e, node)}
            onclick={(e) => clickNode(e, node)}
            oncontextmenu={(e) => openColors(e, node)}
            onkeydown={(e) => { if (e.key === 'Enter' && node.kind === 'note') onopen(node.id, false); }}
            onpointerenter={() => (hovered = node.id)}
            onpointerleave={() => (hovered = null)}
          >
            <title>{describe(node)}</title>
            <circle r={node.r} />
            <text text-anchor="middle" dominant-baseline="central" font-size={node.fontSize}>
              {#each node.lines as text, i}
                <tspan x="0" y={(i - (node.lines.length - 1) / 2) * node.fontSize * 1.15}>{text}</tspan>
              {/each}
            </text>
          </g>
        {/each}
      </g>
    </svg>
  </div>
</div>

{#if coloring}
  {#key coloring}
    <GraphColorMenu {...coloring} onclose={() => (coloring = null)} />
  {/key}
{/if}

<style>
  .graph { flex: 1; min-height: 0; display: flex; flex-direction: column; }
  .tools {
    flex: none;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px 14px;
    padding: 6px 10px;
    border-bottom: 1px solid var(--border);
    color: var(--text-muted);
    font-size: 12px;
    user-select: none;
  }
  .tools label { display: inline-flex; align-items: center; gap: 4px; cursor: pointer; }
  .tools input[type='checkbox'] { accent-color: var(--border-focus); margin: 0; }
  .search, select, .tools button {
    background: var(--bg-input);
    color: var(--text-main);
    border: 1px solid var(--border);
    border-radius: 4px;
    font-size: 12px;
    padding: 3px 7px;
    outline: none;
  }
  .search { width: 150px; }
  .search:focus { border-color: var(--border-focus); }
  .tools button { cursor: pointer; }
  .tools button:hover { border-color: var(--border-focus); }
  .hint { margin-left: auto; font-size: 11px; opacity: 0.8; }
  .stage { position: relative; flex: 1; min-height: 0; overflow: hidden; }
  .empty { position: absolute; inset: 0; display: flex; align-items: center; justify-content: center; margin: 0; padding: 20px; text-align: center; color: var(--text-muted); font-size: 14px; pointer-events: none; }
  svg { display: block; width: 100%; height: 100%; cursor: grab; touch-action: none; user-select: none; }
  svg:active { cursor: grabbing; }
  .arrow-head { fill: var(--text-muted); }
  .line { stroke: color-mix(in srgb, var(--text-muted) 55%, transparent); stroke-width: 1.3; transition: opacity 0.12s; }

  /* The Vault, node and note tree. There are a lot of these lines, so they stay faint until pointed at. */
  .line.vault, .line.folder { stroke: color-mix(in srgb, var(--border-focus) 22%, transparent); stroke-width: 1; }
  .line.lit { stroke: var(--border-focus); stroke-width: 2; }
  .line.dimmed { opacity: 0.12; }
  .node { cursor: pointer; transition: opacity 0.12s; outline: none; }
  .node.folder, .node.vault { cursor: grab; }
  .node circle {
    fill: color-mix(in srgb, var(--node-color) 16%, var(--bg-panel));
    stroke: var(--node-color);
    stroke-width: 1.4;
  }
  /* A color that was picked should look like it, not just tint the circle. */
  .node.colored circle { fill: color-mix(in srgb, var(--node-color) 42%, var(--bg-panel)); }
  .node.folder circle { stroke-dasharray: 5 3; stroke-width: 1.8; }
  .node.vault circle { stroke-width: 3; }
  .node.vault:not(.colored) circle { fill: color-mix(in srgb, var(--node-color) 30%, var(--bg-panel)); }
  .node text { fill: var(--text-main); pointer-events: none; }
  .node.folder text, .node.vault text { font-weight: 600; }
  .node:hover circle, .node:focus-visible circle { stroke-width: 2.5; }
  .node.current circle { stroke: var(--border-focus); stroke-width: 3; }
  .node.found circle { stroke: #f59e0b; stroke-width: 3; }
  .node.dimmed { opacity: 0.2; }
</style>
