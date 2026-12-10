<script lang="ts">
  import { onMount, onDestroy } from 'svelte';
  import {
    requestPreview,
    forgetPreview,
    previewKey,
    acquirePlaybackSlot,
    observeVisibility,
    type PreviewOptions,
  } from '../filesystem/hooks/videoPreviewQueue';
  import { thumbnailLoader } from '../filesystem/hooks/useThumbnailLoader';
  import { isVideoFile, getDisplayName } from '../filesystem/hooks/fileUtils';
  import FileIcon from '../ui/FileIcon.svelte';
  import { settings } from '$lib/stores/settingsStore';
  import GitDot from './GitDot.svelte';

  export let file: any;
  export let index: number;
  export let isSelected: boolean = false;
  export let isFocused: boolean = false;
  export let isBeingDragged: boolean = false;
  export let isRenaming: boolean = false;
  export let renameValue: string = '';
  export let folderSize: number | null | undefined = undefined;

  // Callback props
  export let onclick: ((detail: any) => void) | undefined = undefined;
  export let onkeydown: ((detail: any) => void) | undefined = undefined;
  export let ondblclick: ((detail: any) => void) | undefined = undefined;
  export let oncontextmenu: ((detail: any) => void) | undefined = undefined;
  export let ondragstart: ((detail: any) => void) | undefined = undefined;
  export let ondragend: ((detail: any) => void) | undefined = undefined;
  export let ondragenter: ((detail: any) => void) | undefined = undefined;
  export let ondragover: ((detail: any) => void) | undefined = undefined;
  export let ondragleave: ((detail: any) => void) | undefined = undefined;
  export let ondrop: ((detail: any) => void) | undefined = undefined;
  export let onrenamesubmit: ((detail: any) => void) | undefined = undefined;

  let renameInput: HTMLInputElement;

  // Video preview state
  const HOVER_DELAY = 250;
  const PREVIEW_FPS = 15;
  let videoEl: HTMLVideoElement | undefined;
  let hoverTimeout: number | null = null;
  let hoverReady = false;
  let inView = false;
  let pageVisible = typeof document === 'undefined' ? true : !document.hidden;
  let isPlaying = false;
  let activeKey: string | null = null;
  let playingOpts: PreviewOptions | null = null;
  let runId = 0;
  let releaseSlot: (() => void) | null = null;

  $: if (isRenaming && renameInput) {
    renameInput.focus();
    renameInput.select();
  }

  $: thumbnail = $thumbnailLoader.thumbnails.get(file.name);
  $: isLoadingThumbnail = $thumbnailLoader.loadingSet.has(file.name);
  $: isVideo = isVideoFile(file.name);
  $: iconSize = $settings.fileGridIconSize;
  $: showExtensions = $settings.fileShowExtensions;
  $: showFolderSize = $settings.fileShowFolderSize;
  $: videoPreviewEnabled = $settings.fileEnableVideoPreview;
  $: videoPreviewDuration = $settings.fileVideoPreviewDuration;
  $: videoPreviewResolution = $settings.fileVideoPreviewResolution;
  $: useHardwareAccel = $settings.fileUseHardwareAccel;
  $: autoplayEnabled = $settings.fileVideoAutoplay;

  // Format size for display
  function formatSize(bytes: number | null | undefined): string {
    if (bytes === null || bytes === undefined) return '—';
    if (bytes === 0) return '0 B';
    const k = 1024;
    const sizes = ['B', 'KB', 'MB', 'GB', 'TB'];
    const i = Math.floor(Math.log(bytes) / Math.log(k));
    return parseFloat((bytes / Math.pow(k, i)).toFixed(1)) + ' ' + sizes[i];
  }

  // --- Video previews -------------------------------------------------------
  // A tile plays its preview clip while it is on screen (autoplay) or hovered.
  // The clip comes from a shared queue backed by an on-disk cache, and a shared
  // cap limits how many play at once. Off-screen tiles release everything.

  $: wantPlay =
    isVideo &&
    pageVisible &&
    ((autoplayEnabled && inView) || (videoPreviewEnabled && hoverReady));
  let previewOpts: PreviewOptions;
  $: previewOpts = {
    path: file.path,
    maxDuration: videoPreviewDuration,
    resolution: videoPreviewResolution,
    fps: PREVIEW_FPS,
    useHardwareAccel,
  };
  $: syncPlayback(wantPlay, previewKey(previewOpts), hoverReady);

  function syncPlayback(want: boolean, key: string, hovered: boolean) {
    // Restart when the clip changes, or when a hovered tile is still waiting for a
    // playback slot (hover skips the cap, so it should start right away).
    if (want && (key !== activeKey || (hovered && !playingOpts))) {
      stopPlayback();
      startPlayback(key);
    } else if (!want && activeKey) {
      stopPlayback();
    }
  }

  async function startPlayback(key: string) {
    activeKey = key;
    const run = ++runId;
    const opts = previewOpts;
    const url = await requestPreview(opts, () => run === runId && wantPlay);
    if (run !== runId || !url) return;

    releaseSlot = acquirePlaybackSlot(() => {
      if (run !== runId || !videoEl) return;
      playingOpts = opts;
      videoEl.src = url;
      videoEl.play().catch(() => {});
    }, hoverReady);
  }

  function stopPlayback() {
    runId++;
    activeKey = null;
    playingOpts = null;
    releaseSlot?.();
    releaseSlot = null;
    isPlaying = false;
    if (videoEl && videoEl.hasAttribute('src')) {
      videoEl.pause();
      // Dropping the src and calling load() frees the decoder, not just the frame.
      videoEl.removeAttribute('src');
      videoEl.load();
    }
  }

  function handleVideoError() {
    // A cached clip that no longer exists (e.g. the cache was cleared): forget it
    // so the next attempt makes it again.
    if (playingOpts) forgetPreview(playingOpts);
    stopPlayback();
  }

  function handleHoverStart() {
    if (!videoPreviewEnabled || !isVideo) return;
    hoverTimeout = window.setTimeout(() => (hoverReady = true), HOVER_DELAY);
  }

  function handleHoverEnd() {
    if (hoverTimeout) {
      clearTimeout(hoverTimeout);
      hoverTimeout = null;
    }
    hoverReady = false;
  }

  function handlePageVisibility() {
    pageVisible = !document.hidden;
  }

  /** Action: report whether the video tile is on (or near) screen. */
  function trackVisibility(node: Element) {
    const unobserve = observeVisibility(node, (v) => (inView = v));
    return {
      destroy() {
        unobserve();
        inView = false;
      },
    };
  }

  onMount(() => {
    document.addEventListener('visibilitychange', handlePageVisibility);
    return () => document.removeEventListener('visibilitychange', handlePageVisibility);
  });

  onDestroy(() => {
    handleHoverEnd();
    stopPlayback();
  });

  function handleClick(event: MouseEvent) {
    onclick?.({ event, index, fileName: file.name });
  }

  function handleKeyDown(event: KeyboardEvent) {
    onkeydown?.({ event, index });
  }

  function handleDblClick(event: MouseEvent) {
    ondblclick?.({ event, file });
  }

  function handleContextMenu(event: MouseEvent) {
    event.preventDefault();
    oncontextmenu?.({ event, fileName: file.name });
  }

  function handleDragStart(event: DragEvent) {
    ondragstart?.({ event, file });
  }

  function handleDragEnd(event: DragEvent) {
    ondragend?.({ event });
  }

  function handleDragEnter(event: DragEvent) {
    ondragenter?.({ event, file });
  }

  function handleDragOver(event: DragEvent) {
    ondragover?.({ event, file });
  }

  function handleDragLeave(event: DragEvent) {
    ondragleave?.({ event });
  }

  function handleDrop(event: DragEvent) {
    ondrop?.({ event, file });
  }

  function handleRenameBlur() {
    onrenamesubmit?.({ newName: renameValue });
  }

  function handleRenameKeydown(event: KeyboardEvent) {
    if (event.key === 'Enter') {
      onrenamesubmit?.({ newName: renameValue });
    }
  }

  function handleRenameClick(event: MouseEvent) {
    event.stopPropagation();
  }
