// Custom themes: plain data and pure functions. src/lib/stores/theme.ts saves and applies them.
//
// A theme sets seven main colors. Everything else the app's CSS needs is worked out from
// those, unless the theme overrides it. Any color can point at a palette color, so that
// changing the palette changes the theme.

import { contrast, luminance, parseHex, parseRgbString, toHex, toRgbString, type Rgba } from '$lib/devutils/color';
import type { Palette } from '$lib/devutils/palettes';

/** A color in a theme. `value` is also what's used if the palette color it points at is gone. */
export type ColorRef = { value: string; paletteId?: string; colorId?: string };

export type ThemeSlot = { cssVar: string; label: string; hint: string };

export const MAIN_SLOTS: ThemeSlot[] = [
  { cssVar: '--bg-main', label: 'Background', hint: 'Behind the main content of each tool' },
  { cssVar: '--bg-panel', label: 'Panels', hint: 'Side panels, cards and menus' },
  { cssVar: '--bg-input', label: 'Inputs', hint: 'Text boxes and dropdowns' },
  { cssVar: '--border', label: 'Borders', hint: 'Lines between things' },
  { cssVar: '--text-main', label: 'Text', hint: 'Most of the text in the app' },
  { cssVar: '--text-muted', label: 'Muted text', hint: 'Hints, labels and idle icons' },
  { cssVar: '--border-focus', label: 'Accent', hint: 'Whatever is selected or focused' },
];

export const ADVANCED_SLOTS: ThemeSlot[] = [
  { cssVar: '--bg-header', label: 'Title bar and tool bar', hint: 'A shade of Panels' },
  { cssVar: '--accent-text', label: 'Text on accent', hint: 'White or black, whichever reads better' },
  { cssVar: '--hover-bg', label: 'Hover', hint: 'A faint tint of Text' },
  { cssVar: '--selection', label: 'Selection', hint: 'A faint tint of Accent' },
  { cssVar: '--tab-active-bg', label: 'Active tab', hint: 'The same as Background' },
  { cssVar: '--tab-active-fg', label: 'Active tab text', hint: 'The same as Text' },
  { cssVar: '--tab-active-border', label: 'Active tab line', hint: 'The same as Accent' },
  { cssVar: '--tab-inactive-bg', label: 'Other tabs', hint: 'See-through' },
  { cssVar: '--tab-inactive-fg', label: 'Other tabs text', hint: 'The same as Muted text' },
  { cssVar: '--scrollbar-track', label: 'Scrollbar track', hint: 'See-through' },
  { cssVar: '--scrollbar-thumb', label: 'Scrollbar', hint: 'Between Background and Text' },
  { cssVar: '--scrollbar-thumb-hover', label: 'Scrollbar, hovered', hint: 'A little closer to Text' },
  { cssVar: '--scrollbar-thumb-active', label: 'Scrollbar, dragged', hint: 'Closer to Text again' },
];

export const THEME_VARS = [...MAIN_SLOTS, ...ADVANCED_SLOTS].map((slot) => slot.cssVar);

export type CustomTheme = {
  id: string;
  name: string;
  /** By CSS variable. The main colors are always here; advanced ones only when overridden. */
  colors: Record<string, ColorRef>;
};

export const BUILT_IN_THEMES = [
  { value: 'dark', label: 'Dark (Default)' },
  { value: 'light', label: 'Light' },
  { value: 'dracula', label: 'Dracula' },
  { value: 'monokai', label: 'Monokai' },
];

const BLACK: Rgba = { r: 0, g: 0, b: 0, a: 1 };

let probe: CanvasRenderingContext2D | null | undefined;

/** Any CSS color as numbers, or null if it isn't one. */
export function parseColor(value: string): Rgba | null {
  const text = value.trim();
  const direct = parseHex(text) ?? parseRgbString(text);
  if (direct) return direct;
  if (typeof document === 'undefined' || !CSS.supports('color', text)) return null;
  probe ??= document.createElement('canvas').getContext('2d', { willReadFrequently: true });
  if (!probe) return null;
  probe.clearRect(0, 0, 1, 1);
  probe.fillStyle = text;
  probe.fillRect(0, 0, 1, 1);
  const [r, g, b, a] = probe.getImageData(0, 0, 1, 1).data;
  return { r, g, b, a: Math.round((a / 255) * 1000) / 1000 };
}

/** What a native color input can show: #rrggbb with any see-through part dropped. */
export function opaqueHex(value: string): string {
  return toHex({ ...(parseColor(value) ?? BLACK), a: 1 });
}

function mix(from: Rgba, to: Rgba, amount: number): Rgba {
  const at = (a: number, b: number) => a + (b - a) * amount;
  return { r: at(from.r, to.r), g: at(from.g, to.g), b: at(from.b, to.b), a: 1 };
}

