import { writable, get } from 'svelte/store';
import { invoke } from '@tauri-apps/api/core';
import { settings } from '$lib/stores/settingsStore';
import { getCurrentWebviewWindow } from '@tauri-apps/api/webviewWindow';

/**
 * File Manager search, shared by the search box (in the title bar) and the
 * File Manager.
 *
 * - Typing sets `query`: the current folder is filtered right away.
 * - Enter starts a deep search of every subfolder (in Rust, src-tauri/src/search.rs);
 *   its results replace the folder view until the search is cleared.
 */

export interface SearchHit {
  name: string;
  path: string;
  is_dir: boolean;
  size: number | null;
  modified: number | null;
  /** Containing folder, relative to where the search started ('' = right there). */
  folder: string;
  depth: number;
  /** Lower is a better match. */
  score: number;
}

export interface DeepSearch {
  id: number | null;
  root: string;
  query: string;
  hits: SearchHit[];
  scanned: number;
  running: boolean;
  truncated: boolean;
  error: string | null;
}

interface Batch {
  id: number;
  hits: SearchHit[];
  scanned: number;
  done: boolean;
  truncated: boolean;
  cancelled: boolean;
}

export const searchQuery = writable('');
export const deepSearch = writable<DeepSearch | null>(null);
/** Bumped to ask the search box to take focus (Ctrl+F). */
export const searchFocusRequest = writable(0);

// Results arrive in batches; queue them and apply once per frame.
let unlisten: (() => void) | null = null;
let queued: SearchHit[] = [];
let frame = 0;
/** Batches that arrived before `file_search_start` returned our id. */
let early: Batch[] = [];

function byRank(a: SearchHit, b: SearchHit) {
  return a.score - b.score || a.depth - b.depth || a.name.localeCompare(b.name);
}

async function ensureListening() {
  if (unlisten) return;
  unlisten = await getCurrentWebviewWindow().listen<Batch>('file-search://batch', (e) => {
    const cur = get(deepSearch);
    if (cur && cur.id === null) early.push(e.payload);
    else apply(e.payload);
  });
}

/** The newest batch seen for the current search (its progress numbers win). */
let latest: Batch | null = null;

function apply(b: Batch) {
  const cur = get(deepSearch);
  if (!cur || cur.id !== b.id) return; // from an older search
  queued.push(...b.hits);
  latest = b;
  if (b.done) {
    if (frame) cancelAnimationFrame(frame);
    flush();
  } else if (!frame) {
    frame = requestAnimationFrame(flush);
  }
}

function flush() {
  frame = 0;
  const s = get(deepSearch);
  const b = latest;
  if (!s || !b || s.id !== b.id) return;
  const hits = queued.length ? [...s.hits, ...queued].sort(byRank) : s.hits;
  queued = [];
  deepSearch.set({
    ...s,
    hits,
    scanned: Math.max(s.scanned, b.scanned),
    running: s.running && !b.done,
    truncated: s.truncated || b.truncated,
  });
}

/** Search every folder below `root` for the current query. */
export async function startDeepSearch(root: string) {
  const query = get(searchQuery).trim();
  if (!query || !root) return;
  queued = [];
  early = [];
  latest = null;
  deepSearch.set({ id: null, root, query, hits: [], scanned: 0, running: true, truncated: false, error: null });
  try {
    await ensureListening();
    const id = await invoke<number>('file_search_start', { root, query, showHidden: get(settings).fileShowHidden });
    const cur = get(deepSearch);
    if (cur && cur.root === root && cur.query === query && cur.id === null) {
      deepSearch.set({ ...cur, id });
      const held = early;
      early = [];
      held.forEach(apply);
    }
  } catch (e) {
    const cur = get(deepSearch);
    if (cur) deepSearch.set({ ...cur, running: false, error: String(e) });
  }
}

export function stopDeepSearch() {
  invoke('file_search_cancel').catch(() => {});
  const cur = get(deepSearch);
  if (cur?.running) deepSearch.set({ ...cur, running: false });
}

/** Leave search entirely: back to the plain folder view. */
export function clearSearch() {
  if (get(deepSearch)?.running) invoke('file_search_cancel').catch(() => {});
  deepSearch.set(null);
  searchQuery.set('');
}

/** Typing a new query ends a finished/running deep search (Enter starts a new one). */
export function setQuery(q: string) {
  searchQuery.set(q);
  const cur = get(deepSearch);
  if (cur && cur.query !== q.trim()) {
    if (cur.running) invoke('file_search_cancel').catch(() => {});
    deepSearch.set(null);
  }
}
