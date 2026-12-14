<script lang="ts">
  import { openUrl } from '@tauri-apps/plugin-opener';
  import ContainerCard from './ContainerCard.svelte';
  import DeleteModal from './DeleteModal.svelte';
  import LogsModal from './LogsModal.svelte';
  import NewDatabaseModal from './NewDatabaseModal.svelte';
  import {
    KINDS, cancelCreate, deleteContainer, dismissPending, docker, logsToShow, pendingDatabases, refreshDocker,
    startDocker, stopDocker, type Container, type NewDatabase, type Pending,
  } from '$lib/stores/dockerStore';
  import { registerToolCommands } from '$lib/stores/commandStore';
  import { confirmAction, showMessage } from '$lib/utils/confirmDialog';
  import { activeProject, forgetLinkedTarget, projectLinks } from '$lib/stores/projectStore';

  let { active = false }: { active?: boolean } = $props();

  let modalOpen = $state(false);
  let retry = $state<NewDatabase | null>(null);
  let logsOf = $state<Container | null>(null);
  let toDelete = $state<Container | null>(null);
  let deleting = $state<Record<string, boolean>>({});
  let deleteErrors = $state<Record<string, string>>({});
  let desktop = $state<'' | 'starting' | 'stopping'>('');
  let desktopError = $state('');

  const all = $derived($docker?.state === 'running' ? $docker.containers : []);
  // One that's being made shows as that, until it's done.
  const making = $derived($pendingDatabases.filter((p) => !p.error).map((p) => p.request.name));
  // In a project, its containers come first. They're known by name, as a container's id
  // changes when it's made again.
  const isLinked = (c: Container) => $projectLinks.has('container', c.name);
  const linkedFirst = (list: Container[]) => [...list.filter(isLinked), ...list.filter((c) => !isLinked(c))];
  const databases = $derived(linkedFirst(all.filter((c) => c.database && !making.includes(c.name))));
  const others = $derived(linkedFirst(all.filter((c) => !c.database)));
  const isStarting = $derived(all.some((c) => c.health === 'starting'));

  // Things change outside the app too, so it keeps looking while it's on screen.
  $effect(() => {
    if (!active) return;
    const every = isStarting ? 1500 : 4000;
    const look = () => {
      if (!document.hidden) refreshDocker();
    };
    look();
    const timer = setInterval(look, every);
    document.addEventListener('visibilitychange', look);
    return () => {
      clearInterval(timer);
      document.removeEventListener('visibilitychange', look);
    };
  });

  $effect(() => {
    const id = $logsToShow;
    const container = id && all.find((c) => c.id === id);
    if (!container) return;
    $logsToShow = null;
    logsOf = container;
  });

  const isRunning = $derived($docker?.state === 'running');
  $effect(() => {
    if (!isRunning) return;
    return registerToolCommands('docker', [
      { id: 'docker:new', title: 'New database', group: 'Docker', keywords: 'create start container postgres mysql mariadb mongodb redis', anywhere: true, run: () => openNew(null) },
      { id: 'docker:stop', title: 'Stop Docker', group: 'Docker', keywords: 'desktop quit', anywhere: true, run: stop },
    ]);
  });

  async function changeDesktop(to: 'starting' | 'stopping', work: () => Promise<void>) {
    desktop = to;
    desktopError = '';
    try {
      await work();
    } catch (e) {
      desktopError = String(e);
    } finally {
      desktop = '';
    }
  }

  async function stop() {
    const running = all.filter((c) => c.state === 'running').map((c) => c.name);
    const message = running.length
      ? `This also stops what's running in it: ${running.join(', ')}. No data is lost.`
      : 'Nothing is running in it now.';
    if (await confirmAction(message, { title: 'Stop Docker', confirm: 'Stop Docker' })) changeDesktop('stopping', stopDocker);
  }

  function openNew(from: NewDatabase | null) {
    retry = from;
    modalOpen = true;
  }

  async function remove(container: Container, deleteData: boolean) {
    const { id } = container;
    toDelete = null;
    deleting[id] = true;
    deleteErrors[id] = '';
    try {
      await deleteContainer(id, deleteData);
      forgetLinkedTarget('container', container.name).catch((e) => console.error('Could not unlink the container:', e));
    } catch (e) {
      deleteErrors[id] = String(e);
      // Its card is gone when only its data couldn't be deleted.
      if (!all.some((c) => c.id === id)) showMessage(String(e), { title: 'Delete' });
    } finally {
      delete deleting[id];
    }
  }

  function progressText({ progress, cancelling, request }: Pending): string {
    if (cancelling) return 'Cancelling…';
    if (progress?.step === 'creating') return 'Creating…';
    if (progress?.step !== 'downloading') return 'Getting ready…';
    const label = `Downloading ${KINDS[request.kind].label} ${request.version}`;
    return progress.total ? `${label}: ${progress.done} of ${progress.total} parts` : `${label}…`;
  }
</script>

<NewDatabaseModal open={modalOpen} {retry} onclose={() => (modalOpen = false)} />
<LogsModal container={active ? logsOf : null} onclose={() => (logsOf = null)} />
<DeleteModal container={toDelete} onclose={() => (toDelete = null)} ondelete={remove} />

