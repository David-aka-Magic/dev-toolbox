// Lays out the graph of notes from the top down: a note sits above the notes it links to,
// so the notes nothing links to are along the top and each link points downward. Groups of
// notes that aren't connected to each other get their own space, side by side, and notes
// with no links at all go in rows at the bottom.
//
// The steps are the usual ones for this kind of drawing: break loops, put each note on a
// row, order each row to keep lines from crossing, then slide notes over their neighbors.

import { findLinks, noteName, parentOf, resolveLink, type TextNote } from './vaultLinks';

export type GraphOptions = {
  /** Include notes that have no links. */
  unlinked: boolean;
  /** Include nodes (folders) as well, each above what's in it. */
  folders: boolean;
  /** Show only what's around this note, up to `depth` links away. */
  around: string | null;
  depth: number;
};

export type GraphNode = {
  id: string;
  name: string;
  kind: 'note' | 'folder';
  /** The top-level node it's in, which decides its color. Empty for the top of the vault. */
  group: string;
  x: number;
  y: number;
  width: number;
  /** How many links it has, either way. */
  links: number;
};

export type GraphEdge = {
  from: string;
  to: string;
  kind: 'link' | 'folder';
  /** Each note links to the other. */
  both: boolean;
  /** Part of a loop, so it has to run back up the page. */
  upward: boolean;
  points: { x: number; y: number }[];
};

export type GraphLayout = { nodes: GraphNode[]; edges: GraphEdge[]; width: number; height: number; unlinkedTop: number | null };

export const NODE_HEIGHT = 30;
const ROW_GAP = 84;
const NODE_GAP = 22;
const THROUGH_WIDTH = 10;
const GROUP_GAP = 90;
const MAX_ROW_WIDTH = 2600;
const MAX_LABEL = 26;

export const graphLabel = (name: string) => (name.length > MAX_LABEL ? `${name.slice(0, MAX_LABEL - 1)}…` : name);
const labelWidth = (name: string) => Math.max(56, graphLabel(name).length * 7 + 26);

type RawEdge = { from: string; to: string; kind: 'link' | 'folder'; both: boolean };
type Vertex = { id: string; name: string; kind: 'note' | 'folder'; group: string; width: number };

function collect(notes: TextNote[], folders: string[], options: GraphOptions) {
  const paths = notes.map((note) => note.path);
  const vertices = new Map<string, Vertex>();
  const groupOf = (path: string) => (path.includes('/') ? path.slice(0, path.indexOf('/')) : '');

  for (const note of notes) {
    const name = noteName(note.path);
    vertices.set(note.path, { id: note.path, name, kind: 'note', group: groupOf(note.path), width: labelWidth(name) });
  }

  const pairs = new Map<string, RawEdge>();
  for (const note of notes) {
    if (note.content === null) continue;
    for (const link of findLinks(note.content)) {
      if (!link.target.trim()) continue;
      const result = resolveLink(link.target, note.path, paths);
      if (result.status !== 'ok' || result.path === note.path) continue;
      const reverse = pairs.get(`${result.path}\n${note.path}`);
      if (reverse) reverse.both = true;
      else pairs.set(`${note.path}\n${result.path}`, { from: note.path, to: result.path, kind: 'link', both: false });
    }
  }
  const edges = [...pairs.values()];

  if (options.folders) {
    for (const folder of folders) {
      const name = noteName(folder);
      vertices.set(folder, { id: folder, name, kind: 'folder', group: folder.split('/')[0], width: labelWidth(name) });
    }
    for (const id of vertices.keys()) {
      const parent = parentOf(id);
      if (parent && vertices.has(parent)) edges.push({ from: parent, to: id, kind: 'folder', both: false });
    }
  }

  // Only what's within reach of one note, following links either way.
  if (options.around && vertices.has(options.around)) {
    const neighbors = new Map<string, string[]>();
    const add = (a: string, b: string) => {
      if (!neighbors.has(a)) neighbors.set(a, []);
      neighbors.get(a)!.push(b);
    };
    for (const edge of edges) {
      add(edge.from, edge.to);
      add(edge.to, edge.from);
    }
    const reached = new Set([options.around]);
    let ring = [options.around];
    for (let step = 0; step < options.depth; step++) {
      ring = ring.flatMap((id) => neighbors.get(id) ?? []).filter((id) => !reached.has(id));
      ring.forEach((id) => reached.add(id));
    }
    for (const id of [...vertices.keys()]) if (!reached.has(id)) vertices.delete(id);
    return { vertices, edges: edges.filter((edge) => reached.has(edge.from) && reached.has(edge.to)) };
  }
  return { vertices, edges };
}

