// A sticky note holds what fits on it and no more. These work on the note's real
// text box, so the answer always matches the font and size the note is drawn with.

export function overflows(el: HTMLElement) {
  return el.scrollHeight > el.clientHeight;
}

/**
 * Call after an edit, with the text from before it. If the edit went too far, keeps
 * as much of what was just typed or pasted as fits and takes back the rest. Returns
 * what was taken back, so the note can say it's full and offer to carry it over to a
 * new note, or null if everything fit.
 */
export function trimToFit(el: HTMLTextAreaElement, previous: string): string | null {
  if (!overflows(el)) return null;

  const attempted = el.value;
  const caret = el.selectionStart;
  const after = attempted.slice(caret);
  let start = 0;
  while (start < caret && start < previous.length && attempted[start] === previous[start]) start++;
  const before = attempted.slice(0, start);
  const added = attempted.slice(start, caret);

  let low = 0;
  let high = added.length;
  while (low < high) {
    const middle = Math.ceil((low + high) / 2);
    el.value = before + added.slice(0, middle) + after;
    if (overflows(el)) high = middle - 1;
    else low = middle;
  }
  // Don't leave half of an emoji behind.
  const lastUnit = added.charCodeAt(low - 1);
  if (low > 0 && lastUnit >= 0xd800 && lastUnit <= 0xdbff) low--;

  el.value = before + added.slice(0, low) + after;
  el.setSelectionRange(start + low, start + low);
  return added.slice(low);
}

/**
 * "Note is full" for a moment, each time typing is cut off. Call show() when trimToFit
 * says it took something back; the flag goes back to false on its own.
 */
export function fullNotice(onchange: (showing: boolean) => void, ms = 1600) {
  let timer: ReturnType<typeof setTimeout> | undefined;
  return {
    show() {
      onchange(true);
      clearTimeout(timer);
      timer = setTimeout(() => onchange(false), ms);
    },
    stop() {
      clearTimeout(timer);
    },
  };
}

/**
 * The first of these sizes that holds the text, or the last if none does. For a note
 * that isn't on screen yet, measured on a hidden one drawn the same way.
 */
export function sizeThatFits<Name extends string>(text: string, sizes: { name: Name; width: number; height: number }[]): Name {
  const paper = document.createElement('div');
  paper.className = 'note-paper';
  paper.style.cssText = 'position:fixed;left:-9999px;top:0;visibility:hidden';
  const tools = document.createElement('div');
  tools.className = 'note-paper-tools';
  const box = document.createElement('textarea');
  box.className = 'note-paper-text';
  box.value = text;
  paper.append(tools, box);
  document.body.append(paper);
  try {
    for (const { name, width, height } of sizes) {
      paper.style.width = `${width}px`;
      paper.style.height = `${height}px`;
      if (!overflows(box)) return name;
    }
    return sizes[sizes.length - 1].name;
  } finally {
    paper.remove();
  }
}

/** Would the text box's text fit on a note of these dimensions? Measured before anything is drawn. */
export function fitsDimensions(el: HTMLTextAreaElement, width: number, height: number) {
  const paper = el.closest<HTMLElement>('.note-paper');
  if (!paper) return true;

  const style = el.style;
  const textWidth = width - (paper.offsetWidth - el.offsetWidth);
  const textHeight = height - (paper.offsetHeight - el.offsetHeight);
  style.flex = 'none';
  style.width = `${textWidth}px`;
  style.height = `${textHeight}px`;
  const fits = !overflows(el);
  style.flex = style.width = style.height = '';
  return fits;
}