{#snippet card(container: Container)}
  <ContainerCard
    {container}
    deleting={!!deleting[container.id]}
    error={deleteErrors[container.id]}
    onlogs={() => (logsOf = container)}
    ondelete={() => (toDelete = container)}
  />
{/snippet}

<div class="home">
  <div class="inner">
    {#if desktopError}<pre class="error" role="alert">{desktopError}</pre>{/if}

    {#if desktop}
      <div class="message" role="status">
        <h2>{desktop === 'starting' ? 'Starting Docker…' : 'Stopping Docker…'}</h2>
        <p>{desktop === 'starting' ? 'This can take a minute.' : 'The databases get time to finish what they’re doing.'}</p>
      </div>
    {:else if !$docker}
      <div class="message" role="status"><p>Looking for Docker…</p></div>
    {:else if $docker.state === 'missing'}
      <div class="message">
        <h2>Docker isn't installed</h2>
        <p>Docker Desktop runs databases on your computer without installing each of them. Once it's installed and set up, it shows here by itself.</p>
        <button class="primary" onclick={() => openUrl('https://www.docker.com/products/docker-desktop/')}>Get Docker Desktop</button>
      </div>
    {:else if $docker.state === 'stopped'}
      <div class="message">
        <h2>Docker isn't running</h2>
        <p>Start it to see and use your databases.</p>
        <button class="primary" onclick={() => changeDesktop('starting', startDocker)}>Start Docker</button>
      </div>
    {:else if $docker.state === 'error'}
      <div class="message">
        <h2>Docker has a problem</h2>
        <pre class="error" role="alert">{$docker.message}</pre>
        <button onclick={refreshDocker}>Try again</button>
      </div>
    {:else}
      <div class="top">
        <h2>Databases</h2>
        <button onclick={stop}>Stop Docker</button>
        <button class="primary" onclick={() => openNew(null)}>+ New database</button>
      </div>

      {#each $pendingDatabases as pending (pending.request.name)}
        <div class="pending">
          <span class="badge" style:background={KINDS[pending.request.kind].color} aria-hidden="true">{KINDS[pending.request.kind].short}</span>
          <div class="about">
            <strong>{pending.request.name}</strong>
            {#if pending.error}
              <pre class="error" role="alert">{pending.error}</pre>
            {:else}
              <span role="status">{progressText(pending)}</span>
              {#if pending.progress?.step === 'downloading'}
                <progress value={pending.progress.total ? pending.progress.done / pending.progress.total : undefined}></progress>
              {/if}
            {/if}
          </div>
          {#if pending.error}
            <button class="primary" onclick={() => openNew(pending.request)}>Change…</button>
            <button onclick={() => dismissPending(pending.request.name)}>Dismiss</button>
          {:else if pending.progress?.step !== 'creating'}
            <button disabled={pending.cancelling} onclick={() => cancelCreate(pending.request.name)}>Cancel</button>
          {/if}
        </div>
      {/each}

      {#each databases as container (container.id)}
        {@render card(container)}
      {:else}
        {#if !$pendingDatabases.length}
          <p class="empty">No databases yet. Create one, and it's ready to connect to in a moment.</p>
        {/if}
      {/each}

      {#if others.length}
        <h3>Other containers</h3>
        {#each others as container (container.id)}
          {@render card(container)}
        {/each}
      {/if}
    {/if}
  </div>
</div>

<style>
  .home { height: 100%; overflow: auto; }
  .inner { max-width: 760px; margin: 0 auto; padding: 32px 24px; }
  .top { display: flex; align-items: center; gap: 8px; margin-bottom: 16px; }
  .top h2 { flex: 1; }
  h2 { margin: 0; font-size: 18px; font-weight: 600; user-select: none; }
  h3 { margin: 28px 0 12px; font-size: 14px; font-weight: 600; color: var(--text-muted); user-select: none; }
  .message { display: flex; flex-direction: column; align-items: center; gap: 12px; padding-top: 80px; text-align: center; }
  .message p { margin: 0 0 4px; max-width: 420px; font-size: 13px; line-height: 1.5; color: var(--text-muted); }
  .empty { margin: 0; padding: 20px 0; font-size: 13px; color: var(--text-muted); user-select: none; }

  .pending {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 12px 14px;
    margin-bottom: 8px;
    background: var(--bg-panel);
    border: 1px dashed var(--border);
    border-radius: 6px;
  }
  .badge {
    flex: none;
    width: 34px;
    height: 34px;
    margin-right: 4px;
    display: grid;
    place-items: center;
    border-radius: 6px;
    color: white;
    font-size: 13px;
    font-weight: 600;
    user-select: none;
  }
  .about { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 4px; font-size: 13px; }
  .about span { color: var(--text-muted); font-size: 12px; }
  progress { width: 100%; height: 6px; accent-color: var(--border-focus); }

  button {
    flex: none;
    background: var(--bg-input);
    color: var(--text-main);
    border: 1px solid var(--border);
    border-radius: 4px;
    padding: 5px 12px;
    font-size: 12px;
    cursor: pointer;
  }
  button:hover:not(:disabled) { border-color: var(--border-focus); }
  button:disabled { opacity: 0.5; cursor: default; }
  .primary { background: var(--border-focus); border-color: var(--border-focus); color: var(--accent-text); }
  .error {
    margin: 0;
    color: #f87171;
    font-size: 12px;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    user-select: text;
  }
</style>
