/** Matches GitDiff in src-tauri/src/git.rs. */
export type Diff = { text: string; binary: boolean; truncated: boolean };

export type DiffLine = {
  kind: 'add' | 'del' | 'ctx' | 'hunk' | 'meta' | 'note';
  text: string;
  old?: number;
  new?: number;
};

export function parseDiff(text: string): DiffLine[] {
  const out: DiffLine[] = [];
  if (!text) return out;
  const lines = text.split('\n');
  if (lines[lines.length - 1] === '') lines.pop();
  // Merge conflicts produce a "combined" diff with two prefix columns.
  const combined = text.startsWith('diff --cc');
  let inHunk = false;
  let oldNo = 0;
  let newNo = 0;
  for (const raw of lines) {
    const line = raw.endsWith('\r') ? raw.slice(0, -1) : raw;
    if (line.startsWith('@@')) {
      inHunk = true;
      const m = /-(\d+)(?:,\d+)?.*?\+(\d+)/.exec(line);
      if (m) {
        oldNo = Number(m[1]);
        newNo = Number(m[2]);
      }
      out.push({ kind: 'hunk', text: line });
      continue;
    }
    if (!inHunk) {
      if (/^(new file mode|deleted file mode|rename from|rename to|old mode|new mode)/.test(line)) {
        out.push({ kind: 'meta', text: line });
      }
      continue;
    }
    if (line.startsWith('\\')) {
      out.push({ kind: 'note', text: line.slice(2) });
      continue;
    }
    if (combined) {
      const prefix = line.slice(0, 2);
      const kind = prefix.includes('+') ? 'add' : prefix.includes('-') ? 'del' : 'ctx';
      out.push({ kind, text: line.slice(2) });
      continue;
    }
    const c = line[0];
    const body = line.slice(1);
    if (c === '+') out.push({ kind: 'add', text: body, new: newNo++ });
    else if (c === '-') out.push({ kind: 'del', text: body, old: oldNo++ });
    else out.push({ kind: 'ctx', text: body, old: oldNo++, new: newNo++ });
  }
  return out;
}
