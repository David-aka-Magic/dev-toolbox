// Signing in to a team server, whether it can be reached, and syncing with it.
// The Rust side (src-tauri/src/team_server.rs) keeps the sign-in token in
// Windows Credential Manager; this page only ever sees who is signed in.
// Syncing runs in Rust too (src-tauri/src/team_sync.rs); this page tells it which
// server, hears back how it's going, and reloads Projects and Gantt when it changed
// them. Saved lists, like saved commands, reload themselves (savedList.ts).

import { derived, get, writable } from 'svelte/store';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { settings } from './settingsStore';
import { projects as allProjects, refreshProjects } from './projectStore';
import { loadProjectData, reloadAfterSync as reloadGantt, selectedTaskId } from './ganttStore';
import { reloadAfterSync as reloadPlanner } from './plannerStore';
import { isPermissionGranted, requestPermission, sendNotification } from '@tauri-apps/plugin-notification';
import { showNotice } from './noticeStore';
import { goTo } from '$lib/commands/goTo';
import { loadVault, openNote, tabPath, vaultFolder, vaultLayout, vaultRoot } from './vaultStore';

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
  /** Whether it has mail settings, so invites can be sent by email. */
  canEmail: boolean;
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
  /** The other members whose app is open now, by username. */
  online: string[];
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

/** Stops sharing a project, for its owner: it goes from everyone else's computers, and stays here in the personal space. */
export async function stopSharing(projectId: string): Promise<void> {
  await invoke('team_stop_sharing', { projectId });
  sharedProjects.update((list) => list.filter((p) => p.id !== projectId));
}

/** Leaves a shared project: it and its Gantt charts go from this computer. */
export async function leaveSharedProject(projectId: string): Promise<void> {
  await invoke('team_leave_project', { projectId });
  sharedProjects.update((list) => list.filter((p) => p.id !== projectId));
}

/** What exporting or importing a project moved (team_share.rs's `Moved`). */
export interface MovedProject {
  rows: number;
  /** The people in it on the old server, apart from whoever moved it: they need inviting again. */
  people: { username: string; role: Role }[];
  /** The project on this server, after an import. */
  project: SharedProject | null;
}

/** Saves everything in a shared project to a file, for its owners, to import onto another server. */
export function exportProject(projectId: string, path: string): Promise<MovedProject> {
  return invoke('team_export_project', { projectId, path });
}

/**
 * Puts a project from an export file on the signed-in server, with this account
 * as its owner. If the project is on this computer too, it syncs with the new
 * shared project from now on; if not, the next sync brings it.
 */
export async function importProject(path: string): Promise<MovedProject> {
  const moved = await invoke<MovedProject>('team_import_project', { path });
  const shared = moved.project;
  if (shared) sharedProjects.update((list) => [...list.filter((p) => p.id !== shared.id), shared]);
  return moved;
}

/** "Sam (editor) and Alex (viewer)", for saying who to invite again. */
export function peopleText(people: MovedProject['people']): string {
  const names = people.map((p) => `${p.username} (${p.role})`);
  return names.length < 2 ? names.join('') : `${names.slice(0, -1).join(', ')} and ${names[names.length - 1]}`;
}

/** An invite code that hasn't been used and hasn't run out (toolkit-sync's `InviteInfo`). */
export interface Invite {
  id: string;
  role: Role;
  created_by: string | null;
  created_at: string;
  expires_at: string;
  /** Where it was emailed, for one sent by email. Those are listed for 30 days after they run out, to send again. */
  email?: string | null;
  emailed_at?: string | null;
}

/**
 * A new invite code. The code is shown only now: the server keeps a hash of it.
 * With `email`, the server emails it there too, from its mail settings.
 */
export function createInvite(projectId: string, role: Role, email?: string): Promise<{ code: string; invite: Invite }> {
  return invoke('team_create_invite', { projectId, role, email: email?.trim() || null });
}

/** Emails an invite again, with a new code that works for another 7 days. The old code stops working. */
export function resendInvite(projectId: string, inviteId: string): Promise<{ code: string; invite: Invite }> {
  return invoke('team_resend_invite', { projectId, inviteId });
}

