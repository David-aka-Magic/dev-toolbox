<script module lang="ts">
  /** Every section of the settings page, in page order. */
  export const SETTINGS_SECTIONS = [
    { id: 'general', label: 'General' },
    { id: 'themes', label: 'Themes' },
    { id: 'toolbar', label: 'Toolbar' },
    { id: 'terminal', label: 'Terminal' },
    { id: 'files', label: 'File Manager' },
    { id: 'editor', label: 'Editor' },
    { id: 'api', label: 'API Tester' },
    { id: 'planner', label: 'Planner' },
    { id: 'time', label: 'Time Tracker' },
    { id: 'vault', label: 'Vault' },
    { id: 'notes', label: 'Sticky Notes' },
    { id: 'gantt', label: 'Gantt Chart' },
    { id: 'team', label: 'Team Server' },
    { id: 'data', label: 'Backups' },
  ];
</script>

<script lang="ts">
  export let onSelect: (id: string) => void = () => {};
  export let activeSection: string = 'general';

  /** Scrolling through the settings shouldn't leave the highlighted section out of view. */
  function keepInView(node: HTMLElement, active: boolean) {
    const update = (isActive: boolean) => {
      if (isActive) node.scrollIntoView({ block: 'nearest' });
    };
    update(active);
    return { update };
  }

  function handleClick(id: string) {
    activeSection = id;
    onSelect(id);
  }
</script>

<div class="sidebar">
  {#each SETTINGS_SECTIONS as section}
    <button 
      class:active={activeSection === section.id}
      use:keepInView={activeSection === section.id}
      on:click={() => handleClick(section.id)}
    >
      <span class="label">{section.label}</span>
    </button>
  {/each}
</div>

<style>
  .sidebar {
    box-sizing: border-box;
    width: 100%;
    padding: 10px 0;
    user-select: none;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  button {
    background: transparent;
    border: none;
    text-align: left;
    flex-shrink: 0;
    padding: 9px 18px;
    cursor: pointer;
    color: var(--text-muted);
    font-size: 0.9rem;
    border-left: 3px solid transparent;
    transition: all 0.2s;
  }

  button:hover {
    background: var(--hover-bg);
    color: var(--text-main);
  }

  button.active {
    background: var(--hover-bg);
    color: var(--text-main);
    border-left-color: var(--border-focus);
  }
</style>