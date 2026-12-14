<script lang="ts">
  // The sound editor: a sound wave to select parts of, a volume line with points to drag,
  // and ways to even out the loudness or tame loud parts. Nothing is changed until it's saved:
  // playing it back applies the edits on the way, and saving has FFmpeg (audio_edit.rs) write
  // a new file.

  import { onDestroy, onMount } from 'svelte';
  import { Channel, invoke } from '@tauri-apps/api/core';
  import { save as saveDialog } from '@tauri-apps/plugin-dialog';
  import { needsFfmpeg, whenFfmpegArrives } from '$lib/stores/ffmpegStore';
  import { confirmAction } from '$lib/utils/confirmDialog';
  import { keyIsTaken } from '$lib/utils/viewerKeys';
  import FfmpegSetup from '../layout/FfmpegSetup.svelte';
  import {
    MAX_DB,
    MIN_DB,
    dbToGain,
    emptyEdits,
    envelopeDb,
    fadeGain,
    gainToDb,
    keptParts,
    lengthOf,
    level,
    loudestPeak,
    nextKept,
    shiftRange,
    tidy,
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
    convert,
    onclose,
    onsaved,
  }: {
    path: string;
    name: string;
    src: string;
    /** A copy the player can play, for kinds it can't. */
    convert: () => Promise<string>;
    onclose: () => void;
    /** After saving: where it went, and whether that was over the original. */
    onsaved: (path: string, over: boolean) => void;
  } = $props();

  // ── Loading ───────────────────────────────────────────────────────────
  let an = $state.raw<Analysis | null>(null);
  let loadError = $state('');
  let loadProgress = $state(0);

  async function load() {
    loadError = '';
    loadProgress = 0;
    an = null;
    const progress = new Channel<number>();
    progress.onmessage = (p) => (loadProgress = p);
    try {
      const r = await invoke<{
        duration: number;
        sampleRate: number;
        channels: number;
        bucketsPerSecond: number;
        peaks: string;
        rms: string;
        topLevel: number;
      }>('audio_analyze', { path, progress });
      const loaded: Analysis = {
        duration: r.duration,
        sampleRate: r.sampleRate,
        channels: r.channels,
        bucketsPerSecond: r.bucketsPerSecond,
        peaks: unpack(r.peaks, r.topLevel),
        rms: unpack(r.rms, r.topLevel),
      };
      an = loaded;
      history = [emptyEdits(loaded.duration)];
      at = 0;
      steps = 1;
      savedAt = 0;
      edits = history[0];
      viewStart = 0;
      viewSpan = loaded.duration;
      cursor = 0;
      sel = null;
      autoTarget();
    } catch (e) {
      loadError = String(e);
    }
  }

  let stopWaiting: (() => void) | undefined;
  onMount(() => {
    load();
    stopWaiting = whenFfmpegArrives(() => {
      if (needsFfmpeg(loadError)) load();
    });
  });

  // ── Edits and undo ────────────────────────────────────────────────────
  let edits = $state.raw<Edits>(emptyEdits(0));
  let history: Edits[] = [];
  let at = $state(0);
  let steps = $state(1);
  let savedAt = $state(0);
  const dirty = $derived(at !== savedAt);

  function change(next: Edits) {
    history = history.slice(0, at + 1);
    history.push(next);
    if (history.length > 100) history.shift();
    at = history.length - 1;
    steps = history.length;
    edits = next;
  }

  function undo() {
    if (at === 0) return;
    at--;
    edits = history[at];
    activeKey = -1;
  }

  function redo() {
    if (at >= history.length - 1) return;
    at++;
    edits = history[at];
    activeKey = -1;
  }

  const duration = $derived(an?.duration ?? 0);
  const parts = $derived(keptParts(edits, duration));
  const outLength = $derived(lengthOf(parts));
  const peak = $derived(an ? loudestPeak(an, edits) : 0);
  const peakDb = $derived(gainToDb(peak));
  const clipping = $derived(peakDb > 0.05);

  // ── Selection and view ────────────────────────────────────────────────
  let sel = $state<{ a: number; b: number } | null>(null);
  let cursor = $state(0);
  let viewStart = $state(0);
  let viewSpan = $state(1);
  let activeKey = $state(-1);

  const selTypical = $derived(an && sel ? typicalDb(an, edits.keys, sel.a, sel.b) : null);

  /** What evening out aims for, and the level above which taming turns things down. */
  let target = $state(-20);
  let ceiling = $state(-14);

  function autoTarget() {
    if (!an) return;
    const typical = typicalDb(an, edits.keys, edits.start, edits.end);
    target = typical === null ? -20 : Math.round(typical);
    ceiling = target + 5;
  }

  function fit() {
    viewStart = 0;
    viewSpan = Math.max(duration, 0.01);
  }

  const MIN_SPAN = 0.05;
  function setView(start: number, span: number) {
    span = Math.min(Math.max(span, MIN_SPAN), Math.max(duration, MIN_SPAN));
    viewSpan = span;
    viewStart = Math.min(Math.max(0, start), Math.max(0, duration - span));
  }

  function zoomAround(t: number, factor: number) {
    const span = Math.min(Math.max(viewSpan * factor, MIN_SPAN), duration || 1);
    const frac = (t - viewStart) / viewSpan;
    setView(t - frac * span, span);
  }

  // ── Drawing ───────────────────────────────────────────────────────────
  let canvas = $state<HTMLCanvasElement>();
  let overview = $state<HTMLCanvasElement>();
  let stageW = $state(0);
  let stageH = $state(0);
  let overW = $state(0);
  const RULER = 22;
  const OVER_H = 44;

  const xOf = (t: number) => ((t - viewStart) / viewSpan) * stageW;
  const tOf = (x: number) => viewStart + (x / stageW) * viewSpan;
  const waveTop = RULER;
  const waveH = () => stageH - RULER;
  const yOfDb = (db: number) => waveTop + 6 + ((MAX_DB - db) / (MAX_DB - MIN_DB)) * (waveH() - 12);
  const dbOfY = (y: number) => MAX_DB - ((y - waveTop - 6) / (waveH() - 12)) * (MAX_DB - MIN_DB);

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
      drawOverview();
    };
    frame = requestAnimationFrame(now);
    frameTimer = setTimeout(now, 80);
  }

  $effect(() => {
    // Everything drawn, read so that changing any of it draws again.
    void [an, edits, sel, cursor, viewStart, viewSpan, stageW, stageH, overW, activeKey, before, hoverKey, hoverLine];
    redraw();
  });

  /** The levels of the buckets under one column of pixels. */
  function column(from: number, to: number, a: Analysis) {
    const bps = a.bucketsPerSecond;
    const i0 = Math.max(0, Math.floor(from * bps));
    const i1 = Math.min(a.peaks.length, Math.max(i0 + 1, Math.ceil(to * bps)));
    let p = 0;
    let r = 0;
    for (let i = i0; i < i1; i++) {
      if (a.peaks[i] > p) p = a.peaks[i];
      if (a.rms[i] > r) r = a.rms[i];
    }
    return [p, r];
  }

  function niceStep(span: number, px: number) {
    const rough = (span / px) * 90;
    const steps = [0.01, 0.02, 0.05, 0.1, 0.2, 0.5, 1, 2, 5, 10, 15, 30, 60, 120, 300, 600, 900, 1800, 3600];
    return steps.find((s) => s >= rough) ?? 3600;
  }

  function stamp(t: number, step: number) {
    const m = Math.floor(t / 60);
    const s = t - m * 60;
    const digits = step < 0.1 ? 2 : step < 1 ? 1 : 0;
    const sec = s.toFixed(digits).padStart(digits ? 3 + digits : 2, '0');
    if (m >= 60) return `${Math.floor(m / 60)}:${String(m % 60).padStart(2, '0')}:${sec}`;
    return `${m}:${sec}`;
  }

  function draw() {
    const c = canvas;
    if (!c || !stageW || !stageH) return;
    const dpr = window.devicePixelRatio || 1;
    if (c.width !== Math.round(stageW * dpr) || c.height !== Math.round(stageH * dpr)) {
      c.width = Math.round(stageW * dpr);
      c.height = Math.round(stageH * dpr);
    }
    const ctx = c.getContext('2d')!;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, stageW, stageH);
    const a = an;
    if (!a) return;

    const h = waveH();
    const mid = waveTop + h / 2;
    const half = h / 2 - 4;

    // Cut and trimmed parts, darkened.
    ctx.fillStyle = 'rgba(0,0,0,0.45)';
    const gaps: [number, number][] = [];
    let from = 0;
    for (const [p0, p1] of parts) {
      if (p0 > from) gaps.push([from, p0]);
      from = p1;
    }
    if (from < duration) gaps.push([from, duration]);

    // Selection behind the wave.
    if (sel) {
      ctx.fillStyle = 'rgba(59,130,246,0.18)';
      ctx.fillRect(xOf(sel.a), waveTop, xOf(sel.b) - xOf(sel.a), h);
    }

    // The wave: the original faintly, and as it will sound brightly; red where it would distort.
    const len = outLength;
    for (let x = 0; x < stageW; x++) {
      const t0 = tOf(x);
      const t1 = tOf(x + 1);
      const [p, r] = column(t0, t1, a);
      const tm = (t0 + t1) / 2;
      const out = toOutput(parts, tm);
      const g = before ? (out === null ? 0 : 1) : out === null ? 0 : dbToGain(edits.gain + envelopeDb(edits.keys, tm)) * fadeGain(edits, out, len);
      const op = Math.min(p, 1) * half;
      ctx.fillStyle = 'rgba(148,163,184,0.22)';
      ctx.fillRect(x, mid - op, 1, op * 2 || 1);
      if (g > 0) {
        const pp = p * g;
        const ph = Math.min(pp, 1) * half;
        ctx.fillStyle = 'rgba(96,165,250,0.75)';
        ctx.fillRect(x, mid - ph, 1, ph * 2 || 1);
        const rh = Math.min(r * g, 1) * half;
        ctx.fillStyle = 'rgba(191,219,254,0.85)';
        ctx.fillRect(x, mid - rh, 1, rh * 2 || 1);
        if (pp > 1.0001) {
          ctx.fillStyle = '#ef4444';
          ctx.fillRect(x, waveTop + 2, 1, 4);
          ctx.fillRect(x, waveTop + h - 6, 1, 4);
          ctx.fillRect(x, mid - ph, 1, 3);
          ctx.fillRect(x, mid + ph - 3, 1, 3);
        }
      }
    }

    for (const [g0, g1] of gaps) {
      const x0 = Math.max(0, xOf(g0));
      const x1 = Math.min(stageW, xOf(g1));
      if (x1 <= x0) continue;
      ctx.fillStyle = 'rgba(0,0,0,0.55)';
      ctx.fillRect(x0, waveTop, x1 - x0, h);
      ctx.save();
      ctx.beginPath();
      ctx.rect(x0, waveTop, x1 - x0, h);
      ctx.clip();
      ctx.strokeStyle = 'rgba(239,68,68,0.25)';
      ctx.lineWidth = 1;
      for (let x = x0 - h; x < x1; x += 10) {
        ctx.moveTo(x, waveTop + h);
        ctx.lineTo(x + h, waveTop);
      }
      ctx.stroke();
      ctx.restore();
      if (x1 - x0 > 30) {
        ctx.fillStyle = 'rgba(248,113,113,0.9)';
        ctx.font = '11px "Segoe UI", sans-serif';
        ctx.fillText(g0 <= 0 || g1 >= duration ? 'trimmed' : 'cut', x0 + 6, waveTop + 16);
      }
    }

    // Decibel guides on the right, with 0 dB (no change) stronger.
    ctx.font = '10px "Segoe UI", sans-serif';
    ctx.textAlign = 'right';
    for (const db of [12, 6, 0, -6, -12, -24, -36]) {
      const y = yOfDb(db);
      ctx.strokeStyle = db === 0 ? 'rgba(250,204,21,0.35)' : 'rgba(255,255,255,0.06)';
      ctx.setLineDash(db === 0 ? [4, 4] : []);
      ctx.beginPath();
      ctx.moveTo(0, y + 0.5);
      ctx.lineTo(stageW, y + 0.5);
      ctx.stroke();
      ctx.fillStyle = db === 0 ? 'rgba(250,204,21,0.7)' : 'rgba(255,255,255,0.3)';
      ctx.fillText(`${db > 0 ? '+' : ''}${db} dB`, stageW - 4, y - 3);
    }
    ctx.setLineDash([]);
    ctx.textAlign = 'left';

    // The volume line and its points.
    if (!before) {
      ctx.strokeStyle = '#facc15';
      ctx.lineWidth = hoverLine ? 2.5 : 1.75;
      ctx.beginPath();
      const stepPx = 2;
      for (let x = 0; x <= stageW; x += stepPx) {
        const y = yOfDb(envelopeDb(edits.keys, tOf(x)));
        if (x === 0) ctx.moveTo(x, y);
        else ctx.lineTo(x, y);
      }
      ctx.stroke();
      edits.keys.forEach((k, i) => {
        const x = xOf(k.t);
        if (x < -8 || x > stageW + 8) return;
        const y = yOfDb(k.db);
        ctx.beginPath();
        ctx.arc(x, y, i === activeKey || i === hoverKey ? 6 : 4.5, 0, Math.PI * 2);
        ctx.fillStyle = i === activeKey ? '#fff' : '#facc15';
        ctx.fill();
        ctx.strokeStyle = 'rgba(0,0,0,0.6)';
        ctx.lineWidth = 1;
        ctx.stroke();
      });
      if (activeKey >= 0 && edits.keys[activeKey]) {
        const k = edits.keys[activeKey];
        const label = `${k.db > 0 ? '+' : ''}${k.db.toFixed(1)} dB`;
        ctx.font = '11px "Segoe UI", sans-serif';
        const x = Math.min(stageW - 60, xOf(k.t) + 10);
        ctx.fillStyle = 'rgba(0,0,0,0.7)';
        ctx.fillRect(x - 3, yOfDb(k.db) - 22, ctx.measureText(label).width + 8, 16);
        ctx.fillStyle = '#fff';
        ctx.fillText(label, x + 1, yOfDb(k.db) - 10);
      }
    }

    // The ruler.
    ctx.fillStyle = 'rgba(0,0,0,0.35)';
    ctx.fillRect(0, 0, stageW, RULER);
    const step = niceStep(viewSpan, stageW);
    ctx.font = '10px "Segoe UI", sans-serif';
    ctx.fillStyle = 'rgba(255,255,255,0.55)';
    ctx.strokeStyle = 'rgba(255,255,255,0.25)';
    ctx.beginPath();
    for (let t = Math.ceil(viewStart / step) * step; t <= viewStart + viewSpan; t += step) {
      const x = Math.round(xOf(t)) + 0.5;
      ctx.moveTo(x, RULER - 7);
      ctx.lineTo(x, RULER);
      ctx.fillText(stamp(t, step), x + 3, 12);
    }
    ctx.stroke();

    // Playhead.
    const px = xOf(cursor);
    if (px >= 0 && px <= stageW) {
      ctx.fillStyle = '#fff';
      ctx.fillRect(Math.round(px), 0, 1.5, stageH);
      ctx.beginPath();
      ctx.moveTo(px - 5, 0);
      ctx.lineTo(px + 5, 0);
      ctx.lineTo(px, 7);
      ctx.fill();
    }
  }

  function drawOverview() {
    const c = overview;
    const a = an;
    if (!c || !overW || !a) return;
    const dpr = window.devicePixelRatio || 1;
    c.width = Math.round(overW * dpr);
    c.height = Math.round(OVER_H * dpr);
    const ctx = c.getContext('2d')!;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, overW, OVER_H);
    const mid = OVER_H / 2;
    for (let x = 0; x < overW; x++) {
      const t0 = (x / overW) * duration;
      const t1 = ((x + 1) / overW) * duration;
      const [p] = column(t0, t1, a);
      const out = toOutput(parts, (t0 + t1) / 2);
      const h = Math.min(p, 1) * (mid - 2);
      ctx.fillStyle = out === null ? 'rgba(148,163,184,0.2)' : 'rgba(96,165,250,0.6)';
      ctx.fillRect(x, mid - h, 1, h * 2 || 1);
    }
    const vx = (viewStart / duration) * overW;
    const vw = Math.max(3, (viewSpan / duration) * overW);
    ctx.fillStyle = 'rgba(255,255,255,0.08)';
    ctx.fillRect(vx, 0, vw, OVER_H);
    ctx.strokeStyle = 'rgba(255,255,255,0.5)';
    ctx.strokeRect(vx + 0.5, 0.5, vw - 1, OVER_H - 1);
    ctx.fillStyle = '#fff';
    ctx.fillRect((cursor / duration) * overW, 0, 1, OVER_H);
  }

  // ── Mouse ─────────────────────────────────────────────────────────────
  type Gesture =
    | { kind: 'select'; from: number; x: number; moved: boolean; extend: boolean }
    | { kind: 'key'; index: number; keys: Key[]; moved: boolean; fromLine: boolean }
    | { kind: 'seek' }
    | { kind: 'overview' };
  let gesture: Gesture | null = null;
  let hoverKey = $state(-1);
  let hoverLine = $state(false);

  function local(e: { clientX: number; clientY: number }) {
    const r = canvas!.getBoundingClientRect();
    return { x: e.clientX - r.left, y: e.clientY - r.top };
  }

  function keyAt(x: number, y: number) {
    let best = -1;
    let bestD = 8;
    edits.keys.forEach((k, i) => {
      const d = Math.hypot(xOf(k.t) - x, yOfDb(k.db) - y);
      if (d < bestD) {
        bestD = d;
        best = i;
      }
    });
    return best;
  }

  const onLine = (x: number, y: number) => y > RULER && Math.abs(yOfDb(envelopeDb(edits.keys, tOf(x))) - y) < 7;

  const clampT = (t: number) => Math.min(Math.max(t, 0), duration);

  function onPointerDown(e: PointerEvent) {
    if (!an || e.button === 1) return;
    const { x, y } = local(e);
    canvas!.setPointerCapture(e.pointerId);
    if (e.button === 2) {
      const k = keyAt(x, y);
      if (k >= 0) removeKey(k);
      return;
    }
    if (y < RULER) {
      gesture = { kind: 'seek' };
      seek(clampT(tOf(x)));
      return;
    }
    if (!before) {
      const k = keyAt(x, y);
      if (k >= 0) {
        activeKey = k;
        gesture = { kind: 'key', index: k, keys: edits.keys, moved: false, fromLine: false };
        return;
      }
      if (onLine(x, y)) {
        // Dragging the line makes a point there.
        const t = clampT(tOf(x));
        const keys = [...edits.keys, { t, db: envelopeDb(edits.keys, t) }].sort((p, q) => p.t - q.t);
        const index = keys.findIndex((p) => p.t === t);
        gesture = { kind: 'key', index, keys, moved: false, fromLine: true };
        return;
      }
    }
    activeKey = -1;
    const t = clampT(tOf(x));
    if (e.shiftKey && sel) {
      const from = Math.abs(t - sel.a) < Math.abs(t - sel.b) ? sel.b : sel.a;
      gesture = { kind: 'select', from, x, moved: true, extend: true };
      sel = { a: Math.min(from, t), b: Math.max(from, t) };
    } else {
      gesture = { kind: 'select', from: t, x, moved: false, extend: false };
    }
  }

  function onPointerMove(e: PointerEvent) {
    if (!an) return;
    const { x, y } = local(e);
    if (!gesture) {
      hoverKey = before ? -1 : keyAt(x, y);
      hoverLine = !before && hoverKey < 0 && onLine(x, y);
      return;
    }
    if (gesture.kind === 'seek') {
      seek(clampT(tOf(x)));
    } else if (gesture.kind === 'select') {
      if (!gesture.moved && Math.abs(x - gesture.x) < 3) return;
      gesture.moved = true;
      const t = clampT(tOf(x));
      sel = { a: Math.min(gesture.from, t), b: Math.max(gesture.from, t) };
      edgeScroll(x);
    } else if (gesture.kind === 'key') {
      const g = gesture;
      const keys = g.keys.slice();
      const old = keys[g.index];
      const lo = g.index > 0 ? keys[g.index - 1].t + 0.001 : 0;
      const hi = g.index < keys.length - 1 ? keys[g.index + 1].t - 0.001 : duration;
      const t = e.shiftKey ? old.t : Math.min(Math.max(tOf(x), lo), hi);
      let db = Math.min(MAX_DB, Math.max(MIN_DB, dbOfY(y)));
      if (Math.abs(db) < 0.4) db = 0;
      db = Math.round(db * 10) / 10;
      keys[g.index] = { t, db };
      g.moved = true;
      activeKey = g.index;
      edits = { ...edits, keys };
    }
  }

  function onPointerUp() {
    const g = gesture;
    gesture = null;
    if (!g) return;
    if (g.kind === 'select' && !g.moved) {
      sel = null;
      seek(g.from);
    } else if (g.kind === 'select' && sel && sel.b - sel.a < 0.01) {
      sel = null;
    } else if (g.kind === 'key') {
      if (g.moved) change({ ...edits });
      else edits = history[at];
    }
  }

  function edgeScroll(x: number) {
    if (x > stageW - 20) setView(viewStart + viewSpan * 0.02, viewSpan);
    else if (x < 20) setView(viewStart - viewSpan * 0.02, viewSpan);
  }

  function onDoubleClick(e: MouseEvent) {
    if (!an || before) return;
    const { x, y } = local(e);
    if (y < RULER) return;
    const k = keyAt(x, y);
    if (k >= 0) {
      removeKey(k);
      return;
    }
    const t = clampT(tOf(x));
    const keys = [...edits.keys, { t, db: Math.round(envelopeDb(edits.keys, t) * 10) / 10 }].sort((p, q) => p.t - q.t);
    change({ ...edits, keys });
    activeKey = keys.findIndex((p) => p.t === t);
  }

  function removeKey(i: number) {
    change({ ...edits, keys: edits.keys.filter((_, n) => n !== i) });
    activeKey = -1;
    hoverKey = -1;
  }

  function onWheel(e: WheelEvent) {
    if (!an) return;
    e.preventDefault();
    const { x } = local(e);
    if (e.shiftKey || Math.abs(e.deltaX) > Math.abs(e.deltaY)) {
      const d = e.shiftKey ? e.deltaY : e.deltaX;
      setView(viewStart + (d / stageW) * viewSpan, viewSpan);
    } else {
      zoomAround(tOf(x), Math.pow(1.0015, e.deltaY));
    }
  }

  function overviewAt(e: PointerEvent) {
    const r = overview!.getBoundingClientRect();
    const t = ((e.clientX - r.left) / r.width) * duration;
    setView(t - viewSpan / 2, viewSpan);
  }

  // ── Playing ───────────────────────────────────────────────────────────
  let audio = $state<HTMLAudioElement>();
  let audioSrc = $state('');
  let converted = false;
  let context: AudioContext | undefined;
  let gainNode: GainNode | undefined;
  let playing = $state(false);
  /** Where playing stops: the end of the selection when playing that. */
  let stopAt = Infinity;
  /** Hear it as it was, to compare. */
  let before = $state(false);
  let raf = 0;

  $effect(() => {
    audioSrc = src;
  });

  function connect() {
    if (context || !audio) return;
    context = new AudioContext();
    gainNode = context.createGain();
    context.createMediaElementSource(audio).connect(gainNode).connect(context.destination);
  }

  function liveGain(t: number) {
    if (before) return 1;
    const out = toOutput(parts, t);
    if (out === null) return 0;
    return Math.min(dbToGain(edits.gain + envelopeDb(edits.keys, t)) * fadeGain(edits, out, outLength), 16);
  }

  function tickPlay() {
    raf = 0;
    if (!audio || !playing) return;
    let t = audio.currentTime;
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
      if (next > t + 0.01) {
        audio.currentTime = next;
        t = next;
      }
    }
    if (gainNode && context) gainNode.gain.setTargetAtTime(liveGain(t), context.currentTime, 0.008);
    cursor = t;
    if (t > viewStart + viewSpan || t < viewStart) setView(t - viewSpan * 0.1, viewSpan);
    raf = requestAnimationFrame(tickPlay);
  }

  async function play() {
    if (!audio || !an) return;
    connect();
    context?.resume();
    if (sel && cursor >= sel.a - 0.001 && cursor < sel.b - 0.05) stopAt = sel.b;
    else if (sel) {
      cursor = sel.a;
      stopAt = sel.b;
    } else stopAt = Infinity;
    let from = cursor;
    if (!before) from = nextKept(parts, from) ?? (parts[0]?.[0] ?? 0);
    if (from >= duration - 0.01) from = parts[0]?.[0] ?? 0;
    audio.currentTime = from;
    if (gainNode) gainNode.gain.value = liveGain(from);
    try {
      await audio.play();
      playing = true;
      if (!raf) raf = requestAnimationFrame(tickPlay);
    } catch (e) {
      console.warn('Not playing:', e);
    }
  }

  function pause() {
    audio?.pause();
    playing = false;
    if (audio) cursor = Math.min(audio.currentTime, duration);
  }

  function togglePlay() {
    if (playing) pause();
    else play();
  }

  function seek(t: number) {
    cursor = t;
    if (audio && playing) audio.currentTime = t;
  }

  async function cantPlay() {
    if (converted) return;
    converted = true;
    try {
      audioSrc = await convert();
    } catch (e) {
      say(`This file can't be played here: ${e}`, true);
    }
  }

  onDestroy(() => {
    cancelAnimationFrame(raf);
    cancelAnimationFrame(frame);
    clearTimeout(frameTimer);
    stopWaiting?.();
    audio?.pause();
    context?.close();
  });

  // ── Editing ───────────────────────────────────────────────────────────
  function cutSelection() {
    if (!sel) return;
    const { a, b } = sel;
    if (a <= edits.start + 0.001 && b >= edits.end - 0.001) {
      say("That's everything: there'd be nothing left.", true);
      return;
    }
    change({ ...edits, cuts: [...edits.cuts, [a, b]] });
    sel = null;
    seek(a);
  }

  function keepOnly() {
    if (!sel) return;
    change({ ...edits, start: sel.a, end: sel.b, cuts: edits.cuts.filter(([a, b]) => b > sel!.a && a < sel!.b) });
    setView(sel.a - (sel.b - sel.a) * 0.05, (sel.b - sel.a) * 1.1);
    seek(sel.a);
    sel = null;
  }

  /** Puts back what was cut or trimmed under the selection, or everything without one. */
  function restoreCuts() {
    if (!sel) {
      change({ ...edits, start: 0, end: duration, cuts: [] });
      return;
    }
    const { a, b } = sel;
    const cuts = edits.cuts.flatMap(([c0, c1]) => {
      if (c1 <= a || c0 >= b) return [[c0, c1] as [number, number]];
      const left: [number, number][] = c0 < a ? [[c0, a]] : [];
      const right: [number, number][] = c1 > b ? [[b, c1]] : [];
      return [...left, ...right];
    });
    change({ ...edits, cuts, start: Math.min(edits.start, a), end: Math.max(edits.end, b) });
  }

  const hasCutsUnderSel = $derived(
    sel ? edits.cuts.some(([c0, c1]) => c0 < sel!.b && c1 > sel!.a) || sel.a < edits.start || sel.b > edits.end : edits.cuts.length > 0 || edits.start > 0 || edits.end < duration,
  );

  function nudge(by: number) {
    if (!sel) return;
    change({ ...edits, keys: shiftRange(edits.keys, sel.a, sel.b, by, duration) });
  }

  /** Turns the selection up or down as a whole so its usual loudness is the target. */
  function matchSelection() {
    if (!sel || selTypical === null) return;
    const by = Math.round((target - selTypical) * 10) / 10;
    if (Math.abs(by) < 0.1) {
      say('It is already at that level.');
      return;
    }
    change({ ...edits, keys: shiftRange(edits.keys, sel.a, sel.b, by, duration) });
    say(`${by > 0 ? 'Turned up' : 'Turned down'} by ${Math.abs(by).toFixed(1)} dB`);
  }

  function evenOut() {
    if (!an) return;
    const a = sel?.a ?? edits.start;
    const b = sel?.b ?? edits.end;
    const keys = level(an, edits.keys, a, b, { mode: 'even', target, maxBoost: maxBoost });
    change({ ...edits, keys });
    say(`Evened out ${sel ? 'the selection' : 'everything'} to about ${target} dB`);
  }

  function tame() {
    if (!an) return;
    const a = sel?.a ?? edits.start;
    const b = sel?.b ?? edits.end;
    const keys = level(an, edits.keys, a, b, { mode: 'tame', target: ceiling, maxBoost: 0 });
    const added = keys.length - edits.keys.length;
    if (keys.length === edits.keys.length && keys.every((k, i) => k.t === edits.keys[i].t && k.db === edits.keys[i].db)) {
      say(`Nothing goes above ${ceiling} dB${sel ? ' in the selection' : ''}.`);
      return;
    }
    change({ ...edits, keys });
    say(`Turned down the parts above ${ceiling} dB${added > 0 ? ` (${added} points added)` : ''}`);
  }

  function normalize() {
    if (!an || peak <= 0) return;
    const by = -1 - peakDb;
    change({ ...edits, gain: Math.round((edits.gain + by) * 10) / 10 });
    say(`Loudest point is now at −1 dB (${by >= 0 ? '+' : ''}${by.toFixed(1)} dB)`);
  }

  function resetLine() {
    if (sel) {
      const { a, b } = sel;
      const keys = edits.keys.filter((k) => k.t < a || k.t > b);
      const inside = edits.keys.filter((k) => k.t >= a && k.t <= b);
      if (!inside.length) return;
      // The line then runs straight across; points at the edges keep the rest as it was.
      change({ ...edits, keys: tidy([...keys, { t: a, db: envelopeDb(edits.keys, a) }, { t: b, db: envelopeDb(edits.keys, b) }].sort((p, q) => p.t - q.t)) });
    } else change({ ...edits, keys: [], gain: 0 });
    activeKey = -1;
  }

  let maxBoost = $state(12);

  function setGain(v: number) {
    if (Number.isFinite(v)) change({ ...edits, gain: Math.max(-48, Math.min(24, v)) });
  }

  function setFade(which: 'fadeIn' | 'fadeOut', v: number) {
    if (!Number.isFinite(v)) return;
    change({ ...edits, [which]: Math.max(0, Math.min(v, outLength / 2)) });
  }

  // ── Saving ────────────────────────────────────────────────────────────
  type Kind = 'mp3' | 'm4a' | 'ogg' | 'opus' | 'flac' | 'wav';
  const KINDS: { id: Kind; label: string; lossy: boolean }[] = [
    { id: 'mp3', label: 'MP3', lossy: true },
    { id: 'm4a', label: 'M4A (AAC)', lossy: true },
    { id: 'ogg', label: 'OGG (Vorbis)', lossy: true },
    { id: 'opus', label: 'Opus', lossy: true },
    { id: 'flac', label: 'FLAC (lossless)', lossy: false },
    { id: 'wav', label: 'WAV (lossless)', lossy: false },
  ];
  const ext = $derived(name.split('.').pop()?.toLowerCase() ?? '');
  const kindOf = (e: string): Kind | null =>
    e === 'mp3' ? 'mp3' : e === 'm4a' || e === 'aac' ? 'm4a' : e === 'ogg' || e === 'oga' ? 'ogg' : e === 'opus' ? 'opus' : e === 'flac' ? 'flac' : e === 'wav' ? 'wav' : null;
  // svelte-ignore state_referenced_locally
  let kind = $state<Kind>(kindOf(name.split('.').pop()?.toLowerCase() ?? '') ?? 'flac');
  let bitrate = $state(256);
  const lossy = $derived(KINDS.find((k) => k.id === kind)?.lossy ?? false);
  /** Saving over only works when it's a kind the editor writes, and only as that kind. */
  const canOverwrite = $derived(kindOf(ext) === kind && ext !== 'aac');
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
      const candidate = `${folder}${sep}${stemOf(name)} (edited${n > 1 ? ` ${n}` : ''}).${kind}`;
      if (!(await exists(candidate))) return candidate;
    }
    return `${folder}${sep}${stemOf(name)} (edited ${Date.now()}).${kind}`;
  }

  async function write(to: string, as: Kind) {
    if (!an || saving) return;
    const over = to.toLowerCase() === path.toLowerCase();
    saving = true;
    saveProgress = 0;
    if (over && audio) {
      // Let go of the file so it can be replaced.
      pause();
      audio.removeAttribute('src');
      audio.load();
    }
    const progress = new Channel<number>();
    progress.onmessage = (p) => (saveProgress = p);
    try {
      await invoke('audio_export', {
        path,
        out: to,
        edits: { ...edits, cuts: edits.cuts, keys: edits.keys },
        kind: as,
        bitrate,
        progress,
      });
      savedAt = at;
      say(over ? 'Saved' : `Saved as ${to.split(/[\\/]/).pop()}`);
      onsaved(to, over);
      if (over) {
        // What's saved is now the file, so editing starts again from it.
        audioSrc = `${src}${src.includes('?') ? '&' : '?'}v=${Date.now()}`;
        await load();
      }
    } catch (e) {
      if (String(e) === 'cancelled') say('Saving was stopped');
      else say(`Couldn't save: ${e}`, true);
      if (over) audioSrc = `${src}${src.includes('?') ? '&' : '?'}v=${Date.now()}`;
    } finally {
      saving = false;
    }
  }

  async function saveCopy() {
    saveMenu = false;
    await write(await copyPath(), kind);
  }

  async function saveOver() {
    saveMenu = false;
    if (!canOverwrite) return;
    const yes = await confirmAction(`Replace ${name} with the edited sound? The original can't be brought back.`, {
      title: 'Save over the original',
      confirm: 'Replace it',
      danger: true,
    });
    if (yes) await write(path, kind);
  }

  async function saveAs() {
    saveMenu = false;
    const picked = await saveDialog({
      defaultPath: await copyPath(),
      filters: KINDS.map((k) => ({ name: k.label, extensions: [k.id] })),
    });
    if (!picked) return;
    const chosen = kindOf(picked.split('.').pop()?.toLowerCase() ?? '');
    await write(chosen ? picked : `${picked}.${kind}`, chosen ?? kind);
  }

  async function close() {
    if (dirty && !(await confirmAction('Close the editor without saving your changes?', { confirm: 'Close without saving', danger: true }))) return;
    onclose();
  }

  // ── Messages ──────────────────────────────────────────────────────────
  let notice = $state<{ text: string; bad: boolean } | null>(null);
  let noticeTimer: ReturnType<typeof setTimeout> | undefined;
  function say(text: string, bad = false) {
    notice = { text, bad };
    clearTimeout(noticeTimer);
    noticeTimer = setTimeout(() => (notice = null), bad ? 8000 : 3500);
  }

  // ── Keys ──────────────────────────────────────────────────────────────
  function onKeyDown(e: KeyboardEvent) {
    if (keyIsTaken(e) || !an) return;
    const ctrl = e.ctrlKey || e.metaKey;
    const key = e.key.toLowerCase();
    const target = e.target as HTMLElement;
    if (target.matches?.('input, select')) {
      if (key === 'escape') target.blur();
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
      sel = { a: edits.start, b: edits.end };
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
      if (activeKey >= 0) removeKey(activeKey);
      else cutSelection();
    } else if (key === 'arrowup' && sel) {
      e.preventDefault();
      nudge(e.shiftKey ? 3 : 1);
    } else if (key === 'arrowdown' && sel) {
      e.preventDefault();
      nudge(e.shiftKey ? -3 : -1);
    } else if (key === '=' || key === '+') {
      zoomAround(cursor, 1 / 1.5);
    } else if (key === '-') {
      zoomAround(cursor, 1.5);
    } else if (key === 'home') {
      seek(edits.start);
      setView(edits.start, viewSpan);
    } else if (key === 'end') {
      seek(edits.end);
      setView(edits.end - viewSpan, viewSpan);
    } else if (key === 'b') {
      before = !before;
    } else if (key === 'escape') {
      e.preventDefault();
      if (saveMenu) saveMenu = false;
      else if (activeKey >= 0) activeKey = -1;
      else if (sel) sel = null;
      else close();
    }
  }

  const fmt = (t: number) => stamp(t, viewSpan < 20 ? 0.01 : 0.1);
  const dbText = (db: number) => `${db > 0 ? '+' : db < 0 ? '−' : ''}${Math.abs(db).toFixed(1)} dB`;
