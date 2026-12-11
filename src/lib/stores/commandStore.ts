import { writable, type Readable } from 'svelte/store';

/** Something the command palette can do. */
export type Command = {
  /** Stays the same between runs, as recently used commands are remembered by it. */
  id: string;
  title: string;
  group: string;
  /** Other words it can be found by. */
  keywords?: string;
  /** Shown on the right, like Ctrl+S, or "In use". */
  shortcut?: string;
  /** Tells it apart from others with the same title, like the folder a file is in. */
  detail?: string;
  /** Whether a tool's command is also offered while another tool is on screen. */
  anywhere?: boolean;
} & (
  | { run: () => unknown; next?: undefined }
  /** It needs something picked or typed first, which the palette then asks for. */
  | { next: () => Step; run?: undefined }
);

/** What the palette asks for once a command has been picked. */
export type Step = {
  title: string | Readable<string>;
  placeholder: string;
  /** What to pick from: null while it's being looked up, or a text when there's nothing. */
  list?: Readable<Command[] | string | null>;
  /** Commands that do something with what's typed. They go first. */
  typed?: (text: string) => Command[];
};

export const paletteOpen = writable(false);

/** Commands of no tool in particular are registered under this. */
export const EVERYWHERE = '*';

/** The commands of each tool. Unless they say otherwise, they're for while it's on screen. */
export const toolCommands = writable<Record<string, Command[]>>({});

/** Adds commands to a tool's, and returns how to take them away. */
export function registerToolCommands(view: string, commands: Command[]): () => void {
  toolCommands.update((all) => ({ ...all, [view]: [...(all[view] ?? []), ...commands] }));
  return () =>
    toolCommands.update((all) => ({ ...all, [view]: (all[view] ?? []).filter((command) => !commands.includes(command)) }));
}

const RECENT_KEY = 'command-palette-recent';
const MAX_RECENT = 5;

/** Ids of the commands used last, newest first. */
export const recentCommands = writable<string[]>(loadRecent());

function loadRecent(): string[] {
  try {
    const saved = JSON.parse(localStorage.getItem(RECENT_KEY) ?? '[]');
    return Array.isArray(saved) ? saved.filter((id) => typeof id === 'string').slice(0, MAX_RECENT) : [];
  } catch {
    return [];
  }
}

export function rememberCommand(id: string) {
  recentCommands.update((list) => {
    const next = [id, ...list.filter((other) => other !== id)].slice(0, MAX_RECENT);
    localStorage.setItem(RECENT_KEY, JSON.stringify(next));
    return next;
  });
}

/** How well some text fits a word typed: higher is better, null is not at all. */
function scoreWord(word: string, text: string): number | null {
  const at = text.indexOf(word);
  if (at === 0) return 100;
  if (at > 0) return /[\s/_:-]/.test(text[at - 1]) ? 80 : 60;
  if (word.length < 2) return null;
  // The letters in order with others between, so "gc" finds "Gantt Chart".
  let from = 0;
  let spread = 0;
  for (const letter of word) {
    const found = text.indexOf(letter, from);
    if (found < 0) return null;
    spread += found - from;
    from = found + 1;
  }
  return Math.max(10, 40 - spread);
}

/** How well a command fits what's typed. Every word has to fit somewhere. */
export function scoreCommand(query: string, command: Pick<Command, 'title' | 'group' | 'keywords'>): number | null {
  const title = command.title.toLowerCase();
  const other = `${command.group} ${command.keywords ?? ''}`.toLowerCase();
  let total = 0;
  for (const word of query.toLowerCase().split(/\s+/).filter(Boolean)) {
    const inTitle = scoreWord(word, title);
    const inOther = other.includes(word) ? 30 : null;
    if (inTitle === null && inOther === null) return null;
    total += Math.max(inTitle ?? 0, inOther ?? 0);
  }
  return total;
}

/** The commands that fit, best first, keeping their order when they fit as well as each other. */
export function searchCommands<T extends Pick<Command, 'title' | 'group' | 'keywords'>>(query: string, commands: T[]): T[] {
  return commands
    .map((command) => ({ command, score: scoreCommand(query, command) }))
    .filter((found): found is { command: T; score: number } => found.score !== null)
    .sort((a, b) => b.score - a.score)
    .map((found) => found.command);
}
