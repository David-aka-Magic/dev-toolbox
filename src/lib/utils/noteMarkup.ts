// Turns a sticky note's plain text into what it shows: ``` fences become code, and
// - [ ] lines become checkboxes.
import hljs from 'highlight.js/lib/common';
import powershell from 'highlight.js/lib/languages/powershell';
import dos from 'highlight.js/lib/languages/dos';
import { isCommandLanguage } from '$lib/utils/terminalInput';
import { checklistItem } from '$lib/utils/checklist';
import { findLinks } from '$lib/utils/vaultLinks';

hljs.registerLanguage('powershell', powershell);
hljs.registerLanguage('dos', dos);
hljs.registerAliases(['batch'], { languageName: 'dos' });
hljs.registerAliases(['terminal'], { languageName: 'shell' });

const FENCE = '```';

/** Words, or a [[link]] to a Vault note and the words it shows. */
export type NoteTextPart = { text: string; target?: string };

/** Lines of words, or one line of a checklist. */
export type NoteLines =
  | { kind: 'words'; parts: NoteTextPart[] }
  /** `mark` is where in the note the space or x between its brackets is. */
  | { kind: 'task'; parts: NoteTextPart[]; done: boolean; indent: number; mark: number; words: string };

export type NoteSegment =
  | { kind: 'text'; lines: NoteLines[] }
  /** `html` comes from highlight.js, which escapes the code, so it is safe to insert. */
  | { kind: 'code'; code: string; language: string; html: string; isCommand: boolean };

function textParts(text: string): NoteTextPart[] {
  const parts: NoteTextPart[] = [];
  let position = 0;
  for (const link of findLinks(text)) {
    if (!link.target.trim()) continue;
    if (link.from > position) parts.push({ text: text.slice(position, link.from) });
    const inner = text.slice(link.from + 2, link.to - 2);
    parts.push({ text: inner.slice(inner.indexOf('|') + 1), target: link.target.trim() });
    position = link.to;
  }
  if (position < text.length) parts.push({ text: text.slice(position) });
  return parts;
}

/** Splits text that starts at `offset` in the note into its checklist items and what's between them. */
function textLines(text: string, offset: number): NoteLines[] {
  const lines: NoteLines[] = [];
  let words: string[] = [];
  const endWords = () => {
    // Its own line break at the end keeps blank lines before an item from closing up.
    if (words.length) lines.push({ kind: 'words', parts: textParts(`${words.join('\n')}\n`) });
    words = [];
  };
  for (const raw of text.split('\n')) {
    const line = raw.replace(/\r$/, '');
    const item = checklistItem(line);
    if (item) {
      endWords();
      lines.push({ kind: 'task', parts: textParts(item.words), done: item.done, indent: item.indent, mark: offset + item.mark, words: item.words });
    } else {
      words.push(line);
    }
    offset += raw.length + 1;
  }
  endWords();
  return lines;
}

function codeSegment(inner: string): NoteSegment {
  // A word alone on the opening line names the language. ```like this``` has none.
  const named = inner.match(/^([\w+#.-]*)[ \t]*\r?\n/);
  const language = (named?.[1] ?? '').toLowerCase();
  const code = (named ? inner.slice(named[0].length) : inner).replace(/\s+$/, '');
  return {
    kind: 'code',
    code,
    language,
    html: hljs.highlight(code, { language: hljs.getLanguage(language) ? language : 'plaintext', ignoreIllegals: true }).value,
    // Something to run, so it gets a send-to-terminal button.
    isCommand: isCommandLanguage(language),
  };
}

/** Split a note into text and code. A fence that is never closed runs to the end of the note. */
export function parseNote(text: string): NoteSegment[] {
  const segments: NoteSegment[] = [];
  let position = 0;

  const addText = (part: string, offset: number) => {
    // The line breaks around a fence are part of the fence, not blank lines to show.
    const start = part.match(/^\r?\n/)?.[0].length ?? 0;
    const trimmed = part.slice(start).replace(/\r?\n$/, '');
    if (trimmed) segments.push({ kind: 'text', lines: textLines(trimmed, offset + start) });
  };

  while (position < text.length) {
    const open = text.indexOf(FENCE, position);
    if (open === -1) break;
    addText(text.slice(position, open), position);

    const start = open + FENCE.length;
    const close = text.indexOf(FENCE, start);
    const inner = close === -1 ? text.slice(start) : text.slice(start, close);
    segments.push(codeSegment(inner));
    position = close === -1 ? text.length : close + FENCE.length;
  }
  addText(text.slice(position), position);
  return segments;
}
