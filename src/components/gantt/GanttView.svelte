<script lang="ts">
  import { currentProject, loadProjectData } from '$lib/stores/ganttStore';
  import { registerToolCommands } from '$lib/stores/commandStore';
  import ProjectSelector from './ProjectSelector.svelte';
  import GanttChart from './GanttChart.svelte';
  import ProjectModal from './ProjectModal.svelte';

  let creating = $state(false);

  $effect(() =>
    registerToolCommands('gantt', [
      { id: 'gantt:new', title: 'New Gantt project', group: 'Gantt Chart', keywords: 'create timeline', anywhere: true, run: () => { creating = true; } },
    ]),
  );
</script>

<ProjectModal open={creating} onclose={() => (creating = false)} onsaved={(project) => loadProjectData(project.id)} />

<div class="gantt-view">
  {#if $currentProject}
    <GanttChart />
  {:else}
    <ProjectSelector />
  {/if}
</div>

<style>
  .gantt-view {
    width: 100%;
    height: 100%;
    overflow: hidden;
    background: var(--bg-main);
  }
</style>
