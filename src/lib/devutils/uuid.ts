// UUID generation (v4 random, v7 time-ordered) and inspection.

function hex(bytes: Uint8Array): string {
  return [...bytes].map((b) => b.toString(16).padStart(2, '0')).join('');
}

function format(h: string): string {
  return `${h.slice(0, 8)}-${h.slice(8, 12)}-${h.slice(12, 16)}-${h.slice(16, 20)}-${h.slice(20)}`;
}

export function uuidV4(): string {
  return crypto.randomUUID();
}

/** v7: the first 48 bits are the Unix time in ms, so they sort by creation time (good for database keys). */
export function uuidV7(now = Date.now()): string {
  const b = crypto.getRandomValues(new Uint8Array(16));
  let t = now;
  for (let i = 5; i >= 0; i--) {
    b[i] = t % 256;
    t = Math.floor(t / 256);
  }
  b[6] = (b[6] & 0x0f) | 0x70; // version 7
  b[8] = (b[8] & 0x3f) | 0x80; // RFC 4122 variant
  return format(hex(b));
}

export function styleUuid(id: string, opts: { upper?: boolean; hyphens?: boolean; braces?: boolean }): string {
  let s = opts.hyphens === false ? id.replace(/-/g, '') : id;
  if (opts.upper) s = s.toUpperCase();
  if (opts.braces) s = `{${s}}`;
  return s;
}

export interface UuidInfo {
  normalized: string;
  version: number;
  variant: string;
  /** For v1, v6 and v7: when it was made. */
  time: Date | null;
}

/** Read a UUID back: its version, and the time inside it if it has one. */
export function inspectUuid(input: string): UuidInfo | null {
  const h = input.trim().replace(/^\{|\}$/g, '').replace(/-/g, '').toLowerCase();
  if (!/^[0-9a-f]{32}$/.test(h)) return null;
  const version = parseInt(h[12], 16);
  const v = parseInt(h[16], 16);
  const variant = v < 8 ? 'NCS (old)' : v < 12 ? 'RFC 4122' : v < 14 ? 'Microsoft (old)' : 'Reserved';
  let time: Date | null = null;
  if (version === 7) {
    time = new Date(parseInt(h.slice(0, 12), 16));
  } else if (version === 1 || version === 6) {
    // 100-ns ticks since 1582-10-15.
    const ticks =
      version === 1
        ? BigInt('0x' + h.slice(13, 16) + h.slice(8, 12) + h.slice(0, 8))
        : BigInt('0x' + h.slice(0, 12) + h.slice(13, 16));
    time = new Date(Number((ticks - 122192928000000000n) / 10000n));
  }
  return { normalized: format(h), version, variant, time };
}
