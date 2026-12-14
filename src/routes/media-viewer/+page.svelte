<script lang="ts">
  import { onMount } from 'svelte';
  import { page } from '$app/stores';
  import { invoke, convertFileSrc } from "@tauri-apps/api/core";
  import { getCurrentWebviewWindow } from '@tauri-apps/api/webviewWindow';
  import { needsFfmpeg, whenFfmpegArrives } from '$lib/stores/ffmpegStore';
  import { settings } from '$lib/stores/settingsStore';
  import { pinName } from '$lib/stores/pinnedStore';
  import type { MediaType } from '$lib/utils/openMediaWindow';
  import { keyIsTaken } from '$lib/utils/viewerKeys';
  import { sortFiles, type SortConfig } from '$lib/stores/viewModeStore';
  import { formatFileSize, isAudioFile, isImageFile, isPdfFile, isSamePath, isShown, isVideoFile, parentPath } from '../../components/filesystem/hooks/fileUtils';
  import ImageViewer from '../../components/media/ImageViewer.svelte';
  import ImageEditor from '../../components/media/ImageEditor.svelte';
  import AudioEditor from '../../components/media/AudioEditor.svelte';
  import VideoEditor from '../../components/media/VideoEditor.svelte';
  import AudioView from '../../components/media/AudioView.svelte';
  import VideoPlayer from '../../components/media/VideoPlayer.svelte';
  import FfmpegSetup from '../../components/layout/FfmpegSetup.svelte';
  import WindowTitleBar from '../../components/layout/WindowTitleBar.svelte';

  let filePath = '';
  let fileName = '';
  let fileType: MediaType = 'image';
  let mediaSrc = '';
  let imageMeta = { width: 0, height: 0, size: '', type: '' };

  /** Whether the picture or sound is open in its editor. */
  let editing = false;

  let isTranscoding = false;
  let transcodeError = '';

  /** What next and previous go through: the folder's pictures and videos, its sound files, or its PDFs. */
  let files: { path: string; name: string }[] = [];
  let folder = '';
  $: index = files.findIndex((file) => isSamePath(file.path, filePath));
  $: hasPrevious = index > 0;
  $: hasNext = index >= 0 && index < files.length - 1;
  /** Such as "3 of 12". The audio player has its own, as it can be playing a playlist. */
  let songPosition = '';
  $: position = fileType === 'audio' ? songPosition : index >= 0 && files.length > 1 ? `${index + 1} of ${files.length}` : '';

  const appWindow = getCurrentWebviewWindow();

  onMount(() => {
    const params = $page.url.searchParams;
    const type = (params.get('type') as MediaType) || 'image';
    show(params.get('filePath') || '', params.get('fileName') || '', type);
    editing = params.get('edit') === '1' && type !== 'pdf';
    wake();
    const stopWaiting = whenFfmpegArrives(() => {
      if (needsFfmpeg(transcodeError)) show(filePath, fileName, fileType);
    });
    return () => {
      clearTimeout(idleTimer);
      stopWaiting();
    };
  });

  /** Read again whenever the window is gone back to, as files may have come or gone. */
  async function loadFiles() {
    if (!filePath) return;
    // A playlist's songs can be in different folders.
    if (folder !== parentPath(filePath)) {
      folder = parentPath(filePath);
      files = [];
    }
    const from = folder;
    const params = $page.url.searchParams;
    const sort = {
      field: params.get('sortField') || 'name',
      direction: params.get('sortDirection') || 'asc',
    } as SortConfig;
    const belongs =
      fileType === 'audio' ? isAudioFile : fileType === 'pdf' ? isPdfFile : (name: string) => isImageFile(name) || isVideoFile(name);
    try {
      const all = await invoke<{ path: string; name: string; is_dir: boolean; hidden: boolean }[]>('read_directory', { path: from });
      if (from !== folder) return;
      const found = sortFiles(all.filter((file) => !file.is_dir && belongs(file.name) && (isShown(file, $settings.fileShowHidden) || isSamePath(file.path, filePath))), sort);
      // If the file being shown is gone, the old list still knows what was next to it.
      if (!files.length || found.some((file) => isSamePath(file.path, filePath))) files = found;
    } catch (e) {
      console.error('Could not list the other files in the folder:', e);
    }
  }

  let showing = 0;

  async function show(path: string, name: string, type: typeof fileType) {
    const run = ++showing;
    const first = run === 1;
    filePath = path;
    fileName = name;
    fileType = type;
    imageMeta = { width: 0, height: 0, size: '', type: name.split('.').pop()?.toUpperCase() || '' };
    transcodeError = '';
    if (folder !== parentPath(path)) loadFiles();
    isTranscoding = type === 'video';
    if (!first) appWindow.setTitle(name).catch((e) => console.error('Could not rename the window:', e));

    if (type !== 'video') {
      mediaSrc = convertFileSrc(path);
      if (type === 'image') loadSize(path, run);
      return;
    }
    mediaSrc = '';
    // Converting is slow, so not for videos that are only being passed on the way to another.
    if (!first && !/\.(mp4|webm|ogg)$/i.test(name)) await new Promise((resolve) => setTimeout(resolve, 400));
    if (run !== showing) return;
    try {
      const playablePath = await invoke<string>('get_playable_video', { path });
      if (run === showing) mediaSrc = convertFileSrc(playablePath);
    } catch (e) {
      console.error('[MediaViewerPage] Failed to load video:', e);
      if (run === showing) transcodeError = String(e);
    } finally {
      if (run === showing) isTranscoding = false;
    }
  }

  async function loadSize(path: string, run: number) {
    try {
      const { size } = await invoke<{ size: number | null }>('get_file_info', { path });
      if (run === showing && size !== null) imageMeta = { ...imageMeta, size: formatFileSize(size) };
    } catch (e) {
      // It's just left out.
      console.error('Could not get the size of the picture:', e);
    }
  }

  function step(by: 1 | -1) {
    const file = index >= 0 ? files[index + by] : undefined;
    if (!file) return;
    show(file.path, file.name, fileType === 'pdf' ? 'pdf' : isVideoFile(file.name) ? 'video' : 'image');
  }

  /** The arrows over pictures and videos hide when the mouse hasn't moved for a while. */
  let idle = false;
  let idleTimer: ReturnType<typeof setTimeout> | undefined;

  function wake() {
    idle = false;
    clearTimeout(idleTimer);
    idleTimer = setTimeout(() => (idle = true), 3000);
  }

  /** After the editor saves: a picture saved over is shown again, and a copy is among the others. */
  function edited(saved: string, over: boolean) {
    if (over) {
      mediaSrc = `${convertFileSrc(saved)}?v=${Date.now()}`;
      loadSize(saved, showing);
    }
    loadFiles();
  }

  async function handleKeydown(e: KeyboardEvent) {
    // The editor has keys of its own, Esc among them.
    if (keyIsTaken(e) || editing) return;
    if (e.key === 'Escape') {
      if (await appWindow.isFullscreen()) appWindow.setFullscreen(false);
      else appWindow.close();
      return;
    }
    const target = e.target as HTMLElement;
    if (e.key.toLowerCase() === 'e' && fileType === 'audio' && mediaSrc && !e.ctrlKey && !e.altKey && !e.metaKey && !target.matches('select')) {
      e.preventDefault();
      editing = true;
      return;
    }
    // The audio player goes to the next song itself.
    if (e.ctrlKey || e.altKey || e.metaKey || fileType === 'audio') return;
    // Sliders, lists and PDFs use the arrow keys themselves.
    const arrows = fileType !== 'pdf' && !target.matches('input, select');
    const key = e.key.toLowerCase();
    if (key === 'e' && (fileType === 'image' || fileType === 'video') && mediaSrc) {
      e.preventDefault();
      editing = true;
      return;
    }
    if ((key === 'n' && !target.matches('select')) || (key === 'arrowright' && arrows)) step(1);
    else if ((key === 'p' && !target.matches('select')) || (key === 'arrowleft' && arrows)) step(-1);
    else return;
    e.preventDefault();
  }
