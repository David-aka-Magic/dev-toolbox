import { writable, get } from 'svelte/store';
import { normalizePath, joinPath } from '../../components/filesystem/hooks/fileUtils';

/** A folder or file pinned in the File Manager (its favorites). */
export interface PinnedItem {
  path: string;
  name: string;
  is_dir: boolean;
}

const STORAGE_KEY = 'explorer-pinned';

/** The name to show: the last part of the path, or "C:" for a drive. */
export function pinName(path: string): string {
  const parts = path.split(/[\\/]/).filter(Boolean);
  return parts[parts.length - 1] ?? path;
}

function load(): PinnedItem[] {
  try {
    const stored = typeof localStorage !== 'undefined' ? localStorage.getItem(STORAGE_KEY) : null;
    const parsed = stored ? JSON.parse(stored) : [];
    return Array.isArray(parsed)
      ? parsed.filter((p) => p && typeof p.path === 'string' && typeof p.is_dir === 'boolean')
      : [];
  } catch {
    return [];
  }
}

function createPinnedStore() {
  const store = writable<PinnedItem[]>(load());
  const { subscribe, update } = store;

  subscribe((val) => {
    if (typeof localStorage !== 'undefined') localStorage.setItem(STORAGE_KEY, JSON.stringify(val));
  });

  const same = (a: string, b: string) => normalizePath(a) === normalizePath(b);

  return {
    subscribe,

    isPinned: (path: string) => get(store).some((p) => same(p.path, path)),

    pin: (path: string, is_dir: boolean, name = pinName(path)) =>
      update((list) => (list.some((p) => same(p.path, path)) ? list : [...list, { path, name, is_dir }])),

    unpin: (path: string) => update((list) => list.filter((p) => !same(p.path, path))),

    toggle(path: string, is_dir: boolean) {
      if (this.isPinned(path)) this.unpin(path);
      else this.pin(path, is_dir);
    },

    /** Move a pin up or down the list. */
    move: (path: string, by: number) =>
      update((list) => {
        const from = list.findIndex((p) => same(p.path, path));
        const to = from + by;
        if (from < 0 || to < 0 || to >= list.length) return list;
        const next = [...list];
        const [item] = next.splice(from, 1);
        next.splice(to, 0, item);
        return next;
      }),

    /** A pinned item, or a folder above it, was renamed: follow it. */
    renamed: (oldPath: string, newName: string) =>
      update((list) => {
        const old = normalizePath(oldPath);
        const parent = oldPath.replace(/[\\/][^\\/]*[\\/]?$/, '');
        const newPath = joinPath(parent, newName);
        return list.map((p) => {
          const key = normalizePath(p.path);
          if (key === old) return { ...p, path: newPath, name: newName };
          if (key.startsWith(old + '\\')) return { ...p, path: newPath + p.path.slice(oldPath.replace(/[\\/]$/, '').length) };
          return p;
        });
      }),

    /** A pinned item, or a folder above it, was deleted: drop those pins. */
    deleted: (path: string) =>
      update((list) => {
        const gone = normalizePath(path);
        return list.filter((p) => {
          const key = normalizePath(p.path);
          return key !== gone && !key.startsWith(gone + '\\');
        });
      }),
  };
}

export const pinnedItems = createPinnedStore();
