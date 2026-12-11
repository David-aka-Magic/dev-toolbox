/** How the terminals in a tab are arranged: one of them, or a space split in two. */
export type PaneLayout =
  | { pane: string }
  | {
      id: string;
      /** Side by side, or one above the other. */
      direction: SplitDirection;
      /** How much of the space the first one gets, from 0 to 1. */
      share: number;
      first: PaneLayout;
      second: PaneLayout;
    };

export type SplitDirection = 'row' | 'column';
export type PaneSide = 'left' | 'right' | 'up' | 'down';

/** A place in the tab, where 1 is its full width or height. */
export interface PaneRect {
  x: number;
  y: number;
  width: number;
  height: number;
}

/** The line between two halves, and the space they're in. */
export interface PaneDivider {
  id: string;
  direction: SplitDirection;
  share: number;
  space: PaneRect;
}

export function placePanes(
  layout: PaneLayout,
  space: PaneRect = { x: 0, y: 0, width: 1, height: 1 },
): { panes: Record<string, PaneRect>; dividers: PaneDivider[] } {
  if ('pane' in layout) return { panes: { [layout.pane]: space }, dividers: [] };
  const { id, direction, share } = layout;
  const { x, y, width, height } = space;
  const [first, second] =
    direction === 'row'
      ? [{ ...space, width: width * share }, { ...space, x: x + width * share, width: width * (1 - share) }]
      : [{ ...space, height: height * share }, { ...space, y: y + height * share, height: height * (1 - share) }];
  const a = placePanes(layout.first, first);
  const b = placePanes(layout.second, second);
  return {
    panes: { ...a.panes, ...b.panes },
    dividers: [{ id, direction, share, space }, ...a.dividers, ...b.dividers],
  };
}

/** Gives half of a pane's space to another one, or to several that keep their arrangement. */
export function addBeside(layout: PaneLayout, pane: string, added: PaneLayout, side: PaneSide): PaneLayout {
  if ('pane' in layout) {
    if (layout.pane !== pane) return layout;
    const [first, second] = side === 'left' || side === 'up' ? [added, layout] : [layout, added];
    const direction = side === 'left' || side === 'right' ? 'row' : 'column';
    return { id: crypto.randomUUID(), direction, share: 0.5, first, second };
  }
  return {
    ...layout,
    first: addBeside(layout.first, pane, added, side),
    second: addBeside(layout.second, pane, added, side),
  };
}

/** Takes a pane out, and gives its space to the one it was split from. Null if it was the last one. */
export function removePane(layout: PaneLayout, pane: string): PaneLayout | null {
  if ('pane' in layout) return layout.pane === pane ? null : layout;
  const first = removePane(layout.first, pane);
  const second = removePane(layout.second, pane);
  return first && second ? { ...layout, first, second } : (first ?? second);
}

export function setShare(layout: PaneLayout, splitId: string, share: number): PaneLayout {
  if ('pane' in layout) return layout;
  if (layout.id === splitId) return { ...layout, share };
  return { ...layout, first: setShare(layout.first, splitId, share), second: setShare(layout.second, splitId, share) };
}

/** The pane at a point. */
export function paneAt(layout: PaneLayout, x: number, y: number): string | undefined {
  return Object.entries(placePanes(layout).panes).find(
    ([, r]) => x >= r.x && x <= r.x + r.width && y >= r.y && y <= r.y + r.height,
  )?.[0];
}

/** The pane next to another one. With several on that side, the one it has the longest edge with. */
export function paneBeside(layout: PaneLayout, pane: string, side: PaneSide): string | undefined {
  const { panes } = placePanes(layout);
  const from = panes[pane];
  if (!from) return undefined;
  const same = (a: number, b: number) => Math.abs(a - b) < 1e-6;
  const overlap = (a: number, aSize: number, b: number, bSize: number) => Math.min(a + aSize, b + bSize) - Math.max(a, b);
  let best: string | undefined;
  let longest = 1e-6;
  for (const [id, r] of Object.entries(panes)) {
    const touches =
      side === 'left' ? same(r.x + r.width, from.x)
      : side === 'right' ? same(r.x, from.x + from.width)
      : side === 'up' ? same(r.y + r.height, from.y)
      : same(r.y, from.y + from.height);
    if (!touches || id === pane) continue;
    const edge =
      side === 'left' || side === 'right'
        ? overlap(r.y, r.height, from.y, from.height)
        : overlap(r.x, r.width, from.x, from.width);
    if (edge > longest) [best, longest] = [id, edge];
  }
  return best;
}
