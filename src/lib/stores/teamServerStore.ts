// Signing in to a team server, whether it can be reached, and syncing with it.
// The Rust side (src-tauri/src/team_server.rs) keeps the sign-in token in
// Windows Credential Manager; this page only ever sees who is signed in.
// Syncing runs in Rust too (src-tauri/src/team_sync.rs); this page tells it which
// server, hears back how it's going, and reloads Projects and Gantt when it changed
// them. Saved lists, like saved commands, reload themselves (savedList.ts).

import { get, writable } from 'svelte/store';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { settings } from './settingsStore';
import { refreshProjects } from './projectStore';
import { reloadAfterSync as reloadGantt } from './ganttStore';

export type ConnectionState = 'signedOut' | 'connected' | 'offline' | 'problem';

/** The account, as the server describes it (toolkit-sync's `UserInfo`). */
export interface TeamUser {
  id: string;
  username: string;
  is_admin: boolean;
  personal_project_id: string;
}

export interface TeamStatus {
  url: string;
  state: ConnectionState;
  user: TeamUser | null;
  /** Something to show, such as why the sign-in ended. */
  message: string | null;
}

export interface ServerInfo {
  url: string;
  version: string;
  needsSetup: boolean;
}

/** The state of the server in Settings. null when no server has been set. */
export const teamStatus = writable<TeamStatus | null>(null);

export type SyncState = 'off' | 'signedOut' | 'syncing' | 'synced' | 'offline' | 'problem';

/** How syncing is going (team_sync.rs's `SyncStatus`). */
export interface SyncStatus {
  state: SyncState;
  /** Changes made here that the server doesn't have yet. */
  pending: number;
  /** When the last sync finished, in milliseconds since 1970. */
  lastSynced: number | null;
  message: string | null;
}

export const syncStatus = writable<SyncStatus>({ state: 'off', pending: 0, lastSynced: null, message: null });

export type Role = 'owner' | 'editor' | 'viewer';

/** A shared project on the server (toolkit-sync's `ProjectInfo`). Its ID is the app's project ID. */
export interface SharedProject {
  id: string;
  name: string;
  /** The signed-in account's role in it. */
  role: Role;
  member_count: number;
  created_at: string;
}

/** The shared projects the signed-in account is in. Empty when signed out or offline. */
export const sharedProjects = writable<SharedProject[]>([]);

/** Asks the server which projects are shared with this account. Keeps the last answer when it can't be reached. */
export async function refreshSharedProjects(): Promise<void> {
  if (get(teamStatus)?.state !== 'connected') {
    if (!get(teamStatus) || get(teamStatus)?.state === 'signedOut') sharedProjects.set([]);
    return;
  }
  try {
    sharedProjects.set(await invoke<SharedProject[]>('team_shared_projects'));
  } catch (e) {
    console.error('Could not list shared projects:', e);
  }
}

/**
 * Shares a project on the team server, with this account as its owner. It, its
 * links and its linked Gantt charts then sync with the shared project instead of
 * the personal space; Gantt charts linked to it later join it too.
 */
export async function shareProject(projectId: string): Promise<SharedProject> {
  const shared = await invoke<SharedProject>('team_share_project', { projectId });
  sharedProjects.update((list) => [...list.filter((p) => p.id !== shared.id), shared]);
  return shared;
}

/** Tells the sync loop which server to sync with, and to start now. */
function syncWith(url: string | null) {
  invoke('team_sync_set_server', { url }).catch((e) => console.error('Could not set the sync server:', e));
  syncNow();
}

/** Asks the sync loop to sync now instead of at its next turn. */
export function syncNow() {
  invoke('team_sync_now').catch((e) => console.error('Could not start a sync:', e));
}

/** How often to check the server while the app is open. */
const CHECK_EVERY_MS = 60_000;

export async function refreshTeamStatus(): Promise<void> {
  const url = get(settings).teamServerUrl;
  if (!url) {
    teamStatus.set(null);
    return;
  }
  try {
    teamStatus.set(await invoke<TeamStatus>('team_server_status', { url }));
  } catch (e) {
    teamStatus.set({ url, state: 'problem', user: null, message: String(e) });
  }
  await refreshSharedProjects();
}

/** Checks the address someone typed, and says whether the server needs its admin made first. */
export function checkServer(url: string): Promise<ServerInfo> {
  return invoke<ServerInfo>('team_server_check', { url });
}

function remember(status: TeamStatus) {
  settings.update((s) => ({ ...s, teamServerUrl: status.url }));
  teamStatus.set(status);
  syncWith(status.url);
  void refreshSharedProjects();
}

export async function setUpAdmin(url: string, setupCode: string, username: string, password: string): Promise<void> {
  remember(await invoke<TeamStatus>('team_server_setup', { url, setupCode, username, password }));
}

export async function signIn(url: string, username: string, password: string): Promise<void> {
  remember(await invoke<TeamStatus>('team_server_sign_in', { url, username, password }));
}

/** Signs this computer out. The address is kept, so signing in again needs only the password. */
export async function signOut(): Promise<void> {
  const url = get(settings).teamServerUrl;
  if (!url) return;
  await invoke('team_server_sign_out', { url });
  teamStatus.set({ url, state: 'signedOut', user: null, message: null });
  sharedProjects.set([]);
  syncNow();
}

/** Forgets the server altogether. */
export async function forgetServer(): Promise<void> {
  await signOut();
  settings.update((s) => ({ ...s, teamServerUrl: '' }));
  teamStatus.set(null);
  syncWith(null);
}

/** Sync states in which the sign-in may have changed, so `teamStatus` is checked again. */
const RECHECK: SyncState[] = ['signedOut', 'offline', 'problem'];

/**
 * Keeps `teamStatus` and `syncStatus` current in the main window, and Projects
 * in step with what syncing brings in. Checks the server now, every minute, when
 * the window comes back into focus, and when Windows says the network is back;
 * those last two sync right away too. Returns a function that stops it.
 */
export function watchTeamServer(): () => void {
  const check = () => void refreshTeamStatus();
  const checkAndSync = () => {
    check();
    syncNow();
  };
  check();
  syncWith(get(settings).teamServerUrl || null);
  invoke<SyncStatus>('team_sync_status').then(syncStatus.set).catch(() => {});

  const timer = setInterval(check, CHECK_EVERY_MS);
  window.addEventListener('focus', checkAndSync);
  window.addEventListener('online', checkAndSync);
  const unlisten = [
    listen<SyncStatus>('team-sync-status', ({ payload }) => {
      const before = get(syncStatus).state;
      syncStatus.set(payload);
      // Going into, or out of, a state that says something about the sign-in.
      if (payload.state !== before && (RECHECK.includes(payload.state) || RECHECK.includes(before))) check();
    }),
    listen('projects-changed', () => {
      refreshProjects().catch((e) => console.error('Could not reload projects after a sync:', e));
      // A project may have been shared with this account, or it may have left one.
      void refreshSharedProjects();
    }),
    listen('gantt-changed', () => {
      reloadGantt().catch((e) => console.error('Could not reload Gantt charts after a sync:', e));
    }),
  ];
  return () => {
    clearInterval(timer);
    window.removeEventListener('focus', checkAndSync);
    window.removeEventListener('online', checkAndSync);
    for (const stop of unlisten) void stop.then((f) => f());
  };
}
