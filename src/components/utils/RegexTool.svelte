<script lang="ts">
  import { onDestroy } from 'svelte';
  import type { RegexMatch, RegexResponse } from '$lib/devutils/regex';
  import CopyButton from './CopyButton.svelte';

  const FLAGS = [
    { f: 'g', title: 'Global: replace every match (matches are always listed)' },
    { f: 'i', title: 'Ignore case' },
    { f: 'm', title: 'Multiline: ^ and $ match at each line' },
    { f: 's', title: 'Dot matches line breaks too' },
    { f: 'u', title: 'Unicode' },
    { f: 'y', title: 'Sticky: match only at lastIndex' },
  ];
  /** A pattern that runs longer than this is stopped (e.g. catastrophic backtracking). */
  const TIMEOUT_MS = 1500;

  let pattern = $state(localStorage.getItem('devutils-regex') ?? '(?<year>\\d{4})-(?<month>\\d{2})-(?<day>\\d{2})');
  let flags = $state(localStorage.getItem('devutils-regex-flags') ?? 'g');
  let text = $state('Released 2024-01-31, patched 2024-02-15.\nNext review: 2025-06-01');
  let useReplace = $state(false);
  let replacement = $state('$<day>/$<month>/$<year>');

  let matches = $state<RegexMatch[]>([]);
  let truncated = $state(false);
  let replaced = $state<string | null>(null);
  let error = $state<string | null>(null);
  let busy = $state(false);

  $effect(() => {
    localStorage.setItem('devutils-regex', pattern);
    localStorage.setItem('devutils-regex-flags', flags);
  });

  // ---- Worker: the pattern runs off the main thread ----
  let worker: Worker | null = null;
  let seq = 0;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let debounce: ReturnType<typeof setTimeout> | undefined;

  function getWorker() {
    if (!worker) {
      worker = new Worker(new URL('../../lib/devutils/regexWorker.ts', import.meta.url), { type: 'module' });
      worker.onmessage = (e: MessageEvent<RegexResponse>) => {
        const r = e.data;
        if (r.id !== seq) return; // an older request
        clearTimeout(timer);
        busy = false;
        if (r.ok) {
          error = null;
          matches = r.matches;
          truncated = r.truncated;
          replaced = r.replaced;
        } else {
          error = r.error;
          matches = [];
          replaced = null;
        }
      };
    }
    return worker;
  }

  function run(p: string, fl: string, t: string, rep: string | null) {
    const id = ++seq;
    if (!p) {
      busy = false;
      error = null;
      matches = [];
      replaced = null;
      return;
    }
    busy = true;
    getWorker().postMessage({ id, pattern: p, flags: fl, text: t, replacement: rep });
    clearTimeout(timer);
    timer = setTimeout(() => {
      if (id !== seq) return;
      // Stuck: throw the worker away; the next run makes a fresh one.
      worker?.terminate();
      worker = null;
      busy = false;
      matches = [];
      replaced = null;
      error = `Stopped after ${TIMEOUT_MS / 1000} s. The pattern is probably backtracking without end (e.g. nested quantifiers like (a+)+).`;
    }, TIMEOUT_MS);
  }

  $effect(() => {
    const args = [pattern, flags, text, useReplace ? replacement : null] as const;
    clearTimeout(debounce);
    debounce = setTimeout(() => run(...args), 120);
  });

  onDestroy(() => {
    clearTimeout(timer);
    clearTimeout(debounce);
    worker?.terminate();
  });

  function toggle(f: string) {
    flags = flags.includes(f) ? flags.replace(f, '') : [...FLAGS.map((x) => x.f)].filter((x) => flags.includes(x) || x === f).join('');
  }

  // ---- Highlighting behind the textarea ----
  let backdrop = $state<HTMLDivElement>();
  let pieces = $derived.by(() => {
    const out: { text: string; mark: number | null }[] = [];
    let at = 0;
    matches.forEach((m, i) => {
      if (m.index < at) return;
      if (m.index > at) out.push({ text: text.slice(at, m.index), mark: null });
      // Empty matches still get a thin marker.
      out.push({ text: m.text || '​', mark: i });
      at = m.end;
    });
    out.push({ text: text.slice(at) + '\n', mark: null });
    return out;
  });

  function syncScroll(e: Event) {
    const ta = e.currentTarget as HTMLTextAreaElement;
    if (backdrop) {
      backdrop.scrollTop = ta.scrollTop;
      backdrop.scrollLeft = ta.scrollLeft;
    }
  }

  const lineOf = (i: number) => text.slice(0, i).split('\n').length;
</script>

<div class="du-head">
  <h2>Regex</h2>
  <span class="du-note">JavaScript syntax</span>
</div>

