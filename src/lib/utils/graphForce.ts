// The graph of notes, laid out the way a physics toy would settle: circles push each other
// apart, links pull them together like springs, and the Vault circle in the middle is
// tied to every note. Each circle's size follows its file's size, and its name is written
// inside it, wrapped and shrunk to fit.
//
// Nothing here draws; GraphView runs `tick` once a frame until things come to rest.

import { findLinks, noteName, parentOf, resolveLink, type TextNote } from './vaultLinks';

export type GraphOptions = {
  /** Include notes that have no links. */
  unlinked: boolean;
  /** Include nodes (folders) as well, each tied to what's in it. */
  folders: boolean;
  /** Show only what's around this note, up to `depth` links away. */
  around: string | null;
  depth: number;
};

export type GraphKind = 'note' | 'folder' | 'vault';

export type GraphNode = {
  id: string;
  name: string;
  kind: GraphKind;
  /** The top-level node it's in, which decides its color. Empty for the top of the vault. */
  group: string;
  /** Characters in the note, or in every note inside a node. */
  size: number;
  r: number;
  lines: string[];
  fontSize: number;
  /** How many links it has, either way, not counting the Vault's. */
  links: number;
  x: number;
  y: number;
  vx: number;
  vy: number;
  /** Put somewhere by hand, so it stays there. */
  pinned: boolean;
};

export type GraphEdge = {
  from: string;
  to: string;
  kind: 'link' | 'folder' | 'vault';
  /** Each note links to the other. */
  both: boolean;
};

/** The Vault's own circle. Can't be a path, so it can't clash with a note. */
export const VAULT_ID = '\0vault';

const NOTE_MIN_R = 28;
const NOTE_MAX_R = 62;
const FOLDER_MIN_R = 30;
const FOLDER_MAX_R = 70;
const VAULT_R = 70;

/** How the graph moves. Lengths are the room between circles' edges; strengths are how hard each kind of line pulls. */
export const FORCES = {
  repel: 700,
  /** Circles further apart than this stop pushing each other. */
  reach: 450,
  /** The least room between any two circles. */
  pad: 8,
  gravity: 0.01,
  link: { length: 70, strength: 0.05 },
  /** A node to what's in it. */
  folder: { length: 30, strength: 0.3 },
  /** The Vault to a top-level node. */
  vaultFolder: { length: 180, strength: 0.1 },
  /** The Vault to a note. */
  vaultNote: { length: 100, strength: 0.03 },
};

type Collected = { vertices: Map<string, Omit<GraphNode, 'x' | 'y' | 'vx' | 'vy' | 'pinned' | 'r' | 'lines' | 'fontSize' | 'links'>>; edges: GraphEdge[] };

