import { writable, get } from 'svelte/store';
import { invoke } from '@tauri-apps/api/core';
import { settings } from './settingsStore';
import { currentView } from './viewStore';

/**
 * Git dots for the File Manager.
 *
 * Components that show a folder's contents call `watchFolder(path)` while they're
 * on screen. For each watched folder we ask Rust (`git_decorations`) which of its
 * children changed; Rust caches each repository's `git status` for a couple of
 * seconds, so several folders of one repo share a single git run.
 */

export type GitDecoration = 'new' | 'modified' | 'deleted' | 'conflict';

/** folder key → (lowercased child name → state) */
export const gitDecorations = writable<Map<string, Record<string, GitDecoration>>>(new Map());

const REFRESH_MS = 5000;

const watchers = new Map<string, { path: string; count: number }>();
const inFlight = new Set<string>();

export function folderKey(path: string): string {
  return path.replace(/[\\/]+$/, '').replace(/\//g, '\\').toLowerCase();
}

/** Parent folder key of a file or folder path. */
export function parentKey(path: string): string {
  const trimmed = path.replace(/[\\/]+$/, '');
  const i = Math.max(trimmed.lastIndexOf('\\'), trimmed.lastIndexOf('/'));
  return folderKey(i >= 0 ? trimmed.slice(0, i) : trimmed);
}

/** Look up the dot for an item, given its full path and name. */
export function decorationFor(
  map: Map<string, Record<string, GitDecoration>>,
  path: string,
  name: string
): GitDecoration | undefined {
  return map.get(parentKey(path))?.[name.toLowerCase()];
}

export const DECORATION_LABELS: Record<GitDecoration, string> = {
  new: 'Git: new',
  modified: 'Git: modified',
  deleted: 'Git: something inside was deleted',
  conflict: 'Git: merge conflict',
};

/** Start showing dots for the children of `path`. Returns a function to stop. */
export function watchFolder(path: string): () => void {
  const key = folderKey(path);
  const w = watchers.get(key);
  if (w) w.count++;
  else watchers.set(key, { path, count: 1 });
  refreshFolder(key);

  let done = false;
  return () => {
    if (done) return;
    done = true;
    const cur = watchers.get(key);
    if (!cur) return;
    cur.count--;
    if (cur.count <= 0) watchers.delete(key);
    // Keep the last result: going back to a folder shows its dots at once.
  };
}

/**
 * Mark files or folders as seen: their dots go away until something in them
 * changes again. A folder covers everything inside it.
 */
export async function markSeen(paths: string[]) {
  if (paths.length === 0) return;
  try {
    await invoke('git_mark_seen', { paths });
  } catch (e) {
    console.warn('Could not mark as seen:', e);
  }
  refreshGitDecorations();
}

/**
 * Re-check every watched folder. `fresh` skips Rust's short status cache: use it
 * right after the app itself changed files, so the dots update at once.
 */
export function refreshGitDecorations(fresh = false) {
  for (const key of watchers.keys()) refreshFolder(key, fresh);
}

/** Whether the tool on screen shows dots: the terminal does in the folders beside it. */
function dotsOnScreen() {
  return ['files', 'terminal'].includes(get(currentView));
}

function enabled() {
  return get(settings).fileShowGitStatus !== false;
}

async function refreshFolder(key: string, fresh = false) {
  if (!enabled() || inFlight.has(key)) return;
  const w = watchers.get(key);
  if (!w) return;
  inFlight.add(key);
  try {
    const result = await invoke<Record<string, GitDecoration>>('git_decorations', { path: w.path, fresh });
    gitDecorations.update((m) => {
      if (sameRecord(m.get(key), result)) return m; // avoid re-rendering every list
      const next = new Map(m);
      next.set(key, result);
      return next;
    });
  } catch {
    // Not a readable folder, git missing, etc.: just no dots.
  } finally {
    inFlight.delete(key);
  }
}

function sameRecord(a: Record<string, string> | undefined, b: Record<string, string>) {
  if (!a) return false;
  const ak = Object.keys(a);
  if (ak.length !== Object.keys(b).length) return false;
  return ak.every((k) => a[k] === b[k]);
}

if (typeof window !== 'undefined') {
  window.addEventListener('focus', () => {
    if (dotsOnScreen()) refreshGitDecorations();
  });
  // Catches up on whatever changed while another tool was open.
  currentView.subscribe(() => {
    if (dotsOnScreen()) refreshGitDecorations();
  });
  window.setInterval(() => {
    if (!document.hidden && document.hasFocus() && dotsOnScreen()) refreshGitDecorations();
  }, REFRESH_MS);

  // Turning the setting off clears the dots; turning it on fetches them again.
  let wasEnabled = enabled();
  settings.subscribe((s) => {
    const now = s.fileShowGitStatus !== false;
    if (now === wasEnabled) return;
    wasEnabled = now;
    if (now) refreshGitDecorations();
    else gitDecorations.set(new Map());
  });
}
