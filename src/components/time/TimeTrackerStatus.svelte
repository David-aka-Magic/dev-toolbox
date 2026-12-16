<script lang="ts">
  // The running timer in the title bar, whatever tool you're in: click it to open the
  // Time Tracker, or stop it from here. Hidden when nothing is being timed.
  import { goTo } from '$lib/commands/goTo';
  import { projects } from '$lib/stores/projectStore';
  import { showNotice } from '$lib/stores/noticeStore';
  import { clock, forLabel, forOf, now, runningEntry, stopTimer } from '$lib/stores/timeTrackerStore';

  const entry = $derived($runningEntry);
  const elapsed = $derived(entry ? $now - entry.started_at : 0);
  const focusLeft = $derived(entry?.focus_minutes ? entry.focus_minutes * 60_000 - elapsed : null);
  const project = $derived(entry ? forLabel(forOf(entry), $projects) : '');
  const title = $derived(
    entry
      ? [
          `Timing: ${entry.description || '(no description)'}`,
          project ? `For: ${project}` : '',
          focusLeft !== null ? (focusLeft > 0 ? `${clock(focusLeft)} left of ${entry.focus_minutes} minutes of focus` : 'Focus time is up') : '',
          'Click to open the Time Tracker',
        ]
          .filter(Boolean)
          .join('\n')
      : '',
  );

  function stop() {
    stopTimer().catch((e) => showNotice({ text: 'Could not stop the timer:', about: String(e), failed: true }));
  }
</script>

{#if entry}
  <div class="time-status">
    <button class="open" onclick={() => goTo('time')} {title} aria-label={title}>
      <span class="dot" class:focus-done={focusLeft !== null && focusLeft <= 0} aria-hidden="true"></span>
      <span class="clock">{clock(elapsed)}</span>
      {#if entry.description}<span class="what">{entry.description}</span>{/if}
    </button>
    <button class="stop" onclick={stop} title="Stop the timer" aria-label="Stop the timer">
      <svg viewBox="0 0 10 10" width="9" height="9"><rect width="10" height="10" rx="1.5" fill="currentColor" /></svg>
    </button>
  </div>
{/if}

<style>
  .time-status {
    display: flex;
    align-items: center;
    height: 26px;
    margin-right: 6px;
    border: 1px solid var(--border);
    border-radius: 4px;
    overflow: hidden;
    -webkit-app-region: no-drag;
  }
  button {
    display: flex;
    align-items: center;
    height: 100%;
    background: transparent;
    border: none;
    color: var(--text-main);
    font: inherit;
    font-size: 0.75rem;
    cursor: pointer;
  }
  button:hover { background: var(--hover-bg); }
  .open { gap: 6px; padding: 0 8px; }
  .dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: #ef4444;
    animation: pulse 1.6s ease-in-out infinite;
  }
  .dot.focus-done { background: #10b981; }
  @keyframes pulse {
    50% { opacity: 0.35; }
  }
  .clock { font-variant-numeric: tabular-nums; font-weight: 600; }
  .what {
    max-width: 160px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--text-muted);
  }
  .stop {
    padding: 0 8px;
    border-left: 1px solid var(--border);
    color: var(--text-muted);
  }
  .stop:hover { color: #ef4444; }
</style>
