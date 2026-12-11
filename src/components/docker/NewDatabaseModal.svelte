<script lang="ts">
  import { untrack } from 'svelte';
  import { get } from 'svelte/store';
  import Modal from '../ui/Modal.svelte';
  import {
    KINDS, containers, createDatabase, dismissPending, freePort, keptData, pendingDatabases,
    type KeptData, type KindId, type NewDatabase,
  } from '$lib/stores/dockerStore';

  let {
    open = false,
    retry = null,
    onclose,
  }: {
    open?: boolean;
    /** One that couldn't be made, to change and try again. */
    retry?: NewDatabase | null;
    onclose: () => void;
  } = $props();

  const OTHER = 'other';
  const kindIds = Object.keys(KINDS) as KindId[];

  let kind = $state<KindId>('postgres');
  let version = $state('');
  let otherVersion = $state('');
  let name = $state('');
  let port = $state<number | null>(null);
  let user = $state('');
  let password = $state('');
  let showPassword = $state(false);
  let database = $state('');
  let kept = $state<KeptData[]>([]);
  let error = $state('');

  const info = $derived(KINDS[kind]);
  const wantedVersion = $derived(version === OTHER ? otherVersion.trim() : version);
  /** What's left of an earlier database with this name. */
  const left = $derived(kept.find((data) => data.volume === `${name.trim()}-data`));
  const leftFits = $derived(left?.kind === kind && left?.version === wantedVersion);

  $effect(() => {
    if (open) untrack(begin);
  });

  async function begin() {
    error = '';
    showPassword = false;
    kept = [];
    if (retry) {
      ({ kind, name, port, user, password, database } = retry);
      const known = KINDS[retry.kind].versions.includes(retry.version);
      version = known ? retry.version : OTHER;
      otherVersion = known ? '' : retry.version;
    } else {
      password = randomPassword();
      pick('postgres');
    }
    try {
      kept = await keptData();
      // A new one only gets an old one's data when it's asked for by name.
      if (!retry && left) name = unusedName(kind);
    } catch {
      // It's looked at again when the database is made.
    }
  }

  /** Fills in what suits a kind of database, so that it can be made right away. */
  async function pick(which: KindId) {
    kind = which;
    version = KINDS[which].versions[0];
    otherVersion = '';
    name = unusedName(which);
    user = KINDS[which].user;
    database = which === 'redis' ? '' : 'app';
    port = null;
    try {
      const free = await freePort(which);
      if (kind === which && port === null) port = free;
    } catch (e) {
      error = String(e);
    }
  }

  function unusedName(which: KindId): string {
    const used = new Set([
      ...containers().map((c) => c.name),
      ...get(pendingDatabases).map((p) => p.request.name),
      ...kept.map((data) => data.volume.replace(/-data$/, '')),
    ]);
    let wanted = `my-${which}`;
    for (let n = 2; used.has(wanted); n++) wanted = `my-${which}-${n}`;
    return wanted;
  }

  function randomPassword(): string {
    const letters = 'abcdefghijkmnpqrstuvwxyzABCDEFGHJKLMNPQRSTUVWXYZ23456789';
    return [...crypto.getRandomValues(new Uint32Array(20))].map((n) => letters[n % letters.length]).join('');
  }

  function create(e: Event) {
    e.preventDefault();
    const request: NewDatabase = {
      kind,
      version: wantedVersion,
      name: name.trim(),
      port: Number(port),
      user: user.trim(),
      password,
      database: database.trim(),
    };
    if (containers().some((c) => c.name === request.name)) {
      error = `There's already a container called ${request.name}.`;
      return;
    }
    if ($pendingDatabases.some((p) => p.request.name === request.name && !p.error)) {
      error = `${request.name} is being made already.`;
      return;
    }
    if (retry) dismissPending(retry.name);
    createDatabase(request);
    onclose();
  }
</script>

