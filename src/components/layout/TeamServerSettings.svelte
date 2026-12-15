<script lang="ts">
  // Settings → Team Server: connecting to a toolkit-server, making its admin
  // account the first time, signing in or out, and how syncing is going.
  import { settings } from '$lib/stores/settingsStore';
  import {
    checkServer,
    forgetServer,
    refreshTeamStatus,
    setUpAdmin,
    signIn,
    signOut,
    syncNow,
    syncStatus,
    teamStatus,
    type ServerInfo,
  } from '$lib/stores/teamServerStore';

  let address = $state($settings.teamServerUrl);
  /** The server the form is talking to, once it answered. */
  let server = $state<ServerInfo | null>(null);
  let setupCode = $state('');
  let username = $state('');
  let password = $state('');
  let repeatPassword = $state('');
  let busy = $state(false);
  let error = $state('');

  const signedIn = $derived($teamStatus?.user != null && $teamStatus.state !== 'signedOut');

  /** One line on how syncing is going. */
  const syncText = $derived.by(() => {
    const s = $syncStatus;
    const waiting = s.pending === 1 ? '1 change is waiting to be sent.' : `${s.pending} changes are waiting to be sent.`;
    const last = s.lastSynced ? `Last synced at ${new Date(s.lastSynced).toLocaleTimeString([], { hour: 'numeric', minute: '2-digit' })}.` : '';
    switch (s.state) {
      case 'syncing':
        return `Syncing… ${waiting}`;
      case 'synced':
        return s.pending > 0 ? waiting : last;
      case 'problem':
        return `Syncing stopped: ${s.message ?? 'the server answered with an error.'}`;
      case 'offline':
        return s.pending > 0 ? waiting : last;
      default:
        return '';
    }
  });

  async function checkAndSync() {
    syncNow();
    await refreshTeamStatus();
  }

  const STATE_TEXT = {
    connected: 'Connected',
    offline: "Offline. Everything keeps working here, and it'll catch up when the server is back.",
    problem: 'There is a problem with the server',
    signedOut: 'Signed out',
  } as const;

  async function run(work: () => Promise<void>) {
    busy = true;
    error = '';
    try {
      await work();
    } catch (e) {
      error = String(e);
    } finally {
      busy = false;
    }
  }

  function connect(e: SubmitEvent) {
    e.preventDefault();
    run(async () => {
      server = await checkServer(address);
      address = server.url;
    });
  }

  function submitAccount(e: SubmitEvent) {
    e.preventDefault();
    if (!server) return;
    const url = server.url;
    if (server.needsSetup && password !== repeatPassword) {
      error = "The two passwords aren't the same.";
      return;
    }
    run(async () => {
      if (server?.needsSetup) await setUpAdmin(url, setupCode, username, password);
      else await signIn(url, username, password);
      server = null;
      setupCode = password = repeatPassword = '';
    });
  }

  function changeServer() {
    server = null;
    error = '';
  }
</script>

