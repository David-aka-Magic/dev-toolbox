<script lang="ts">
  // A day's plans beside its note: events and tasks from the Planner, and Gantt work.
  // Nothing here is kept in the note, so it's always how things are now.
  import { dailyNotes, openDay, pickedDay, today } from '$lib/stores/dailyNoteStore';
  import {
    fetchGanttItems, hiddenGanttProjects, openGanttItem, type GanttCalendarItem,
  } from '$lib/stores/ganttCalendarStore';
  import { fetchEvents, plannerChanged, tasks, toggleTask, type Event as PlannerEvent, type Task } from '$lib/stores/plannerStore';
  import { openNote, vaultNotes } from '$lib/stores/vaultStore';
  import { addPlannerTask, addTasksToDay, ensureTasksLoaded, openPlannerDay, openTask } from '$lib/stores/vaultTaskLinks';
  import { dayDate, daysBetween, longDay, monthWeeks, nearDay } from '$lib/utils/days';
  import { linkedItems } from '$lib/utils/taskLinks';

  let { active = false, attempt }: { active?: boolean; attempt: (work: () => Promise<unknown>) => void } = $props();

  const day = $derived($pickedDay ?? $today);
  const notePath = $derived($dailyNotes.get(day) ?? null);
  const linked = $derived(
    new Map(linkedItems($vaultNotes.find((note) => note.path === notePath)?.content ?? '').map((item) => [item.id, item.line])),
  );

  // ── The calendar ──────────────────────────────────────────────────────────

  let month = $state('');
  $effect(() => {
    month = day.slice(0, 7);
  });
  const weeks = $derived(month ? monthWeeks(Number(month.slice(0, 4)), Number(month.slice(5)) - 1) : []);
  const monthName = $derived(month ? dayDate(`${month}-01`).toLocaleDateString(undefined, { month: 'long', year: 'numeric' }) : '');

  function stepMonth(by: number) {
    const date = dayDate(`${month}-01`);
    date.setMonth(date.getMonth() + by);
    month = `${date.getFullYear()}-${String(date.getMonth() + 1).padStart(2, '0')}`;
  }

  /** Looking at a day never makes a note for it. */
  function pick(picked: string) {
    pickedDay.set(picked);
    const path = $dailyNotes.get(picked);
    if (path) attempt(() => openNote(path, null, 'tab'));
  }

  // ── The day's plans ───────────────────────────────────────────────────────

  let events = $state<PlannerEvent[]>([]);
  let ganttItems = $state<GanttCalendarItem[]>([]);
  let loadedDay = $state('');
  let showUndated = $state(false);
  let newTask = $state('');
  let latest = 0;

  // Asked again each time the Vault comes back on screen, as the plans may have
  // changed, and when they came from another computer.
  $effect(() => {
    void $plannerChanged;
    if (!active) return;
    const wanted = day;
    const load = ++latest;
    attempt(async () => {
      const [foundEvents, foundItems] = await Promise.all([
        fetchEvents(wanted, wanted), fetchGanttItems(wanted, wanted), ensureTasksLoaded(),
      ]);
      // An older answer arriving late must not replace a newer one.
      if (load !== latest) return;
      events = foundEvents.sort((a, b) => Number(b.all_day) - Number(a.all_day) || a.start_time.localeCompare(b.start_time));
      ganttItems = foundItems;
      loadedDay = wanted;
    });
  });

  const ready = $derived(loadedDay === day);
  const shownGantt = $derived(ganttItems.filter((item) => !$hiddenGanttProjects.has(item.project_id)));
  const byOrder = (a: Task, b: Task) => Number(a.completed) - Number(b.completed) || a.sort_order - b.sort_order;
  const due = $derived($tasks.filter((task) => task.due_date === day).sort(byOrder));
  const late = $derived(
    day === $today
      ? $tasks.filter((task) => !task.completed && task.due_date && task.due_date < day).sort((a, b) => a.due_date!.localeCompare(b.due_date!))
      : [],
  );
  const undated = $derived($tasks.filter((task) => !task.completed && !task.due_date).sort(byOrder));
  const addable = $derived([...late, ...due].filter((task) => !task.completed && !linked.has(task.id)));

  function time(stamp: string): string {
    return new Date(`${day}T${stamp.slice(11, 16)}`).toLocaleTimeString([], { hour: 'numeric', minute: '2-digit' });
  }

  function eventTime(event: PlannerEvent): string {
    const startsBefore = event.start_time.slice(0, 10) < day;
    const endsAfter = event.end_time.slice(0, 10) > day;
    if (event.all_day || !event.start_time.includes('T') || (startsBefore && endsAfter)) return 'All day';
    if (startsBefore) return `Until ${time(event.end_time)}`;
    return endsAfter ? `From ${time(event.start_time)}` : `${time(event.start_time)} – ${time(event.end_time)}`;
  }

  function ganttWhen(item: GanttCalendarItem): string {
    if (item.kind === 'milestone') return 'Milestone';
    if (item.progress >= 100) return 'Finished';
    const length = daysBetween(item.start_date, item.end_date) + 1;
    const when = length === 1 ? 'This day only' : item.end_date === day ? `Last day of ${length}` : `Day ${daysBetween(item.start_date, day) + 1} of ${length}`;
    return item.progress > 0 ? `${when}, ${item.progress}% done` : when;
  }

  function addTask(e: SubmitEvent) {
    e.preventDefault();
    const title = newTask.trim();
    if (!title) return;
    newTask = '';
    attempt(async () => {
      try {
        await ensureTasksLoaded();
        await addPlannerTask(title, day);
      } catch (error) {
        newTask ||= title;
        throw error;
      }
    });
  }