</script>

<svelte:window onkeydown={onKeyDown} onpointerdown={(e) => {
  if (!(e.target as HTMLElement).closest?.('.save-group')) saveMenu = false;
}} />

<audio bind:this={audio} src={audioSrc} crossorigin="anonymous" preload="auto" onerror={cantPlay} onended={() => pause()}></audio>

<div class="editor">
  <div class="bar">
    <button class="play" onclick={togglePlay} disabled={!an} title={sel ? 'Play the selection (Space)' : 'Play (Space)'} aria-label={playing ? 'Pause' : 'Play'}>
      {#if playing}
        <svg width="18" height="18" viewBox="0 0 24 24" fill="currentColor"><rect x="6" y="5" width="4" height="14" rx="1" /><rect x="14" y="5" width="4" height="14" rx="1" /></svg>
      {:else}
        <svg width="18" height="18" viewBox="0 0 24 24" fill="currentColor"><polygon points="7 4 20 12 7 20" /></svg>
      {/if}
    </button>
    <span class="time">{fmt(cursor)}</span>
    <button class="text-btn" class:on={before} onclick={() => (before = !before)} disabled={!an} title="Hear and see it as it was, to compare (B)">Original</button>
    <div class="sep"></div>
    <div class="group">
      <button class="icon" title="Undo (Ctrl+Z)" aria-label="Undo" disabled={at === 0} onclick={undo}>
        <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><polyline points="9 14 4 9 9 4"/><path d="M4 9h11a5 5 0 0 1 0 10h-3"/></svg>
      </button>
      <button class="icon" title="Redo (Ctrl+Y)" aria-label="Redo" disabled={at >= steps - 1} onclick={redo}>
        <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><polyline points="15 14 20 9 15 4"/><path d="M20 9H9a5 5 0 0 0 0 10h3"/></svg>
      </button>
    </div>
    <div class="sep"></div>
    <label class="field" title="Turns everything up or down">Volume
      <input type="number" step="0.5" value={edits.gain} onchange={(e) => setGain(+e.currentTarget.value)} disabled={!an} /> dB
    </label>
    <button class="text-btn" onclick={normalize} disabled={!an} title="Turns everything up or down so the loudest point is just under the most a file can hold">Normalize</button>
    <label class="field" title="Seconds to fade in from silence at the start">Fade in
      <input type="number" min="0" step="0.5" value={edits.fadeIn} onchange={(e) => setFade('fadeIn', +e.currentTarget.value)} disabled={!an} /> s
    </label>
    <label class="field" title="Seconds to fade out to silence at the end">Fade out
      <input type="number" min="0" step="0.5" value={edits.fadeOut} onchange={(e) => setFade('fadeOut', +e.currentTarget.value)} disabled={!an} /> s
    </label>
    <span class="grow"></span>
    <button class="text-btn" onclick={close}>{dirty ? 'Cancel' : 'Done'}</button>
    <div class="save-group">
      <button class="text-btn primary" disabled={saving || !an} onclick={saveCopy} title="Save as a new file next to it (Ctrl+S)">
        {saving ? `Saving… ${Math.round(saveProgress * 100)}%` : 'Save a copy'}
      </button>
      {#if saving}
        <button class="text-btn primary more" onclick={() => invoke('audio_export_cancel')} title="Stop saving" aria-label="Stop saving">✕</button>
      {:else}
        <button class="text-btn primary more" disabled={!an} aria-label="More ways to save" onclick={() => (saveMenu = !saveMenu)}>▾</button>
      {/if}
      {#if saveMenu}
        <div class="pop menu">
          <label>Format
            <select bind:value={kind}>
              {#each KINDS as k (k.id)}<option value={k.id}>{k.label}</option>{/each}
            </select>
          </label>
          {#if lossy}
            <label>Quality
              <select bind:value={bitrate}>
                {#each [96, 128, 160, 192, 256, 320] as b (b)}<option value={b}>{b} kbps</option>{/each}
              </select>
            </label>
          {/if}
          <button onclick={saveCopy}>Save a copy</button>
          <button onclick={saveOver} disabled={!canOverwrite} title={canOverwrite ? '' : `The editor saves .${ext} files only as another kind`}>Save over {name}</button>
          <button onclick={saveAs}>Save as… (Ctrl+Shift+S)</button>
        </div>
      {/if}
    </div>
  </div>

  <div class="options">
    {#if sel}
      <span class="label">Selection</span>
      <span class="muted">{fmt(sel.a)} – {fmt(sel.b)} ({(sel.b - sel.a).toFixed(sel.b - sel.a < 10 ? 2 : 1)} s{selTypical !== null ? `, about ${selTypical.toFixed(0)} dB` : ', silent'})</span>
      <div class="group">
        <button class="text-btn" onclick={() => nudge(-1)} title="Turn the selection down 1 dB (Down; Shift for 3 dB)">− 1 dB</button>
        <button class="text-btn" onclick={() => nudge(1)} title="Turn the selection up 1 dB (Up; Shift for 3 dB)">+ 1 dB</button>
      </div>
      <button class="text-btn" onclick={matchSelection} disabled={selTypical === null} title="Turn the selection up or down as a whole to the level set on the right">Match level</button>
      <button class="text-btn" onclick={cutSelection} title="Take it out (Delete)">Cut</button>
      <button class="text-btn" onclick={keepOnly} title="Keep only the selection">Trim to it</button>
      {#if hasCutsUnderSel}<button class="text-btn" onclick={restoreCuts}>Put back cut parts</button>{/if}
    {:else}
      <span class="muted">Drag over the wave to select a part · drag the yellow line to make volume points · double-click adds or removes one</span>
      {#if hasCutsUnderSel}<button class="text-btn" onclick={restoreCuts}>Put back everything cut</button>{/if}
    {/if}
    <span class="grow"></span>
    <div class="group levels">
      <label class="field" title="The loudness that evening out and Match level aim for. It starts at the file's usual level.">Level
        <input type="number" step="1" bind:value={target} /> dB
      </label>
      <label class="field" title="The most evening out turns quiet parts up">Up to
        <input type="number" min="0" max="24" step="1" bind:value={maxBoost} /> dB
      </label>
      <button class="text-btn" onclick={evenOut} disabled={!an} title="Turn quiet parts up and loud parts down towards the level, leaving pauses alone">Even out{sel ? '' : ' all'}</button>
    </div>
    <div class="group levels">
      <label class="field" title="Parts louder than this are turned down to it">Loud above
        <input type="number" step="1" bind:value={ceiling} /> dB
      </label>
      <button class="text-btn" onclick={tame} disabled={!an} title="Turn down only the parts that get too loud, like shouts or laughs">Tame loud parts</button>
    </div>
    <button class="text-btn" onclick={resetLine} disabled={!an || (!edits.keys.length && !edits.gain)} title={sel ? 'Remove the volume points in the selection' : 'Remove every volume point and the overall volume change'}>Reset volume{sel ? ' here' : ''}</button>
  </div>

  <div class="stage" bind:clientWidth={stageW} bind:clientHeight={stageH}>
    <canvas
      bind:this={canvas}
      style:width="{stageW}px"
      style:height="{stageH}px"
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
    {#if !an}
      <div class="center">
        {#if needsFfmpeg(loadError)}
          <p>Editing sound needs FFmpeg.</p>
          <div class="setup"><FfmpegSetup /></div>
        {:else if loadError}
          <p class="bad">Couldn't read the sound: {loadError}</p>
          <button class="text-btn" onclick={load}>Try again</button>
        {:else}
          <p>Reading the sound… {Math.round(loadProgress * 100)}%</p>
          <div class="meter"><div style:width="{loadProgress * 100}%"></div></div>
        {/if}
      </div>
    {/if}
    {#if notice}<div class="notice" class:bad={notice.bad}>{notice.text}</div>{/if}
  </div>

  <canvas
    class="overview"
    bind:this={overview}
    bind:clientWidth={overW}
    style:height="{OVER_H}px"
    onpointerdown={(e) => { if (!an) return; e.currentTarget.setPointerCapture(e.pointerId); gesture = { kind: 'overview' }; overviewAt(e); }}
    onpointermove={(e) => { if (gesture?.kind === 'overview') overviewAt(e); }}
    onpointerup={() => (gesture = null)}
  ></canvas>

  <div class="status">
    {#if an}
      <span title="How long it is now, and how long the saved file will be">{fmt(duration)}{Math.abs(outLength - duration) > 0.005 ? ` → ${fmt(outLength)}` : ''}</span>
      <span>{an.sampleRate / 1000} kHz · {an.channels === 1 ? 'mono' : 'stereo'}</span>
      <span class:warn={clipping} title="The loudest point after the edits. Above 0 dB it distorts.">
        Loudest {peak > 0 ? dbText(peakDb) : '—'}{clipping ? ' — it will distort; Normalize or turn it down' : ''}
      </span>
      <button class="link" onclick={fit} title="Show all of it (Ctrl+0)">Show all</button>
      <span class="grow"></span>
      <span class="muted">Space plays · scroll zooms, Shift+scroll moves · Up/Down changes the selection's volume · B compares</span>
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
  .field input {
    width: 58px;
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
    gap: 8px;
    min-width: 240px;
    padding: 12px;
    background: var(--bg-panel, #1b1b1f);
    border: 1px solid var(--border, #333);
    border-radius: 8px;
    box-shadow: 0 10px 30px rgba(0, 0, 0, 0.45);
  }
  .pop label {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
  }
  .pop select {
    width: 130px;
    padding: 4px 6px;
    background: var(--bg-input, #222);
    color: inherit;
    border: 1px solid var(--border, #333);
    border-radius: 4px;
    font: inherit;
  }
  .pop.menu > button {
    text-align: left;
    padding: 6px 8px;
    border: none;
    border-radius: 4px;
    background: none;
    cursor: pointer;
  }
  .pop.menu > button:hover:not(:disabled) {
    background: var(--hover-bg, #2a2a30);
  }
  .pop.menu > button:disabled {
    opacity: 0.4;
    cursor: default;
  }
  .muted {
    color: var(--text-muted, #999);
  }
  .stage {
    position: relative;
    flex: 1;
    min-height: 120px;
    overflow: hidden;
    background: #0d0f14;
  }
  .stage canvas {
    display: block;
    touch-action: none;
  }
  .overview {
    display: block;
    width: 100%;
    background: #15171d;
    border-top: 1px solid var(--border, #333);
    cursor: pointer;
    touch-action: none;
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
  }
  .center .bad {
    color: #f87171;
    max-width: 70%;
    text-align: center;
  }
  .setup {
    width: min(460px, 90%);
  }
  .meter {
    width: 240px;
    height: 4px;
    border-radius: 2px;
    background: rgba(255, 255, 255, 0.1);
    overflow: hidden;
  }
  .meter div {
    height: 100%;
    background: var(--border-focus, #3b82f6);
    transition: width 0.2s;
  }
  .notice {
    position: absolute;
    top: 30px;
    left: 50%;
    transform: translateX(-50%);
    padding: 7px 14px;
    border-radius: 6px;
    background: var(--bg-panel, #1b1b1f);
    border: 1px solid var(--border, #333);
    box-shadow: 0 4px 14px rgba(0, 0, 0, 0.4);
    pointer-events: none;
  }
  .notice.bad {
    border-color: #ef4444;
    color: #f87171;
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
  .warn {
    color: #f87171;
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
  .link:hover {
    color: var(--text-main, #eee);
  }
  .dot {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: #fbbf24;
  }
</style>
