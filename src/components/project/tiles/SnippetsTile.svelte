<script lang="ts">
  // The project's snippets, with their language, tags and first lines, to open or copy.
  import Tile from '../Tile.svelte';
  import LinkPicker from '../LinkPicker.svelte';
  import type { TileChrome } from '$lib/projects/projectLayout';
  import { activeProject, linksOf, unlinkFromProject } from '$lib/stores/projectStore';
  import { openLinked } from '$lib/projects/projectItems';
  import { SNIPPET_LANGUAGES, snippets, tagHue } from '$lib/stores/snippetStore';

  let { tile }: { tile: TileChrome; active: boolean } = $props();

  const items = $derived(
    linksOf($activeProject, 'snippet').map((link) => ({ link, snippet: $snippets.find((s) => s.id === link.target) ?? null })),
  );

  let copied = $state<string | null>(null);
  async function copy(id: string, code: string) {
    await navigator.clipboard.writeText(code);
    copied = id;
    setTimeout(() => {
      if (copied === id) copied = null;
    }, 1200);
  }

  const preview = (code: string) => code.split('\n').filter((l) => l.trim()).slice(0, 3).join('\n');
  const language = (id: string) => SNIPPET_LANGUAGES.find((l) => l.id === id)?.label ?? id;
</script>

<Tile title="Snippets" icon="snippets" count={items.length || null} {...tile}>
  <ul class="pt-list">
    {#each items as { link, snippet } (link.id)}
      <li class="snippet">
        {#if snippet}
          <div class="pt-row">
            <button class="pt-open" onclick={() => openLinked('snippet', snippet.id)} title="Open it in Snippets">
              <span class="pt-name title">{snippet.title.trim() || 'Untitled snippet'}</span>
              <span class="pt-chip">{language(snippet.language)}</span>
            </button>
            <button class="pt-btn" onclick={() => copy(snippet.id, snippet.code)}>{copied === snippet.id ? 'Copied' : 'Copy'}</button>
            <button class="pt-x" onclick={() => unlinkFromProject(link.id)} aria-label="Unlink it" title="Unlink">×</button>
          </div>
          {#if snippet.tags.length}
            <div class="tags">
              {#each snippet.tags as tag (tag)}
                <span class="tag" style:--tag-hue={tagHue(tag)}>{tag}</span>
              {/each}
            </div>
          {/if}
          {#if snippet.code.trim()}
            <button class="code" onclick={() => openLinked('snippet', snippet.id)} tabindex="-1">{preview(snippet.code)}</button>
          {/if}
        {:else}
          <div class="pt-row">
            <span class="pt-open gone">{link.label || 'A snippet'} (gone)</span>
            <button class="pt-x" onclick={() => unlinkFromProject(link.id)} aria-label="Unlink it" title="Unlink">×</button>
          </div>
        {/if}
      </li>
    {:else}
      <li class="pt-empty">No snippets linked. New snippets made while you're in the project are added.</li>
    {/each}
  </ul>

  {#snippet footer()}
    <LinkPicker kind="snippet" />
  {/snippet}
</Tile>

<style>
  .snippet + .snippet {
    margin-top: 6px;
    padding-top: 6px;
    border-top: 1px solid var(--border);
  }
  .title {
    font-weight: 600;
  }
  .tags {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
    padding: 0 6px 4px;
  }
  .tag {
    font-size: 10.5px;
    padding: 0 6px;
    border-radius: 8px;
    background: hsl(var(--tag-hue) 60% 50% / 0.18);
    color: hsl(var(--tag-hue) 70% 72%);
  }
  .code {
    display: block;
    width: calc(100% - 12px);
    margin: 0 6px 2px;
    padding: 6px 8px;
    border: none;
    border-left: 2px solid var(--accent);
    border-radius: 4px;
    background: var(--bg-main);
    color: var(--text-muted);
    font-family: var(--font-mono, 'Cascadia Code', Consolas, monospace);
    font-size: 11px;
    line-height: 1.45;
    text-align: left;
    white-space: pre;
    overflow: hidden;
    text-overflow: ellipsis;
    cursor: pointer;
  }
  .gone {
    color: var(--text-muted);
    font-style: italic;
  }
</style>
