<script lang="ts">
  // The picture editor, in the media viewer's window: crop, turn, flip and resize the
  // picture, change its brightness, contrast and saturation, and draw on it with lines,
  // arrows, boxes, circles, text and blurred areas. What's drawn stays editable until it's
  // saved (see $lib/imageEdit/marks), and saving makes a copy unless asked not to.
  import { onDestroy, onMount, tick } from 'svelte';
  import { invoke } from '@tauri-apps/api/core';
  import { save as saveDialog } from '@tauri-apps/plugin-dialog';
  import {
    adjustFilter, boundsOf, mapped, markAt, moved, newId, normal, textFont, type Mark, type MarkKind, type PointMap,
  } from '$lib/imageEdit/marks';
  import { blank, cropped, encode, flipped, render, resized, rotated, type Format } from '$lib/imageEdit/canvasOps';
  import { drawMarks } from '$lib/imageEdit/marks';
  import { confirmAction } from '$lib/utils/confirmDialog';
  import { keyIsTaken } from '$lib/utils/viewerKeys';

  let {
    path,
    name,
    src,
    onclose,
    onsaved,
  }: {
    path: string;
    name: string;
    /** The picture, as the window can load it. */
    src: string;
    onclose: () => void;
    /** After saving: where to, and whether it was over the picture itself. */
    onsaved: (path: string, over: boolean) => void;
  } = $props();

  type Tool = 'select' | 'crop' | 'adjust' | 'pen' | 'arrow' | 'rect' | 'ellipse' | 'text' | 'blur';
  type Adjust = { brightness: number; contrast: number; saturation: number };
  type Box = { x: number; y: number; w: number; h: number };

  const TOOLS: { id: Tool; label: string; key: string; icon: string }[] = [
    { id: 'select', label: 'Select and move', key: 'V', icon: '<path d="M5 3l14 9-6 1.5L10 20z"/>' },
    { id: 'crop', label: 'Crop', key: 'C', icon: '<path d="M6 2v14a2 2 0 0 0 2 2h14"/><path d="M18 22V8a2 2 0 0 0-2-2H2"/>' },
    { id: 'adjust', label: 'Brightness, contrast and saturation', key: 'J', icon: '<circle cx="12" cy="12" r="9"/><path d="M12 3v18" /><path d="M12 3a9 9 0 0 1 0 18z" fill="currentColor"/>' },
    { id: 'pen', label: 'Draw', key: 'P', icon: '<path d="M12 20h9"/><path d="M16.5 3.5a2.1 2.1 0 0 1 3 3L7 19l-4 1 1-4z"/>' },
    { id: 'arrow', label: 'Arrow', key: 'A', icon: '<line x1="5" y1="19" x2="19" y2="5"/><polyline points="10 5 19 5 19 14"/>' },
    { id: 'rect', label: 'Box', key: 'R', icon: '<rect x="4" y="6" width="16" height="12" rx="1"/>' },
    { id: 'ellipse', label: 'Circle', key: 'E', icon: '<ellipse cx="12" cy="12" rx="9" ry="7"/>' },
    { id: 'text', label: 'Text', key: 'T', icon: '<polyline points="5 7 5 4 19 4 19 7"/><line x1="12" y1="4" x2="12" y2="20"/><line x1="9" y1="20" x2="15" y2="20"/>' },
    { id: 'blur', label: 'Blur, to hide something', key: 'B', icon: '<rect x="3" y="3" width="18" height="18" rx="2"/><path d="M3 9h18M3 15h18M9 3v18M15 3v18" opacity="0.5"/>' },
  ];
  const SWATCHES = ['#ef4444', '#f59e0b', '#facc15', '#22c55e', '#3b82f6', '#a855f7', '#ec4899', '#ffffff', '#000000'];
  const ASPECTS: { label: string; ratio: number | 'original' | null }[] = [
    { label: 'Free', ratio: null },
    { label: 'Original', ratio: 'original' },
    { label: 'Square', ratio: 1 },
    { label: '4:3', ratio: 4 / 3 },
    { label: '16:9', ratio: 16 / 9 },
    { label: '9:16', ratio: 9 / 16 },
  ];

  // ── The picture ───────────────────────────────────────────────────────
  let base = $state.raw<HTMLCanvasElement | null>(null);
  let adj = $state<Adjust>({ brightness: 100, contrast: 100, saturation: 100 });
  let marks = $state.raw<Mark[]>([]);
  let failed = $state('');

  const W = $derived(base?.width ?? 0);
  const H = $derived(base?.height ?? 0);
  const filter = $derived(adjustFilter(adj));
  const ext = $derived(name.split('.').pop()?.toLowerCase() ?? '');
  const animated = $derived(ext === 'gif');

  // ── Undo ──────────────────────────────────────────────────────────────
  type Snap = { base: HTMLCanvasElement; adj: Adjust; marks: Mark[] };
  const MOST_UNDO = 60;
  let history: Snap[] = [];
  let at = $state(0);
  let steps = $state(0);
  let savedAt = $state(0);
  const dirty = $derived(at !== savedAt);

  function commit() {
    if (!base) return;
    history = history.slice(0, at + 1);
    history.push({ base, adj: { ...adj }, marks });
    if (history.length > MOST_UNDO) {
      history.shift();
      savedAt--;
    }
    at = history.length - 1;
    steps = history.length;
  }

  function restore(i: number) {
    const snap = history[i];
    if (!snap) return;
    at = i;
    base = snap.base;
    adj = { ...snap.adj };
    marks = snap.marks;
    selectedId = null;
  }

  const undo = () => at > 0 && restore(at - 1);
  const redo = () => at < steps - 1 && restore(at + 1);

  // ── Tools and their settings ──────────────────────────────────────────
  let tool = $state<Tool>('select');
  let color = $state('#ef4444');
  let strokeWidth = $state(4);
  let fontSize = $state(32);
  let blurStrength = $state(10);
  let selectedId = $state<number | null>(null);
  const selected = $derived(marks.find((m) => m.id === selectedId) ?? null);

  /** What the color and size boxes are for: the selected mark, or the tool's next one. */
  const sizeKind = $derived.by((): 'stroke' | 'font' | 'blur' | null => {
    const kind: MarkKind | Tool = selected?.kind ?? tool;
    if (kind === 'text') return 'font';
    if (kind === 'blur') return 'blur';
    if (kind === 'pen' || kind === 'arrow' || kind === 'rect' || kind === 'ellipse') return 'stroke';
    return null;
  });
  const sizeMax = $derived(
    sizeKind === 'font' ? Math.max(200, Math.round(Math.min(W, H) / 4)) : sizeKind === 'blur' ? Math.max(60, Math.round(Math.min(W, H) / 20)) : Math.max(40, Math.round(Math.min(W, H) / 20)),
  );
  const sizeValue = $derived(sizeKind === 'font' ? fontSize : sizeKind === 'blur' ? blurStrength : strokeWidth);

  function setSize(value: number) {
    value = Math.max(1, Math.round(value));
    if (sizeKind === 'font') fontSize = value;
    else if (sizeKind === 'blur') blurStrength = value;
    else strokeWidth = value;
    if (selected) changeSelected((m) => (m.kind === 'text' ? { ...m, size: value } : m.kind === 'blur' ? { ...m, strength: value } : { ...m, width: value }));
  }

  function setColor(value: string) {
    color = value;
    if (selected && selected.kind !== 'blur') changeSelected((m) => ({ ...m, color: value }) as Mark);
  }

  let changeTimer: ReturnType<typeof setTimeout> | undefined;
  /** Changes the selected mark. Undo takes back a run of changes, like dragging a slider, at once. */
  function changeSelected(change: (m: Mark) => Mark) {
    marks = marks.map((m) => (m.id === selectedId ? change(m) : m));
    clearTimeout(changeTimer);
    changeTimer = setTimeout(commit, 400);
  }

  function pickTool(next: Tool) {
    if (textEdit) finishText();
    if (tool === 'crop' && next !== 'crop') crop = null;
    tool = next;
    if (next !== 'select') selectedId = null;
    if (next === 'crop') startCrop();
  }

  // ── Loading ───────────────────────────────────────────────────────────
  onMount(() => {
    const img = new Image();
    img.crossOrigin = 'anonymous';
    img.onload = () => {
      const c = blank(img.naturalWidth || 800, img.naturalHeight || 600);
      c.getContext('2d')!.drawImage(img, 0, 0, c.width, c.height);
      base = c;
      const short = Math.min(c.width, c.height);
      strokeWidth = Math.max(3, Math.round(short / 180));
      fontSize = Math.max(14, Math.round(short / 22));
      // Strong enough that text under it can't be read.
      blurStrength = Math.max(10, Math.round(short / 35));
      history = [{ base: c, adj: { ...adj }, marks: [] }];
      at = savedAt = 0;
      steps = 1;
      tick().then(fit);
    };
    img.onerror = () => (failed = "This picture couldn't be opened for editing.");
    img.src = src;
  });

  onDestroy(() => {
    clearTimeout(changeTimer);
    clearTimeout(noticeTimer);
    cancelAnimationFrame(frame);
  });

  // ── The view ──────────────────────────────────────────────────────────
  let stage = $state<HTMLDivElement>();
  let photoEl = $state<HTMLCanvasElement>();
  let marksEl = $state<HTMLCanvasElement>();
  let stageW = $state(0);
  let stageH = $state(0);
  let scale = $state(1);
  let ox = $state(0);
  let oy = $state(0);

  function fit() {
    if (!W || !stageW) return;
    scale = Math.min(stageW / W, stageH / H, 1) * 0.92;
    ox = (stageW - W * scale) / 2;
    oy = (stageH - H * scale) / 2;
  }

  function zoomAt(next: number, x: number, y: number) {
    next = Math.min(32, Math.max(0.02, next));
    ox = x - (x - ox) * (next / scale);
    oy = y - (y - oy) * (next / scale);
    scale = next;
  }

  const zoomBy = (factor: number) => zoomAt(scale * factor, stageW / 2, stageH / 2);

  function onWheel(e: WheelEvent) {
    e.preventDefault();
    const rect = stage!.getBoundingClientRect();
    zoomAt(scale * (e.deltaY < 0 ? 1.12 : 1 / 1.12), e.clientX - rect.left, e.clientY - rect.top);
  }

  // The picture is drawn when it changes; the marks whenever anything about them does.
  $effect(() => {
    const b = base;
    if (!b || !photoEl) return;
    photoEl.width = b.width;
    photoEl.height = b.height;
    photoEl.getContext('2d')!.drawImage(b, 0, 0);
  });

  let frame = 0;
  $effect(() => {
    void [marks, draft, filter, selectedId, scale, textEdit, base, marksEl];
    cancelAnimationFrame(frame);
    frame = requestAnimationFrame(drawOverlay);
  });

  function drawOverlay() {
    const b = base;
    if (!b || !marksEl) return;
    if (marksEl.width !== b.width || marksEl.height !== b.height) {
      marksEl.width = b.width;
      marksEl.height = b.height;
    }
    const ctx = marksEl.getContext('2d')!;
    ctx.clearRect(0, 0, marksEl.width, marksEl.height);
    const shown = marks.filter((m) => m.id !== textEdit?.id);
    drawMarks(ctx, draft ? [...shown, draft] : shown, b, filter);
    if (selected && selected.id !== textEdit?.id) {
      const box = boundsOf(selected);
      const pad = 4 / scale;
      ctx.save();
      ctx.lineWidth = 1.5 / scale;
      ctx.setLineDash([6 / scale, 4 / scale]);
      ctx.strokeStyle = '#3b82f6';
      ctx.strokeRect(box.x - pad, box.y - pad, box.w + pad * 2, box.h + pad * 2);
      ctx.restore();
    }
  }

  // ── Drawing and moving ────────────────────────────────────────────────
  let draft = $state.raw<Mark | null>(null);
  type Gesture =
    | { kind: 'pan'; x: number; y: number; ox: number; oy: number }
    | { kind: 'move'; x: number; y: number; mark: Mark; moved: boolean }
    | { kind: 'draw'; x: number; y: number }
    | { kind: 'crop'; handle: string; x: number; y: number; box: Box };
  let gesture: Gesture | null = null;
  let spaceDown = $state(false);
  let panning = $state(false);

  function toImage(e: { clientX: number; clientY: number }) {
    const rect = stage!.getBoundingClientRect();
    return { x: (e.clientX - rect.left - ox) / scale, y: (e.clientY - rect.top - oy) / scale };
  }

  function onPointerDown(e: PointerEvent) {
    if (!base || (e.target as HTMLElement).closest('.text-input')) return;
    if (textEdit) {
      finishText();
      if (tool === 'text') return;
    }
    const p = toImage(e);
    const slack = 6 / scale;
    const startPan = () => {
      gesture = { kind: 'pan', x: e.clientX, y: e.clientY, ox, oy };
      panning = true;
    };
    stage!.setPointerCapture(e.pointerId);
    if (e.button === 1 || spaceDown) return startPan();
    if (e.button !== 0) return;

    switch (tool) {
      case 'select':
      case 'adjust': {
        const hit = markAt(marks, p.x, p.y, slack);
        if (!hit) {
          selectedId = null;
          return startPan();
        }
        if (tool === 'adjust') tool = 'select';
        selectMark(hit);
        gesture = { kind: 'move', x: p.x, y: p.y, mark: hit, moved: false };
        return;
      }
      case 'crop': {
        const handle = (e.target as HTMLElement).dataset.handle ?? 'new';
        gesture = { kind: 'crop', handle, x: p.x, y: p.y, box: { ...crop! } };
        if (handle === 'new') crop = { x: clampX(p.x), y: clampY(p.y), w: 0, h: 0 };
        return;
      }
      case 'text': {
        // Otherwise the click takes the focus back from the text box as it opens.
        e.preventDefault();
        const hit = markAt(marks.filter((m) => m.kind === 'text'), p.x, p.y, slack);
        if (hit?.kind === 'text') editText(hit);
        else startText(p.x, p.y);
        return;
      }
      case 'pen':
        draft = { id: newId(), kind: 'pen', points: [p.x, p.y], color, width: strokeWidth };
        break;
      case 'arrow':
        draft = { id: newId(), kind: 'arrow', x1: p.x, y1: p.y, x2: p.x, y2: p.y, color, width: strokeWidth };
        break;
      case 'rect':
      case 'ellipse':
        draft = { id: newId(), kind: tool, x: p.x, y: p.y, w: 0, h: 0, color, width: strokeWidth };
        break;
      case 'blur':
        draft = { id: newId(), kind: 'blur', x: p.x, y: p.y, w: 0, h: 0, strength: blurStrength };
        break;
    }
    gesture = { kind: 'draw', x: p.x, y: p.y };
  }

  function onPointerMove(e: PointerEvent) {
    const g = gesture;
    if (!g) return;
    if (g.kind === 'pan') {
      ox = g.ox + e.clientX - g.x;
      oy = g.oy + e.clientY - g.y;
      return;
    }
    const p = toImage(e);
    if (g.kind === 'move') {
      const dx = p.x - g.x;
      const dy = p.y - g.y;
      if (!g.moved && Math.hypot(dx, dy) * scale < 3) return;
      g.moved = true;
      const next = moved(g.mark, dx, dy);
      marks = marks.map((m) => (m.id === g.mark.id ? next : m));
      return;
    }
    if (g.kind === 'crop') return dragCrop(g, p, e.shiftKey);
    const d = draft;
    if (!d) return;
    if (d.kind === 'pen') {
      const n = d.points.length;
      if (Math.hypot(p.x - d.points[n - 2], p.y - d.points[n - 1]) * scale < 1.5) return;
      draft = { ...d, points: [...d.points, p.x, p.y] };
    } else if (d.kind === 'arrow') {
      let { x, y } = p;
      // Shift keeps it straight, or at 45 degrees.
      if (e.shiftKey) {
        const angle = Math.round(Math.atan2(y - d.y1, x - d.x1) / (Math.PI / 4)) * (Math.PI / 4);
        const length = Math.hypot(x - d.x1, y - d.y1);
        x = d.x1 + Math.cos(angle) * length;
        y = d.y1 + Math.sin(angle) * length;
      }
      draft = { ...d, x2: x, y2: y };
    } else if (d.kind !== 'text') {
      let w = p.x - g.x;
      let h = p.y - g.y;
      // Shift makes it square, or a circle.
      if (e.shiftKey) {
        const side = Math.max(Math.abs(w), Math.abs(h));
        w = Math.sign(w || 1) * side;
        h = Math.sign(h || 1) * side;
      }
      draft = { ...d, x: g.x, y: g.y, w, h } as Mark;
    }
  }

  function onPointerUp() {
    const g = gesture;
    gesture = null;
    panning = false;
    if (!g) return;
    if (g.kind === 'move' && g.moved) commit();
    if (g.kind === 'crop' && crop && (crop.w < 2 || crop.h < 2)) crop = g.handle === 'new' ? { ...g.box } : crop;
    if (g.kind !== 'draw' || !draft) return;
    const d = draft;
    draft = null;
    const tiny = 3 / scale;
    if (d.kind === 'arrow' && Math.hypot(d.x2 - d.x1, d.y2 - d.y1) < tiny) return;
    if ((d.kind === 'rect' || d.kind === 'ellipse' || d.kind === 'blur') && (Math.abs(d.w) < tiny || Math.abs(d.h) < tiny)) return;
    marks = [...marks, d.kind === 'rect' || d.kind === 'ellipse' || d.kind === 'blur' ? ({ ...d, ...normal(d) } as Mark) : d];
    commit();
  }

  function selectMark(m: Mark) {
    selectedId = m.id;
    if (m.kind !== 'blur') color = m.color;
    if (m.kind === 'text') fontSize = Math.round(m.size);
    else if (m.kind === 'blur') blurStrength = Math.round(m.strength);
    else strokeWidth = Math.round(m.width);
  }

  function deleteSelected() {
    if (!selected) return;
    marks = marks.filter((m) => m.id !== selectedId);
    selectedId = null;
    commit();
  }

  // ── Text ──────────────────────────────────────────────────────────────
  let textEdit = $state<{ id: number | null; x: number; y: number } | null>(null);
  let textValue = $state('');
  let textInput = $state<HTMLTextAreaElement>();

  async function startText(x: number, y: number) {
    textEdit = { id: null, x, y };
    textValue = '';
    selectedId = null;
    await focusText();
  }

  /** After the click that opened it is over, so that it keeps the focus. */
  async function focusText(select = false) {
    await tick();
    setTimeout(() => {
      textInput?.focus();
      if (select) textInput?.select();
    });
  }

  async function editText(m: Extract<Mark, { kind: 'text' }>) {
    selectMark(m);
    textEdit = { id: m.id, x: m.x, y: m.y };
    textValue = m.text;
    await focusText(true);
  }

  function finishText() {
    const edit = textEdit;
    if (!edit) return;
    textEdit = null;
    const text = textValue.replace(/\s+$/, '');
    if (edit.id === null) {
      if (!text) return;
      marks = [...marks, { id: newId(), kind: 'text', x: edit.x, y: edit.y, text, color, size: fontSize }];
    } else if (!text) {
      marks = marks.filter((m) => m.id !== edit.id);
      selectedId = null;
    } else {
      marks = marks.map((m) => (m.id === edit.id && m.kind === 'text' ? { ...m, text, color, size: fontSize } : m));
    }
    commit();
  }

  function onTextKey(e: KeyboardEvent) {
    if (e.key === 'Enter' && !e.shiftKey) {
      e.preventDefault();
      finishText();
    } else if (e.key === 'Escape') {
      e.preventDefault();
      e.stopPropagation();
      textEdit = null;
    }
  }

  function onDoubleClick(e: MouseEvent) {
    if (tool !== 'select') return;
    const p = toImage(e);
    const hit = markAt(marks, p.x, p.y, 6 / scale);
    if (hit?.kind === 'text') editText(hit);
  }

  // ── Turning, flipping, resizing ───────────────────────────────────────
  /** Changes the picture, and moves the marks along with it. */
  function transform(next: HTMLCanvasElement, map: PointMap, grow = 1) {
    if (textEdit) finishText();
    marks = marks.map((m) => mapped(m, map, grow));
    base = next;
    selectedId = null;
    commit();
    tick().then(fit);
  }

  function rotate(clockwise: boolean) {
    if (!base) return;
    const w = W;
    const h = H;
    transform(rotated(base, clockwise), clockwise ? (x, y) => [h - y, x] : (x, y) => [y, w - x]);
  }

  function flip(horizontal: boolean) {
    if (!base) return;
    const w = W;
    const h = H;
    transform(flipped(base, horizontal), horizontal ? (x, y) => [w - x, y] : (x, y) => [x, h - y]);
  }

  let resizing = $state(false);
  let newW = $state(0);
  let newH = $state(0);
  let keepRatio = $state(true);

  function openResize() {
    resizing = !resizing;
    newW = W;
    newH = H;
  }

  function setNewW(value: number) {
    newW = Math.max(1, Math.round(value || 1));
    if (keepRatio) newH = Math.max(1, Math.round((newW * H) / W));
  }

  function setNewH(value: number) {
    newH = Math.max(1, Math.round(value || 1));
    if (keepRatio) newW = Math.max(1, Math.round((newH * W) / H));
  }

  function applyResize() {
    resizing = false;
    if (!base || (newW === W && newH === H)) return;
    if (newW * newH > 16384 * 16384) return say('That is too big for the editor.');
    const sx = newW / W;
    const sy = newH / H;
    transform(resized(base, newW, newH), (x, y) => [x * sx, y * sy], (sx + sy) / 2);
  }

  // ── Cropping ──────────────────────────────────────────────────────────
  let crop = $state<Box | null>(null);
  let aspect = $state<number | 'original' | null>(null);
  const ratio = $derived(aspect === 'original' ? W / H : aspect);

  const clampX = (x: number) => Math.min(W, Math.max(0, x));
  const clampY = (y: number) => Math.min(H, Math.max(0, y));

  function startCrop() {
    crop = { x: 0, y: 0, w: W, h: H };
    aspect = null;
  }

  /** The biggest box of the ratio, in the middle of the picture. */
  function setAspect(next: number | 'original' | null) {
    aspect = next;
    const r = next === 'original' ? W / H : next;
    if (!r) return;
    let w = W;
    let h = w / r;
    if (h > H) {
      h = H;
      w = h * r;
    }
    crop = { x: (W - w) / 2, y: (H - h) / 2, w, h };
  }

  function dragCrop(g: Extract<Gesture, { kind: 'crop' }>, p: { x: number; y: number }, square: boolean) {
    const b = g.box;
    if (g.handle === 'move') {
      crop = { ...b, x: Math.min(W - b.w, Math.max(0, b.x + p.x - g.x)), y: Math.min(H - b.h, Math.max(0, b.y + p.y - g.y)) };
      return;
    }
    const r = ratio ?? (square ? 1 : null);
    let left = b.x;
    let top = b.y;
    let right = b.x + b.w;
    let bottom = b.y + b.h;
    const h = g.handle === 'new' ? 'se' : g.handle;
    if (g.handle === 'new') {
      left = right = g.x;
      top = bottom = g.y;
    }
    if (h.includes('w')) left = clampX(p.x);
    if (h.includes('e')) right = clampX(p.x);
    if (h.includes('n')) top = clampY(p.y);
    if (h.includes('s')) bottom = clampY(p.y);
    if (g.handle === 'new') {
      [left, right] = [Math.min(g.x, clampX(p.x)), Math.max(g.x, clampX(p.x))];
      [top, bottom] = [Math.min(g.y, clampY(p.y)), Math.max(g.y, clampY(p.y))];
    }
    let box = { x: Math.min(left, right), y: Math.min(top, bottom), w: Math.abs(right - left), h: Math.abs(bottom - top) };
    if (r) box = keepAspect(box, r, h, g.handle === 'new' ? { x: g.x, y: g.y } : null);
    crop = box;
  }

  /** A box made the ratio, staying inside the picture, from the side or corner being dragged. */
  function keepAspect(box: Box, r: number, handle: string, from: { x: number; y: number } | null): Box {
    let { x, y, w, h } = box;
    const sideways = handle === 'e' || handle === 'w';
    const upDown = handle === 'n' || handle === 's';
    if (sideways) h = w / r;
    else if (upDown) w = h * r;
    else if (w / h > r) h = w / r;
    else w = h * r;
    // Where it grows from: the corner held still, or the middle of the side.
    const ax = from ? from.x : handle.includes('w') ? box.x + box.w : handle.includes('e') ? box.x : box.x + box.w / 2;
    const ay = from ? from.y : handle.includes('n') ? box.y + box.h : handle.includes('s') ? box.y : box.y + box.h / 2;
    const leftward = from ? x < from.x : handle.includes('w');
    const upward = from ? y < from.y : handle.includes('n');
    const room = {
      w: upDown || (!handle.includes('w') && !handle.includes('e') && !from) ? Math.min(ax, W - ax) * 2 : leftward ? ax : W - ax,
      h: sideways ? Math.min(ay, H - ay) * 2 : upward ? ay : H - ay,
    };
    const shrink = Math.min(1, room.w / w, room.h / h);
    w *= shrink;
    h *= shrink;
    x = sideways || upDown ? (upDown ? ax - w / 2 : leftward ? ax - w : ax) : leftward ? ax - w : ax;
    y = sideways ? ay - h / 2 : upward ? ay - h : ay;
    return { x, y, w, h };
  }

  function applyCrop() {
    if (!base || !crop) return;
    const x = Math.round(crop.x);
    const y = Math.round(crop.y);
    const w = Math.round(Math.min(crop.w, W - x));
    const h = Math.round(Math.min(crop.h, H - y));
    crop = null;
    tool = 'select';
    if (w < 1 || h < 1 || (x === 0 && y === 0 && w === W && h === H)) return;
    transform(cropped(base, x, y, w, h), (px, py) => [px - x, py - y]);
  }

  function cancelCrop() {
    crop = null;
    tool = 'select';
  }

  const cropScreen = $derived(crop ? { left: ox + crop.x * scale, top: oy + crop.y * scale, width: crop.w * scale, height: crop.h * scale } : null);

  // ── Brightness and such ───────────────────────────────────────────────
  function resetAdjust() {
    adj = { brightness: 100, contrast: 100, saturation: 100 };
    commit();
  }

  // ── Saving ────────────────────────────────────────────────────────────
  const formatOf = (e: string): Format | null => (e === 'jpg' || e === 'jpeg' ? 'jpeg' : e === 'png' ? 'png' : e === 'webp' ? 'webp' : null);
  let format = $state<Format>('png');
  let quality = $state(92);
  let saving = $state(false);
  let saveMenu = $state(false);
  $effect(() => {
    format = formatOf(ext) ?? 'png';
  });
  /** Saving over the picture only works when it's in a format the editor can write. */
  const canOverwrite = $derived(formatOf(ext) === format);

  const folderOf = (p: string) => p.replace(/[\\/][^\\/]*$/, '');
  const stemOf = (n: string) => n.replace(/\.[^.]+$/, '');
  const extFor = (f: Format) => (f === 'jpeg' ? (ext === 'jpeg' ? 'jpeg' : 'jpg') : f);

  async function exists(p: string) {
    try {
      await invoke('get_file_info', { path: p });
      return true;
    } catch {
      return false;
    }
  }

  /** "photo (edited).png", or "photo (edited 2).png" and so on if that's taken. */
  async function copyPath() {
    const folder = folderOf(path);
    const sep = path.includes('\\') ? '\\' : '/';
    for (let n = 1; n < 1000; n++) {
      const candidate = `${folder}${sep}${stemOf(name)} (edited${n > 1 ? ` ${n}` : ''}).${extFor(format)}`;
      if (!(await exists(candidate))) return candidate;
    }
    return `${folder}${sep}${stemOf(name)} (edited ${Date.now()}).${extFor(format)}`;
  }

  async function write(to: string, as: Format) {
    if (!base) return;
    if (textEdit) finishText();
    saving = true;
    try {
      const data = await encode(render(base, filter, marks, as), as, quality / 100);
      await invoke('save_screenshot', { path: to, data });
      savedAt = at;
      const over = to.toLowerCase() === path.toLowerCase();
      say(over ? 'Saved' : `Saved as ${to.split(/[\\/]/).pop()}`);
      onsaved(to, over);
    } catch (e) {
      say(`Couldn't save: ${e}`, true);
    } finally {
      saving = false;
    }
  }

  async function saveCopy() {
    saveMenu = false;
    await write(await copyPath(), format);
  }

  async function saveOver() {
    saveMenu = false;
    if (!canOverwrite) return;
    const yes = await confirmAction(`Replace ${name} with the edited picture? The original can't be brought back.`, {
      title: 'Save over the original',
      confirm: 'Replace it',
      danger: true,
    });
    if (yes) await write(path, format);
  }

  async function saveAs() {
    saveMenu = false;
    const picked = await saveDialog({
      defaultPath: await copyPath(),
      filters: [
        { name: 'PNG', extensions: ['png'] },
        { name: 'JPEG', extensions: ['jpg', 'jpeg'] },
        { name: 'WebP', extensions: ['webp'] },
      ],
    });
    if (!picked) return;
    const chosen = formatOf(picked.split('.').pop()?.toLowerCase() ?? '');
    await write(chosen ? picked : `${picked}.${extFor(format)}`, chosen ?? format);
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
    if (keyIsTaken(e) || !base) return;
    const ctrl = e.ctrlKey || e.metaKey;
    const key = e.key.toLowerCase();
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
    } else if (ctrl && key === '0') {
      e.preventDefault();
      fit();
    } else if (ctrl && (key === '=' || key === '+')) {
      e.preventDefault();
      zoomBy(1.25);
    } else if (ctrl && key === '-') {
      e.preventDefault();
      zoomBy(1 / 1.25);
    } else if (ctrl || e.altKey) {
      return;
    } else if (key === ' ') {
      e.preventDefault();
      spaceDown = true;
    } else if ((key === 'delete' || key === 'backspace') && selected) {
      e.preventDefault();
      deleteSelected();
    } else if (key === 'enter' && tool === 'crop') {
      e.preventDefault();
      applyCrop();
    } else if (key === 'escape') {
      e.preventDefault();
      if (saveMenu || resizing) {
        saveMenu = resizing = false;
      } else if (tool === 'crop') cancelCrop();
      else if (selectedId !== null) selectedId = null;
      else if (tool !== 'select') tool = 'select';
      else close();
    } else {
      const picked = TOOLS.find((t) => t.key.toLowerCase() === key);
      if (picked) pickTool(picked.id);
    }
  }

  function onKeyUp(e: KeyboardEvent) {
    if (e.key === ' ') spaceDown = false;
  }

  const cursor = $derived(
    panning ? 'grabbing' : spaceDown ? 'grab' : tool === 'select' || tool === 'adjust' ? 'default' : tool === 'text' ? 'text' : tool === 'crop' ? 'crosshair' : 'crosshair',
  );
  const sizeLabel = $derived(sizeKind === 'font' ? 'Text size' : sizeKind === 'blur' ? 'Strength' : 'Width');
  const hint = $derived.by(() => {
    switch (tool) {
      case 'select':
        return selected ? 'Drag to move it · Delete removes it · double-click text to change it' : 'Click something you drew to change it · drag to move around · scroll to zoom';
      case 'crop':
        return 'Drag the edges or corners, or draw a new box · Enter crops · Esc cancels';
      case 'pen':
        return 'Drag to draw';
      case 'arrow':
        return 'Drag from the start to the point · Shift keeps it straight';
      case 'rect':
      case 'ellipse':
        return 'Drag to draw · Shift makes it even';
      case 'text':
        return 'Click to add text, or click text to change it · Enter finishes, Shift+Enter starts a new line';
      case 'blur':
        return 'Drag over what to hide, like names or passwords';
      default:
        return 'Changes show straight away · they are saved with the picture';
    }
  });
