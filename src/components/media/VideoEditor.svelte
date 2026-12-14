<script lang="ts">
  // The video editor: the picture, and a timeline with a lane of small pictures and one lane
  // for each sound track, such as the desktop sound and the microphone of an OBS recording.
  // Parts are cut from all lanes at once; each sound track has its own volume, volume line and
  // mute. Playing applies the edits on the way; saving has FFmpeg (video_edit.rs) write a new
  // video, on the graphics card when it can.

  import { onDestroy, onMount } from 'svelte';
  import { Channel, convertFileSrc, invoke } from '@tauri-apps/api/core';
  import { save as saveDialog } from '@tauri-apps/plugin-dialog';
  import { needsFfmpeg, whenFfmpegArrives } from '$lib/stores/ffmpegStore';
  import { confirmAction } from '$lib/utils/confirmDialog';
  import { keyIsTaken } from '$lib/utils/viewerKeys';
  import FfmpegSetup from '../layout/FfmpegSetup.svelte';
  import {
    MAX_DB,
    MIN_DB,
    dbToGain,
    envelopeDb,
    fadeGain,
    gainToDb,
    keptParts,
    lengthOf,
    level,
    loudestPeak,
    nextKept,
    shiftRange,
    toOutput,
    typicalDb,
    unpack,
    type Analysis,
    type Edits,
    type Key,
  } from '$lib/audioEdit/levels';

  let {
    path,
    name,
    src,
    onclose,
    onsaved,
  }: {
    path: string;
    name: string;
    /** The video as the player can play it. */
    src: string;
    onclose: () => void;
    onsaved: (path: string) => void;
  } = $props();

  type Info = {
    duration: number;
    width: number;
    height: number;
    fps: number;
    videoCodec: string;
    tracks: { name: string; codec: string; channels: number; sampleRate: number }[];
  };
  type RawAnalysis = { duration: number; sampleRate: number; channels: number; bucketsPerSecond: number; peaks: string; rms: string; topLevel: number };

  /** What changes, and is undone, for one sound track. */
  type TrackState = { keys: Key[]; gain: number; muted: boolean };
  type State = { start: number; end: number; cuts: [number, number][]; fadeIn: number; fadeOut: number; tracks: TrackState[] };

  // ── Loading ───────────────────────────────────────────────────────────
  let info = $state.raw<Info | null>(null);
  let loadError = $state('');
  /** Each sound track's levels, once read, and its playable copy. */
  let analyses = $state.raw<(Analysis | null)[]>([]);
  /** How far reading each track's levels is, from 0 to 1. */
  let trackProgress = $state.raw<number[]>([]);
  let trackSrcs = $state.raw<string[]>([]);
  let trackErrors = $state.raw<string[]>([]);
  let thumbs = $state.raw<(HTMLImageElement | null)[]>([]);
  let thumbCount = 0;

  async function load() {
    loadError = '';
    try {
      const got = await invoke<Info>('video_probe', { path });
      info = got;
      const n = got.tracks.length;
      analyses = Array(n).fill(null);
      trackSrcs = Array(n).fill('');
      trackErrors = Array(n).fill('');
      trackProgress = Array(n).fill(0);
      const start: State = { start: 0, end: got.duration, cuts: [], fadeIn: 0, fadeOut: 0, tracks: got.tracks.map(() => ({ keys: [], gain: 0, muted: false })) };
      history = [start];
      at = 0;
      steps = 1;
      savedAt = 0;
      st = start;
      viewStart = 0;
      viewSpan = got.duration;
      loadThumbs(got);
      got.tracks.forEach((_, i) => loadTrack(i));
    } catch (e) {
      loadError = String(e);
    }
  }

  /** The playable copy and the sound wave come separately, each shown as soon as it's ready. */
  function loadTrack(i: number) {
    const failed = (e: unknown) => (trackErrors = trackErrors.map((s, n) => (n === i ? String(e) : s)));
    invoke<string>('video_audio_track', { path, track: i })
      .then((file) => (trackSrcs = trackSrcs.map((s, n) => (n === i ? convertFileSrc(file) : s))))
      .catch(failed);
    const progress = new Channel<number>();
    progress.onmessage = (p) => (trackProgress = trackProgress.map((x, n) => (n === i ? p : x)));
    invoke<RawAnalysis>('audio_analyze', { path, track: i, progress })
      .then((raw) => {
        const an: Analysis = { ...raw, peaks: unpack(raw.peaks, raw.topLevel), rms: unpack(raw.rms, raw.topLevel) };
        analyses = analyses.map((a, n) => (n === i ? an : a));
        redraw();
      })
      .catch(failed);
  }

  function loadThumbs(got: Info) {
    thumbCount = Math.min(160, Math.max(24, Math.ceil(got.duration / 3)));
    thumbs = Array(thumbCount).fill(null);
    const channel = new Channel<{ index: number; data: string }>();
    channel.onmessage = ({ index, data }) => {
      const img = new Image();
      img.onload = () => {
        thumbs = thumbs.map((t, n) => (n === index ? img : t));
      };
      img.src = `data:image/jpeg;base64,${data}`;
    };
    invoke('video_thumbnails', { path, count: thumbCount, height: 54, thumbs: channel }).catch((e) => console.warn('No small pictures:', e));
  }

  let stopWaiting: (() => void) | undefined;
  onMount(() => {
    load();
    stopWaiting = whenFfmpegArrives(() => {
      if (needsFfmpeg(loadError)) load();
    });
  });

  // ── Edits and undo ────────────────────────────────────────────────────
  let st = $state.raw<State>({ start: 0, end: 0, cuts: [], fadeIn: 0, fadeOut: 0, tracks: [] });
  let history: State[] = [];
  let at = $state(0);
  let steps = $state(1);
  let savedAt = $state(0);
  const dirty = $derived(at !== savedAt);

  function change(next: State) {
    history = history.slice(0, at + 1);
    history.push(next);
    if (history.length > 100) history.shift();
    at = history.length - 1;
    steps = history.length;
    st = next;
  }
  function undo() {
    if (at === 0) return;
    st = history[--at];
    activeKey = -1;
  }
  function redo() {
    if (at >= history.length - 1) return;
    st = history[++at];
    activeKey = -1;
  }
  const setTrack = (i: number, t: Partial<TrackState>) => ({ ...st, tracks: st.tracks.map((x, n) => (n === i ? { ...x, ...t } : x)) });

  const duration = $derived(info?.duration ?? 0);
  /** One track's edits as the sound editor's sums want them. */
  const editsOf = (i: number, s: State = st): Edits => ({
    start: s.start,
    end: s.end,
    cuts: s.cuts,
    keys: s.tracks[i]?.keys ?? [],
    gain: s.tracks[i]?.gain ?? 0,
    fadeIn: s.fadeIn,
    fadeOut: s.fadeOut,
  });
  const parts = $derived(keptParts(editsOf(0), duration));
  const outLength = $derived(lengthOf(parts));

  // ── Selection and view ────────────────────────────────────────────────
  let sel = $state<{ a: number; b: number } | null>(null);
  let cursor = $state(0);
  let viewStart = $state(0);
  let viewSpan = $state(1);
  /** The sound track that the volume buttons work on. */
  let active = $state(0);
  let activeKey = $state(-1);

  let target = $state(-20);
  let ceiling = $state(-14);
  let maxBoost = $state(12);
  let levelsFor = -1;
  $effect(() => {
    // The levels start at the active track's usual loudness.
    const an = analyses[active];
    if (!an || levelsFor === active) return;
    levelsFor = active;
    const typical = typicalDb(an, st.tracks[active]?.keys ?? [], st.start, st.end);
    target = typical === null ? -20 : Math.round(typical);
    ceiling = target + 5;
  });

  const MIN_SPAN = 0.05;
  function setView(start: number, span: number) {
    span = Math.min(Math.max(span, MIN_SPAN), Math.max(duration, MIN_SPAN));
    viewSpan = span;
    viewStart = Math.min(Math.max(0, start), Math.max(0, duration - span));
  }
  const fit = () => setView(0, duration);
  function zoomAround(t: number, factor: number) {
    const span = Math.min(Math.max(viewSpan * factor, MIN_SPAN), duration || 1);
    setView(t - ((t - viewStart) / viewSpan) * span, span);
  }

  // ── Timeline drawing ──────────────────────────────────────────────────
  const RULER = 22;
  const VIDEO_LANE = 58;
  const SOUND_LANE = 80;
  const HEAD = 168;
  let canvas = $state<HTMLCanvasElement>();
  let laneW = $state(0);
  const timelineH = $derived(RULER + VIDEO_LANE + SOUND_LANE * Math.max(1, info?.tracks.length ?? 0) + 2);

  const xOf = (t: number) => ((t - viewStart) / viewSpan) * laneW;
  const tOf = (x: number) => viewStart + (x / laneW) * viewSpan;
  const laneTop = (i: number) => RULER + VIDEO_LANE + i * SOUND_LANE;
  const yOfDb = (i: number, db: number) => laneTop(i) + 5 + ((MAX_DB - db) / (MAX_DB - MIN_DB)) * (SOUND_LANE - 10);
  const dbOfY = (i: number, y: number) => MAX_DB - ((y - laneTop(i) - 5) / (SOUND_LANE - 10)) * (MAX_DB - MIN_DB);
  const laneAt = (y: number) => (y < RULER ? 'ruler' : y < RULER + VIDEO_LANE ? 'video' : Math.floor((y - RULER - VIDEO_LANE) / SOUND_LANE));

  let frame = 0;
  let frameTimer: ReturnType<typeof setTimeout> | undefined;
  /** Draws soon: on the next frame, or shortly anyway, as Windows can hold frames back for a window behind another. */
  function redraw() {
    if (frame) return;
    const now = () => {
      cancelAnimationFrame(frame);
      clearTimeout(frameTimer);
      frame = 0;
      draw();
    };
    frame = requestAnimationFrame(now);
    frameTimer = setTimeout(now, 80);
  }
  $effect(() => {
    void [info, analyses, thumbs, st, sel, cursor, viewStart, viewSpan, laneW, timelineH, active, activeKey, hoverKey, hoverLine, before];
    redraw();
  });

  function column(an: Analysis, from: number, to: number) {
    const bps = an.bucketsPerSecond;
    const i0 = Math.max(0, Math.floor(from * bps));
    const i1 = Math.min(an.peaks.length, Math.max(i0 + 1, Math.ceil(to * bps)));
    let p = 0;
    let r = 0;
    for (let i = i0; i < i1; i++) {
      if (an.peaks[i] > p) p = an.peaks[i];
      if (an.rms[i] > r) r = an.rms[i];
    }
    return [p, r];
  }

  function niceStep(span: number, px: number) {
    const rough = (span / px) * 90;
    return [0.1, 0.2, 0.5, 1, 2, 5, 10, 15, 30, 60, 120, 300, 600, 900, 1800, 3600].find((s) => s >= rough) ?? 3600;
  }

  function stamp(t: number, fine = false) {
    const m = Math.floor(t / 60);
    const s = t - m * 60;
    const sec = fine ? s.toFixed(2).padStart(5, '0') : String(Math.floor(s)).padStart(2, '0');
    return m >= 60 ? `${Math.floor(m / 60)}:${String(m % 60).padStart(2, '0')}:${sec}` : `${m}:${sec}`;
  }

  function draw() {
    const c = canvas;
    if (!c || !laneW || !info) return;
    const H = timelineH;
    const dpr = window.devicePixelRatio || 1;
    if (c.width !== Math.round(laneW * dpr) || c.height !== Math.round(H * dpr)) {
      c.width = Math.round(laneW * dpr);
      c.height = Math.round(H * dpr);
    }
    const ctx = c.getContext('2d')!;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, laneW, H);

    // Small pictures along the video lane, each showing its own moment.
    const vt = RULER + 2;
    const vh = VIDEO_LANE - 4;
    const aspect = info.width && info.height ? info.width / info.height : 16 / 9;
    const tw = Math.max(20, vh * aspect);
    for (let x = 0; x < laneW; x += tw) {
      const t = tOf(x + tw / 2);
      const img = thumbs[Math.min(thumbCount - 1, Math.max(0, Math.floor((t / duration) * thumbCount)))];
      if (img) ctx.drawImage(img, x, vt, tw, vh);
      else {
        ctx.fillStyle = '#1c2030';
        ctx.fillRect(x, vt, tw - 1, vh);
      }
    }

    // Sound lanes.
    info.tracks.forEach((_, i) => {
      const top = laneTop(i);
      const mid = top + SOUND_LANE / 2;
      const half = SOUND_LANE / 2 - 6;
      ctx.fillStyle = i === active ? '#121722' : '#0f1219';
      ctx.fillRect(0, top, laneW, SOUND_LANE);
      ctx.fillStyle = 'rgba(255,255,255,0.06)';
      ctx.fillRect(0, top, laneW, 1);
      const an = analyses[i];
      const track = st.tracks[i];
      if (!an || !track) return;
      const e = editsOf(i);
      for (let x = 0; x < laneW; x++) {
        const t0 = tOf(x);
        const t1 = tOf(x + 1);
        const [p, r] = column(an, t0, t1);
        const tm = (t0 + t1) / 2;
        const out = toOutput(parts, tm);
        const g = out === null || track.muted ? 0 : before ? 1 : dbToGain(e.gain + envelopeDb(e.keys, tm)) * fadeGain(e, out, outLength);
        const op = Math.min(p, 1) * half;
        ctx.fillStyle = 'rgba(148,163,184,0.2)';
        ctx.fillRect(x, mid - op, 1, op * 2 || 1);
        if (g > 0) {
          const ph = Math.min(p * g, 1) * half;
          ctx.fillStyle = i === active ? 'rgba(96,165,250,0.8)' : 'rgba(96,165,250,0.55)';
          ctx.fillRect(x, mid - ph, 1, ph * 2 || 1);
          const rh = Math.min(r * g, 1) * half;
          ctx.fillStyle = 'rgba(191,219,254,0.85)';
          ctx.fillRect(x, mid - rh, 1, rh * 2 || 1);
          if (p * g > 1.0001) {
            ctx.fillStyle = '#ef4444';
            ctx.fillRect(x, top + 2, 1, 4);
            ctx.fillRect(x, top + SOUND_LANE - 6, 1, 4);
          }
        }
      }
      // 0 dB guide and the volume line.
      ctx.strokeStyle = 'rgba(250,204,21,0.25)';
      ctx.setLineDash([4, 4]);
      ctx.beginPath();
      ctx.moveTo(0, yOfDb(i, 0) + 0.5);
      ctx.lineTo(laneW, yOfDb(i, 0) + 0.5);
      ctx.stroke();
      ctx.setLineDash([]);
      if (before || track.muted) return;
      ctx.strokeStyle = i === active ? '#facc15' : 'rgba(250,204,21,0.55)';
      ctx.lineWidth = i === active && hoverLine ? 2.5 : 1.5;
      ctx.beginPath();
      for (let x = 0; x <= laneW; x += 2) {
        const y = yOfDb(i, envelopeDb(track.keys, tOf(x)));
        if (x === 0) ctx.moveTo(x, y);
        else ctx.lineTo(x, y);
      }
      ctx.stroke();
      track.keys.forEach((k, n) => {
        const x = xOf(k.t);
        if (x < -8 || x > laneW + 8) return;
        const on = i === active && (n === activeKey || n === hoverKey);
        ctx.beginPath();
        ctx.arc(x, yOfDb(i, k.db), on ? 5.5 : 4, 0, Math.PI * 2);
        ctx.fillStyle = i === active && n === activeKey ? '#fff' : '#facc15';
        ctx.fill();
      });
      if (i === active && activeKey >= 0 && track.keys[activeKey]) {
        const k = track.keys[activeKey];
        const label = `${k.db > 0 ? '+' : ''}${k.db.toFixed(1)} dB`;
        ctx.font = '11px "Segoe UI", sans-serif';
        const x = Math.min(laneW - 60, xOf(k.t) + 9);
        const y = Math.max(top + 14, yOfDb(i, k.db) - 8);
        ctx.fillStyle = 'rgba(0,0,0,0.75)';
        ctx.fillRect(x - 3, y - 12, ctx.measureText(label).width + 8, 16);
        ctx.fillStyle = '#fff';
        ctx.fillText(label, x + 1, y);
      }
    });

    // Cut and trimmed parts, across every lane.
    let from = 0;
    const gaps: [number, number][] = [];
    for (const [a, b] of parts) {
      if (a > from) gaps.push([from, a]);
      from = b;
    }
    if (from < duration) gaps.push([from, duration]);
    for (const [g0, g1] of gaps) {
      const x0 = Math.max(0, xOf(g0));
      const x1 = Math.min(laneW, xOf(g1));
      if (x1 <= x0) continue;
      ctx.fillStyle = 'rgba(0,0,0,0.6)';
      ctx.fillRect(x0, RULER, x1 - x0, H - RULER);
      ctx.save();
      ctx.beginPath();
      ctx.rect(x0, RULER, x1 - x0, H - RULER);
      ctx.clip();
      ctx.strokeStyle = 'rgba(239,68,68,0.25)';
      for (let x = x0 - H; x < x1; x += 10) {
        ctx.moveTo(x, H);
        ctx.lineTo(x + H, RULER);
      }
      ctx.stroke();
      ctx.restore();
      if (x1 - x0 > 40) {
        ctx.fillStyle = 'rgba(248,113,113,0.95)';
        ctx.font = '11px "Segoe UI", sans-serif';
        ctx.fillText(g0 <= 0 || g1 >= duration ? 'trimmed' : 'cut', x0 + 6, RULER + 14);
      }
    }

    if (sel) {
      ctx.fillStyle = 'rgba(59,130,246,0.2)';
      ctx.fillRect(xOf(sel.a), RULER, xOf(sel.b) - xOf(sel.a), H - RULER);
      ctx.fillStyle = 'rgba(96,165,250,0.9)';
      ctx.fillRect(xOf(sel.a), RULER, 1, H - RULER);
      ctx.fillRect(xOf(sel.b), RULER, 1, H - RULER);
    }

    // Ruler.
    ctx.fillStyle = '#161922';
    ctx.fillRect(0, 0, laneW, RULER);
    const step = niceStep(viewSpan, laneW);
    ctx.font = '10px "Segoe UI", sans-serif';
    ctx.fillStyle = 'rgba(255,255,255,0.55)';
    ctx.strokeStyle = 'rgba(255,255,255,0.25)';
    ctx.beginPath();
    for (let t = Math.ceil(viewStart / step) * step; t <= viewStart + viewSpan; t += step) {
      const x = Math.round(xOf(t)) + 0.5;
      ctx.moveTo(x, RULER - 7);
      ctx.lineTo(x, RULER);
      ctx.fillText(stamp(t, step < 1), x + 3, 12);
    }
    ctx.stroke();

    const px = xOf(cursor);
    if (px >= 0 && px <= laneW) {
      ctx.fillStyle = '#fff';
      ctx.fillRect(Math.round(px), 0, 1.5, H);
      ctx.beginPath();
      ctx.moveTo(px - 5, 0);
      ctx.lineTo(px + 5, 0);
      ctx.lineTo(px, 7);
      ctx.fill();
    }
  }

  // ── Mouse on the timeline ─────────────────────────────────────────────
  type Gesture =
    | { kind: 'select'; from: number; x: number; moved: boolean }
    | { kind: 'key'; track: number; index: number; keys: Key[]; moved: boolean }
    | { kind: 'seek' };
  let gesture: Gesture | null = null;
  let hoverKey = $state(-1);
  let hoverLine = $state(false);
  const clampT = (t: number) => Math.min(Math.max(t, 0), duration);

  function local(e: { clientX: number; clientY: number }) {
    const r = canvas!.getBoundingClientRect();
    return { x: e.clientX - r.left, y: e.clientY - r.top };
  }

  function keyAt(i: number, x: number, y: number) {
    let best = -1;
    let bestD = 8;
    (st.tracks[i]?.keys ?? []).forEach((k, n) => {
      const d = Math.hypot(xOf(k.t) - x, yOfDb(i, k.db) - y);
      if (d < bestD) {
        bestD = d;
        best = n;
      }
    });
    return best;
  }
  const onLine = (i: number, x: number, y: number) => Math.abs(yOfDb(i, envelopeDb(st.tracks[i]?.keys ?? [], tOf(x))) - y) < 7;
  /** A sound lane the volume line can be changed in: loaded, heard, and not comparing. */
  const editable = (lane: number | string): lane is number =>
    typeof lane === 'number' && lane >= 0 && lane < (info?.tracks.length ?? 0) && !before && !st.tracks[lane]?.muted;

  function onPointerDown(e: PointerEvent) {
    if (!info || e.button === 1) return;
    const { x, y } = local(e);
    canvas!.setPointerCapture(e.pointerId);
    const lane = laneAt(y);
    if (typeof lane === 'number' && lane < info.tracks.length && lane !== active) {
      active = lane;
      activeKey = -1;
    }
    if (e.button === 2) {
      if (editable(lane)) {
        const k = keyAt(lane, x, y);
        if (k >= 0) removeKey(lane, k);
      }
      return;
    }
    if (lane === 'ruler') {
      gesture = { kind: 'seek' };
      seek(clampT(tOf(x)));
      return;
    }
    if (editable(lane)) {
      const k = keyAt(lane, x, y);
      if (k >= 0) {
        activeKey = k;
        gesture = { kind: 'key', track: lane, index: k, keys: st.tracks[lane].keys, moved: false };
        return;
      }
      if (onLine(lane, x, y)) {
        const t = clampT(tOf(x));
        const old = st.tracks[lane].keys;
        const keys = [...old, { t, db: envelopeDb(old, t) }].sort((p, q) => p.t - q.t);
        gesture = { kind: 'key', track: lane, index: keys.findIndex((p) => p.t === t), keys, moved: false };
        return;
      }
    }
    activeKey = -1;
    const t = clampT(tOf(x));
    if (e.shiftKey && sel) {
      const from = Math.abs(t - sel.a) < Math.abs(t - sel.b) ? sel.b : sel.a;
      gesture = { kind: 'select', from, x, moved: true };
      sel = { a: Math.min(from, t), b: Math.max(from, t) };
    } else gesture = { kind: 'select', from: t, x, moved: false };
  }

  function onPointerMove(e: PointerEvent) {
    if (!info) return;
    const { x, y } = local(e);
    if (!gesture) {
      const lane = laneAt(y);
      hoverKey = lane === active && editable(lane) ? keyAt(lane, x, y) : -1;
      hoverLine = lane === active && editable(lane) && hoverKey < 0 && onLine(lane, x, y);
      return;
    }
    if (gesture.kind === 'seek') seek(clampT(tOf(x)));
    else if (gesture.kind === 'select') {
      if (!gesture.moved && Math.abs(x - gesture.x) < 3) return;
      gesture.moved = true;
      const t = clampT(tOf(x));
      sel = { a: Math.min(gesture.from, t), b: Math.max(gesture.from, t) };
      if (x > laneW - 20) setView(viewStart + viewSpan * 0.02, viewSpan);
      else if (x < 20) setView(viewStart - viewSpan * 0.02, viewSpan);
    } else {
      const g = gesture;
      const keys = g.keys.slice();
      const old = keys[g.index];
      const lo = g.index > 0 ? keys[g.index - 1].t + 0.001 : 0;
      const hi = g.index < keys.length - 1 ? keys[g.index + 1].t - 0.001 : duration;
      const t = e.shiftKey ? old.t : Math.min(Math.max(tOf(x), lo), hi);
      let db = Math.min(MAX_DB, Math.max(MIN_DB, dbOfY(g.track, y)));
      if (Math.abs(db) < 0.6) db = 0;
      keys[g.index] = { t, db: Math.round(db * 10) / 10 };
      g.moved = true;
      activeKey = g.index;
      st = setTrack(g.track, { keys });
    }
  }

  function onPointerUp() {
    const g = gesture;
    gesture = null;
    if (!g) return;
    if (g.kind === 'select' && !g.moved) {
      sel = null;
      seek(g.from);
    } else if (g.kind === 'select' && sel && sel.b - sel.a < 0.02) sel = null;
    else if (g.kind === 'key') {
      if (g.moved) change({ ...st });
      else st = history[at];
    }
  }

  function onDoubleClick(e: MouseEvent) {
    if (!info) return;
    const { x, y } = local(e);
    const lane = laneAt(y);
    if (!editable(lane)) return;
    const k = keyAt(lane, x, y);
    if (k >= 0) return removeKey(lane, k);
    const t = clampT(tOf(x));
    const old = st.tracks[lane].keys;
    const keys = [...old, { t, db: Math.round(envelopeDb(old, t) * 10) / 10 }].sort((p, q) => p.t - q.t);
    change(setTrack(lane, { keys }));
    activeKey = keys.findIndex((p) => p.t === t);
  }

  function removeKey(i: number, n: number) {
    change(setTrack(i, { keys: st.tracks[i].keys.filter((_, m) => m !== n) }));
    activeKey = -1;
    hoverKey = -1;
  }

  function onWheel(e: WheelEvent) {
    if (!info) return;
    e.preventDefault();
    const { x } = local(e);
    if (e.shiftKey || Math.abs(e.deltaX) > Math.abs(e.deltaY)) {
      const d = e.shiftKey ? e.deltaY : e.deltaX;
      setView(viewStart + (d / laneW) * viewSpan, viewSpan);
    } else zoomAround(tOf(x), Math.pow(1.0015, e.deltaY));
  }

  // ── Playing ───────────────────────────────────────────────────────────
  let video = $state<HTMLVideoElement>();
  let audios: (HTMLAudioElement | undefined)[] = $state([]);
  let context: AudioContext | undefined;
  const gains = new Map<HTMLAudioElement, GainNode>();
  let playing = $state(false);
  let before = $state(false);
  let stopAt = Infinity;
  let raf = 0;

  function connect() {
    context ??= new AudioContext();
    for (const a of audios) {
      if (!a || gains.has(a)) continue;
      const g = context.createGain();
      context.createMediaElementSource(a).connect(g).connect(context.destination);
      gains.set(a, g);
    }
  }

  function trackGain(i: number, t: number) {
    const track = st.tracks[i];
    if (!track || track.muted) return 0;
    if (before) return 1;
    const out = toOutput(parts, t);
    if (out === null) return 0;
    const e = editsOf(i);
    return Math.min(dbToGain(e.gain + envelopeDb(e.keys, t)) * fadeGain(e, out, outLength), 16);
  }

  function syncSound(t: number, force = false) {
    audios.forEach((a, i) => {
      if (!a || !trackSrcs[i]) return;
      if (force || Math.abs(a.currentTime - t) > 0.12) a.currentTime = t;
      const g = gains.get(a);
      if (g && context) g.gain.setTargetAtTime(trackGain(i, t), context.currentTime, 0.01);
    });
  }

  function tick() {
    raf = 0;
    if (!video || !playing) return;
    let t = video.currentTime;
    if (t >= stopAt) {
      pause();
      seek(stopAt);
      return;
    }
    if (!before) {
      const next = nextKept(parts, t);
      if (next === null) {
        pause();
        return;
      }
      if (next > t + 0.02) {
        video.currentTime = next;
        t = next;
        syncSound(t, true);
      }
    }
    syncSound(t);
    cursor = t;
    if (t > viewStart + viewSpan || t < viewStart) setView(t - viewSpan * 0.1, viewSpan);
    raf = requestAnimationFrame(tick);
  }

  async function play() {
    if (!video || !info) return;
    connect();
    context?.resume();
    if (sel && cursor >= sel.a - 0.001 && cursor < sel.b - 0.05) stopAt = sel.b;
    else if (sel) {
      cursor = sel.a;
      stopAt = sel.b;
    } else stopAt = Infinity;
    let from = cursor;
    if (!before) from = nextKept(parts, from) ?? parts[0]?.[0] ?? 0;
    if (from >= duration - 0.02) from = parts[0]?.[0] ?? 0;
    video.currentTime = from;
    syncSound(from, true);
    try {
      await video.play();
      playing = true;
      await Promise.all(audios.map((a, i) => (a && trackSrcs[i] ? a.play().catch(() => {}) : null)));
      if (!raf) raf = requestAnimationFrame(tick);
    } catch (e) {
      console.warn('Not playing:', e);
    }
  }

  function pause() {
    video?.pause();
    audios.forEach((a) => a?.pause());
    playing = false;
    if (video) cursor = Math.min(video.currentTime, duration);
  }

  const togglePlay = () => (playing ? pause() : play());

  function seek(t: number) {
    cursor = t;
    if (video && !playing) video.currentTime = t;
    else if (video) {
      video.currentTime = t;
      syncSound(t, true);
    }
  }

  /** Moves by single pictures. */
  function stepFrames(n: number) {
    if (playing) pause();
    seek(clampT(cursor + n / (info?.fps || 30)));
  }

  onDestroy(() => {
    cancelAnimationFrame(raf);
    cancelAnimationFrame(frame);
    clearTimeout(frameTimer);
    stopWaiting?.();
    pause();
    context?.close();
  });

  // ── Editing ───────────────────────────────────────────────────────────
  function cutSelection() {
    if (!sel) return;
    const { a, b } = sel;
    if (a <= st.start + 0.001 && b >= st.end - 0.001) return say("That's everything: there'd be nothing left.", true);
    change({ ...st, cuts: [...st.cuts, [a, b]] });
    sel = null;
    seek(a);
  }

  function keepOnly() {
    if (!sel) return;
    const { a, b } = sel;
    change({ ...st, start: a, end: b, cuts: st.cuts.filter(([c0, c1]) => c1 > a && c0 < b) });
    setView(a - (b - a) * 0.05, (b - a) * 1.1);
    seek(a);
    sel = null;
  }

  /** Puts back cut or trimmed parts under the selection, or all of them without one. */
  function restoreCuts() {
    if (!sel) return change({ ...st, start: 0, end: duration, cuts: [] });
    const { a, b } = sel;
    const cuts = st.cuts.flatMap(([c0, c1]): [number, number][] => {
      if (c1 <= a || c0 >= b) return [[c0, c1]];
      return [...(c0 < a ? [[c0, a] as [number, number]] : []), ...(c1 > b ? [[b, c1] as [number, number]] : [])];
    });
    change({ ...st, cuts, start: Math.min(st.start, a), end: Math.max(st.end, b) });
  }

  const hasCuts = $derived(
    sel ? st.cuts.some(([c0, c1]) => c0 < sel!.b && c1 > sel!.a) || sel.a < st.start || sel.b > st.end : st.cuts.length > 0 || st.start > 0 || st.end < duration,
  );
  const activeAn = $derived(analyses[active] ?? null);
  const activeTrack = $derived(st.tracks[active]);
  const activeName = $derived(info?.tracks[active]?.name ?? '');
  const selTypical = $derived(activeAn && sel ? typicalDb(activeAn, activeTrack?.keys ?? [], sel.a, sel.b) : null);
  const peaks = $derived(analyses.map((an, i) => (an && !st.tracks[i]?.muted ? loudestPeak(an, editsOf(i)) : 0)));
  const clipping = $derived(peaks.some((p) => p > 1.006));

  function nudge(by: number) {
    if (!sel || !activeTrack) return;
    change(setTrack(active, { keys: shiftRange(activeTrack.keys, sel.a, sel.b, by, duration) }));
  }

  function matchSelection() {
    if (!sel || selTypical === null || !activeTrack) return;
    const by = Math.round((target - selTypical) * 10) / 10;
    if (Math.abs(by) < 0.1) return say('It is already at that level.');
    change(setTrack(active, { keys: shiftRange(activeTrack.keys, sel.a, sel.b, by, duration) }));
    say(`${activeName}: ${by > 0 ? 'turned up' : 'turned down'} by ${Math.abs(by).toFixed(1)} dB`);
  }

  function evenOut() {
    if (!activeAn || !activeTrack) return;
    const keys = level(activeAn, activeTrack.keys, sel?.a ?? st.start, sel?.b ?? st.end, { mode: 'even', target, maxBoost });
    change(setTrack(active, { keys }));
    say(`${activeName}: evened out ${sel ? 'the selection' : 'everything'} to about ${target} dB`);
  }

  function tame() {
    if (!activeAn || !activeTrack) return;
    const old = activeTrack.keys;
    const keys = level(activeAn, old, sel?.a ?? st.start, sel?.b ?? st.end, { mode: 'tame', target: ceiling, maxBoost: 0 });
    if (keys.length === old.length && keys.every((k, i) => k.t === old[i].t && k.db === old[i].db)) {
      return say(`${activeName}: nothing goes above ${ceiling} dB${sel ? ' in the selection' : ''}.`);
    }
    change(setTrack(active, { keys }));
    say(`${activeName}: turned down the parts above ${ceiling} dB`);
  }

  function normalize(i: number) {
    const p = peaks[i];
    if (!p) return;
    const by = -1 - gainToDb(p);
    change(setTrack(i, { gain: Math.round(((st.tracks[i].gain ?? 0) + by) * 10) / 10 }));
  }

  function resetLine() {
    if (!activeTrack) return;
    if (sel) {
      const { a, b } = sel;
      const keys = activeTrack.keys;
      if (!keys.some((k) => k.t >= a && k.t <= b)) return;
      const kept = keys.filter((k) => k.t < a || k.t > b);
      change(setTrack(active, { keys: [...kept, { t: a, db: envelopeDb(keys, a) }, { t: b, db: envelopeDb(keys, b) }].sort((p, q) => p.t - q.t) }));
    } else change(setTrack(active, { keys: [], gain: 0 }));
    activeKey = -1;
  }

  function setFade(which: 'fadeIn' | 'fadeOut', v: number) {
    if (Number.isFinite(v)) change({ ...st, [which]: Math.max(0, Math.min(v, outLength / 2)) });
  }

  // ── Saving ────────────────────────────────────────────────────────────
  // svelte-ignore state_referenced_locally
  let container = $state<'mp4' | 'mkv'>(name.toLowerCase().endsWith('.mkv') ? 'mkv' : 'mp4');
  let codec = $state<'h264' | 'hevc'>('h264');
  let quality = $state<'high' | 'medium' | 'small'>('high');
  let gpu = $state(true);
  let mix = $state(false);
  let lossless = $state(false);
  let quick = $state(false);
  /** Saving without converting the picture only works when nothing in the middle is cut. */
  const canQuick = $derived(parts.length === 1);
  let saveMenu = $state(false);
  let saving = $state(false);
  let saveProgress = $state(0);

  const folderOf = (p: string) => p.replace(/[\\/][^\\/]*$/, '');
  const stemOf = (n: string) => n.replace(/\.[^.]+$/, '');

  async function exists(p: string) {
    try {
      await invoke('get_file_info', { path: p });
      return true;
    } catch {
      return false;
    }
  }

  async function copyPath() {
    const folder = folderOf(path);
    const sep = path.includes('\\') ? '\\' : '/';
    for (let n = 1; n < 1000; n++) {
      const candidate = `${folder}${sep}${stemOf(name)} (edited${n > 1 ? ` ${n}` : ''}).${container}`;
      if (!(await exists(candidate))) return candidate;
    }
    return `${folder}${sep}${stemOf(name)} (edited ${Date.now()}).${container}`;
  }

  async function write(to: string) {
    if (!info || saving) return;
    if (to.toLowerCase() === path.toLowerCase()) return say("Save it under another name: the video is read while it's saved.", true);
    const kept = st.tracks.map((t, i) => ({ t, i })).filter(({ t, i }) => !t.muted && !trackErrors[i]);
    if (!kept.length && info.tracks.length) {
      const yes = await confirmAction('Every sound track is muted, so the video will be saved without sound.', { confirm: 'Save without sound' });
      if (!yes) return;
    }
    if (playing) pause();
    saving = true;
    saveProgress = 0;
    const progress = new Channel<number>();
    progress.onmessage = (p) => (saveProgress = p);
    try {
      const done = await invoke<{ encoder: string }>('video_export', {
        path,
        out: to,
        edits: {
          start: st.start,
          end: st.end,
          cuts: st.cuts,
          tracks: kept.map(({ i }) => ({ index: i, name: info!.tracks[i].name, edits: editsOf(i) })),
        },
        options: { container, codec, quality, gpu, mix, copyVideo: quick && canQuick, losslessAudio: container === 'mkv' && lossless },
        progress,
      });
      savedAt = at;
      const how = done.encoder === 'copied' ? 'without converting the picture' : `with the ${done.encoder}`;
      say(`Saved as ${to.split(/[\\/]/).pop()}, ${how}`);
      onsaved(to);
    } catch (e) {
      if (String(e) === 'cancelled') say('Saving was stopped');
      else say(`Couldn't save: ${e}`, true);
    } finally {
      saving = false;
    }
  }

  async function saveCopy() {
    saveMenu = false;
    await write(await copyPath());
  }

  async function saveAs() {
    saveMenu = false;
    const picked = await saveDialog({
      defaultPath: await copyPath(),
      filters: [
        { name: 'MP4', extensions: ['mp4'] },
        { name: 'MKV', extensions: ['mkv'] },
      ],
    });
    if (!picked) return;
    const ext = picked.split('.').pop()?.toLowerCase();
    if (ext === 'mp4' || ext === 'mkv') container = ext;
    await write(ext === 'mp4' || ext === 'mkv' ? picked : `${picked}.${container}`);
  }

  async function close() {
    if (saving) return say('Wait for saving to finish, or stop it first.');
    if (dirty && !(await confirmAction('Close the editor without saving your changes?', { confirm: 'Close without saving', danger: true }))) return;
    onclose();
  }

  // ── Messages ──────────────────────────────────────────────────────────
  let notice = $state<{ text: string; bad: boolean } | null>(null);
  let noticeTimer: ReturnType<typeof setTimeout> | undefined;
  function say(text: string, bad = false) {
    notice = { text, bad };
    clearTimeout(noticeTimer);
    noticeTimer = setTimeout(() => (notice = null), bad ? 9000 : 4500);
  }

  // ── Keys ──────────────────────────────────────────────────────────────
  function onKeyDown(e: KeyboardEvent) {
    if (keyIsTaken(e) || !info) return;
    const ctrl = e.ctrlKey || e.metaKey;
    const key = e.key.toLowerCase();
    const el = e.target as HTMLElement;
    if (el.matches?.('input, select')) {
      if (key === 'escape') el.blur();
      return;
    }
    if (ctrl && key === 'z') {
      e.preventDefault();
      if (e.shiftKey) redo();
      else undo();
    } else if (ctrl && key === 'y') {
      e.preventDefault();
      redo();
    } else if (ctrl && key === 's') {
      e.preventDefault();
      if (e.shiftKey) saveAs();
      else saveCopy();
    } else if (ctrl && key === 'a') {
      e.preventDefault();
      sel = { a: st.start, b: st.end };
    } else if (ctrl && key === '0') {
      e.preventDefault();
      fit();
    } else if (ctrl || e.altKey) {
      return;
    } else if (key === ' ') {
      e.preventDefault();
      togglePlay();
    } else if (key === 'delete' || key === 'backspace') {
      e.preventDefault();
      if (activeKey >= 0) removeKey(active, activeKey);
      else cutSelection();
    } else if (key === 'arrowleft' || key === 'arrowright') {
      e.preventDefault();
      const dir = key === 'arrowleft' ? -1 : 1;
      if (e.shiftKey) seek(clampT(cursor + dir));
      else stepFrames(dir);
    } else if ((key === 'arrowup' || key === 'arrowdown') && sel) {
      e.preventDefault();
      nudge((key === 'arrowup' ? 1 : -1) * (e.shiftKey ? 3 : 1));
    } else if (key === 'i') {
      sel = { a: cursor, b: Math.max(cursor + 0.05, sel && sel.b > cursor ? sel.b : st.end) };
    } else if (key === 'o') {
      sel = { a: Math.min(sel && sel.a < cursor ? sel.a : st.start, cursor - 0.05), b: cursor };
    } else if (key === 'm') {
      if (st.tracks[active]) change(setTrack(active, { muted: !st.tracks[active].muted }));
    } else if (key === '=' || key === '+') zoomAround(cursor, 1 / 1.5);
    else if (key === '-') zoomAround(cursor, 1.5);
    else if (key === 'home') seek(st.start);
    else if (key === 'end') seek(st.end);
    else if (key === 'b') before = !before;
    else if (key === 'escape') {
      e.preventDefault();
      if (saveMenu) saveMenu = false;
      else if (activeKey >= 0) activeKey = -1;
      else if (sel) sel = null;
      else close();
    }
  }

  const fmt = (t: number) => stamp(t, true);
  const QUALITY = { high: 'High', medium: 'Medium', small: 'Small file' };
