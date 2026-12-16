<script lang="ts">
  // The Sharing part of a project's window: sharing it on the team server, and
  // once it's shared, who's in it, invite codes (emailed by the server when it
  // has mail settings), leaving and stopping sharing.
  // The server checks every role; hiding buttons here is only a convenience.
  import {
    cancelInvite,
    createInvite,
    exportProject,
    leaveSharedProject,
    listInvites,
    lastSeenText,
    listMembers,
    peopleText,
    removeMember,
    resendInvite,
    serverCanEmail,
    setMemberRole,
    shareProject,
    sharedProjects,
    stopSharing,
    teamStatus,
    type Invite,
    type Member,
    type Role,
  } from '$lib/stores/teamServerStore';
  import { confirmAction } from '$lib/utils/confirmDialog';
  import { save as saveDialog } from '@tauri-apps/plugin-dialog';

  interface Props {
    projectId: string;
    projectName: string;
    /** How many Gantt charts are linked, for the question before sharing. */
    chartCount: number;
  }
  let { projectId, projectName, chartCount }: Props = $props();

  const shared = $derived($sharedProjects.find((p) => p.id === projectId));
  const owner = $derived(shared?.role === 'owner');
  const me = $derived($teamStatus?.user?.id);

  let members = $state<Member[]>([]);
  let invites = $state<Invite[]>([]);
  let inviteRole = $state<Role>('editor');
  /** Where to email the next invite, when the server can. */
  let inviteEmail = $state('');
  let canEmail = $state(false);
  /** The code just made, shown until the window closes or another is made, with where it was emailed. */
  let newCode = $state<{ code: string; role: Role; sentTo?: string | null } | null>(null);
  let copied = $state(false);
  let busy = $state(false);
  let error = $state('');
  /** What the last export saved, shown under the buttons. */
  let exported = $state('');

  async function load() {
    if (!shared) return;
    try {
      members = await listMembers(projectId);
      invites = owner ? await listInvites(projectId) : [];
      if (owner) canEmail = await serverCanEmail();
    } catch (e) {
      error = String(e);
    }
  }

  // Read when the window opens on a shared project, and when it becomes shared.
  $effect(() => {
    if (shared?.id) void load();
  });

  // Who's online changes while the window is open: asked again as often as the app syncs.
  $effect(() => {
    if (!shared?.id) return;
    const timer = setInterval(() => {
      listMembers(projectId).then((list) => (members = list)).catch(() => {});
    }, 30_000);
    return () => clearInterval(timer);
  });

  async function run(work: () => Promise<unknown>) {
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

  async function share() {
    const what = chartCount ? `It and its ${chartCount === 1 ? 'Gantt chart' : `${chartCount} Gantt charts`}` : 'It';
    const yes = await confirmAction(
      `Share "${projectName}" on the team server? ${what} will sync with everyone you invite to it. Its other links go along as links: the folders, notes and the rest stay on this computer.`,
      { confirm: 'Share' },
    );
    if (yes) await run(() => shareProject(projectId));
  }

  async function makeInvite() {
    await run(async () => {
      const email = canEmail ? inviteEmail.trim() : '';
      const made = await createInvite(projectId, inviteRole, email);
      newCode = { code: made.code, role: made.invite.role, sentTo: made.invite.email };
      copied = false;
      inviteEmail = '';
      invites = [made.invite, ...invites];
    });
  }

  async function sendAgain(invite: Invite) {
    await run(async () => {
      const made = await resendInvite(projectId, invite.id);
      newCode = { code: made.code, role: made.invite.role, sentTo: made.invite.email };
      copied = false;
      invites = invites.map((i) => (i.id === invite.id ? made.invite : i));
    });
  }

  const ranOut = (invite: Invite) => new Date(invite.expires_at).getTime() <= Date.now();

  async function copyCode() {
    if (!newCode) return;
    await navigator.clipboard.writeText(newCode.code);
    copied = true;
  }

  async function cancel(invite: Invite) {
    await run(async () => {
      await cancelInvite(projectId, invite.id);
      invites = invites.filter((i) => i.id !== invite.id);
      if (newCode && invites.length === 0) newCode = null;
    });
  }

  async function changeRole(member: Member, menu: HTMLSelectElement) {
    await run(async () => {
      await setMemberRole(projectId, member.user_id, menu.value as Role);
      await load();
    });
    // A refused change puts the menu back to the role they still have.
    if (error) menu.value = member.role;
  }

  async function remove(member: Member) {
    const yes = await confirmAction(
      `Take ${member.username} out of "${projectName}"? It goes from their computers the next time they sync.`,
      { confirm: 'Take them out', danger: true },
    );
    if (yes) await run(async () => {
      await removeMember(projectId, member.user_id);
      await load();
    });
  }

  async function leave() {
    const yes = await confirmAction(
      `Leave "${projectName}"? It and its Gantt charts go from this computer. Nothing changes for the others, and to come back you'll need a new invite code.`,
      { confirm: 'Leave', danger: true },
    );
    if (yes) await run(() => leaveSharedProject(projectId));
  }

  async function stop() {
    const yes = await confirmAction(
      `Stop sharing "${projectName}"? It's deleted from the team server and goes from everyone else's computers. You keep it, with its Gantt charts and what the others added, and it syncs with your own computers again.`,
      { confirm: 'Stop sharing', danger: true },
    );
    if (yes) await run(() => stopSharing(projectId));
  }

  async function exportIt() {
    const path = await saveDialog({
      title: `Export "${projectName}"`,
      filters: [{ name: 'Project export', extensions: ['json'] }],
      defaultPath: `${projectName.replace(/[\\/:*?"<>|]/g, '-')}.json`,
    });
    if (!path) return;
    exported = '';
    await run(async () => {
      const moved = await exportProject(projectId, path);
      const rows = `${moved.rows} ${moved.rows === 1 ? 'row' : 'rows'}`;
      const people = moved.people.length ? ` On the new server, invite ${peopleText(moved.people)} again.` : '';
      exported = `Saved ${rows} to ${path}. Import it under Settings → Team Server on the other server.${people}`;
    });
  }

  const ROLE_TEXT: Record<Role, string> = { owner: 'Owner', editor: 'Editor', viewer: 'Viewer' };
  const until = (iso: string) => new Date(iso).toLocaleDateString([], { month: 'short', day: 'numeric' });
</script>

<div class="sharing">
{#if shared}
  <p class="hint">
    Shared on the team server. You're {owner ? 'its owner' : shared.role === 'editor' ? 'an editor' : 'a viewer'}. It, its Gantt charts and its saved
    commands sync with everyone in it. A green dot means their app is open now{shared.role === 'viewer' ? '. As a viewer you can look and run its saved commands. Changes you make to it here are put back at the next sync' : ''}.
  </p>

  <ul class="people" aria-label="Who's in it">
    {#each members as member (member.user_id)}
      <li>
        <span
          class="dot"
          class:on={member.online}
          title={member.online ? 'Online now' : lastSeenText(member.last_seen)}
          aria-label={member.online ? 'Online now' : lastSeenText(member.last_seen)}
        ></span>
        <span class="name">{member.username}{member.user_id === me ? ' (you)' : ''}</span>
        {#if owner}
          <select
            value={member.role}
            disabled={busy}
            onchange={(e) => changeRole(member, e.currentTarget)}
            aria-label="{member.username}'s role"
          >
            {#each Object.entries(ROLE_TEXT) as [role, text] (role)}
              <option value={role}>{text}</option>
            {/each}
          </select>
          {#if member.user_id !== me}
            <button class="remove" disabled={busy} onclick={() => remove(member)} aria-label="Take {member.username} out" title="Take them out">×</button>
          {/if}
        {:else}
          <span class="role">{ROLE_TEXT[member.role]}</span>
        {/if}
      </li>
    {/each}
  </ul>

  {#if owner}
    <div class="invite">
      <select bind:value={inviteRole} aria-label="Role for the invite">
        <option value="editor">Editor: can change things</option>
        <option value="viewer">Viewer: can look and run commands</option>
      </select>
      {#if canEmail}
        <input
          class="email"
          type="email"
          bind:value={inviteEmail}
          placeholder="Their email (optional)"
          aria-label="Email the invite to"
          autocomplete="off"
          spellcheck="false"
          onkeydown={(e) => e.key === 'Enter' && !busy && makeInvite()}
        />
      {/if}
      <button onclick={makeInvite} disabled={busy}>{canEmail && inviteEmail.trim() ? 'Email an invite' : 'Make an invite code'}</button>
    </div>
    {#if newCode}
      <div class="code">
        <code>{newCode.code}</code>
        <button onclick={copyCode}>{copied ? 'Copied' : 'Copy'}</button>
      </div>
      {#if newCode.sentTo}
        <p class="hint">
          Emailed to {newCode.sentTo}, with the server's address and how to join. The code is here too, in case the email doesn't arrive:
          it works once, within 7 days, and isn't shown again.
        </p>
      {:else}
        <p class="hint">
          Works once, within 7 days, and isn't shown again. Send it to them with the server's address
          ({$teamStatus?.url}); they enter both under Settings → Team Server.
        </p>
      {/if}
    {/if}
    {#if invites.length}
      <ul class="people" aria-label="Invite codes not used yet">
        {#each invites as invite (invite.id)}
          <li>
            <span class="name muted">
              {ROLE_TEXT[invite.role]} invite{invite.email ? ` to ${invite.email}` : ''},
              {ranOut(invite) ? 'ran out' : `works until ${until(invite.expires_at)}`}
            </span>
            {#if invite.email && canEmail}
              <button class="link" disabled={busy} onclick={() => sendAgain(invite)} title="Emails a new code; the old one stops working">Send again</button>
            {/if}
            <button class="link" disabled={busy} onclick={() => cancel(invite)}>Cancel</button>
          </li>
        {/each}
      </ul>
    {/if}
  {/if}

  <div class="actions">
    <button disabled={busy} onclick={leave}>Leave…</button>
    {#if owner}
      <button
        disabled={busy}
        onclick={exportIt}
        title="Save it to a file, to import onto another team server"
      >Export…</button>
      <button class="danger" disabled={busy} onclick={stop}>Stop sharing…</button>
    {/if}
  </div>
  {#if exported}<p class="hint" role="status">{exported}</p>{/if}
{:else if $teamStatus?.state === 'connected'}
  <p class="hint">
    Share it with people on your team server. It goes with its links and linked Gantt charts; everything else stays yours.
  </p>
  <button onclick={share} disabled={busy}>Share on the team server…</button>
{:else}
  <p class="hint">To share it, sign in to the team server in Settings → Team Server.</p>
{/if}

{#if error}<p class="error" role="alert">{error}</p>{/if}
</div>

<style>
  /* The project window's look, which its own styles don't reach in here. */
  .sharing {
    width: 100%;
    display: flex;
    flex-direction: column;
    gap: 8px;
    align-items: flex-start;
  }
  .hint {
    margin: 0;
    font-size: 12px;
    color: var(--text-muted);
    line-height: 1.5;
  }
  .people {
    width: 100%;
    margin: 0;
    padding: 0;
    list-style: none;
    border: 1px solid var(--border);
    border-radius: 6px;
  }
  .people li {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 6px 8px;
    font-size: 13px;
  }
  .people li + li {
    border-top: 1px solid var(--border);
  }
  .dot {
    flex: none;
    width: 8px;
    height: 8px;
    border-radius: 50%;
    border: 1px solid var(--text-muted);
    box-sizing: border-box;
  }
  .dot.on {
    border-color: #22c55e;
    background: #22c55e;
  }
  .name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .muted,
  .role {
    color: var(--text-muted);
    font-size: 12px;
  }
  button,
  select {
    background: var(--bg-input);
    color: var(--text-main);
    border: 1px solid var(--border);
    border-radius: 4px;
    padding: 5px 12px;
    font-size: 12px;
    cursor: pointer;
  }
  select {
    padding: 5px 8px;
  }
  button:hover:not(:disabled),
  select:hover:not(:disabled) {
    border-color: var(--border-focus);
  }
  button:disabled,
  select:disabled {
    opacity: 0.5;
    cursor: default;
  }
  .remove {
    border: none;
    background: transparent;
    color: var(--text-muted);
    font-size: 16px;
    padding: 0 6px;
  }
  .invite .email {
    flex: 1;
    min-width: 0;
    background: var(--bg-input);
    color: var(--text-main);
    border: 1px solid var(--border);
    border-radius: 4px;
    padding: 5px 8px;
    font-size: 12px;
  }
  .invite .email:focus {
    outline: none;
    border-color: var(--border-focus);
  }
  .invite,
  .code,
  .actions {
    display: flex;
    gap: 8px;
    align-items: center;
  }
  .code code {
    font-family: monospace;
    font-size: 15px;
    letter-spacing: 0.08em;
    padding: 5px 10px;
    border: 1px dashed var(--border-focus, var(--border));
    border-radius: 6px;
    user-select: all;
  }
  button.link {
    border: none;
    background: none;
    padding: 0;
    color: var(--border-focus);
    text-decoration: underline;
  }
  .danger {
    color: #f85149;
  }
  .error {
    color: #f85149;
    font-size: 12px;
    margin: 0;
  }
</style>