</script>

<svelte:window onkeydown={onKeyDown} onkeyup={onKeyUp} onpointerdown={(e) => {
  if (!(e.target as HTMLElement).closest('.save-group')) saveMenu = false;
  if (!(e.target as HTMLElement).closest('.resize-group')) resizing = false;
}} />

<div class="editor">
  <div class="bar">
    <div class="group" role="toolbar" aria-label="Tools">
      {#each TOOLS as t (t.id)}
        <button class="icon" class:on={tool === t.id} title="{t.label} ({t.key})" aria-label={t.label} onclick={() => pickTool(t.id)}>
          <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">{@html t.icon}</svg>
        </button>
      {/each}
    </div>
    <div class="sep"></div>
    <div class="group">
      <button class="icon" title="Turn left" aria-label="Turn left" onclick={() => rotate(false)}>
        <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><path d="M3 12a9 9 0 1 0 3-6.7"/><polyline points="3 3 3 9 9 9"/></svg>
      </button>
      <button class="icon" title="Turn right" aria-label="Turn right" onclick={() => rotate(true)}>
        <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><path d="M21 12a9 9 0 1 1-3-6.7"/><polyline points="21 3 21 9 15 9"/></svg>
      </button>
      <button class="icon" title="Flip left to right" aria-label="Flip left to right" onclick={() => flip(true)}>
        <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linejoin="round"><path d="M12 3v18" stroke-dasharray="2 2"/><path d="M9 7 3 17h6z"/><path d="M15 7l6 10h-6z" fill="currentColor"/></svg>
      </button>
      <button class="icon" title="Flip upside down" aria-label="Flip upside down" onclick={() => flip(false)}>
        <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linejoin="round"><path d="M3 12h18" stroke-dasharray="2 2"/><path d="M7 9 17 3v6z"/><path d="M7 15l10 6v-6z" fill="currentColor"/></svg>
      </button>
      <div class="resize-group">
        <button class="text-btn" class:on={resizing} onclick={openResize} title="Change the size in pixels">Resize…</button>
        {#if resizing}
          <div class="pop">
            <label>Width <input type="number" min="1" value={newW} oninput={(e) => setNewW(+e.currentTarget.value)} /></label>
            <label>Height <input type="number" min="1" value={newH} oninput={(e) => setNewH(+e.currentTarget.value)} /></label>
            <label class="check"><input type="checkbox" bind:checked={keepRatio} /> Keep the shape</label>
            <div class="row">
              {#each [25, 50, 75] as pct (pct)}
                <button class="text-btn" onclick={() => { keepRatio = true; setNewW((W * pct) / 100); }}>{pct}%</button>
              {/each}
            </div>
            <div class="row end">
              <button class="text-btn" onclick={() => (resizing = false)}>Cancel</button>
              <button class="text-btn primary" onclick={applyResize}>Resize</button>
            </div>
          </div>
        {/if}
      </div>
    </div>
    <div class="sep"></div>
    <div class="group">
      <button class="icon" title="Undo (Ctrl+Z)" aria-label="Undo" disabled={at === 0} onclick={undo}>
        <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><polyline points="9 14 4 9 9 4"/><path d="M4 9h11a5 5 0 0 1 0 10h-3"/></svg>
      </button>
      <button class="icon" title="Redo (Ctrl+Y)" aria-label="Redo" disabled={at >= steps - 1} onclick={redo}>
        <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><polyline points="15 14 20 9 15 4"/><path d="M20 9H9a5 5 0 0 0 0 10h3"/></svg>
      </button>
    </div>
    <span class="grow"></span>
    <button class="text-btn" onclick={close}>{dirty ? 'Cancel' : 'Done'}</button>
    <div class="save-group">
      <button class="text-btn primary" disabled={saving || !base} onclick={saveCopy} title="Save as a new file next to it (Ctrl+S)">{saving ? 'Saving…' : 'Save a copy'}</button>
      <button class="text-btn primary more" disabled={saving || !base} aria-label="More ways to save" onclick={() => (saveMenu = !saveMenu)}>▾</button>
      {#if saveMenu}
        <div class="pop menu">
          <label>Format
            <select bind:value={format}>
              <option value="png">PNG</option>
              <option value="jpeg">JPEG</option>
              <option value="webp">WebP</option>
            </select>
          </label>
          {#if format !== 'png'}
            <label>Quality {quality}% <input type="range" min="40" max="100" bind:value={quality} /></label>
          {/if}
          <button onclick={saveCopy}>Save a copy</button>
          <button onclick={saveOver} disabled={!canOverwrite} title={canOverwrite ? '' : `The editor can't write ${ext.toUpperCase()} files`}>Save over {name}</button>
          <button onclick={saveAs}>Save as… (Ctrl+Shift+S)</button>
        </div>
      {/if}
    </div>
  </div>

  <div class="options">
    {#if tool === 'crop'}
      {#each ASPECTS as a (a.label)}
        <button class="text-btn" class:on={aspect === a.ratio} onclick={() => setAspect(a.ratio)}>{a.label}</button>
      {/each}
      {#if crop}<span class="muted">{Math.round(crop.w)} × {Math.round(crop.h)}</span>{/if}
      <span class="grow"></span>
      <button class="text-btn" onclick={cancelCrop}>Cancel</button>
      <button class="text-btn primary" onclick={applyCrop}>Crop</button>
    {:else if tool === 'adjust'}
      {#each [['brightness', 'Brightness'], ['contrast', 'Contrast'], ['saturation', 'Saturation']] as [key, label] (key)}
        {@const k = key as keyof Adjust}
        <label class="slider">
          {label}
          <input type="range" min="0" max="200" bind:value={adj[k]} onchange={commit} ondblclick={() => { adj[k] = 100; commit(); }} />
          <span class="num">{adj[k]}%</span>
        </label>
      {/each}
      <button class="text-btn" onclick={resetAdjust} disabled={filter === 'none'}>Reset</button>
    {:else if sizeKind}
      {#if sizeKind !== 'blur'}
        <div class="swatches">
          {#each SWATCHES as s (s)}
            <button class="swatch" class:on={color === s} style:background={s} aria-label={s} onclick={() => setColor(s)}></button>
          {/each}
          <input class="custom" type="color" value={color} title="Any color" oninput={(e) => setColor(e.currentTarget.value)} />
        </div>
      {/if}
      <label class="slider">
        {sizeLabel}
        <input type="range" min="1" max={sizeMax} value={sizeValue} oninput={(e) => setSize(+e.currentTarget.value)} />
        <input class="num-input" type="number" min="1" value={sizeValue} oninput={(e) => setSize(+e.currentTarget.value)} />
      </label>
      {#if selected}
        <span class="grow"></span>
        <button class="text-btn danger" onclick={deleteSelected}>Delete</button>
      {/if}
    {:else}
      <span class="muted">{hint}</span>
    {/if}
  </div>

  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div
    class="stage"
    bind:this={stage}
    bind:clientWidth={stageW}
    bind:clientHeight={stageH}
    style:cursor={cursor}
    onpointerdown={onPointerDown}
    onpointermove={onPointerMove}
    onpointerup={onPointerUp}
    onpointercancel={onPointerUp}
    ondblclick={onDoubleClick}
    onwheel={onWheel}
    oncontextmenu={(e) => e.preventDefault()}
  >
    {#if failed}
      <p class="failed">{failed}</p>
    {:else if !base}
      <p class="failed">Opening…</p>
    {/if}
    <div class="layer" style:transform="translate({ox}px, {oy}px) scale({scale})" style:visibility={base ? 'visible' : 'hidden'}>
      <canvas bind:this={photoEl} class="photo" class:pixelated={scale > 3} style:filter={filter}></canvas>
      <canvas bind:this={marksEl} class="marks" class:pixelated={scale > 3}></canvas>
    </div>

    {#if cropScreen}
      <div class="crop" style:left="{cropScreen.left}px" style:top="{cropScreen.top}px" style:width="{cropScreen.width}px" style:height="{cropScreen.height}px" data-handle="move">
        <div class="thirds"></div>
        {#each ['n', 's', 'e', 'w', 'ne', 'nw', 'se', 'sw'] as h (h)}
          <div class="handle {h}" data-handle={h}></div>
        {/each}
      </div>
    {/if}

    {#if textEdit}
      <textarea
        class="text-input"
        bind:this={textInput}
        bind:value={textValue}
        spellcheck="false"
        rows="1"
        style:left="{ox + textEdit.x * scale}px"
        style:top="{oy + textEdit.y * scale}px"
        style:font={textFont(fontSize * scale)}
        style:color={color}
        onkeydown={onTextKey}
        onblur={finishText}
      ></textarea>
    {/if}

    {#if notice}<div class="notice" class:bad={notice.bad}>{notice.text}</div>{/if}
  </div>

  <div class="status">
    <span>{W} × {H}</span>
    <span>{Math.round(scale * 100)}%</span>
    <button class="link" onclick={fit} title="Fit it in the window (Ctrl+0)">Fit</button>
    <button class="link" onclick={() => zoomAt(1, stageW / 2, stageH / 2)} title="Show its real size">100%</button>
    {#if animated}<span class="warn">Only the first frame of a GIF is edited, and it's saved as a still picture.</span>{/if}
    <span class="grow"></span>
    <span class="muted">{tool === 'adjust' || sizeKind ? hint : ''}</span>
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
    gap: 6px;
    padding: 6px 10px;
    background: var(--bg-panel, #1b1b1f);
    border-bottom: 1px solid var(--border, #333);
    flex-wrap: wrap;
  }
  .options {
    min-height: 40px;
    gap: 10px;
  }
  .group {
    display: flex;
    align-items: center;
    gap: 2px;
  }
  .sep {
    width: 1px;
    height: 22px;
    background: var(--border, #333);
    margin: 0 4px;
  }
  .grow {
    flex: 1;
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
  .icon.on {
    background: color-mix(in srgb, var(--border-focus, #3b82f6) 22%, transparent);
    border-color: var(--border-focus, #3b82f6);
    color: var(--text-main, #eee);
  }
  .icon:disabled {
    opacity: 0.35;
    cursor: default;
  }
  .text-btn {
    padding: 5px 12px;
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
    border-color: var(--border-focus, #3b82f6);
    background: color-mix(in srgb, var(--border-focus, #3b82f6) 20%, var(--bg-input, #222));
  }
  .text-btn.primary {
    background: var(--border-focus, #3b82f6);
    border-color: var(--border-focus, #3b82f6);
    color: var(--accent-text, #fff);
  }
  .text-btn.danger:hover {
    border-color: #ef4444;
    color: #ef4444;
  }
  .save-group,
  .resize-group {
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
    left: 0;
    z-index: 50;
    display: flex;
    flex-direction: column;
    gap: 8px;
    min-width: 220px;
    padding: 12px;
    background: var(--bg-panel, #1b1b1f);
    border: 1px solid var(--border, #333);
    border-radius: 8px;
    box-shadow: 0 10px 30px rgba(0, 0, 0, 0.45);
  }
  .pop.menu {
    left: auto;
    right: 0;
  }
  .pop label {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
  }
  .pop label.check {
    justify-content: flex-start;
  }
  .pop input[type='number'],
  .pop select {
    width: 100px;
    padding: 4px 6px;
    background: var(--bg-input, #222);
    color: inherit;
    border: 1px solid var(--border, #333);
    border-radius: 4px;
    font: inherit;
  }
  .pop .row {
    display: flex;
    gap: 6px;
  }
  .pop .row.end {
    justify-content: flex-end;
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
  .swatches {
    display: flex;
    align-items: center;
    gap: 4px;
  }
  .swatch {
    width: 20px;
    height: 20px;
    border-radius: 50%;
    border: 2px solid rgba(255, 255, 255, 0.15);
    cursor: pointer;
    padding: 0;
  }
  .swatch.on {
    outline: 2px solid var(--border-focus, #3b82f6);
    outline-offset: 2px;
  }
  .custom {
    width: 26px;
    height: 24px;
    padding: 0;
    border: none;
    background: none;
    cursor: pointer;
  }
  .slider {
    display: flex;
    align-items: center;
    gap: 8px;
    color: var(--text-muted, #aaa);
  }
  .slider input[type='range'] {
    width: 140px;
  }
  .num {
    width: 42px;
    font-variant-numeric: tabular-nums;
    color: var(--text-main, #eee);
  }
  .num-input {
    width: 60px;
    padding: 3px 6px;
    background: var(--bg-input, #222);
    color: var(--text-main, #eee);
    border: 1px solid var(--border, #333);
    border-radius: 4px;
    font: inherit;
  }
  .muted {
    color: var(--text-muted, #999);
  }

  .stage {
    position: relative;
    flex: 1;
    min-height: 0;
    overflow: hidden;
    touch-action: none;
    background-color: #111;
    background-image:
      linear-gradient(45deg, #1a1a1a 25%, transparent 25%),
      linear-gradient(-45deg, #1a1a1a 25%, transparent 25%),
      linear-gradient(45deg, transparent 75%, #1a1a1a 75%),
      linear-gradient(-45deg, transparent 75%, #1a1a1a 75%);
    background-size: 20px 20px;
    background-position: 0 0, 0 10px, 10px -10px, -10px 0;
  }
  .layer {
    position: absolute;
    top: 0;
    left: 0;
    transform-origin: 0 0;
    pointer-events: none;
  }
  .layer canvas {
    display: block;
  }
  .photo {
    box-shadow: 0 20px 50px rgba(0, 0, 0, 0.5);
  }
  .marks {
    position: absolute;
    top: 0;
    left: 0;
  }
  .pixelated {
    image-rendering: pixelated;
  }
  .failed {
    position: absolute;
    inset: 0;
    display: flex;
    align-items: center;
    justify-content: center;
    margin: 0;
    color: #aaa;
  }
  .crop {
    position: absolute;
    box-shadow: 0 0 0 100000px rgba(0, 0, 0, 0.55);
    outline: 1px solid rgba(255, 255, 255, 0.9);
    cursor: move;
  }
  .thirds {
    position: absolute;
    inset: 0;
    pointer-events: none;
    background:
      linear-gradient(to right, transparent 33.2%, rgba(255, 255, 255, 0.35) 33.3%, transparent 33.4%, transparent 66.6%, rgba(255, 255, 255, 0.35) 66.7%, transparent 66.8%),
      linear-gradient(to bottom, transparent 33.2%, rgba(255, 255, 255, 0.35) 33.3%, transparent 33.4%, transparent 66.6%, rgba(255, 255, 255, 0.35) 66.7%, transparent 66.8%);
  }
  .handle {
    position: absolute;
    width: 14px;
    height: 14px;
    margin: -7px 0 0 -7px;
    background: #fff;
    border: 1px solid rgba(0, 0, 0, 0.5);
    border-radius: 3px;
  }
  .handle.n { left: 50%; top: 0; cursor: ns-resize; }
  .handle.s { left: 50%; top: 100%; cursor: ns-resize; }
  .handle.e { left: 100%; top: 50%; cursor: ew-resize; }
  .handle.w { left: 0; top: 50%; cursor: ew-resize; }
  .handle.nw { left: 0; top: 0; cursor: nwse-resize; }
  .handle.se { left: 100%; top: 100%; cursor: nwse-resize; }
  .handle.ne { left: 100%; top: 0; cursor: nesw-resize; }
  .handle.sw { left: 0; top: 100%; cursor: nesw-resize; }
  .text-input {
    position: absolute;
    min-width: 40px;
    margin: 0;
    padding: 0;
    border: 1px dashed rgba(59, 130, 246, 0.9);
    background: rgba(0, 0, 0, 0.15);
    outline: none;
    resize: none;
    overflow: hidden;
    line-height: 1.25;
    white-space: pre;
    field-sizing: content;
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
  }
  .notice.bad {
    border-color: #ef4444;
    color: #f87171;
  }
  .status {
    display: flex;
    align-items: center;
    gap: 12px;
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
  .link:hover {
    color: var(--text-main, #eee);
  }
  .warn {
    color: #fbbf24;
  }
  .dot {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: #fbbf24;
  }
</style>
