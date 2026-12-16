// How each project's page is laid out: where each tile is on a grid of 12 columns and rows
// of a fixed height, how big it is, and which tiles are hidden. Kept per project in
// localStorage, so that each can show what matters for it.
//
// Tiles never overlap. One that's moved or resized pushes the ones in its way down, and
// then everything rises as far as it can, so there are no gaps above a tile.

import { writable } from 'svelte/store';

export const TILE_IDS = ['folder', 'gantt', 'vault', 'snippets', 'sql', 'docker', 'logs', 'time'] as const;
export type TileId = (typeof TILE_IDS)[number];

export const COLUMNS = 12;
export const MIN_W = 2;
export const MIN_H = 2;
export const MAX_H = 24;

export type Box = { x: number; y: number; w: number; h: number };
/** Colors chosen for tiles, as hex codes. The others have their tool's own. */
export type TileColors = Partial<Record<TileId, string>>;
export type PageLayout = { boxes: Record<TileId, Box>; hidden: TileId[]; colors: TileColors };

/** Each tool's own color, for a tile that hasn't been given one. */
export const DEFAULT_COLORS: Record<TileId, string> = {
  folder: '#f0b44c',
  gantt: '#a07cf0',
  vault: '#4fd6be',
  snippets: '#f06aa8',
  sql: '#5b9cf0',
  docker: '#4cc3e6',
  logs: '#f87171',
  time: '#fb923c',
};
const isColor = (c: unknown): c is string => typeof c === 'string' && /^#[0-9a-f]{3,8}$/i.test(c);

/** Three tiles across the top, Gantt across the middle, two below it, then Logs and Time. */
const DEFAULT_BOXES: Record<TileId, Box> = {
  folder: { x: 0, y: 0, w: 4, h: 6 },
  vault: { x: 4, y: 0, w: 4, h: 6 },
  snippets: { x: 8, y: 0, w: 4, h: 6 },
  gantt: { x: 0, y: 6, w: 12, h: 4 },
  sql: { x: 0, y: 10, w: 6, h: 4 },
  docker: { x: 6, y: 10, w: 6, h: 4 },
  logs: { x: 0, y: 14, w: 12, h: 4 },
  time: { x: 0, y: 18, w: 6, h: 4 },
};

const KEY = 'project-page-layout';

const isTile = (id: unknown): id is TileId => TILE_IDS.includes(id as TileId);
const int = (n: unknown, fallback: number) => (Number.isFinite(n) ? Math.round(n as number) : fallback);

export const overlaps = (a: Box, b: Box) => a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h;

/** A box that fits the grid. */
function fit(box: Box): Box {
  const w = Math.min(Math.max(box.w, MIN_W), COLUMNS);
  const h = Math.min(Math.max(box.h, MIN_H), MAX_H);
  return { w, h, x: Math.min(Math.max(box.x, 0), COLUMNS - w), y: Math.max(box.y, 0) };
}

/**
 * Lays the boxes out without overlaps. The one that's `held` (being dragged or resized)
 * stays where it is; the rest keep their order from the top, each pushed down below what's
 * in its way and then raised as far as it can go.
 */
export function settle(boxes: Record<TileId, Box>, ids: TileId[], held?: TileId): Record<TileId, Box> {
  const out = { ...boxes };
  const placed: Box[] = [];
  const order = [...ids].sort((a, b) =>
    a === held ? -1 : b === held ? 1 : boxes[a].y - boxes[b].y || boxes[a].x - boxes[b].x,
  );
  for (const id of order) {
    const box = fit(boxes[id]);
    if (id !== held) {
      while (box.y > 0 && !placed.some((p) => overlaps({ ...box, y: box.y - 1 }, p))) box.y--;
    }
    while (placed.some((p) => overlaps(box, p))) box.y++;
    placed.push(box);
    out[id] = box;
  }
  return out;
}

