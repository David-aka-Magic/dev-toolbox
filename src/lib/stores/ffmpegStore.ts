// Whether FFmpeg is installed, and installing it from inside the app. The finding and
// downloading is in src-tauri/src/ffmpeg.rs, which tells every window how it's going.
import { get, writable } from 'svelte/store';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';

/** Matches FfmpegState in src-tauri/src/ffmpeg.rs */
export type FfmpegState =
  | { stage: 'missing'; error: string | null }
  | { stage: 'downloading'; received: number; total: number | null }
  | { stage: 'unpacking' }
  | { stage: 'installed'; path: string };

/** Null until it's been looked for. */
export const ffmpeg = writable<FfmpegState | null>(null);

const onInstalled = new Set<() => void>();

/** Runs `retry` when FFmpeg arrives while the app is open. Returns a function that stops that. */
export function whenFfmpegArrives(retry: () => void): () => void {
  onInstalled.add(retry);
  watchFfmpeg();
  return () => onInstalled.delete(retry);
}

/** Whether something failed only because FFmpeg isn't installed. */
export const needsFfmpeg = (error: unknown) => String(error).includes('FFmpeg not found');

function change(next: FfmpegState) {
  const before = get(ffmpeg);
  ffmpeg.set(next);
  if (before && before.stage !== 'installed' && next.stage === 'installed') {
    for (const retry of [...onInstalled]) retry();
  }
}

let events = 0;
let watching: Promise<void> | null = null;

/** Looks for FFmpeg, and from then on follows an install, whichever window started it. */
export function watchFfmpeg(): Promise<void> {
  watching ??= (async () => {
    await listen<FfmpegState>('ffmpeg-state', (e) => {
      events++;
      change(e.payload);
    });
    await checkFfmpeg();
  })().catch((e) => {
    watching = null;
    console.error('Could not check for FFmpeg:', e);
  });
  return watching;
}

/** Looks again, for someone who has installed it themselves. */
export async function checkFfmpeg(): Promise<void> {
  const before = events;
  const found = await invoke<FfmpegState>('ffmpeg_status');
  // News that came while looking is newer than what was found.
  if (before === events) change(found);
}

export async function installFfmpeg(): Promise<void> {
  try {
    await watchFfmpeg();
    await invoke('ffmpeg_install');
  } catch (e) {
    change({ stage: 'missing', error: String(e) });
  }
}

export function cancelFfmpegInstall() {
  invoke('ffmpeg_cancel_install').catch((e) => console.error('Could not cancel installing FFmpeg:', e));
}