/** Whether the signed-in server can send email. False when it can't be asked. */
export async function serverCanEmail(): Promise<boolean> {
  const url = get(teamStatus)?.url;
  if (!url) return false;
  try {
    return (await checkServer(url)).canEmail;
  } catch {
    return false;
  }
}

/** The server's admin sending a test email, to see its mail settings work. */
export function sendTestEmail(to: string): Promise<void> {
  return invoke('team_test_email', { to: to.trim() });
}

export function listInvites(projectId: string): Promise<Invite[]> {
  return invoke('team_invites', { projectId });
}

export function cancelInvite(projectId: string, inviteId: string): Promise<void> {
  return invoke('team_cancel_invite', { projectId, inviteId });
}

/** Someone in a shared project (toolkit-sync's `MemberInfo`). */
export interface Member {
  user_id: string;
  username: string;
  role: Role;
  joined_at: string;
  /** When their app last used the server, on any computer. Null when they're signed out everywhere. */
  last_seen: string | null;
  /** Whether their app is open now. */
  online: boolean;
}

/** Like "5 minutes ago", for when someone was last online. */
export function lastSeenText(when: string | null): string {
  if (!when) return 'Not signed in';
  const minutes = Math.max(0, Math.round((Date.now() - new Date(when).getTime()) / 60000));
  if (minutes < 2) return 'Last seen just now';
  if (minutes < 60) return `Last seen ${minutes} minutes ago`;
  const hours = Math.round(minutes / 60);
  if (hours < 24) return `Last seen ${hours} hour${hours === 1 ? '' : 's'} ago`;
  const days = Math.round(hours / 24);
  return `Last seen ${days} day${days === 1 ? '' : 's'} ago`;
}

export function listMembers(projectId: string): Promise<Member[]> {
  return invoke('team_members', { projectId });
}

/**
 * The usernames of the members of the shared project a Gantt chart is linked
 * to, for "Assigned to". Empty when it's in none, or they can't be had.
 */
export async function chartMemberNames(chartId: string): Promise<string[]> {
  const shared = get(sharedProjects);
  const project = get(allProjects).find(
    (p) => shared.some((s) => s.id === p.id) && p.links.some((l) => l.kind === 'gantt' && l.target === chartId),
  );
  if (!project) return [];
  try {
    return (await listMembers(project.id)).map((m) => m.username).sort((a, b) => a.localeCompare(b));
  } catch {
    return [];
  }
}

export async function setMemberRole(projectId: string, userId: string, role: Role): Promise<void> {
  await invoke('team_set_role', { projectId, userId, role });
  await refreshSharedProjects();
}

export async function removeMember(projectId: string, userId: string): Promise<void> {
  await invoke('team_remove_member', { projectId, userId });
  await refreshSharedProjects();
}

/** What an invite code is for (toolkit-sync's `InvitePreview`). */
export interface InvitePreview {
  project_id: string;
  project_name: string;
  role: Role;
  invited_by: string | null;
  expires_at: string;
}

/** What an invite code is for, without using it. Works before signing in. */
export function checkInvite(url: string, code: string): Promise<InvitePreview> {
  return invoke('team_server_check_invite', { url, code });
}