</script>

<div
  id="file-btn-{index}"
  class="grid-item"
  class:selected={isSelected}
  class:focused={isFocused}
  class:being-dragged={isBeingDragged}
  draggable="true"
  on:dragstart={handleDragStart}
  on:dragend={handleDragEnd}
  on:dragenter={handleDragEnter}
  on:dragover={handleDragOver}
  on:dragleave={handleDragLeave}
  on:drop={handleDrop}
  on:click={handleClick}
  on:keydown={handleKeyDown}
  on:dblclick={handleDblClick}
  on:contextmenu={handleContextMenu}
  role="button"
  tabindex="0"
>
  <div class="item-content" class:selected={isSelected}>
    <div 
      class="icon" 
      style="min-width: {iconSize}px; height: {iconSize}px;"
    >
      <GitDot path={file.path} name={file.name} isDir={file.is_dir} corner />
      {#if file.is_dir}
        <FileIcon name={file.name} isDir={file.is_dir} size={Math.round(iconSize * 0.75)} />
      {:else if isVideo}
        <div
          class="video-container"
          style="width: {iconSize}px; height: {iconSize}px;"
          use:trackVisibility
          on:mouseenter={handleHoverStart}
          on:mouseleave={handleHoverEnd}
          role="presentation"
        >
          {#if thumbnail}
            <img 
              src={thumbnail} 
              alt={file.name} 
              class="thumbnail video-poster"
              style="max-width: {iconSize}px; max-height: {iconSize}px;"
            />
          {:else if isLoadingThumbnail}
            <div class="loading-indicator">⏳</div>
          {:else}
            <FileIcon name={file.name} isDir={file.is_dir} size={Math.round(iconSize * 0.75)} />
          {/if}
          
          <video
            class="thumbnail video-preview"
            class:playing={isPlaying}
            bind:this={videoEl}
            muted
            loop
            playsinline
            disablepictureinpicture
            preload="none"
            on:playing={() => (isPlaying = true)}
            on:error={handleVideoError}
          >
            <track kind="captions" />
          </video>
        </div>
      {:else if thumbnail}
        <img 
          src={thumbnail} 
          alt={file.name} 
          class="thumbnail" 
          style="max-width: {iconSize}px; max-height: {iconSize}px;"
        />
      {:else if isLoadingThumbnail}
        <div class="loading-indicator">⏳</div>
      {:else}
        <FileIcon name={file.name} isDir={file.is_dir} size={Math.round(iconSize * 0.75)} />
      {/if}
    </div>

    {#if isRenaming}
      <input
        bind:this={renameInput}
        bind:value={renameValue}
        type="text"
        class="rename-input"
        on:click={handleRenameClick}
        on:blur={handleRenameBlur}
        on:keydown={handleRenameKeydown}
      />
    {:else}
      <span class="label" title={file.name}>{getDisplayName(file, showExtensions)}</span>
      {#if file.is_dir && showFolderSize && folderSize !== undefined}
        <span
          class="folder-size"
          title={folderSize === null ? 'Not measured: too many files, or no access' : undefined}
        >{formatSize(folderSize)}</span>
      {/if}
    {/if}
  </div>
</div>

<style>
  .grid-item {
    background-color: rgba(0, 0, 0, 0.01);
    border: 2px solid transparent;
    box-sizing: border-box;
    border-radius: 4px;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: flex-start;
    padding-top: 8px;
    cursor: default;
    color: var(--text-muted);
    text-align: center;
    padding: 8px 5px 5px 5px;
    position: relative;
    outline: none;
    user-select: none;
    -webkit-user-select: none;
    transition: opacity 0.2s, transform 0.2s;
    overflow: visible;
  }

  /* Tiles that are scrolled out of sight aren't drawn, for folders with thousands of files.
     This also clips a tile to its edges, which a selected one goes over. */
  .grid-item:not(.selected) {
    content-visibility: auto;
  }

  .grid-item.being-dragged {
    opacity: 0.4;
  }

  .grid-item:hover {
    background-color: var(--hover-bg);
    color: var(--text-main);
  }

  .grid-item.selected {
    color: var(--text-main);
    z-index: 10;
    background-color: transparent;
  }

  .item-content {
    display: flex;
    flex-direction: column;
    align-items: center;
  }

  .item-content.selected {
    background-color: var(--selection);
    border: 2px solid var(--border-focus);
    border-radius: 4px;
    padding: 8px;
    min-width: 90px;
    margin: -10px;
  }

  .item-content.selected .icon {
    margin-bottom: 4px;
  }

  .item-content.selected .label {
    -webkit-line-clamp: unset;
    line-clamp: unset;
    display: block;
    white-space: normal;
    overflow: visible;
    width: 100%;
    text-align: center;
  }

  .grid-item.selected.focused {
    background-color: transparent;
  }

  /* drag-over is added via classList in hooks/useFileDragDrop.ts */
  .grid-item:global(.drag-over) {
    background-color: rgba(59, 130, 246, 0.3);
    border: 2px dashed #3b82f6;
    transform: scale(1.05);
  }

  .icon {
    position: relative;
    margin-bottom: 5px;
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .video-container {
    position: relative;
    display: flex;
    align-items: center;
    justify-content: center;
    pointer-events: auto;
  }

  .thumbnail {
    object-fit: cover;
    border-radius: 2px;
  }

  .video-poster {
    position: absolute;
    top: 0;
    left: 0;
    width: 100%;
    height: 100%;
    object-fit: cover;
    border-radius: 2px;
    z-index: 1;
  }

  .video-preview {
    position: absolute;
    top: 0;
    left: 0;
    width: 100%;
    height: 100%;
    object-fit: cover;
    border-radius: 2px;
    z-index: 2;
    /* Stay invisible until the first frame is up, so the poster never flashes black. */
    opacity: 0;
    transition: opacity 0.15s;
    pointer-events: none;
  }

  .video-preview.playing {
    opacity: 1;
  }

  .loading-indicator {
    font-size: 24px;
    animation: spin 2s linear infinite;
  }

  @keyframes spin {
    0% { transform: rotate(0deg); }
    100% { transform: rotate(360deg); }
  }

  .label {
    font-size: 11px;
    word-break: break-word;
    max-width: 100%;
    overflow: hidden;
    text-overflow: ellipsis;
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
  }

  .folder-size {
    font-size: 9px;
    color: var(--text-muted);
    margin-top: 2px;
  }

  .rename-input {
    width: 80px;
    font-size: 11px;
    text-align: center;
    background: var(--bg-main);
    color: var(--text-main);
    border: 1px solid var(--border-focus);
    border-radius: 2px;
    padding: 2px 4px;
    outline: none;
  }

  .rename-input:focus {
    border-color: var(--border-focus);
  }
</style>