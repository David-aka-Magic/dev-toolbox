<script lang="ts">
  import { untrack } from 'svelte';
  import hljs from 'highlight.js/lib/core';
  import bash from 'highlight.js/lib/languages/bash';
  import powershell from 'highlight.js/lib/languages/powershell';
  import javascript from 'highlight.js/lib/languages/javascript';
  import typescript from 'highlight.js/lib/languages/typescript';
  import python from 'highlight.js/lib/languages/python';
  import rust from 'highlight.js/lib/languages/rust';
  import go from 'highlight.js/lib/languages/go';
  import csharp from 'highlight.js/lib/languages/csharp';
  import java from 'highlight.js/lib/languages/java';
  import sql from 'highlight.js/lib/languages/sql';
  import json from 'highlight.js/lib/languages/json';
  import yaml from 'highlight.js/lib/languages/yaml';
  import xml from 'highlight.js/lib/languages/xml';
  import css from 'highlight.js/lib/languages/css';
  import markdown from 'highlight.js/lib/languages/markdown';
  import lua from 'highlight.js/lib/languages/lua';
  import dos from 'highlight.js/lib/languages/dos';
  import { snippets, snippetTags, snippetToOpen, type Snippet, sameTag, tagHue, SNIPPET_LANGUAGES } from '$lib/stores/snippetStore';
  import TagPicker from './TagPicker.svelte';
  import TagFilter from './TagFilter.svelte';
  import SnippetSearch from './SnippetSearch.svelte';
  import { confirmAction } from '$lib/utils/confirmDialog';
  import { canRunSnippet } from '$lib/utils/terminalInput';
  import { runCodeInTerminal } from '$lib/stores/terminalStore';
  import { currentView } from '$lib/stores/viewStore';
  import { activeProject, forgetLinkedTarget, linkToProject, projectLinks, toggleProjectLink } from '$lib/stores/projectStore';

  const LANGUAGES = { bash, powershell, javascript, typescript, python, rust, go, csharp, java, sql, json, yaml, xml, css, markdown, lua, dos };
  for (const [name, language] of Object.entries(LANGUAGES)) {
    if (!hljs.getLanguage(name)) hljs.registerLanguage(name, language);
  }

  let { active = false }: { active?: boolean } = $props();

  let search = $state('');
  /** Tags picked above the list: only snippets with all of them are shown. */
  let tagFilter = $state<string[]>([]);
  let selectedId = $state<string | null>($snippets[0]?.id ?? null);
  let copied = $state(false);
  let copyTimer: ReturnType<typeof setTimeout> | undefined;
  let editor = $state<HTMLTextAreaElement>();
  let backdrop = $state<HTMLPreElement>();
  let titleInput = $state<HTMLInputElement>();

  const languageLabel = (id: string) => SNIPPET_LANGUAGES.find((l) => l.id === id)?.label ?? id;

  /** Whether it has every tag filtered by and every word searched for. */
  function matches(s: Snippet) {
    if (!tagFilter.every((f) => s.tags.some((t) => sameTag(t, f)))) return false;
    const words = search.toLowerCase().split(/\s+/).filter(Boolean);
    const text = `${s.title} ${languageLabel(s.language)} ${s.tags.join(' ')} ${s.code}`.toLowerCase();
    return words.every((w) => (w.startsWith('#') ? hasTagLike(s, w.slice(1)) : text.includes(w)));
  }

  /**
   * A #word in the search looks only at tags, not titles or code, so "#bash" finds what's
   * tagged Bash even when twenty snippets are called Regex. It matches the start of a tag
   * or of a word in one, and - or _ stand for spaces, so "#start-script" and "#script"
   * both find Start script. A # on its own matches everything, as it's still being typed.
   */
  function hasTagLike(s: Snippet, word: string) {
    const typed = word.replace(/[-_]+/g, ' ').trim();
    if (!typed) return true;
    return s.tags.some((tag) => {
      const name = tag.toLowerCase().replace(/[-_]+/g, ' ');
      return name.startsWith(typed) || name.split(' ').some((part) => part.startsWith(typed));
    });
  }

  // The open snippet stays in the list even once it stops matching, such as when the tag
  // being filtered by is taken off it, so that it doesn't vanish while it's being edited.
  // It's only let go of when the filter or search is changed (see refilter).
  // In a project, its snippets come first.
  const isLinked = (s: Snippet) => $projectLinks.has('snippet', s.id);
  const ordered = $derived([...$snippets.filter(isLinked), ...$snippets.filter((s) => !isLinked(s))]);
  const shown = $derived(ordered.filter((s) => s.id === selectedId || matches(s)));
  const linkedShown = $derived(shown.filter(isLinked).length);

  /** The filter or search changed: if the open snippet doesn't match it, open the first one that does. */
  function refilter() {
    const open = $snippets.find((s) => s.id === selectedId);
    if (!open || !matches(open)) selectedId = ordered.find(matches)?.id ?? null;
  }

  // A tag that no snippet has any more can't be filtered by.
  $effect(() => {
    const gone = tagFilter.filter((f) => !$snippetTags.some((t) => sameTag(t.name, f)));
    if (gone.length) {
      tagFilter = tagFilter.filter((f) => !gone.includes(f));
      refilter();
    }
  });

  function toggleFilter(tag: string) {
    tagFilter = tagFilter.some((f) => sameTag(f, tag)) ? tagFilter.filter((f) => !sameTag(f, tag)) : [...tagFilter, tag];
    refilter();
  }

  function clearFilter() {
    tagFilter = [];
    refilter();
  }

  const selected = $derived($snippets.find((s) => s.id === selectedId) ?? null);

  const highlighted = $derived.by(() => {
    if (!selected) return '';
    const code = selected.code + '\n';
    if (!hljs.getLanguage(selected.language)) return escapeHtml(code);
    return hljs.highlight(code, { language: selected.language }).value;
  });

  // Opened from elsewhere, like the Project page: it's shown whatever the filter was.
  $effect(() => {
    const id = $snippetToOpen;
    if (!id) return;
    untrack(() => {
      snippetToOpen.set(null);
      if (!$snippets.some((s) => s.id === id)) return;
      const open = $snippets.find((s) => s.id === id)!;
      if (!matches(open)) {
        search = '';
        tagFilter = [];
      }
      selectedId = id;
    });
  });

  // Keep something selected while there is something to select.
  $effect(() => {
    if (!selected) {
      const first = ordered.find(matches);
      if (first) selectedId = first.id;
    }
  });

  function escapeHtml(text: string) {
    return text.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;');
  }

  async function addSnippet() {
    search = '';
    const id = snippets.add(selected?.language ?? 'plaintext');
    // Made while filtering by tags: it gets them, so that it stays in the list.
    if (tagFilter.length) snippets.edit(id, { tags: [...tagFilter] });
    // Made in a project: it's that project's.
    if ($activeProject) linkToProject($activeProject.id, 'snippet', id).catch((e) => console.error('Could not link the snippet:', e));
    selectedId = id;
    await Promise.resolve();
    titleInput?.focus();
  }

  async function deleteSnippet() {
    if (!selected) return;
    const name = selected.title.trim() || 'this snippet';
    if (!(await confirmAction(`Delete "${name}"? This can't be undone.`, { confirm: 'Delete', danger: true }))) return;
    // The next one down in the list, or the one above if it was last.
    const index = shown.findIndex((s) => s.id === selected.id);
    const next = shown.filter((s) => s.id !== selected.id && matches(s));
    snippets.remove(selected.id);
    forgetLinkedTarget('snippet', selected.id).catch((e) => console.error('Could not unlink the snippet:', e));
    selectedId = next[Math.min(index, next.length - 1)]?.id ?? null;
  }

  async function copy() {
    if (!selected?.code) return;
    try {
      await navigator.clipboard.writeText(selected.code);
      copied = true;
      clearTimeout(copyTimer);
      copyTimer = setTimeout(() => (copied = false), 1200);
    } catch {
      // The clipboard can be refused; there's nothing useful to show.
    }
  }

  /** Types the snippet into a new terminal tab, and runs it unless only asked to type it. */
  function runInTerminal(run: boolean) {
    if (!selected?.code.trim()) return;
    const { code, language } = selected;
    currentView.set('terminal');
    runCodeInTerminal(code, run, language).catch((e) => console.error('Could not run the snippet:', e));
  }

  function followScroll() {
    if (editor && backdrop) {
      backdrop.scrollTop = editor.scrollTop;
      backdrop.scrollLeft = editor.scrollLeft;
    }
  }

  function onEditorKeydown(e: KeyboardEvent) {
    if (e.key === 'Tab' && !e.ctrlKey && !e.altKey) {
      e.preventDefault();
      document.execCommand('insertText', false, '  ');
    }
  }

  function onWindowKeydown(e: KeyboardEvent) {
    if (!active) return;
    if (e.ctrlKey && !e.shiftKey && !e.altKey && e.key.toLowerCase() === 'n') {
      e.preventDefault();
      addSnippet();
    }
  }

  function edited(date: number) {
    return new Date(date).toLocaleDateString(undefined, { month: 'short', day: 'numeric', year: 'numeric' });
  }