<div class="team-server">
  {#if signedIn && $teamStatus}
    <div class="account">
      <span class="dot {$teamStatus.state}" aria-hidden="true"></span>
      <div class="account-text">
        <strong>{$teamStatus.user?.username}</strong>
        {#if $teamStatus.user?.is_admin}<span class="badge">admin</span>{/if}
        <span class="where">on {$teamStatus.url}</span>
        <span class="state">{STATE_TEXT[$teamStatus.state]}</span>
        {#if $teamStatus.message && $teamStatus.state !== 'offline'}
          <span class="state error">{$teamStatus.message}</span>
        {/if}
      </div>
    </div>
    <div class="actions">
      <button class="btn-plain" disabled={busy} onclick={() => run(checkAndSync)}>Sync now</button>
      <button class="btn-plain" disabled={busy} onclick={() => run(signOut)}>Sign out</button>
      <button class="btn-plain" disabled={busy} onclick={() => run(forgetServer)}>Forget this server</button>
    </div>
    {#if syncText}<p class="hint" class:error={$syncStatus.state === 'problem'}>{syncText}</p>{/if}
    <p class="hint">
      Projects, saved commands and Gantt charts sync between your computers: changes go to the server a few seconds after you make them, and changes
      from your other computers come in every half minute and when this window comes back into focus.
      Snippets, API collections, SQL connections, the Planner and sticky notes stay on this computer for now.
    </p>
  {:else}
    {#if $teamStatus?.message}
      <p class="hint error">{$teamStatus.message}</p>
    {/if}

    {#if !server}
      <form class="form" onsubmit={connect}>
        <label for="team-server-address">Server address</label>
        <div class="inline">
          <input
            id="team-server-address"
            class="text-input"
            bind:value={address}
            placeholder="my-pc, 100.101.102.103 or http://localhost:8787"
            autocomplete="off"
            spellcheck="false"
          />
          <button class="btn-plain" type="submit" disabled={busy || !address.trim()}>
            {busy ? 'Checking…' : 'Connect'}
          </button>
        </div>
        <p class="hint">
          The computer running toolkit-server. Its Tailscale name or address works from anywhere on your tailnet. Port 8787
          is used unless you type another.
        </p>
      </form>
    {:else}
      <form class="form" onsubmit={submitAccount}>
        <p class="hint">
          {server.url}, toolkit-server {server.version}.
          <button type="button" class="link" onclick={changeServer}>Change</button>
        </p>

        {#if server.needsSetup}
          <p class="hint">
            This server has no accounts yet. The first one is its admin. The setup code is in the server's log:
            <code>docker compose -f server/docker-compose.yml logs server</code>
          </p>
          <label for="team-setup-code">Setup code</label>
          <input id="team-setup-code" class="text-input" bind:value={setupCode} placeholder="ABCD-EFGH-JKLM" autocomplete="off" spellcheck="false" />
        {/if}

        <label for="team-username">Username</label>
        <input id="team-username" class="text-input" bind:value={username} autocomplete="username" spellcheck="false" />

        <label for="team-password">Password</label>
        <input id="team-password" class="text-input" type="password" bind:value={password} autocomplete={server.needsSetup ? 'new-password' : 'current-password'} />

        {#if server.needsSetup}
          <label for="team-password-again">Password again</label>
          <input id="team-password-again" class="text-input" type="password" bind:value={repeatPassword} autocomplete="new-password" />
          <p class="hint">At least 8 characters. Usernames use letters, numbers, dots, dashes and underscores.</p>
        {/if}

        <div class="actions">
          <button class="btn-plain" type="submit" disabled={busy || !username.trim() || !password || (server.needsSetup && !setupCode.trim())}>
            {#if busy}Working…{:else if server.needsSetup}Make admin account{:else}Sign in{/if}
          </button>
        </div>
      </form>
    {/if}
  {/if}

  {#if error}
    <p class="hint error" role="alert">{error}</p>
  {/if}
</div>

<style>
  .team-server { display: flex; flex-direction: column; gap: 10px; }
  .form { display: flex; flex-direction: column; gap: 6px; max-width: 520px; }
  .form label { font-size: 0.85rem; font-weight: 500; color: var(--text-main); margin-top: 4px; }
  .inline { display: flex; gap: 8px; }
  .inline .text-input { flex: 1; }

  .text-input {
    background: var(--bg-main);
    border: 1px solid var(--border);
    color: var(--text-main);
    padding: 10px;
    border-radius: 4px;
    outline: none;
    font-family: inherit;
    font-size: 0.9rem;
    width: 100%;
    box-sizing: border-box;
  }
  .text-input:focus { border-color: var(--border-focus); }

  .hint { font-size: 0.8rem; color: var(--text-muted); margin: 4px 0 0 0; }
  .error { color: #f85149; }
  code { font-family: monospace; font-size: 0.78rem; }

  .actions { display: flex; gap: 8px; margin-top: 6px; }
  .btn-plain {
    padding: 8px 16px;
    border-radius: 4px;
    cursor: pointer;
    font-weight: 500;
    background: var(--bg-input);
    color: var(--text-main);
    border: 1px solid var(--border);
    font-size: 0.85rem;
  }
  .btn-plain:hover:not(:disabled) { border-color: var(--border-focus); }
  .btn-plain:disabled { opacity: 0.6; cursor: default; }
  .link { background: none; border: none; padding: 0; color: var(--border-focus); cursor: pointer; font-size: inherit; }

  .account { display: flex; gap: 10px; align-items: flex-start; }
  .account-text { display: flex; flex-direction: column; gap: 2px; font-size: 0.9rem; color: var(--text-main); }
  .where, .state { font-size: 0.8rem; color: var(--text-muted); }
  .badge {
    display: inline-block;
    width: fit-content;
    font-size: 0.7rem;
    padding: 1px 6px;
    border-radius: 8px;
    border: 1px solid var(--border);
    color: var(--text-muted);
  }

  .dot { width: 10px; height: 10px; border-radius: 50%; margin-top: 5px; flex-shrink: 0; }
  .dot.connected { background: #22c55e; }
  .dot.offline { background: #a1a1aa; }
  .dot.problem { background: #f59e0b; }
  .dot.signedOut { background: transparent; border: 1px solid #a1a1aa; }
</style>
