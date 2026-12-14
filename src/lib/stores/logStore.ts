// The Log Viewer's open logs. What's in them is kept in Rust (src-tauri/src/logs.rs), which
// hands over only the lines on screen, so a log can be as big as the disk allows.

import { derived, get, writable } from 'svelte/store';
import { invoke } from '@tauri-apps/api/core';
import { devUtilsTool } from '$lib/stores/viewStore';
import { goTo } from '$lib/commands/goTo';

/** Levels, as Rust numbers them; also where each is counted. */
export const LEVELS = [
  { id: 6, name: 'Fatal', plural: 'Fatal', color: '#ff4d6d' },
  { id: 5, name: 'Error', plural: 'Errors', color: '#f87171' },
  { id: 4, name: 'Warning', plural: 'Warnings', color: '#fbbf24' },
  { id: 3, name: 'Info', plural: 'Info', color: '#60a5fa' },
  { id: 2, name: 'Debug', plural: 'Debug', color: '#a78bfa' },
  { id: 1, name: 'Trace', plural: 'Trace', color: '#94a3b8' },
  { id: 0, name: 'Other', plural: 'Other', color: '#71717a' },
] as const;

export type LogKind = 'file' | 'text' | 'docker';

export interface LogInfo {
  id: string;
  name: string;
  kind: LogKind;
  /** The file's path, or the container's id. */
  target: string;
  lines: number;
  bytes: number;
  counts: number[];
  reset: boolean;
}

export interface LogLine {
  text: string;
  level: number;
}

export const openLogs = writable<LogInfo[]>([]);
export const activeLogId = writable<string | null>(null);
export const activeLog = derived([openLogs, activeLogId], ([$logs, $id]) => $logs.find((l) => l.id === $id) ?? null);

// ── Recent files ───────────────────────────────────────────────────────
const RECENT_KEY = 'log-recent-files';
const OPEN_KEY = 'log-open-files';

export const recentLogFiles = writable<string[]>(JSON.parse(localStorage.getItem(RECENT_KEY) ?? '[]'));
recentLogFiles.subscribe((list) => localStorage.setItem(RECENT_KEY, JSON.stringify(list)));

const samePath = (a: string, b: string) => a.replace(/\//g, '\\').toLowerCase() === b.replace(/\//g, '\\').toLowerCase();

function remember(path: string) {
  recentLogFiles.update((list) => [path, ...list.filter((p) => !samePath(p, path))].slice(0, 15));
}

export const forgetRecent = (path: string) => recentLogFiles.update((list) => list.filter((p) => !samePath(p, path)));

// The files that are open are opened again when the app starts. Until they have been,
// what's saved isn't touched.
let restored = false;
openLogs.subscribe((logs) => {
  if (restored) localStorage.setItem(OPEN_KEY, JSON.stringify(logs.filter((l) => l.kind === 'file').map((l) => l.target)));
});

// ── Opening and closing ────────────────────────────────────────────────
function add(info: LogInfo) {
  openLogs.update((logs) => [...logs, info]);
  activeLogId.set(info.id);
  return info;
}

export async function openLogFile(path: string): Promise<LogInfo> {
  const open = get(openLogs).find((l) => l.kind === 'file' && samePath(l.target, path));
  if (open) {
    activeLogId.set(open.id);
    return open;
  }
  const info = await invoke<LogInfo>('log_open_file', { path });
  remember(path);
  return add(info);
}

export async function openLogText(text: string, name = `Pasted ${new Date().toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })}`) {
  return add(await invoke<LogInfo>('log_open_text', { name, text }));
}

export async function openDockerLog(container: string, name: string) {
  const open = get(openLogs).find((l) => l.kind === 'docker' && l.target === container);
  if (open) {
    activeLogId.set(open.id);
    return open;
  }
  return add(await invoke<LogInfo>('log_open_docker', { container, name }));
}

export function closeLog(id: string) {
  invoke('log_close', { id }).catch(() => {});
  const logs = get(openLogs);
  const at = logs.findIndex((l) => l.id === id);
  const rest = logs.filter((l) => l.id !== id);
  openLogs.set(rest);
  if (get(activeLogId) === id) activeLogId.set(rest[Math.min(at, rest.length - 1)]?.id ?? null);
}

/** Reads what's new in a file or container. */
export async function refreshLog(id: string): Promise<LogInfo> {
  const info = await invoke<LogInfo>('log_refresh', { id });
  openLogs.update((logs) => logs.map((l) => (l.id === id ? info : l)));
  return info;
}

export const logLines = (id: string, start: number, count: number) => invoke<LogLine[]>('log_lines', { id, start, count });
export const logLinesAt = (id: string, lines: number[]) => invoke<LogLine[]>('log_lines_at', { id, lines });

/** The numbers of the lines from `from` on with one of `levels` (all when empty) and `query` in them. */
export const findInLog = (id: string, levels: number[], query: string, regex: boolean, matchCase: boolean, from = 0) =>
  invoke<number[]>('log_find', { id, levels, query, regex, matchCase, from });

// ── Reopening the last ones ────────────────────────────────────────────

async function restore() {
  const paths: string[] = JSON.parse(localStorage.getItem(OPEN_KEY) ?? '[]');
  for (const path of paths) {
    try {
      const info = await invoke<LogInfo>('log_open_file', { path });
      openLogs.update((logs) => [...logs, info]);
    } catch {
      // Moved or deleted since: it's just not opened again.
    }
  }
  activeLogId.update((id) => id ?? get(openLogs)[0]?.id ?? null);
  restored = true;
}

if (typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window) restore();
else restored = true;

/** Goes to the Log Viewer, which is in Dev Utilities. */
export function showLogViewer() {
  devUtilsTool.set('logs');
  goTo('utils');
}

export function formatBytes(bytes: number) {
  if (bytes < 1024) return `${bytes} B`;
  const units = ['KB', 'MB', 'GB', 'TB'];
  let n = bytes / 1024;
  let u = 0;
  while (n >= 1024 && u < units.length - 1) {
    n /= 1024;
    u++;
  }
  return `${n.toFixed(n < 10 ? 1 : 0)} ${units[u]}`;
}
