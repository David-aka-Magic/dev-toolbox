// Getting out of colored text, {red: like this}, without reaching for the arrow keys or the
// mouse. Tab goes to just after the closing brace, and Enter at the end of the words starts a
// new line after it, rather than taking the brace along and breaking the color.

import { syntaxTree } from '@codemirror/language';
import { Prec, type EditorState } from '@codemirror/state';
import { Decoration, EditorView, ViewPlugin, WidgetType, keymap, type DecorationSet, type ViewUpdate } from '@codemirror/view';
import { colorBracesAt } from '$lib/utils/vaultLinks';

/** The braces around the cursor, or around everything that's selected. */
function bracesAround(state: EditorState): { textTo: number; to: number } | null {
  if (state.selection.ranges.length > 1) return null;
  const { from, to } = state.selection.main;
  const line = state.doc.lineAt(from);
  if (to > line.to) return null;
  const braces = colorBracesAt(line.text, from - line.from, to - line.from);
  if (!braces) return null;
  // In code they're only text, and Tab indents.
  for (let node = syntaxTree(state).resolveInner(from, -1); node.parent; node = node.parent) {
    if (/Code/.test(node.name)) return null;
  }
  return { textTo: line.from + braces.textTo, to: line.from + braces.to };
}

function leave(view: EditorView): boolean {
  const braces = bracesAround(view.state);
  if (!braces) return false;
  view.dispatch({ selection: { anchor: braces.to }, scrollIntoView: true, userEvent: 'select' });
  return true;
}

/** Only steps out: the new line itself is left to whatever Enter does there, such as starting the next bullet. */
function leaveBeforeNewLine(view: EditorView): boolean {
  const { main } = view.state.selection;
  if (main.empty && bracesAround(view.state)?.textTo === main.head) leave(view);
  return false;
}

class Hint extends WidgetType {
  eq() {
    return true;
  }
  toDOM() {
    const hint = document.createElement('span');
    hint.className = 'cm-color-hint';
    hint.textContent = 'Tab to finish';
    hint.setAttribute('aria-hidden', 'true');
    return hint;
  }
}
const hint = Decoration.widget({ widget: new Hint(), side: 1 });

/** Says so while typing at the end of a line, where it doesn't push other words along. */
function hintFor(view: EditorView): DecorationSet {
  const braces = view.hasFocus ? bracesAround(view.state) : null;
  if (!braces || view.state.sliceDoc(braces.to, view.state.doc.lineAt(braces.to).to).trim()) return Decoration.none;
  return Decoration.set(hint.range(braces.to));
}

const hints = ViewPlugin.fromClass(
  class {
    decorations: DecorationSet;
    constructor(view: EditorView) {
      this.decorations = hintFor(view);
    }
    update(update: ViewUpdate) {
      if (update.docChanged || update.selectionSet || update.focusChanged) this.decorations = hintFor(update.view);
    }
  },
  { decorations: (plugin) => plugin.decorations },
);

/** Goes after autocompletion(), so that Enter and Tab pick from an open list first. */
export const leaveColor = [
  Prec.highest(
    keymap.of([
      { key: 'Tab', run: leave },
      { key: 'Enter', run: leaveBeforeNewLine },
    ]),
  ),
  hints,
];
