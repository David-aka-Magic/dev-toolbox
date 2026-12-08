import { writable } from 'svelte/store';

export interface RecentFile {
  path: string;
  name: string;
  lastOpened: number;
}

const MAX_RECENT_FILES = 20;

function createRecentFilesStore(storageKey: string) {
  let initial: RecentFile[] = [];
  try {
    const stored = typeof localStorage !== 'undefined' ? localStorage.getItem(storageKey) : null;
    const parsed = stored ? JSON.parse(stored) : [];
    // Ignore entries saved in an older format (e.g. without lastOpened).
    initial = Array.isArray(parsed)
      ? parsed.filter(f => f && typeof f.path === 'string' && typeof f.lastOpened === 'number')
      : [];
  } catch {
    initial = [];
  }
  const { subscribe, update, set } = writable<RecentFile[]>(initial);

  subscribe(val => {
    if (typeof localStorage !== 'undefined') {
      localStorage.setItem(storageKey, JSON.stringify(val));
    }
  });

  return {
    subscribe,
    
    addFile: (path: string, name: string) => {
      update(files => {
        const existing = files.filter(f => f.path !== path);
        const newFile: RecentFile = {
          path,
          name,
          lastOpened: Date.now()
        };
        
        const updated = [newFile, ...existing].slice(0, MAX_RECENT_FILES);
        return updated;
      });
    },
    
    removeFile: (path: string) => {
      update(files => files.filter(f => f.path !== path));
    },
    
    clear: () => {
      set([]);
    }
  };
}

/** Files opened in the text editor (shown in the editor's side bar). */
export const recentFiles = createRecentFilesStore('recent-files');

/** Files opened from the file manager (shown in the Explorer side bar). */
export const explorerRecentFiles = createRecentFilesStore('explorer-recent-files');