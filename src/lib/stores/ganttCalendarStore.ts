// Gantt tasks and milestones as the Planner's calendar shows them. Nothing is copied: the
// dates live in the Gantt chart, and they're read from there each time the calendar is opened.
import { derived, writable } from 'svelte/store';
import { invoke } from '@tauri-apps/api/core';
import { loadProjectData, selectedTaskId } from '$lib/stores/ganttStore';
import { currentView } from '$lib/stores/viewStore';

const HIDDEN_KEY = 'planner-hidden-gantt-projects';

/** Matches GanttCalendarItem in src-tauri/src/gantt_commands.rs */
export interface GanttCalendarItem {
  kind: 'task' | 'milestone';
  id: string;
  project_id: string;
  project_name: string;
  title: string;
  start_date: string;
  end_date: string;
  color: string;
  progress: number;
}

export interface GanttBar {
  item: GanttCalendarItem;
  /** The first and last of the given days it covers, counting from 0. */
  from: number;
  to: number;
  lane: number;
  /** It carries on past the first or last of the given days. */
  continuesBefore: boolean;
  continuesAfter: boolean;
}

export interface GanttBarLayout {
  bars: GanttBar[];
  /** How many lanes are in use. */
  lanes: number;
  /** For each day, how many items had no lane left to go in. */
  hidden: number[];
}

const ganttCalendarItems = writable<GanttCalendarItem[]>([]);

function readHidden(): Set<string> {
  try {
    return new Set(JSON.parse(localStorage.getItem(HIDDEN_KEY) ?? '[]'));
  } catch {
    return new Set();
  }
}

/** Projects left off the calendar. A new project shows until it's turned off. */
export const hiddenGanttProjects = writable<Set<string>>(readHidden());

export function setGanttProjectShown(id: string, shown: boolean) {
  hiddenGanttProjects.update((hidden) => {
    const next = new Set(hidden);
    if (shown) next.delete(id);
    else next.add(id);
    localStorage.setItem(HIDDEN_KEY, JSON.stringify([...next]));
    return next;
  });
}

export const visibleGanttItems = derived([ganttCalendarItems, hiddenGanttProjects], ([$items, $hidden]) =>
  $items.filter((item) => !$hidden.has(item.project_id)),
);

export const fetchGanttItems = (startDate: string, endDate: string) =>
  invoke<GanttCalendarItem[]>('get_gantt_calendar_items', { startDate, endDate });

let latestLoad = 0;

export async function loadGanttCalendar(startDate: string, endDate: string) {
  const load = ++latestLoad;
  const items = await fetchGanttItems(startDate, endDate);
  // An older answer arriving late must not replace a newer one.
  if (load === latestLoad) ganttCalendarItems.set(items);
}

export const ganttItemsOn = (items: GanttCalendarItem[], day: string) =>
  items.filter((item) => item.start_date <= day && item.end_date >= day);

/**
 * Stack items into lanes across a run of consecutive days ("YYYY-MM-DD"), longest first
 * among those starting together, so that long bars stay straight.
 */
export function layoutGanttBars(items: GanttCalendarItem[], days: string[], maxLanes = Infinity): GanttBarLayout {
  const first = days[0];
  const last = days[days.length - 1];
  const inView = items
    .filter((item) => item.start_date <= last && item.end_date >= first)
    .sort(
      (a, b) =>
        a.start_date.localeCompare(b.start_date) || b.end_date.localeCompare(a.end_date) || a.title.localeCompare(b.title),
    );

  const laneEnds: number[] = [];
  const bars: GanttBar[] = [];
  const hidden = days.map(() => 0);

  for (const item of inView) {
    const continuesBefore = item.start_date < first;
    const continuesAfter = item.end_date > last;
    const from = continuesBefore ? 0 : days.indexOf(item.start_date);
    const to = continuesAfter ? days.length - 1 : days.indexOf(item.end_date);

    let lane = laneEnds.findIndex((end) => end < from);
    if (lane < 0) lane = laneEnds.length;
    if (lane >= maxLanes) {
      for (let day = from; day <= to; day++) hidden[day]++;
      continue;
    }
    laneEnds[lane] = to;
    bars.push({ item, from, to, lane, continuesBefore, continuesAfter });
  }
  return { bars, lanes: laneEnds.length, hidden };
}

const shortDate = (date: string) =>
  new Date(`${date}T00:00:00`).toLocaleDateString(undefined, { month: 'short', day: 'numeric' });

/** When an item happens, in words. */
export function ganttItemDates(item: GanttCalendarItem): string {
  if (item.start_date === item.end_date) return shortDate(item.start_date);
  return `${shortDate(item.start_date)} – ${shortDate(item.end_date)}`;
}

/** An item the chart has been asked to bring into view. The chart takes it from here. */
export const ganttFocus = writable<{ date: string; taskId: string | null; milestoneId: string | null } | null>(null);

export async function openGanttItem(item: GanttCalendarItem) {
  currentView.set('gantt');
  await loadProjectData(item.project_id);
  const isTask = item.kind === 'task';
  selectedTaskId.set(isTask ? item.id : null);
  ganttFocus.set({ date: item.start_date, taskId: isTask ? item.id : null, milestoneId: isTask ? null : item.id });
}
