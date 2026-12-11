<script lang="ts">
  import { invoke } from '@tauri-apps/api/core';
  import { untrack } from 'svelte';
  import { confirmAction, showMessage } from '$lib/utils/confirmDialog';

  let { active, popout = false }: { active: boolean; popout?: boolean } = $props();

  // Matches src-tauri/src/ports.rs.
  type Owner = 'program' | 'container' | 'docker' | 'wsl' | 'windows' | 'own' | 'gone';
  type OpenPort = {
    port: number;
    addresses: string[];
    network: boolean;
    owner: Owner;
    name: string;
    pid: number;
    started: number;
    path: string | null;
    arguments: string;
    folder: string | null;
    container: string | null;
  };

  const REFRESH_MS = 3000;
  /** Why some can't be ended. */
  const REASONS: Partial<Record<Owner, string>> = {
    docker: 'This belongs to Docker itself. Ending it would stop all your containers.',
    wsl: 'This runs inside WSL. Stop it there.',
    windows: 'This is part of Windows.',
    own: 'This is Dev Toolkit.',
    gone: 'The program that opened this has ended, but something it started still holds the port.',
  };

  let ports = $state.raw<OpenPort[]>([]);
  let loaded = $state(false);
  let error = $state('');
  // Starts closed in the small pop-out window, and each window remembers its own.
  const OPEN_KEY = untrack(() => popout) ? 'sysmon-ports-open-popout' : 'sysmon-ports-open';
  let open = $state((localStorage.getItem(OPEN_KEY) ?? (untrack(() => popout) ? '0' : '1')) === '1');
  let filter = $state('');
  let showWindows = $state(localStorage.getItem('sysmon-ports-windows') === '1');
  /** The ones being ended, by key. */
  let ending = $state<Record<string, boolean>>({});

  const keyOf = (p: OpenPort) => `${p.port}:${p.container ?? p.pid}`;

  const listed = $derived(showWindows ? ports : ports.filter((p) => p.owner !== 'windows'));
  const shown = $derived.by(() => {
    const words = filter.trim().toLowerCase().replace(/^(localhost)?:/, '');
    if (!words) return listed;
    // A whole number is looked for at the start, so that 80 finds 8080 but not 1480. Windows'
    // own are found too, as one can be what's in the way.
    if (/^\d+$/.test(words)) return ports.filter((p) => String(p.port).startsWith(words) || String(p.pid) === words);
    return listed.filter((p) => `${nameOf(p)} ${p.folder ?? ''} ${p.arguments}`.toLowerCase().includes(words));
  });

  $effect(() => {
    localStorage.setItem(OPEN_KEY, open ? '1' : '0');
    localStorage.setItem('sysmon-ports-windows', showWindows ? '1' : '0');
  });

  async function refresh() {
    try {
      ports = await invoke<OpenPort[]>('ports_list');
      error = '';
    } catch (e) {
      error = String(e);
    }
    loaded = true;
  }

  $effect(() => {
    if (!active || !open) return;
    let stopped = false;
    let timer: ReturnType<typeof setTimeout>;
    async function look() {
      if (!document.hidden) await refresh();
      if (!stopped) timer = setTimeout(look, REFRESH_MS);
    }
    look();
    return () => {
      stopped = true;
      clearTimeout(timer);
    };
  });

  function nameOf(p: OpenPort): string {
    if (p.owner === 'gone') return 'A program that has ended';
    if (p.owner === 'wsl') return 'A program in WSL';
    if (p.owner === 'docker') return 'Docker';
    return p.name.replace(/\.exe$/i, '');
  }

  /** Which project or script it is, since most dev servers are just "node" or "python". */
  function detailsOf(p: OpenPort): string {
    if (p.owner === 'container') return 'Docker container';
    if (p.owner !== 'program') return '';
    const isOwnFolder = p.folder && p.path?.toLowerCase().startsWith(`${p.folder.toLowerCase()}\\`);
    const folder = isOwnFolder ? '' : (p.folder ?? '');
    const args = folder ? p.arguments.replaceAll(`${folder}\\`, '') : p.arguments;
    return [folder, args].filter(Boolean).join(' · ');
  }

  async function end(p: OpenPort) {
    const name = nameOf(p);
    const isContainer = p.owner === 'container';
    const others = ports.filter((o) => o !== p && o.pid === p.pid && !isContainer).map((o) => o.port);
    const message = isContainer
      ? `Stop the Docker container "${name}"? You can start it again in the Docker tool.`
      : `End "${name}" (PID ${p.pid}) and what it started, to free port ${p.port}?` +
        (p.folder ? `\n\nIt was started in ${p.folder}.` : '') +
        (others.length ? `\n\nIt also listens on ${others.join(', ')}.` : '') +
        '\n\nAnything unsaved in it will be lost.';
    const sure = await confirmAction(message, {
      title: `Port ${p.port}`,
      confirm: isContainer ? 'Stop container' : 'Kill',
      danger: true,
    });
    if (!sure) return;

    const key = keyOf(p);
    ending[key] = true;
    try {
      if (isContainer) await invoke('docker_container', { id: p.container, action: 'stop' });
      else await invoke('ports_kill', { port: p.port, pid: p.pid, started: p.started });
      await refresh();
      // Some are watched by another program, which starts them again right away.
      const again = isContainer ? null : ports.find((o) => o.port === p.port && o.pid !== p.pid && o.owner === 'program');
      if (again) showMessage(`Port ${p.port} is in use again, now by "${nameOf(again)}" (PID ${again.pid}).`, { title: `Port ${p.port}` });
    } catch (e) {
      await refresh();
      showMessage(String(e), { title: `Port ${p.port}` });
    } finally {
      delete ending[key];
    }
  }
