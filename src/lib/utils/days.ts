// Days as the Planner and the Gantt Chart write them: "2026-12-11", in local time.

const pad = (n: number) => String(n).padStart(2, '0');

export const dayString = (date = new Date()) => `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}`;

/** Midnight at the start of the day. */
export const dayDate = (day: string) => new Date(`${day}T00:00:00`);

/** Whether some text is a real day, so that 2026-02-31 isn't one. */
export function isDay(text: string): boolean {
  if (!/^\d{4}-\d{2}-\d{2}$/.test(text)) return false;
  const date = dayDate(text);
  return !Number.isNaN(date.getTime()) && dayString(date) === text;
}

export function addDays(day: string, count: number): string {
  const date = dayDate(day);
  date.setDate(date.getDate() + count);
  return dayString(date);
}

/** How many days later `to` is. Rounded, as a day can have 23 or 25 hours. */
export const daysBetween = (from: string, to: string) => Math.round((dayDate(to).getTime() - dayDate(from).getTime()) / 86_400_000);

/** Like "Friday, December 11, 2026". */
export const longDay = (day: string) =>
  dayDate(day).toLocaleDateString(undefined, { weekday: 'long', month: 'long', day: 'numeric', year: 'numeric' });

/** Like "Fri, Dec 11". */
export const tabDay = (day: string) => dayDate(day).toLocaleDateString(undefined, { weekday: 'short', month: 'short', day: 'numeric' });

/** Like "Dec 11", or a word for the days around today. */
export function nearDay(day: string, today = dayString()): string {
  const away = daysBetween(today, day);
  if (away === 0) return 'Today';
  if (away === 1) return 'Tomorrow';
  if (away === -1) return 'Yesterday';
  const sameYear = day.slice(0, 4) === today.slice(0, 4);
  return dayDate(day).toLocaleDateString(undefined, { month: 'short', day: 'numeric', year: sameYear ? undefined : 'numeric' });
}

/** The weeks a month is drawn with, from Sunday, including the days around it. */
export function monthWeeks(year: number, month: number): string[][] {
  const first = new Date(year, month, 1);
  let day = addDays(dayString(first), -first.getDay());
  const last = dayString(new Date(year, month + 1, 0));
  const weeks: string[][] = [];
  while (day <= last) {
    weeks.push(Array.from({ length: 7 }, (_, i) => addDays(day, i)));
    day = addDays(day, 7);
  }
  return weeks;
}
