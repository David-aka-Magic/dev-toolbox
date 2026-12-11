import { invoke, convertFileSrc } from '@tauri-apps/api/core';
import { get } from 'svelte/store';
import { settings } from '$lib/stores/settingsStore';
import { needsFfmpeg } from '$lib/stores/ffmpegStore';

/**
 * Shared plumbing for video previews in the file grid.
 *
 * - Preview clips are made by the Rust side (`generate_video_preview`), which caches
 *   them on disk, so each video is only ever encoded once.
 * - This module keeps a small in-memory cache of the resulting URLs, merges duplicate
 *   requests, and limits how many requests are in flight. A queued request whose tile
 *   has scrolled away (or stopped being hovered) is skipped instead of encoded.
 * - It also caps how many previews play at the same time.
 */

export interface PreviewOptions {
  path: string;
  maxDuration: number;
  resolution: number;
  fps: number;
  useHardwareAccel: boolean;
}

/** Requests in flight at once. The backend itself encodes at most 2 at a time; a
 *  little headroom here lets already-cached clips come back while an encode runs. */
const MAX_IN_FLIGHT = 3;

/** Previews allowed to play at once (a setting). Each playing <video> holds a decoder. */
let maxPlaying = get(settings).fileVideoMaxPlaying ?? 30;
settings.subscribe((s) => {
  const next = s.fileVideoMaxPlaying ?? 30;
  if (next === maxPlaying) return;
  maxPlaying = next;
  // Raising the cap starts tiles that were waiting. Lowering it applies as
  // tiles stop, so nothing on screen freezes mid-play.
  grantWaiting();
});

const urlCache = new Map<string, string>();
const failed = new Set<string>();

interface Waiter {
  isWanted: () => boolean;
  resolve: (url: string | null) => void;
}

interface Job {
  key: string;
  opts: PreviewOptions;
  waiters: Waiter[];
}

const queue: Job[] = [];
const queued = new Map<string, Job>();
let inFlight = 0;

export function previewKey(o: PreviewOptions): string {
  return `${o.path}|${o.maxDuration}|${o.resolution}|${o.fps}|${o.useHardwareAccel}`;
}

/**
 * Get a playable URL for a video's preview clip.
 * `isWanted` is checked right before the work starts; if no caller still wants
 * the clip, the request is dropped and resolves to null.
 */
export function requestPreview(opts: PreviewOptions, isWanted: () => boolean): Promise<string | null> {
  const key = previewKey(opts);
  const cached = urlCache.get(key);
  if (cached) return Promise.resolve(cached);
  if (failed.has(key)) return Promise.resolve(null);

  return new Promise((resolve) => {
    const waiter = { isWanted, resolve };
    const existing = queued.get(key);
    if (existing) {
      existing.waiters.push(waiter);
      return;
    }
    const job: Job = { key, opts, waiters: [waiter] };
    queued.set(key, job);
    queue.push(job);
    pump();
  });
}

/** Forget a URL that turned out not to play (for example, the cache was cleared). */
export function forgetPreview(opts: PreviewOptions) {
  urlCache.delete(previewKey(opts));
}

function pump() {
  while (inFlight < MAX_IN_FLIGHT && queue.length > 0) {
    const job = queue.shift()!;

    // Drop callers that no longer care; skip the job entirely if none are left.
    const live = job.waiters.filter((w) => w.isWanted());
    for (const w of job.waiters) if (!live.includes(w)) w.resolve(null);
    if (live.length === 0) {
      queued.delete(job.key);
      continue;
    }
    job.waiters = live;

    inFlight++;
    run(job).finally(() => {
      inFlight--;
      pump();
    });
  }
}

async function run(job: Job) {
  let url: string | null = null;
  try {
    const filePath = await invoke<string>('generate_video_preview', {
      path: job.opts.path,
      maxDuration: job.opts.maxDuration,
      resolution: job.opts.resolution,
      fps: job.opts.fps,
      useHardwareAccel: job.opts.useHardwareAccel,
    });
    url = convertFileSrc(filePath);
    urlCache.set(job.key, url);
  } catch (err) {
    // Don't keep retrying a file ffmpeg can't read; a restart clears this. Without ffmpeg
    // it's not the file's fault, and it can be installed at any time.
    if (!needsFfmpeg(err)) failed.add(job.key);
    console.warn('Video preview failed:', job.opts.path, err);
  }
  queued.delete(job.key);
  // Waiters that joined while this ran are included.
  for (const w of job.waiters) w.resolve(url);
}

// ---------------------------------------------------------------------------
// Playback slots

interface SlotRequest {
  grant: () => void;
  granted: boolean;
  priority: boolean;
}

const holders = new Set<SlotRequest>();
const waiting: SlotRequest[] = [];

/**
 * Ask for permission to play. `onGrant` runs once a slot is free (possibly right away).
 * `priority` (used for hover) skips the cap. Returns a function that releases the
 * slot, or cancels the wait; call it when the tile stops playing.
 */
export function acquirePlaybackSlot(onGrant: () => void, priority = false): () => void {
  const req: SlotRequest = { grant: onGrant, granted: false, priority };
  if (priority || countCapped() < maxPlaying) {
    give(req);
  } else {
    waiting.push(req);
  }

  let released = false;
  return () => {
    if (released) return;
    released = true;
    if (req.granted) {
      holders.delete(req);
      grantWaiting();
    } else {
      const i = waiting.indexOf(req);
      if (i >= 0) waiting.splice(i, 1);
    }
  };
}

function countCapped() {
  let n = 0;
  for (const h of holders) if (!h.priority) n++;
  return n;
}

function give(req: SlotRequest) {
  req.granted = true;
  holders.add(req);
  req.grant();
}

function grantWaiting() {
  while (waiting.length > 0 && countCapped() < maxPlaying) {
    give(waiting.shift()!);
  }
}

// ---------------------------------------------------------------------------
// Visibility: one IntersectionObserver for every tile.

type VisibilityCallback = (visible: boolean) => void;
const callbacks = new WeakMap<Element, VisibilityCallback>();
let observer: IntersectionObserver | null = null;

function getObserver() {
  if (!observer) {
    observer = new IntersectionObserver(
      (entries) => {
        for (const e of entries) callbacks.get(e.target)?.(e.isIntersecting);
      },
      // Start slightly before a tile scrolls in so it's ready when it appears.
      { rootMargin: '100px 0px' }
    );
  }
  return observer;
}

export function observeVisibility(el: Element, cb: VisibilityCallback): () => void {
  callbacks.set(el, cb);
  getObserver().observe(el);
  return () => {
    callbacks.delete(el);
    observer?.unobserve(el);
  };
}
