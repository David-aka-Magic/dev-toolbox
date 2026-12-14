// What's drawn over a picture in the picture editor: lines, arrows, boxes, text and blurred
// areas. They're kept as shapes, not pixels, so they can be moved, changed and deleted until
// the picture is saved, and turning, flipping, cropping or resizing the picture moves them
// along with it. All of it is in the picture's own pixels.

export type Mark =
  | { id: number; kind: 'pen'; points: number[]; color: string; width: number }
  | { id: number; kind: 'arrow'; x1: number; y1: number; x2: number; y2: number; color: string; width: number }
  | { id: number; kind: 'rect' | 'ellipse'; x: number; y: number; w: number; h: number; color: string; width: number }
  | { id: number; kind: 'text'; x: number; y: number; text: string; color: string; size: number }
  | { id: number; kind: 'blur'; x: number; y: number; w: number; h: number; strength: number };

export type MarkKind = Mark['kind'];

let lastId = 0;
export const newId = () => ++lastId;

export const FONT = '"Segoe UI", system-ui, sans-serif';
const LINE_HEIGHT = 1.25;

export const textFont = (size: number) => `600 ${size}px ${FONT}`;

/** A box with its width and height made positive. */
export function normal(b: { x: number; y: number; w: number; h: number }) {
  return {
    x: Math.min(b.x, b.x + b.w),
    y: Math.min(b.y, b.y + b.h),
    w: Math.abs(b.w),
    h: Math.abs(b.h),
  };
}

let measurer: CanvasRenderingContext2D | null = null;

/** The box a text mark takes up. */
export function textBox(m: Extract<Mark, { kind: 'text' }>) {
  measurer ??= document.createElement('canvas').getContext('2d');
  const lines = m.text.split('\n');
  let w = 0;
  if (measurer) {
    measurer.font = textFont(m.size);
    for (const line of lines) w = Math.max(w, measurer.measureText(line).width);
  }
  return { x: m.x, y: m.y, w, h: lines.length * m.size * LINE_HEIGHT };
}

/** The box around a mark, for selecting and outlining it. */
export function boundsOf(m: Mark) {
  switch (m.kind) {
    case 'pen': {
      let x1 = Infinity, y1 = Infinity, x2 = -Infinity, y2 = -Infinity;
      for (let i = 0; i < m.points.length; i += 2) {
        x1 = Math.min(x1, m.points[i]);
        x2 = Math.max(x2, m.points[i]);
        y1 = Math.min(y1, m.points[i + 1]);
        y2 = Math.max(y2, m.points[i + 1]);
      }
      const pad = m.width / 2;
      return { x: x1 - pad, y: y1 - pad, w: x2 - x1 + m.width, h: y2 - y1 + m.width };
    }
    case 'arrow': {
      const pad = headLength(m.width);
      return { x: Math.min(m.x1, m.x2) - pad, y: Math.min(m.y1, m.y2) - pad, w: Math.abs(m.x2 - m.x1) + pad * 2, h: Math.abs(m.y2 - m.y1) + pad * 2 };
    }
    case 'text':
      return textBox(m);
    default:
      return normal(m);
  }
}

const headLength = (width: number) => Math.max(width * 4.5, 14);

function drawArrow(ctx: CanvasRenderingContext2D, m: Extract<Mark, { kind: 'arrow' }>) {
  const angle = Math.atan2(m.y2 - m.y1, m.x2 - m.x1);
  const length = Math.hypot(m.x2 - m.x1, m.y2 - m.y1);
  const head = Math.min(headLength(m.width), length);
  // The line stops where the head starts, so its square end doesn't poke out of the tip.
  const bx = m.x2 - Math.cos(angle) * head * 0.8;
  const by = m.y2 - Math.sin(angle) * head * 0.8;
  ctx.strokeStyle = m.color;
  ctx.fillStyle = m.color;
  ctx.lineWidth = m.width;
  ctx.lineCap = 'round';
  ctx.beginPath();
  ctx.moveTo(m.x1, m.y1);
  ctx.lineTo(bx, by);
  ctx.stroke();
  const spread = Math.PI / 7;
  ctx.beginPath();
  ctx.moveTo(m.x2, m.y2);
  ctx.lineTo(m.x2 - Math.cos(angle - spread) * head, m.y2 - Math.sin(angle - spread) * head);
  ctx.lineTo(m.x2 - Math.cos(angle + spread) * head, m.y2 - Math.sin(angle + spread) * head);
  ctx.closePath();
  ctx.fill();
}

/**
 * Draws the marks, in order. Blurred areas are drawn from `photo`, the picture as it is
 * under the marks, with `filter` (the brightness and such) so that they match it.
 */
