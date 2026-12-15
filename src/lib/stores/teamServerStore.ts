// Signing in to a team server, and whether it can be reached.
// The Rust side (src-tauri/src/team_server.rs) keeps the sign-in token in
// Windows Credential Manager; this page only ever sees who is signed in.

import { get, writable } from 'svelte/store';
import { invoke } from '@tauri-apps/api/core';
import { settings } from './settingsStore';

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
}

/** Checks the address someone typed, and says whether the server needs its admin made first. */
export function checkServer(url: string): Promise<ServerInfo> {
  return invoke<ServerInfo>('team_server_check', { url });
}

function remember(status: TeamStatus) {
  settings.update((s) => ({ ...s, teamServerUrl: status.url }));
  teamStatus.set(status);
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
}

/** Forgets the server altogether. */
export async function forgetServer(): Promise<void> {
  await signOut();
  settings.update((s) => ({ ...s, teamServerUrl: '' }));
  teamStatus.set(null);
}

/**
 * Keeps `teamStatus` current in the main window: now, every minute, when the
 * window comes back into focus, and when Windows says the network is back.
 * Returns a function that stops it.
 */
export function watchTeamServer(): () => void {
  const check = () => void refreshTeamStatus();
  check();
  const timer = setInterval(check, CHECK_EVERY_MS);
  window.addEventListener('focus', check);
  window.addEventListener('online', check);
  return () => {
    clearInterval(timer);
    window.removeEventListener('focus', check);
    window.removeEventListener('online', check);
  };
}
