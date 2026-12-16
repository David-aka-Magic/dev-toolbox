<script lang="ts">
  // Settings → Team Server: connecting to a toolkit-server, making its admin
  // account the first time, signing in or out, joining shared projects with an
  // invite code (with a new account, if need be), importing a project exported
  // from another server, how syncing is going, and for the admin, a test of
  // the server's mail settings.
  import { settings } from '$lib/stores/settingsStore';
  import {
    checkInvite,
    checkServer,
    forgetServer,
    importProject,
    joinAsNewAccount,
    joinWithCode,
    peopleText,
    refreshTeamStatus,
    sendTestEmail,
    serverCanEmail,
    setUpAdmin,
    signIn,
    signOut,
    syncNow,
    syncStatus,
    teamStatus,
    type InvitePreview,
    type ServerInfo,
  } from '$lib/stores/teamServerStore';
  import { open as openDialog } from '@tauri-apps/plugin-dialog';
  import Checkbox from '../ui/forms/Checkbox.svelte';

  let address = $state($settings.teamServerUrl);
  /** The server the form is talking to, once it answered. */
  let server = $state<ServerInfo | null>(null);
  let setupCode = $state('');
  let username = $state('');
  let password = $state('');
  let repeatPassword = $state('');
  let busy = $state(false);
  let error = $state('');
  /** Making an account with an invite code, instead of signing in. */
  let withInvite = $state(false);
  let inviteCode = $state('');
  /** What the code typed in is for, once checked. */
  let preview = $state<InvitePreview | null>(null);
  let joined = $state('');
  /** For the admin: whether the server has mail settings, and the test email. */
  let canEmail = $state<boolean | null>(null);
  let testTo = $state('');
  let testSent = $state('');

  const signedIn = $derived($teamStatus?.user != null && $teamStatus.state !== 'signedOut');
  const admin = $derived(signedIn && !!$teamStatus?.user?.is_admin);

  $effect(() => {
    if (admin && $teamStatus?.url) serverCanEmail().then((can) => (canEmail = can));
  });

  function sendTest(e: SubmitEvent) {
    e.preventDefault();
    testSent = '';
    const to = testTo.trim();
    run(async () => {
      await sendTestEmail(to);
      testSent = `Sent to ${to}. If it doesn't arrive in a few minutes, look in the spam folder, then at the server's log.`;
    });
  }

  /** One line on how syncing is going. */
  const syncText = $derived.by(() => {
    const s = $syncStatus;
    const waiting = s.pending === 1 ? '1 change is waiting to be sent.' : `${s.pending} changes are waiting to be sent.`;
    const last = s.lastSynced ? `Last synced at ${new Date(s.lastSynced).toLocaleTimeString([], { hour: 'numeric', minute: '2-digit' })}.` : '';
    switch (s.state) {
      case 'syncing':
        return `Syncing… ${waiting}`;
      case 'synced':
        return [s.pending > 0 ? waiting : last, s.message].filter(Boolean).join(' ');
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
    const newAccount = server.needsSetup || withInvite;
    if (newAccount && password !== repeatPassword) {
      error = "The two passwords aren't the same.";
      return;
    }
    run(async () => {
      if (server?.needsSetup) await setUpAdmin(url, setupCode, username, password);
      else if (withInvite) await joinAsNewAccount(url, inviteCode, username, password);
      else await signIn(url, username, password);
      if (withInvite) joined = 'You have an account now, and the project comes down in a moment, with its Gantt charts.';
      server = null;
      withInvite = false;
      setupCode = password = repeatPassword = inviteCode = '';
    });
  }

  const asRole = (role: string) => (role === 'editor' ? 'an editor' : role === 'viewer' ? 'a viewer' : 'an owner');

  function checkCode(e: SubmitEvent) {
    e.preventDefault();
    const url = $teamStatus?.url;
    if (!url) return;
    joined = '';
    run(async () => {
      preview = await checkInvite(url, inviteCode);
    });
  }

  function join() {
    const name = preview?.project_name ?? 'the project';
    run(async () => {
      await joinWithCode(inviteCode);
      joined = `You're in ${name}. It comes down in a moment, with its Gantt charts.`;
      preview = null;
      inviteCode = '';
    });
  }

  async function importFile() {
    const path = await openDialog({
      title: 'Import a project',
      filters: [{ name: 'Project export', extensions: ['json'] }],
      multiple: false,
      directory: false,
    });
    if (typeof path !== 'string') return;
    joined = '';
    run(async () => {
      const moved = await importProject(path);
      const name = moved.project?.name ?? 'The project';
      const people = moved.people.length ? ` Invite ${peopleText(moved.people)} again from its window.` : '';
      joined = `${name} is on this server now, with you as its owner (${moved.rows} ${moved.rows === 1 ? 'row' : 'rows'}).${people}`;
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
      Projects, saved commands, snippets, Gantt charts, the Planner and sticky notes sync between your computers: changes go to the server a few seconds after you make them, and changes
      from your other computers come in a moment after they're sent (or every half minute, if the server's live connection can't be made).
      Where sticky notes sit on each screen stays with that computer. API collections and SQL connections stay on this computer for now.
      A project can be shared from its window, with its Gantt charts, saved commands and snippets.
    </p>
    <Checkbox label="Windows notification when someone assigns me a task" bind:checked={$settings.teamAssignedNotifications} />
    <p class="hint">
      A task in a shared Gantt chart is yours when its "Assigned to" is your username. A notice shows in the app either way.
    </p>

    <form class="form" onsubmit={checkCode}>
      <label for="team-invite-code">Join a shared project</label>
      <div class="inline">
        <input
          id="team-invite-code"
          class="text-input"
          bind:value={inviteCode}
          oninput={() => (preview = null)}
          placeholder="K7QF-M2XP-9RTD"
          autocomplete="off"
          spellcheck="false"
        />
        <button class="btn-plain" type="submit" disabled={busy || !inviteCode.trim()}>Check</button>
      </div>
      {#if preview}
        <div class="preview">
          <span>
            <strong>{preview.project_name}</strong>, as {asRole(preview.role)}{preview.invited_by ? `, from ${preview.invited_by}` : ''}.
          </span>
          <button class="btn-plain" type="button" disabled={busy} onclick={join}>Join</button>
          <button class="link" type="button" onclick={() => (preview = null)}>Cancel</button>
        </div>
      {:else}
        <p class="hint">The code comes from someone who owns a shared project on this server: they make it in the project's window.</p>
      {/if}
    </form>

    <div class="form">
      <label for="team-import">Move a project here from another server</label>
      <div class="inline">
        <button id="team-import" class="btn-plain" disabled={busy} onclick={importFile}>Import a project…</button>
      </div>
      <p class="hint">
        Its owner saves it with Export… in the project's window while signed in to the old server. Everything in it comes along, but not the
        people: you become its owner here, and invite the others again. Their copies of it join the project here when they do.
      </p>
    </div>

    {#if admin}
      <form class="form" onsubmit={sendTest}>
        <label for="team-test-email">Email invites</label>
        {#if canEmail}
          <div class="inline">
            <input
              id="team-test-email"
              class="text-input"
              type="email"
              bind:value={testTo}
              placeholder="you@example.com"
              autocomplete="off"
              spellcheck="false"
            />
            <button class="btn-plain" type="submit" disabled={busy || !testTo.trim()}>Send a test email</button>
          </div>
          <p class="hint">{testSent || 'The server has mail settings, so owners can email invites from a project\'s window.'}</p>
        {:else if canEmail === false}
          <p class="hint">
            The server has no mail settings, so invites are codes to send yourself. To have it email them, add SMTP_HOST and the rest to
            server/.env and restart it (see "Email invites" in the README).
          </p>
        {/if}
      </form>
    {/if}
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
        {:else if withInvite}
          <p class="hint">
            Pick a username and password for this server; the invite code adds you to its project.
            <button type="button" class="link" onclick={() => (withInvite = false)}>I have an account</button>
          </p>
          <label for="team-signup-code">Invite code</label>
          <input id="team-signup-code" class="text-input" bind:value={inviteCode} placeholder="K7QF-M2XP-9RTD" autocomplete="off" spellcheck="false" />
        {:else}
          <p class="hint">
            <button type="button" class="link" onclick={() => (withInvite = true)}>I have an invite code and no account here</button>
          </p>
        {/if}

        <label for="team-username">Username</label>
        <input id="team-username" class="text-input" bind:value={username} autocomplete="username" spellcheck="false" />

        <label for="team-password">Password</label>
        <input id="team-password" class="text-input" type="password" bind:value={password} autocomplete={server.needsSetup || withInvite ? 'new-password' : 'current-password'} />

        {#if server.needsSetup || withInvite}
          <label for="team-password-again">Password again</label>
          <input id="team-password-again" class="text-input" type="password" bind:value={repeatPassword} autocomplete="new-password" />
          <p class="hint">At least 8 characters. Usernames use letters, numbers, dots, dashes and underscores.</p>
        {/if}

        <div class="actions">
          <button
            class="btn-plain"
            type="submit"
            disabled={busy || !username.trim() || !password || (server.needsSetup && !setupCode.trim()) || (withInvite && !inviteCode.trim())}
          >
            {#if busy}Working…{:else if server.needsSetup}Make admin account{:else if withInvite}Make account and join{:else}Sign in{/if}
          </button>
        </div>
      </form>
    {/if}
  {/if}

  {#if joined}
    <p class="hint">{joined}</p>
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
  .preview { display: flex; gap: 10px; align-items: center; font-size: 0.85rem; color: var(--text-main); margin-top: 4px; }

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
