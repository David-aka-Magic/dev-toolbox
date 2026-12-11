// What joins checklist items in the Vault and tasks in the Planner. A linked item is one
// task in two places: ticking either ticks the other.
import { get, writable } from 'svelte/store';
import { dayOfNote, noteForDay } from '$lib/stores/dailyNoteStore';
import {
  calendarView, createTask, dayToShow, loadTasks, tasks, tasksLoaded, taskToOpen, toggleTask, type Task,
} from '$lib/stores/plannerStore';
import { editNote, vaultNotes, vaultReady } from '$lib/stores/vaultStore';
import { currentView } from '$lib/stores/viewStore';
import { dayString, nearDay } from '$lib/utils/days';
import { addLinkedItem, linkedItems, linkItem, setTicks, settleDone, unlinkedItemWords } from '$lib/utils/taskLinks';

const AGREED_KEY = 'vault-task-ticks';
const SYNC_DELAY_MS = 50;

/** Something that went wrong while keeping the two the same, for the Vault to show. */
export const taskLinkError = writable('');

// ── Keeping ticks the same ───────────────────────────────────────────────────
// What each linked task was when the Planner and the notes last agreed. It's kept between
// runs, since either can change without the other: a note in another editor, or a task
// while the vault hasn't been opened.

function readAgreed(): Record<string, boolean> {
  try {
    return JSON.parse(localStorage.getItem(AGREED_KEY) ?? '{}') ?? {};
  } catch {
    return {};
  }
}

const agreed = readAgreed();

function agree(id: string, done: boolean) {
  agreed[id] = done;
  localStorage.setItem(AGREED_KEY, JSON.stringify(agreed));
}

export async function ensureTasksLoaded() {
  if (!get(tasksLoaded)) await loadTasks(null, true);
}

async function syncTicks() {
  await vaultReady();
  const places = get(vaultNotes).flatMap((note) =>
    linkedItems(note.content ?? '').map((item) => ({ path: note.path, id: item.id, done: item.done })),
  );
  if (!places.length) return;
  await ensureTasksLoaded();

  const changes = new Map<string, Map<string, boolean>>();
  for (const id of new Set(places.map((place) => place.id))) {
    const task = get(tasks).find((candidate) => candidate.id === id);
    // Deleted from the Planner, so it's only a checklist item now.
    if (!task) continue;
    const here = places.filter((place) => place.id === id);
    const done = settleDone(task.completed, here.map((place) => place.done), agreed[id]);
    if (done !== task.completed) await toggleTask(id);
    for (const place of here) {
      if (place.done === done) continue;
      if (!changes.has(place.path)) changes.set(place.path, new Map());
      changes.get(place.path)!.set(id, done);
    }
    if (agreed[id] !== done) agree(id, done);
  }
  // Not for undo to take back: that would only tick one of the two.
  for (const [path, ticks] of changes) await editNote(path, (text) => setTicks(text, ticks), false);
}

let syncing = Promise.resolve();
let syncTimer: ReturnType<typeof setTimeout> | undefined;

function syncSoon() {
  clearTimeout(syncTimer);
  syncTimer = setTimeout(() => {
    syncing = syncing
      .then(syncTicks)
      .catch((e) => taskLinkError.set(`Tasks in your notes couldn't be matched with the Planner: ${e}`));
  }, SYNC_DELAY_MS);
}

let started = false;

/** Keeps linked tasks the same from here on. Once is enough. */
export function startTaskSync() {
  if (started) return;
  started = true;
  vaultNotes.subscribe(syncSoon);
  tasks.subscribe(syncSoon);
}

// ── Between the two ──────────────────────────────────────────────────────────

/** Puts a task from the Planner in a day's note, making the note if there isn't one. */
export async function addTasksToDay(added: Task[], day: string) {
  startTaskSync();
  const path = await noteForDay(day);
  for (const task of added) agree(task.id, task.completed);
  await editNote(path, (text) => added.reduce(addLinkedItem, text), true);
}

/** Makes a task at the end of the Planner's list. */
export function addPlannerTask(title: string, day: string | null): Promise<Task> {
  const last = Math.max(-1, ...get(tasks).map((task) => task.sort_order));
  return createTask({ title, due_date: day, priority: 0, completed: false, sort_order: last + 1 });
}

const sending = new Set<string>();

/** Makes a Planner task from a checklist item, due on the note's day if it's a daily note. */
export async function sendItemToPlanner(path: string, line: number, words: string) {
  const title = unlinkedItemWords(words);
  const key = `${path}\n${line}`;
  if (!title || sending.has(key)) return;
  sending.add(key);
  try {
    await ensureTasksLoaded();
    const task = await addPlannerTask(title, dayOfNote(path));
    agree(task.id, false);
    let linked = false;
    await editNote(
      path,
      (text) => {
        const next = linkItem(text, line, words, task.id);
        linked = next !== null;
        return next ?? text;
      },
      true,
    );
    if (!linked) throw new Error(`"${title}" was added to the Planner, but its line changed meanwhile, so the two aren't linked.`);
  } finally {
    sending.delete(key);
  }
}

// ── How a linked item looks, and where it leads ──────────────────────────────

export type TaskChip = { label: string; title: string; look: 'ok' | 'late' | 'missing' };

export function taskChip(id: string): TaskChip {
  const task = get(tasks).find((candidate) => candidate.id === id);
  if (!task) {
    return get(tasksLoaded)
      ? { label: 'Not in Planner', title: 'This task has been deleted from the Planner', look: 'missing' }
      : { label: 'Planner', title: 'A task in the Planner', look: 'ok' };
  }
  const late = !!task.due_date && !task.completed && task.due_date < dayString();
  return {
    label: task.due_date ? nearDay(task.due_date) : 'Planner',
    title: `${late ? 'Overdue: ' : ''}${task.title}\nClick to open it in the Planner`,
    look: late ? 'late' : 'ok',
  };
}

/** Opens a task in the Planner, with the calendar on the day it's due. */
export async function openTask(id: string) {
  await ensureTasksLoaded();
  const task = get(tasks).find((candidate) => candidate.id === id);
  if (!task) throw new Error('That task has been deleted from the Planner.');
  if (task.due_date) dayToShow.set(task.due_date);
  taskToOpen.set(id);
  currentView.set('planner');
}

export function openPlannerDay(day: string) {
  calendarView.set('day');
  dayToShow.set(day);
  currentView.set('planner');
}
