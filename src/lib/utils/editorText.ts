// The Editor shows a file through a rich text editor, but files are plain text and have
// to come back out exactly as they went in.

export type LineEnding = '\n' | '\r\n';

/** Keeps spaces as they are, which HTML would otherwise collapse. */
export const PRESERVE_WHITESPACE = { preserveWhitespace: 'full' } as const;

function escapeHtml(text: string): string {
  return text.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;');
}

/** The editor's content for a file: a paragraph per line, with nothing read as markup. */
export function fileTextToEditorHtml(text: string): string {
  return text
    .split(/\r?\n/)
    .map((line) => `<p>${escapeHtml(line)}</p>`)
    .join('');
}

export function detectLineEnding(text: string): LineEnding {
  return text.includes('\r\n') ? '\r\n' : '\n';
}

/** What to write to the file, given the editor's text with one \n between its lines. */
export function editorTextToFileText(text: string, lineEnding: LineEnding = '\n'): string {
  return lineEnding === '\n' ? text : text.replace(/\n/g, lineEnding);
}