</script>

{#snippet taskRow(task: Task, when: string)}
  <div class="task" class:done={task.completed}>
    <input type="checkbox" checked={task.completed} aria-label="Done: {task.title}" onclick={(e) => { e.preventDefault(); attempt(() => toggleTask(task.id)); }} />
    <button class="words" title={`${task.title}\nOpen in the Planner`} onclick={() => attempt(() => openTask(task.id))}>
      {task.title}
      {#if when}<span class="when" class:late={task.due_date && task.due_date < $today && !task.completed}>{when}</span>{/if}
    </button>
    {#if linked.has(task.id)}
      <button class="add" title="Go to it in the note" onclick={() => attempt(() => openNote(notePath!, linked.get(task.id), 'tab'))}>In note</button>
    {:else}
      <button class="add" title="Add to this day's note" aria-label="Add {task.title} to the note" onclick={() => attempt(() => addTasksToDay([task], day))}>Add</button>
    {/if}
  </div>
{/snippet}

<div class="day">
  <div class="month">
    <button class="step" aria-label="Previous month" onclick={() => stepMonth(-1)}>‹</button>
    <span>{monthName}</span>
    <button class="step" aria-label="Next month" onclick={() => stepMonth(1)}>›</button>
  </div>
  <div class="grid">
    {#each ['S', 'M', 'T', 'W', 'T', 'F', 'S'] as letter}<span class="letter">{letter}</span>{/each}
    {#each weeks.flat() as date (date)}
      <button
        class="date"
        class:other={date.slice(0, 7) !== month}
        class:today={date === $today}
        class:picked={date === day}
        class:has-note={$dailyNotes.has(date)}
        aria-label="{longDay(date)}{$dailyNotes.has(date) ? ', has a note' : ''}"
        aria-pressed={date === day}
        onclick={() => pick(date)}
      >{Number(date.slice(8))}</button>
    {/each}
  </div>

  <div class="head">
    <button class="name" title="Open this day in the Planner" onclick={() => openPlannerDay(day)}>{longDay(day)}</button>
    {#if !notePath}
      <button class="write" onclick={() => attempt(() => openDay(day))}>{day === $today ? "Start today's note" : 'Start a note for this day'}</button>
    {/if}
  </div>

  {#if ready}
    <h4>Events</h4>
    {#each events as event (event.id)}
      <button class="plan" title={`${event.title}\nOpen in the Planner`} onclick={() => openPlannerDay(day)}>
        <span class="dot" style:background={event.color}></span>
        <span class="words">{event.title}<span class="when">{eventTime(event)}</span></span>
      </button>
    {:else}
      <p class="none">No events.</p>
    {/each}

    <h4>
      Tasks
      {#if addable.length > 1}
        <button class="add" title="Add the unfinished ones to this day's note" onclick={() => attempt(() => addTasksToDay(addable, day))}>Add all to note</button>
      {/if}
    </h4>
    {#each late as task (task.id)}{@render taskRow(task, `Due ${nearDay(task.due_date!, $today)}`)}{/each}
    {#each due as task (task.id)}{@render taskRow(task, task.due_time ? time(`${day}T${task.due_time}`) : '')}{/each}
    {#if !late.length && !due.length}<p class="none">No tasks due.</p>{/if}
    <form onsubmit={addTask}>
      <input class="new" bind:value={newTask} placeholder="Add a task for this day" aria-label="Add a task for this day" spellcheck="false" />
    </form>
    {#if undated.length}
      <button class="more" aria-expanded={showUndated} onclick={() => (showUndated = !showUndated)}>
        {showUndated ? 'Hide' : 'Show'} tasks with no date ({undated.length})
      </button>
      {#if showUndated}
        {#each undated as task (task.id)}{@render taskRow(task, '')}{/each}
      {/if}
    {/if}

    <h4>Gantt</h4>
    {#each shownGantt as item (item.id)}
      <button class="plan" class:done={item.progress >= 100} title={`${item.project_name}: ${item.title}\nOpen in the chart`} onclick={() => attempt(() => openGanttItem(item))}>
        <span class="dot" class:milestone={item.kind === 'milestone'} style:background={item.color}></span>
        <span class="words">{item.title}<span class="when">{item.project_name} · {ganttWhen(item)}</span></span>
      </button>
    {:else}
      <p class="none">No Gantt work on this day.</p>
    {/each}
  {/if}
</div>

<style>
  .day { padding: 2px 10px 0; font-size: 12px; }
  button { padding: 0; background: none; border: none; color: var(--text-main); font-size: 12px; font-family: inherit; text-align: left; cursor: pointer; }
  .month { display: flex; align-items: center; justify-content: space-between; font-weight: 600; }
  .step { width: 26px; height: 24px; border-radius: 4px; font-size: 16px; text-align: center; color: var(--text-muted); }
  .step:hover { background: var(--hover-bg); color: var(--text-main); }
  .grid { display: grid; grid-template-columns: repeat(7, 1fr); gap: 1px; margin-top: 2px; text-align: center; }
  .letter { color: var(--text-muted); font-size: 10px; line-height: 18px; }
  .date { position: relative; height: 26px; border-radius: 4px; text-align: center; font-variant-numeric: tabular-nums; }
  .date:hover { background: var(--hover-bg); }
  .date.other { color: var(--text-muted); opacity: 0.6; }
  .date.today { color: var(--border-focus); font-weight: 700; }
  .date.picked { background: var(--border-focus); color: var(--accent-text); opacity: 1; }
  /* The dot under a day that has a note. */
  .date.has-note::after {
    content: '';
    position: absolute;
    left: calc(50% - 2px);
    bottom: 2px;
    width: 4px;
    height: 4px;
    border-radius: 50%;
    background: currentColor;
  }
  .head { margin-top: 10px; padding-top: 10px; border-top: 1px solid var(--border); }
  .name { font-size: 13px; font-weight: 600; }
  .name:hover { text-decoration: underline; }
  .write {
    display: block;
    width: 100%;
    margin-top: 8px;
    padding: 5px 8px;
    background: var(--bg-input);
    border: 1px solid var(--border);
    border-radius: 4px;
    text-align: center;
  }
  .write:hover { border-color: var(--border-focus); }
  h4 { display: flex; align-items: center; justify-content: space-between; margin: 14px 0 4px; font-size: 11px; font-weight: 600; color: var(--text-muted); }
  .none { margin: 0; padding: 2px 0; color: var(--text-muted); }
  .plan, .task { display: flex; align-items: flex-start; gap: 7px; width: 100%; padding: 3px 0; line-height: 1.35; }
  .words { flex: 1; min-width: 0; overflow-wrap: anywhere; }
  .plan:hover .words, .task .words:hover { text-decoration: underline; }
  .when { display: block; color: var(--text-muted); font-size: 11px; }
  .when.late { color: #f87171; }
  .dot { flex: none; width: 8px; height: 8px; margin-top: 4px; border-radius: 50%; }
  .dot.milestone { border-radius: 1px; transform: rotate(45deg); }
  .task input { flex: none; margin: 1px 0 0; cursor: pointer; accent-color: var(--border-focus); }
  .done .words { color: var(--text-muted); }
  .task.done .words { text-decoration: line-through; }
  .add { flex: none; color: var(--border-focus); font-size: 11px; font-weight: 400; line-height: 1.5; }
  .add:hover { text-decoration: underline; }
  .new {
    width: 100%;
    box-sizing: border-box;
    margin-top: 4px;
    padding: 4px 7px;
    background: var(--bg-input);
    border: 1px solid var(--border);
    border-radius: 4px;
    color: var(--text-main);
    font-size: 12px;
    outline: none;
  }
  .new:focus { border-color: var(--border-focus); }
  .more { margin-top: 6px; color: var(--text-muted); font-size: 11px; }
  .more:hover { color: var(--text-main); }
</style>
