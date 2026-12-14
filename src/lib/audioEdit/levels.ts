// The sound editor's sums: the volume line, cut parts, and working out where to turn things
// up or down. The same rules as audio_edit.rs, which does the saving.

/** A point on the volume line: decibels at a time on the original file's timeline. */
export type Key = { t: number; db: number };

export type Edits = {
  /** The part kept, in seconds of the original. */
  start: number;
  end: number;
  /** Parts taken out, in seconds of the original. */
  cuts: [number, number][];
  /** The volume line, in time order. */
  keys: Key[];
  /** Decibels added to everything. */
  gain: number;
  /** Seconds, on the saved file's timeline. */
  fadeIn: number;
  fadeOut: number;
};

/** What the Rust side measured: levels of short stretches, from 0 up. */
export type Analysis = {
  duration: number;
  sampleRate: number;
  channels: number;
  bucketsPerSecond: number;
  peaks: Float32Array;
  rms: Float32Array;
};

/** Below this a stretch counts as silence, which evening out leaves alone. */
export const SILENCE_DB = -50;
/** The volume line can go this far up and down. */
export const MAX_DB = 24;
export const MIN_DB = -60;

export const dbToGain = (db: number) => Math.pow(10, db / 20);
export const gainToDb = (g: number) => (g > 0 ? 20 * Math.log10(g) : -Infinity);

/** The 16-bit numbers audio_analyze sends, back to levels. */
export function unpack(base64: string, top: number): Float32Array {
  const bytes = Uint8Array.from(atob(base64), (c) => c.charCodeAt(0));
  const view = new DataView(bytes.buffer);
  const out = new Float32Array(bytes.length >> 1);
  for (let i = 0; i < out.length; i++) out[i] = (view.getUint16(i * 2, true) / 65535) * top;
  return out;
}

export function emptyEdits(duration: number): Edits {
  return { start: 0, end: duration, cuts: [], keys: [], gain: 0, fadeIn: 0, fadeOut: 0 };
}

/** The volume line's decibels at `t`: straight lines between points, flat beyond them. */
export function envelopeDb(keys: Key[], t: number): number {
  if (!keys.length) return 0;
  if (t <= keys[0].t) return keys[0].db;
  const last = keys[keys.length - 1];
  if (t >= last.t) return last.db;
  let lo = 0;
  let hi = keys.length - 1;
  while (hi - lo > 1) {
    const mid = (lo + hi) >> 1;
    if (keys[mid].t <= t) lo = mid;
    else hi = mid;
  }
  const a = keys[lo];
  const b = keys[hi];
  return b.t > a.t ? a.db + ((b.db - a.db) * (t - a.t)) / (b.t - a.t) : b.db;
}

/** The parts kept, in order, without overlaps. */
export function keptParts(e: Edits, duration: number): [number, number][] {
  const start = Math.min(Math.max(e.start, 0), duration);
  const end = Math.min(Math.max(e.end, start), duration);
  const cuts = e.cuts.map(([a, b]) => [Math.min(a, b), Math.max(a, b)] as [number, number]).filter(([a, b]) => b > a);
  cuts.sort((x, y) => x[0] - y[0]);
  const parts: [number, number][] = [];
  let from = start;
  for (const [a, b] of cuts) {
    if (b <= from) continue;
    if (a >= end) break;
    if (a > from) parts.push([from, a]);
    from = Math.max(from, b);
  }
  if (end > from) parts.push([from, end]);
  return parts;
}

export const lengthOf = (parts: [number, number][]) => parts.reduce((sum, [a, b]) => sum + b - a, 0);

/** Where original time `t` lands in the saved file, or null if it's cut out. */
export function toOutput(parts: [number, number][], t: number): number | null {
  let before = 0;
  for (const [a, b] of parts) {
    if (t < a) return null;
    if (t <= b) return before + t - a;
    before += b - a;
  }
  return null;
}

/** Where to go on to from `t` when it's in a cut part: the next kept part, or null at the end. */
export function nextKept(parts: [number, number][], t: number): number | null {
  for (const [a, b] of parts) {
    if (t < a) return a;
    if (t < b) return t;
  }
  return null;
}

/** The fades' multiplier at a time in the saved file. */
export function fadeGain(e: Edits, out: number, length: number): number {
  let g = 1;
  if (e.fadeIn > 0 && out < e.fadeIn) g *= Math.max(0, out / e.fadeIn);
  if (e.fadeOut > 0 && length - out < e.fadeOut) g *= Math.max(0, (length - out) / e.fadeOut);
  return g;
}

