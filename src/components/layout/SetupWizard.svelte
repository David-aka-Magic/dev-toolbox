<script lang="ts">
  // Opens by itself the first time the app runs on a computer without FFmpeg. After that,
  // FFmpeg can be installed from Settings, or from a file that needs it.
  import { onMount } from 'svelte';
  import { ffmpeg, watchFfmpeg } from '$lib/stores/ffmpegStore';
  import { settings } from '$lib/stores/settingsStore';
  import Modal from '../ui/Modal.svelte';
  import FfmpegSetup from './FfmpegSetup.svelte';

  let open = $state(false);

  onMount(async () => {
    if ($settings.setupSeen) return;
    await watchFfmpeg();
    open = $ffmpeg !== null && $ffmpeg.stage !== 'installed';
  });

  function close() {
    open = false;
    $settings.setupSeen = true;
  }

  const ready = $derived($ffmpeg?.stage === 'installed');
  const busy = $derived($ffmpeg?.stage === 'downloading' || $ffmpeg?.stage === 'unpacking');
</script>

<Modal {open} title="Welcome to Dev Toolkit" width="520px" on:close={close}>
  <div class="welcome">
    {#if ready}
      <p>You're all set. Videos and sound files are ready to go.</p>
    {:else}
      <p>The app is ready to use. There's one optional extra, which it can install for you:</p>
    {/if}
    <FfmpegSetup />
    {#if busy}
      <p class="later">You can start using the app while this finishes.</p>
    {:else if !ready}
      <p class="later">You can also do this later, in Settings → General.</p>
    {/if}
  </div>
  <div slot="footer">
    <button class:primary={ready} onclick={close}>
      {ready ? 'Get started' : busy ? 'Continue in the background' : 'Not now'}
    </button>
  </div>
</Modal>

<style>
  .welcome { display: flex; flex-direction: column; gap: 14px; }
  p { margin: 0; line-height: 1.5; color: var(--text-main); }
  .later { font-size: 0.82rem; color: var(--text-muted); }
  button {
    padding: 8px 16px;
    border: 1px solid var(--border);
    border-radius: 4px;
    background: var(--bg-input);
    color: var(--text-main);
    font: inherit;
    font-size: 0.9rem;
    cursor: pointer;
  }
  button:hover { border-color: var(--border-focus); }
  .primary { border-color: transparent; background: var(--border-focus); color: var(--accent-text); }
</style>
