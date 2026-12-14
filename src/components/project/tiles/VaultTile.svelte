<script lang="ts">
  // The project's Vault nodes, with the notes in each, to go straight to one.
  import Tile from '../Tile.svelte';
  import LinkPicker from '../LinkPicker.svelte';
  import type { TileChrome } from '$lib/projects/projectLayout';
  import { activeProject, linksOf, unlinkFromProject } from '$lib/stores/projectStore';
  import { openLinked } from '$lib/projects/projectItems';
  import { openNote, vaultNodes, vaultNotes } from '$lib/stores/vaultStore';
  import { goTo } from '$lib/commands/goTo';

  let { tile }: { tile: TileChrome; active: boolean } = $props();

  let error = $state('');

  const nodes = $derived(
    linksOf($activeProject, 'vault-node').map((link) => {
      const notes = $vaultNotes
        .filter((n) => n.path.startsWith(link.target + '/') && n.content !== null)
        .map((n) => {
          const inside = n.path.slice(link.target.length + 1).split('/');
          return { path: n.path, name: inside.pop()!.replace(/\.md$/i, ''), folder: inside.join(' / ') };
        })
        .sort((a, b) => a.folder.localeCompare(b.folder) || a.name.localeCompare(b.name, undefined, { numeric: true }));
      return { link, name: link.target.split('/').pop() || link.target, there: $vaultNodes.includes(link.target), notes };
    }),
  );
  const count = $derived(nodes.reduce((n, node) => n + node.notes.length, 0));

  async function open(path: string) {
    error = '';
    try {
      goTo('vault');
      await openNote(path, null, 'tab');
    } catch (e) {
      error = String(e);
    }
  }
</script>

<Tile title="Vault" icon="vault" count={count || null} {...tile}>
  {#if error}<p class="pt-error">{error}</p>{/if}
  {#each nodes as node (node.link.id)}
    <div class="node">
      <div class="pt-row head">
        <button class="pt-open" onclick={() => openLinked('vault-node', node.link.target)} title="Show it in the Vault" disabled={!node.there}>
          <span class="folder-icon" aria-hidden="true">▾</span>
          <span class="pt-text">
            <span class="pt-name">{node.name}{node.there ? '' : ' (gone)'}</span>
            {#if node.link.target.includes('/')}<span class="pt-detail">{node.link.target}</span>{/if}
          </span>
          {#if node.link.main}<span class="pt-chip" title="New notes go here while you're in the project">Main</span>{/if}
        </button>
        <button class="pt-x" onclick={() => unlinkFromProject(node.link.id)} aria-label="Unlink {node.name}" title="Unlink">×</button>
      </div>
      <ul class="pt-list notes">
        {#each node.notes as note (note.path)}
          <li class="pt-row">
            <button class="pt-open" onclick={() => open(note.path)} title="Open it in the Vault">
              <span class="pt-text">
                <span class="pt-name">{note.name}</span>
                {#if note.folder}<span class="pt-detail">{note.folder}</span>{/if}
              </span>
            </button>
          </li>
        {:else}
          {#if node.there}<li class="pt-empty">No notes in it yet.</li>{/if}
        {/each}
      </ul>
    </div>
  {:else}
    <p class="pt-empty">No Vault node linked. Its notes will be listed here.</p>
  {/each}

  {#snippet footer()}
    <LinkPicker kind="vault-node" />
  {/snippet}
</Tile>

<style>
  .node + .node {
    margin-top: 8px;
  }
  .head .pt-name {
    font-weight: 600;
  }
  .folder-icon {
    color: var(--accent);
    font-size: 11px;
  }
  .notes {
    margin-left: 14px;
    padding-left: 6px;
    border-left: 2px solid var(--accent-soft);
  }
</style>
