<script lang="ts">
  import { activeProject, mainFolder, projects } from '$lib/stores/projectStore';
  import { projectEditor, switchProject } from '$lib/projects/switchProject';
  import { goTo } from '$lib/commands/goTo';

  let open = $state(false);
  let root = $state<HTMLElement>();

  function pick(id: string | null) {
    open = false;
    switchProject(id);
  }

  function edit(id: string) {
    open = false;
    projectEditor.set({ mode: 'edit', id });
  }

  function onWindowPointerDown(e: PointerEvent) {
    if (open && root && !root.contains(e.target as Node)) open = false;
  }

  function onWindowKeydown(e: KeyboardEvent) {
    if (open && e.key === 'Escape') open = false;
  }
</script>

<svelte:window onpointerdown={onWindowPointerDown} onkeydown={onWindowKeydown} />

<div class="project-switcher" bind:this={root}>
  <button
    class="current"
    class:none={!$activeProject}
    onclick={() => (open = !open)}
    aria-expanded={open}
    aria-haspopup="menu"
    title={$activeProject ? `Project: ${$activeProject.name}` : 'Projects'}
  >
    <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true">
      <rect x="3" y="3" width="7" height="7" rx="1"></rect>
      <rect x="14" y="3" width="7" height="7" rx="1"></rect>
      <rect x="3" y="14" width="7" height="7" rx="1"></rect>
      <rect x="14" y="14" width="7" height="7" rx="1"></rect>
    </svg>
    <span class="name">{$activeProject?.name ?? 'No project'}</span>
    <span class="caret" aria-hidden="true">▾</span>
  </button>

  {#if open}
    <div class="menu" role="menu">
      {#each $projects as project (project.id)}
        {@const on = project.id === $activeProject?.id}
        {@const folder = mainFolder(project)}
        <div class="row" class:on>
          <button class="pick" role="menuitemradio" aria-checked={on} onclick={() => pick(project.id)}>
            <span class="check" aria-hidden="true">{on ? '✓' : ''}</span>
            <span class="text">
              <span class="project-name">{project.name}</span>
              <span class="folder">{folder ?? 'No folder linked'}</span>
            </span>
          </button>
          <button class="small" onclick={() => edit(project.id)} title="Change the project" aria-label="Change {project.name}">✎</button>
        </div>
      {:else}
        <p class="empty">No projects yet. A project ties together the folders, charts, notes, snippets, databases, containers and log files of something you work on.</p>
      {/each}

      <div class="divider"></div>
      <button
        class="action"
        role="menuitem"
        onclick={() => {
          open = false;
          goTo('project');
        }}>{$activeProject ? `Everything in ${$activeProject.name}` : 'Project page'}</button
      >
      {#if $activeProject}
        <button class="action" role="menuitem" onclick={() => pick(null)}>Leave {$activeProject.name}</button>
      {/if}
      <button
        class="action"
        role="menuitem"
        onclick={() => {
          open = false;
          projectEditor.set({ mode: 'new' });
        }}>New project…</button
      >
    </div>
  {/if}
</div>

<style>
  .project-switcher {
    position: relative;
    display: flex;
    align-items: center;
    -webkit-app-region: no-drag;
  }
  button {
    font: inherit;
    cursor: pointer;
  }
  .current {
    display: flex;
    align-items: center;
    gap: 6px;
    max-width: 220px;
    padding: 3px 8px;
    border: 1px solid var(--border);
    border-radius: 4px;
    background: var(--bg-input);
    color: var(--text-main);
    font-size: 12px;
  }
  .current:hover {
    border-color: var(--border-focus);
  }
  .current.none {
    color: var(--text-muted);
  }
  .name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .caret {
    font-size: 10px;
    color: var(--text-muted);
  }

  .menu {
    position: absolute;
    top: calc(100% + 6px);
    right: 0;
    z-index: 100;
    width: 320px;
    max-height: 420px;
    overflow-y: auto;
    padding: 4px;
    background: var(--bg-panel);
    border: 1px solid var(--border);
    border-radius: 6px;
    box-shadow: 0 8px 24px rgba(0, 0, 0, 0.4);
  }
  .row {
    display: flex;
    align-items: center;
    border-radius: 4px;
  }
  .row:hover {
    background: var(--hover-bg);
  }
  .row.on {
    background: var(--selection);
  }
  .pick {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 5px 6px;
    border: none;
    background: transparent;
    color: var(--text-main);
    text-align: left;
  }
  .check {
    width: 12px;
    flex-shrink: 0;
    color: var(--border-focus);
  }
  .text {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }
  .project-name {
    font-size: 13px;
    font-weight: 600;
  }
  .folder {
    font-size: 11px;
    color: var(--text-muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .small {
    flex-shrink: 0;
    width: 26px;
    height: 26px;
    border: none;
    border-radius: 4px;
    background: transparent;
    color: var(--text-muted);
    opacity: 0;
  }
  .row:hover .small,
  .small:focus-visible {
    opacity: 1;
  }
  .small:hover {
    color: var(--text-main);
    background: var(--hover-bg);
  }
  .empty {
    margin: 0;
    padding: 8px;
    font-size: 12px;
    color: var(--text-muted);
  }
  .divider {
    height: 1px;
    margin: 4px 0;
    background: var(--border);
  }
  .action {
    width: 100%;
    padding: 6px 8px;
    border: none;
    border-radius: 4px;
    background: transparent;
    color: var(--text-main);
    font-size: 12px;
    text-align: left;
  }
  .action:hover {
    background: var(--hover-bg);
  }
</style>