/** The palette color a reference points at, if it's still there. */
export function linkedColor(ref: ColorRef | undefined, palettes: Palette[]) {
  if (!ref?.paletteId) return null;
  const palette = palettes.find((p) => p.id === ref.paletteId);
  const color = palette?.colors.find((c) => c.id === ref.colorId);
  return palette && color ? { palette, color } : null;
}

const refValue = (ref: ColorRef | undefined, palettes: Palette[]) => linkedColor(ref, palettes)?.color.value ?? ref?.value ?? '';

/** Whether a background needs light text on it. */
export const isDarkColor = (color: Rgba) => luminance(color) < 0.18;

/** White where it reads well enough, as it usually looks best on a button, or else near-black. */
/** Black or white, whichever reads better on a color given as text. */
export function textOnColor(color: string): string {
  const parsed = parseColor(color);
  return parsed ? textOn(parsed) : '#fff';
}

function textOn(color: Rgba): string {
  const WHITE: Rgba = { r: 255, g: 255, b: 255, a: 1 };
  return contrast(WHITE, color) >= 3 ? '#ffffff' : '#111111';
}

/** Every CSS variable's value for a theme. */
export function resolveTheme(theme: CustomTheme, palettes: Palette[]): Record<string, string> {
  const main = (cssVar: string) => parseColor(refValue(theme.colors[cssVar], palettes)) ?? BLACK;
  const text = (cssVar: string) => toHex(main(cssVar));

  const background = main('--bg-main');
  const panel = main('--bg-panel');
  const foreground = main('--text-main');
  const accent = main('--border-focus');
  const dark = isDarkColor(background);

  const colors: Record<string, string> = {
    '--bg-main': text('--bg-main'),
    '--bg-panel': text('--bg-panel'),
    '--bg-input': text('--bg-input'),
    '--border': text('--border'),
    '--text-main': text('--text-main'),
    '--text-muted': text('--text-muted'),
    '--border-focus': text('--border-focus'),
    '--bg-header': toHex(mix(panel, BLACK, dark ? 0.3 : 0.06)),
    '--accent-text': textOn(accent),
    '--hover-bg': toRgbString({ ...foreground, a: 0.07 }),
    '--selection': toRgbString({ ...accent, a: 0.25 }),
    '--tab-active-bg': text('--bg-main'),
    '--tab-active-fg': text('--text-main'),
    '--tab-active-border': text('--border-focus'),
    '--tab-inactive-bg': 'transparent',
    '--tab-inactive-fg': text('--text-muted'),
    '--scrollbar-track': 'transparent',
    '--scrollbar-thumb': toHex(mix(background, foreground, 0.2)),
    '--scrollbar-thumb-hover': toHex(mix(background, foreground, 0.33)),
    '--scrollbar-thumb-active': toHex(mix(background, foreground, 0.47)),
  };

  for (const { cssVar } of ADVANCED_SLOTS) {
    const value = refValue(theme.colors[cssVar], palettes);
    if (value && parseColor(value)) colors[cssVar] = value;
  }
  return colors;
}

/** Warnings about text that would be hard to read, worst first. */
export function readabilityWarnings(colors: Record<string, string>): string[] {
  const background = parseColor(colors['--bg-main']) ?? BLACK;
  const check = (cssVar: string, label: string, least: number) => {
    const ratio = contrast(parseColor(colors[cssVar]) ?? BLACK, background);
    return ratio < least ? `${label} is hard to read on this background (${ratio.toFixed(1)}:1).` : null;
  };
  return [check('--text-main', 'Text', 4.5), check('--text-muted', 'Muted text', 2.5)].filter((w): w is string => !!w);
}

/** Saved data that's been through a file or an older version: keeps only what makes sense. */
export function cleanThemes(data: unknown): CustomTheme[] {
  if (!Array.isArray(data)) return [];
  const known = new Set(THEME_VARS);
  const themes: CustomTheme[] = [];
  for (const item of data) {
    if (!item || typeof item.id !== 'string' || typeof item.name !== 'string' || typeof item.colors !== 'object') continue;
    const colors: Record<string, ColorRef> = {};
    for (const [cssVar, ref] of Object.entries(item.colors ?? {})) {
      const value = (ref as ColorRef | null)?.value;
      if (!known.has(cssVar) || typeof value !== 'string') continue;
      const { paletteId, colorId } = ref as ColorRef;
      colors[cssVar] = typeof paletteId === 'string' && typeof colorId === 'string' ? { value, paletteId, colorId } : { value };
    }
    if (MAIN_SLOTS.every((slot) => colors[slot.cssVar])) themes.push({ id: item.id, name: item.name, colors });
  }
  return themes;
}
