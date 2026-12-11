<script lang="ts">
  import VaultDay from './VaultDay.svelte';
  import { lastNotePath, openNote, pendingLine, vaultNotes } from '$lib/stores/vaultStore';
  import { collectTags, findBacklinks, findHeadings, noteName } from '$lib/utils/vaultLinks';

  let {
    section = $bindable('outline'),
    expandedTag = $bindable(''),
    active = false,
    attempt,
  }: {
    section?: 'day' | 'outline' | 'links' | 'tags';
    /** Whether the Vault is the tool on screen. */
    active?: boolean;
    /** The tag whose notes are listed. */
    expandedTag?: string;
    attempt: (work: () => Promise<unknown>) => void;
  } = $props();

  // Keeps showing the last note while the graph has the front.
  const path = $derived($lastNotePath);
  const note = $derived(path ? $vaultNotes.find((candidate) => candidate.path === path) : null);
  const headings = $derived(note?.content ? findHeadings(note.content) : []);
  const shallowest = $derived(headings.length ? Math.min(...headings.map((heading) => heading.level)) : 1);
  const backlinks = $derived(path ? findBacklinks(path, $vaultNotes) : []);
  const tags = $derived(collectTags($vaultNotes));
  const sameTag = (a: string, b: string) => a.toLowerCase() === b.toLowerCase();

  const sections = [
    { id: 'day', label: 'Day' },
    { id: 'outline', label: 'Outline' },
    { id: 'links', label: 'Links' },
    { id: 'tags', label: 'Tags' },
  ] as const;

  function goTo(target: string, line: number) {
    attempt(() => openNote(target, line, 'tab'));
  }
</script>

<aside class="panel" aria-label="Day, outline, links and tags">
  <div class="switch" role="tablist">
    {#each sections as option}
      <button role="tab" aria-selected={section === option.id} class:on={section === option.id} onclick={() => (section = option.id)}>
        {option.label}{#if option.id === 'links' && backlinks.length}&nbsp;<span class="count">{backlinks.length}</span>{/if}
      </button>
    {/each}
  </div>

  <div class="body">
    {#if section === 'day'}
      <VaultDay {active} {attempt} />
    {:else if section === 'outline'}
      {#if !path}
        <p class="empty">Open a note to see its headings.</p>
      {:else if !headings.length}
        <p class="empty">No headings in this note. Start a line with # to add one.</p>
      {:else}
        {#each headings as heading (heading.line)}
          <button
            class="item heading"
            style:padding-left="{10 + (heading.level - shallowest) * 12}px"
            title={heading.text}
            onclick={() => pendingLine.set({ path: path!, line: heading.line })}
          >{heading.text}</button>
        {/each}
      {/if}
    {:else if section === 'links'}
      {#if !path}
        <p class="empty">Open a note to see what links to it.</p>
      {:else if !backlinks.length}
        <p class="empty">Nothing links to this note yet.</p>
      {:else}
        {#each backlinks as link}
          <button class="item hit" title={link.text} onclick={() => goTo(link.path, link.line)}>
            <strong>{noteName(link.path)}</strong>
            <span>{link.text}</span>
          </button>
        {/each}
      {/if}
    {:else if !tags.length}
      <p class="empty">No tags yet. Write #something in a note to add one.</p>
    {:else}
      {#each tags as use (use.tag.toLowerCase())}
        {@const open = sameTag(expandedTag, use.tag)}
        <button class="item tag" class:open aria-expanded={open} onclick={() => (expandedTag = open ? '' : use.tag)}>
          <span class="tag-name">#{use.tag}</span>
          <span class="count">{use.hits.length}</span>
        </button>
        {#if open}
          {#each use.hits as hit}
            <button class="item hit nested" title={hit.text} onclick={() => goTo(hit.path, hit.line)}>
              <strong>{noteName(hit.path)}</strong>
              <span>{hit.text}</span>
            </button>
          {/each}
        {/if}
      {/each}
    {/if}
  </div>
</aside>

<style>
  .panel {
    flex: 0 0 240px;
    min-width: 0;
    min-height: 0;
    display: flex;
    flex-direction: column;
    background: var(--bg-panel);
    border-left: 1px solid var(--border);
    user-select: none;
  }
  button { color: var(--text-main); cursor: pointer; font-size: 12px; background: none; border: none; }
  .switch { flex: none; display: flex; height: 32px; border-bottom: 1px solid var(--border); box-sizing: border-box; }
  .switch button { flex: 1; color: var(--text-muted); padding: 0; }
  .switch button:hover { background: var(--hover-bg); }
  .switch button.on { color: var(--text-main); box-shadow: inset 0 -2px 0 var(--border-focus); }
  .body { flex: 1; min-height: 0; overflow-y: auto; padding: 6px 0 16px; }
  .empty { margin: 0; padding: 10px 12px; color: var(--text-muted); font-size: 12px; line-height: 1.5; }
  .item { display: block; width: 100%; padding: 3px 10px; text-align: left; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .item:hover { background: var(--hover-bg); }
  .tag { display: flex; align-items: center; justify-content: space-between; gap: 8px; }
  .tag.open { background: var(--hover-bg); }
  .tag-name { min-width: 0; overflow: hidden; text-overflow: ellipsis; color: var(--border-focus); }
  .count { flex: none; color: var(--text-muted); font-size: 11px; }
  .hit strong { display: block; font-weight: 600; overflow: hidden; text-overflow: ellipsis; }
  .hit span { display: block; color: var(--text-muted); font-size: 11px; overflow: hidden; text-overflow: ellipsis; }
  .nested { padding-left: 20px; }
</style>
