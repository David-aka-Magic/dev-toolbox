// Checklist items in notes that are also tasks in the Planner. They're written as
// - [ ] Pay the invoice [Planner](task:<id>)
// so in any other Markdown app they're still a checklist item, with a link after it.
import { blankCode, plainWords } from '$lib/utils/vaultLinks';

const TASK_URL = 'task:';
const ITEM = /^([\s>]*(?:[-*+]|\d+[.)])[ \t]+\[)([ xX])\](?=\s)/;
const LINK = /\]\(task:([\w-]+)\)/;

export const taskUrl = (id: string) => `${TASK_URL}${id}`;
export const taskIdFromUrl = (url: string) => (url.startsWith(TASK_URL) ? url.slice(TASK_URL.length) : null);
const linkTo = (id: string) => `[Planner](${taskUrl(id)})`;

export type LinkedItem = {
  id: string;
  done: boolean;
  /** Counting from 1. */
  line: number;
  /** Where in the text the space or x between the brackets is. */
  mark: number;
};

/** Every checklist item that's a task in the Planner too, leaving out code. */
export function linkedItems(text: string): LinkedItem[] {
  if (!text.includes(`](${TASK_URL}`)) return [];
  const items: LinkedItem[] = [];
  let at = 0;
  blankCode(text)
    .split('\n')
    .forEach((line, index) => {
      const item = line.match(ITEM);
      const link = item && line.match(LINK);
      if (item && link) items.push({ id: link[1], done: item[2] !== ' ', line: index + 1, mark: at + item[1].length });
      at += line.length + 1;
    });
  return items;
}

/** The text with the items of these tasks ticked or not. */
export function setTicks(text: string, ticks: Map<string, boolean>): string {
  let result = text;
  for (const item of linkedItems(text)) {
    const done = ticks.get(item.id);
    if (done !== undefined && done !== item.done) {
      result = result.slice(0, item.mark) + (done ? 'x' : ' ') + result.slice(item.mark + 1);
    }
  }
  return result;
}

/** What an item that isn't linked yet would be called in the Planner, or '' if it can't be one. */
export function unlinkedItemWords(line: string): string {
  const item = line.match(ITEM);
  if (!item || item[2] !== ' ' || LINK.test(line)) return '';
  return plainWords(line.slice(item[0].length)).replace(/\s+/g, ' ');
}

/** The text with a task added: after the last one that's linked, or else at the end. */
export function addLinkedItem(text: string, task: { id: string; title: string; completed: boolean }): string {
  const items = linkedItems(text);
  if (items.some((item) => item.id === task.id)) return text;
  const added = `- [${task.completed ? 'x' : ' '}] ${task.title.replace(/\s+/g, ' ').trim()} ${linkTo(task.id)}`;

  const last = items.at(-1);
  if (last) {
    const lines = text.split('\n');
    let after = last.line;
    // Whatever is indented below an item belongs to it.
    while (after < lines.length && /^[ \t]+\S/.test(lines[after])) after += 1;
    lines.splice(after, 0, added);
    return lines.join('\n');
  }
  const body = text.trimEnd();
  if (!body) return `${added}\n`;
  const inList = /^\s*(?:[-*+]|\d+[.)])\s/.test(body.slice(body.lastIndexOf('\n') + 1));
  return `${body}${inList ? '\n' : '\n\n'}${added}\n`;
}

/**
 * The text with an item linked to the task just made from it. Lines may have moved while it
 * was being made, so it's the nearest one that reads the same. Null if there isn't one.
 */
export function linkItem(text: string, line: number, words: string, id: string): string | null {
  const lines = text.split('\n');
  let found = -1;
  lines.forEach((candidate, index) => {
    if (candidate !== words) return;
    if (found < 0 || Math.abs(index + 1 - line) < Math.abs(found + 1 - line)) found = index;
  });
  if (found < 0) return null;
  lines[found] = `${words.trimEnd()} ${linkTo(id)}`;
  return lines.join('\n');
}

/**
 * Whether a task is done, when the Planner and the notes it's in may say different things.
 * `agreed` is what they all said last time, so whichever says otherwise is what changed since.
 */
export function settleDone(inPlanner: boolean, inNotes: boolean[], agreed: boolean | undefined): boolean {
  if (agreed === undefined || inPlanner !== agreed) return inPlanner;
  return inNotes.some((done) => done !== agreed) ? !agreed : agreed;
}
