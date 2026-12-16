// A list a tool saves, like saved commands or snippets, kept in the app's own database
// (toolkit.db) instead of the web page's storage. See docs/team-server-plan.md.
//
// It's a Svelte store like any other. It starts with `initial` and fills in once the
// database answers, which takes a few milliseconds; changes made before then aren't lost.
// Only what changed is written, in the order it changed. When syncing with a team
// server brings in changes to the list, it reads it again (see team_sync.rs).
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { writable, type Writable } from 'svelte/store';

type HasId = { id: string };

export interface SavedListOptions<T> {
  /** Where the list was kept in the web page's storage before, to move it in once. */
  legacy?: { key: string; read: (saved: unknown) => T[] };
  /** What to show before the database answers. */
  initial?: T[];
  /**
   * For a list that's always in the same order by something in it, like newest first.
   * Its order isn't saved, so a thing moving up the list isn't a change to the others.
   */
  sort?: (a: T, b: T) => number;
}

export interface SavedList<T> extends Writable<T[]> {
  /** Done once the list has come from the database. */
  ready: Promise<void>;
  /** Done once the changes made so far are in the database. */
  written: () => Promise<void>;
}

function readLegacy<T>(legacy: SavedListOptions<T>['legacy']): T[] | null {
  if (!legacy || typeof localStorage === 'undefined') return null;
  const raw = localStorage.getItem(legacy.key);
  if (raw === null) return null;
  try {
    return legacy.read(JSON.parse(raw));
  } catch {
    return null;
  }
}

/** How a thing was last saved: its place and its JSON, to tell whether it changed. */
const fingerprint = (item: unknown, position: number) => `${position}|${JSON.stringify(item)}`;

export function savedList<T extends HasId>(kind: string, options: SavedListOptions<T> = {}): SavedList<T> {
  const store = writable<T[]>(options.initial ?? []);

  // What's in the database, by id. Null until it has answered.
  let saved: Map<string, string> | null = null;
  // Changes made before the database answered, to make again on what it gave.
  let early: ((list: T[]) => T[])[] = [];
  // The database couldn't be used, as in a plain browser while working on the app. The
  // list then lives only as long as the page; the old storage is left alone, as a list
  // can share its place there with other things.
  let fallback = false;
  let writing = Promise.resolve();

  function persist(list: T[]) {
    if (fallback || !saved) return;
    const before = saved;
    const after = new Map<string, string>();
    const put: { id: string; position: number; data: T }[] = [];
    list.forEach((item, index) => {
      const position = options.sort ? 0 : index;
      const print = fingerprint(item, position);
      after.set(item.id, print);
      if (before.get(item.id) !== print) put.push({ id: item.id, position, data: item });
    });
    const remove = [...before.keys()].filter((id) => !after.has(id));
    saved = after;
    if (!put.length && !remove.length) return;
    writing = writing
      .then(() => invoke<void>('data_write', { kind, put, remove }))
      .catch((e) => console.error(`Could not save ${kind}:`, e));
  }

  function change(how: (list: T[]) => T[]) {
    if (!saved && !fallback) early.push(how);
    store.update((list) => {
      const next = how(list);
      persist(next);
      return next;
    });
  }

  async function load() {
    const legacy = readLegacy(options.legacy);
    try {
      if (legacy?.length) {
        await invoke('data_import_once', { kind, items: legacy.map((data) => ({ id: data.id, data })) });
      }
      const items = await invoke<{ id: string; data: T }[]>('data_list', { kind });
      const list = items.map((i) => i.data).filter((d): d is T => !!d && typeof d === 'object');
      if (options.sort) list.sort(options.sort);
      saved = new Map(list.map((item, index) => [item.id, fingerprint(item, options.sort ? 0 : index)]));
      let next = list;
      if (early.length) {
        next = early.reduce((acc, how) => how(acc), list);
        early = [];
        persist(next);
      }
      store.set(next);
    } catch (e) {
      console.error(`Could not load ${kind} from the database:`, e);
      fallback = true;
      let next = legacy ?? options.initial ?? [];
      if (early.length) next = early.reduce((acc, how) => how(acc), next);
      early = [];
      store.set(next);
    }
  }

  const ready = load();

  /** Reads the list again after a sync changed it, once what's being saved here is saved. */
  async function reload() {
    if (fallback || !saved) return;
    await writing;
    try {
      const items = await invoke<{ id: string; data: T }[]>('data_list', { kind });
      const list = items.map((i) => i.data).filter((d): d is T => !!d && typeof d === 'object');
      if (options.sort) list.sort(options.sort);
      saved = new Map(list.map((item, index) => [item.id, fingerprint(item, options.sort ? 0 : index)]));
      store.set(list);
    } catch (e) {
      console.error(`Could not read ${kind} again after a sync:`, e);
    }
  }

  ready
    .then(() => (fallback ? undefined : listen<string[]>('saved-data-changed', ({ payload }) => payload.includes(kind) && void reload())))
    .catch(() => {
      // Not in the app, as in a plain browser: nothing syncs there.
    });

  return {
    subscribe: store.subscribe,
    set: (value: T[]) => change(() => value),
    update: change,
    ready,
    written: async () => {
      await ready;
      await writing;
    },
  };
}
