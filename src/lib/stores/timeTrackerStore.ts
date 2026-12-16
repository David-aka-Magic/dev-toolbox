import { get, readable, writable } from 'svelte/store';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { isPermissionGranted, requestPermission, sendNotification } from '@tauri-apps/plugin-notification';
import { settings } from './settingsStore';
import { showNotice } from './noticeStore';

/** Matches TimeEntry in src-tauri/src/time_tracker.rs. Times are milliseconds since 1970. */
export interface TimeEntry {
  id: string;
  description: string;
  project_id: string | null;
  /** Or a name typed in instead, for things that aren't a project, like "Cleaning". */
  project_name: string | null;
  started_at: number;
  /** null while it's running. */
  ended_at: number | null;
  focus_minutes: number | null;
  /** Who timed it: a team server username, or null for one made here before signing in. */
  by_user: string | null;
}

/** Time away from the keyboard and mouse while a timer ran, waiting for you to say what to do with it. */
export interface IdleTime {
  entry: TimeEntry;
  /** When the computer was last used before it sat idle. */
  since: number;
  /** When it was used again. */
  until: number;
}

/** What an entry is for: one of your projects, a name typed in, or neither. */
export interface ForWhat {
  projectId: string | null;
  projectName: string | null;
}

export const NOTHING: ForWhat = { projectId: null, projectName: null };

export const FOCUS_CHOICES = [15, 25, 45, 60, 90];

/** The entry running now, if any. */
export const runningEntry = writable<TimeEntry | null>(null);
/** Goes up by one whenever any entry changes, for the page to load its days again. */
export const entriesVersion = writable(0);
export const idleTime = writable<IdleTime | null>(null);
/**
 * The project the Time Tracker is showing, with everyone's time on it, or null for your own
 * time on everything. Set from the project's Time tile.
 */
export const trackerProject = writable<string | null>(null);

/** Whether an entry is yours, which can be changed here: `me` is the signed-in username, if any. */
export const isMine = (entry: TimeEntry, me: string | null | undefined) => !entry.by_user || entry.by_user === me;

/** Who timed an entry, as words. */
export const whoOf = (entry: TimeEntry, me: string | null | undefined) => (isMine(entry, me) ? 'You' : entry.by_user!);

/**
 * Which part of a day or week an entry counts toward: what it was for, or with `byPerson`
 * (one project's time, everyone's) who timed it.
 */
export function groupOf(
  entry: TimeEntry,
  projects: { id: string; name: string }[],
  me: string | null | undefined,
  byPerson: boolean,
): { key: string | null; name: string } {
  if (byPerson) return isMine(entry, me) ? { key: 'who:', name: 'You' } : { key: `who:${entry.by_user}`, name: entry.by_user! };
  return { key: forKey(forOf(entry)), name: forLabel(forOf(entry), projects) || 'Nothing in particular' };
}

/** Names typed in instead of a project before, most recently used first. */
export const projectNames = writable<string[]>([]);

/** The time now, once a second: what running timers count from. */
export const now = readable(Date.now(), (set) => {
  const timer = setInterval(() => set(Date.now()), 1000);
  return () => clearInterval(timer);
});

// ─── Showing times ──────────────────────────────────────────────────────────

/** "1:05:09" for a running timer, or "5:09" under an hour. */
export function clock(ms: number): string {
  const total = Math.max(0, Math.floor(ms / 1000));
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = total % 60;
  const mm = h > 0 ? String(m).padStart(2, '0') : String(m);
  return `${h > 0 ? `${h}:` : ''}${mm}:${String(s).padStart(2, '0')}`;
}

/** "2h 05m", "45m" or "under a minute": for totals. */
export function duration(ms: number): string {
  const minutes = Math.floor(Math.max(0, ms) / 60000);
  if (minutes === 0) return ms >= 1000 ? '< 1m' : '0m';
  const h = Math.floor(minutes / 60);
  const m = minutes % 60;
  return h > 0 ? `${h}h ${String(m).padStart(2, '0')}m` : `${m}m`;
}

export function timeOfDay(ms: number): string {
  return new Date(ms).toLocaleTimeString([], { hour: 'numeric', minute: '2-digit' });
}

/** How long an entry has run, up to `at` if it's still running. */
export function lengthOf(entry: TimeEntry, at: number): number {
  return (entry.ended_at ?? at) - entry.started_at;
}

// ─── Changing entries ───────────────────────────────────────────────────────

export async function loadRunning() {
  runningEntry.set(await invoke<TimeEntry | null>('time_running'));
}

export async function loadProjectNames() {
  projectNames.set(await invoke<string[]>('time_project_names'));
}

/** What an entry is for. */
export const forOf = (entry: TimeEntry): ForWhat => ({ projectId: entry.project_id, projectName: entry.project_name });

/** Tells entries apart by what they're for, for adding them up: null for neither. */
export function forKey(what: ForWhat): string | null {
  if (what.projectId) return `p:${what.projectId}`;
  if (what.projectName) return `n:${what.projectName.toLowerCase()}`;
  return null;
}

/** What to show for what an entry is for; empty for neither. */
export function forLabel(what: ForWhat, projects: { id: string; name: string }[]): string {
  if (what.projectId) return projects.find((p) => p.id === what.projectId)?.name ?? 'Removed project';
  return what.projectName ?? '';
}