</script>

<svelte:window onkeydown={onWindowKeydown} />

<div class="snippets">
  <aside class="list-pane">
    <div class="list-head">
      <SnippetSearch bind:value={search} tags={$snippetTags} onsearch={refilter} />
      <button class="primary" onclick={addSnippet} title="New snippet (Ctrl+N)">New</button>
    </div>

    {#if $snippetTags.length}
      <TagFilter tags={$snippetTags} filter={tagFilter} ontoggle={toggleFilter} onclear={clearFilter} />
    {/if}

    <ul class="list">
      {#each shown as s, i (s.id)}
        {@const stale = !matches(s)}
        {#if $activeProject && linkedShown && i === 0}
          <li class="group">In {$activeProject.name}</li>
        {:else if $activeProject && linkedShown && i === linkedShown}
          <li class="group">Other snippets</li>
        {/if}
        <li>
          <button
            class="item"
            class:active={s.id === selectedId}
            class:stale
            onclick={() => (selectedId = s.id)}
            title={stale ? "Doesn't match the filter any more. It leaves the list when you open another snippet or change the filter." : undefined}
          >
            <span class="item-title" class:untitled={!s.title.trim()}>{s.title.trim() || 'Untitled'}</span>
            <span class="item-meta">
              {languageLabel(s.language)}
              {#each s.tags as tag (tag)}
                <span class="mini-tag" style:--hue={tagHue(tag)}>{tag}</span>
              {/each}
            </span>
          </button>
        </li>
      {:else}
        <li class="empty">{$snippets.length ? 'No snippets match.' : 'No snippets yet. Click New to add one.'}</li>
      {/each}
    </ul>
  </aside>

  <main class="detail">
    {#if selected}
      {@const current = selected}
      <div class="detail-head">
        <input
          class="title"
          bind:this={titleInput}
          value={current.title}
          oninput={(e) => snippets.edit(current.id, { title: e.currentTarget.value })}
          placeholder="Untitled"
          aria-label="Title"
        />
        <select value={current.language} onchange={(e) => snippets.edit(current.id, { language: e.currentTarget.value })} aria-label="Language">
          {#each SNIPPET_LANGUAGES as lang (lang.id)}
            <option value={lang.id}>{lang.label}</option>
          {/each}
        </select>
        {#if canRunSnippet(current.language)}
          <button class="primary" onclick={() => runInTerminal(true)} disabled={!current.code.trim()} title="Run it in a new terminal tab">▶ Run</button>
          <button onclick={() => runInTerminal(false)} disabled={!current.code.trim()} title="Type it into a new terminal tab, and wait for you to press Enter">
            Type in terminal
          </button>
        {/if}
        {#if $activeProject}
          {@const inProject = $projectLinks.has('snippet', current.id)}
          <button
            class="project-link"
            class:linked={inProject}
            onclick={() => toggleProjectLink('snippet', current.id)}
            title={inProject ? `Take it out of ${$activeProject.name}` : `Add it to ${$activeProject.name}, so it comes first while you're in it`}
          >
            {inProject ? `✓ In ${$activeProject.name}` : `+ ${$activeProject.name}`}
          </button>
        {/if}
        <button class:copied onclick={copy} disabled={!current.code}>{copied ? 'Copied' : 'Copy'}</button>
        <button class="danger" onclick={deleteSnippet}>Delete</button>
      </div>

      <TagPicker tags={current.tags} onchange={(tags) => snippets.edit(current.id, { tags })} />

      <div class="code-editor">
        <pre bind:this={backdrop} aria-hidden="true"><code>{@html highlighted}</code></pre>
        <textarea
          bind:this={editor}
          value={current.code}
          oninput={(e) => snippets.edit(current.id, { code: e.currentTarget.value })}
          onkeydown={onEditorKeydown}
          onscroll={followScroll}
          spellcheck="false"
          wrap="off"
          placeholder="Paste or type your code here"
          aria-label="Code"
        ></textarea>
      </div>

      <div class="status">
        {current.code ? `${current.code.split('\n').length} lines` : 'Empty'} · Edited {edited(current.updated)}
      </div>
    {:else}
      <div class="placeholder">
        {#if $snippets.length}
          <p>Nothing matches the search or the tags picked.</p>
          <button
            onclick={() => {
              search = '';
              clearFilter();
            }}>Show all snippets</button
          >
        {:else}
          <p>Keep the bits of code you reach for again and again.</p>
          <button class="primary" onclick={addSnippet}>New snippet</button>
        {/if}
      </div>
    {/if}
  </main>
</div>

<style>
  .snippets {
    display: flex;
    height: 100%;
    width: 100%;
    background: var(--bg-main);
    color: var(--text-main);
    font-size: 13px;
    overflow: hidden;
  }

  .list-pane {
    width: 260px;
    flex-shrink: 0;
    display: flex;
    flex-direction: column;
    border-right: 1px solid var(--border);
    background: var(--bg-panel);
  }
  .list-head {
    display: flex;
    gap: 6px;
    padding: 8px;
    border-bottom: 1px solid var(--border);
  }
  .list {
    flex: 1;
    overflow-y: auto;
    list-style: none;
    margin: 0;
    padding: 6px;
  }
  .item {
    width: 100%;
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 2px;
    padding: 6px 10px;
    border: none;
    border-radius: 4px;
    background: transparent;
    text-align: left;
  }
  .item:hover {
    background: var(--hover-bg);
    border: none;
  }
  .item.active {
    background: var(--selection);
    box-shadow: inset 2px 0 0 var(--border-focus);
  }
  .item-title {
    font-weight: 600;
    max-width: 100%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  /* Open, but no longer matching the filter or search. */
  .item.stale {
    opacity: 0.55;
  }
  .untitled {
    color: var(--text-muted);
    font-style: italic;
  }
  .item-meta {
    font-size: 11px;
    color: var(--text-muted);
  }
  .item-meta {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 4px;
  }
  .mini-tag {
    padding: 0 6px;
    border-radius: 8px;
    font-size: 10px;
    color: var(--text-main);
    background: hsl(var(--hue) 60% 50% / 0.2);
  }
  .group {
    padding: 8px 10px 4px;
    font-size: 11px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--text-muted);
  }
  .project-link.linked {
    border-color: var(--border-focus);
    color: var(--border-focus);
  }
  .project-link {
    max-width: 180px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .empty {
    padding: 12px 10px;
    color: var(--text-muted);
  }

  .detail {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
  }
  .detail-head {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 8px 10px;
    border-bottom: 1px solid var(--border);
  }
  .title {
    flex: 1;
    min-width: 0;
    font-size: 15px;
    font-weight: 600;
  }

  input,
  select {
    background: var(--bg-input);
    color: var(--text-main);
    border: 1px solid var(--border);
    border-radius: 4px;
    padding: 5px 8px;
    font-size: 13px;
    outline: none;
  }
  input:focus,
  select:focus {
    border-color: var(--border-focus);
  }
  button {
    background: var(--bg-input);
    color: var(--text-main);
    border: 1px solid var(--border);
    border-radius: 4px;
    padding: 5px 12px;
    font-size: 12px;
    cursor: pointer;
  }
  button:hover:not(:disabled) {
    border-color: var(--border-focus);
  }
  button:disabled {
    opacity: 0.5;
    cursor: default;
  }
  .primary {
    background: var(--border-focus);
    border-color: var(--border-focus);
    color: var(--accent-text);
  }
  .danger:hover:not(:disabled) {
    border-color: #f87171;
    color: #f87171;
  }
  .copied {
    color: #3fb950;
    border-color: #3fb950;
  }

  .code-editor {
    position: relative;
    flex: 1;
    min-height: 0;
    background: var(--bg-input);
  }
  .code-editor pre,
  .code-editor textarea {
    position: absolute;
    inset: 0;
    margin: 0;
    padding: 12px 14px;
    box-sizing: border-box;
    width: 100%;
    height: 100%;
    border: none;
    font-family: 'Fira Code', Consolas, monospace;
    font-size: 13px;
    line-height: 1.5;
    white-space: pre;
    tab-size: 2;
    overflow: auto;
  }
  .code-editor pre {
    pointer-events: none;
    color: var(--text-main);
    overflow: hidden;
  }
  .code-editor code {
    font: inherit;
    background: none;
    padding: 0;
  }
  .code-editor textarea {
    background: transparent;
    color: transparent;
    caret-color: var(--text-main);
    resize: none;
    outline: none;
    border-radius: 0;
  }
  .code-editor textarea::placeholder {
    color: var(--text-muted);
  }
  .code-editor textarea::selection {
    background: var(--selection);
    color: transparent;
  }
  /* Middle tones, to read on both light and dark themes. */
  .code-editor :global(.hljs-keyword),
  .code-editor :global(.hljs-built_in),
  .code-editor :global(.hljs-type),
  .code-editor :global(.hljs-selector-tag),
  .code-editor :global(.hljs-name) { color: #4f8fe8; }
  .code-editor :global(.hljs-string),
  .code-editor :global(.hljs-attr),
  .code-editor :global(.hljs-attribute) { color: #d0764e; }
  .code-editor :global(.hljs-number),
  .code-editor :global(.hljs-literal) { color: #4fa873; }
  .code-editor :global(.hljs-title),
  .code-editor :global(.hljs-function) { color: #c59a2c; }
  .code-editor :global(.hljs-variable),
  .code-editor :global(.hljs-template-variable),
  .code-editor :global(.hljs-params) { color: #a77bd8; }
  .code-editor :global(.hljs-comment),
  .code-editor :global(.hljs-quote) { color: #7f8a93; font-style: italic; }
  .code-editor :global(.hljs-meta) { color: #8a8f98; }

  .status {
    padding: 6px 12px;
    font-size: 12px;
    color: var(--text-muted);
    border-top: 1px solid var(--border);
    user-select: none;
  }

  .placeholder {
    flex: 1;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 12px;
    color: var(--text-muted);
  }
</style>
