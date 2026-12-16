<script lang="ts">
  // A week of the Time Tracker at a glance: a bar for each day, split by what the time went
  // to, and a grid of each project's (or typed name's) time on each day, with totals. Weeks
  // start on Monday. An entry counts on the day it started, as in the day list and the export.
  // With a project, it's everyone's time on that project, a row for each person.
  import { projects } from '$lib/stores/projectStore';
  import { showNotice } from '$lib/stores/noticeStore';
  import { teamStatus } from '$lib/stores/teamServerStore';
  import { duration, entriesVersion, groupOf, lengthOf, loadEntries, now, type TimeEntry } from '$lib/stores/timeTrackerStore';
  import { projectColor } from './projectColor';

  let { active = false, projectId = null }: { active?: boolean; projectId?: string | null } = $props();

  /** Midnight at the start of the Monday of the week `at` is in. */
  function mondayOf(at: Date): Date {
    const d = new Date(at);
    d.setHours(0, 0, 0, 0);
    d.setDate(d.getDate() - ((d.getDay() + 6) % 7));
    return d;
  }

  /** `days` days after `from`, counted by the calendar so clock changes don't shift it. */
  function addDays(from: Date, days: number): Date {
    const d = new Date(from);
    d.setDate(d.getDate() + days);
    return d;
  }

  let monday = $state(mondayOf(new Date()));
  let entries = $state<TimeEntry[]>([]);

  const days = $derived(Array.from({ length: 7 }, (_, i) => addDays(monday, i)));
  const nextMonday = $derived(addDays(monday, 7));
  const isThisWeek = $derived(monday.getTime() === mondayOf(new Date()).getTime());

  async function reload() {
    try {
      entries = await loadEntries(monday.getTime(), nextMonday.getTime(), projectId);
    } catch (e) {
      console.error('Could not load the week:', e);
      showNotice({ text: 'Could not load the week:', about: String(e), failed: true });
    }
  }

  $effect(() => {
    // Again whenever an entry changes, the tool is opened, or another week is picked.
    void $entriesVersion;
    void monday;
    void projectId;
    if (active) reload();
  });

  type Row = { key: string | null; name: string; perDay: number[]; total: number };

  /** Which of the week's days an entry started on: 0 for Monday, or -1 for another week. */
  function dayIndex(ms: number): number {
    for (let i = 6; i >= 0; i--) if (ms >= days[i].getTime()) return ms < nextMonday.getTime() ? i : -1;
    return -1;
  }

  const rows = $derived.by((): Row[] => {
    const at = $now;
    const byFor = new Map<string | null, Row>();
    for (const entry of entries) {
      const day = dayIndex(entry.started_at);
      if (day < 0) continue;
      const { key, name } = groupOf(entry, $projects, $teamStatus?.user?.username, !!projectId);
      let row = byFor.get(key);
      if (!row) {
        row = { key, name, perDay: Array(7).fill(0), total: 0 };
        byFor.set(key, row);
      }
      const ms = lengthOf(entry, at);
      row.perDay[day] += ms;
      row.total += ms;
    }
    return [...byFor.values()].sort((a, b) => b.total - a.total);
  });

  const dayTotals = $derived(days.map((_, i) => rows.reduce((sum, r) => sum + r.perDay[i], 0)));
  const weekTotal = $derived(dayTotals.reduce((a, b) => a + b, 0));
  /** The busiest day, which sets how tall the bars are. */
  const tallest = $derived(Math.max(...dayTotals, 1));
  const today = $derived(new Date($now).toDateString());
  const daysWorked = $derived(dayTotals.filter((ms) => ms > 0).length);

  const weekday = (d: Date) => d.toLocaleDateString([], { weekday: 'short' });
  const dayOfMonth = (d: Date) => d.toLocaleDateString([], { month: 'short', day: 'numeric' });
  const title = $derived.by(() => {
    const last = days[6];
    const sameMonth = monday.getMonth() === last.getMonth();
    const end = last.toLocaleDateString([], sameMonth ? { day: 'numeric', year: 'numeric' } : { month: 'short', day: 'numeric', year: 'numeric' });
    return `${dayOfMonth(monday)} – ${end}`;
  });
  /** A cell's time, or nothing for none, so the grid stays easy to read. */
  const cell = (ms: number) => (ms > 0 ? duration(ms) : '');
</script>

