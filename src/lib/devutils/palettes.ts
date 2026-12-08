// Named color palettes ("folders" of colors, e.g. one per project).
// Pure functions over plain data; src/lib/stores/paletteStore.ts saves them.

export interface PaletteColor {
  id: string;
  /** As typed or picked: usually #rrggbb, #rrggbbaa for see-through colors. */
  value: string;
  /** Optional role, e.g. "primary" or "border". */
  name: string;
}

export interface Palette {
  id: string;
  name: string;
  colors: PaletteColor[];
  created: number;
}

export const newId = () =>
  typeof crypto !== 'undefined' && 'randomUUID' in crypto ? crypto.randomUUID() : Math.random().toString(36).slice(2);

export function makePalette(name: string, colors: { value: string; name?: string }[] = []): Palette {
  return {
    id: newId(),
    name: name.trim() || 'Untitled palette',
    colors: colors.map((c) => ({ id: newId(), value: c.value, name: c.name ?? '' })),
    created: Date.now(),
  };
}

/** A name not used yet: "New palette", "New palette 2", … */
export function uniqueName(base: string, taken: string[]): string {
  const used = new Set(taken.map((t) => t.toLowerCase()));
  if (!used.has(base.toLowerCase())) return base;
  for (let i = 2; ; i++) if (!used.has(`${base} ${i}`.toLowerCase())) return `${base} ${i}`;
}

/** "Brand Blue 2" → "brand-blue-2" (for CSS/SCSS/Tailwind names). */
export function slug(s: string): string {
  return (
    s
      .normalize('NFKD')
      .replace(/[̀-ͯ]/g, '')
      .toLowerCase()
      .replace(/[^a-z0-9]+/g, '-')
      .replace(/^-+|-+$/g, '') || 'color'
  );
}

/** Variable-style names for each color: its own name, else its number. Duplicates get -2, -3… */
export function colorKeys(p: Palette): string[] {
  const seen = new Map<string, number>();
  return p.colors.map((c, i) => {
    const base = c.name.trim() ? slug(c.name) : String(i + 1);
    const n = (seen.get(base) ?? 0) + 1;
    seen.set(base, n);
    return n === 1 ? base : `${base}-${n}`;
  });
}

export type ExportFormat = 'css' | 'scss' | 'tailwind' | 'json' | 'hex';

export const EXPORT_FORMATS: { id: ExportFormat; label: string }[] = [
  { id: 'css', label: 'CSS variables' },
  { id: 'scss', label: 'SCSS variables' },
  { id: 'tailwind', label: 'Tailwind colors' },
  { id: 'json', label: 'JSON' },
  { id: 'hex', label: 'Hex list' },
];

export function exportPalette(p: Palette, format: ExportFormat): string {
  const keys = colorKeys(p);
  const prefix = slug(p.name);
  switch (format) {
    case 'css':
      return `:root {\n${p.colors.map((c, i) => `  --${prefix}-${keys[i]}: ${c.value};`).join('\n')}\n}`;
    case 'scss':
      return p.colors.map((c, i) => `$${prefix}-${keys[i]}: ${c.value};`).join('\n');
    case 'tailwind':
      return `'${prefix}': {\n${p.colors.map((c, i) => `  '${keys[i]}': '${c.value}',`).join('\n')}\n},`;
    case 'json':
      return JSON.stringify(Object.fromEntries(p.colors.map((c, i) => [keys[i], c.value])), null, 2);
    case 'hex':
      return p.colors.map((c) => c.value).join('\n');
  }
}

// ---- Editing (each returns a new list; nothing is changed in place) ----

export function addColor(list: Palette[], paletteId: string, value: string): { list: Palette[]; added: boolean; colorId: string | null } {
  const p = list.find((x) => x.id === paletteId);
  if (!p) return { list, added: false, colorId: null };
  const existing = p.colors.find((c) => c.value.toLowerCase() === value.toLowerCase());
  if (existing) return { list, added: false, colorId: existing.id };
  const color = { id: newId(), value, name: '' };
  return { list: list.map((x) => (x.id === paletteId ? { ...x, colors: [...x.colors, color] } : x)), added: true, colorId: color.id };
}

export function updateColor(list: Palette[], paletteId: string, colorId: string, patch: Partial<Omit<PaletteColor, 'id'>>): Palette[] {
  return list.map((p) => (p.id === paletteId ? { ...p, colors: p.colors.map((c) => (c.id === colorId ? { ...c, ...patch } : c)) } : p));
}

export function removeColor(list: Palette[], paletteId: string, colorId: string): Palette[] {
  return list.map((p) => (p.id === paletteId ? { ...p, colors: p.colors.filter((c) => c.id !== colorId) } : p));
}

/** Move a color one place left (-1) or right (+1) within its palette. */
export function moveColor(list: Palette[], paletteId: string, colorId: string, dir: -1 | 1): Palette[] {
  return list.map((p) => {
    if (p.id !== paletteId) return p;
    const i = p.colors.findIndex((c) => c.id === colorId);
    const j = i + dir;
    if (i < 0 || j < 0 || j >= p.colors.length) return p;
    const colors = [...p.colors];
    [colors[i], colors[j]] = [colors[j], colors[i]];
    return { ...p, colors };
  });
}

// ---- Files ----

export const FILE_KIND = 'dev-toolkit-palettes';

export function toFile(list: Palette[]): string {
  return JSON.stringify({ kind: FILE_KIND, version: 1, palettes: list.map(({ name, colors }) => ({ name, colors: colors.map(({ value, name }) => ({ value, name })) })) }, null, 2);
}

/**
 * Read palettes from a file this app exported, or from a simple
 * { "name": ["#hex", …] } / ["#hex", …] JSON. Throws with a readable message.
 */
export function fromFile(text: string, fileName = 'Imported'): Palette[] {
  let data: unknown;
  try {
    data = JSON.parse(text);
  } catch {
    throw new Error('That file isn’t JSON.');
  }
  const isColor = (v: unknown): v is string => typeof v === 'string' && v.trim().length > 0 && v.length < 100;
  const colorsOf = (v: unknown): { value: string; name?: string }[] => {
    if (Array.isArray(v))
      return v.flatMap((c) =>
        isColor(c) ? [{ value: c.trim() }] : c && typeof c === 'object' && isColor((c as any).value) ? [{ value: (c as any).value.trim(), name: String((c as any).name ?? '') }] : []
      );
    if (v && typeof v === 'object') return Object.entries(v).flatMap(([k, c]) => (isColor(c) ? [{ value: c.trim(), name: k }] : []));
    return [];
  };
  const d = data as any;
  let out: Palette[] = [];
  if (d && d.kind === FILE_KIND && Array.isArray(d.palettes)) {
    out = d.palettes.map((p: any) => makePalette(String(p?.name ?? 'Imported'), colorsOf(p?.colors)));
  } else if (Array.isArray(d)) {
    out = [makePalette(fileName, colorsOf(d))];
  } else if (d && typeof d === 'object') {
    // { "Palette A": [...], "Palette B": {...} } or a single { "primary": "#..." }.
    const values = Object.values(d);
    if (values.every(isColor)) out = [makePalette(fileName, colorsOf(d))];
    else out = Object.entries(d).map(([name, v]) => makePalette(name, colorsOf(v)));
  }
  out = out.filter((p) => p.colors.length > 0);
  if (!out.length) throw new Error('No colors found in that file.');
  return out;
}
