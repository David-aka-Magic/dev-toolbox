import { writable, get } from 'svelte/store';
import * as P from '$lib/devutils/palettes';
import type { Palette } from '$lib/devutils/palettes';

/**
 * Saved color palettes (Dev Utilities → Color). Kept in the app's local
 * storage; use Export to keep a copy as a file.
 */

const KEY = 'devutils-palettes';
const ACTIVE_KEY = 'devutils-palette-active';

function load(): Palette[] {
  try {
    const v = JSON.parse(localStorage.getItem(KEY) ?? '[]');
    return Array.isArray(v) ? v : [];
  } catch {
    return [];
  }
}

export const palettes = writable<Palette[]>(load());
/** The palette that "Add to palette" puts colors in. */
export const activePaletteId = writable<string | null>(localStorage.getItem(ACTIVE_KEY));

palettes.subscribe((list) => localStorage.setItem(KEY, JSON.stringify(list)));
activePaletteId.subscribe((id) => (id ? localStorage.setItem(ACTIVE_KEY, id) : localStorage.removeItem(ACTIVE_KEY)));

// Another window of the app changed them: follow along.
if (typeof window !== 'undefined') {
  window.addEventListener('storage', (e) => {
    if (e.key === KEY) palettes.set(load());
  });
}

export function createPalette(name?: string): string {
  const list = get(palettes);
  const p = P.makePalette(name ?? P.uniqueName('New palette', list.map((x) => x.name)));
  palettes.set([...list, p]);
  activePaletteId.set(p.id);
  return p.id;
}

export function renamePalette(id: string, name: string) {
  const n = name.trim();
  if (!n) return;
  palettes.update((list) => list.map((p) => (p.id === id ? { ...p, name: n } : p)));
}

export function deletePalette(id: string) {
  palettes.update((list) => list.filter((p) => p.id !== id));
  if (get(activePaletteId) === id) activePaletteId.set(get(palettes)[0]?.id ?? null);
}

/** Add a color to a palette (the active one by default, made if there is none). */
export function addColor(value: string, paletteId?: string): { added: boolean; paletteId: string; colorId: string | null } {
  let id = paletteId ?? get(activePaletteId);
  if (!id || !get(palettes).some((p) => p.id === id)) id = createPalette();
  const r = P.addColor(get(palettes), id, value);
  palettes.set(r.list);
  return { added: r.added, paletteId: id, colorId: r.colorId };
}

export const updateColor = (pid: string, cid: string, patch: Partial<Omit<P.PaletteColor, 'id'>>) =>
  palettes.update((l) => P.updateColor(l, pid, cid, patch));
export const removeColor = (pid: string, cid: string) => palettes.update((l) => P.removeColor(l, pid, cid));
export const moveColor = (pid: string, cid: string, dir: -1 | 1) => palettes.update((l) => P.moveColor(l, pid, cid, dir));

/** Add imported palettes; names that clash get a number. */
export function importPalettes(incoming: Palette[]) {
  const list = get(palettes);
  const names = list.map((p) => p.name);
  const renamed = incoming.map((p) => {
    const name = P.uniqueName(p.name, names);
    names.push(name);
    return { ...p, name };
  });
  palettes.set([...list, ...renamed]);
  return renamed.length;
}