/** Everything that changes the level at original time `t`, as a multiplier; 0 when cut. */
export function gainAt(e: Edits, parts: [number, number][], length: number, t: number): number {
  const out = toOutput(parts, t);
  if (out === null) return 0;
  return dbToGain(e.gain + envelopeDb(e.keys, t)) * fadeGain(e, out, length);
}

const sortKeys = (keys: Key[]) => [...keys].sort((a, b) => a.t - b.t);
const clampDb = (db: number) => Math.min(MAX_DB, Math.max(MIN_DB, db));

/** Raises or lowers the line between `a` and `b` by `by` dB, with short ramps at the edges. */
export function shiftRange(keys: Key[], a: number, b: number, by: number, duration: number, ramp = 0.02): Key[] {
  const at = (t: number) => envelopeDb(keys, t);
  const inside = keys.filter((k) => k.t > a && k.t < b).map((k) => ({ t: k.t, db: clampDb(k.db + by) }));
  const outside = keys.filter((k) => k.t < a - ramp || k.t > b + ramp);
  const added: Key[] = [
    { t: a, db: clampDb(at(a) + by) },
    { t: b, db: clampDb(at(b) + by) },
  ];
  if (a - ramp > 0) added.push({ t: a - ramp, db: at(a - ramp) });
  if (b + ramp < duration) added.push({ t: b + ramp, db: at(b + ramp) });
  return tidy(sortKeys([...outside, ...inside, ...added]));
}

/** Drops points that sit on the line between their neighbours anyway. */
export function tidy(keys: Key[], tolerance = 0.05): Key[] {
  if (keys.length < 3) return keys;
  const out = [keys[0]];
  for (let i = 1; i < keys.length - 1; i++) {
    const prev = out[out.length - 1];
    const next = keys[i + 1];
    const k = keys[i];
    const expected = next.t > prev.t ? prev.db + ((next.db - prev.db) * (k.t - prev.t)) / (next.t - prev.t) : next.db;
    if (Math.abs(expected - k.db) > tolerance && k.t > prev.t) out.push(k);
  }
  out.push(keys[keys.length - 1]);
  return out;
}

/** Keeps the fewest points that stay within `tolerance` dB of the line (Ramer–Douglas–Peucker). */
export function simplify(keys: Key[], tolerance: number): Key[] {
  if (keys.length < 3) return keys;
  const keep = new Uint8Array(keys.length);
  keep[0] = keep[keys.length - 1] = 1;
  const stack: [number, number][] = [[0, keys.length - 1]];
  while (stack.length) {
    const [i, j] = stack.pop()!;
    const a = keys[i];
    const b = keys[j];
    let worst = -1;
    let far = tolerance;
    for (let n = i + 1; n < j; n++) {
      const k = keys[n];
      const line = b.t > a.t ? a.db + ((b.db - a.db) * (k.t - a.t)) / (b.t - a.t) : a.db;
      const off = Math.abs(k.db - line);
      if (off > far) {
        far = off;
        worst = n;
      }
    }
    if (worst > 0) {
      keep[worst] = 1;
      stack.push([i, worst], [worst, j]);
    }
  }
  return keys.filter((_, n) => keep[n]);
}

const SILENT = dbToGain(SILENCE_DB);

/**
 * The loudness of a stretch (root mean square), in dB, of the sound as edited so far. Silent
 * moments in it are left out, so a stretch where speech starts isn't counted as quiet speech.
 */
function windowDb(an: Analysis, keys: Key[], from: number, to: number): number {
  const bps = an.bucketsPerSecond;
  const i0 = Math.max(0, Math.floor(from * bps));
  const i1 = Math.min(an.rms.length, Math.max(i0 + 1, Math.ceil(to * bps)));
  let sum = 0;
  let count = 0;
  for (let i = i0; i < i1; i++) {
    const level = an.rms[i] * dbToGain(envelopeDb(keys, (i + 0.5) / bps));
    if (level < SILENT) continue;
    sum += level ** 2;
    count++;
  }
  // Mostly silent is silent.
  return count * 4 < i1 - i0 ? -Infinity : gainToDb(Math.sqrt(sum / count));
}

/**
 * The typical loudness of the part between `a` and `b` as edited so far, in dB: a little above
 * the middle of its non-silent stretches, so neither pauses nor a few loud moments sway it.
 */
