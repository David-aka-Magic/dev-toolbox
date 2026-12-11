// How [[links]] between notes work. Note paths are relative to the vault and look like
// "Work/Project A/Setup.md".
//
// Names only have to be unique within a node, so a link finds its note like this:
// a bare name means the note in the same node, or else the only note with that name
// anywhere. If there are several, the link is ambiguous until it says which, by a path
// such as [[Work/Setup]].

export type VaultLink = {
  /** Where the whole [[...]] is in the text. */
  from: number;
  to: number;
  target: string;
  /** What follows the target, such as "#Heading|shown text", kept as written. */
  suffix: string;
};

export type LinkResolution =
  | { status: 'ok'; path: string }
  | { status: 'missing' }
  | { status: 'ambiguous'; paths: string[] };

export type TextNote = { path: string; content: string | null };
export type SearchHit = { path: string; line: number; text: string };

const LINK = /\[\[([^\[\]\n]+?)\]\]/g;

export function noteName(path: string): string {
  return path.slice(path.lastIndexOf('/') + 1).replace(/\.md$/i, '');
}

/** The node a note or node is in, with "" for the top of the vault. */
export function parentOf(path: string): string {
  const slash = path.lastIndexOf('/');
  return slash < 0 ? '' : path.slice(0, slash);
}