function collect(notes: TextNote[], folders: string[], options: GraphOptions): Collected {
  const paths = notes.map((note) => note.path);
  const vertices: Collected['vertices'] = new Map();
  const groupOf = (path: string) => (path.includes('/') ? path.slice(0, path.indexOf('/')) : '');

  for (const note of notes) {
    vertices.set(note.path, { id: note.path, name: noteName(note.path), kind: 'note', group: groupOf(note.path), size: note.content?.length ?? 0 });
  }

  const pairs = new Map<string, GraphEdge>();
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
      vertices.set(folder, { id: folder, name: noteName(folder), kind: 'folder', group: folder.split('/')[0], size: 0 });
    }
    for (const note of notes) {
      for (let at = parentOf(note.path); at; at = parentOf(at)) {
        const folder = vertices.get(at);
        if (folder) folder.size += note.content?.length ?? 0;
      }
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

/**
 * Splits a name into lines of at most `width` characters at its spaces. A word too long
 * for a line is broken only when `breakWords`; otherwise there's no fit, and null.
 */
function wrap(name: string, width: number, breakWords: boolean): string[] | null {
  const lines: string[] = [];
  let line = '';
  for (const word of name.split(/\s+/).filter(Boolean)) {
    if (word.length > width && !breakWords) return null;
    let rest = word;
    while (rest) {
      const room = width - (line ? line.length + 1 : 0);
      if (rest.length <= room) {
        line = line ? `${line} ${rest}` : rest;
        rest = '';
      } else if (line) {
        lines.push(line);
        line = '';
      } else {
        lines.push(rest.slice(0, width));
        rest = rest.slice(width);
      }
    }
  }
  if (line) lines.push(line);
  return lines;
}

const MIN_FONT = 8;
const MAX_FONT = 14;

/**
 * The largest text that fits the name inside a circle, on one to three lines. Smaller text
 * comes before splitting a word, and a name that won't fit even then is cut short.
 */
export function fitLabel(name: string, r: number, bold = false): { lines: string[]; fontSize: number } {
  const charWidth = bold ? 0.62 : 0.57;
  /** How many characters fit on each of `count` lines: the outer ones, nearer the circle's edge, have the least room. */
  const widthFor = (fontSize: number, count: number) => {
    const half = ((count - 1) * fontSize * 1.15) / 2 + fontSize / 2;
    const across = 2 * Math.sqrt(Math.max(r * r - half * half, 0)) - 6;
    return Math.floor(across / (fontSize * charWidth));
  };
  const maxLinesFor = (fontSize: number) => Math.max(1, Math.min(3, Math.floor((r * 1.5) / (fontSize * 1.15))));

  for (const breakWords of [false, true]) {
    for (let fontSize = MAX_FONT; fontSize >= MIN_FONT; fontSize--) {
      for (let count = 1; count <= maxLinesFor(fontSize); count++) {
        const width = widthFor(fontSize, count);
        if (width < 3) continue;
        const lines = wrap(name, width, breakWords);
        if (lines && lines.length <= count) return { lines, fontSize };
      }
    }
  }

  const count = maxLinesFor(MIN_FONT);
  const width = Math.max(widthFor(MIN_FONT, count), 3);
  const kept = wrap(name, width, true)!.slice(0, count);
  kept[count - 1] = `${kept[count - 1].slice(0, width - 1)}…`;
  return { lines: kept, fontSize: MIN_FONT };
}

/** Bigger files get bigger circles. The area goes with the size, against the biggest one shown. */
function radius(size: number, biggest: number, min: number, max: number): number {
  return min + (max - min) * Math.sqrt(biggest > 0 ? size / biggest : 0);
}

export function buildGraph(notes: TextNote[], folders: string[], options: GraphOptions): { nodes: GraphNode[]; edges: GraphEdge[] } {
  const { vertices, edges } = collect(notes, folders, options);

  const links = new Map<string, number>();
  for (const edge of edges) {
    links.set(edge.from, (links.get(edge.from) ?? 0) + 1);
    links.set(edge.to, (links.get(edge.to) ?? 0) + 1);
  }
  if (!options.unlinked) {
    for (const [id, vertex] of vertices) if (vertex.kind === 'note' && !links.has(id) && id !== options.around) vertices.delete(id);
  }

  const all = [...vertices.values()];
  const biggestNote = Math.max(0, ...all.filter((v) => v.kind === 'note').map((v) => v.size));
  const biggestFolder = Math.max(0, ...all.filter((v) => v.kind === 'folder').map((v) => v.size));

  const nodes: GraphNode[] = all
    .sort((a, b) => a.id.localeCompare(b.id))
    .map((vertex) => {
      const r = vertex.kind === 'note' ? radius(vertex.size, biggestNote, NOTE_MIN_R, NOTE_MAX_R) : radius(vertex.size, biggestFolder, FOLDER_MIN_R, FOLDER_MAX_R);
      return { ...vertex, r, ...fitLabel(vertex.name, r, vertex.kind === 'folder'), links: links.get(vertex.id) ?? 0, x: 0, y: 0, vx: 0, vy: 0, pinned: false };
    });

  if (!nodes.length) return { nodes, edges: [] };

  // The Vault in the middle. With nodes shown, it's tied to the top of the tree (each
  // top-level node, and the notes not in one), so it reads Vault, node, note. Without
  // them, it's tied to every note.
  nodes.unshift({
    id: VAULT_ID,
    name: 'Vault',
    kind: 'vault',
    group: '',
    size: all.reduce((sum, v) => sum + (v.kind === 'note' ? v.size : 0), 0),
    r: VAULT_R,
    ...fitLabel('Vault', VAULT_R, true),
    links: 0,
    x: 0,
    y: 0,
    vx: 0,
    vy: 0,
    pinned: false,
  });
  const shown = new Set(nodes.map((node) => node.id));
  const drawn = edges.filter((edge) => shown.has(edge.from) && shown.has(edge.to));
  for (const node of nodes) {
    if (node.kind === 'vault') continue;
    // In a node that's shown, it hangs off that node instead.
    const parent = parentOf(node.id);
    if (node.kind === 'note' && !options.folders) drawn.push({ from: VAULT_ID, to: node.id, kind: 'vault', both: false });
    else if (!parent || !shown.has(parent)) drawn.push({ from: VAULT_ID, to: node.id, kind: 'vault', both: false });
  }
  return { nodes, edges: drawn };
}

/**
 * Puts each node where it was last time, if it's known; new ones go next to something
 * they're linked to, or on a spiral out from the middle. Returns how many were known.
 */
export function placeNodes(nodes: GraphNode[], edges: GraphEdge[], known: Map<string, { x: number; y: number; pinned?: boolean }>): number {
  let found = 0;
  const byId = new Map(nodes.map((node) => [node.id, node]));
  const fresh: GraphNode[] = [];
  for (const node of nodes) {
    const at = known.get(node.id);
    if (at) {
      node.x = at.x;
      node.y = at.y;
      node.pinned = at.pinned ?? false;
      found++;
    } else {
      fresh.push(node);
    }
  }
  fresh.forEach((node, i) => {
    if (node.kind === 'vault') return;
    const neighbor = edges
      .filter((edge) => edge.kind !== 'vault' && (edge.from === node.id || edge.to === node.id))
      .map((edge) => byId.get(edge.from === node.id ? edge.to : edge.from)!)
      .find((other) => known.has(other.id));
    // A spiral that spreads them evenly, the same every time.
    const angle = i * 2.39996;
    const distance = neighbor ? node.r + neighbor.r + 30 : 140 + 28 * Math.sqrt(i + 1);
    const from = neighbor ?? { x: 0, y: 0 };
    node.x = from.x + Math.cos(angle) * distance;
    node.y = from.y + Math.sin(angle) * distance;
  });
  return found;
}

/** Doesn't move by itself: put by hand, being dragged, or the Vault, which anchors the middle. */
const stays = (node: GraphNode, held: string | null) => node.pinned || node.id === held || node.kind === 'vault';

/** Moves everything a little toward rest. `alpha` is how lively it still is, from 1 down to nothing. */
export function tick(nodes: GraphNode[], edges: GraphEdge[], byId: Map<string, GraphNode>, alpha: number, held: string | null) {
  // Everything pushes everything else away, more strongly up close.
  for (let i = 0; i < nodes.length; i++) {
    const a = nodes[i];
    for (let j = i + 1; j < nodes.length; j++) {
      const b = nodes[j];
      let dx = b.x - a.x;
      let dy = b.y - a.y;
      let d2 = dx * dx + dy * dy;
      if (d2 < 1) {
        dx = (i - j) * 0.5 + 0.3;
        dy = 0.4;
        d2 = dx * dx + dy * dy;
      }
      if (d2 > FORCES.reach * FORCES.reach) continue;
      const strength = (FORCES.repel * alpha * (a.r + b.r)) / 60 / d2;
      a.vx -= dx * strength;
      a.vy -= dy * strength;
      b.vx += dx * strength;
      b.vy += dy * strength;
    }
  }

  // Links pull toward a comfortable length between the circles' edges.
  for (const edge of edges) {
    const a = byId.get(edge.from)!;
    const b = byId.get(edge.to)!;
    const dx = b.x - a.x;
    const dy = b.y - a.y;
    const d = Math.sqrt(dx * dx + dy * dy) || 1;
    const spring = edge.kind === 'vault' ? (b.kind === 'folder' ? FORCES.vaultFolder : FORCES.vaultNote) : edge.kind === 'folder' ? FORCES.folder : FORCES.link;
    const rest = a.r + b.r + spring.length;
    const pull = ((d - rest) / d) * spring.strength * alpha;
    a.vx += dx * pull;
    a.vy += dy * pull;
    b.vx -= dx * pull;
    b.vy -= dy * pull;
  }

  // A gentle pull to the middle keeps groups from drifting off.
  for (const node of nodes) {
    node.vx -= node.x * FORCES.gravity * alpha;
    node.vy -= node.y * FORCES.gravity * alpha;
  }

  for (const node of nodes) {
    if (stays(node, held)) {
      node.vx = node.vy = 0;
      continue;
    }
    node.vx *= 0.6;
    node.vy *= 0.6;
    node.x += node.vx;
    node.y += node.vy;
  }

  // Circles don't overlap: any that do are pushed apart.
  for (let i = 0; i < nodes.length; i++) {
    const a = nodes[i];
    for (let j = i + 1; j < nodes.length; j++) {
      const b = nodes[j];
      const dx = b.x - a.x;
      const dy = b.y - a.y;
      const min = a.r + b.r + FORCES.pad;
      const d2 = dx * dx + dy * dy;
      if (d2 >= min * min) continue;
      const d = Math.sqrt(d2) || 0.01;
      const overlap = (min - d) / d;
      const aFixed = stays(a, held);
      const bFixed = stays(b, held);
      if (aFixed && bFixed) continue;
      const share = aFixed ? 0 : bFixed ? 1 : 0.5;
      a.x -= dx * overlap * share;
      a.y -= dy * overlap * share;
      b.x += dx * overlap * (1 - share);
      b.y += dy * overlap * (1 - share);
    }
  }
}

/** Where a line between two circles starts and ends: on their edges, not their middles. */
export function edgeEnds(a: GraphNode, b: GraphNode, gap = 2): { x1: number; y1: number; x2: number; y2: number } {
  const dx = b.x - a.x;
  const dy = b.y - a.y;
  const d = Math.sqrt(dx * dx + dy * dy) || 1;
  const ux = dx / d;
  const uy = dy / d;
  return {
    x1: a.x + ux * (a.r + gap),
    y1: a.y + uy * (a.r + gap),
    x2: b.x - ux * (b.r + gap),
    y2: b.y - uy * (b.r + gap),
  };
}