export function drawMarks(ctx: CanvasRenderingContext2D, marks: Mark[], photo: CanvasImageSource & { width: number; height: number }, filter: string) {
  for (const m of marks) {
    ctx.save();
    switch (m.kind) {
      case 'pen': {
        ctx.strokeStyle = m.color;
        ctx.fillStyle = m.color;
        ctx.lineWidth = m.width;
        ctx.lineCap = 'round';
        ctx.lineJoin = 'round';
        const p = m.points;
        if (p.length <= 2) {
          ctx.beginPath();
          ctx.arc(p[0], p[1], m.width / 2, 0, Math.PI * 2);
          ctx.fill();
          break;
        }
        ctx.beginPath();
        ctx.moveTo(p[0], p[1]);
        // Smoothed through the middles of the points.
        for (let i = 2; i < p.length - 2; i += 2) {
          ctx.quadraticCurveTo(p[i], p[i + 1], (p[i] + p[i + 2]) / 2, (p[i + 1] + p[i + 3]) / 2);
        }
        ctx.lineTo(p[p.length - 2], p[p.length - 1]);
        ctx.stroke();
        break;
      }
      case 'arrow':
        drawArrow(ctx, m);
        break;
      case 'rect': {
        const b = normal(m);
        ctx.strokeStyle = m.color;
        ctx.lineWidth = m.width;
        ctx.lineJoin = 'round';
        ctx.strokeRect(b.x, b.y, b.w, b.h);
        break;
      }
      case 'ellipse': {
        const b = normal(m);
        ctx.strokeStyle = m.color;
        ctx.lineWidth = m.width;
        ctx.beginPath();
        ctx.ellipse(b.x + b.w / 2, b.y + b.h / 2, b.w / 2, b.h / 2, 0, 0, Math.PI * 2);
        ctx.stroke();
        break;
      }
      case 'text': {
        ctx.font = textFont(m.size);
        ctx.textBaseline = 'top';
        ctx.fillStyle = m.color;
        // A thin dark edge keeps it readable on any background.
        ctx.strokeStyle = 'rgba(0,0,0,0.45)';
        ctx.lineWidth = Math.max(1, m.size / 14);
        ctx.lineJoin = 'round';
        m.text.split('\n').forEach((line, i) => {
          const y = m.y + i * m.size * LINE_HEIGHT;
          ctx.strokeText(line, m.x, y);
          ctx.fillText(line, m.x, y);
        });
        break;
      }
      case 'blur': {
        const b = normal(m);
        const x = Math.max(0, Math.floor(b.x));
        const y = Math.max(0, Math.floor(b.y));
        const w = Math.min(photo.width, Math.ceil(b.x + b.w)) - x;
        const h = Math.min(photo.height, Math.ceil(b.y + b.h)) - y;
        if (w <= 0 || h <= 0) break;
        // Only what's inside the box is blurred, with its edges stretched out around it, so
        // nothing sharp from under it or next to it can show through at the edges.
        const pad = Math.ceil(m.strength * 3);
        const padded = edgeExtended(photo, x, y, w, h, pad);
        ctx.beginPath();
        ctx.rect(x, y, w, h);
        ctx.clip();
        ctx.filter = `${filter === 'none' ? '' : filter + ' '}blur(${m.strength}px)`;
        ctx.drawImage(padded, x - pad, y - pad);
        break;
      }
    }
    ctx.restore();
  }
}

/** A part of the picture with a border of `pad` around it, made by stretching its edge pixels. */
function edgeExtended(photo: CanvasImageSource, x: number, y: number, w: number, h: number, pad: number) {
  const out = document.createElement('canvas');
  out.width = w + pad * 2;
  out.height = h + pad * 2;
  const c = out.getContext('2d')!;
  c.imageSmoothingEnabled = false;
  c.drawImage(photo, x, y, w, h, pad, pad, w, h);
  // Sides, then corners: each is the outermost row or column of pixels, stretched.
  c.drawImage(out, pad, pad, w, 1, pad, 0, w, pad);
  c.drawImage(out, pad, pad + h - 1, w, 1, pad, pad + h, w, pad);
  c.drawImage(out, pad, 0, 1, h + pad * 2, 0, 0, pad, h + pad * 2);
  c.drawImage(out, pad + w - 1, 0, 1, h + pad * 2, pad + w, 0, pad, h + pad * 2);
  return out;
}

function nearSegment(px: number, py: number, x1: number, y1: number, x2: number, y2: number) {
  const dx = x2 - x1;
  const dy = y2 - y1;
  const t = dx || dy ? Math.max(0, Math.min(1, ((px - x1) * dx + (py - y1) * dy) / (dx * dx + dy * dy))) : 0;
  return Math.hypot(px - (x1 + t * dx), py - (y1 + t * dy));
}

