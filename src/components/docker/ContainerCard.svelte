<script lang="ts">
  import {
    KINDS, changeContainer, connectionUrl, openCommandLine, openInSql, statusOf, type Container,
  } from '$lib/stores/dockerStore';
  import { activeProject, projectLinks, toggleProjectLink } from '$lib/stores/projectStore';

  let {
    container,
    deleting = false,
    error = '',
    onlogs,
    ondelete,
  }: {
    container: Container;
    deleting?: boolean;
    /** Why it couldn't be deleted. */
    error?: string;
    onlogs: () => void;
    ondelete: () => void;
  } = $props();

  let expanded = $state(false);
  let showPassword = $state(false);
  let doing = $state('');
  let problem = $state('');
  let copied = $state('');

  const db = $derived(container.database);
  const kind = $derived(db && KINDS[db.kind]);
  const url = $derived(db && connectionUrl(db));
  const running = $derived(container.state === 'running');
  const isOn = $derived(['running', 'restarting', 'paused'].includes(container.state));
  const status = $derived(deleting ? { text: 'Deleting…', tone: 'busy' } : doing ? { text: doing, tone: 'busy' } : statusOf(container));
  const busy = $derived(deleting || !!doing);
  const linked = $derived($projectLinks.has('container', container.name));

  const fields = $derived.by(() => {
    if (!db) {
      const ports = container.ports.map(([outside, inside]) => `localhost:${outside} (${inside} inside)`).join(', ');
      return [
        ['Image', container.image],
        ['Address', ports],
      ].filter(([, value]) => value);
    }
    return [
      ['Host', db.port ? 'localhost' : ''],
      ['Port', String(db.port ?? '')],
      ['User', db.user],
      ['Password', db.password ?? ''],
      ['Database', db.database],
    ].filter(([, value]) => value);
  });

  async function run(text: string, work: () => Promise<void>) {
    doing = text;
    problem = '';
    try {
      await work();
    } catch (e) {
      problem = String(e);
    } finally {
      doing = '';
    }
  }

  async function copy(what: string, value: string) {
    await navigator.clipboard.writeText(value);
    copied = what;
    setTimeout(() => {
      if (copied === what) copied = '';
    }, 1500);
  }
</script>

