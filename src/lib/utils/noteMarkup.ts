// Turns a sticky note's plain text into what it shows: ``` fences become code.
import hljs from 'highlight.js/lib/common';
import powershell from 'highlight.js/lib/languages/powershell';
import dos from 'highlight.js/lib/languages/dos';

hljs.registerLanguage('powershell', powershell);
hljs.registerLanguage('dos', dos);
hljs.registerAliases(['batch'], { languageName: 'dos' });
hljs.registerAliases(['terminal'], { languageName: 'shell' });

/** Code in these languages is something to run, so it gets a send-to-terminal button. */
const COMMAND_LANGUAGES = new Set([
  'bash', 'sh', 'zsh', 'shell', 'console', 'terminal',
  'powershell', 'pwsh', 'ps', 'ps1',
  'cmd', 'bat', 'batch', 'dos',
]);

const FENCE = '```';

export type NoteSegment =
  | { kind: 'text'; text: string }
  /** `html` comes from highlight.js, which escapes the code, so it is safe to insert. */
  | { kind: 'code'; code: string; html: string; isCommand: boolean };

function codeSegment(inner: string): NoteSegment {
  // A word alone on the opening line names the language. ```like this``` has none.
  const named = inner.match(/^([\w+#.-]*)[ \t]*\r?\n/);
  const language = (named?.[1] ?? '').toLowerCase();
  const code = (named ? inner.slice(named[0].length) : inner).replace(/\s+$/, '');
  return {
    kind: 'code',
    code,
    html: hljs.highlight(code, { language: hljs.getLanguage(language) ? language : 'plaintext', ignoreIllegals: true }).value,
    isCommand: COMMAND_LANGUAGES.has(language),
  };
}

/** Split a note into text and code. A fence that is never closed runs to the end of the note. */
export function parseNote(text: string): NoteSegment[] {
  const segments: NoteSegment[] = [];
  let position = 0;

  const addText = (part: string) => {
    // The line breaks around a fence are part of the fence, not blank lines to show.
    const trimmed = part.replace(/^\r?\n/, '').replace(/\r?\n$/, '');
    if (trimmed) segments.push({ kind: 'text', text: trimmed });
  };

  while (position < text.length) {
    const open = text.indexOf(FENCE, position);
    if (open === -1) break;
    addText(text.slice(position, open));

    const start = open + FENCE.length;
    const close = text.indexOf(FENCE, start);
    const inner = close === -1 ? text.slice(start) : text.slice(start, close);
    segments.push(codeSegment(inner));
    position = close === -1 ? text.length : close + FENCE.length;
  }
  addText(text.slice(position));
  return segments;
}
