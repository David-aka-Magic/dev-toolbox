// Checklists on sticky notes, written the way they are in the Vault: - [ ] to do, - [x] done.

const ITEM = /^([ \t]*)([-*+][ \t]+\[)([ xX])\](?:[ \t]+(.*))?$/;

export type ChecklistItem = {
  /** How far it's indented, in spaces. */
  indent: number;
  done: boolean;
  /** Where in the line the space or x between the brackets is. */
  mark: number;
  words: string;
};

export function checklistItem(line: string): ChecklistItem | null {
  const match = line.match(ITEM);
  if (!match) return null;
  return {
    indent: match[1].replace(/\t/g, '  ').length,
    done: match[3] !== ' ',
    mark: match[1].length + match[2].length,
    words: match[4] ?? '',
  };
}

/** The text with the item whose mark is at `mark` ticked, or unticked if it was. */
export function toggleItem(text: string, mark: number): string {
  if (!/^\[[ xX]\]$/.test(text.slice(mark - 1, mark + 2))) return text;
  return text.slice(0, mark) + (text[mark] === ' ' ? 'x' : ' ') + text.slice(mark + 1);
}

/**
 * Enter in a checklist starts the next item, and on an empty item ends the list. Returns
 * whether it did either. It's typed in as if by hand, so it can be undone and is cut off
 * like any other typing when the note is full.
 */
export function continueChecklist(e: KeyboardEvent, el: HTMLTextAreaElement): boolean {
  if (e.key !== 'Enter' || e.shiftKey || e.ctrlKey || e.altKey || e.metaKey || e.isComposing) return false;
  const caret = el.selectionStart;
  if (caret !== el.selectionEnd) return false;
  // In code it's only text.
  if ((el.value.slice(0, caret).split('```').length - 1) % 2) return false;

  const start = el.value.lastIndexOf('\n', caret - 1) + 1;
  const end = (el.value.indexOf('\n', caret) + 1 || el.value.length + 1) - 1;
  const line = el.value.slice(start, end);
  const item = checklistItem(line);
  if (!item || caret - start < item.mark + 2) return false;

  e.preventDefault();
  if (item.words.trim()) {
    document.execCommand('insertText', false, `\n${line.slice(0, item.mark)} ] `);
  } else {
    el.setSelectionRange(start, end);
    document.execCommand('delete');
  }
  return true;
}
