<script lang="ts">
  // A small, read-only look at a linked Gantt chart: its tasks as bars, how far along they
  // are and where today is. Clicking it opens the chart in the Gantt tool.
  import { invoke } from '@tauri-apps/api/core';
  import Tile from '../Tile.svelte';
  import LinkPicker from '../LinkPicker.svelte';
  import type { TileChrome } from '$lib/projects/projectLayout';
  import { activeProject, linksOf, unlinkFromProject } from '$lib/stores/projectStore';
  import { linkSections, openLinked } from '$lib/projects/projectItems';
  import type { GanttProjectDetail } from '$lib/stores/ganttStore';

  let { tile, active }: { tile: TileChrome; active: boolean } = $props();

  const charts = $derived(linksOf($activeProject, 'gantt'));
  const names = $derived(new Map(($linkSections.find((s) => s.kind === 'gantt')?.options ?? []).map((o) => [o.target, o.name])));
  let picked = $state<string | null>(null);
  const chartId = $derived(charts.find((c) => c.target === picked)?.target ?? (charts.find((c) => c.main) ?? charts[0])?.target ?? null);

  let detail = $state<GanttProjectDetail | null>(null);
  let error = $state('');

  $effect(() => {
    const id = chartId;
    if (!id || !active) return;
    error = '';
    invoke<GanttProjectDetail>('get_gantt_project', { id }).then(
      (d) => {
        if (chartId === id) detail = d;
      },
      (e) => {
        detail = null;
        error = String(e);
      },
    );
  });

  const DAY = 86_400_000;
  const day = (s: string) => Math.floor(new Date(s.slice(0, 10) + 'T00:00:00').getTime() / DAY);
  const today = Math.floor(new Date(new Date().toDateString()).getTime() / DAY);

  const chart = $derived.by(() => {
    if (!detail || detail.project.id !== chartId) return null;
    const tasks = [...detail.tasks].sort((a, b) => a.sort_order - b.sort_order);
    const days = [...tasks.flatMap((t) => [day(t.start_date), day(t.end_date)]), ...detail.milestones.map((m) => day(m.date))];
    if (!days.length) return { tasks, milestones: [], start: today, span: 1, done: 0 };
    const start = Math.min(...days);
    const span = Math.max(Math.max(...days) - start + 1, 1);
    const done = tasks.length ? Math.round(tasks.reduce((n, t) => n + t.progress, 0) / tasks.length) : 0;
    return { tasks, milestones: detail.milestones, start, span, done };
  });

  const at = (d: number) => `${((d - chart!.start) / chart!.span) * 100}%`;
  const width = (a: string, b: string) => `${Math.max(((day(b) - day(a) + 1) / chart!.span) * 100, 1.2)}%`;
  const date = (d: number) => new Date(d * DAY).toLocaleDateString(undefined, { month: 'short', day: 'numeric' });
</script>

