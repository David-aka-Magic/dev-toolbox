import { writable } from 'svelte/store';
import { isInsidePath, isSamePath, joinPath, parentPath } from '../../components/filesystem/hooks/fileUtils';

/** A command in the list beside the terminal. */
export interface SavedCommand {
  id: string;
  /** What to call it. Without one, the command itself is shown. */
  name: string;
  command: string;
  /** Whether clicking it also presses Enter. */
  run: boolean;
  /** The folder it's for, if it's for only one. */
  folder?: string;
}

const STORAGE_KEY = 'terminal-saved-commands';

const isCommand = (c: unknown): c is SavedCommand => {
  const { id, name, command, run, folder } = (c ?? {}) as SavedCommand;
  return (
    typeof id === 'string' &&
    typeof name === 'string' &&
    typeof command === 'string' &&
    typeof run === 'boolean' &&
    (folder === undefined || typeof folder === 'string')
  );
};

function load(): SavedCommand[] {
  try {
    const saved = JSON.parse(localStorage.getItem(STORAGE_KEY) ?? '[]');
    return Array.isArray(saved) ? saved.filter(isCommand) : [];
  } catch {
    return [];
  }
}

function createStore() {
  const { subscribe, update } = writable<SavedCommand[]>(load());

  function change(how: (list: SavedCommand[]) => SavedCommand[]) {
    update((list) => {
      const next = how(list);
      localStorage.setItem(STORAGE_KEY, JSON.stringify(next));
      return next;
    });
  }

  return {
    subscribe,
    /** Adds it, or changes the one that's already there. */
    save: (command: SavedCommand) =>
      change((list) =>
        list.some((c) => c.id === command.id) ? list.map((c) => (c.id === command.id ? command : c)) : [...list, command],
      ),
    remove: (id: string) => change((list) => list.filter((c) => c.id !== id)),
    /** Has two trade places. Those in between can be for other folders, so they stay where they are. */
    swap: (a: string, b: string) =>
      change((list) => {
        const [first, second] = [a, b].map((id) => list.find((c) => c.id === id));
        if (!first || !second) return list;
        return list.map((c) => (c === first ? second : c === second ? first : c));
      }),
    /** A folder was renamed: the commands for it, or for a folder in it, follow. */
    renamed: (oldPath: string, newName: string) =>
      change((list) =>
        list.map((c) => {
          if (!c.folder || !(isSamePath(c.folder, oldPath) || isInsidePath(c.folder, oldPath))) return c;
          const rest = c.folder.slice(oldPath.replace(/[\\/]+$/, '').length);
          return { ...c, folder: joinPath(parentPath(oldPath), newName) + rest };
        }),
      ),
  };
}

export const savedCommands = createStore();