/** The topmost mark at a point, within `slack` of it. */
export function markAt(marks: Mark[], x: number, y: number, slack: number): Mark | null {
  for (let i = marks.length - 1; i >= 0; i--) {
    const m = marks[i];
    switch (m.kind) {
      case 'pen': {
        const p = m.points;
        const reach = m.width / 2 + slack;
        if (p.length <= 2 && Math.hypot(x - p[0], y - p[1]) <= reach) return m;
        for (let j = 0; j < p.length - 2; j += 2) if (nearSegment(x, y, p[j], p[j + 1], p[j + 2], p[j + 3]) <= reach) return m;
        break;
      }
      case 'arrow':
        if (nearSegment(x, y, m.x1, m.y1, m.x2, m.y2) <= m.width / 2 + slack + 4) return m;
        break;
      case 'rect':
      case 'ellipse': {
        // Boxes and circles are only outlines, so only their edge picks them, not their middle.
        const b = normal(m);
        const reach = m.width / 2 + slack;
        const inside = x >= b.x - reach && x <= b.x + b.w + reach && y >= b.y - reach && y <= b.y + b.h + reach;
        if (!inside) break;
        if (m.kind === 'rect') {
          const inner = x > b.x + reach && x < b.x + b.w - reach && y > b.y + reach && y < b.y + b.h - reach;
          if (!inner) return m;
        } else {
          const rx = b.w / 2;
          const ry = b.h / 2;
          const d = Math.hypot((x - b.x - rx) / Math.max(rx, 1), (y - b.y - ry) / Math.max(ry, 1));
          if (Math.abs(d - 1) * Math.min(rx, ry) <= reach) return m;
        }
        break;
      }
      default: {
        const b = boundsOf(m);
        if (x >= b.x - slack && x <= b.x + b.w + slack && y >= b.y - slack && y <= b.y + b.h + slack) return m;
      }
    }
  }
  return null;
}

/** A mark moved by dx, dy. */
export function moved(m: Mark, dx: number, dy: number): Mark {
  switch (m.kind) {
    case 'pen':
      return { ...m, points: m.points.map((v, i) => v + (i % 2 ? dy : dx)) };
    case 'arrow':
      return { ...m, x1: m.x1 + dx, y1: m.y1 + dy, x2: m.x2 + dx, y2: m.y2 + dy };
    default:
      return { ...m, x: m.x + dx, y: m.y + dy };
  }
}

/** How a point moves when the picture is turned, flipped, cropped or resized. */
export type PointMap = (x: number, y: number) => [number, number];

/**
 * A mark moved along with the picture. `scale` is how much bigger things get, for line
 * widths and text. Text stays upright, at the corner that's still top-left.
 */
export function mapped(m: Mark, map: PointMap, scale = 1): Mark {
  switch (m.kind) {
    case 'pen': {
      const points: number[] = [];
      for (let i = 0; i < m.points.length; i += 2) points.push(...map(m.points[i], m.points[i + 1]));
      return { ...m, points, width: m.width * scale };
    }
    case 'arrow': {
      const [x1, y1] = map(m.x1, m.y1);
      const [x2, y2] = map(m.x2, m.y2);
      return { ...m, x1, y1, x2, y2, width: m.width * scale };
    }
    case 'text': {
      const b = textBox(m);
      const corners = [map(b.x, b.y), map(b.x + b.w, b.y), map(b.x, b.y + b.h), map(b.x + b.w, b.y + b.h)];
      return { ...m, x: Math.min(...corners.map((c) => c[0])), y: Math.min(...corners.map((c) => c[1])), size: m.size * scale };
    }
    default: {
      const b = normal(m);
      const [ax, ay] = map(b.x, b.y);
      const [bx, by] = map(b.x + b.w, b.y + b.h);
      const box = { x: Math.min(ax, bx), y: Math.min(ay, by), w: Math.abs(bx - ax), h: Math.abs(by - ay) };
      return m.kind === 'blur' ? { ...m, ...box, strength: m.strength * scale } : { ...m, ...box, width: m.width * scale };
    }
  }
}

/** The CSS filter for the brightness, contrast and saturation, or "none". */
export function adjustFilter(a: { brightness: number; contrast: number; saturation: number }) {
  if (a.brightness === 100 && a.contrast === 100 && a.saturation === 100) return 'none';
  return `brightness(${a.brightness}%) contrast(${a.contrast}%) saturate(${a.saturation}%)`;
}