export function typicalDb(an: Analysis, keys: Key[], a: number, b: number): number | null {
  const levels: number[] = [];
  const step = Math.max(0.4, (b - a) / 20000);
  for (let t = a; t < b; t += step) {
    const db = windowDb(an, keys, t, Math.min(b, t + 0.4));
    if (db > SILENCE_DB) levels.push(db);
  }
  if (!levels.length) return null;
  levels.sort((x, y) => y - x);
  return levels[Math.floor(levels.length * 0.4)];
}

export type LevelOptions = {
  /** 'even' brings every stretch to `target`; 'tame' only turns down stretches above it. */
  mode: 'even' | 'tame';
  target: number;
  /** The most it turns anything up, in dB ('even' only). */
  maxBoost: number;
  /** How closely the new line follows the sums, in dB. More means fewer points. */
  tolerance?: number;
};

/**
 * Works out a volume line between `a` and `b` that evens the loudness out, on top of the line
 * there is. Silence is left as it is, rather than turned up. Points outside are kept, and the
 * new part joins them with short ramps.
 */
export function level(an: Analysis, keys: Key[], a: number, b: number, opts: LevelOptions): Key[] {
  const tame = opts.mode === 'tame';
  // Short windows catch a shout or a laugh; longer ones follow speech without pumping.
  const size = tame ? 0.15 : 0.5;
  const hop = tame ? 0.05 : 0.1;
  const times: number[] = [];
  const change: (number | null)[] = [];
  for (let t = a; t < b; t += hop) {
    const db = windowDb(an, keys, Math.max(a, t - size / 2), Math.min(b, t + size / 2));
    times.push(t);
    if (tame) change.push(Math.min(0, opts.target - db));
    else change.push(db <= SILENCE_DB ? null : Math.min(opts.maxBoost, Math.max(-36, opts.target - db)));
  }
  if (!times.length) return keys;
  if (change.every((c) => c === null)) return keys;
  // Through silence the change moves gradually from the one before to the one after, so it's
  // already right when the sound starts again, and nothing is heard changing.
  const filled = change.slice();
  for (let i = 0; i < filled.length; i++) {
    if (filled[i] !== null) continue;
    let j = i;
    while (j < filled.length && filled[j] === null) j++;
    const before = i > 0 ? (filled[i - 1] as number) : null;
    const after = j < filled.length ? (filled[j] as number) : null;
    for (let n = i; n < j; n++) {
      const f = (n - i + 1) / (j - i + 1);
      filled[n] = before === null ? after : after === null ? before : before + (after - before) * f;
    }
    i = j - 1;
  }
  const values = filled as number[];

  // Turning down starts a little early and lets go slowly, so loud parts don't poke through.
  let smooth: number[];
  if (tame) {
    const ahead = 2;
    smooth = values.map((_, i) => Math.min(...values.slice(Math.max(0, i - ahead), i + ahead + 1)));
    for (let i = 1; i < smooth.length; i++) smooth[i] = Math.min(smooth[i], smooth[i - 1] + 0.75);
  } else {
    smooth = values.map((_, i) => {
      const near = values.slice(Math.max(0, i - 2), i + 3);
      return near.reduce((s, c) => s + c, 0) / near.length;
    });
  }

  const ramp = Math.min(0.05, (b - a) / 4);
  const fresh: Key[] = times.map((t, i) => ({ t, db: clampDb(envelopeDb(keys, t) + smooth[i]) }));
  const edgeA: Key = { t: a, db: clampDb(envelopeDb(keys, a) + smooth[0]) };
  const edgeB: Key = { t: b, db: clampDb(envelopeDb(keys, b) + smooth[smooth.length - 1]) };
  const middle = simplify([edgeA, ...fresh.filter((k) => k.t > a && k.t < b), edgeB], opts.tolerance ?? 1.5);
  const outside = keys.filter((k) => k.t < a - ramp || k.t > b + ramp);
  if (a - ramp > 0) outside.push({ t: a - ramp, db: envelopeDb(keys, a - ramp) });
  if (b + ramp < an.duration) outside.push({ t: b + ramp, db: envelopeDb(keys, b + ramp) });
  return tidy(sortKeys([...outside, ...middle]));
}

/** The loudest the edited sound gets, as a multiplier (1 is the most a file can hold). */
export function loudestPeak(an: Analysis, e: Edits): number {
  const parts = keptParts(e, an.duration);
  const length = lengthOf(parts);
  let top = 0;
  for (let i = 0; i < an.peaks.length; i++) {
    const t = (i + 0.5) / an.bucketsPerSecond;
    top = Math.max(top, an.peaks[i] * gainAt(e, parts, length, t));
  }
  return top;
}
