<script lang="ts">
  // The team server's state in the title bar: a dot, and a word when it isn't
  // simply synced. Hidden when no server has been set up. Opens Settings → Team Server.
  import { isSettingsOpen, settingsSection } from '$lib/stores/settingsStore';
  import { syncStatus, teamStatus } from '$lib/stores/teamServerStore';

  const LABEL = {
    connected: 'Connected',
    offline: 'Offline',
    problem: 'Problem',
    signedOut: 'Signed out',
  } as const;

  const status = $derived($teamStatus);
  const sync = $derived($syncStatus);
  // Signed out on purpose (no message) shows nothing; signed out by the server says so.
  const shown = $derived(status != null && (status.state !== 'signedOut' || status.message != null));

  const waiting = (n: number) => (n === 1 ? '1 change waiting to be sent' : `${n} changes waiting to be sent`);
  const time = (ms: number) => new Date(ms).toLocaleTimeString([], { hour: 'numeric', minute: '2-digit' });

  /** What to show: a class for the dot, a word next to it (or none), and what the tooltip says. */
  const view = $derived.by(() => {
    if (!status) return null;
    if (status.state !== 'connected') {
      const extra = sync.pending > 0 ? `\n${waiting(sync.pending)}` : '';
      return { kind: status.state, label: LABEL[status.state], word: LABEL[status.state], detail: (status.message ?? '') + extra };
    }
    switch (sync.state) {
      case 'syncing':
        return { kind: 'syncing', label: 'Syncing…', word: 'Syncing', detail: waiting(sync.pending) };
      case 'synced':
        return {
          kind: 'connected',
          label: null,
          word: 'Synced',
          detail: [sync.pending > 0 ? waiting(sync.pending) : sync.lastSynced ? `Last synced at ${time(sync.lastSynced)}` : '', sync.message]
            .filter(Boolean)
            .join('\n'),
        };
      case 'problem':
        return { kind: 'problem', label: 'Sync problem', word: 'Sync problem', detail: sync.message ?? '' };
      default:
        // Connected, and the first sync hasn't finished yet.
        return { kind: 'connected', label: null, word: 'Connected', detail: '' };
    }
  });

  const title = $derived.by(() => {
    if (!status || !view) return '';
    const who = status.user ? `${status.user.username} on ${status.url}` : status.url;
    return `Team server: ${view.word}, ${who}${view.detail ? `\n${view.detail}` : ''}`;
  });

  function open() {
    isSettingsOpen.set(true);
    settingsSection.set('team');
  }
</script>

{#if shown && view}
  <button class="team-status {view.kind}" onclick={open} {title} aria-label={title}>
    <span class="dot" aria-hidden="true"></span>
    {#if view.label}<span class="label">{view.label}</span>{/if}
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
  .syncing .dot { background: #3b82f6; animation: pulse 1s ease-in-out infinite; }
  .offline .dot { background: #a1a1aa; }
  .problem .dot { background: #f59e0b; }
  .problem .label { color: #f59e0b; }
  .signedOut .dot { border: 1px solid #a1a1aa; }

  @keyframes pulse { 50% { opacity: 0.35; } }
  @media (prefers-reduced-motion: reduce) {
    .syncing .dot { animation: none; }
  }
</style>
