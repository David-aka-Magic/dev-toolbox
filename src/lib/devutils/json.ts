// JSON formatter / validator. Pure functions (no Svelte), so they can be tested on their own.

export type Indent = 2 | 4 | 'tab';

export type JsonResult =
  | { ok: true; output: string; value: unknown }
  | { ok: false; error: string; line: number | null; column: number | null };

/**
 * Remove // and /* *\/ comments and trailing commas (JSONC, as in tsconfig.json
 * or VS Code settings), leaving strings alone.
 */
export function stripJsonc(text: string): string {
  let out = '';
  let i = 0;
  const n = text.length;
  while (i < n) {
    const c = text[i];
    if (c === '"') {
      // Copy the whole string, escapes included.
      let j = i + 1;
      while (j < n && text[j] !== '"') j += text[j] === '\\' ? 2 : 1;
      out += text.slice(i, j + 1);
      i = j + 1;
    } else if (c === '/' && text[i + 1] === '/') {
      while (i < n && text[i] !== '\n') i++;
    } else if (c === '/' && text[i + 1] === '*') {
      const end = text.indexOf('*/', i + 2);
      // Keep line breaks so error line numbers still match the original.
      const chunk = end < 0 ? text.slice(i) : text.slice(i, end + 2);
      out += chunk.replace(/[^\n]/g, ' ');
      i = end < 0 ? n : end + 2;
    } else if (c === ',') {
      // Trailing comma: the next non-space, non-comment character closes.
      let j = i + 1;
      while (j < n) {
        if (/\s/.test(text[j])) j++;
        else if (text[j] === '/' && text[j + 1] === '/') while (j < n && text[j] !== '\n') j++;
        else if (text[j] === '/' && text[j + 1] === '*') {
          const end = text.indexOf('*/', j + 2);
          j = end < 0 ? n : end + 2;
        } else break;
      }
      if (text[j] === '}' || text[j] === ']') out += ' ';
      else out += c;
      i++;
    } else {
      out += c;
      i++;
    }
  }
  return out;
}

/**
 * Find where and why JSON is invalid. Newer browsers' JSON.parse errors no
 * longer say where ("Unexpected token '}'"), so after a failed parse this
 * walks the text itself. Returns null if it finds nothing wrong.
 */