<div class="card" class:linked>
  <div class="head">
    {#if kind}<span class="badge" style:background={kind.color} aria-hidden="true">{kind.short}</span>{/if}
    <div class="about">
      <strong title={container.name}>{container.name}{#if linked && $activeProject}<span class="in-project">In {$activeProject.name}</span>{/if}</strong>
      <span class="sub">
        {#if db && kind}{kind.label} {db.version}{db.port ? ` · localhost:${db.port}` : ' · only for other containers'}{:else}{container.image}{/if}{container.project ? ` · ${container.project}` : ''}
      </span>
      <span class="status {status.tone}"><i></i>{status.text}</span>
    </div>
    {#if db?.kind === 'postgres' && db.port && running}
      <button disabled={busy} onclick={() => run('Opening…', () => openInSql(container, db))}>Open in SQL</button>
    {/if}
    {#if isOn}
      <button disabled={busy} onclick={() => run('Stopping…', () => changeContainer(container.id, 'stop'))}>Stop</button>
    {:else}
      <button class="primary" disabled={busy} onclick={() => run('Starting…', () => changeContainer(container.id, 'start'))}>Start</button>
    {/if}
    {#if $activeProject}
      <button
        class="link"
        class:on={linked}
        onclick={() => toggleProjectLink('container', container.name, container.name)}
        title={linked ? `Take it out of ${$activeProject.name}` : `Add it to ${$activeProject.name}, so it comes first while you're in it`}
        aria-label={linked ? `Take ${container.name} out of ${$activeProject.name}` : `Add ${container.name} to ${$activeProject.name}`}
      >
        <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true">
          <path d="M10 13a5 5 0 0 0 7.54.54l3-3a5 5 0 0 0-7.07-7.07l-1.72 1.71"/>
          <path d="M14 11a5 5 0 0 0-7.54-.54l-3 3a5 5 0 0 0 7.07 7.07l1.71-1.71"/>
        </svg>
      </button>
    {/if}
    <button class="more" aria-expanded={expanded} aria-label="Details of {container.name}" title={expanded ? 'Less' : 'Details'}
      onclick={() => (expanded = !expanded)}>
      <svg class:up={expanded} width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><polyline points="6 9 12 15 18 9"></polyline></svg>
    </button>
  </div>

  {#if problem || error}<pre class="error" role="alert">{problem || error}</pre>{/if}

  {#if expanded}
    <div class="details">
      <dl>
        {#each fields as [label, value]}
          <dt>{label}</dt>
          <dd>
            <code>{label === 'Password' && !showPassword ? '••••••••••' : value}</code>
            {#if label === 'Password'}
              <button class="link" onclick={() => (showPassword = !showPassword)}>{showPassword ? 'Hide' : 'Show'}</button>
            {/if}
            {#if db}<button class="link" aria-label="Copy {label}" onclick={() => copy(label, value)}>{copied === label ? 'Copied' : 'Copy'}</button>{/if}
          </dd>
        {/each}
      </dl>
      {#if db && db.password === null}<p class="note">Its password isn't known here. It's kept somewhere else, like in a file.</p>{/if}
      <div class="actions">
        {#if url}<button onclick={() => copy('url', url)}>{copied === 'url' ? 'Copied' : 'Copy connection URL'}</button>{/if}
        {#if db && running}<button onclick={() => openCommandLine(container, db)}>Open command line</button>{/if}
        <button onclick={onlogs}>Logs</button>
        {#if running}
          <button disabled={busy} onclick={() => run('Restarting…', () => changeContainer(container.id, 'restart'))}>Restart</button>
        {/if}
        <span class="spacer"></span>
        <button class="danger" disabled={busy} onclick={ondelete}>Delete…</button>
      </div>
    </div>
  {/if}
</div>

<style>
  .card { margin-bottom: 8px; background: var(--bg-panel); border: 1px solid var(--border); border-radius: 6px; }
  .head { display: flex; align-items: center; gap: 8px; padding: 12px 14px; }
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
  .about { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 2px; font-size: 13px; }
  .about > * { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .sub, .status { color: var(--text-muted); font-size: 12px; }
  .status i {
    display: inline-block;
    width: 8px;
    height: 8px;
    margin-right: 6px;
    border-radius: 50%;
    background: var(--text-muted);
  }
  .status.good i { background: #22c55e; }
  .status.busy i { background: #eab308; animation: pulse 1s ease-in-out infinite alternate; }
  .status.bad i { background: #ef4444; }
  @keyframes pulse { to { opacity: 0.35; } }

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
  .danger { color: #f87171; }
  .more { display: grid; place-items: center; padding: 5px 7px; }
  .more svg { transition: transform 0.15s; }
  .more .up { transform: rotate(180deg); }

  .error {
    margin: 0 14px 12px;
    color: #f87171;
    font-size: 12px;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    user-select: text;
  }
  .details { padding: 12px 14px; border-top: 1px solid var(--border); }
  dl { display: grid; grid-template-columns: max-content 1fr; gap: 6px 16px; margin: 0 0 12px; font-size: 12px; }
  dt { color: var(--text-muted); }
  dd { margin: 0; min-width: 0; display: flex; align-items: baseline; gap: 10px; }
  code { min-width: 0; overflow-wrap: anywhere; user-select: text; }
  .link { background: none; border: none; padding: 0; color: var(--text-muted); text-decoration: underline; }
  .link:hover { color: var(--text-main); }
  .note { margin: 0 0 12px; font-size: 12px; color: var(--text-muted); }
  .actions { display: flex; flex-wrap: wrap; gap: 8px; }
  .spacer { flex: 1; }
  .card.linked { border-color: var(--border-focus); }
  .link { display: flex; align-items: center; color: var(--text-muted); }
  .link.on { color: var(--border-focus); border-color: var(--border-focus); }
  .in-project {
    margin-left: 8px;
    padding: 1px 7px;
    border-radius: 8px;
    font-size: 11px;
    font-weight: 500;
    background: var(--selection);
    vertical-align: middle;
  }
</style>