/** Lists of vertices joined to each other, largest first. */
function connectedGroups(ids: string[], edges: RawEdge[]): string[][] {
  const parent = new Map(ids.map((id) => [id, id]));
  const find = (id: string): string => {
    let at = id;
    while (parent.get(at) !== at) {
      parent.set(at, parent.get(parent.get(at)!)!);
      at = parent.get(at)!;
    }
    return at;
  };
  for (const edge of edges) parent.set(find(edge.from), find(edge.to));
  const groups = new Map<string, string[]>();
  for (const id of ids) {
    const root = find(id);
    if (!groups.has(root)) groups.set(root, []);
    groups.get(root)!.push(id);
  }
  return [...groups.values()].sort((a, b) => b.length - a.length || a[0].localeCompare(b[0]));
}

type Placed = { id: string; width: number; x: number; through: boolean };

function layOutGroup(ids: string[], edges: RawEdge[], vertices: Map<string, Vertex>) {
  const sorted = [...ids].sort((a, b) => a.localeCompare(b));
  const out = new Map<string, RawEdge[]>(sorted.map((id) => [id, []]));
  const incoming = new Map<string, number>(sorted.map((id) => [id, 0]));
  for (const edge of edges) {
    out.get(edge.from)!.push(edge);
    incoming.set(edge.to, incoming.get(edge.to)! + 1);
  }

  // Walking down from the top, a link back to a note still being walked closes a loop.
  const state = new Map<string, 'walking' | 'done'>();
  const upward = new Set<RawEdge>();
  const walk = (start: string) => {
    const stack: { id: string; next: number }[] = [{ id: start, next: 0 }];
    state.set(start, 'walking');
    while (stack.length) {
      const top = stack[stack.length - 1];
      const edge = out.get(top.id)![top.next++];
      if (!edge) {
        state.set(top.id, 'done');
        stack.pop();
      } else if (state.get(edge.to) === 'walking') {
        upward.add(edge);
      } else if (!state.has(edge.to)) {
        state.set(edge.to, 'walking');
        stack.push({ id: edge.to, next: 0 });
      }
    }
  };
  for (const id of sorted) if (incoming.get(id) === 0 && !state.has(id)) walk(id);
  for (const id of sorted) if (!state.has(id)) walk(id);

  const down = edges.map((edge) => {
    const flipped = upward.has(edge);
    return { edge, top: flipped ? edge.to : edge.from, bottom: flipped ? edge.from : edge.to };
  });

  // Each vertex goes one row below the lowest thing pointing to it.
  const row = new Map<string, number>(sorted.map((id) => [id, 0]));
  const remaining = new Map<string, number>(sorted.map((id) => [id, 0]));
  for (const { bottom } of down) remaining.set(bottom, remaining.get(bottom)! + 1);
  const beneath = new Map<string, string[]>(sorted.map((id) => [id, []]));
  for (const { top, bottom } of down) beneath.get(top)!.push(bottom);
  const ready = sorted.filter((id) => remaining.get(id) === 0);
  for (let next = 0; next < ready.length; next++) {
    const id = ready[next];
    for (const bottom of beneath.get(id)!) {
      row.set(bottom, Math.max(row.get(bottom)!, row.get(id)! + 1));
      remaining.set(bottom, remaining.get(bottom)! - 1);
      if (remaining.get(bottom) === 0) ready.push(bottom);
    }
  }

  // A line skipping rows passes through a small invisible stop on each, so that it gets
  // room of its own instead of being drawn through notes.
  const rowCount = sorted.reduce((most, id) => Math.max(most, row.get(id)!), 0) + 1;
  const rows: Placed[][] = Array.from({ length: rowCount }, () => []);
  const placed = new Map<string, Placed>();
  for (const id of sorted) {
    const entry: Placed = { id, width: vertices.get(id)!.width, x: 0, through: false };
    placed.set(id, entry);
    rows[row.get(id)!].push(entry);
  }
  const chains: { edge: RawEdge; flipped: boolean; ids: string[] }[] = [];
  const links: { top: string; bottom: string }[] = [];
  down.forEach(({ edge, top, bottom }, i) => {
    const ids = [top];
    for (let r = row.get(top)! + 1; r < row.get(bottom)!; r++) {
      const id = `\n${i}\n${r}`;
      const stop: Placed = { id, width: THROUGH_WIDTH, x: 0, through: true };
      placed.set(id, stop);
      rows[r].push(stop);
      ids.push(id);
    }
    ids.push(bottom);
    for (let n = 0; n + 1 < ids.length; n++) links.push({ top: ids[n], bottom: ids[n + 1] });
    chains.push({ edge, flipped: upward.has(edge), ids });
  });

  const above = new Map<string, string[]>();
  const below = new Map<string, string[]>();
  for (const { top, bottom } of links) {
    if (!above.has(bottom)) above.set(bottom, []);
    if (!below.has(top)) below.set(top, []);
    above.get(bottom)!.push(top);
    below.get(top)!.push(bottom);
  }

  // Order each row by where its neighbors are, sweeping down and back up a few times.
  const position = new Map<string, number>();
  const remember = () => rows.forEach((items) => items.forEach((item, i) => position.set(item.id, i)));
  remember();
  const reorder = (items: Placed[], neighbors: Map<string, string[]>) => {
    const score = new Map(
      items.map((item, i) => {
        const near = neighbors.get(item.id);
        return [item.id, near?.length ? near.reduce((sum, id) => sum + position.get(id)!, 0) / near.length : i];
      }),
    );
    items.sort((a, b) => score.get(a.id)! - score.get(b.id)! || a.id.localeCompare(b.id));
    items.forEach((item, i) => position.set(item.id, i));
  };
  for (let sweep = 0; sweep < 6; sweep++) {
    for (const items of rows) reorder(items, above);
    for (const items of [...rows].reverse()) reorder(items, below);
  }

  // Place each row in order, then keep sliding things over their neighbors.
  for (const items of rows) {
    let x = 0;
    for (const item of items) {
      item.x = x + item.width / 2;
      x += item.width + NODE_GAP;
    }
  }
  const settle = (items: Placed[], wanted: (item: Placed) => number) => {
    const targets = items.map(wanted);
    let left = -Infinity;
    items.forEach((item, i) => {
      item.x = Math.max(targets[i], left + item.width / 2);
      left = item.x + item.width / 2 + NODE_GAP;
    });
    // Pushing only to the right leans things over, so bring the row back to where it wanted to be.
    const shift = items.reduce((sum, item, i) => sum + targets[i] - item.x, 0) / (items.length || 1);
    items.forEach((item) => (item.x += shift));
  };
  const centerOf = (neighbors: Map<string, string[]>) => (item: Placed) => {
    const near = neighbors.get(item.id);
    if (!near?.length) return item.x;
    return near.reduce((sum, id) => sum + placed.get(id)!.x, 0) / near.length;
  };
  for (let pass = 0; pass < 12; pass++) {
    const neighbors = pass % 2 ? below : above;
    for (const items of pass % 2 ? [...rows].reverse() : rows) settle(items, centerOf(neighbors));
  }

  let lowest = Infinity;
  let highest = -Infinity;
  for (const item of placed.values()) {
    lowest = Math.min(lowest, item.x - item.width / 2);
    highest = Math.max(highest, item.x + item.width / 2);
  }
  for (const item of placed.values()) item.x -= lowest;

  return { placed, row, rowCount, chains, width: highest - lowest };
}

