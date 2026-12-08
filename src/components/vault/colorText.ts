// Colored text is written as {red: some words} or {#ff8800: some words}. This changes it
// for the Color button, whatever is or isn't selected.

import { EditorSelection, type EditorState, type TransactionSpec } from '@codemirror/state';
import { findColors, stripColors } from '$lib/utils/vaultLinks';

const LINE_START = /^\s*(?:(?:[-*+]|\d+[.)])\s+(?:\[[ xX]\]\s+)?|#{1,6}\s+|>\s*)*/;

/** Colors what's selected, or recolors the colored text the cursor is in. Null takes color away. */
export function colorChange(state: EditorState, color: string | null): TransactionSpec | null {
  const { from, to } = state.selection.main;
  const first = state.doc.lineAt(from);
  const last = state.doc.lineAt(to);
  const open = (value: string) => `{${value}: `;

  // Inside colored text, it's that text that changes.
  if (first.number === last.number) {
    const span = findColors(first.text).find((s) => from - first.from >= s.from && to - first.from <= s.to);
    if (span) {
      const start = first.from + span.from;
      const inner = first.from + span.textFrom;
      const changes = color
        ? { from: start, to: inner, insert: open(color) }
        : [{ from: start, to: inner }, { from: first.from + span.textTo, to: first.from + span.to }];
      return { changes, userEvent: 'input' };
    }
  }

  if (from === to) {
    if (!color) return null;
    const insert = `${open(color)}}`;
    return { changes: { from, insert }, selection: { anchor: from + insert.length - 1 }, userEvent: 'input' };
  }

  // Each line separately, because colored text stays on one line.
  const changes: { from: number; to: number; insert: string }[] = [];
  for (let n = first.number; n <= last.number; n++) {
    const line = state.doc.line(n);
    // A list bullet or heading mark outside the color keeps its meaning.
    const marker = LINE_START.exec(line.text)?.[0].length ?? 0;
    let start = Math.max(from, line.from + marker);
    let end = Math.min(to, line.to);
    // Touching colored text takes in all of it, so that one never ends up inside another.
    for (const span of findColors(line.text)) {
      if (line.from + span.from < end && line.from + span.to > start) {
        start = Math.min(start, line.from + span.from);
        end = Math.max(end, line.from + span.to);
      }
    }
    if (end <= start) continue;
    const text = state.sliceDoc(start, end);
    if (!text.trim()) continue;
    const plain = stripColors(text);
    if (color) changes.push({ from: start, to: end, insert: `${open(color)}${plain}}` });
    else if (plain !== text) changes.push({ from: start, to: end, insert: plain });
  }
  if (!changes.length) return null;
  const set = state.changes(changes);
  // Stays selected, so that trying another color is one more click.
  const only = changes.length === 1 && color ? changes[0] : null;
  const selection = only
    ? EditorSelection.single(only.from + open(color!).length, only.from + only.insert.length - 1)
    : EditorSelection.single(set.mapPos(from, -1), set.mapPos(to, 1));
  return { changes: set, selection, userEvent: 'input' };
}
