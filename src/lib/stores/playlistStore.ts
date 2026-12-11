import { get, writable } from 'svelte/store';
import { isInsidePath, isSamePath, joinPath, parentPath } from '../../components/filesystem/hooks/fileUtils';

/** A song, as the player and playlists know it. */
export interface Song {
  path: string;
  name: string;
}

export interface Playlist {
  id: string;
  name: string;
  songs: Song[];
}

const STORAGE_KEY = 'playlists';

function load(): Playlist[] {
  try {
    const stored = typeof localStorage !== 'undefined' ? localStorage.getItem(STORAGE_KEY) : null;
    const parsed = stored ? JSON.parse(stored) : [];
    return Array.isArray(parsed) ? parsed.filter((p) => p && typeof p.id === 'string' && Array.isArray(p.songs)) : [];
  } catch {
    return [];
  }
}

function createPlaylistStore() {
  const store = writable<Playlist[]>(load());

  // Saved when changed here, and followed when another window changes them.
  function change(how: (list: Playlist[]) => Playlist[]) {
    store.update((list) => {
      const next = how(list);
      if (next !== list) localStorage.setItem(STORAGE_KEY, JSON.stringify(next));
      return next;
    });
  }

  if (typeof window !== 'undefined') {
    window.addEventListener('storage', (e) => {
      if (e.key === STORAGE_KEY || e.key === null) store.set(load());
    });
  }

  const changeSongs = (id: string, how: (songs: Song[]) => Song[]) =>
    change((list) => list.map((p) => (p.id === id ? { ...p, songs: how(p.songs) } : p)));

  return {
    subscribe: store.subscribe,

    /** Makes an empty playlist and returns its id. A name that's taken gets a number. */
    create(name: string): string {
      const id = crypto.randomUUID();
      const wanted = name.trim() || 'New playlist';
      const taken = new Set(get(store).map((p) => p.name.toLowerCase()));
      let free = wanted;
      for (let n = 2; taken.has(free.toLowerCase()); n++) free = `${wanted} ${n}`;
      change((list) => [...list, { id, name: free, songs: [] }]);
      return id;
    },

    rename(id: string, name: string) {
      if (name.trim()) change((list) => list.map((p) => (p.id === id ? { ...p, name: name.trim() } : p)));
    },

    remove: (id: string) => change((list) => list.filter((p) => p.id !== id)),

    /** Adds the songs that aren't in it yet. */
    add: (id: string, songs: Song[]) =>
      changeSongs(id, (has) => {
        const known = new Set(has.map((s) => s.path.toLowerCase()));
        return [...has, ...songs.filter((s) => !known.has(s.path.toLowerCase())).map(({ path, name }) => ({ path, name }))];
      }),

    removeSong: (id: string, path: string) => changeSongs(id, (songs) => songs.filter((s) => !isSamePath(s.path, path))),

    /** Moves a song to another place in the list. */
    move: (id: string, from: number, to: number) =>
      changeSongs(id, (songs) => {
        if (!songs[from] || !songs[to] || from === to) return songs;
        const next = [...songs];
        next.splice(to, 0, ...next.splice(from, 1));
        return next;
      }),

    /** A file or folder was renamed in the file explorer: follow it. */
    renamed(oldPath: string, newName: string) {
      const newPath = joinPath(parentPath(oldPath), newName);
      const affected = (s: Song) => isSamePath(s.path, oldPath) || isInsidePath(s.path, oldPath);
      const follow = (s: Song): Song => {
        if (isSamePath(s.path, oldPath)) return { path: newPath, name: newName };
        if (isInsidePath(s.path, oldPath)) return { ...s, path: newPath + s.path.slice(oldPath.length) };
        return s;
      };
      change((list) =>
        list.some((p) => p.songs.some(affected)) ? list.map((p) => ({ ...p, songs: p.songs.map(follow) })) : list
      );
    },

    /** A file or folder was deleted in the file explorer. */
    deleted(path: string) {
      const gone = (s: Song) => isSamePath(s.path, path) || isInsidePath(s.path, path);
      change((list) =>
        list.some((p) => p.songs.some(gone)) ? list.map((p) => ({ ...p, songs: p.songs.filter((s) => !gone(s)) })) : list
      );
    },
  };
}

export const playlists = createPlaylistStore();
