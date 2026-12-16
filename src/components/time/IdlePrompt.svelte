<script lang="ts">
  // Asked when you come back to a computer that sat idle while a timer ran: keep that
  // time in the entry, or leave it out.
  import Modal from '../ui/Modal.svelte';
  import { showNotice } from '$lib/stores/noticeStore';
  import { dropIdleTime, duration, idleTime, keepIdleTime, timeOfDay } from '$lib/stores/timeTrackerStore';

  const idle = $derived($idleTime);
  const what = $derived(idle?.entry.description || 'your timer');

  function drop(keepGoing: boolean) {
    dropIdleTime(keepGoing).catch((e) => showNotice({ text: 'Could not leave out the idle time:', about: String(e), failed: true }));
  }
</script>

<Modal open={!!idle} title="You were away" width="420px" on:close={keepIdleTime}>
  {#if idle}
    <p class="text">
      The computer sat idle for <strong>{duration(idle.until - idle.since)}</strong>, from {timeOfDay(idle.since)} to {timeOfDay(idle.until)},
      while you were timing <strong>{what}</strong>.
    </p>
  {/if}
  <div slot="footer" class="buttons">
    <button class="btn" onclick={keepIdleTime}>Keep the time</button>
    <button class="btn" onclick={() => drop(false)}>Leave it out and stop</button>
    <button class="btn primary" onclick={() => drop(true)}>Leave it out and keep going</button>
  </div>
</Modal>

<style>
  .text { margin: 0; line-height: 1.5; color: var(--text-main); }
  .buttons { display: flex; gap: 8px; justify-content: flex-end; flex-wrap: wrap; }
  .btn {
    padding: 7px 12px;
    border-radius: 5px;
    border: 1px solid var(--border);
    background: var(--bg-input);
    color: var(--text-main);
    font: inherit;
    font-size: 0.85rem;
    cursor: pointer;
  }
  .btn:hover { border-color: var(--border-focus); }
  .btn.primary { background: #3b82f6; border-color: #3b82f6; color: white; }
  .btn.primary:hover { background: #2563eb; }
</style>
