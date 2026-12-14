<script module lang="ts">
  export type Repeat = 'off' | 'all' | 'one';
</script>

<script lang="ts">
  import type { Snippet } from 'svelte';
  import { onMount, tick, untrack } from 'svelte';
  import { settings } from '$lib/stores/settingsStore';
  import { needsFfmpeg, whenFfmpegArrives } from '$lib/stores/ffmpegStore';
  import FfmpegSetup from '../layout/FfmpegSetup.svelte';
  import { keyIsTaken } from '$lib/utils/viewerKeys';
  import { BAR_COUNT, barLevels, formatTime, readWaveform } from '$lib/utils/audioWaves';

  let {
    src,
    filename,
    convert,
    onprevious,
    onnext,
    repeat = $bindable('off'),
    loop,
    shuffle,
    onshuffle,
    showList = $bindable(false),
    list,
    onended,
    onfailed,
    onplaying,
    onedit,
  }: {
    src: string;
    filename: string;
    /** Makes a copy that can be played, for a file that can't be, and returns where it is. */
    convert: () => Promise<string>;
    /** Left out when there's nothing before or after this file. */
    onprevious?: () => void;
    onnext?: () => void;
    repeat?: Repeat;
    /** Whether to start this file again when it ends. */
    loop: boolean;
    shuffle: boolean;
    onshuffle: () => void;
    /** Whether the list is shown beside the sound. */
    showList?: boolean;
    list: Snippet;
    onended: () => void;
    /** It can't be played, not even converted. */
    onfailed: () => void;
    onplaying: () => void;
    /** Opens the file in the sound editor; left out where there's none. */
    onedit?: () => void;
  } = $props();

  const SKIP_SECONDS = 5;
  const CANT_PLAY = "This file couldn't be played. It may be damaged, or not really be a sound file.";
  const SPEEDS = [0.5, 0.75, 1, 1.25, 1.5, 2];

  let audio: HTMLAudioElement;
  let barsCanvas: HTMLCanvasElement;
  let waveCanvas: HTMLCanvasElement;

  let paused = $state(true);
  let duration = $state(0);
  let currentTime = $state(0);
  let volume = $state($settings.mediaDefaultVolume);
  let muted = $state(false);
  let speed = $state(1);
  let error = $state('');
  /** It would play if FFmpeg was installed. */
  let ffmpegMissing = $state(false);
  /** Where the converted copy is, once there is one. */
  let convertedSrc = $state('');
  let converting = $state(false);
  const playing = $derived(convertedSrc || src);
  /** How loud each small slice of the file is, from 0 to 1. */
  let wave = $state.raw<Float32Array | null>(null);
  let waveNote = $state('Drawing the sound wave…');
  /** Where the mouse is along the wave, from 0 to 1. */
  let hover = $state<number | null>(null);

  // ── Sound ────────────────────────────────────────────────────────────────
  // The sound goes through the analyser, which the bars are drawn from, and then the volume,
  // so that turning it down doesn't shrink the bars.

  let context: AudioContext | undefined;
  let analyser: AnalyserNode | undefined;
  let gain: GainNode | undefined;
  let levels = new Uint8Array(0);

  function connect() {
    if (context) return;
    context = new AudioContext();
    analyser = context.createAnalyser();
    analyser.fftSize = 4096;
    analyser.smoothingTimeConstant = 0.8;
    levels = new Uint8Array(analyser.frequencyBinCount);
    gain = context.createGain();
    context.createMediaElementSource(audio).connect(analyser).connect(gain).connect(context.destination);
    applyVolume();
  }

  function applyVolume() {
    if (gain) gain.gain.value = muted ? 0 : volume;
  }

  async function play() {
    connect();
    // Not waited for: it never finishes if playing has to wait for a click.
    context?.resume();
    try {
      await audio.play();
    } catch (e) {
      // Not being allowed to start by itself is fine: the play button is right there. A file
      // that can't be played is handled by cantPlay.
      console.warn('Not playing:', e);
    }
  }

  /** The browser can't play some kinds, such as Apple Lossless, but a converted copy will do. */
  async function cantPlay() {
    if (converting) return;
    if (convertedSrc) {
      error = CANT_PLAY;
      onfailed();
      return;
    }
    converting = true;
    const from = src;
    try {
      const copy = await convert();
      if (closed || from !== src) return;
      convertedSrc = copy;
      converting = false;
      await tick();
      loadWave();
      play();
    } catch (e) {
      console.error('Could not convert the sound file:', e);
      if (closed || from !== src) return;
      converting = false;
      ffmpegMissing = needsFfmpeg(e);
      error = ffmpegMissing ? 'This kind of sound file needs FFmpeg to play.' : CANT_PLAY;
      onfailed();
    }
  }

  onMount(() =>
    whenFfmpegArrives(() => {
      if (!ffmpegMissing) return;
      ffmpegMissing = false;
      error = '';
      cantPlay();
    }),
  );

  let closed = false;

  /** Plays the file it's been given, keeping the volume, speed and so on from the last one. */
  async function start() {
    convertedSrc = '';
    converting = false;
    error = '';
    ffmpegMissing = false;
    // Dragging to the end of one song shouldn't go on into the next.
    dragging = false;
    wave = null;
    await tick();
    if (closed) return;
    loadWave();
    play();
  }

  async function loadWave() {
    const from = playing;
    waveNote = 'Drawing the sound wave…';
    try {
      const result = await readWaveform(from);
      if (closed || from !== playing) return;
      wave = result;
      waveNote = result ? '' : 'This file is too big to draw its sound wave';
      draw();
    } catch (e) {
      if (closed || from !== playing) return;
      console.error('Could not draw the sound wave:', e);
      waveNote = "The sound wave couldn't be drawn";
    }
  }

  function togglePlay() {
    if (audio.paused) play();
    else audio.pause();
  }

  function seek(seconds: number) {
    if (!duration) return;
    // Going to some places just before the end of a FLAC file makes the browser give up on it.
    if (duration - seconds < 0.3) seconds = duration;
    audio.currentTime = Math.min(duration, Math.max(0, seconds));
    currentTime = audio.currentTime;
    draw();
  }

  function setVolume(value: number) {
    volume = Math.min(1, Math.max(0, value));
    muted = false;
    applyVolume();
  }

  function toggleMute() {
    muted = !muted;
    applyVolume();
  }

  const REPEATS = { off: 'Repeat is off', all: 'Repeating the list', one: 'Repeating this song' };

  function nextRepeat() {
    repeat = repeat === 'off' ? 'all' : repeat === 'all' ? 'one' : 'off';
  }

  // ── Drawing ──────────────────────────────────────────────────────────────

  let frame = 0;
  let lastDrawn = 0;
  let colors = { accent: '#3b82f6', muted: '#888', text: '#fff' };
  let bars = new Float32Array(BAR_COUNT);
  /** The small caps above the bars, which fall slowly. */
  const caps = new Float32Array(BAR_COUNT);

  function readColors() {
    const style = getComputedStyle(waveCanvas);
    const read = (name: string, fallback: string) => style.getPropertyValue(name).trim() || fallback;
    colors = { accent: read('--border-focus', '#3b82f6'), muted: read('--text-muted', '#888'), text: read('--text-main', '#fff') };
  }

  /** Clears a canvas, sized to the screen's real pixels so it's sharp. */
  function prepare(canvas: HTMLCanvasElement) {
    const { clientWidth: width, clientHeight: height } = canvas;
    const ratio = window.devicePixelRatio || 1;
    const [w, h] = [Math.round(width * ratio), Math.round(height * ratio)];
    if (canvas.width !== w || canvas.height !== h) {
      canvas.width = w;
      canvas.height = h;
    }
    const pen = canvas.getContext('2d')!;
    pen.setTransform(ratio, 0, 0, ratio, 0, 0);
    pen.clearRect(0, 0, width, height);
    return { pen, width, height };
  }

  /** Draws the live bars. Returns whether anything is still moving. */
  function drawBars(): boolean {
    const { pen, width, height } = prepare(barsCanvas);
    // By the clock, so that things fall at the same speed on any screen.
    const now = performance.now();
    const seconds = Math.min(0.25, (now - lastDrawn) / 1000);
    lastDrawn = now;
    if (analyser && context && !audio.paused) {
      analyser.getByteFrequencyData(levels);
      bars = barLevels(levels, context.sampleRate);
    } else {
      // The analyser stops where it was when the sound does, so the bars are let down here.
      bars = bars.map((level) => (level > 0.01 ? level * Math.exp(-8 * seconds) : 0));
    }
    const step = width / BAR_COUNT;
    const barWidth = Math.max(1, step * 0.7);
    let moving = false;
    for (let i = 0; i < BAR_COUNT; i++) {
      caps[i] = Math.max(bars[i], caps[i] - 0.5 * seconds);
      if (caps[i] > 0) moving = true;
      const x = i * step + (step - barWidth) / 2;
      const barHeight = Math.max(2, bars[i] * (height - 8));
      pen.fillStyle = colors.accent;
      pen.globalAlpha = 0.35 + bars[i] * 0.65;
      pen.fillRect(x, height - barHeight, barWidth, barHeight);
      if (caps[i] > 0) {
        pen.fillStyle = colors.text;
        pen.globalAlpha = 0.7;
        pen.fillRect(x, height - Math.max(2, caps[i] * (height - 8)) - 4, barWidth, 2);
      }
    }
    pen.globalAlpha = 1;
    return moving;
  }

  function drawWave() {
    const { pen, width, height } = prepare(waveCanvas);
    const middle = height / 2;
    const played = duration ? (currentTime / duration) * width : 0;
    const step = 4;
    const count = Math.floor(width / step);
    for (let i = 0; i < count; i++) {
      let loudest = 0;
      if (wave) {
        const from = Math.floor((i / count) * wave.length);
        const to = Math.max(from + 1, Math.floor(((i + 1) / count) * wave.length));
        for (let n = from; n < to; n++) loudest = Math.max(loudest, wave[n]);
      }
      const half = Math.max(1, loudest * (middle - 4));
      const x = i * step;
      pen.fillStyle = x < played ? colors.accent : colors.muted;
      pen.globalAlpha = x < played ? 1 : 0.45;
      pen.fillRect(x, middle - half, step - 1, half * 2);
    }
    pen.globalAlpha = 1;
    pen.fillStyle = colors.text;
    if (duration) pen.fillRect(Math.min(width - 2, played), 0, 2, height);
    if (hover !== null && duration) {
      pen.globalAlpha = 0.4;
      pen.fillRect(hover * width, 0, 1, height);
      pen.globalAlpha = 1;
    }
  }

  /** Draws, and keeps going for as long as something moves. */
  function draw() {
    cancelAnimationFrame(frame);
    frame = requestAnimationFrame(() => {
      if (!audio) return;
      currentTime = audio.currentTime;
      drawWave();
      const moving = drawBars();
      if (!audio.paused || moving) draw();
    });
  }

  // ── The wave as a slider ─────────────────────────────────────────────────

  let dragging = false;

  function along(e: PointerEvent) {
    const box = waveCanvas.getBoundingClientRect();
    return Math.min(1, Math.max(0, (e.clientX - box.left) / box.width));
  }

  function onpointerdown(e: PointerEvent) {
    if (e.button !== 0) return;
    dragging = true;
    waveCanvas.setPointerCapture(e.pointerId);
    seek(along(e) * duration);
  }

  function onpointermove(e: PointerEvent) {
    hover = along(e);
    if (dragging) seek(hover * duration);
    else draw();
  }

  function onpointerleave() {
    hover = null;
    draw();
  }

  function onkeydown(e: KeyboardEvent) {
    if (e.ctrlKey || e.altKey || e.metaKey || keyIsTaken(e)) return;
    const target = e.target as HTMLElement;
    // The volume slider and speed list use the arrow keys themselves.
    const usesArrows = target.matches('input, select');
    const key = e.key.toLowerCase();
    if (key === ' ' && !target.matches('select')) togglePlay();
    else if (key === 'arrowleft' && !usesArrows) seek(currentTime - SKIP_SECONDS);
    else if (key === 'arrowright' && !usesArrows) seek(currentTime + SKIP_SECONDS);
    else if (key === 'arrowup' && !usesArrows) setVolume(volume + 0.05);
    else if (key === 'arrowdown' && !usesArrows) setVolume(volume - 0.05);
    else if (key === 'home' && !usesArrows) seek(0);
    else if (key === 'm') toggleMute();
    else if (key === 'l' && !target.matches('select')) nextRepeat();
    else if (key === 's' && !target.matches('select')) onshuffle();
    else return;
    e.preventDefault();
  }

  onMount(() => {
    readColors();
    const resized = new ResizeObserver(() => {
      readColors();
      draw();
    });
    resized.observe(waveCanvas);
    resized.observe(barsCanvas);

    return () => {
      closed = true;
      cancelAnimationFrame(frame);
      resized.disconnect();
      audio?.pause();
      context?.close();
    };
  });

  $effect(() => {
    src;
    untrack(start);
  });

  // A new file would otherwise go back to normal speed.
  $effect(() => {
    audio.defaultPlaybackRate = speed;
  });
