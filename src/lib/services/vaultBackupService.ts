// Daily backups of the Vault. The zipping, clearing away and "has anything changed?" are
// in src-tauri/src/backup.rs; this only asks for a backup when the app starts and then
// every hour, and a backup is made at most once a day.
import { get, writable } from 'svelte/store';
import { invoke } from '@tauri-apps/api/core';
import { settings } from '$lib/stores/settingsStore';

/** Matches BackupInfo in src-tauri/src/backup.rs */
export interface BackupInfo {
  path: string;
  name: string;
  bytes: number;
  /** When it was made, in milliseconds since 1970. */
  made: number;
}

/** Matches BackupStatus in src-tauri/src/backup.rs */
export interface BackupStatus {
  folder: string;
  latest: BackupInfo | null;
  count: number;
  made: boolean;
  removed: number;
  skipped: string | null;
}

/** Waits a little after the app opens, so the first backup doesn't slow it starting up. */
const FIRST_AFTER_MS = 30_000;
const EVERY_MS = 60 * 60 * 1000;

export const backupStatus = writable<BackupStatus | null>(null);
export const backupError = writable<string | null>(null);
export const backingUp = writable(false);

let first: ReturnType<typeof setTimeout> | null = null;
let hourly: ReturnType<typeof setInterval> | null = null;

/** The vault's folder. Not taken from vaultStore, so that the Vault doesn't have to be opened first. */
async function vaultRoot(): Promise<string> {
  return get(settings).vaultPath || (await invoke<string>('vault_default_root'));
}

/** Backs the vault up if a backup is due, or right away when `force` (Back up now). */
export async function backUpVault(force = false): Promise<void> {
  const s = get(settings);
  if ((!force && !s.vaultBackups) || get(backingUp)) return;
  backingUp.set(true);
  try {
    const status = await invoke<BackupStatus>('vault_backup', {
      root: await vaultRoot(),
      folder: s.vaultBackupPath,
      keepDays: Math.max(0, Math.floor(s.vaultBackupDays || 0)),
      force,
    });
    backupStatus.set(status);
    backupError.set(null);
  } catch (error) {
    backupError.set(String(error));
  } finally {
    backingUp.set(false);
  }
}

/** Finds the newest backup, for Settings to show, without making one. */
export async function refreshBackupStatus(): Promise<void> {
  try {
    const s = get(settings);
    backupStatus.set(await invoke<BackupStatus>('vault_backup_status', { root: await vaultRoot(), folder: s.vaultBackupPath }));
  } catch (error) {
    backupError.set(String(error));
  }
}

export function startVaultBackups() {
  stopVaultBackups();
  first = setTimeout(() => backUpVault(), FIRST_AFTER_MS);
  hourly = setInterval(() => backUpVault(), EVERY_MS);
}

export function stopVaultBackups() {
  if (first) clearTimeout(first);
  if (hourly) clearInterval(hourly);
  first = hourly = null;
}
