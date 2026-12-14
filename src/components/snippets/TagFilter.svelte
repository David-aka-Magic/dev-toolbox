<script lang="ts">
  import { sameTag, tagHue } from '$lib/stores/snippetStore';

  type Tag = { name: string; count: number };
  type Sort = 'count' | 'name';

  /** How many tags the bar shows before the rest go in All tags. */
  const TOP = 5;
  const SORT_KEY = 'snippets-tag-sort';

  let {
    tags,
    filter,
    ontoggle,
    onclear,
  }: { tags: Tag[]; filter: string[]; ontoggle: (tag: string) => void; onclear: () => void } = $props();

  let open = $state(false);
  let find = $state('');
  let sort = $state<Sort>(localStorage.getItem(SORT_KEY) === 'name' ? 'name' : 'count');
  let root = $state<HTMLElement>();
  let findInput = $state<HTMLInputElement>();

  const isOn = (name: string) => filter.some((f) => sameTag(f, name));
  const byCount = (a: Tag, b: Tag) => b.count - a.count || a.name.localeCompare(b.name, undefined, { sensitivity: 'base' });
  const byName = (a: Tag, b: Tag) => a.name.localeCompare(b.name, undefined, { sensitivity: 'base' });

  /** The most used ones, and any being filtered by that aren't among them, so a filter is never out of sight. */
  const bar = $derived.by(() => {
    const top = [...tags].sort(byCount).slice(0, TOP);
    const more = tags.filter((t) => isOn(t.name) && !top.includes(t)).sort(byCount);
    return [...top, ...more];
  });

  const listed = $derived.by(() => {
    const words = find.toLowerCase().split(/\s+/).filter(Boolean);
    return tags
      .filter((t) => words.every((w) => t.name.toLowerCase().includes(w)))
      .sort(sort === 'count' ? byCount : byName);
  });

  function setSort(to: Sort) {
    sort = to;
    localStorage.setItem(SORT_KEY, to);
  }

  async function toggleOpen() {
    open = !open;
    find = '';
    if (open) {
      await Promise.resolve();
      findInput?.focus();
    }
  }

  function onWindowPointerDown(e: PointerEvent) {
    if (open && root && !root.contains(e.target as Node)) open = false;
  }

  function onWindowKeydown(e: KeyboardEvent) {
    if (open && e.key === 'Escape') {
      e.stopPropagation();
      open = false;
    }
  }

  function onFindKeydown(e: KeyboardEvent) {
    // Enter picks the first one found, as the mouse is a long way off.
    if (e.key === 'Enter' && listed.length) {
      e.preventDefault();
      ontoggle(listed[0].name);
      find = '';
    }
  }
</script>

<svelte:window onpointerdown={onWindowPointerDown} onkeydown={onWindowKeydown} />

<div class="tag-filter" bind:this={root} aria-label="Filter by tag">
  <div class="bar">
    {#each bar as tag (tag.name)}
      {@const on = isOn(tag.name)}
      <button class="chip" class:on style:--hue={tagHue(tag.name)} onclick={() => ontoggle(tag.name)} aria-pressed={on}>
        {tag.name} <span class="count">{tag.count}</span>
      </button>
    {/each}
    {#if tags.length > TOP}
      <button class="more" class:open onclick={toggleOpen} aria-expanded={open}>
        All tags ({tags.length}) ▾
      </button>
    {/if}
    {#if filter.length}
      <button class="clear" onclick={onclear}>Clear</button>
    {/if}
  </div>

  {#if open}
    <div class="panel" role="dialog" aria-label="All tags">
      <input
        class="find"
        bind:this={findInput}
        bind:value={find}
        onkeydown={onFindKeydown}
        placeholder="Find a tag"
        aria-label="Find a tag"
      />
      <div class="sort" role="group" aria-label="Sort tags">
        <span>Sort</span>
        <button class:on={sort === 'count'} onclick={() => setSort('count')} aria-pressed={sort === 'count'}>Most used</button>
        <button class:on={sort === 'name'} onclick={() => setSort('name')} aria-pressed={sort === 'name'}>A–Z</button>
      </div>
      <ul class="rows">
        {#each listed as tag (tag.name)}
          {@const on = isOn(tag.name)}
          <li>
            <button class="row" class:on onclick={() => ontoggle(tag.name)} aria-pressed={on}>
              <span class="check" aria-hidden="true">{on ? '✓' : ''}</span>
              <span class="dot" style:--hue={tagHue(tag.name)}></span>
              <span class="name">{tag.name}</span>
              <span class="count">{tag.count}</span>
            </button>
          </li>
        {:else}
          <li class="none">No tags match.</li>
        {/each}
      </ul>
    </div>
  {/if}
</div>

<style>
  .tag-filter {
    position: relative;
    border-bottom: 1px solid var(--border);
  }
  .bar {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
    padding: 8px;
  }
  button {
    font-size: 11px;
    cursor: pointer;
    color: var(--text-main);
  }
  .chip,
  .more,
  .clear {
    padding: 2px 8px;
    border-radius: 10px;
    background: transparent;
    border: 1px solid var(--border);
  }
  .chip {
    border-color: hsl(var(--hue) 60% 50% / 0.5);
  }
  .chip:hover {
    border-color: hsl(var(--hue) 60% 55%);
  }
  .chip.on {
    background: hsl(var(--hue) 60% 50% / 0.3);
    border-color: hsl(var(--hue) 60% 55%);
  }
  .more:hover,
  .more.open {
    border-color: var(--border-focus);
  }
  .clear {
    border-color: transparent;
    color: var(--text-muted);
  }
  .clear:hover {
    color: var(--text-main);
  }
  .count {
    color: var(--text-muted);
    margin-left: 2px;
  }

  .panel {
    position: absolute;
    top: calc(100% - 2px);
    left: 8px;
    right: 8px;
    z-index: 20;
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 8px;
    background: var(--bg-panel);
    border: 1px solid var(--border);
    border-radius: 6px;
    box-shadow: 0 6px 20px rgba(0, 0, 0, 0.35);
  }
  .find {
    background: var(--bg-input);
    color: var(--text-main);
    border: 1px solid var(--border);
    border-radius: 4px;
    padding: 5px 8px;
    font-size: 12px;
    outline: none;
  }
  .find:focus {
    border-color: var(--border-focus);
  }
  .sort {
    display: flex;
    align-items: center;
    gap: 4px;
    font-size: 11px;
    color: var(--text-muted);
  }
  .sort span {
    margin-right: 2px;
  }
  .sort button {
    padding: 2px 8px;
    border-radius: 4px;
    border: 1px solid var(--border);
    background: transparent;
  }
  .sort button.on {
    background: var(--selection);
    border-color: var(--border-focus);
  }
  .rows {
    list-style: none;
    margin: 0;
    padding: 0;
    max-height: 260px;
    overflow-y: auto;
  }
  .row {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 5px 6px;
    border: none;
    border-radius: 4px;
    background: transparent;
    font-size: 12px;
    text-align: left;
  }
  .row:hover {
    background: var(--hover-bg);
  }
  .row.on {
    background: var(--selection);
  }
  .check {
    width: 10px;
    color: var(--border-focus);
  }
  .dot {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    flex-shrink: 0;
    background: hsl(var(--hue) 60% 50%);
  }
  .name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .none {
    padding: 6px;
    font-size: 12px;
    color: var(--text-muted);
  }
</style>
