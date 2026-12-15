<script lang="ts">
  // The team server's state in the title bar: a dot, and a word when it isn't
  // simply connected. Hidden when no server has been set up. Opens Settings → Team Server.
  import { isSettingsOpen, settingsSection } from '$lib/stores/settingsStore';
  import { teamStatus } from '$lib/stores/teamServerStore';

  const LABEL = {
    // "Synced" once syncing exists; for now it can only be connected.
    connected: 'Connected',
    offline: 'Offline',
    problem: 'Problem',
    signedOut: 'Signed out',
  } as const;

  const status = $derived($teamStatus);
  // Signed out on purpose (no message) shows nothing; signed out by the server says so.
  const shown = $derived(status != null && (status.state !== 'signedOut' || status.message != null));

  const title = $derived.by(() => {
    if (!status) return '';
    const who = status.user ? `${status.user.username} on ${status.url}` : status.url;
    return `Team server: ${LABEL[status.state]}, ${who}${status.message ? `\n${status.message}` : ''}`;
  });

  function open() {
    isSettingsOpen.set(true);
    settingsSection.set('team');
  }
</script>

{#if shown && status}
  <button class="team-status {status.state}" onclick={open} {title} aria-label={title}>
    <span class="dot" aria-hidden="true"></span>
    {#if status.state !== 'connected'}<span class="label">{LABEL[status.state]}</span>{/if}
  </button>
{/if}

<style>
  .team-status {
    display: flex;
    align-items: center;
    gap: 6px;
    height: 26px;
    padding: 0 8px;
    margin-right: 4px;
    background: transparent;
    border: 1px solid transparent;
    border-radius: 4px;
    color: var(--text-muted);
    font-size: 0.75rem;
    cursor: pointer;
    -webkit-app-region: no-drag;
  }
  .team-status:hover { background: var(--hover-bg); color: var(--text-main); }

  .dot { width: 8px; height: 8px; border-radius: 50%; }
  .connected .dot { background: #22c55e; }
  .offline .dot { background: #a1a1aa; }
  .problem .dot { background: #f59e0b; }
  .problem .label { color: #f59e0b; }
  .signedOut .dot { border: 1px solid #a1a1aa; }
</style>
