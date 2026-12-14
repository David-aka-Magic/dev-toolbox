<script lang="ts">
  // "Link…" at the bottom of a tile: what of this kind isn't in the project yet.
  import { activeProject, linkToProject, linksOf } from '$lib/stores/projectStore';
  import { linkSections, type ItemKind } from '$lib/projects/projectItems';

  let { kind, onerror }: { kind: ItemKind; onerror?: (message: string) => void } = $props();

  const section = $derived($linkSections.find((s) => s.kind === kind)!);
  const linked = $derived(linksOf($activeProject, kind));
  const free = $derived(section.options.filter((o) => !linked.some((l) => l.target === o.target)));

  async function add(select: HTMLSelectElement) {
    const option = free.find((o) => o.target === select.value);
    select.value = '';
    const project = $activeProject;
    if (!project || !option) return;
    try {
      await linkToProject(project.id, kind, option.target, option.name);
    } catch (e) {
      onerror?.(String(e));
    }
  }
</script>

{#if free.length}
  <select onchange={(e) => add(e.currentTarget)} aria-label="Link {section.title.toLowerCase()}">
    <option value="">+ Link more…</option>
    {#each free as option (option.target)}
      <option value={option.target}>{option.name}</option>
    {/each}
  </select>
{:else}
  <span class="none">{section.options.length ? 'All of them are linked.' : section.empty}</span>
{/if}

<style>
  select {
    font: inherit;
    font-size: 12px;
    max-width: 100%;
    color: var(--text-main);
    background: var(--bg-input);
    border: 1px solid var(--border);
    border-radius: 4px;
    padding: 4px 8px;
    cursor: pointer;
  }
  select:hover {
    border-color: var(--accent);
  }
  .none {
    font-size: 12px;
    color: var(--text-muted);
  }
</style>
