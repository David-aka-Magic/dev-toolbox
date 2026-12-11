// The colors chosen for circles in the graph, by the path of the note or node. A node's color
// is also that of everything in it that doesn't have its own.

import { parentOf } from './vaultLinks';

export type GraphColors = Map<string, string>;

/** Colors to pick from. The first ones are also given to top-level nodes that have none chosen. */
export const GRAPH_PALETTE = [
  { name: 'Blue', value: '#60a5fa' },
  { name: 'Green', value: '#34d399' },
  { name: 'Orange', value: '#f59e0b' },
  { name: 'Pink', value: '#f472b6' },
  { name: 'Purple', value: '#a78bfa' },
  { name: 'Cyan', value: '#22d3ee' },
  { name: 'Red', value: '#f87171' },
  { name: 'Lime', value: '#a3e635' },
  { name: 'Yellow', value: '#fde047' },
  { name: 'Brown', value: '#b08968' },
  { name: 'Gray', value: '#94a3b8' },
  { name: 'White', value: '#f8fafc' },
];
export const AUTOMATIC_COLORS = GRAPH_PALETTE.slice(0, 8).map((color) => color.value);

/** The color chosen for something, or for the nearest node it's in. */
export function graphColorOf(colors: GraphColors, path: string): string | undefined {
  for (let at = path; at; at = parentOf(at)) {
    const color = colors.get(at);
    if (color) return color;
  }
  return undefined;
}

/** A vault's graph file, keeping only hex codes as these end up in the page's styles. */
export function parseGraphColors(text: string | null): GraphColors {
  try {
    const colors: unknown = JSON.parse(text ?? '{}')?.colors;
    if (!colors || typeof colors !== 'object') return new Map();
    return new Map(
      Object.entries(colors).filter((entry): entry is [string, string] => typeof entry[1] === 'string' && /^#[0-9a-f]{6}$/i.test(entry[1])),
    );
  } catch {
    return new Map();
  }
}

export const graphColorsFile = (colors: GraphColors) =>
  `${JSON.stringify({ version: 1, colors: Object.fromEntries([...colors].sort(([a], [b]) => a.localeCompare(b))) }, null, 2)}\n`;