<Tile title="Gantt" icon="gantt" count={charts.length || null} {...tile}>
  {#snippet actions()}
    {#if chartId}<button class="pt-btn" onclick={() => openLinked('gantt', chartId!)}>Open chart</button>{/if}
  {/snippet}

  {#if charts.length > 1}
    <div class="pt-tabs">
      {#each charts as c (c.id)}
        <span class="pt-row">
          <button class="pt-tab" class:on={c.target === chartId} onclick={() => (picked = c.target)}>{names.get(c.target) ?? c.label}</button>
          <button class="pt-x" onclick={() => unlinkFromProject(c.id)} aria-label="Unlink {names.get(c.target) ?? c.label}" title="Unlink">×</button>
        </span>
      {/each}
    </div>
  {:else if charts.length === 1}
    <div class="single pt-row">
      <span class="pt-name">{names.get(charts[0].target) ?? charts[0].label}</span>
      <button class="pt-x" onclick={() => unlinkFromProject(charts[0].id)} aria-label="Unlink it" title="Unlink">×</button>
    </div>
  {/if}

  {#if !chartId}
    <p class="pt-empty">No chart linked. Link one to see its tasks here, and to have it open when you go into the project.</p>
  {:else if error}
    <p class="pt-error">{error}</p>
  {:else if chart}
    {#if !chart.tasks.length}
      <p class="pt-empty">No tasks in it yet.</p>
    {:else}
      <p class="summary">
        {chart.tasks.length} task{chart.tasks.length === 1 ? '' : 's'} · {chart.done}% done · {date(chart.start)} – {date(chart.start + chart.span - 1)}
      </p>
      <button class="gantt" onclick={() => openLinked('gantt', chartId!)} title="Open it in the Gantt tool">
        {#if today >= chart.start && today < chart.start + chart.span}
          <span class="lane" aria-hidden="true"><span class="today" style:left={at(today)}></span></span>
        {/if}
        {#each chart.tasks as t (t.id)}
          <span class="task">
            <span class="label" class:child={t.parent_task_id}>{t.title}</span>
            <span class="track">
              <span class="bar" style:left={at(day(t.start_date))} style:width={width(t.start_date, t.end_date)} style:--bar={t.color || 'var(--accent)'}>
                <span class="fill" style:width="{t.progress}%"></span>
              </span>
            </span>
          </span>
        {/each}
        {#if chart.milestones.length}
          <span class="task">
            <span class="label">Milestones</span>
            <span class="track">
              {#each chart.milestones as m (m.id)}
                <span class="diamond" style:left={at(day(m.date))} style:--bar={m.color || 'var(--accent)'} title="{m.title} · {date(day(m.date))}"></span>
              {/each}
            </span>
          </span>
        {/if}
      </button>
    {/if}
  {/if}

  {#snippet footer()}
    <LinkPicker kind="gantt" />
  {/snippet}
</Tile>

<style>
  .single {
    padding: 0 0 6px 2px;
    font-size: 12.5px;
    font-weight: 500;
  }
  .single .pt-name {
    flex: 1;
  }
  .summary {
    margin: 0 0 8px;
    font-size: 11.5px;
    color: var(--text-muted);
  }
  .gantt {
    --label: min(34%, 170px);
    position: relative;
    display: flex;
    flex-direction: column;
    gap: 5px;
    width: 100%;
    padding: 4px 0;
    border: none;
    background: transparent;
    color: var(--text-main);
    font: inherit;
    text-align: left;
    cursor: pointer;
  }
  .task {
    display: flex;
    align-items: center;
    gap: 8px;
    height: 16px;
  }
  .label {
    flex: 0 0 var(--label);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: 11.5px;
  }
  .label.child {
    padding-left: 10px;
    color: var(--text-muted);
  }
  .track {
    position: relative;
    flex: 1;
    height: 100%;
    background: repeating-linear-gradient(90deg, transparent 0 calc(14.28% - 1px), hsl(0 0% 50% / 0.08) calc(14.28% - 1px) 14.28%);
    border-radius: 3px;
  }
  .bar {
    position: absolute;
    top: 2px;
    bottom: 2px;
    border-radius: 3px;
    background: color-mix(in srgb, var(--bar) 45%, transparent);
    overflow: hidden;
  }
  .fill {
    display: block;
    height: 100%;
    background: var(--bar);
  }
  .diamond {
    position: absolute;
    top: 50%;
    width: 9px;
    height: 9px;
    background: var(--bar);
    transform: translate(-50%, -50%) rotate(45deg);
  }
  .lane {
    position: absolute;
    top: 0;
    bottom: 0;
    left: calc(var(--label) + 8px);
    right: 0;
    pointer-events: none;
    z-index: 1;
  }
  .today {
    position: absolute;
    top: 0;
    bottom: 0;
    width: 2px;
    margin-left: -1px;
    background: #f87171;
  }
</style>
