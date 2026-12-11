<script lang="ts">
  import { layoutGanttBars, visibleGanttItems } from '$lib/stores/ganttCalendarStore';
  import GanttCalendarBar from './GanttCalendarBar.svelte';

  // Gantt items last days or weeks, so views laid out by the hour show them along the top.
  let { days, gutter = 52 }: { days: Date[]; gutter?: number } = $props();

  const fmt = (d: Date) =>
    `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`;

  const layout = $derived(layoutGanttBars($visibleGanttItems, days.map(fmt)));
</script>

{#if layout.bars.length}
  <div class="strip">
    <div class="label" style:width="{gutter}px">Gantt</div>
    <div class="lanes" style:--days={days.length}>
      {#each layout.bars as bar (bar.item.kind + bar.item.id)}
        <GanttCalendarBar {bar} row={bar.lane + 1} />
      {/each}
    </div>
  </div>
{/if}

<style>
  .strip {
    display: flex;
    flex-shrink: 0;
    border-bottom: 1px solid var(--border);
    background: var(--bg-panel);
  }

  .label {
    display: flex;
    flex-shrink: 0;
    align-items: center;
    justify-content: flex-end;
    box-sizing: border-box;
    padding-right: 6px;
    color: var(--text-muted);
    font-size: 0.62rem;
    text-transform: uppercase;
  }

  /* Room for four rows. Any more scroll, with no scrollbar to push the days out of line with the columns below. */
  .lanes {
    flex: 1;
    display: grid;
    grid-template-columns: repeat(var(--days), minmax(0, 1fr));
    grid-auto-rows: 18px;
    gap: 2px 0;
    min-width: 0;
    max-height: 84px;
    padding: 3px 0;
    overflow-y: auto;
    scrollbar-width: none;
  }
</style>