</script>

<svelte:window onkeydown={onKeyDown} onpointerdown={(e) => {
  if (!(e.target as HTMLElement).closest?.('.save-group')) saveMenu = false;
}} />

{#each info?.tracks ?? [] as _, i (i)}
  {#if trackSrcs[i]}
    <audio bind:this={audios[i]} src={trackSrcs[i]} crossorigin="anonymous" preload="auto"></audio>
  {/if}
{/each}

<div class="editor">
  <div class="bar">
    <button class="play" onclick={togglePlay} disabled={!info} title={sel ? 'Play the selection (Space)' : 'Play (Space)'} aria-label={playing ? 'Pause' : 'Play'}>
      {#if playing}
        <svg width="18" height="18" viewBox="0 0 24 24" fill="currentColor"><rect x="6" y="5" width="4" height="14" rx="1" /><rect x="14" y="5" width="4" height="14" rx="1" /></svg>
      {:else}
        <svg width="18" height="18" viewBox="0 0 24 24" fill="currentColor"><polygon points="7 4 20 12 7 20" /></svg>
      {/if}
    </button>
    <span class="time">{fmt(cursor)}</span>
    <button class="text-btn" class:on={before} onclick={() => (before = !before)} disabled={!info} title="Play and show it as it was, to compare (B)">Original</button>
    <div class="sep"></div>
    <button class="icon" title="Undo (Ctrl+Z)" aria-label="Undo" disabled={at === 0} onclick={undo}>
      <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><polyline points="9 14 4 9 9 4"/><path d="M4 9h11a5 5 0 0 1 0 10h-3"/></svg>
    </button>
    <button class="icon" title="Redo (Ctrl+Y)" aria-label="Redo" disabled={at >= steps - 1} onclick={redo}>
      <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><polyline points="15 14 20 9 15 4"/><path d="M20 9H9a5 5 0 0 0 0 10h3"/></svg>
    </button>
    <div class="sep"></div>
    <label class="field" title="Seconds to fade the sound in at the start">Fade in
      <input type="number" min="0" step="0.5" value={st.fadeIn} onchange={(e) => setFade('fadeIn', +e.currentTarget.value)} disabled={!info} /> s
    </label>
    <label class="field" title="Seconds to fade the sound out at the end">Fade out
      <input type="number" min="0" step="0.5" value={st.fadeOut} onchange={(e) => setFade('fadeOut', +e.currentTarget.value)} disabled={!info} /> s
    </label>
    <span class="grow"></span>
    <button class="text-btn" onclick={close}>{dirty ? 'Cancel' : 'Done'}</button>
    <div class="save-group">
      <button class="text-btn primary" disabled={saving || !info} onclick={saveCopy} title="Save as a new video next to it (Ctrl+S)">
        {saving ? `Saving… ${Math.round(saveProgress * 100)}%` : 'Save a copy'}
      </button>
      {#if saving}
        <button class="text-btn primary more" onclick={() => invoke('video_export_cancel')} title="Stop saving" aria-label="Stop saving">✕</button>
      {:else}
        <button class="text-btn primary more" disabled={!info} aria-label="How to save" onclick={() => (saveMenu = !saveMenu)}>▾</button>
      {/if}
      {#if saveMenu}
        <div class="pop">
          <label>Format
            <select bind:value={container}>
              <option value="mp4">MP4</option>
              <option value="mkv">MKV</option>
            </select>
          </label>
          <label>Picture
            <select bind:value={codec} disabled={quick && canQuick}>
              <option value="h264">H.264 (plays anywhere)</option>
              <option value="hevc">H.265 / HEVC (smaller)</option>
            </select>
          </label>
          <label>Quality
            <select bind:value={quality} disabled={quick && canQuick}>
              {#each Object.entries(QUALITY) as [value, label] (value)}<option {value}>{label}</option>{/each}
            </select>
          </label>
          <label class="check" title="Much faster. If the graphics card can't do this video, the processor is used instead.">
            <input type="checkbox" bind:checked={gpu} disabled={quick && canQuick} /> Use the graphics card
          </label>
          {#if (info?.tracks.length ?? 0) > 1}
            <div class="choice">
              <span>Sound tracks</span>
              <label class="check"><input type="radio" name="mix" value={false} bind:group={mix} /> Keep them separate</label>
              <label class="check"><input type="radio" name="mix" value={true} bind:group={mix} /> Mix them into one</label>
              <span class="hint">{mix ? 'Best for sharing: every player plays it.' : 'Best for editing further, as in Premiere.'}</span>
            </div>
          {/if}
          {#if container === 'mkv'}
            <label class="check"><input type="checkbox" bind:checked={lossless} /> Lossless sound (FLAC)</label>
          {/if}
          <label class="check" title={canQuick ? '' : 'Only when nothing in the middle is cut'}>
            <input type="checkbox" bind:checked={quick} disabled={!canQuick} /> Quick save: don't convert the picture
          </label>
          {#if quick && canQuick}
            <span class="hint">Takes seconds and keeps the picture exactly as it is. It starts on the nearest full picture at or before your start, which can be a few seconds earlier.</span>
          {/if}
          <div class="row">
            <button class="text-btn" onclick={saveAs}>Save as…</button>
            <button class="text-btn primary" onclick={saveCopy}>Save a copy</button>
          </div>
        </div>
      {/if}
    </div>
  </div>

  <div class="preview">
    <!-- svelte-ignore a11y_media_has_caption -->
    <video bind:this={video} {src} muted preload="auto" onclick={togglePlay} onloadeddata={() => video && (video.currentTime = cursor)}></video>
    {#if !info}
      <div class="center">
        {#if needsFfmpeg(loadError)}
          <p>Editing video needs FFmpeg.</p>
          <div class="setup"><FfmpegSetup /></div>
        {:else if loadError}
          <p class="bad">Couldn't read the video: {loadError}</p>
          <button class="text-btn" onclick={load}>Try again</button>
        {:else}
          <p>Reading the video…</p>
        {/if}
      </div>
    {/if}
    {#if notice}<div class="notice" class:bad={notice.bad}>{notice.text}</div>{/if}
  </div>

  <div class="options">
    {#if sel}
      <span class="label">Selection</span>
      <span class="muted">{fmt(sel.a)} – {fmt(sel.b)} ({(sel.b - sel.a).toFixed(2)} s)</span>
      <button class="text-btn" onclick={cutSelection} title="Take it out of the video and every sound track (Delete)">Cut</button>
      <button class="text-btn" onclick={keepOnly} title="Keep only the selection">Trim to it</button>
      {#if hasCuts}<button class="text-btn" onclick={restoreCuts}>Put back cut parts</button>{/if}
      <div class="group levels">
        <span class="muted">{activeName}{selTypical !== null ? ` (about ${selTypical.toFixed(0)} dB)` : ''}:</span>
        <button class="text-btn" onclick={() => nudge(-1)} title="Turn this part of the track down 1 dB (Down; Shift for 3 dB)">− 1 dB</button>
        <button class="text-btn" onclick={() => nudge(1)} title="Turn this part of the track up 1 dB (Up; Shift for 3 dB)">+ 1 dB</button>
        <button class="text-btn" onclick={matchSelection} disabled={selTypical === null} title="Turn this part up or down as a whole to the level on the right">Match level</button>
      </div>
    {:else}
      <span class="muted">Drag over the timeline to select · I and O set the start and end · Left and Right move a picture at a time</span>
      {#if hasCuts}<button class="text-btn" onclick={restoreCuts}>Put back everything cut</button>{/if}
    {/if}
    <span class="grow"></span>
    {#if activeAn}
      <div class="group levels">
        <label class="field" title="The loudness that evening out and Match level aim for. It starts at the track's usual level.">Level
          <input type="number" step="1" bind:value={target} /> dB
        </label>
        <label class="field" title="The most evening out turns quiet parts up">Up to
          <input type="number" min="0" max="24" step="1" bind:value={maxBoost} /> dB
        </label>
        <button class="text-btn" onclick={evenOut} title="Turn quiet parts of {activeName} up and loud parts down towards the level, leaving pauses alone">Even out{sel ? '' : ' all'}</button>
      </div>
      <div class="group levels">
        <label class="field" title="Parts louder than this are turned down to it">Loud above
          <input type="number" step="1" bind:value={ceiling} /> dB
        </label>
        <button class="text-btn" onclick={tame} title="Turn down only the parts of {activeName} that get too loud">Tame loud parts</button>
      </div>
      <button class="text-btn" onclick={resetLine} disabled={!activeTrack || (!activeTrack.keys.length && !activeTrack.gain)}>Reset volume{sel ? ' here' : ''}</button>
    {/if}
  </div>

  <div class="timeline" style:height="{timelineH}px">
    <div class="heads">
      <div class="head ruler-head" style:height="{RULER}px"></div>
      <div class="head" style:height="{VIDEO_LANE}px">
        <span class="lane-name">Video</span>
        {#if info}<span class="muted small">{info.width}×{info.height} · {Math.round(info.fps)} fps</span>{/if}
      </div>
      {#each info?.tracks ?? [] as track, i (i)}
        {@const t = st.tracks[i]}
        <!-- svelte-ignore a11y_click_events_have_key_events -->
        <!-- svelte-ignore a11y_no_static_element_interactions -->
        <div class="head sound" class:active={i === active} class:off={t?.muted} style:height="{SOUND_LANE}px" onclick={() => { active = i; activeKey = -1; }}>
          <div class="row-top">
            <span class="lane-name" title={track.name}>{track.name}</span>
            <button class="mute" class:on={t?.muted} onclick={(e) => { e.stopPropagation(); change(setTrack(i, { muted: !t.muted })); }} title={t?.muted ? 'Hear it again, and save it (M)' : "Mute it: it's left out when saving (M)"}>
              {t?.muted ? 'Muted' : 'M'}
            </button>
          </div>
          <label class="vol" title="Turns this whole track up or down">
            <input type="number" step="0.5" value={t?.gain ?? 0} onclick={(e) => e.stopPropagation()} onchange={(e) => { const v = +e.currentTarget.value; if (Number.isFinite(v)) change(setTrack(i, { gain: Math.max(-48, Math.min(24, v)) })); }} /> dB
            <button class="link" onclick={(e) => { e.stopPropagation(); normalize(i); }} disabled={!peaks[i]} title="Turn it up or down so its loudest point is just under the most it can hold">Normalize</button>
          </label>
          {#if trackErrors[i]}
            <span class="bad small" title={trackErrors[i]}>Couldn't read it</span>
          {:else if !analyses[i]}
            <span class="muted small">Reading the sound… {Math.round((trackProgress[i] ?? 0) * 100)}%</span>
          {:else if peaks[i] > 1.006}
            <span class="bad small">Will distort</span>
          {:else}
            <span class="muted small">{track.channels === 1 ? 'mono' : track.channels === 2 ? 'stereo' : `${track.channels} channels`}</span>
          {/if}
        </div>
      {/each}
    </div>
    <div class="lanes" bind:clientWidth={laneW}>
      <canvas
        bind:this={canvas}
        style:width="{laneW}px"
        style:height="{timelineH}px"
        style:cursor={hoverKey >= 0 ? 'grab' : hoverLine ? 'ns-resize' : 'default'}
        onpointerdown={onPointerDown}
        onpointermove={onPointerMove}
        onpointerup={onPointerUp}
        onpointercancel={onPointerUp}
        onpointerleave={() => { if (!gesture) { hoverKey = -1; hoverLine = false; } }}
        ondblclick={onDoubleClick}
        onwheel={onWheel}
        oncontextmenu={(e) => e.preventDefault()}
      ></canvas>
    </div>
  </div>

  <div class="status">
    {#if info}
      <span title="How long it is now, and how long the saved video will be">{stamp(duration)}{Math.abs(outLength - duration) > 0.01 ? ` → ${stamp(outLength)}` : ''}</span>
      {#if clipping}<span class="bad">A sound track will distort: turn it down or Normalize it</span>{/if}
      <button class="link" onclick={fit} title="Show all of it (Ctrl+0)">Show all</button>
      <span class="grow"></span>
      <span class="muted">Space plays · scroll zooms, Shift+scroll moves · drag a yellow line to change a track's volume · B compares</span>
    {/if}
    {#if dirty}<span class="dot" title="Not saved yet"></span>{/if}
  </div>
</div>

<style>
  .editor {
    display: flex;
    flex-direction: column;
    height: 100%;
    background: var(--bg-main, #111);
    color: var(--text-main, #eee);
    font-size: 13px;
    user-select: none;
  }
  button {
    font: inherit;
    color: inherit;
  }
  .bar,
  .options {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 6px 10px;
    background: var(--bg-panel, #1b1b1f);
    border-bottom: 1px solid var(--border, #333);
    flex-wrap: wrap;
  }
  .options {
    min-height: 40px;
    border-top: 1px solid var(--border, #333);
  }
  .group {
    display: flex;
    align-items: center;
    gap: 4px;
  }
  .group.levels {
    padding-left: 8px;
    border-left: 1px solid var(--border, #333);
  }
  .sep {
    width: 1px;
    height: 22px;
    background: var(--border, #333);
    margin: 0 2px;
  }
  .grow {
    flex: 1;
  }
  .label {
    font-weight: 600;
  }
  .play {
    display: flex;
    align-items: center;
    justify-content: center;
    width: 34px;
    height: 34px;
    border-radius: 50%;
    border: none;
    background: var(--border-focus, #3b82f6);
    color: var(--accent-text, #fff);
    cursor: pointer;
  }
  .play:disabled {
    opacity: 0.4;
  }
  .time {
    min-width: 70px;
    font-variant-numeric: tabular-nums;
  }
  .icon {
    display: flex;
    padding: 6px;
    border: 1px solid transparent;
    border-radius: 6px;
    background: none;
    cursor: pointer;
    color: var(--text-muted, #aaa);
  }
  .icon:hover:not(:disabled) {
    background: var(--hover-bg, #2a2a30);
    color: var(--text-main, #eee);
  }
  .icon:disabled {
    opacity: 0.35;
    cursor: default;
  }
  .text-btn {
    padding: 5px 10px;
    border: 1px solid var(--border, #333);
    border-radius: 6px;
    background: var(--bg-input, #222);
    cursor: pointer;
    white-space: nowrap;
  }
  .text-btn:hover:not(:disabled) {
    border-color: var(--border-focus, #3b82f6);
  }
  .text-btn:disabled {
    opacity: 0.45;
    cursor: default;
  }
  .text-btn.on {
    border-color: #facc15;
    color: #facc15;
  }
  .text-btn.primary {
    background: var(--border-focus, #3b82f6);
    border-color: var(--border-focus, #3b82f6);
    color: var(--accent-text, #fff);
  }
  .field {
    display: flex;
    align-items: center;
    gap: 5px;
    color: var(--text-muted, #aaa);
    white-space: nowrap;
  }
  .field input,
  .vol input {
    width: 56px;
    padding: 3px 6px;
    background: var(--bg-input, #222);
    color: var(--text-main, #eee);
    border: 1px solid var(--border, #333);
    border-radius: 4px;
    font: inherit;
  }
  .save-group {
    position: relative;
    display: flex;
  }
  .save-group .text-btn:first-child {
    border-radius: 6px 0 0 6px;
  }
  .save-group .more {
    border-radius: 0 6px 6px 0;
    border-left: 1px solid rgba(0, 0, 0, 0.25);
    padding: 5px 8px;
  }
  .pop {
    position: absolute;
    top: calc(100% + 6px);
    right: 0;
    z-index: 50;
    display: flex;
    flex-direction: column;
    gap: 9px;
    width: 300px;
    padding: 12px;
    background: var(--bg-panel, #1b1b1f);
    border: 1px solid var(--border, #333);
    border-radius: 8px;
    box-shadow: 0 10px 30px rgba(0, 0, 0, 0.45);
  }
  .pop > label {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
  }
  .pop label.check {
    justify-content: flex-start;
    gap: 8px;
  }
  .pop select {
    width: 170px;
    padding: 4px 6px;
    background: var(--bg-input, #222);
    color: inherit;
    border: 1px solid var(--border, #333);
    border-radius: 4px;
    font: inherit;
  }
  .choice {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .choice .check {
    display: flex;
    align-items: center;
    gap: 8px;
    padding-left: 6px;
  }
  .hint {
    font-size: 12px;
    color: var(--text-muted, #999);
    line-height: 1.35;
  }
  .pop .row {
    display: flex;
    justify-content: flex-end;
    gap: 6px;
  }
  .muted {
    color: var(--text-muted, #999);
  }
  .small {
    font-size: 11px;
  }
  .bad {
    color: #f87171;
  }
  .preview {
    position: relative;
    flex: 1;
    min-height: 140px;
    display: flex;
    align-items: center;
    justify-content: center;
    background: #000;
    overflow: hidden;
  }
  .preview video {
    max-width: 100%;
    max-height: 100%;
    width: 100%;
    height: 100%;
    object-fit: contain;
  }
  .center {
    position: absolute;
    inset: 0;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 10px;
    color: var(--text-muted, #aaa);
    background: rgba(0, 0, 0, 0.6);
  }
  .setup {
    width: min(460px, 90%);
  }
  .notice {
    position: absolute;
    top: 12px;
    left: 50%;
    transform: translateX(-50%);
    padding: 7px 14px;
    border-radius: 6px;
    background: var(--bg-panel, #1b1b1f);
    border: 1px solid var(--border, #333);
    box-shadow: 0 4px 14px rgba(0, 0, 0, 0.4);
    pointer-events: none;
    max-width: 80%;
  }
  .notice.bad {
    border-color: #ef4444;
    color: #f87171;
  }
  .timeline {
    display: flex;
    flex-shrink: 0;
    max-height: 60%;
    overflow-y: auto;
    background: #0d0f14;
  }
  .heads {
    flex: 0 0 168px;
    border-right: 1px solid var(--border, #333);
    background: var(--bg-panel, #1b1b1f);
  }
  .head {
    display: flex;
    flex-direction: column;
    justify-content: center;
    gap: 3px;
    padding: 0 10px;
    border-top: 1px solid rgba(255, 255, 255, 0.06);
    box-sizing: border-box;
    overflow: hidden;
  }
  .ruler-head {
    border-top: none;
  }
  .head.sound {
    cursor: pointer;
  }
  .head.sound.active {
    background: color-mix(in srgb, var(--border-focus, #3b82f6) 14%, var(--bg-panel, #1b1b1f));
    box-shadow: inset 3px 0 0 var(--border-focus, #3b82f6);
  }
  .head.off .lane-name {
    opacity: 0.5;
    text-decoration: line-through;
  }
  .row-top {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .lane-name {
    flex: 1;
    font-weight: 600;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .mute {
    padding: 1px 7px;
    border: 1px solid var(--border, #333);
    border-radius: 4px;
    background: var(--bg-input, #222);
    font-size: 11px;
    cursor: pointer;
  }
  .mute.on {
    border-color: #f59e0b;
    color: #f59e0b;
  }
  .vol {
    display: flex;
    align-items: center;
    gap: 5px;
    color: var(--text-muted, #aaa);
    font-size: 12px;
  }
  .vol input {
    width: 50px;
    padding: 2px 5px;
  }
  .lanes {
    flex: 1;
    min-width: 0;
  }
  .lanes canvas {
    display: block;
    touch-action: none;
  }
  .status {
    display: flex;
    align-items: center;
    gap: 14px;
    padding: 4px 12px;
    font-size: 12px;
    color: var(--text-muted, #999);
    background: var(--bg-panel, #1b1b1f);
    border-top: 1px solid var(--border, #333);
    white-space: nowrap;
    overflow: hidden;
  }
  .link {
    border: none;
    background: none;
    padding: 0;
    color: var(--text-muted, #999);
    cursor: pointer;
    text-decoration: underline;
    text-underline-offset: 2px;
  }
  .link:hover:not(:disabled) {
    color: var(--text-main, #eee);
  }
  .link:disabled {
    opacity: 0.4;
    cursor: default;
  }
  .dot {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: #fbbf24;
  }
</style>
