import { writable } from 'svelte/store';

export interface App {
  name: string;
  path: string;
}

export interface OpenWithItem {
  path: string;
  name: string;
  is_dir: boolean;
}

interface OpenWithApps {
  /** Apps that were added by hand. */
  added: App[];
  /** What a folder was last opened in, which gets its own place in the menus. */
  last: App | null;
}

const STORAGE_KEY = 'open-with-apps';
const isApp = (app: unknown): app is App =>
  !!app && typeof (app as App).name === 'string' && typeof (app as App).path === 'string';

function load(): OpenWithApps {
  try {
    const saved = JSON.parse(localStorage.getItem(STORAGE_KEY) ?? '{}');
    return { added: Array.isArray(saved.added) ? saved.added.filter(isApp) : [], last: isApp(saved.last) ? saved.last : null };
  } catch {
    return { added: [], last: null };
  }
}

function createStore() {
  const { subscribe, update } = writable<OpenWithApps>(load());

  function change(how: (apps: OpenWithApps) => OpenWithApps) {
    update((apps) => {
      const next = how(apps);
      localStorage.setItem(STORAGE_KEY, JSON.stringify(next));
      return next;
    });
  }

  const others = (list: App[], path: string) => list.filter((app) => app.path.toLowerCase() !== path.toLowerCase());

  return {
    subscribe,
    add: (app: App) => change((apps) => ({ ...apps, added: [...others(apps.added, app.path), app] })),
    remove: (app: App) =>
      change((apps) => ({ added: others(apps.added, app.path), last: apps.last?.path === app.path ? null : apps.last })),
    setLast: ({ name, path }: App) => change((apps) => ({ ...apps, last: { name, path } })),
  };
}

export const openWithApps = createStore();

/** What the Open With window is asking about. Setting it opens the window. */
export const openWithItem = writable<OpenWithItem | null>(null);
