<script lang="ts">
  // The project's Docker containers: whether they're running, their ports, and buttons to
  // start or stop them and open a Postgres one in SQL.
  import Tile from '../Tile.svelte';
  import LinkPicker from '../LinkPicker.svelte';
  import type { TileChrome } from '$lib/projects/projectLayout';
  import { activeProject, linksOf, unlinkFromProject } from '$lib/stores/projectStore';
  import { openLinked } from '$lib/projects/projectItems';
  import { changeContainer, docker, openInSql, refreshDocker, statusOf, type Container } from '$lib/stores/dockerStore';

  let { tile }: { tile: TileChrome; active: boolean } = $props();

  const running = $derived($docker?.state === 'running');
  const items = $derived(
    linksOf($activeProject, 'container').map((link) => ({
      link,
      container: $docker?.state === 'running' ? ($docker.containers.find((c) => c.name === link.target) ?? null) : null,
    })),
  );

  let busy = $state<string | null>(null);
  let error = $state('');

  async function act(c: Container, action: 'start' | 'stop' | 'restart') {
    busy = c.id;
    error = '';
    try {
      await changeContainer(c.id, action);
    } catch (e) {
      error = String(e);
    } finally {
      busy = null;
    }
  }

  const ports = (c: Container) => c.ports.map(([here]) => here).join(', ');
</script>

<Tile title="Docker" icon="docker" count={items.length || null} {...tile}>
  {#snippet actions()}
    <button class="pt-btn" onclick={() => refreshDocker()} title="Look again">Refresh</button>
  {/snippet}

  {#if error}<p class="pt-error">{error}</p>{/if}
  {#if !running && items.length}
    <p class="pt-empty">
      {$docker?.state === 'missing' ? "Docker isn't installed." : $docker?.state === 'error' ? $docker.message : "Docker isn't running."}
      <button class="pt-btn" onclick={() => openLinked('container', '')}>Open Docker</button>
    </p>
  {/if}
  <ul class="pt-list">
    {#each items as { link, container } (link.id)}
      {@const status = container ? statusOf(container) : null}
      <li class="pt-row">
        {#if container && status}
          <button class="pt-open" onclick={() => openLinked('container', container.name)} title="Open Docker">
            <span class="pt-dot" data-tone={status.tone}></span>
            <span class="pt-text">
              <span class="pt-name"><strong>{container.name}</strong> <span class="image">{container.image}</span></span>
              <span class="pt-detail">{status.text}{container.ports.length ? ` · port ${ports(container)}` : ''}</span>
            </span>
          </button>
          {#if container.database?.kind === 'postgres' && container.database.port && container.state === 'running'}
            <button class="pt-btn" onclick={() => openInSql(container, container.database!)} title="Open it in the SQL tool">SQL</button>
          {/if}
          {#if container.state === 'running'}
            <button class="pt-btn" disabled={busy === container.id} onclick={() => act(container, 'stop')}>Stop</button>
          {:else}
            <button class="pt-btn start" disabled={busy === container.id} onclick={() => act(container, 'start')}>Start</button>
          {/if}
        {:else}
          <span class="pt-open muted">
            <span class="pt-dot"></span>
            <span class="pt-text">
              <span class="pt-name">{link.target}</span>
              <span class="pt-detail">{running ? "It's not there any more" : 'Unknown while Docker is off'}</span>
            </span>
          </span>
        {/if}
        <button class="pt-x" onclick={() => unlinkFromProject(link.id)} aria-label="Unlink {link.target}" title="Unlink">×</button>
      </li>
    {:else}
      <li class="pt-empty">No containers linked. Databases made in Docker while you're in the project are added.</li>
    {/each}
  </ul>

  {#snippet footer()}
    <LinkPicker kind="container" />
  {/snippet}
</Tile>

<style>
  .image {
    font-size: 11px;
    color: var(--text-muted);
  }
  .muted {
    color: var(--text-muted);
    cursor: default;
  }
  .start {
    border-color: #4ade8066;
  }
  .pt-open {
    padding-top: 7px;
    padding-bottom: 7px;
  }
</style>
