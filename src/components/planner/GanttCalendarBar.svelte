<script lang="ts">
  import { ganttItemDates, openGanttItem, type GanttBar } from '$lib/stores/ganttCalendarStore';
  import { textOnColor } from '$lib/themes/themeModel';

  let { bar, row, top = 0 }: {
    bar: GanttBar;
    /** The grid row it goes in, counting from 1. */
    row: number;
    /** How far below the top of that row. */
    top?: number;
  } = $props();

  const item = $derived(bar.item);
  const done = $derived(item.kind === 'task' && item.progress >= 100);
  const progress = $derived(item.kind === 'task' && item.progress > 0 ? `\n${item.progress}% done` : '');

  function open() {
    openGanttItem(item).catch((e) => console.error('Could not open the Gantt chart:', e));
  }
</script>

<button
  class="bar"
  class:done
  class:milestone={item.kind === 'milestone'}
  class:from-before={bar.continuesBefore}
  class:to-after={bar.continuesAfter}
  style:grid-row={row}
  style:grid-column="{bar.from + 1} / {bar.to + 2}"
  style:margin-top="{top}px"
  style:background={item.kind === 'task' ? item.color : undefined}
  style:color={item.kind === 'task' ? textOnColor(item.color) : undefined}
  style:--item-color={item.color}
  title="{item.title} ({item.project_name})&#10;{ganttItemDates(item)}{progress}&#10;Click to open in the Gantt chart"
  onclick={open}
>
  {#if item.kind === 'milestone'}<span class="diamond" aria-hidden="true"></span>{/if}
  <span class="name">{item.title}</span>
  <span class="project">{item.project_name}</span>
</button>

<style>
  .bar {
    display: flex;
    gap: 5px;
    align-items: center;
    align-self: start;
    box-sizing: border-box;
    min-width: 0;
    height: 18px;
    margin-right: 3px;
    margin-left: 3px;
    padding: 0 6px;
    overflow: hidden;
    border: none;
    border-radius: 3px;
    font-family: inherit;
    font-size: 0.68rem;
    font-weight: 500;
    text-align: left;
    white-space: nowrap;
    cursor: pointer;
    pointer-events: auto;
  }

  .bar:hover { filter: brightness(1.12); }

  .bar.from-before {
    margin-left: 0;
    border-top-left-radius: 0;
    border-bottom-left-radius: 0;
  }

  .bar.to-after {
    margin-right: 0;
    border-top-right-radius: 0;
    border-bottom-right-radius: 0;
  }

  /* A point in time, so it's marked rather than filled in like something that takes days. */
  .bar.milestone {
    background: var(--bg-panel);
    box-shadow: inset 0 0 0 1px var(--item-color);
    color: var(--text-main);
  }

  .bar.done { opacity: 0.45; }

  .diamond {
    flex: none;
    width: 7px;
    height: 7px;
    background: var(--item-color);
    transform: rotate(45deg);
  }

  .name {
    flex: 0 1 auto;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .project {
    flex: 1 1 0;
    min-width: 0;
    overflow: hidden;
    opacity: 0.7;
    text-overflow: ellipsis;
  }
</style>
