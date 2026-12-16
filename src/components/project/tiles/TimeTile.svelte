<script lang="ts">
  // The project's time: today's and this week's, everyone's and yours (on a shared project
  // teammates' time counts too), a timer for this project, and a way into the Time Tracker
  // showing just this project.
  import Tile from '../Tile.svelte';
  import type { TileChrome } from '$lib/projects/projectLayout';
  import { activeProject } from '$lib/stores/projectStore';
  import { teamStatus } from '$lib/stores/teamServerStore';
  import { showNotice } from '$lib/stores/noticeStore';
  import { goTo } from '$lib/commands/goTo';
  import {
    clock,
    duration,
    entriesVersion,
    isMine,
    lengthOf,
    loadEntries,
    now,
    runningEntry,
    startTimer,
    stopTimer,
    trackerProject,
    type TimeEntry,
  } from '$lib/stores/timeTrackerStore';

  let { tile, active }: { tile: TileChrome; active: boolean } = $props();

  let entries = $state<TimeEntry[]>([]);
  let description = $state('');

  /** Midnight at the start of the Monday of this week, and today's. */
  function starts() {
    const today = new Date();
    today.setHours(0, 0, 0, 0);
    const monday = new Date(today);
    monday.setDate(monday.getDate() - ((monday.getDay() + 6) % 7));
    return { today: today.getTime(), monday: monday.getTime() };
  }

  const id = $derived($activeProject?.id ?? null);

  async function reload(projectId: string) {
    try {
      entries = await loadEntries(starts().monday, Date.now() + 24 * 60 * 60 * 1000, projectId);
    } catch (e) {
      console.error('Could not load the project time:', e);
    }
  }

  $effect(() => {
    void $entriesVersion;
    if (active && id) reload(id);
  });

  const me = $derived($teamStatus?.user?.username);
  const totals = $derived.by(() => {
    const at = $now;
    const { today } = starts();
    const sum = { today: 0, week: 0, myToday: 0, myWeek: 0, people: new Set<string>() };
    for (const entry of entries) {
      const ms = lengthOf(entry, at);
      const mine = isMine(entry, me);
      sum.week += ms;
      if (mine) sum.myWeek += ms;
      if (entry.started_at >= today) {
        sum.today += ms;
        if (mine) sum.myToday += ms;
      }
      sum.people.add(mine ? '' : entry.by_user!);
    }
    return sum;
  });
  /** Whether anyone else has time here, so it's worth showing yours apart. */
  const shared = $derived(totals.people.size > 1 || (totals.people.size === 1 && !totals.people.has('')));

  const running = $derived($runningEntry);
  const runningHere = $derived(!!running && running.project_id === id);

  async function start() {
    if (!id) return;
    try {
      await startTimer(description, { projectId: id, projectName: null });
      description = '';
    } catch (e) {
      showNotice({ text: 'Could not start the timer:', about: String(e), failed: true });
    }
  }

  function stop() {
    stopTimer().catch((e) => showNotice({ text: 'Could not stop the timer:', about: String(e), failed: true }));
  }

  function open() {
    trackerProject.set(id);
    goTo('time');
  }
</script>

<Tile title="Time" icon="time" {...tile}>
  {#snippet actions()}
    <button class="pt-btn" onclick={open} title="Everyone's time on this project, in the Time Tracker">Open tracker</button>
  {/snippet}

  <div class="totals">
    <div class="total">
      <span class="label">Today</span>
      <span class="value">{duration(totals.today)}</span>
      {#if shared}<span class="pt-detail">{duration(totals.myToday)} yours</span>{/if}
    </div>
    <div class="total">
      <span class="label">This week</span>
      <span class="value">{duration(totals.week)}</span>
      {#if shared}<span class="pt-detail">{duration(totals.myWeek)} yours</span>{/if}
    </div>
  </div>

  <div class="timer" class:on={runningHere}>
    {#if runningHere && running}
      <span class="pulse" aria-hidden="true"></span>
      <span class="what" title={running.description}>{running.description || 'Working on it'}</span>
      <span class="clock">{clock($now - running.started_at)}</span>
      <button class="pt-btn stop" onclick={stop}>Stop</button>
    {:else}
      <input
        bind:value={description}
        placeholder={running ? 'Switch to this project…' : 'What are you working on?'}
        aria-label="What you're working on"
        onkeydown={(e) => e.key === 'Enter' && start()}
      />
      <button class="pt-btn start" onclick={start} title={running ? 'Stop the running timer and time this project' : 'Time this project'}>Start</button>
    {/if}
  </div>
</Tile>

<style>
  .totals { display: flex; gap: 20px; margin-bottom: 10px; }
  .total { display: flex; flex-direction: column; gap: 1px; }
  .label { font-size: 11px; color: var(--text-muted); text-transform: uppercase; letter-spacing: 0.04em; }
  .value { font-size: 20px; font-weight: 600; font-variant-numeric: tabular-nums; }
  .timer { display: flex; align-items: center; gap: 6px; }
  .timer input {
    flex: 1;
    min-width: 0;
    height: 26px;
    padding: 0 8px;
    border: 1px solid var(--border);
    border-radius: 4px;
    background: var(--bg-input);
    color: var(--text-main);
    font: inherit;
    font-size: 12.5px;
    outline: none;
  }
  .timer input:focus { border-color: var(--border-focus); }
  .what { flex: 1; min-width: 0; font-size: 12.5px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .clock { font-weight: 600; font-variant-numeric: tabular-nums; color: #ef4444; }
  .pulse { width: 8px; height: 8px; border-radius: 50%; background: #ef4444; flex: none; animation: pulse 1.6s ease-in-out infinite; }
  @keyframes pulse { 50% { opacity: 0.35; } }
  .pt-btn.start { background: #3b82f6; border-color: #3b82f6; color: white; }
  .pt-btn.stop { background: #ef4444; border-color: #ef4444; color: white; }
</style>