<div class="week">
  <header class="week-head">
    <div class="nav">
      <button class="nav-btn" onclick={() => (monday = addDays(monday, -7))} title="The week before" aria-label="The week before">‹</button>
      <h3>{title}</h3>
      <button class="nav-btn" onclick={() => (monday = addDays(monday, 7))} title="The week after" aria-label="The week after">›</button>
      {#if !isThisWeek}
        <button class="this-week" onclick={() => (monday = mondayOf(new Date()))}>This week</button>
      {/if}
    </div>
    <div class="week-total">
      <span class="total">{duration(weekTotal)}</span>
      {#if daysWorked > 0}
        <span class="average" title="The week's time over the days with any">{duration(weekTotal / daysWorked)} a day on {daysWorked} {daysWorked === 1 ? 'day' : 'days'}</span>
      {/if}
    </div>
  </header>

  <div class="bars" role="img" aria-label="Time on each day of the week">
    {#each days as day, i (day.getTime())}
      <div class="bar-col" class:today={day.toDateString() === today}>
        <span class="bar-total">{cell(dayTotals[i])}</span>
        <div class="bar-track">
          <div class="bar" style:height="{(dayTotals[i] / tallest) * 100}%">
            {#each rows as row (row.key)}
              {#if row.perDay[i] > 0}
                <span style:flex-grow={row.perDay[i]} style:background={projectColor(row.key)} title="{row.name}: {duration(row.perDay[i])}"></span>
              {/if}
            {/each}
          </div>
        </div>
        <span class="bar-day">{weekday(day)}</span>
        <span class="bar-date">{dayOfMonth(day)}</span>
      </div>
    {/each}
  </div>

  {#if rows.length === 0}
    <p class="empty">Nothing timed this week.</p>
  {:else}
    <div class="grid-wrap">
      <table class="grid">
        <thead>
          <tr>
            <th class="for">For</th>
            {#each days as day (day.getTime())}
              <th class:today={day.toDateString() === today}>{weekday(day)}</th>
            {/each}
            <th class="sum">Total</th>
          </tr>
        </thead>
        <tbody>
          {#each rows as row (row.key)}
            <tr>
              <td class="for">
                <div class="for-cell">
                  <span class="swatch" style:background={projectColor(row.key)}></span>
                  <span class="name" title={row.name}>{row.name}</span>
                </div>
              </td>
              {#each row.perDay as ms, i}
                <td class:today={days[i].toDateString() === today}>{cell(ms)}</td>
              {/each}
              <td class="sum">{duration(row.total)}</td>
            </tr>
          {/each}
        </tbody>
        <tfoot>
          <tr>
            <td class="for">Total</td>
            {#each dayTotals as ms, i}
              <td class:today={days[i].toDateString() === today}>{cell(ms)}</td>
            {/each}
            <td class="sum">{duration(weekTotal)}</td>
          </tr>
        </tfoot>
      </table>
    </div>
  {/if}
</div>

<style>
  .week {
    border: 1px solid var(--border);
    border-radius: 8px;
    background: var(--bg-panel);
    padding: 12px 14px 14px;
    display: flex;
    flex-direction: column;
    gap: 14px;
  }

  .week-head { display: flex; align-items: center; justify-content: space-between; gap: 12px; flex-wrap: wrap; }
  .nav { display: flex; align-items: center; gap: 6px; }
  .nav h3 { margin: 0 4px; font-size: 0.95rem; min-width: 150px; text-align: center; }
  .nav-btn,
  .this-week {
    height: 26px;
    background: var(--bg-input);
    border: 1px solid var(--border);
    border-radius: 4px;
    color: var(--text-main);
    font: inherit;
    cursor: pointer;
  }
  .nav-btn { width: 26px; font-size: 1rem; line-height: 1; }
  .this-week { padding: 0 10px; font-size: 0.8rem; margin-left: 4px; }
  .nav-btn:hover,
  .this-week:hover { border-color: var(--border-focus); }
  .week-total { display: flex; flex-direction: column; align-items: flex-end; }
  .total { font-size: 1.1rem; font-weight: 600; font-variant-numeric: tabular-nums; }
  .average { font-size: 0.75rem; color: var(--text-muted); }

  .bars { display: grid; grid-template-columns: repeat(7, 1fr); gap: 10px; }
  .bar-col { display: flex; flex-direction: column; align-items: center; gap: 4px; min-width: 0; }
  .bar-total { font-size: 0.75rem; font-weight: 600; font-variant-numeric: tabular-nums; min-height: 1em; }
  .bar-track { height: 120px; width: 100%; max-width: 56px; display: flex; align-items: flex-end; border-bottom: 1px solid var(--border); }
  .bar { width: 100%; display: flex; flex-direction: column-reverse; gap: 1px; border-radius: 3px 3px 0 0; overflow: hidden; }
  .bar span { flex-basis: 0; min-height: 2px; }
  .bar-day { font-size: 0.8rem; font-weight: 600; }
  .bar-date { font-size: 0.72rem; color: var(--text-muted); }
  .bar-col.today .bar-day { color: #3b82f6; }

  .empty { color: var(--text-muted); text-align: center; margin: 4px 0; }

  .grid-wrap { overflow-x: auto; }
  .grid { width: 100%; border-collapse: collapse; font-size: 0.85rem; font-variant-numeric: tabular-nums; }
  .grid th,
  .grid td { padding: 6px 8px; text-align: right; white-space: nowrap; border-top: 1px solid var(--border); }
  .grid th { font-size: 0.75rem; font-weight: 600; color: var(--text-muted); border-top: none; }
  .grid .for { text-align: left; max-width: 220px; }
  .for-cell { display: flex; align-items: center; gap: 6px; min-width: 0; }
  .name { overflow: hidden; text-overflow: ellipsis; }
  .grid .sum { font-weight: 600; }
  .grid .today { background: color-mix(in srgb, #3b82f6 8%, transparent); }
  .grid th.today { color: #3b82f6; }
  .grid tfoot td { font-weight: 600; border-top: 2px solid var(--border); }
  .swatch { width: 9px; height: 9px; border-radius: 2px; flex-shrink: 0; }
</style>
