<script lang="ts">
  import { cleanTag, sameTag, snippetTags, tagHue } from '$lib/stores/snippetStore';

  /** Offered until they're in use, so there's something to pick from the first time. */
  const STARTERS = ['Query', 'Start script', 'Sorting', 'Clocks', 'Regex', 'Config', 'Utility'];

  let { tags, onchange }: { tags: string[]; onchange: (tags: string[]) => void } = $props();

  let text = $state('');
  let open = $state(false);
  let highlight = $state(0);

  type Option = { tag: string; isNew: boolean };

  const options = $derived.by<Option[]>(() => {
    const typed = cleanTag(text);
    const known = [...$snippetTags.map((t) => t.name)];
    for (const starter of STARTERS) if (!known.some((k) => sameTag(k, starter))) known.push(starter);
    const fitting = known
      .filter((tag) => !tags.some((t) => sameTag(t, tag)))
      .filter((tag) => tag.toLowerCase().includes(typed.toLowerCase()));
    const list: Option[] = fitting.map((tag) => ({ tag, isNew: false }));
    // Typed something that isn't a tag yet: offer to make it.
    if (typed && !known.some((k) => sameTag(k, typed)) && !tags.some((t) => sameTag(t, typed))) {
      list.push({ tag: typed, isNew: true });
    }
    return list;
  });

  $effect(() => {
    if (highlight >= options.length) highlight = Math.max(0, options.length - 1);
  });

  function add(tag: string) {
    const clean = cleanTag(tag);
    if (!clean || tags.some((t) => sameTag(t, clean))) return;
    // A tag that's already in use keeps the way it was first written.
    const existing = $snippetTags.find((t) => sameTag(t.name, clean))?.name;
    onchange([...tags, existing ?? clean]);
    text = '';
    highlight = 0;
  }

  function remove(tag: string) {
    onchange(tags.filter((t) => t !== tag));
  }

  function onkeydown(e: KeyboardEvent) {
    if (e.key === 'ArrowDown') {
      e.preventDefault();
      open = true;
      highlight = Math.min(highlight + 1, options.length - 1);
    } else if (e.key === 'ArrowUp') {
      e.preventDefault();
      highlight = Math.max(highlight - 1, 0);
    } else if (e.key === 'Enter' || e.key === ',') {
      e.preventDefault();
      const pick = open ? options[highlight] : undefined;
      add(pick?.tag ?? text);
    } else if (e.key === 'Backspace' && !text && tags.length) {
      remove(tags[tags.length - 1]);
    } else if (e.key === 'Escape') {
      if (open || text) {
        e.stopPropagation();
        open = false;
        text = '';
      }
    }
  }
</script>

<div class="tag-picker">
  {#each tags as tag (tag)}
    <span class="tag" style:--hue={tagHue(tag)}>
      {tag}
      <button class="remove" onclick={() => remove(tag)} title="Remove {tag}" aria-label="Remove tag {tag}">×</button>
    </span>
  {/each}

  <div class="entry">
    <input
      bind:value={text}
      {onkeydown}
      onfocus={() => (open = true)}
      onblur={() => (open = false)}
      oninput={() => {
        open = true;
        highlight = 0;
      }}
      placeholder={tags.length ? 'Add tag' : 'Add tags, like Query or Start script'}
      aria-label="Add a tag"
      aria-expanded={open}
      role="combobox"
      aria-controls="snippet-tag-options"
      aria-autocomplete="list"
    />
    {#if open && options.length}
      <ul class="options" id="snippet-tag-options" role="listbox">
        {#each options as option, i (option.tag + option.isNew)}
          <li role="option" aria-selected={i === highlight}>
            <!-- mousedown, so the box keeps its focus and the list stays open. -->
            <button
              class:on={i === highlight}
              onmousedown={(e) => {
                e.preventDefault();
                add(option.tag);
              }}
              onmouseenter={() => (highlight = i)}
              tabindex="-1"
            >
              {#if option.isNew}
                Create tag <strong>{option.tag}</strong>
              {:else}
                <span class="dot" style:--hue={tagHue(option.tag)}></span>{option.tag}
              {/if}
            </button>
          </li>
        {/each}
      </ul>
    {/if}
  </div>
</div>

<style>
  .tag-picker {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
    padding: 6px 10px;
    border-bottom: 1px solid var(--border);
  }
  .tag {
    display: inline-flex;
    align-items: center;
    gap: 2px;
    padding: 2px 4px 2px 8px;
    border-radius: 10px;
    font-size: 12px;
    background: hsl(var(--hue) 60% 50% / 0.18);
    border: 1px solid hsl(var(--hue) 60% 50% / 0.5);
    color: var(--text-main);
  }
  .remove {
    border: none;
    background: transparent;
    color: var(--text-muted);
    padding: 0 4px;
    font-size: 14px;
    line-height: 1;
    cursor: pointer;
    border-radius: 50%;
  }
  .remove:hover {
    color: var(--text-main);
    background: var(--hover-bg);
  }
  .entry {
    position: relative;
    flex: 1;
    min-width: 160px;
  }
  input {
    width: 100%;
    box-sizing: border-box;
    background: transparent;
    border: 1px solid transparent;
    border-radius: 4px;
    color: var(--text-main);
    padding: 3px 6px;
    font-size: 12px;
    outline: none;
  }
  input:focus {
    border-color: var(--border-focus);
    background: var(--bg-input);
  }
  input::placeholder {
    color: var(--text-muted);
  }
  .options {
    position: absolute;
    top: calc(100% + 4px);
    left: 0;
    z-index: 10;
    min-width: 220px;
    max-height: 240px;
    overflow-y: auto;
    margin: 0;
    padding: 4px;
    list-style: none;
    background: var(--bg-panel);
    border: 1px solid var(--border);
    border-radius: 6px;
    box-shadow: 0 6px 20px rgba(0, 0, 0, 0.35);
  }
  .options button {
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
  .options button.on {
    background: var(--selection);
  }
  .dot {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    flex-shrink: 0;
    background: hsl(var(--hue) 60% 50%);
  }
</style>