/**
 * What's typed in the project box: a project if it's one's name, a name used before as it
 * was written then, or the words themselves.
 */
export function forTyped(text: string, projects: { id: string; name: string }[], names: string[]): ForWhat {
  const typed = text.trim();
  if (!typed) return NOTHING;
  const lower = typed.toLowerCase();
  const project = projects.find((p) => p.name.toLowerCase() === lower);
  if (project) return { projectId: project.id, projectName: null };
  return { projectId: null, projectName: names.find((n) => n.toLowerCase() === lower) ?? typed };
}

/** Your entries between `from` and `to`, or with `projectId` everyone's for that project. */
export function loadEntries(from: number, to: number, projectId: string | null = null): Promise<TimeEntry[]> {
  return invoke<TimeEntry[]>('time_entries', { from, to, projectId });
}

export async function startTimer(description: string, what: ForWhat, focusMinutes: number | null = null) {
  const entry = await invoke<TimeEntry>('time_start', { description, ...what, focusMinutes });
  runningEntry.set(entry);
  return entry;
}

export async function stopTimer() {
  await invoke('time_stop');
  runningEntry.set(null);
}

/** Starts timing the same thing again. */
export function continueEntry(entry: TimeEntry) {
  return startTimer(entry.description, forOf(entry));
}

export function updateEntry(id: string, description: string, what: ForWhat) {
  return invoke('time_update', { id, description, ...what });
}

export async function deleteEntry(entry: TimeEntry) {
  await invoke('time_delete', { id: entry.id });
  showNotice({
    text: 'Deleted',
    about: entry.description || 'an entry',
    action: { label: 'Undo', run: () => invoke('time_restore', { entry }).catch(report('put the entry back')) },
  });
}

const report = (what: string) => (e: unknown) => {
  console.error(`Could not ${what}:`, e);
  showNotice({ text: `Could not ${what}:`, about: String(e), failed: true });
};

// ─── Idle time and focus time ───────────────────────────────────────────────

/** How often to look at the computer's idle time and the focus time. */
const CHECK_EVERY_MS = 5000;
/** Idle for less than this, you're back. */
const BACK_WITHIN_MS = 10_000;

/** Focus times already told about, by entry. */
const focusTold = new Set<string>();
/** Idle since then, while the running entry was this one, not asked about yet. */
let away: { entryId: string; since: number } | null = null;

async function check() {
  const entry = get(runningEntry);
  if (!entry) {
    away = null;
    return;
  }
  const s = get(settings);
  const nowMs = Date.now();

  if (entry.focus_minutes && !focusTold.has(entry.id) && nowMs - entry.started_at >= entry.focus_minutes * 60_000) {
    focusTold.add(entry.id);
    tellFocusUp(entry);
  }

  if (s.timeIdleMinutes <= 0 || get(idleTime)) return;
  const idle = await invoke<number>('time_idle_ms');
  if (away && away.entryId !== entry.id) away = null;
  if (!away && idle >= s.timeIdleMinutes * 60_000) {
    // Counted from when it was last used, but not from before the timer started.
    away = { entryId: entry.id, since: Math.max(entry.started_at, nowMs - idle) };
  } else if (away && idle < BACK_WITHIN_MS) {
    idleTime.set({ entry, since: away.since, until: nowMs - idle });
    away = null;
  }
}

function tellFocusUp(entry: TimeEntry) {
  const what = entry.description || 'your timer';
  showNotice({ text: `${entry.focus_minutes} minutes of focus on`, about: what, action: { label: 'Stop', run: stopTimer } }, { stays: true });
  if (!get(settings).timeFocusNotifications) return;
  void (async () => {
    let allowed = await isPermissionGranted();
    if (!allowed) allowed = (await requestPermission()) === 'granted';
    if (allowed) sendNotification({ title: 'Focus time is up', body: `${entry.focus_minutes} minutes on ${what}` });
  })().catch((e) => console.error('Could not show the focus notification:', e));
}

/** Keep the idle time in the entry. */
export function keepIdleTime() {
  idleTime.set(null);
}

/** Leave the idle time out: the entry ends when the computer went idle, and a new one starts now with `keepGoing`. */
export async function dropIdleTime(keepGoing: boolean) {
  const idle = get(idleTime);
  idleTime.set(null);
  if (!idle) return;
  await invoke('time_drop_idle', { idleSince: idle.since, keepGoing });
  await loadRunning();
}

/** Keeps the running timer current, and looks out for idle and focus time. Once, for the main window. */
export function watchTimeTracker(): () => void {
  let stopped = false;
  let unlisten: (() => void) | null = null;
  listen('time-entries-changed', () => {
    entriesVersion.update((v) => v + 1);
    loadRunning().catch(report('load the timer'));
    loadProjectNames().catch((e) => console.error('Could not load the typed project names:', e));
  }).then((stop) => {
    if (stopped) stop();
    else unlisten = stop;
  });
  loadRunning().catch(report('load the timer'));
  loadProjectNames().catch((e) => console.error('Could not load the typed project names:', e));
  const timer = setInterval(() => check().catch((e) => console.error('Time Tracker check failed:', e)), CHECK_EVERY_MS);
  return () => {
    stopped = true;
    unlisten?.();
    clearInterval(timer);
  };
}
