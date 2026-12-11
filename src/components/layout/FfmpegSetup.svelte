<script lang="ts">
  // Shows whether FFmpeg is installed, with a button that installs it. Used by the setup
  // window, Settings, and the media viewer when a file can't be played without it.
  import { onMount } from 'svelte';
  import { cancelFfmpegInstall, checkFfmpeg, ffmpeg, installFfmpeg, watchFfmpeg } from '$lib/stores/ffmpegStore';

  let checking = $state(false);
  let stillMissing = $state(false);

  onMount(() => {
    watchFfmpeg();
  });

  const megabytes = (bytes: number) => Math.round(bytes / 1_000_000);

  const percent = $derived(
    $ffmpeg?.stage === 'downloading' && $ffmpeg.total ? Math.round(($ffmpeg.received / $ffmpeg.total) * 100) : undefined,
  );

  function install() {
    stillMissing = false;
    installFfmpeg();
  }

  async function check() {
    checking = true;
    stillMissing = false;
    try {
      await checkFfmpeg();
      stillMissing = $ffmpeg?.stage === 'missing';
    } catch (e) {
      console.error('Could not check for FFmpeg:', e);
      stillMissing = true;
    } finally {
      checking = false;
    }
  }
</script>

<div class="setup">
  <div class="top">
    <div class="what">
      <span class="name">FFmpeg</span>
      <span class="about">Free add-on for video thumbnails and previews, and for playing more kinds of video and sound files.</span>
    </div>
    {#if !$ffmpeg}
      <span class="status">Checking…</span>
    {:else if $ffmpeg.stage === 'installed'}
      <span class="status ready" title={$ffmpeg.path}>✓ Installed</span>
    {:else if $ffmpeg.stage === 'missing'}
      <button class="install" onclick={install}>{$ffmpeg.error ? 'Try again' : 'Install'}</button>
    {:else if $ffmpeg.stage === 'downloading'}
      <button class="plain" onclick={cancelFfmpegInstall}>Cancel</button>
    {/if}
  </div>

  {#if $ffmpeg?.stage === 'downloading' || $ffmpeg?.stage === 'unpacking'}
    <div
      class="track"
      role="progressbar"
      aria-label="Installing FFmpeg"
      aria-valuemin={0}
      aria-valuemax={100}
      aria-valuenow={$ffmpeg.stage === 'unpacking' ? 100 : percent}
    >
      <div class="bar" style:width="{$ffmpeg.stage === 'unpacking' ? 100 : (percent ?? 0)}%"></div>
    </div>
    <p class="note">
      {#if $ffmpeg.stage === 'unpacking'}
        Almost done…
      {:else if $ffmpeg.total}
        Downloading… {megabytes($ffmpeg.received)} of {megabytes($ffmpeg.total)} MB
      {:else}
        Starting the download…
      {/if}
    </p>
  {:else if $ffmpeg?.stage === 'missing'}
    {#if $ffmpeg.error}<p class="note error" role="alert">{$ffmpeg.error}</p>{/if}
    <p class="note">
      About 120 MB to download. No restart needed. Already have it?
      <button class="link" onclick={check} disabled={checking}>{checking ? 'Checking…' : 'Check again'}</button>
      {#if stillMissing}<span role="status">It wasn't found.</span>{/if}
    </p>
  {/if}
</div>

<style>
  .setup {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 14px;
    border: 1px solid var(--border);
    border-radius: 6px;
    background: var(--bg-main);
    color: var(--text-main);
    text-align: left;
  }
  .top { display: flex; align-items: center; gap: 16px; }
  .what { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 3px; }
  .name { font-weight: 600; }
  .about, .note { font-size: 0.82rem; line-height: 1.45; color: var(--text-muted); }
  .note { margin: 0; }
  .error { color: #f85149; }
  .status { flex-shrink: 0; font-size: 0.88rem; color: var(--text-muted); }
  .ready { font-weight: 600; color: var(--text-main); }

  button { flex-shrink: 0; font: inherit; cursor: pointer; }
  .install, .plain { padding: 8px 18px; border-radius: 4px; font-size: 0.9rem; font-weight: 500; }
  .install { border: 1px solid transparent; background: var(--border-focus); color: var(--accent-text); }
  .plain { border: 1px solid var(--border); background: var(--bg-input); color: var(--text-main); }
  .plain:hover { border-color: var(--border-focus); }
  .link { padding: 0; border: none; background: none; color: var(--text-main); text-decoration: underline; }
  .link:disabled { cursor: default; opacity: 0.6; }

  .track { height: 6px; border-radius: 3px; background: var(--border); overflow: hidden; }
  .bar { height: 100%; border-radius: 3px; background: var(--border-focus); transition: width 0.15s linear; }
</style>