<Modal {open} title="New database" width="480px" on:close={onclose}>
  <form onsubmit={create}>
    <div class="kinds" role="radiogroup" aria-label="Kind of database">
      {#each kindIds as id}
        <button type="button" role="radio" aria-checked={kind === id} class:picked={kind === id} onclick={() => pick(id)}>
          {KINDS[id].label}
        </button>
      {/each}
    </div>

    <div class="row">
      <label class="grow">Name
        <input bind:value={name} required minlength="2" pattern="[a-zA-Z0-9][a-zA-Z0-9_.\-]+"
          title="Letters, numbers, dots, - and _" spellcheck="false" autocomplete="off" />
      </label>
      <label class="short">Version
        <select bind:value={version}>
          {#each info.versions as v}<option value={v}>{v}</option>{/each}
          <option value={OTHER}>Other…</option>
        </select>
      </label>
      <label class="short">Port
        <input type="number" min="1" max="65535" bind:value={port} required />
      </label>
    </div>
    {#if version === OTHER}
      <label>Other version
        <input bind:value={otherVersion} required pattern="[a-zA-Z0-9][a-zA-Z0-9_.\-]*" placeholder="A tag from Docker Hub, like {info.versions[0]}-alpine"
          title="A tag from Docker Hub" spellcheck="false" autocomplete="off" />
      </label>
    {/if}

    {#if kind !== 'redis'}
      <div class="row">
        <label class="grow">User
          <input bind:value={user} required spellcheck="false" autocomplete="off" />
        </label>
        <label class="grow">Database
          <input bind:value={database} required spellcheck="false" autocomplete="off" />
        </label>
      </div>
    {/if}
    <label>Password
      <span class="with-button">
        <input type={showPassword ? 'text' : 'password'} bind:value={password} required={kind !== 'redis'}
          placeholder={kind === 'redis' ? 'None' : ''} spellcheck="false" autocomplete="off" />
        <button type="button" onclick={() => (showPassword = !showPassword)}>{showPassword ? 'Hide' : 'Show'}</button>
      </span>
    </label>

    {#if left && leftFits}
      <p class="note">The data of an earlier database called {name.trim()} is still there, and this one will use it. Fill in the user, password and database it had then.</p>
    {:else if left}
      <p class="note bad">There's still data of an earlier {name.trim()}, which was {KINDS[left.kind as KindId]?.label ?? left.kind} {left.version}. Use another name, or that version.</p>
    {:else}
      <p class="note">Everything is filled in already, so you can create it right away. The first time, Docker downloads {info.label}. Only this computer can reach the database.</p>
    {/if}
    {#if error}<p class="note bad" role="alert">{error}</p>{/if}

    <div class="buttons">
      <button type="button" onclick={onclose}>Cancel</button>
      <button type="submit" class="primary" disabled={!!left && !leftFits}>Create</button>
    </div>
  </form>
</Modal>

<style>
  form { display: flex; flex-direction: column; gap: 12px; max-height: calc(95vh - 100px); overflow-y: auto; }
  .kinds { display: flex; flex-wrap: wrap; gap: 6px; }
  .kinds button { flex: 1; padding: 8px 6px; white-space: nowrap; }
  .kinds .picked { border-color: var(--border-focus); background: var(--selection); }
  label { display: flex; flex-direction: column; gap: 4px; font-size: 12px; color: var(--text-muted); min-width: 0; }
  .row { display: flex; gap: 10px; }
  .grow { flex: 1; }
  .short { width: 90px; }
  .with-button { display: flex; gap: 6px; }
  input, select {
    background: var(--bg-input);
    color: var(--text-main);
    border: 1px solid var(--border);
    border-radius: 4px;
    padding: 6px 8px;
    font-size: 13px;
    outline: none;
    width: 100%;
    height: 31px;
    box-sizing: border-box;
  }
  input:focus, select:focus { border-color: var(--border-focus); }
  .note { margin: 0; font-size: 12px; line-height: 1.5; color: var(--text-muted); }
  .note.bad { color: #f87171; }
  .buttons { display: flex; justify-content: flex-end; gap: 8px; }
  button {
    background: var(--bg-input);
    color: var(--text-main);
    border: 1px solid var(--border);
    border-radius: 4px;
    padding: 6px 14px;
    font-size: 13px;
    cursor: pointer;
  }
  button:hover:not(:disabled) { border-color: var(--border-focus); }
  button:disabled { opacity: 0.5; cursor: default; }
  .primary { background: var(--border-focus); border-color: var(--border-focus); color: var(--accent-text); }
</style>