</script>

<svelte:window on:keydown={handleKeydown} on:mousemove={wake} on:focus={loadFiles} />

<div class="media-window">
  <WindowTitleBar title={editing ? `Editing ${fileName}` : position ? `${fileName}  (${position})` : fileName} />
  <div class="media-area">
  {#if fileType === 'image' && editing}
    {#if mediaSrc}
      {#key mediaSrc}
        <ImageEditor path={filePath} name={fileName} src={mediaSrc} onclose={() => (editing = false)} onsaved={edited} />
      {/key}
    {/if}
  {:else if fileType === 'image'}
    {#if mediaSrc}
      {#key mediaSrc}
        <ImageViewer
          src={mediaSrc}
          filename={fileName}
          bind:meta={imageMeta}
          onedit={() => (editing = true)}
        />
      {/key}
    {/if}
  {:else if fileType === 'audio' && editing}
    {#if mediaSrc}
      {#key filePath}
        <AudioEditor
          path={filePath}
          name={fileName}
          src={mediaSrc}
          convert={async () => convertFileSrc(await invoke<string>('convert_audio', { path: filePath }))}
          onclose={() => (editing = false)}
          onsaved={edited}
        />
      {/key}
    {/if}
  {:else if fileType === 'audio'}
    {#if mediaSrc}
      <AudioView
        src={mediaSrc}
        path={filePath}
        filename={fileName}
        convert={async () => convertFileSrc(await invoke<string>('convert_audio', { path: filePath }))}
        folder={pinName(folder)}
        folderSongs={files}
        startPlaylist={$page.url.searchParams.get('playlist') ?? ''}
        onshow={(song) => show(song.path, song.name, 'audio')}
        bind:position={songPosition}
        onedit={() => (editing = true)}
      />
    {/if}
  {:else if fileType === 'pdf'}
    {#if mediaSrc}
      {#await import('../../components/media/PdfViewer.svelte') then { default: PdfViewer }}
        {#key mediaSrc}
          <PdfViewer src={mediaSrc} path={filePath} filename={fileName} {hasPrevious} {hasNext} onstep={step} />
        {/key}
      {:catch e}
        <div class="error-container">
          <p class="error-title">Failed to load the PDF viewer</p>
          <p class="error-message">{e}</p>
        </div>
      {/await}
    {/if}
  {:else if fileType === 'video'}
    {#if isTranscoding}
      <div class="loading-container">
        <div class="spinner"></div>
        <p>Preparing video...</p>
        <p class="hint">Getting it ready to play here; this can take a while the first time for some kinds of video</p>
      </div>
    {:else if needsFfmpeg(transcodeError)}
      <div class="error-container">
        <p class="needs-title">This kind of video needs FFmpeg to play</p>
        <div class="needs-setup"><FfmpegSetup /></div>
      </div>
    {:else if transcodeError}
      <div class="error-container">
        <p class="error-title">Failed to load video</p>
        <p class="error-message">{transcodeError}</p>
      </div>
    {:else if mediaSrc && editing}
      {#key filePath}
        <VideoEditor path={filePath} name={fileName} src={mediaSrc} onclose={() => (editing = false)} onsaved={() => loadFiles()} />
      {/key}
    {:else if mediaSrc}
      {#key mediaSrc}
        <VideoPlayer
          src={mediaSrc}
          filename={fileName}
          onedit={() => (editing = true)}
        />
      {/key}
    {/if}
  {/if}

  {#if (fileType === 'image' || fileType === 'video') && (hasPrevious || hasNext) && !editing}
    <button class="step previous" class:idle disabled={!hasPrevious} on:click={() => step(-1)} title="Previous (Left)" aria-label="Previous">
      <svg width="22" height="22" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true"><polyline points="15 5 8 12 15 19" /></svg>
    </button>
    <button class="step next" class:idle disabled={!hasNext} on:click={() => step(1)} title="Next (Right)" aria-label="Next">
      <svg width="22" height="22" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true"><polyline points="9 5 16 12 9 19" /></svg>
    </button>
  {/if}
  </div>
</div>

<style>
  .media-window {
    width: 100vw;
    height: 100vh;
    display: flex;
    flex-direction: column;
    background: #000;
  }

  .media-area {
    flex: 1;
    min-height: 0;
    position: relative;
  }

  .loading-container {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    height: 100%;
    color: white;
    gap: 16px;
    /* Not for videos that are ready straight away. */
    animation: appear 0s 0.25s both;
  }

  @keyframes appear {
    from { visibility: hidden; }
    to { visibility: visible; }
  }

  .step {
    position: absolute;
    top: 50%;
    transform: translateY(-50%);
    z-index: 110;
    display: flex;
    padding: 12px;
    border: 1px solid rgba(255, 255, 255, 0.15);
    border-radius: 50%;
    background: rgba(15, 15, 20, 0.7);
    color: #fff;
    cursor: pointer;
    transition: opacity 0.3s;
  }
  .step:hover:not(:disabled) { background: rgba(70, 70, 80, 0.95); }
  .step:disabled { opacity: 0.25; cursor: default; }
  .step.idle:not(:focus-visible) { opacity: 0; }
  .step.previous { left: 16px; }
  .step.next { right: 16px; }

  .spinner {
    width: 48px;
    height: 48px;
    border: 3px solid rgba(255, 255, 255, 0.2);
    border-top-color: #3b82f6;
    border-radius: 50%;
    animation: spin 1s linear infinite;
  }

  @keyframes spin {
    to { transform: rotate(360deg); }
  }

  .loading-container p {
    margin: 0;
    font-size: 16px;
  }

  .loading-container .hint {
    font-size: 13px;
    color: #888;
  }

  .error-container {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    height: 100%;
    color: white;
    gap: 12px;
    padding: 20px;
    text-align: center;
  }

  .error-title {
    font-size: 18px;
    font-weight: 600;
    color: #ef4444;
    margin: 0;
  }

  .needs-title { margin: 0; font-size: 18px; font-weight: 600; }
  .needs-setup { width: min(480px, 100%); }

  .error-message {
    font-size: 14px;
    color: #888;
    margin: 0;
    max-width: 500px;
    word-break: break-word;
  }
</style>