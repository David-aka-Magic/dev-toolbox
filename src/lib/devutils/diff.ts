// Text diff: Myers' algorithm (what Git uses) on lines, then on words inside
// lines that changed, so you can see exactly what changed in a line.

export type Op = 'same' | 'del' | 'add';

/** Shortest edit script between a and b, as runs of same/del/add. */
export function myers<T>(a: T[], b: T[], eq: (x: T, y: T) => boolean = (x, y) => x === y, maxD = 4000): { op: Op; a: number; b: number }[] | null {
  const n = a.length;
  const m = b.length;
  const max = n + m;
  const off = max + 1;
  let v = new Int32Array(2 * max + 3);
  const trace: Int32Array[] = [];
  let found = false;
  for (let d = 0; d <= Math.min(max, maxD); d++) {
    trace.push(v.slice());
    for (let k = -d; k <= d; k += 2) {
      let x = k === -d || (k !== d && v[off + k - 1] < v[off + k + 1]) ? v[off + k + 1] : v[off + k - 1] + 1;
      let y = x - k;
      while (x < n && y < m && eq(a[x], b[y])) {
        x++;
        y++;
      }
      v[off + k] = x;
      if (x >= n && y >= m) {
        found = true;
        break;
      }
    }
    if (found) break;
  }
  if (!found) return null;

  // Walk back through the saved states to recover the path.
  const out: { op: Op; a: number; b: number }[] = [];
  let x = n;
  let y = m;
  for (let d = trace.length - 1; d >= 0; d--) {
    const vd = trace[d];
    const k = x - y;
    const prevK = k === -d || (k !== d && vd[off + k - 1] < vd[off + k + 1]) ? k + 1 : k - 1;
    const prevX = vd[off + prevK];
    const prevY = prevX - prevK;
    while (x > prevX && y > prevY) {
      out.push({ op: 'same', a: --x, b: --y });
    }
    if (d > 0) {
      if (x === prevX) out.push({ op: 'add', a: x, b: --y });
      else out.push({ op: 'del', a: --x, b: y });
    }
  }
  return out.reverse();
}

export interface Piece {
  text: string;
  changed: boolean;
}

export interface DiffLine {
  op: Op;
  /** 1-based line numbers on each side (null where the line doesn't exist). */
  left: number | null;
  right: number | null;
  text: string;
  /** For a changed line paired with its counterpart: which words differ. */
  pieces?: Piece[];
}

export interface DiffResult {
  lines: DiffLine[];
  added: number;
  removed: number;
  /** The texts were too different to compare in reasonable time. */
  tooBig: boolean;
}

const tokenize = (s: string) => s.match(/\w+|\s+|[^\w\s]/g) ?? [];

function wordPieces(from: string, to: string): [Piece[], Piece[]] | null {
  if (from.length + to.length > 4000) return null;
  const a = tokenize(from);
  const b = tokenize(to);
  const ops = myers(a, b, undefined, 400);
  if (!ops) return null;
  const left: Piece[] = [];
  const right: Piece[] = [];
  const push = (list: Piece[], text: string, changed: boolean) => {
    const last = list[list.length - 1];
    if (last && last.changed === changed) last.text += text;
    else list.push({ text, changed });
  };
  for (const o of ops) {
    if (o.op === 'same') {
      push(left, a[o.a], false);
      push(right, b[o.b], false);
    } else if (o.op === 'del') push(left, a[o.a], true);
    else push(right, b[o.b], true);
  }
  return [left, right];
}

export function diffText(before: string, after: string, opts: { ignoreWhitespace?: boolean; ignoreCase?: boolean } = {}): DiffResult {
  const a = before.split(/\r?\n/);
  const b = after.split(/\r?\n/);
  const norm = (s: string) => {
    let t = opts.ignoreWhitespace ? s.trim().replace(/\s+/g, ' ') : s;
    if (opts.ignoreCase) t = t.toLowerCase();
    return t;
  };
  const na = a.map(norm);
  const nb = b.map(norm);
  const ops = myers(na, nb);
  if (!ops) return { lines: [], added: 0, removed: 0, tooBig: true };

  const lines: DiffLine[] = [];
  let added = 0;
  let removed = 0;
  for (let i = 0; i < ops.length; ) {
    if (ops[i].op === 'same') {
      lines.push({ op: 'same', left: ops[i].a + 1, right: ops[i].b + 1, text: b[ops[i].b] });
      i++;
      continue;
    }
    // A block of deletions followed by additions: pair them up line by line
    // so the words that changed inside each line can be marked.
    const dels: number[] = [];
    const adds: number[] = [];
    while (i < ops.length && ops[i].op !== 'same') {
      if (ops[i].op === 'del') dels.push(ops[i].a);
      else adds.push(ops[i].b);
      i++;
    }
    removed += dels.length;
    added += adds.length;
    const pairs = Math.min(dels.length, adds.length);
    const delLines: DiffLine[] = dels.map((ai) => ({ op: 'del', left: ai + 1, right: null, text: a[ai] }));
    const addLines: DiffLine[] = adds.map((bi) => ({ op: 'add', left: null, right: bi + 1, text: b[bi] }));
    for (let p = 0; p < pairs; p++) {
      const w = wordPieces(delLines[p].text, addLines[p].text);
      if (w) {
        delLines[p].pieces = w[0];
        addLines[p].pieces = w[1];
      }
    }
    lines.push(...delLines, ...addLines);
  }
  return { lines, added, removed, tooBig: false };
}
