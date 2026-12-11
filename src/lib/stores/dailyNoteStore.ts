// Daily notes: ordinary notes in the Vault named after their day, like 2026-12-11.
import { derived, get, readable, writable } from 'svelte/store';
import { createNote, ensureVaultLoaded, loadVault, openNote, vaultNodes, vaultNotes } from '$lib/stores/vaultStore';
import { currentView } from '$lib/stores/viewStore';
import { dayString, isDay } from '$lib/utils/days';
import { noteName, parentOf } from '$lib/utils/vaultLinks';

const DEFAULT_NODE = 'Daily';
const CHECK_DAY_MS = 30_000;

/** Today, kept up with while the app stays open overnight. */
export const today = readable(dayString(), (set) => {
  const check = () => set(dayString());
  check();
  const timer = setInterval(check, CHECK_DAY_MS);
  window.addEventListener('focus', check);
  return () => {
    clearInterval(timer);
    window.removeEventListener('focus', check);
  };
});

/** The day a note is for, or null if it isn't a daily note. */
export function dayOfNote(path: string): string | null {
  const name = noteName(path);
  return isDay(name) ? name : null;
}

/**
 * The node daily notes go in: the one called Daily, or if it was renamed, wherever the
 * latest one is.
 */
function dailyNode(nodes: string[], paths: string[]): string {
  const named = nodes
    .filter((node) => noteName(node).toLowerCase() === DEFAULT_NODE.toLowerCase())
    .sort((a, b) => a.split('/').length - b.split('/').length);
  if (named.length) return named[0];
  const latest = paths.filter(dayOfNote).sort((a, b) => noteName(b).localeCompare(noteName(a)))[0];
  return latest === undefined ? DEFAULT_NODE : parentOf(latest);
}

/** Each day that has a note, with the note's path. */
export const dailyNotes = derived([vaultNotes, vaultNodes], ([notes, nodes]) => {
  const paths = notes.map((note) => note.path);
  const home = dailyNode(nodes, paths);
  const byDay = new Map<string, string>();
  for (const path of paths) {
    const day = dayOfNote(path);
    if (day && (!byDay.has(day) || parentOf(path) === home)) byDay.set(day, path);
  }
  return byDay;
});

/** The day picked in the side panel. Null is today, whenever that is. */
export const pickedDay = writable<string | null>(null);

/** Asks the Vault to show the side panel with the day. */
export const dayPanelWanted = writable(false);

const making = new Map<string, Promise<string>>();

/** The path of a day's note, which is made if there isn't one. */
export async function noteForDay(day: string): Promise<string> {
  await ensureVaultLoaded();
  const make = async () => {
    // It may have been made outside the app since the vault was read.
    if (!get(dailyNotes).has(day)) await loadVault();
    return (
      get(dailyNotes).get(day) ??
      (await createNote(dailyNode(get(vaultNodes), get(vaultNotes).map((note) => note.path)), day))
    );
  };
  // Asked for twice at once, it should still only be made once.
  if (!making.has(day)) making.set(day, make().finally(() => making.delete(day)));
  return making.get(day)!;
}

/** Goes to a day's note in the Vault, making it if needed, with the day's plans beside it. */
export async function openDay(day: string) {
  currentView.set('vault');
  await openNote(await noteForDay(day), null, 'tab');
  pickedDay.set(day);
  dayPanelWanted.set(true);
}
