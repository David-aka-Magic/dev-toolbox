<script lang="ts">
  import { tagHue } from '$lib/stores/snippetStore';

  type Tag = { name: string; count: number };

  const MAX_SHOWN = 8;

  let { value = $bindable(''), tags, onsearch }: { value?: string; tags: Tag[]; onsearch: () => void } = $props();

  let input = $state<HTMLInputElement>();
  /** The #word the caret is in: where it starts and ends, and what's typed after the #. */
  let word = $state<{ start: number; end: number; typed: string } | null>(null);
  let highlight = $state(0);

  /** How a tag is written in the search: spaces become -, as a space ends the word. */
  const asSearch = (tag: string) => '#' + tag.trim().replace(/\s+/g, '-');

  const suggestions = $derived.by(() => {
    if (!word) return [];
    const typed = word.typed.toLowerCase().replace(/[-_]+/g, ' ').trim();
    // Tags already searched for elsewhere in the box aren't offered again.
    const others = (value.slice(0, word.start) + ' ' + value.slice(word.end)).toLowerCase().split(/\s+/);
    const fitting = tags.filter((t) => {
      const name = t.name.toLowerCase().replace(/[-_]+/g, ' ');
      if (others.includes(asSearch(t.name).toLowerCase())) return false;
      return !typed || name.startsWith(typed) || name.split(' ').some((part) => part.startsWith(typed));
    });
    // Tags that start with what's typed come before those with a later word that does.
    const startsWith = (t: Tag) => (typed && t.name.toLowerCase().replace(/[-_]+/g, ' ').startsWith(typed) ? 0 : 1);
    return fitting
      .sort((a, b) => startsWith(a) - startsWith(b) || b.count - a.count || a.name.localeCompare(b.name))
      .slice(0, MAX_SHOWN);
  });

  const open = $derived(suggestions.length > 0);

  $effect(() => {
    if (highlight >= suggestions.length) highlight = 0;
  });

  /** Finds the #word around the caret, if it's in one. */
  function findWord() {
    if (!input || input.selectionStart !== input.selectionEnd) {
      word = null;
      return;
    }
    const caret = input.selectionStart ?? value.length;
    const before = value.slice(0, caret).match(/(?:^|\s)#([^\s#]*)$/);
    if (!before) {
      word = null;
      return;
    }
    const after = value.slice(caret).match(/^[^\s]*/)?.[0] ?? '';
    const start = caret - before[1].length - 1;
    const next = { start, end: caret + after.length, typed: before[1] };
    if (word?.start !== next.start || word?.typed !== next.typed) highlight = 0;
    word = next;
  }

  function pick(tag: string) {
    if (!word || !input) return;
    const rest = value.slice(word.end).replace(/^\s+/, '');
    const head = value.slice(0, word.start) + asSearch(tag) + ' ';
    value = head + rest;
    word = null;
    onsearch();
    const caret = head.length;
    // After the new value is in the box.
    queueMicrotask(() => {
      input?.focus();
      input?.setSelectionRange(caret, caret);
    });
  }

  function onkeydown(e: KeyboardEvent) {
    if (!open) return;
    if (e.key === 'ArrowDown') {
      e.preventDefault();
      highlight = (highlight + 1) % suggestions.length;
    } else if (e.key === 'ArrowUp') {
      e.preventDefault();
      highlight = (highlight - 1 + suggestions.length) % suggestions.length;
    } else if (e.key === 'Enter' || (e.key === 'Tab' && !e.shiftKey)) {
      e.preventDefault();
      pick(suggestions[highlight].name);
    } else if (e.key === 'Escape') {
      // Only closes the list; a second Esc clears the box as usual.
      e.preventDefault();
      e.stopPropagation();
      word = null;
    }
  }
</script>

<div class="snippet-search">
  <input
    bind:this={input}
    bind:value
    type="search"
    placeholder="Search, or #tag"
    title="Words starting with # look only at tags, like #bash or #start-script"
    aria-label="Search snippets"
    role="combobox"
    aria-expanded={open}
    aria-controls="snippet-search-tags"
    aria-autocomplete="list"
    oninput={() => {
      findWord();
      onsearch();
    }}
    onclick={findWord}
    onkeyup={(e) => {
      if (e.key === 'ArrowLeft' || e.key === 'ArrowRight' || e.key === 'Home' || e.key === 'End') findWord();
    }}
    onfocus={findWord}
    onblur={() => (word = null)}
    {onkeydown}
  />
  {#if open}
    <ul class="suggestions" id="snippet-search-tags" role="listbox" aria-label="Tags">
      {#each suggestions as tag, i (tag.name)}
        <li role="option" aria-selected={i === highlight}>
          <!-- mousedown, so the box keeps its focus. -->
          <button
            class:on={i === highlight}
            tabindex="-1"
            onmousedown={(e) => {
              e.preventDefault();
              pick(tag.name);
            }}
            onmouseenter={() => (highlight = i)}
          >
            <span class="dot" style:--hue={tagHue(tag.name)}></span>
            <span class="name">{tag.name}</span>
            <span class="count">{tag.count}</span>
          </button>
        </li>
      {/each}
    </ul>
  {/if}
</div>

<style>
  .snippet-search {
    position: relative;
    flex: 1;
    min-width: 0;
  }
  input {
    width: 100%;
    box-sizing: border-box;
    background: var(--bg-input);
    color: var(--text-main);
    border: 1px solid var(--border);
    border-radius: 4px;
    padding: 5px 8px;
    font-size: 13px;
    outline: none;
  }
  input:focus {
    border-color: var(--border-focus);
  }
  .suggestions {
    position: absolute;
    top: calc(100% + 4px);
    left: 0;
    right: 0;
    z-index: 30;
    margin: 0;
    padding: 4px;
    list-style: none;
    background: var(--bg-panel);
    border: 1px solid var(--border);
    border-radius: 6px;
    box-shadow: 0 6px 20px rgba(0, 0, 0, 0.35);
  }
  button {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 5px 8px;
    border: none;
    border-radius: 4px;
    background: transparent;
    color: var(--text-main);
    font-size: 12px;
    text-align: left;
    cursor: pointer;
  }
  button.on {
    background: var(--selection);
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
  .count {
    color: var(--text-muted);
  }
</style>