/** Blanks out code, keeping every position the same, since links there aren't links. */
export function blankCode(text: string): string {
  const blank = (s: string) => s.replace(/[^\n]/g, ' ');
  const lines = text.split('\n');
  let fence: string | null = null;
  const withoutBlocks = lines.map((line) => {
    const mark = line.match(/^ {0,3}(`{3,}|~{3,})/)?.[1];
    if (fence) {
      const closes = mark && mark[0] === fence[0] && mark.length >= fence.length && line.trim() === mark;
      if (closes) fence = null;
      return blank(line);
    }
    if (mark) {
      fence = mark;
      return blank(line);
    }
    return line;
  });
  return withoutBlocks
    .join('\n')
    .replace(/(?<!`)(`+)(?!`)([^\n]*?[^`\n])\1(?!`)/g, (code) => blank(code));
}

export function findLinks(text: string): VaultLink[] {
  const links: VaultLink[] = [];
  for (const match of blankCode(text).matchAll(LINK)) {
    const inner = match[1];
    const end = inner.search(/[#|]/);
    links.push({
      from: match.index,
      to: match.index + match[0].length,
      target: end < 0 ? inner : inner.slice(0, end),
      suffix: end < 0 ? '' : inner.slice(end),
    });
  }
  return links;
}

export function resolveLink(target: string, fromPath: string, paths: string[]): LinkResolution {
  const wanted = target.trim().replace(/\\/g, '/').replace(/^\/+/, '').replace(/\.md$/i, '').toLowerCase();
  // [[#Heading]] points at the note it's in.
  if (!wanted) return { status: 'ok', path: fromPath };

  const key = (path: string) => path.replace(/\.md$/i, '').toLowerCase();
  const found = (matches: string[]): LinkResolution =>
    matches.length === 0 ? { status: 'missing' }
      : matches.length === 1 ? { status: 'ok', path: matches[0] }
      : { status: 'ambiguous', paths: matches };

  if (wanted.includes('/')) {
    const exact = paths.filter((path) => key(path) === wanted);
    return exact.length ? found(exact) : found(paths.filter((path) => key(path).endsWith(`/${wanted}`)));
  }

  const named = paths.filter((path) => noteName(path).toLowerCase() === wanted);
  const sameNode = named.filter((path) => parentOf(path) === parentOf(fromPath));
  return sameNode.length ? found(sameNode) : found(named);
}

/** The shortest text that, in a link from `fromPath`, leads to `toPath`. */
export function linkTargetFor(fromPath: string, toPath: string, paths: string[]): string {
  const parts = toPath.replace(/\.md$/i, '').split('/');
  for (let keep = 1; keep <= parts.length; keep++) {
    const target = parts.slice(-keep).join('/');
    const result = resolveLink(target, fromPath, paths);
    if (result.status === 'ok' && result.path === toPath) return target;
  }
  return parts.join('/');
}

/**
 * A note's text after notes have moved or been renamed, with its links updated so they
 * lead where they did before. `moves` maps old paths to new ones.
 */
export function rewriteLinks(
  content: string,
  oldFrom: string,
  newFrom: string,
  oldPaths: string[],
  newPaths: string[],
  moves: Map<string, string>,
): string {
  let result = content;
  for (const link of findLinks(content).reverse()) {
    if (!link.target.trim()) continue;
    const before = resolveLink(link.target, oldFrom, oldPaths);
    if (before.status !== 'ok') continue;
    const destination = moves.get(before.path) ?? before.path;
    const after = resolveLink(link.target, newFrom, newPaths);
    if (after.status === 'ok' && after.path === destination) continue;
    const target = linkTargetFor(newFrom, destination, newPaths);
    result = `${result.slice(0, link.from)}[[${target}${link.suffix}]]${result.slice(link.to)}`;
  }
  return result;
}

function lineAround(text: string, position: number): { line: number; text: string } {
  const start = text.lastIndexOf('\n', position - 1) + 1;
  const end = text.indexOf('\n', position);
  return {
    line: text.slice(0, start).split('\n').length,
    text: text.slice(start, end < 0 ? text.length : end).trim(),
  };
}

const IMAGE_FILE = /\.(png|jpe?g|gif|webp|bmp|svg)$/i;

export function isImageName(name: string): boolean {
  return IMAGE_FILE.test(name.trim());
}

/** Finds the picture a ![[name]] means: by its path in the vault, or else by its name. */
export function resolveImage(name: string, images: string[]): string | null {
  const wanted = name.trim().replace(/\\/g, '/').toLowerCase();
  const baseName = (path: string) => path.slice(path.lastIndexOf('/') + 1).toLowerCase();
  return (
    images.find((path) => path.toLowerCase() === wanted) ??
    images.find((path) => baseName(path) === wanted) ??
    null
  );
}

export type NoteTag = { from: number; to: number; tag: string };
const TAG = /(?<![^\s(])#([\p{L}\p{N}_/-]+)/gu;

/** Each #tag in some text. One that's only numbers, like #1, isn't a tag. */
export function findTags(text: string): NoteTag[] {
  const tags: NoteTag[] = [];
  for (const match of blankCode(text).matchAll(TAG)) {
    if (/^[\d/_-]+$/.test(match[1])) continue;
    tags.push({ from: match.index, to: match.index + match[0].length, tag: match[1] });
  }
  return tags;
}

export type TagUse = { tag: string; hits: SearchHit[] };

/** Every tag in the vault with where it's used, most used first. Case doesn't matter. */
export function collectTags(notes: TextNote[]): TagUse[] {
  const byName = new Map<string, TagUse>();
  for (const note of notes) {
    if (note.content === null) continue;
    for (const found of findTags(note.content)) {
      const key = found.tag.toLowerCase();
      if (!byName.has(key)) byName.set(key, { tag: found.tag, hits: [] });
      byName.get(key)!.hits.push({ path: note.path, ...lineAround(note.content, found.from) });
    }
  }
  return [...byName.values()].sort((a, b) => b.hits.length - a.hits.length || a.tag.localeCompare(b.tag));
}

/** The colors every vault has. A vault can add its own, or change these. */
export const BUILT_IN_COLORS: Record<string, string> = {
  red: '#ef4444',
  orange: '#f97316',
  yellow: '#eab308',
  green: '#22c55e',
  teal: '#14b8a6',
  blue: '#3b82f6',
  purple: '#a855f7',
  pink: '#ec4899',
  gray: '#9ca3af',
};

const HEX = '#(?:[0-9a-f]{8}|[0-9a-f]{6}|[0-9a-f]{3,4})';
const COLOR_NAME = '[a-z][a-z0-9-]*';
const COLORED = new RegExp(`\\{(${HEX}|${COLOR_NAME}):\\s?([^{}\\n]*)\\}`, 'gi');
const MAX_COLOR_NAME = 30;

export const isHexColor = (text: string) => new RegExp(`^${HEX}$`, 'i').test(text);

/** Whether this can be a color's name in {name: words}. Names are lowercase. */
export const isColorName = (text: string) => text.length <= MAX_COLOR_NAME && new RegExp(`^${COLOR_NAME}$`).test(text);

export type VaultColor = { name: string; value: string };

let vaultColorMap: Record<string, string> = {};

/** The open vault's own colors, which every function here then goes by. */
export function setVaultTextColors(colors: VaultColor[]) {
  vaultColorMap = Object.fromEntries(colors.map((color) => [color.name, color.value]));
}

/** Every color with a name, for the open vault. */
export const textColors = (): Record<string, string> => ({ ...BUILT_IN_COLORS, ...vaultColorMap });

/** What a written color looks like on screen. */
export const textColorValue = (color: string) => textColors()[color.toLowerCase()] ?? color;

/** Whether {color: words} means anything. Other words in braces are just text. */
const isKnownColor = (color: string) => isHexColor(color) || color.toLowerCase() in textColors();

/** A vault's colors file, keeping only proper names and hex codes as these end up in the page's styles. */
export function parseVaultColors(text: string | null): VaultColor[] {
  if (!text) return [];
  try {
    const data = JSON.parse(text);
    const seen = new Set<string>();
    const colors: VaultColor[] = [];
    for (const item of Array.isArray(data?.colors) ? data.colors : []) {
      const name = typeof item?.name === 'string' ? item.name.toLowerCase() : '';
      if (!isColorName(name) || seen.has(name) || typeof item.value !== 'string' || !isHexColor(item.value)) continue;
      seen.add(name);
      colors.push({ name, value: item.value });
    }
    return colors;
  } catch {
    return [];
  }
}

export const vaultColorsFile = (colors: VaultColor[]) => `${JSON.stringify({ version: 1, colors }, null, 2)}\n`;

/** A usable color name made from any words, different from those taken. */
export function colorNameFrom(words: string, taken: string[]): string {
  const cleaned = words.toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^[^a-z]+|-+$/g, '').slice(0, MAX_COLOR_NAME - 3);
  const base = cleaned.replace(/-+$/, '') || 'color';
  if (!taken.includes(base)) return base;
  for (let n = 2; ; n++) if (!taken.includes(`${base}-${n}`)) return `${base}-${n}`;
}

/** Where {name: ...} is written in some text, leaving out code, where it's only text. */
function colorNameSpots(text: string, name: string): number[] {
  return [...blankCode(text).matchAll(COLORED)].filter((match) => match[1].toLowerCase() === name).map((match) => match.index + 1);
}

/** How many notes write {name: ...}. */
export function colorUses(notes: TextNote[], name: string): number {
  return notes.filter((note) => note.content !== null && colorNameSpots(note.content, name).length > 0).length;
}

/** The text with {from: ...} changed to {to: ...}. */
export function renameColorInText(text: string, from: string, to: string): string {
  let result = '';
  let at = 0;
  for (const spot of colorNameSpots(text, from)) {
    result += text.slice(at, spot) + to;
    at = spot + from.length;
  }
  return result + text.slice(at);
}

export type ColoredText = { from: number; to: number; textFrom: number; textTo: number; color: string };

/** Each {color: words} in some text, leaving out any in code or with no words in it. */
export function findColors(text: string): ColoredText[] {
  const spans: ColoredText[] = [];
  for (const match of blankCode(text).matchAll(COLORED)) {
    if (!match[2].trim() || !isKnownColor(match[1])) continue;
    const to = match.index + match[0].length;
    spans.push({ from: match.index, to, textFrom: to - 1 - match[2].length, textTo: to - 1, color: textColorValue(match[1]) });
  }
  return spans;
}

/** The colored text in a line that has `from` to `to` between its braces, even if there are no words in it yet. */
export function colorBracesAt(text: string, from: number, to: number): { textTo: number; to: number } | null {
  for (const match of blankCode(text).matchAll(COLORED)) {
    const end = match.index + match[0].length;
    if (from > match.index && to < end && isKnownColor(match[1])) return { textTo: end - 1, to: end };
  }
  return null;
}

/** The same text with its colors taken off, leaving just the words. */
export function stripColors(text: string): string {
  let plain = '';
  let at = 0;
  for (const span of findColors(text)) {
    plain += text.slice(at, span.from) + text.slice(span.textFrom, span.textTo);
    at = span.to;
  }
  return plain + text.slice(at);
}

export type NoteHeading = { level: number; text: string; line: number };

/** Some text without its Markdown, leaving just the words. */
export const plainWords = (text: string) =>
  stripColors(text)
    .replace(/\[\[([^\]|]*\|)?([^\]]*)\]\]/g, '$2')
    .replace(/\[([^\]]*)\]\([^)]*\)/g, '$1')
    .replace(/(\*\*|__|\*|~~|`)/g, '')
    .trim();

/** A note's headings, for the outline. */
export function findHeadings(text: string): NoteHeading[] {
  const headings: NoteHeading[] = [];
  const lines = blankCode(text.replace(/\r\n?/g, '\n')).split('\n');
  lines.forEach((line, index) => {
    const atx = line.match(/^ {0,3}(#{1,6})[ \t]+(.+?)[ \t]*#*[ \t]*$/);
    if (atx) {
      headings.push({ level: atx[1].length, text: plainWords(atx[2]), line: index + 1 });
    } else if (index > 0 && lines[index - 1].trim() && !/^ {0,3}(#|>|[-*+] |\d+\. )/.test(lines[index - 1])) {
      const underline = line.match(/^ {0,3}(=+|-+)[ \t]*$/);
      if (underline) headings.push({ level: underline[1][0] === '=' ? 1 : 2, text: plainWords(lines[index - 1]), line: index });
    }
  });
  return headings;
}

/** Each place another note links to this one. */
export function findBacklinks(path: string, notes: TextNote[]): SearchHit[] {
  const paths = notes.map((note) => note.path);
  const hits: SearchHit[] = [];
  for (const note of notes) {
    if (note.path === path || note.content === null) continue;
    for (const link of findLinks(note.content)) {
      if (!link.target.trim()) continue;
      const result = resolveLink(link.target, note.path, paths);
      if (result.status === 'ok' && result.path === path) {
        hits.push({ path: note.path, ...lineAround(note.content, link.from) });
      }
    }
  }
  return hits;
}

/** Every line containing the query, ignoring case, with notes named like it first. */
export function searchNotes(query: string, notes: TextNote[], limit = 200): SearchHit[] {
  const wanted = query.trim().toLowerCase();
  if (!wanted) return [];
  const named: SearchHit[] = [];
  const inText: SearchHit[] = [];
  for (const note of notes) {
    if (noteName(note.path).toLowerCase().includes(wanted)) named.push({ path: note.path, line: 1, text: '' });
    if (note.content === null) continue;
    note.content.split('\n').forEach((text, index) => {
      if (text.toLowerCase().includes(wanted)) inText.push({ path: note.path, line: index + 1, text: text.trim() });
    });
  }
  return [...named, ...inText].slice(0, limit);
}

/** Notes for the quick switcher: names starting with the query, then containing it, then paths. */
export function matchNotes(query: string, paths: string[]): string[] {
  const wanted = query.trim().toLowerCase();
  const sorted = [...paths].sort((a, b) => a.localeCompare(b));
  if (!wanted) return sorted;
  const rank = (path: string) => {
    const name = noteName(path).toLowerCase();
    if (name.startsWith(wanted)) return 0;
    if (name.includes(wanted)) return 1;
    return path.toLowerCase().includes(wanted) ? 2 : 3;
  };
  return sorted.filter((path) => rank(path) < 3).sort((a, b) => rank(a) - rank(b));
}