export function layOutGraph(notes: TextNote[], folders: string[], options: GraphOptions): GraphLayout {
  const { vertices, edges } = collect(notes, folders, options);
  const nodes: GraphNode[] = [];
  const drawn: GraphEdge[] = [];

  const degree = new Map<string, number>();
  for (const edge of edges) {
    degree.set(edge.from, (degree.get(edge.from) ?? 0) + 1);
    degree.set(edge.to, (degree.get(edge.to) ?? 0) + 1);
  }
  const joined = [...vertices.keys()].filter((id) => degree.has(id));
  const alone = [...vertices.keys()].filter((id) => !degree.has(id)).sort((a, b) => a.localeCompare(b));

  const place = (id: string, x: number, y: number) => {
    const vertex = vertices.get(id)!;
    nodes.push({ id, name: vertex.name, kind: vertex.kind, group: vertex.group, x, y, width: vertex.width, links: degree.get(id) ?? 0 });
  };

  // Groups go side by side, starting a new line of groups once one gets too wide.
  let shelfX = 0;
  let shelfY = NODE_HEIGHT / 2;
  let shelfHeight = 0;
  let width = 0;
  for (const ids of connectedGroups(joined, edges)) {
    const inGroup = new Set(ids);
    const group = layOutGroup(ids, edges.filter((edge) => inGroup.has(edge.from)), vertices);
    if (shelfX > 0 && shelfX + group.width > MAX_ROW_WIDTH) {
      shelfX = 0;
      shelfY += shelfHeight + GROUP_GAP;
      shelfHeight = 0;
    }
    const left = shelfX;
    const top = shelfY;
    for (const id of ids) place(id, left + group.placed.get(id)!.x, top + group.row.get(id)! * ROW_GAP);

    const pointOf = (id: string, rowIndex: number) => ({ x: left + group.placed.get(id)!.x, y: top + rowIndex * ROW_GAP });
    for (const chain of group.chains) {
      const startRow = group.row.get(chain.ids[0])!;
      const middle = chain.ids.map((id, i) => pointOf(id, startRow + i));
      // Lines leave from the bottom of the upper note and reach the top of the lower one.
      middle[0] = { ...middle[0], y: middle[0].y + NODE_HEIGHT / 2 };
      middle[middle.length - 1] = { ...middle[middle.length - 1], y: middle[middle.length - 1].y - NODE_HEIGHT / 2 };
      drawn.push({
        from: chain.edge.from,
        to: chain.edge.to,
        kind: chain.edge.kind,
        both: chain.edge.both,
        upward: chain.flipped,
        points: chain.flipped ? middle.reverse() : middle,
      });
    }
    shelfX += group.width + GROUP_GAP;
    shelfHeight = Math.max(shelfHeight, (group.rowCount - 1) * ROW_GAP + NODE_HEIGHT);
    width = Math.max(width, left + group.width);
  }
  let bottom = joined.length ? shelfY + shelfHeight - NODE_HEIGHT / 2 : 0;

  // Notes with no links, in rows along the bottom.
  let unlinkedTop: number | null = null;
  if (options.unlinked && alone.length) {
    const rowWidth = Math.max(width, 720);
    unlinkedTop = joined.length ? bottom + GROUP_GAP / 2 : 0;
    let x = 0;
    let y = unlinkedTop + 30 + NODE_HEIGHT / 2;
    for (const id of alone) {
      const vertex = vertices.get(id)!;
      if (x > 0 && x + vertex.width > rowWidth) {
        x = 0;
        y += NODE_HEIGHT + 16;
      }
      place(id, x + vertex.width / 2, y);
      x += vertex.width + NODE_GAP;
      width = Math.max(width, x - NODE_GAP);
    }
    bottom = y + NODE_HEIGHT / 2;
  }

  return { nodes, edges: drawn, width, height: bottom, unlinkedTop };
}

/** A smooth line through a run of points, leaving and arriving straight up and down. */
export function graphLinePath(points: { x: number; y: number }[]): string {
  let path = `M${points[0].x} ${points[0].y}`;
  for (let i = 1; i < points.length; i++) {
    const a = points[i - 1];
    const b = points[i];
    const middle = (a.y + b.y) / 2;
    path += `C${a.x} ${middle} ${b.x} ${middle} ${b.x} ${b.y}`;
  }
  return path;
}
