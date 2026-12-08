// Regex tester logic. Runs inside a Web Worker (regexWorker.ts) so a pattern
// that backtracks forever can be stopped instead of freezing the app.

export interface RegexMatch {
  index: number;
  end: number;
  text: string;
  groups: { name: string; value: string | undefined }[];
}

export interface RegexRequest {
  id: number;
  pattern: string;
  flags: string;
  text: string;
  replacement: string | null;
}

export type RegexResponse =
  | { id: number; ok: true; matches: RegexMatch[]; truncated: boolean; replaced: string | null }
  | { id: number; ok: false; error: string };

export const MAX_MATCHES = 1000;

/**
 * The name of each capturing group, in order (null if unnamed), found by
 * scanning the pattern: "(" that isn't escaped, isn't inside [...], and isn't
 * a (?: (?= (?! (?<= (?<! group.
 */
export function groupNames(pattern: string): (string | null)[] {
  const out: (string | null)[] = [];
  let inClass = false;
  for (let i = 0; i < pattern.length; i++) {
    const c = pattern[i];
    if (c === '\\') {
      i++;
      continue;
    }
    if (inClass) {
      if (c === ']') inClass = false;
      continue;
    }
    if (c === '[') inClass = true;
    else if (c === '(') {
      if (pattern[i + 1] !== '?') out.push(null);
      else {
        const named = /^\?<([A-Za-z_$][\w$]*)>/.exec(pattern.slice(i + 1));
        if (named) out.push(named[1]);
      }
    }
  }
  return out;
}

export function runRegex(req: RegexRequest): RegexResponse {
  let re: RegExp;
  try {
    // Always search globally to list every match; 'g' only changes replace.
    re = new RegExp(req.pattern, req.flags.includes('g') ? req.flags : req.flags + 'g');
  } catch (e) {
    return { id: req.id, ok: false, error: e instanceof Error ? e.message : String(e) };
  }
  const names = groupNames(req.pattern);
  const matches: RegexMatch[] = [];
  let truncated = false;
  for (const m of req.text.matchAll(re)) {
    if (matches.length >= MAX_MATCHES) {
      truncated = true;
      break;
    }
    const groups = m.slice(1).map((value, i) => ({ name: names[i] ? `${i + 1} · ${names[i]}` : String(i + 1), value }));
    matches.push({ index: m.index!, end: m.index! + m[0].length, text: m[0], groups });
  }
  let replaced: string | null = null;
  if (req.replacement !== null) {
    replaced = req.text.replace(new RegExp(req.pattern, req.flags), req.replacement);
  }
  return { id: req.id, ok: true, matches, truncated, replaced };
}
