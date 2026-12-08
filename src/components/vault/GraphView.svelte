<script lang="ts">
  import { onDestroy, untrack } from 'svelte';
  import { lastNotePath, vaultNodes, vaultNotes } from '$lib/stores/vaultStore';
  import { graphLabel, graphLinePath, layOutGraph, NODE_HEIGHT, type GraphEdge, type GraphNode } from '$lib/utils/graphLayout';

  const OPTIONS_KEY = 'vault-graph-options';
  const MIN_ZOOM = 0.1;
  const MAX_ZOOM = 2.5;
  const PALETTE = ['#60a5fa', '#34d399', '#f59e0b', '#f472b6', '#a78bfa', '#22d3ee', '#f87171', '#a3e635'];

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
  let drag: { x: number; y: number; panX: number; panY: number; moved: boolean } | null = null;
  let wasDragged = false;

  const layout = $derived(
    layOutGraph($vaultNotes, $vaultNodes, {
      unlinked,
      folders,
      around: aroundNote ? $lastNotePath : null,
      depth,
    }),
  );

  const neighbors = $derived.by(() => {
    if (!hovered) return null;
    const near = new Set([hovered]);
    for (const edge of layout.edges) {
      if (edge.from === hovered) near.add(edge.to);
      if (edge.to === hovered) near.add(edge.from);
    }
    return near;
  });

  const wanted = $derived(search.trim().toLowerCase());
  const matches = (node: GraphNode) => !wanted || node.name.toLowerCase().includes(wanted);
  const nodeDimmed = (node: GraphNode) => !matches(node) || (neighbors !== null && !neighbors.has(node.id));
  const edgeDimmed = (edge: GraphEdge) =>
    wanted !== '' || (hovered !== null && edge.from !== hovered && edge.to !== hovered);

  // Each top-level node gets a color, the same one each time.
  const groupColors = $derived.by(() => {
    const names = [...new Set($vaultNodes.map((node) => node.split('/')[0]))].sort((a, b) => a.localeCompare(b));
    return new Map(names.map((name, i) => [name, PALETTE[i % PALETTE.length]]));
  });
  const colorOf = (node: GraphNode) => groupColors.get(node.group) ?? 'var(--text-muted)';

  function fit() {
    if (!boxWidth || !boxHeight) return;
    const margin = 40;
    const next = Math.min(
      (boxWidth - margin * 2) / Math.max(layout.width, 1),
      (boxHeight - margin * 2) / Math.max(layout.height, 1),
      1,
    );
    zoom = Math.max(MIN_ZOOM, next);
    panX = (boxWidth - layout.width * zoom) / 2;
    // A top-down graph reads from the top, so a short one stays up there rather than centered.
    panY = margin;
  }

  // Fits once there's room to fit into, and again when what's shown changes shape.
  const shape = $derived(`${unlinked}|${folders}|${aroundNote}|${depth}|${aroundNote ? $lastNotePath : ''}`);
  let fittedFor = '';
  $effect(() => {
    const key = shape;
    if (!boxWidth || !boxHeight || !layout) return;
    if (key !== fittedFor) {
      fittedFor = key;
      untrack(fit);
    }
  });

  $effect(() => {
    localStorage.setItem(OPTIONS_KEY, JSON.stringify({ unlinked, folders, aroundNote, depth }));
  });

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
  }

  function onpointerdown(e: PointerEvent) {
    if (e.button !== 0) return;
    drag = { x: e.clientX, y: e.clientY, panX, panY, moved: false };
    wasDragged = false;
    // On the window, because a quick drag can leave the graph before the first move arrives,
    // and letting go out there still has to end it.
    window.addEventListener('pointermove', onpointermove);
    window.addEventListener('pointerup', endDrag);
    window.addEventListener('pointercancel', endDrag);
  }

  function onpointermove(e: PointerEvent) {
    if (!drag) return;
    const dx = e.clientX - drag.x;
    const dy = e.clientY - drag.y;
    if (!drag.moved && Math.hypot(dx, dy) < 4) return;
    drag.moved = true;
    panX = drag.panX + dx;
    panY = drag.panY + dy;
  }

  function endDrag() {
    wasDragged = drag?.moved ?? false;
    drag = null;
    window.removeEventListener('pointermove', onpointermove);
    window.removeEventListener('pointerup', endDrag);
    window.removeEventListener('pointercancel', endDrag);
  }

  onDestroy(endDrag);

  function clickNode(e: MouseEvent, node: GraphNode) {
    // Letting go of a drag over a note isn't a click on it.
    if (node.kind === 'note' && !wasDragged) onopen(node.id, e.ctrlKey || e.metaKey);
  }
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
    <label title="Show nodes above what's in them"><input type="checkbox" bind:checked={folders} /> Nodes</label>
    <button onclick={fit} title="Fit everything in view">Fit</button>
  </div>

  <div class="stage" bind:clientWidth={boxWidth} bind:clientHeight={boxHeight}>
    {#if !layout.nodes.length}
      <p class="empty">Nothing to show yet. Link notes with [[ and they'll appear here.</p>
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
        {#if layout.unlinkedTop !== null}
          <text class="section-label" x="0" y={layout.unlinkedTop + 12}>Not linked to anything</text>
        {/if}
        {#each layout.edges as edge (`${edge.from}\n${edge.to}`)}
          <path
            class="line"
            class:folder={edge.kind === 'folder'}
            class:upward={edge.upward}
            class:dimmed={edgeDimmed(edge)}
            class:lit={hovered !== null && (edge.from === hovered || edge.to === hovered)}
            d={graphLinePath(edge.points)}
            marker-end={edge.kind === 'link' ? 'url(#graph-arrow)' : undefined}
            marker-start={edge.both ? 'url(#graph-arrow)' : undefined}
          />
        {/each}
        {#each layout.nodes as node (node.id)}
          <g
            class="node"
            class:folder={node.kind === 'folder'}
            class:current={node.id === $lastNotePath}
            class:dimmed={nodeDimmed(node)}
            class:found={wanted !== '' && matches(node)}
            data-path={node.id}
            transform="translate({node.x} {node.y})"
            role="button"
            tabindex="0"
            aria-label={node.name}
            style:--node-color={colorOf(node)}
            onclick={(e) => clickNode(e, node)}
            onkeydown={(e) => { if (e.key === 'Enter' && node.kind === 'note') onopen(node.id, false); }}
            onpointerenter={() => (hovered = node.id)}
            onpointerleave={() => (hovered = null)}
          >
            <title>{node.id}</title>
            <rect x={-node.width / 2} y={-NODE_HEIGHT / 2} width={node.width} height={NODE_HEIGHT} rx={node.kind === 'folder' ? 4 : 15} />
            <text text-anchor="middle" dominant-baseline="central">{graphLabel(node.name)}</text>
          </g>
        {/each}
      </g>
    </svg>
  </div>
</div>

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
  .stage { position: relative; flex: 1; min-height: 0; overflow: hidden; }
  .empty { position: absolute; inset: 0; display: flex; align-items: center; justify-content: center; margin: 0; padding: 20px; text-align: center; color: var(--text-muted); font-size: 14px; pointer-events: none; }
  svg { display: block; width: 100%; height: 100%; cursor: grab; touch-action: none; user-select: none; }
  svg:active { cursor: grabbing; }
  .arrow-head { fill: var(--text-muted); }
  .section-label { fill: var(--text-muted); font-size: 12px; }
  .line { fill: none; stroke: color-mix(in srgb, var(--text-muted) 55%, transparent); stroke-width: 1.3; transition: opacity 0.12s; }
  .line.folder { stroke-dasharray: 2 4; }
  .line.upward { stroke-dasharray: 6 4; }
  .line.lit { stroke: var(--border-focus); stroke-width: 2; }
  .line.dimmed { opacity: 0.15; }
  .node { cursor: pointer; transition: opacity 0.12s; outline: none; }
  .node.folder { cursor: default; }
  .node rect {
    fill: color-mix(in srgb, var(--node-color) 16%, var(--bg-panel));
    stroke: var(--node-color);
    stroke-width: 1.2;
  }
  .node text { fill: var(--text-main); font-size: 12px; pointer-events: none; }
  .node.folder text { font-weight: 600; }
  .node:hover rect, .node:focus-visible rect { stroke-width: 2; }
  .node.current rect { stroke: var(--border-focus); stroke-width: 2.5; }
  .node.found rect { stroke: #f59e0b; stroke-width: 2.5; }
  .node.dimmed { opacity: 0.2; }
</style>
