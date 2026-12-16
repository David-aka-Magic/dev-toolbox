<script lang="ts">
  // The box for what a timer is for: type anything, or pick from the list that opens
  // right under it (your projects, then names typed before). The browser's own list for
  // inputs can't be placed or styled, so this is its own.
  let {
    value = $bindable(''),
    suggestions,
    placeholder = 'Project, or anything',
    label = 'Project, or what it is for',
    title = undefined,
    variant = 'bar',
    oncommit = undefined,
    onenter = undefined,
  }: {
    value?: string;
    suggestions: string[];
    placeholder?: string;
    label?: string;
    title?: string;
    /** "bar" for the timer bar, "row" for an entry in the list. */
    variant?: 'bar' | 'row';
    /** When what's typed is settled: a pick, Enter, or leaving the box. */
    oncommit?: (text: string) => void;
    /** Enter pressed with the list closed, like to start the timer. */
    onenter?: () => void;
  } = $props();

  const listId = $props.id();
  let input = $state<HTMLInputElement>();
  let open = $state(false);
  /** The highlighted suggestion, by its place in `shown`; -1 for none. */
  let at = $state(-1);
  /** Where the list goes on screen: just under the box, as wide as it. */
  let place = $state({ left: 0, top: 0, width: 0 });
  /** What was in the box when it got the focus, to tell whether it changed. */
  let before = '';
  /** Whether to show everything, as when opened with the arrow, rather than what matches. */
  let showAll = $state(false);

  const shown = $derived.by(() => {
    const typed = value.trim().toLowerCase();
    if (showAll || !typed) return suggestions;
    return suggestions.filter((s) => s.toLowerCase().includes(typed));
  });

  function measure() {
    if (!input) return;
    const box = input.getBoundingClientRect();
    place = { left: box.left, top: box.bottom + 2, width: box.width };
  }

  function show(all: boolean) {
    measure();
    showAll = all;
    at = -1;
    open = true;
  }

  function commit() {
    if (value.trim() !== before.trim()) {
      before = value;
      oncommit?.(value);
    }
  }

  function pick(text: string) {
    value = text;
    open = false;
    commit();
    input?.blur();
  }

  function onkeydown(e: KeyboardEvent) {
    if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      e.preventDefault();
      if (!open) return show(true);
      if (!shown.length) return;
      at = e.key === 'ArrowDown' ? (at + 1) % shown.length : (at - 1 + shown.length) % shown.length;
    } else if (e.key === 'Enter') {
      if (open && at >= 0 && shown[at]) {
        e.preventDefault();
        pick(shown[at]);
        return;
      }
      open = false;
      commit();
      if (onenter) onenter();
      else input?.blur();
    } else if (e.key === 'Escape') {
      if (open) {
        open = false;
      } else {
        value = before;
        input?.blur();
      }
    } else if (e.key === 'Tab') {
      open = false;
    }
  }

  function oninput() {
    if (!open) show(false);
    showAll = false;
    at = -1;
  }

  // The list stays put while the page under it scrolls or the window changes size, so it closes.
  $effect(() => {
    if (!open) return;
    const close = (e: Event) => {
      if (!(e.target instanceof Node && listEl?.contains(e.target))) open = false;
    };
    window.addEventListener('scroll', close, true);
    window.addEventListener('resize', close);
    return () => {
      window.removeEventListener('scroll', close, true);
      window.removeEventListener('resize', close);
    };
  });

  let listEl = $state<HTMLUListElement>();
  $effect(() => {
    // Keeps the highlighted one in view.
    if (open && at >= 0) listEl?.children[at]?.scrollIntoView({ block: 'nearest' });
  });
</script>

<div class="picker {variant}" class:open>
  <input
    bind:this={input}
    bind:value
    {placeholder}
    aria-label={label}
    {title}
    role="combobox"
    aria-expanded={open}
    aria-controls={listId}
    aria-autocomplete="list"
    autocomplete="off"
    spellcheck="false"
    onfocus={() => {
      before = value;
      show(true);
    }}
    onblur={() => {
      open = false;
      commit();
    }}
    {onkeydown}
    {oninput}
  />
  {#if suggestions.length}
    <button
      class="arrow"
      tabindex="-1"
      aria-label="Show the list"
      onmousedown={(e) => {
        // Keeps the focus in the box, where the list belongs.
        e.preventDefault();
        if (open) open = false;
        else {
          input?.focus();
          show(true);
        }
      }}
    >
      <svg viewBox="0 0 10 6" width="9" height="6"><path d="M0 0l5 6 5-6z" fill="currentColor" /></svg>
    </button>
  {/if}
</div>

{#if open && shown.length}
  <ul
    class="list"
    id={listId}
    role="listbox"
    bind:this={listEl}
    style:left="{place.left}px"
    style:top="{place.top}px"
    style:min-width="{place.width}px"
  >
    {#each shown as text, i (text)}
      <li
        role="option"
        aria-selected={i === at}
        class:at={i === at}
        onmousedown={(e) => {
          // Picked before the box loses the focus, which would close the list first.
          e.preventDefault();
          pick(text);
        }}
        onmouseenter={() => (at = i)}
      >
        {text}
      </li>
    {/each}
  </ul>
{/if}

<style>
  .picker {
    position: relative;
    display: flex;
    align-items: center;
  }
  input {
    width: 100%;
    box-sizing: border-box;
    color: var(--text-main);
    font: inherit;
    outline: none;
  }
  .bar input {
    height: 34px;
    padding: 0 26px 0 10px;
    background: var(--bg-input);
    border: 1px solid var(--border);
    border-radius: 5px;
    font-size: 0.9rem;
  }
  .row input {
    padding: 4px 22px 4px 6px;
    background: transparent;
    border: 1px solid transparent;
    border-radius: 4px;
    font-size: 0.88rem;
    color: var(--text-muted);
  }
  .row input:hover { border-color: var(--border); }
  .row input:focus { background: var(--bg-input); color: var(--text-main); }
  input:focus { border-color: var(--border-focus); }

  .arrow {
    position: absolute;
    right: 4px;
    top: 50%;
    transform: translateY(-50%);
    width: 20px;
    height: 20px;
    display: flex;
    align-items: center;
    justify-content: center;
    background: transparent;
    border: none;
    color: var(--text-muted);
    cursor: pointer;
    border-radius: 3px;
  }
  .arrow:hover { color: var(--text-main); }
  /* In the list of entries the arrow shows only on the row being looked at. */
  .row .arrow { opacity: 0; }
  .row:hover .arrow,
  .row.open .arrow { opacity: 1; }

  .list {
    position: fixed;
    z-index: 1000;
    margin: 0;
    padding: 4px;
    list-style: none;
    max-height: 240px;
    overflow-y: auto;
    background: var(--bg-panel);
    border: 1px solid var(--border);
    border-radius: 6px;
    box-shadow: 0 8px 24px rgba(0, 0, 0, 0.35);
    box-sizing: border-box;
  }
  .list li {
    padding: 6px 10px;
    border-radius: 4px;
    font-size: 0.88rem;
    color: var(--text-main);
    cursor: pointer;
    white-space: nowrap;
  }
  .list li.at { background: var(--hover-bg); }
</style>
