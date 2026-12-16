<script lang="ts">
  import { untrack } from 'svelte';
  import { invoke } from '@tauri-apps/api/core';
  import { save } from '@tauri-apps/plugin-dialog';
  // The Time Tracker: a timer for what you're working on, and below it what you've timed,
  // a day at a time, with each day's total and how it split between your projects.
  // Opened from a project's Time tile, it shows everyone's time on that project instead,
  // split by who timed it; other people's entries can be seen but not changed.
  import { activeProjectId, projects } from '$lib/stores/projectStore';
  import { teamStatus } from '$lib/stores/teamServerStore';
  import {
    FOCUS_CHOICES,
    clock,
    continueEntry,
    deleteEntry,
    duration,
    entriesVersion,
    forLabel,
    forOf,
    forTyped,
    groupOf,
    isMine,
    lengthOf,
    loadEntries,
    now,
    projectNames,
    runningEntry,
    startTimer,
    stopTimer,
    timeOfDay,
    trackerProject,
    updateEntry,
    whoOf,
    type ForWhat,
    type TimeEntry,
  } from '$lib/stores/timeTrackerStore';
  import { showNotice } from '$lib/stores/noticeStore';
  import { projectColor } from './projectColor';
  import ProjectPicker from './ProjectPicker.svelte';
  import WeekView from './WeekView.svelte';

  let { active = false }: { active?: boolean } = $props();

  const DAY_MS = 24 * 60 * 60 * 1000;
  const DAYS_AT_A_TIME = 7;

  let description = $state('');
  /** What's typed in the project box for the next timer. */
  let projectText = $state('');
  let focusMinutes = $state<number | null>(null);
  let daysShown = $state(DAYS_AT_A_TIME);
  let entries = $state<TimeEntry[]>([]);
  let loadedOnce = $state(false);
  /** The day list or the week, as you last left it. */
  let view = $state<'days' | 'week'>(localStorage.getItem('time-tracker-view') === 'week' ? 'week' : 'days');
  $effect(() => localStorage.setItem('time-tracker-view', view));

  const me = $derived($teamStatus?.user?.username);
  /** The project whose time is shown, everyone's, or null for all of your own. */
  const only = $derived($trackerProject);
  const onlyName = $derived(only ? ($projects.find((p) => p.id === only)?.name ?? 'Removed project') : '');

  // A new timer is for the project shown, or else the project you're in, until you type
  // another. Only switching projects or stopping a timer sets it again, not the list of
  // projects changing.
  $effect(() => {
    const id = $trackerProject ?? $activeProjectId;
    if (!$runningEntry) projectText = untrack(() => $projects.find((p) => p.id === id)?.name ?? '');
  });

  const startOfDay = (ms: number) => {
    const d = new Date(ms);
    d.setHours(0, 0, 0, 0);
    return d.getTime();
  };

  async function reload() {
    const today = startOfDay(Date.now());
    const from = startOfDay(today - (daysShown - 1) * DAY_MS + DAY_MS / 2);
    try {
      entries = await loadEntries(from, today + DAY_MS * 2, only);
      loadedOnce = true;
    } catch (e) {
      report('load the entries')(e);
    }
  }

  $effect(() => {
    // Again whenever an entry changes, the tool is opened, or more days are asked for.
    void $entriesVersion;
    void daysShown;
    void only;
    if (active && view === 'days') reload();
  });

  type Split = { key: string | null; name: string; ms: number };
  type Day = { start: number; label: string; total: number; split: Split[]; entries: TimeEntry[] };

  function dayLabel(start: number): string {
    const today = startOfDay(Date.now());
    if (start === today) return 'Today';
    if (start === startOfDay(today - DAY_MS / 2)) return 'Yesterday';
    const sameYear = new Date(start).getFullYear() === new Date(today).getFullYear();
    return new Date(start).toLocaleDateString([], { weekday: 'long', month: 'short', day: 'numeric', ...(sameYear ? {} : { year: 'numeric' }) });
  }

  /** Entries by the day they started on, newest first. */
  const days = $derived.by((): Day[] => {
    const at = $now;
    const byDay = new Map<number, TimeEntry[]>();
    for (const entry of entries) {
      const start = startOfDay(entry.started_at);
      const list = byDay.get(start);
      if (list) list.push(entry);
      else byDay.set(start, [entry]);
    }
    return [...byDay]
      .sort(([a], [b]) => b - a)
      .map(([start, list]) => {
        const byFor = new Map<string | null, Split>();
        for (const entry of list) {
          const { key, name } = groupOf(entry, $projects, me, !!only);
          const part = byFor.get(key) ?? { key, name, ms: 0 };
          part.ms += lengthOf(entry, at);
          byFor.set(key, part);
        }
        const split = [...byFor.values()].sort((a, b) => b.ms - a.ms);
        return { start, label: dayLabel(start), total: split.reduce((sum, s) => sum + s.ms, 0), split, entries: list };
      });
  });

  /** For the project box: your projects, then names typed in before. */
  const suggestions = $derived([
    ...new Set([...$projects.map((p) => p.name), ...$projectNames.filter((n) => !$projects.some((p) => p.name.toLowerCase() === n.toLowerCase()))]),
  ]);
  const typedFor = (text: string): ForWhat => forTyped(text, $projects, $projectNames);

  /** What you've typed before, newest first, to pick from. */
  const recent = $derived([...new Set(entries.map((e) => e.description).filter(Boolean))].slice(0, 30));

  const report = (what: string) => (e: unknown) => {
    console.error(`Could not ${what}:`, e);
    showNotice({ text: `Could not ${what}:`, about: String(e), failed: true });
  };

  async function start() {
    try {
      await startTimer(description, typedFor(projectText), focusMinutes);
      description = '';
      focusMinutes = null;
    } catch (e) {
      report('start the timer')(e);
    }
  }

  let exporting = $state(false);

  /** Saves every entry ever timed (or everyone's on the project shown) to an Excel workbook. */
  async function exportToExcel() {
    try {
      const day = new Date().toLocaleDateString('en-CA');
      const name = only ? `Time on ${onlyName.replace(/[\\/:*?"<>|]/g, '')} ${day}.xlsx` : `Time ${day}.xlsx`;
      const path = await save({ filters: [{ name: 'Excel workbook', extensions: ['xlsx'] }], defaultPath: name });
      if (!path) return;
      exporting = true;
      const projectNames = Object.fromEntries($projects.map((p) => [p.id, p.name]));
      const count = await invoke<number>('time_export_xlsx', { path, projectNames, projectId: only });
      showNotice({ text: `Exported ${count === 1 ? '1 entry' : `${count} entries`} to`, about: path.split(/[\\/]/).pop() });
    } catch (e) {
      report('export to Excel')(e);
    } finally {
      exporting = false;
    }
  }

  function stop() {
    stopTimer().catch(report('stop the timer'));
  }

  function rename(entry: TimeEntry, value: string) {
    if (value.trim() === entry.description) return;
    updateEntry(entry.id, value, forOf(entry)).catch(report('rename the entry'));
  }

  /** Puts an entry under what was typed in its project box. */
  function moveTo(entry: TimeEntry, text: string) {
    if (text.trim() === forLabel(forOf(entry), $projects)) return;
    updateEntry(entry.id, entry.description, typedFor(text)).catch(report('change the project'));
  }

  function keydownToSave(e: KeyboardEvent) {
    const input = e.currentTarget as HTMLInputElement;
    if (e.key === 'Enter') input.blur();
    if (e.key === 'Escape') {
      input.value = input.defaultValue;
      input.blur();
    }
  }

  const running = $derived($runningEntry);
  const elapsed = $derived(running ? $now - running.started_at : 0);
  const focusLeft = $derived(running?.focus_minutes ? running.focus_minutes * 60_000 - elapsed : null);