/** Where a tile goes when it's shown again: at the bottom, at its old size. */
function atBottom(boxes: Record<TileId, Box>, ids: TileId[], id: TileId): Box {
  const bottom = Math.max(0, ...ids.filter((i) => i !== id).map((i) => boxes[i].y + boxes[i].h));
  return { ...boxes[id], x: 0, y: bottom };
}

/** A saved layout made whole: tiles added since it was saved get their usual place. */
function complete(saved: Partial<PageLayout> | undefined): PageLayout {
  const hidden = (saved?.hidden ?? []).filter(isTile);
  const boxes = {} as Record<TileId, Box>;
  for (const id of TILE_IDS) {
    const b = saved?.boxes?.[id];
    const d = DEFAULT_BOXES[id];
    boxes[id] = b ? fit({ x: int(b.x, d.x), y: int(b.y, d.y), w: int(b.w, d.w), h: int(b.h, d.h) }) : { ...d };
  }
  const shown = TILE_IDS.filter((id) => !hidden.includes(id));
  const colors: TileColors = {};
  for (const id of TILE_IDS) if (isColor(saved?.colors?.[id])) colors[id] = saved!.colors![id];
  return { boxes: settle(boxes, shown), hidden, colors };
}

function read(): Record<string, Partial<PageLayout>> {
  try {
    return JSON.parse(localStorage.getItem(KEY) ?? '{}') ?? {};
  } catch {
    return {};
  }
}

export const pageLayouts = writable<Record<string, Partial<PageLayout>>>(read());
pageLayouts.subscribe((all) => localStorage.setItem(KEY, JSON.stringify(all)));

export const layoutOf = (all: Record<string, Partial<PageLayout>>, projectId: string) => complete(all[projectId]);

export const shownTiles = (layout: PageLayout) => TILE_IDS.filter((id) => !layout.hidden.includes(id));

export function saveLayout(projectId: string, layout: PageLayout) {
  pageLayouts.update((all) => ({ ...all, [projectId]: layout }));
}

/** Puts a tile somewhere else, or makes it another size, starting from `from`. */
export function placeTile(from: PageLayout, id: TileId, box: Box): PageLayout {
  const boxes = { ...from.boxes, [id]: fit(box) };
  return { ...from, boxes: settle(boxes, shownTiles(from), id) };
}

/** Lets everything rise into the gaps, as after a drag. */
export const tidy = (layout: PageLayout): PageLayout => ({ ...layout, boxes: settle(layout.boxes, shownTiles(layout)) });

export function hideTile(layout: PageLayout, id: TileId): PageLayout {
  return tidy({ ...layout, hidden: [...layout.hidden, id] });
}

export function showTile(layout: PageLayout, id: TileId): PageLayout {
  const hidden = layout.hidden.filter((x) => x !== id);
  const shown = TILE_IDS.filter((x) => !hidden.includes(x));
  return tidy({ ...layout, hidden, boxes: { ...layout.boxes, [id]: atBottom(layout.boxes, shown, id) } });
}

/** Gives a tile a color, or its tool's own again with null. */
export function colorTile(layout: PageLayout, id: TileId, color: string | null): PageLayout {
  const { [id]: _, ...colors } = layout.colors;
  return { ...layout, colors: color ? { ...colors, [id]: color } : colors };
}

/** Puts the tiles back where they start, keeping their colors. */
export function resetPlaces(projectId: string) {
  pageLayouts.update((all) => ({ ...all, [projectId]: { colors: all[projectId]?.colors } }));
}


/** What the page hands each tile about how it's shown. */
export type TileChrome = {
  customizing: boolean;
  dragging: boolean;
  /** The tile's color: the one chosen for it, or its tool's own. */
  color: string;
  /** Whether it's the tool's own color, rather than one that was chosen. */
  usual: boolean;
  onhide: () => void;
  /** Changes the color; null goes back to the tool's own. `save` is false while it's still being picked. */
  oncolor: (color: string | null, save: boolean) => void;
};
