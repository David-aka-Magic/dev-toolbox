<script lang="ts">
  // The project's database connections, each tried when the page opens to show whether it
  // can be reached.
  import { untrack } from 'svelte';
  import Tile from '../Tile.svelte';
  import LinkPicker from '../LinkPicker.svelte';
  import type { TileChrome } from '$lib/projects/projectLayout';
  import { activeProject, linksOf, unlinkFromProject } from '$lib/stores/projectStore';
  import { openLinked } from '$lib/projects/projectItems';
  import { sqlConnections, testConnection, type SqlConnection } from '$lib/stores/sqlStore';

  let { tile, active }: { tile: TileChrome; active: boolean } = $props();

  type Status = { tone: 'busy' | 'good' | 'bad'; text: string };

  const items = $derived(
    linksOf($activeProject, 'sql').map((link) => ({ link, connection: $sqlConnections.find((c) => c.id === link.target) ?? null })),
  );

  let statuses = $state<Record<string, Status>>({});

  async function check(connection: SqlConnection) {
    statuses[connection.id] = { tone: 'busy', text: 'Checking…' };
    try {
      const version = await testConnection(connection);
      statuses[connection.id] = { tone: 'good', text: `Connected · Postgres ${version.split(' ')[0]}` };
    } catch (e) {
      const message = String(e);
      statuses[connection.id] = /password/i.test(message)
        ? { tone: 'bad', text: 'Needs a password: open it in SQL to enter one' }
        : { tone: 'bad', text: message.split('\n')[0] };
    }
  }

  const checkAll = () => items.forEach(({ connection }) => connection && check(connection));

  // Each time the page is opened, and when one is linked.
  let checkedFor = '';
  $effect(() => {
    const ids = items.map((i) => i.link.target).join();
    if (!active) {
      checkedFor = '';
      return;
    }
    if (ids === checkedFor) return;
    checkedFor = ids;
    untrack(checkAll);
  });
</script>

<Tile title="Databases" icon="sql" count={items.length || null} {...tile}>
  {#snippet actions()}
    {#if items.length}<button class="pt-btn" onclick={checkAll} title="Try each connection again">Check again</button>{/if}
  {/snippet}

  <ul class="pt-list">
    {#each items as { link, connection } (link.id)}
      {@const status = connection ? statuses[connection.id] : undefined}
      <li class="pt-row">
        {#if connection}
          <button class="pt-open" onclick={() => openLinked('sql', connection.id)} title="Open it in SQL">
            <span class="pt-dot" data-tone={status?.tone ?? 'off'}></span>
            <span class="pt-text">
              <span class="pt-name"><strong>{connection.name}</strong> <span class="where">{connection.host}:{connection.port}/{connection.database}</span></span>
              <span class="pt-detail status" data-tone={status?.tone}>{status?.text ?? 'Not checked yet'}</span>
            </span>
          </button>
        {:else}
          <span class="pt-open gone">{link.label || 'A connection'} (gone)</span>
        {/if}
        <button class="pt-x" onclick={() => unlinkFromProject(link.id)} aria-label="Unlink it" title="Unlink">×</button>
      </li>
    {:else}
      <li class="pt-empty">No connections linked. New ones made while you're in the project are added.</li>
    {/each}
  </ul>

  {#snippet footer()}
    <LinkPicker kind="sql" />
  {/snippet}
</Tile>

<style>
  .where {
    font-size: 11px;
    color: var(--text-muted);
  }
  .status[data-tone='good'] {
    color: #4ade80;
  }
  .status[data-tone='bad'] {
    color: #f87171;
  }
  .gone {
    color: var(--text-muted);
    font-style: italic;
  }
  .pt-open {
    padding-top: 7px;
    padding-bottom: 7px;
  }
</style>