</script>

<div class="time-view">
  <div class="timer-bar" class:running={!!running}>
    {#if running}
      <span class="pulse" aria-hidden="true"></span>
      <input
        class="what"
        value={running.description}
        placeholder="What are you working on?"
        aria-label="What you're working on"
        onkeydown={keydownToSave}
        onchange={(e) => rename(running, e.currentTarget.value)}
      />
      <div class="project">
        <ProjectPicker value={forLabel(forOf(running), $projects)} {suggestions} oncommit={(text) => moveTo(running, text)} />
      </div>
      <div class="clock-box">
        <span class="clock">{clock(elapsed)}</span>
        {#if focusLeft !== null}
          <span class="focus" class:done={focusLeft <= 0}>
            {focusLeft > 0 ? `${clock(focusLeft)} left of ${running.focus_minutes}m` : `${running.focus_minutes}m focus done`}
          </span>
        {/if}
      </div>
      <button class="btn stop" onclick={stop}>Stop</button>
    {:else}
      <input
        class="what"
        bind:value={description}
        placeholder="What are you working on?"
        aria-label="What you're working on"
        list="time-recent"
        onkeydown={(e) => e.key === 'Enter' && start()}
      />
      <datalist id="time-recent">
        {#each recent as text}<option value={text}></option>{/each}
      </datalist>
      <div class="project">
        <ProjectPicker bind:value={projectText} {suggestions} title="One of your projects, or type anything, like Cleaning" onenter={start} />
      </div>
      <select class="focus-pick" bind:value={focusMinutes} aria-label="Focus time" title="Get told when this much time is up">
        <option value={null}>No focus time</option>
        {#each FOCUS_CHOICES as m}<option value={m}>Focus {m} min</option>{/each}
      </select>
      <button class="btn start" onclick={start}>Start</button>
    {/if}
  </div>

  <div class="days">
    <div class="tools">
      <div class="switch" role="tablist" aria-label="Show">
        <button role="tab" aria-selected={view === 'days'} class:on={view === 'days'} onclick={() => (view = 'days')}>Days</button>
        <button role="tab" aria-selected={view === 'week'} class:on={view === 'week'} onclick={() => (view = 'week')}>Week</button>
      </div>
      {#if only}
        <span class="only" title="Everyone's time on this project. Close it to see all of your own.">
          <span class="swatch" style:background={projectColor(only)}></span>
          Time on <b>{onlyName}</b> · everyone
          <button class="only-x" onclick={() => trackerProject.set(null)} title="Show all of your own time" aria-label="Show all of your own time">✕</button>
        </span>
      {/if}
      <button class="btn small" onclick={exportToExcel} disabled={exporting} title={only ? "Save everyone's time on this project, with each day's and each person's totals" : "Save every entry you've timed, with each day's and each project's totals"}>
        {exporting ? 'Exporting…' : 'Export to Excel…'}
      </button>
    </div>
    {#if view === 'week'}
      <WeekView {active} projectId={only} />
    {:else}
    {#if loadedOnce && days.length === 0}
      <p class="empty">
        {only ? `Nobody has timed anything on ${onlyName} in the last ${daysShown} days.` : `Nothing timed in the last ${daysShown} days.`}
        Type what you're working on and press Start.
      </p>
    {/if}

    {#each days as day (day.start)}
      <section class="day">
        <header class="day-head">
          <h3>{day.label}</h3>
          <span class="day-total">{duration(day.total)}</span>
        </header>

        {#if day.total > 0}
          <div class="split-bar" aria-hidden="true">
            {#each day.split as part (part.key)}
              <span style:flex-grow={part.ms} style:background={projectColor(part.key)}></span>
            {/each}
          </div>
          <div class="split">
            {#each day.split as part (part.key)}
              <span class="split-item">
                <span class="swatch" style:background={projectColor(part.key)}></span>
                <span class="split-name">{part.name}</span>
                <span class="split-time">{duration(part.ms)}</span>
              </span>
            {/each}
          </div>
        {/if}

        <ul class="entries">
          {#each day.entries as entry (entry.id)}
            {@const isRunning = entry.ended_at === null}
            {@const mine = isMine(entry, me)}
            <li class="entry" class:is-running={isRunning}>
              <span class="swatch" style:background={projectColor(groupOf(entry, $projects, me, !!only).key)}></span>
              {#if !mine}
                <span class="entry-what theirs" title="{entry.by_user}'s entry, which only they can change">{entry.description || '(no description)'}</span>
                <span class="entry-who">{whoOf(entry, me)}</span>
              {:else}
              <input
                class="entry-what"
                value={entry.description}
                placeholder="(no description)"
                aria-label="What it was"
                onkeydown={keydownToSave}
                onchange={(e) => rename(entry, e.currentTarget.value)}
              />
              <div class="entry-project">
                <ProjectPicker
                  variant="row"
                  value={forLabel(forOf(entry), $projects)}
                  {suggestions}
                  placeholder="No project"
                  label="Project, or what it was for"
                  oncommit={(text) => moveTo(entry, text)}
                />
              </div>
              {/if}
              <span class="span-of-day">{timeOfDay(entry.started_at)} – {isRunning ? 'now' : timeOfDay(entry.ended_at!)}</span>
              <span class="entry-time">{isRunning ? clock(lengthOf(entry, $now)) : duration(lengthOf(entry, $now))}</span>
              {#if !isRunning}
                <button class="icon-btn" onclick={() => continueEntry(entry).catch(report('start the timer'))} title="Time this again" aria-label="Time this again">
                  <svg viewBox="0 0 24 24" width="14" height="14"><polygon points="7 4 20 12 7 20" fill="currentColor" /></svg>
                </button>
              {:else}
                <span class="icon-gap"></span>
              {/if}
              {#if mine}
                <button class="icon-btn danger" onclick={() => deleteEntry(entry).catch(report('delete the entry'))} title="Delete" aria-label="Delete">
                  <svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2"><polyline points="3 6 5 6 21 6" /><path d="M19 6l-1 14H6L5 6" /><path d="M10 11v6M14 11v6" /><path d="M9 6V4h6v2" /></svg>
                </button>
              {:else}
                <span class="icon-gap"></span>
              {/if}
            </li>
          {/each}
        </ul>
      </section>
    {/each}

    {#if loadedOnce}
      <button class="btn more" onclick={() => (daysShown += DAYS_AT_A_TIME)}>Show the {DAYS_AT_A_TIME} days before</button>
    {/if}
    {/if}
  </div>
</div>

<style>
  .time-view {
    height: 100%;
    display: flex;
    flex-direction: column;
    background: var(--bg-main);
    color: var(--text-main);
  }

  .timer-bar {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 12px 16px;
    border-bottom: 1px solid var(--border);
    background: var(--bg-panel);
  }
  .timer-bar input,
  .timer-bar select {
    height: 34px;
    background: var(--bg-input);
    border: 1px solid var(--border);
    border-radius: 5px;
    color: var(--text-main);
    font: inherit;
    font-size: 0.9rem;
    padding: 0 10px;
    outline: none;
  }
  .timer-bar input:focus,
  .timer-bar select:focus { border-color: var(--border-focus); }
  .what { flex: 1; min-width: 120px; }
  .project { width: 200px; flex-shrink: 0; }

  .pulse {
    width: 10px;
    height: 10px;
    border-radius: 50%;
    background: #ef4444;
    flex-shrink: 0;
    animation: pulse 1.6s ease-in-out infinite;
  }
  @keyframes pulse {
    50% { opacity: 0.35; }
  }

  .clock-box { display: flex; flex-direction: column; align-items: flex-end; min-width: 90px; }
  .clock { font-size: 1.3rem; font-weight: 600; font-variant-numeric: tabular-nums; }
  .focus { font-size: 0.72rem; color: var(--text-muted); font-variant-numeric: tabular-nums; }
  .focus.done { color: #10b981; }

  .btn {
    height: 34px;
    padding: 0 16px;
    border-radius: 5px;
    border: 1px solid var(--border);
    background: var(--bg-input);
    color: var(--text-main);
    font: inherit;
    font-size: 0.88rem;
    font-weight: 600;
    cursor: pointer;
  }
  .btn:hover { border-color: var(--border-focus); }
  .btn.start { background: #3b82f6; border-color: #3b82f6; color: white; }
  .btn.start:hover { background: #2563eb; }
  .btn.stop { background: #ef4444; border-color: #ef4444; color: white; }
  .btn.stop:hover { background: #dc2626; }
  .btn.small { height: 28px; padding: 0 12px; font-weight: 500; font-size: 0.82rem; }
  .btn:disabled { opacity: 0.6; cursor: default; }
  .tools { display: flex; justify-content: space-between; align-items: center; margin-bottom: -6px; }
  .switch { display: flex; border: 1px solid var(--border); border-radius: 5px; overflow: hidden; }
  .switch button {
    height: 28px;
    padding: 0 14px;
    background: var(--bg-input);
    border: none;
    color: var(--text-muted);
    font: inherit;
    font-size: 0.82rem;
    cursor: pointer;
  }
  .switch button + button { border-left: 1px solid var(--border); }
  .switch button:hover { color: var(--text-main); }
  .switch button.on { background: #3b82f6; color: white; }
  .btn.more { align-self: center; margin: 4px 0 24px; font-weight: 500; }

  .days {
    flex: 1;
    overflow-y: auto;
    padding: 16px;
    display: flex;
    flex-direction: column;
    gap: 16px;
  }
  .empty { color: var(--text-muted); text-align: center; margin-top: 40px; }

  .day {
    border: 1px solid var(--border);
    border-radius: 8px;
    background: var(--bg-panel);
    padding: 12px 14px;
  }
  .day-head { display: flex; align-items: baseline; justify-content: space-between; }
  .day-head h3 { margin: 0; font-size: 0.95rem; }
  .day-total { font-size: 1rem; font-weight: 600; font-variant-numeric: tabular-nums; }

  .split-bar {
    display: flex;
    height: 6px;
    border-radius: 3px;
    overflow: hidden;
    margin: 10px 0 8px;
    gap: 2px;
  }
  .split-bar span { flex-basis: 0; min-width: 3px; }
  .split { display: flex; flex-wrap: wrap; gap: 6px 16px; margin-bottom: 8px; }
  .split-item { display: flex; align-items: center; gap: 6px; font-size: 0.82rem; }
  .split-name { color: var(--text-muted); }
  .split-time { font-weight: 600; font-variant-numeric: tabular-nums; }

  .swatch { width: 9px; height: 9px; border-radius: 2px; flex-shrink: 0; }

  .entries { list-style: none; margin: 0; padding: 0; }
  .entry {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 4px 0;
    border-top: 1px solid var(--border);
  }
  .entry-what {
    background: transparent;
    border: 1px solid transparent;
    border-radius: 4px;
    color: var(--text-main);
    font: inherit;
    font-size: 0.88rem;
    padding: 4px 6px;
    outline: none;
  }
  .entry-what { flex: 1; min-width: 80px; }
  .entry-project { width: 170px; flex-shrink: 0; }
  .entry-what.theirs { color: var(--text-muted); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .entry-who { width: 170px; flex-shrink: 0; font-size: 0.82rem; color: var(--text-muted); padding: 0 8px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .only {
    display: flex;
    align-items: center;
    gap: 6px;
    margin-right: auto;
    margin-left: 10px;
    padding: 2px 4px 2px 10px;
    border: 1px solid var(--border);
    border-radius: 14px;
    font-size: 0.82rem;
    color: var(--text-muted);
  }
  .only b { color: var(--text-main); font-weight: 600; }
  .only-x {
    width: 20px;
    height: 20px;
    border: none;
    border-radius: 50%;
    background: transparent;
    color: var(--text-muted);
    cursor: pointer;
    font-size: 0.75rem;
  }
  .only-x:hover { background: var(--hover-bg); color: var(--text-main); }
  .entry-what:hover { border-color: var(--border); }
  .entry-what:focus { border-color: var(--border-focus); background: var(--bg-input); }
  .span-of-day { font-size: 0.8rem; color: var(--text-muted); white-space: nowrap; font-variant-numeric: tabular-nums; }
  .entry-time { min-width: 64px; text-align: right; font-weight: 600; font-size: 0.88rem; font-variant-numeric: tabular-nums; }
  .is-running .entry-time { color: #ef4444; }

  .icon-btn {
    width: 26px;
    height: 26px;
    display: flex;
    align-items: center;
    justify-content: center;
    background: transparent;
    border: none;
    border-radius: 4px;
    color: var(--text-muted);
    cursor: pointer;
  }
  .icon-btn:hover { background: var(--hover-bg); color: var(--text-main); }
  .icon-btn.danger:hover { color: #ef4444; }
  .icon-gap { width: 26px; }
</style>
