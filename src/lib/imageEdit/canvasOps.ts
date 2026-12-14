// The picture editor's changes to the picture itself. Each gives a new canvas and leaves the
// one it was given alone, as undo keeps the old ones.

import { drawMarks, type Mark } from './marks';

export function blank(w: number, h: number) {
  const c = document.createElement('canvas');
  c.width = Math.max(1, Math.round(w));
  c.height = Math.max(1, Math.round(h));
  return c;
}

const context = (c: HTMLCanvasElement) => c.getContext('2d')!;

/** Turned a quarter: clockwise, or the other way. */
export function rotated(src: HTMLCanvasElement, clockwise: boolean) {
  const out = blank(src.height, src.width);
  const ctx = context(out);
  if (clockwise) {
    ctx.translate(out.width, 0);
    ctx.rotate(Math.PI / 2);
  } else {
    ctx.translate(0, out.height);
    ctx.rotate(-Math.PI / 2);
  }
  ctx.drawImage(src, 0, 0);
  return out;
}

/** Mirrored left to right, or top to bottom. */
export function flipped(src: HTMLCanvasElement, horizontal: boolean) {
  const out = blank(src.width, src.height);
  const ctx = context(out);
  if (horizontal) {
    ctx.translate(out.width, 0);
    ctx.scale(-1, 1);
  } else {
    ctx.translate(0, out.height);
    ctx.scale(1, -1);
  }
  ctx.drawImage(src, 0, 0);
  return out;
}

export function cropped(src: HTMLCanvasElement, x: number, y: number, w: number, h: number) {
  const out = blank(w, h);
  context(out).drawImage(src, -x, -y);
  return out;
}

/**
 * Resized smoothly. Making it much smaller is done by halves, as one big step skips
 * pixels and looks rough.
 */
export function resized(src: HTMLCanvasElement, w: number, h: number) {
  let current = src;
  while (current.width / 2 >= w && current.height / 2 >= h) {
    const half = blank(current.width / 2, current.height / 2);
    const ctx = context(half);
    ctx.imageSmoothingQuality = 'high';
    ctx.drawImage(current, 0, 0, half.width, half.height);
    current = half;
  }
  const out = blank(w, h);
  const ctx = context(out);
  ctx.imageSmoothingQuality = 'high';
  ctx.drawImage(current, 0, 0, out.width, out.height);
  return out;
}

export type Format = 'png' | 'jpeg' | 'webp';

/** The finished picture: the changes, the brightness and such, and the marks over it. */
export function render(base: HTMLCanvasElement, filter: string, marks: Mark[], format: Format) {
  const out = blank(base.width, base.height);
  const ctx = context(out);
  // JPEG can't be see-through, and would turn those parts black.
  if (format === 'jpeg') {
    ctx.fillStyle = '#fff';
    ctx.fillRect(0, 0, out.width, out.height);
  }
  ctx.filter = filter;
  ctx.drawImage(base, 0, 0);
  ctx.filter = 'none';
  drawMarks(ctx, marks, base, filter);
  return out;
}

/** The picture as a file's bytes, in base64. */
export async function encode(canvas: HTMLCanvasElement, format: Format, quality: number): Promise<string> {
  const blob = await new Promise<Blob | null>((resolve) => canvas.toBlob(resolve, `image/${format}`, quality));
  if (!blob) throw new Error('The picture could not be made into a file. It may be too big.');
  const url = await new Promise<string>((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(reader.result as string);
    reader.onerror = () => reject(reader.error);
    reader.readAsDataURL(blob);
  });
  return url.slice(url.indexOf(',') + 1);
}