/** Joins a shared project with an invite code. It comes down with the sync that starts. */
export async function joinWithCode(code: string): Promise<SharedProject> {
  const joined = await invoke<SharedProject>('team_join_project', { code });
  sharedProjects.update((list) => [...list.filter((p) => p.id !== joined.id), joined]);
  return joined;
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

/** Makes an account with an invite code, joins its project and signs in. */
export async function joinAsNewAccount(url: string, code: string, username: string, password: string): Promise<void> {
  remember(await invoke<TeamStatus>('team_server_join_new', { url, code, username, password }));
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
 * Who else has each note of a shared Vault node open, by its path in the vault,
 * as the team server's live connection says. Empty while it isn't connected.
 */
export const notePresence = writable<Record<string, string[]>>({});

/** "Sam has this note open too", "Sam and Alex have…", for the top of a note. Empty for nobody. */
export function presenceText(names: string[]): string {
  const unique = [...new Set(names)];
  if (!unique.length) return '';
  const who =
    unique.length === 1
      ? unique[0]
      : unique.length <= 3
        ? `${unique.slice(0, -1).join(', ')} and ${unique[unique.length - 1]}`
        : `${unique.slice(0, 2).join(', ')} and ${unique.length - 2} others`;
  return `${who} ${unique.length === 1 ? 'has' : 'have'} this note open too`;
}

/** A Gantt task someone else assigned to this account, as team_notify.rs finds them in a sync. */
export interface AssignedTask {
  project: string;
  chartId: string;
  chart: string;
  taskId: string;
  title: string;
  by: string;
}

/** Opens a task's chart in the Gantt view, with the task selected. */
export async function openAssigned(task: AssignedTask): Promise<void> {
  goTo('gantt');
  await loadProjectData(task.chartId);
  selectedTaskId.set(task.taskId);
}

/** Says, in the app and (if Settings allow) in Windows, that tasks were assigned to this account. */
function tellAssigned(tasks: AssignedTask[]): void {
  if (!tasks.length) return;
  const first = tasks[0];
  const task = first.title || 'A task';
  const where = first.chart || first.project;
  const text =
    tasks.length === 1
      ? `${first.by} assigned you ${where ? `a task in ${where}:` : 'a task:'}`
      : `${tasks.length} tasks were assigned to you. The first, from ${first.by}, is`;
  showNotice(
    { text, about: task, action: { label: 'Open', run: () => openAssigned(first) } },
    { stays: true },
  );
  if (!get(settings).teamAssignedNotifications) return;
  void (async () => {
    let allowed = await isPermissionGranted();
    if (!allowed) allowed = (await requestPermission()) === 'granted';
    if (!allowed) return;
    if (tasks.length === 1) {
      sendNotification({ title: `${first.by} assigned you a task`, body: where ? `${task} (${where})` : task });
    } else {
      sendNotification({ title: `${tasks.length} tasks assigned to you`, body: tasks.map((t) => t.title || 'A task').join(', ') });
    }
  })().catch((e) => console.error('Could not show a notification for an assigned task:', e));
}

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
    listen('planner-changed', () => {
      reloadPlanner().catch((e) => console.error('Could not reload the Planner after a sync:', e));
    }),
    // The shared projects, with who's online in each, as of each sync round.
    listen<SharedProject[]>('team-projects', ({ payload }) => {
      sharedProjects.set(payload);
      void refreshVaultFolders();
    }),
    // A viewer's changes to a shared project, which the server would refuse, were put back.
    listen<{ project: string; count: number }[]>('team-sync-put-back', ({ payload }) => {
      for (const { project, count } of payload) {
        const changes = count === 1 ? '1 change' : `${count} changes`;
        showNotice({ text: `You're a viewer, so ${changes} made on this computer went back to how the team server has it in`, about: project });
      }
    }),
    // Notes with a picture written into their text don't sync: the server keeps no pictures.
    listen<string[]>('vault-sync-pictures', ({ payload }) => {
      if (!payload.length) return;
      const name = (path: string) => path.split('/').pop()?.replace(/\.md$/i, '') ?? path;
      const first = payload[0];
      showNotice(
        {
          text:
            payload.length === 1
              ? "Has a picture written into its text, so it won't sync until that's taken out. Pictures don't sync; link to one instead:"
              : `${payload.length} notes have a picture written into their text, so they won't sync until it's taken out. The first is`,
          about: name(first),
          action: {
            label: 'Open',
            run: () => {
              goTo('vault');
              return openNote(first);
            },
          },
        },
        { stays: true },
      );
    }),
    // Someone assigned a task in a shared Gantt chart to this account.
    listen<AssignedTask[]>('team-task-assigned', ({ payload }) => tellAssigned(payload)),
    // Who else has which note of a shared Vault node open (team_live.rs).
    listen<Record<string, string[]>>('vault-presence', ({ payload }) => notePresence.set(payload)),
    // Notes of linked Vault nodes that came from the server were written to their files.
    listen('vault-synced', () => {
      if (get(vaultRoot)) loadVault().catch((e) => console.error('Could not reload the vault after a sync:', e));
      void refreshVaultFolders();
    }),
  ];
  const stopVault = watchVaultForSync();
  void refreshVaultFolders();
  return () => {
    clearInterval(timer);
    window.removeEventListener('focus', checkAndSync);
    window.removeEventListener('online', checkAndSync);
    for (const stop of unlisten) void stop.then((f) => f());
    stopVault();
  };
}