<div class="pattern-row">
  <span class="slash">/</span>
  <input class="du-input pattern" bind:value={pattern} placeholder="pattern" spellcheck="false" aria-label="Pattern" />
  <span class="slash">/</span>
  <div class="flags">
    {#each FLAGS as fl (fl.f)}
      <button class="flag" class:on={flags.includes(fl.f)} onclick={() => toggle(fl.f)} title={fl.title}>{fl.f}</button>
    {/each}
  </div>
</div>

<div class="du-status">
  {#if error}
    <span class="du-err">✗ {error}</span>
  {:else if busy}
    Running…
  {:else if pattern}
    <span class={matches.length ? 'du-ok' : ''}>{matches.length}{truncated ? '+' : ''} match{matches.length === 1 ? '' : 'es'}</span>
    {#if truncated}<span class="du-warn"> · only the first {matches.length} are shown</span>{/if}
  {/if}
</div>

<div class="du-panes">
  <div class="du-pane">
    <div class="du-label">Test text</div>
    <div class="editor">
      <div class="backdrop du-text wrap" bind:this={backdrop} aria-hidden="true">
        {#each pieces as p, i (i)}{#if p.mark === null}{p.text}{:else}<mark class:alt={p.mark % 2 === 1}>{p.text}</mark>{/if}{/each}
      </div>
      <textarea class="du-text wrap overlay" bind:value={text} onscroll={syncScroll} spellcheck="false" aria-label="Test text"></textarea>
    </div>
  </div>

  <div class="du-pane">
    <div class="du-label">
      Matches
      <span class="du-spacer"></span>
      <label class="du-check"><input type="checkbox" bind:checked={useReplace} /> Replace</label>
    </div>
    {#if useReplace}
      <input class="du-input" bind:value={replacement} placeholder="Replacement: $1, $<name>, $& (whole match)" spellcheck="false" />
      <div class="du-label">Result <span class="du-spacer"></span><CopyButton text={replaced ?? ''} /></div>
      <textarea class="du-text wrap result" readonly value={replaced ?? ''}></textarea>
    {/if}
    <div class="match-list">
      {#each matches.slice(0, 200) as m, i (i)}
        <div class="match">
          <div class="match-head">
            <span class="num">#{i + 1}</span>
            <code class="mtext">{m.text || '(empty)'}</code>
            <span class="du-note">line {lineOf(m.index)} · {m.index}–{m.end}</span>
          </div>
          {#each m.groups as g (g.name)}
            <div class="group"><span class="gname">{g.name}</span><code>{g.value ?? '(not matched)'}</code></div>
          {/each}
        </div>
      {/each}
      {#if matches.length > 200}<p class="du-note">…and {matches.length - 200} more.</p>{/if}
    </div>
  </div>
</div>

<style>
  .pattern-row {
    display: flex;
    align-items: center;
    gap: 4px;
  }
  .slash {
    font-family: 'Cascadia Mono', Consolas, monospace;
    font-size: 16px;
    color: var(--text-muted);
  }
  .pattern {
    flex: 1;
    font-size: 14px;
  }
  .flags {
    display: flex;
    gap: 2px;
    margin-left: 6px;
  }
  .flag {
    width: 24px;
    height: 24px;
    border-radius: 4px;
    border: 1px solid var(--border);
    background: var(--bg-input);
    color: var(--text-muted);
    font-family: 'Cascadia Mono', Consolas, monospace;
    cursor: pointer;
  }
  .flag.on {
    background: var(--selection);
    border-color: var(--border-focus);
    color: var(--text-main);
  }
  .editor {
    position: relative;
    flex: 1;
    min-height: 160px;
    display: flex;
  }
  /* The textarea is see-through; the highlighted copy of the text sits behind it. */
  .backdrop,
  .overlay {
    position: absolute;
    inset: 0;
    margin: 0;
    overflow: auto;
  }
  .backdrop {
    color: transparent;
    pointer-events: none;
    scrollbar-width: none;
  }
  .overlay {
    background: transparent !important;
    caret-color: var(--text-main);
  }
  mark {
    color: transparent;
    background: rgba(59, 130, 246, 0.35);
    border-radius: 2px;
    box-shadow: 0 0 0 1px rgba(59, 130, 246, 0.6);
  }
  mark.alt {
    background: rgba(163, 113, 247, 0.35);
    box-shadow: 0 0 0 1px rgba(163, 113, 247, 0.6);
  }
  .result {
    flex: none;
    height: 100px;
  }
  .match-list {
    flex: 1;
    overflow: auto;
    display: flex;
    flex-direction: column;
    gap: 6px;
    min-height: 0;
  }
  .match {
    border: 1px solid var(--border);
    border-radius: 4px;
    padding: 6px 8px;
    background: var(--bg-panel);
  }
  .match-head {
    display: flex;
    align-items: baseline;
    gap: 8px;
  }
  .num {
    font-size: 11px;
    color: var(--text-muted);
  }
  code {
    font-family: 'Cascadia Mono', Consolas, monospace;
    font-size: 12px;
    word-break: break-all;
  }
  .mtext {
    flex: 1;
  }
  .group {
    display: flex;
    gap: 8px;
    padding-left: 22px;
    margin-top: 2px;
  }
  .gname {
    font-size: 11px;
    color: var(--text-muted);
    min-width: 60px;
  }
</style>