</script>

<svelte:window {onkeydown} />

<div class="audio-player">
  <!-- crossorigin, because without it the analyser only hears silence. -->
  <audio
    bind:this={audio}
    src={playing}
    crossorigin="anonymous"
    {loop}
    bind:playbackRate={speed}
    ondurationchange={() => { duration = Number.isFinite(audio.duration) ? audio.duration : 0; draw(); }}
    onplay={() => { paused = false; error = ''; draw(); }}
    onpause={() => { paused = true; draw(); }}
    onerror={cantPlay}
    {onended}
    {onplaying}
  ></audio>

  <div class="heading">
    <span class="name" title={filename}>{filename}</span>
    <span class="badge">{filename.split('.').pop()?.toUpperCase()}</span>
  </div>

  <div class="middle">
  <div class="sound">
  <canvas class="bars" bind:this={barsCanvas} aria-hidden="true"></canvas>

  {#if error}<p class="error" role="alert">{error}</p>{/if}
  {#if ffmpegMissing}<div class="needs-setup"><FfmpegSetup /></div>{/if}

  <div class="wave-holder">
    <canvas
      class="wave"
      bind:this={waveCanvas}
      role="slider"
      tabindex="0"
      aria-label="Position"
      aria-valuemin={0}
      aria-valuemax={Math.round(duration)}
      aria-valuenow={Math.round(currentTime)}
      aria-valuetext="{formatTime(currentTime)} of {formatTime(duration)}"
      {onpointerdown}
      {onpointermove}
      {onpointerleave}
      onpointerup={() => (dragging = false)}
      onpointercancel={() => (dragging = false)}
    ></canvas>
    {#if converting}
      <span class="wave-note">Converting this file so it can be played…</span>
    {:else if waveNote}
      <span class="wave-note">{waveNote}</span>
    {/if}
    {#if hover !== null && duration}
      <span class="hover-time" style:left="{hover * 100}%">{formatTime(hover * duration)}</span>
    {/if}
  </div>

  </div>
  {#if showList}{@render list()}{/if}
  </div>

  <div class="controls">
    <span class="time">{formatTime(currentTime)} <span class="dim">/ {formatTime(duration)}</span></span>

    <div class="group">
      {#if onprevious || onnext}
        <button class="icon" onclick={onprevious} disabled={!onprevious} title="Previous (P)" aria-label="Previous">
          <svg width="18" height="18" viewBox="0 0 24 24" fill="currentColor" aria-hidden="true"><rect x="5" y="5" width="2.5" height="14" /><polygon points="19 5 9 12 19 19" /></svg>
        </button>
      {/if}
      <button class="skip" onclick={() => seek(currentTime - SKIP_SECONDS)} title="Back 5 seconds (Left)" aria-label="Back 5 seconds">−5s</button>
      <button class="play" onclick={togglePlay} title={paused ? 'Play (Space)' : 'Pause (Space)'} aria-label={paused ? 'Play' : 'Pause'}>
        {#if paused}
          <svg width="22" height="22" viewBox="0 0 24 24" fill="currentColor" aria-hidden="true"><polygon points="7 4 20 12 7 20" /></svg>
        {:else}
          <svg width="22" height="22" viewBox="0 0 24 24" fill="currentColor" aria-hidden="true"><rect x="6" y="4" width="4" height="16" /><rect x="14" y="4" width="4" height="16" /></svg>
        {/if}
      </button>
      <button class="skip" onclick={() => seek(currentTime + SKIP_SECONDS)} title="Forward 5 seconds (Right)" aria-label="Forward 5 seconds">+5s</button>
      {#if onprevious || onnext}
        <button class="icon" onclick={onnext} disabled={!onnext} title="Next (N)" aria-label="Next">
          <svg width="18" height="18" viewBox="0 0 24 24" fill="currentColor" aria-hidden="true"><polygon points="5 5 15 12 5 19" /><rect x="16.5" y="5" width="2.5" height="14" /></svg>
        </button>
      {/if}
    </div>

    <div class="group end">
      <button class="icon" class:active={shuffle} onclick={onshuffle} title="Shuffle (S)" aria-label="Shuffle" aria-pressed={shuffle}>
        <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true"><path d="M16 3h5v5" /><path d="M4 20L21 3" /><path d="M21 16v5h-5" /><path d="M15 15l6 6" /><path d="M4 4l5 5" /></svg>
      </button>
      <button class="icon repeat" class:active={repeat !== 'off'} onclick={nextRepeat} title="{REPEATS[repeat]} (L)" aria-label={REPEATS[repeat]}>
        <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true"><path d="M17 1l4 4-4 4" /><path d="M3 11V9a4 4 0 0 1 4-4h14" /><path d="M7 23l-4-4 4-4" /><path d="M21 13v2a4 4 0 0 1-4 4H3" /></svg>
        {#if repeat === 'one'}<span class="one" aria-hidden="true">1</span>{/if}
      </button>
      <select bind:value={speed} title="Speed" aria-label="Speed">
        {#each SPEEDS as option}<option value={option}>{option}x</option>{/each}
      </select>
      <button class="icon" onclick={toggleMute} title={muted ? 'Unmute (M)' : 'Mute (M)'} aria-label={muted ? 'Unmute' : 'Mute'}>
        <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true">
          <polygon points="11 5 6 9 2 9 2 15 6 15 11 19 11 5" />
          {#if muted || volume === 0}
            <line x1="23" y1="9" x2="17" y2="15" /><line x1="17" y1="9" x2="23" y2="15" />
          {:else}
            <path d="M15.54 8.46a5 5 0 0 1 0 7.07" />
          {/if}
        </svg>
      </button>
      <input
        type="range" min="0" max="1" step="0.01"
        value={muted ? 0 : volume}
        oninput={(e) => setVolume(Number(e.currentTarget.value))}
        title="Volume (Up and Down)" aria-label="Volume"
      />
      {#if onedit}
        <button class="icon" onclick={onedit} title="Edit (E)" aria-label="Edit">
          <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M12 20h9" /><path d="M16.5 3.5a2.1 2.1 0 0 1 3 3L7 19l-4 1 1-4z" /></svg>
        </button>
      {/if}
      <button class="icon" class:active={showList} onclick={() => (showList = !showList)} title="Playlists" aria-label="Playlists" aria-pressed={showList}>
        <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true"><path d="M3 6h18M3 12h11M3 18h11" /><polygon points="17 12 22 15.5 17 19" fill="currentColor" /></svg>
      </button>
    </div>
  </div>
</div>

<style>
  .audio-player {
    display: flex; flex-direction: column; gap: 14px;
    height: 100%; padding: 18px 24px; box-sizing: border-box;
    background: var(--bg-main); color: var(--text-main); user-select: none;
  }
  .heading { display: flex; align-items: center; gap: 10px; min-width: 0; }
  .name { font-size: 15px; font-weight: 600; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .badge {
    flex: none; padding: 2px 6px; border: 1px solid var(--border); border-radius: 4px;
    color: var(--text-muted); font-size: 11px; font-weight: 600;
  }
  .middle { flex: 1; min-height: 0; display: flex; gap: 18px; }
  .sound { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 14px; }
  .repeat { position: relative; }
  .one { position: absolute; right: 1px; bottom: 0; font-size: 9px; font-weight: 700; line-height: 1; }
  .bars { flex: 1; min-height: 0; width: 100%; }
  .needs-setup { width: min(480px, 100%); margin: 0 auto; }
  .error { margin: 0; color: #f85149; font-size: 13px; text-align: center; }
  .wave-holder { position: relative; flex: none; height: 110px; }
  .wave { display: block; width: 100%; height: 100%; cursor: pointer; touch-action: none; border-radius: 4px; }
  .wave:focus { outline: none; }
  .wave:focus-visible { outline: 1px solid var(--border-focus); outline-offset: 4px; }
  .wave-note {
    position: absolute; left: 50%; top: 10px; transform: translateX(-50%);
    color: var(--text-muted); font-size: 12px; pointer-events: none; white-space: nowrap;
  }
  .hover-time {
    position: absolute; top: -8px; transform: translate(-50%, -100%); pointer-events: none;
    padding: 2px 6px; border: 1px solid var(--border); border-radius: 4px;
    background: var(--bg-panel); font-size: 11px; font-variant-numeric: tabular-nums;
  }
  .controls { flex: none; display: grid; grid-template-columns: 1fr auto 1fr; align-items: center; gap: 12px; }
  .group { display: flex; align-items: center; gap: 10px; }
  .end { justify-content: flex-end; }
  .time { font-size: 13px; font-variant-numeric: tabular-nums; white-space: nowrap; }
  .dim { color: var(--text-muted); }
  button { display: flex; align-items: center; justify-content: center; border: none; background: transparent; color: var(--text-main); cursor: pointer; }
  .play { width: 46px; height: 46px; border: 1px solid var(--border-focus); border-radius: 50%; }
  .play:hover { background: var(--selection); }
  .skip { padding: 6px 8px; border-radius: 4px; color: var(--text-muted); font-size: 12px; }
  .icon { padding: 6px; border-radius: 4px; color: var(--text-muted); }
  .skip:hover, .icon:hover { background: var(--hover-bg); color: var(--text-main); }
  .icon:disabled { opacity: 0.35; background: none; cursor: default; }
  .icon.active { color: var(--border-focus); }
  select { padding: 4px 6px; border: 1px solid var(--border); border-radius: 4px; background: var(--bg-panel); color: var(--text-main); font-size: 12px; }
  input[type='range'] { width: 90px; min-width: 40px; accent-color: var(--border-focus); cursor: pointer; }
</style>