/** A folder of the vault whose notes sync (vault_sync.rs's `SyncedFolder`). */
export interface SyncedVaultFolder {
  /** Where it is in the vault on this computer. */
  folder: string;
  project_id: string;
  /** It syncs with a shared project, not only between your own computers. */
  shared: boolean;
}

/** The folders of the vault whose notes sync. Pictures in them don't. */
export const syncedVaultFolders = writable<SyncedVaultFolder[]>([]);

export async function refreshVaultFolders(): Promise<void> {
  try {
    syncedVaultFolders.set(await invoke<SyncedVaultFolder[]>('team_vault_folders'));
  } catch (e) {
    console.error('Could not list the synced Vault folders:', e);
  }
}

/** The synced folder a note (by path in the vault) is in, if any. */
export function syncedFolderOf(path: string, folders: SyncedVaultFolder[] = get(syncedVaultFolders)): SyncedVaultFolder | undefined {
  return folders.find((f) => path.startsWith(`${f.folder}/`));
}

/**
 * Tells the sync loop where the vault is, so the notes of Vault nodes linked to a
 * project can sync, and which notes are open, so a shared one being edited by
 * someone else catches up within seconds.
 */
function watchVaultForSync(): () => void {
  let root: string | null = null;
  const stopRoot = settings.subscribe(() => {
    vaultFolder()
      .then((next) => {
        if (next === root) return;
        root = next;
        return invoke('team_sync_set_vault', { root: next });
      })
      .catch((e) => console.error('Could not tell syncing where the vault is:', e));
  });
  let open = '';
  const stopOpen = vaultLayout.subscribe((layout) => {
    const paths = [...new Set(layout.panes.flatMap((pane) => pane.tabs.map(tabPath)))];
    const key = JSON.stringify(paths);
    if (key === open) return;
    open = key;
    invoke('team_sync_open_notes', { paths }).catch(() => {});
  });
  return () => {
    stopRoot();
    stopOpen();
  };
}

// ---------- History ----------

/** Something that lost a conflict (toolkit-sync's `Overruled`). */
export interface Overruled {
  /** The field, or null when a deletion lost or beat the whole row. */
  field: string | null;
  value: unknown;
  /** `incoming`: this change's own value lost. `existing`: it replaced one that hadn't been seen. */
  side: 'incoming' | 'existing';
}

/** One step of a row's history (toolkit-sync's `HistoryEntry`). */
export interface HistoryEntry {
  seq: number;
  version: number;
  made_by: string | null;
  made_at: string;
  /** What the change sent. */
  sent: Record<string, unknown>;
  deleted: boolean;
  /** False when it lost every conflict and changed nothing. */
  applied: boolean;
  overruled: Overruled[];
  /** The row after this change. */
  fields: Record<string, unknown>;
  row_deleted: boolean;
}

/** A row's history (team_history.rs's `ItemHistory`). */
export interface ItemHistory {
  /** Newest first. */
  entries: HistoryEntry[];
  more: boolean;
  /** The shared project it's in, or null for the personal space. */
  space: string | null;
}

/** Whether there's a team server to ask for history: signed in, though it may be offline right now. */
export const historyAvailable = derived(teamStatus, (status) => !!status?.user && status.state !== 'signedOut');

/** A synced row's changes on the team server, kind being what the server calls it, like `gantt_tasks`. */
export function itemHistory(kind: string, id: string): Promise<ItemHistory> {
  return invoke('team_item_history', { kind, id });
}

/** Puts a row back as it was after one of its changes. It syncs as an edit made here. */
export function putBack(kind: string, id: string, fields: Record<string, unknown>): Promise<void> {
  return invoke('team_put_back', { kind, id, fields });
}