</script>

<header>
  <button class="section-toggle" onclick={() => (open = !open)} aria-expanded={open}>
    <span class="chevron" class:closed={!open}>▾</span>
    <h3>Ports</h3>
    {#if open && loaded}<span class="muted small">{listed.length}</span>{/if}
  </button>
  {#if open}
    <span class="tools">
      <label class="toggle" title="Also list the ports of Windows' own programs, which can't be ended">
        <input type="checkbox" bind:checked={showWindows} />
        Windows' own
      </label>
      <input class="filter" type="search" placeholder="Find a port or program" bind:value={filter} aria-label="Find a port or program" />
    </span>
  {/if}
</header>

{#if open}
  {#if error}
    <p class="note" role="alert">{error}</p>
  {:else if !loaded}
    <p class="note">Looking…</p>
  {:else if !shown.length}
    <p class="note">
      {#if /^\s*\d+\s*$/.test(filter)}Nothing is listening on port {filter.trim()}. It's free.{:else if filter.trim()}Nothing found.{:else}Nothing is listening.{/if}
    </p>
  {:else}
    <div class="table-wrap">
      <table>
        <thead>
          <tr>
            <th class="col-port">Port</th>
            <th>Program</th>
            <th class="col-reach">Reachable from</th>
            <th class="col-pid">PID</th>
            <th class="col-end"></th>
          </tr>
        </thead>
        <tbody>
          {#each shown as p (keyOf(p))}
            {@const details = detailsOf(p)}
            <tr>
              <td class="col-port mono">{p.port}</td>
              <td class="program">
                <span class="name" title={p.path ?? nameOf(p)}>{nameOf(p)}</span>
                {#if details}<span class="details" title={details}>{details}</span>{/if}
              </td>
              <td class="col-reach muted" title={p.addresses.join('\n')}>{p.network ? 'Your network' : 'This computer'}</td>
              <td class="col-pid mono muted">{p.owner === 'container' ? '—' : p.pid}</td>
              <td class="col-end">
                {#if REASONS[p.owner]}
                  <span class="muted small why" title={REASONS[p.owner]}>{p.owner === 'windows' ? 'Windows' : p.owner === 'own' ? 'This app' : 'Why not?'}</span>
                {:else}
                  <button
                    class="kill"
                    disabled={ending[keyOf(p)]}
                    aria-label="{p.owner === 'container' ? 'Stop' : 'Kill'} {nameOf(p)} on port {p.port}"
                    onclick={() => end(p)}
                  >{ending[keyOf(p)] ? '…' : p.owner === 'container' ? 'Stop' : 'Kill'}</button>
                {/if}
              </td>
            </tr>
          {/each}
        </tbody>
      </table>
    </div>
  {/if}
{/if}

<style>
  header { display: flex; align-items: center; justify-content: space-between; gap: 8px; flex-wrap: wrap; }
  h3 { margin: 0; font-size: 12px; font-weight: 600; text-transform: uppercase; letter-spacing: 0.04em; color: var(--text-muted); }
  .section-toggle { display: inline-flex; align-items: baseline; gap: 6px; padding: 0; background: none; border: none; color: inherit; cursor: pointer; }
  .chevron { display: inline-block; color: var(--text-muted); transition: transform 0.15s; }
  .chevron.closed { transform: rotate(-90deg); }
  .tools { display: flex; align-items: center; gap: 10px; min-width: 0; }
  .toggle { display: inline-flex; align-items: center; gap: 6px; font-size: 12px; white-space: nowrap; cursor: pointer; }
  .filter {
    width: 180px;
    min-width: 0;
    padding: 3px 8px;
    background: var(--bg-main);
    color: var(--text-main);
    border: 1px solid var(--border);
    border-radius: 4px;
    font-size: 12px;
  }
  .muted { color: var(--text-muted); }
  .small { font-size: 11px; }
  .note { margin: 0; padding: 6px 0; font-size: 12px; color: var(--text-muted); }

  .table-wrap { container-type: inline-size; max-height: 420px; overflow-y: auto; }
  table { width: 100%; border-collapse: collapse; table-layout: fixed; }
  th, td { padding: 4px 6px; text-align: left; }
  th {
    position: sticky;
    top: 0;
    background: var(--bg-panel);
    box-shadow: inset 0 -1px 0 var(--border);
    font-size: 11px;
    font-weight: 600;
    color: var(--text-muted);
  }
  tbody tr:hover { background: var(--hover-bg); }
  .mono { font-family: 'Cascadia Mono', Consolas, monospace; font-size: 12px; font-variant-numeric: tabular-nums; }
  .col-port { width: 56px; }
  td.col-port { font-weight: 600; }
  .col-reach { width: 110px; font-size: 12px; }
  th.col-reach { font-size: 11px; }
  .col-pid { width: 60px; }
  .col-end { width: 66px; text-align: right; }
  .program { overflow: hidden; white-space: nowrap; text-overflow: ellipsis; }
  .details { margin-left: 8px; font-size: 12px; color: var(--text-muted); }
  .why { cursor: help; }
  .kill {
    min-width: 46px;
    padding: 2px 8px;
    background: none;
    color: #f85149;
    border: 1px solid var(--border);
    border-radius: 4px;
    font-size: 12px;
    cursor: pointer;
  }
  .kill:hover:not(:disabled) { background: #da3633; border-color: #da3633; color: white; }
  .kill:disabled { opacity: 0.5; cursor: default; }
  /* Narrow (e.g. the pop-out window): what it is matters more than these. */
  @container (max-width: 560px) {
    .col-reach, .col-pid { display: none; }
    /* Two lines, as the end of the folder is what tells projects apart. */
    .details {
      display: -webkit-box;
      -webkit-box-orient: vertical;
      -webkit-line-clamp: 2;
      line-clamp: 2;
      margin-left: 0;
      overflow: hidden;
      white-space: normal;
      overflow-wrap: anywhere;
    }
  }
</style>
