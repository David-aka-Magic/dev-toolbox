import { writable } from 'svelte/store';

/**
 * Which folder the Git panel looks at.
 * - follow: true  → whatever folder the File Manager's active tab is in
 * - follow: false → `path`, a folder the user picked
 */
export interface GitPanelTarget {
  follow: boolean;
  path: string;
}

const KEY = 'git-panel-target';

function load(): GitPanelTarget {
  try {
    const raw = localStorage.getItem(KEY);
    if (raw) {
      const v = JSON.parse(raw);
      if (typeof v?.follow === 'boolean' && typeof v?.path === 'string') return v;
    }
  } catch {
    // fall through to the default
  }
  return { follow: true, path: '' };
}

export const gitTarget = writable<GitPanelTarget>(load());

gitTarget.subscribe((v) => {
  if (typeof window !== 'undefined') localStorage.setItem(KEY, JSON.stringify(v));
});