export function findJsonError(text: string): { message: string; offset: number } | null {
  let i = 0;
  const n = text.length;
  class Fail extends Error {
    msg: string;
    at: number;
    constructor(msg: string, at: number) {
      super(msg);
      this.msg = msg;
      this.at = at;
    }
  }
  const ws = () => {
    while (i < n && ' \t\r\n'.includes(text[i])) i++;
  };
  const show = (c: string | undefined) => (c === undefined ? 'the end of the text' : c === '\n' ? 'a line break' : `“${c}”`);
  const expect = (what: string) => {
    throw new Fail(`Expected ${what} but found ${show(text[i])}.`, i);
  };
  const str = () => {
    const start = i++;
    while (i < n && text[i] !== '"') {
      if (text[i] === '\n') throw new Fail('Strings can’t contain line breaks (use \\n).', i);
      if (text[i] === '\\') {
        const e = text[i + 1];
        if (e === 'u') {
          if (!/^[0-9a-fA-F]{4}$/.test(text.slice(i + 2, i + 6))) throw new Fail('“\\u” must be followed by 4 hex digits.', i);
          i += 6;
          continue;
        }
        if (e === undefined || !'"\\/bfnrt'.includes(e)) throw new Fail(`“\\${e ?? ''}” isn’t a valid escape.`, i);
        i += 2;
        continue;
      }
      i++;
    }
    if (i >= n) throw new Fail('This string is never closed with ".', start);
    i++;
  };
  const value = (): void => {
    ws();
    const c = text[i];
    if (c === '{') {
      i++;
      ws();
      if (text[i] === '}') {
        i++;
        return;
      }
      for (;;) {
        ws();
        if (text[i] === '}') throw new Fail('Trailing comma before “}” (allowed only with “Allow comments”).', i);
        if (text[i] === "'") throw new Fail('Keys need double quotes, not single quotes.', i);
        if (text[i] !== '"') expect('a "key" in double quotes');
        str();
        ws();
        if (text[i] !== ':') expect('“:” after the key');
        i++;
        value();
        ws();
        if (text[i] === ',') {
          i++;
          continue;
        }
        if (text[i] === '}') {
          i++;
          return;
        }
        expect('“,” or “}”');
      }
    }
    if (c === '[') {
      i++;
      ws();
      if (text[i] === ']') {
        i++;
        return;
      }
      for (;;) {
        ws();
        if (text[i] === ']') throw new Fail('Trailing comma before “]” (allowed only with “Allow comments”).', i);
        value();
        ws();
        if (text[i] === ',') {
          i++;
          continue;
        }
        if (text[i] === ']') {
          i++;
          return;
        }
        expect('“,” or “]”');
      }
    }
    if (c === '"') return str();
    if (c === "'") throw new Fail('Strings need double quotes, not single quotes.', i);
    const num = /^-?(0|[1-9]\d*)(\.\d+)?([eE][+-]?\d+)?/.exec(text.slice(i));
    if (num && num[0] !== '-') {
      i += num[0].length;
      return;
    }
    for (const word of ['true', 'false', 'null']) {
      if (text.startsWith(word, i)) {
        i += word.length;
        return;
      }
    }
    if (c === '/' && (text[i + 1] === '/' || text[i + 1] === '*')) throw new Fail('Comments aren’t allowed in JSON (turn on “Allow comments”).', i);
    expect('a value (text in "quotes", a number, true, false, null, { or [)');
  };
  try {
    value();
    ws();
    if (i < n) {
      if (text[i] === '/' && (text[i + 1] === '/' || text[i + 1] === '*')) throw new Fail('Comments aren’t allowed in JSON (turn on “Allow comments”).', i);
      throw new Fail(`Unexpected ${show(text[i])} after the end of the JSON.`, i);
    }
    return null;
  } catch (e) {
    if (e instanceof Fail) return { message: e.msg, offset: e.at };
    throw e;
  }
}

function lineCol(text: string, offset: number) {
  const lines = text.slice(0, offset).split('\n');
  return { line: lines.length, column: lines[lines.length - 1].length + 1 };
}

function sortKeysDeep(v: unknown): unknown {
  if (Array.isArray(v)) return v.map(sortKeysDeep);
  if (v && typeof v === 'object') {
    return Object.fromEntries(
      Object.keys(v as object)
        .sort((a, b) => a.localeCompare(b))
        .map((k) => [k, sortKeysDeep((v as Record<string, unknown>)[k])])
    );
  }
  return v;
}

export function formatJson(
  text: string,
  opts: { indent?: Indent; minify?: boolean; sortKeys?: boolean; allowJsonc?: boolean } = {}
): JsonResult {
  const source = opts.allowJsonc ? stripJsonc(text) : text;
  if (!source.trim()) return { ok: false, error: 'Nothing to format.', line: null, column: null };
  let value: unknown;
  try {
    value = JSON.parse(source);
  } catch (e) {
    const found = findJsonError(source);
    if (found) return { ok: false, error: found.message, ...lineCol(source, found.offset) };
    return { ok: false, error: e instanceof Error ? e.message : String(e), line: null, column: null };
  }
  if (opts.sortKeys) value = sortKeysDeep(value);
  const space = opts.minify ? undefined : opts.indent === 'tab' ? '\t' : (opts.indent ?? 2);
  return { ok: true, output: JSON.stringify(value, null, space), value };
}

/** A short description of what was parsed ("object · 12 keys", "array · 3 items"). */
export function describe(value: unknown): string {
  if (Array.isArray(value)) return `array · ${value.length} item${value.length === 1 ? '' : 's'}`;
  if (value === null) return 'null';
  if (typeof value === 'object') {
    const n = Object.keys(value as object).length;
    return `object · ${n} key${n === 1 ? '' : 's'}`;
  }
  return typeof value;
}
