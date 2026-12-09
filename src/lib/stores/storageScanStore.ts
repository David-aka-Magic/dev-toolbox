// Storage scans, one for each drive, kept here rather than in the view so that a scan
// carries on when its drive's breakdown is folded away, and several drives can be
// scanned at once. The scanning itself is in src-tauri/src/storage.rs.
import { get, writable } from 'svelte/store';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';

/** Matches StorageReport in src-tauri/src/storage.rs */
export interface StorageReport {
  root: string;
  total: number;
  used: number;
  system: number;
  files: number;
  unreadable: number;
  /** How far what was counted goes past the used space. Missing from reports saved before it was added. */
  overcounted?: number;
  seconds: number;
  categories: {
    id: string;
    bytes: number;
    files: number;
    top: { path: string; bytes: number }[];
    /** The biggest single files. Missing from reports saved before it was added. */
    top_files?: { path: string; bytes: number }[];
  }[];
  scannedAt: number;
}

export interface DriveScan {
  report: StorageReport | null;
  /** The scan running now, if there is one. */
  scanId: string | null;
  progress: { files: number; bytes: number };
  error: string;
}

const savedKey = (drive: string) => `storage-report:${drive.toLowerCase()}`;

export const driveScans = writable<Record<string, DriveScan>>({});

function readSaved(mount: string): StorageReport | null {
  try {
    return JSON.parse(localStorage.getItem(savedKey(mount)) ?? 'null');
  } catch {
    return null;
  }
}

function change(mount: string, patch: Partial<DriveScan>) {
  driveScans.update((all) => {
    const current = all[mount] ?? { report: readSaved(mount), scanId: null, progress: { files: 0, bytes: 0 }, error: '' };
    return { ...all, [mount]: { ...current, ...patch } };
  });
}

/** Makes sure a drive has an entry, holding its last scan if there was one. */
export function ensureDrive(mount: string) {
  if (!get(driveScans)[mount]) change(mount, {});
}

let listening: Promise<unknown> | null = null;

function listenForProgress() {
  listening ??= listen<{ scan_id: string; files: number; bytes: number }>('storage://progress', (e) => {
    const { scan_id, files, bytes } = e.payload;
    const mount = Object.keys(get(driveScans)).find((key) => get(driveScans)[key].scanId === scan_id);
    if (mount) change(mount, { progress: { files, bytes } });
  });
  return listening;
}

export async function scanDrive(mount: string) {
  if (get(driveScans)[mount]?.scanId) return;
  const id = crypto.randomUUID();
  change(mount, { scanId: id, progress: { files: 0, bytes: 0 }, error: '' });
  await listenForProgress();
  try {
    const result = await invoke<Omit<StorageReport, 'scannedAt'> | null>('storage_scan', { root: mount, scanId: id });
    if (get(driveScans)[mount]?.scanId !== id) return;
    if (result) {
      const report = { ...result, scannedAt: Date.now() };
      localStorage.setItem(savedKey(mount), JSON.stringify(report));
      change(mount, { report, scanId: null });
    } else {
      change(mount, { scanId: null });
    }
  } catch (e) {
    if (get(driveScans)[mount]?.scanId === id) change(mount, { scanId: null, error: String(e) });
  }
}

export function cancelDriveScan(mount: string) {
  const scanId = get(driveScans)[mount]?.scanId;
  if (!scanId) return;
  invoke('storage_cancel', { scanId }).catch(() => {});
  change(mount, { scanId: null });
}
