// Backups of what the app saves: made automatically, each item on its own schedule, or by
// hand, and put back by choosing which items. The zipping, the "is it due, has it
// changed?" and the clearing away are in src-tauri/src/data_backup.rs; this adds what the
// page keeps in its own storage (the settings item) and finds the Vault's folder.
import { invoke } from '@tauri-apps/api/core';
import { open, save } from '@tauri-apps/plugin-dialog';
import { get, writable } from 'svelte/store';
import { settings } from '$lib/stores/settingsStore';
import { showMessage } from '$lib/utils/confirmDialog';

/** What a backup can hold, in the order they're shown. Ids match ITEMS in data_backup.rs. */
export const BACKUP_ITEMS: { id: string; label: string; detail?: string }[] = [
  { id: 'vault', label: 'Vault notes' },
  { id: 'gantt', label: 'Gantt charts' },
  { id: 'planner', label: 'Planner' },
  { id: 'saved', label: 'Saved lists', detail: 'Saved commands, snippets, API collections and environments, SQL connections and queries' },
  { id: 'projects', label: 'Projects' },
  { id: 'notes', label: 'Sticky notes' },
  { id: 'settings', label: 'Settings', detail: 'Settings, the theme and layouts' },
];

const FILTERS = [{ name: 'Dev Toolkit backup', extensions: ['zip'] }];
/** What a restore did, kept over the reload that follows it so it can be said afterwards. */
const RESTORED_KEY = 'data-backup-restored';

/** The vault's folder. Not taken from vaultStore, so that the Vault doesn't have to be opened first. */
export async function vaultRoot(): Promise<string> {
  return get(settings).vaultPath || (await invoke<string>('vault_default_root'));
}

/** What the page keeps in its own storage, as JSON. */
function pageStorage(): string {
  const all: Record<string, string> = {};
  for (let i = 0; i < localStorage.length; i++) {
    const key = localStorage.key(i);
    if (key !== null) all[key] = localStorage.getItem(key) ?? '';
  }
  return JSON.stringify(all);
}

function putBackPageStorage(json: string) {
  let saved: unknown;
  try {
    saved = JSON.parse(json);
  } catch {
    return;
  }
  if (!saved || typeof saved !== 'object') return;
  localStorage.clear();
  for (const [key, value] of Object.entries(saved)) if (typeof value === 'string') localStorage.setItem(key, value);
}

export const backupWhen = (made: number) => new Date(made).toLocaleString(undefined, { dateStyle: 'medium', timeStyle: 'short' });

// ── By hand ──────────────────────────────────────────────────────────────

/** The last backup saved by hand, while the app is open. */
export const lastSavedBackup = writable<{ path: string; bytes: number } | null>(null);

/** Asks where, then saves the `items`. Gives back where it went, or null if it was called off. */
export async function saveBackup(items: string[]): Promise<{ path: string; bytes: number } | null> {
  const path = await save({ defaultPath: await invoke<string>('data_backup_name'), filters: FILTERS });
  if (!path) return null;
  const vault = items.includes('vault') ? await vaultRoot() : null;
  const bytes = await invoke<number>('data_backup_save', { out: path, items, storage: pageStorage(), vault });
  const saved = { path, bytes };
  lastSavedBackup.set(saved);
  return saved;
}

export interface PickedBackup {
  path: string;
  made: number;
  items: string[];
}

/** Asks which backup, and says what's in it. Null if it was called off. */
export async function pickBackup(): Promise<PickedBackup | null> {
  const path = await open({ filters: FILTERS, multiple: false, directory: false });
  if (!path) return null;
  const { made, items } = await invoke<{ made: number; items: string[] }>('data_backup_inspect', { path });
  return { path, made, items };
}

/** Puts the `items` back from a backup, then reloads the page and says what it did. */
export async function restoreBackup(backup: PickedBackup, items: string[]): Promise<void> {
  const vault = items.includes('vault') ? await vaultRoot() : null;
  const { storage, before } = await invoke<{ storage: string | null; before: string }>('data_backup_restore', {
    path: backup.path,
    items,
    storage: pageStorage(),
    vault,
  });
  if (storage !== null) putBackPageStorage(storage);
  const names = BACKUP_ITEMS.filter((i) => items.includes(i.id)).map((i) => i.label);
  sessionStorage.setItem(
    RESTORED_KEY,
    `Put back from the backup of ${backupWhen(backup.made)}: ${names.join(', ')}. Everything else was left as it was.` +
      `\n\nHow those were just before is saved in:\n${before}`,
  );
  location.reload();
}

/** After a restore's reload, says what it did. */
export async function reportRestore(): Promise<void> {
  const report = sessionStorage.getItem(RESTORED_KEY);
  if (!report) return;
  sessionStorage.removeItem(RESTORED_KEY);
  await showMessage(report, { title: 'Restored' });
}

// ── Automatic ────────────────────────────────────────────────────────────
// Asked for when the app starts and then every hour. Each item is backed up when it's due
// by its schedule and has changed since its last backup; all that's due goes in one file.

/** Matches AutoStatus in src-tauri/src/data_backup.rs */
export interface AutoStatus {
  folder: string;
  latest: { path: string; bytes: number; made: number; items: string[] } | null;
  count: number;
  /** When each item was last backed up, in milliseconds since 1970. */
  lastByItem: Record<string, number>;
  made: boolean;
  removed: number;
  skipped: string | null;
}

export const autoStatus = writable<AutoStatus | null>(null);
export const autoError = writable<string | null>(null);
export const autoBusy = writable(false);

/** Waits a little after the app opens, so the first backup doesn't slow it starting up. */
const FIRST_AFTER_MS = 45_000;
const EVERY_MS = 60 * 60 * 1000;
let first: ReturnType<typeof setTimeout> | null = null;
let hourly: ReturnType<typeof setInterval> | null = null;

/** Makes the automatic backup if anything is due, or of everything that's on when `force` (Back up now). */
export async function backUpAutomatically(force = false): Promise<void> {
  const s = get(settings);
  if ((!force && !s.dataBackups) || get(autoBusy)) return;
  autoBusy.set(true);
  try {
    const vault = s.backupSchedule.vault === 'off' ? null : await vaultRoot();
    autoStatus.set(
      await invoke<AutoStatus>('data_backup_auto', {
        folder: s.dataBackupPath,
        keepDays: Math.max(0, Math.floor(s.dataBackupDays || 0)),
        schedule: s.backupSchedule,
        storage: pageStorage(),
        vault,
        force,
      }),
    );
    autoError.set(null);
  } catch (error) {
    autoError.set(String(error));
  } finally {
    autoBusy.set(false);
  }
}

/** Finds the automatic backups, for Settings to show, without making one. */
export async function refreshAutoStatus(): Promise<void> {
  try {
    autoStatus.set(await invoke<AutoStatus>('data_backup_auto_status', { folder: get(settings).dataBackupPath }));
  } catch (error) {
    autoError.set(String(error));
  }
}

export const openBackupsFolder = () => invoke<void>('data_backup_open_folder', { folder: get(settings).dataBackupPath });

export function startAutomaticBackups() {
  stopAutomaticBackups();
  first = setTimeout(() => backUpAutomatically(), FIRST_AFTER_MS);
  hourly = setInterval(() => backUpAutomatically(), EVERY_MS);
}

export function stopAutomaticBackups() {
  if (first) clearTimeout(first);
  if (hourly) clearInterval(hourly);
  first = hourly = null;
}
