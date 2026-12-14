// Splits a log line into the parts the Log Viewer shows differently: the time at its start,
// the word that gives its level, paths to files and folders, web addresses, and what was
// searched for.

export type PartKind = 'plain' | 'time' | 'level' | 'path' | 'url' | 'number' | 'string';

export interface Part {
  text: string;
  kind: PartKind;
  /** For a path: what it points to, and the line and column in it, if it says. */
  path?: string;
  line?: number;
  column?: number;
  /** Whether it's part of what was searched for. */
  found?: boolean;
}

const TIME = /^\s*\[?(?:\d{4}-\d{2}-\d{2}[T ]\d{2}:\d{2}(?::\d{2})?(?:[.,]\d+)?(?:Z|[+-]\d{2}:?\d{2})?|\d{2}:\d{2}:\d{2}(?:[.,]\d+)?|[A-Z][a-z]{2} +\d{1,2} \d{2}:\d{2}:\d{2})\]?/;

const LEVEL_WORDS: Record<number, string[]> = {
  6: ['fatal', 'critical', 'crit', 'panic', 'emerg', 'emergency', 'alert'],
  5: ['error', 'err', 'severe', 'fail', 'failure'],
  4: ['warn', 'warning'],
  3: ['info', 'notice', 'information'],
  2: ['debug', 'dbg', 'fine'],
  1: ['trace', 'verbose', 'finer', 'finest'],
};

// Paths: Windows ones (C:\x or \\server\share), ones starting ./ or ../ or ~/, Unix ones
// with at least two parts, and relative ones like src/app.ts that end in a file name, each
// with a line (and column) after them in the ways compilers and runtimes write it.
const PATH = new RegExp(
  [
    String.raw`(?:[A-Za-z]:[\\/]|\\\\[\w.$-]+\\)[^\s"'<>|*?:()\[\]]*(?:[^\s"'<>|*?:()\[\].,;])?`,
    String.raw`(?:\.{1,2}|~)[\\/][^\s"'<>|*?:()\[\]]+`,
    String.raw`(?<![\w.])\/(?:[\w.@+-]+\/)+[\w.@+-]+`,
    String.raw`(?<![\w./\\:-])(?:[\w.@+-]+[\\/])+[\w@+-]+\.[A-Za-z][\w]{0,7}\b`,
  ].join('|'),
  'g',
);
/** What can follow a path to say where in it: ":12", ":12:5", "(12,5)" or ", line 12". */
const WHERE = /^(?::(\d+)(?::(\d+))?|\((\d+)(?:,\s*(\d+))?\)|"?,\s*line\s+(\d+))/;
const URL = /\bhttps?:\/\/[^\s"'<>]+[^\s"'<>.,;:)\]]/g;

/** Where a part starts and ends, before they're put in order. */
type Span = { from: number; to: number; part: Omit<Part, 'text'> };

function levelSpan(text: string, level: number, after: number): Span | null {
  const words = LEVEL_WORDS[level];
  if (!words) return null;
  const re = new RegExp(String.raw`\b(${words.join('|')})\b`, 'gi');
  re.lastIndex = after;
  const head = text.slice(0, 300);
  for (let m = re.exec(head); m; m = re.exec(head)) {
    const word = m[0];
    const before = head[m.index - 1] ?? ' ';
    const next = head[m.index + word.length] ?? ' ';
    if (word === word.toUpperCase() || '[<(="|\''.includes(before) || ':]>)|'.includes(next)) {
      return { from: m.index, to: m.index + word.length, part: { kind: 'level' } };
    }
  }
  return null;
}

/** The parts of a line, in order, covering all of it. */
export function lineParts(text: string, level: number, search: RegExp | null = null): Part[] {
  const spans: Span[] = [];

  const time = TIME.exec(text);
  const timeEnd = time ? time[0].length : 0;
  if (time) spans.push({ from: time[0].length - time[0].trimStart().length, to: timeEnd, part: { kind: 'time' } });

  const lvl = levelSpan(text, level, timeEnd);
  if (lvl) spans.push(lvl);

  URL.lastIndex = 0;
  for (let m = URL.exec(text); m; m = URL.exec(text)) {
    spans.push({ from: m.index, to: m.index + m[0].length, part: { kind: 'url', path: m[0] } });
  }

  PATH.lastIndex = 0;
  for (let m = PATH.exec(text); m; m = PATH.exec(text)) {
    let path = m[0].replace(/[.,;:]+$/, '');
    const from = m.index;
    let to = from + path.length;
    if (spans.some((s) => s.from < to && from < s.to)) continue;
    // A line and column written straight after it belong to it.
    const where = WHERE.exec(text.slice(to));
    let line: number | undefined;
    let column: number | undefined;
    if (where) {
      line = Number(where[1] ?? where[3] ?? where[5]);
      column = where[2] ?? where[4] ? Number(where[2] ?? where[4]) : undefined;
      if (!where[5]) to += where[0].length;
    }
    // "C:\x\y.py:12" is matched with the colon as part of the path by the Windows rule.
    const tail = /:(\d+)(?::(\d+))?$/.exec(path);
    if (tail && !line) {
      line = Number(tail[1]);
      column = tail[2] ? Number(tail[2]) : undefined;
      path = path.slice(0, tail.index);
    }
    spans.push({ from, to, part: { kind: 'path', path, line, column } });
  }

  spans.sort((a, b) => a.from - b.from);
  const parts: Part[] = [];
  let at = 0;
  for (const span of spans) {
    if (span.from < at) continue;
    if (span.from > at) parts.push({ text: text.slice(at, span.from), kind: 'plain' });
    parts.push({ ...span.part, text: text.slice(span.from, span.to) });
    at = span.to;
  }
  if (at < text.length) parts.push({ text: text.slice(at), kind: 'plain' });

  return search ? markFound(parts, search) : parts;
}

/** Splits the parts where what was searched for starts and ends. */
function markFound(parts: Part[], search: RegExp): Part[] {
  const text = parts.map((p) => p.text).join('');
  const found: [number, number][] = [];
  const re = new RegExp(search.source, search.flags.includes('g') ? search.flags : search.flags + 'g');
  for (let m = re.exec(text); m; m = re.exec(text)) {
    if (m[0].length === 0) {
      re.lastIndex++;
      continue;
    }
    found.push([m.index, m.index + m[0].length]);
    if (found.length > 200) break;
  }
  if (!found.length) return parts;
  const out: Part[] = [];
  let offset = 0;
  for (const part of parts) {
    const start = offset;
    const end = offset + part.text.length;
    let at = start;
    for (const [a, b] of found) {
      if (b <= at || a >= end) continue;
      const from = Math.max(a, at);
      const to = Math.min(b, end);
      if (from > at) out.push({ ...part, text: text.slice(at, from) });
      out.push({ ...part, text: text.slice(from, to), found: true });
      at = to;
    }
    if (at < end) out.push({ ...part, text: text.slice(at, end) });
    offset = end;
  }
  return out;
}

/** What was typed in the search box as a pattern, or null if there's nothing or it doesn't work. */
export function searchPattern(query: string, regex: boolean, matchCase: boolean): RegExp | null {
  if (!query) return null;
  try {
    return new RegExp(regex ? query : query.replace(/[.*+?^${}()|[\]\\]/g, '\\$&'), matchCase ? 'g' : 'gi');
  } catch {
    return null;
  }
}
