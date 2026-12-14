import { derived, writable } from 'svelte/store';
import { savedList } from '$lib/data/savedList';

/** A piece of code kept in the Snippets tool. */
export interface Snippet {
  id: string;
  title: string;
  /** A language id from SNIPPET_LANGUAGES. */
  language: string;
  code: string;
  /** Labels to sort it by, like "Query" or "Start script". */
  tags: string[];
  /** When it was last changed, in milliseconds. */
  updated: number;
}

/** The languages a snippet can be in, by highlight.js name. */
export const SNIPPET_LANGUAGES = [
  { id: 'plaintext', label: 'Plain text' },
  { id: 'bash', label: 'Bash' },
  { id: 'powershell', label: 'PowerShell' },
  { id: 'dos', label: 'Command Prompt' },
  { id: 'javascript', label: 'JavaScript' },
  { id: 'typescript', label: 'TypeScript' },
  { id: 'python', label: 'Python' },
  { id: 'lua', label: 'Lua' },
  { id: 'rust', label: 'Rust' },
  { id: 'go', label: 'Go' },
  { id: 'csharp', label: 'C#' },
  { id: 'java', label: 'Java' },
  { id: 'sql', label: 'SQL' },
  { id: 'json', label: 'JSON' },
  { id: 'yaml', label: 'YAML' },
  { id: 'xml', label: 'HTML / XML' },
  { id: 'css', label: 'CSS' },
  { id: 'markdown', label: 'Markdown' },
] as const;

const STORAGE_KEY = 'code-snippets';

const isSnippet = (s: unknown): s is Snippet => {
  const { id, title, language, code, updated } = (s ?? {}) as Snippet;
  return (
    typeof id === 'string' &&
    typeof title === 'string' &&
    typeof language === 'string' &&
    typeof code === 'string' &&
    typeof updated === 'number'
  );
};

/** Snippets saved before there were tags have none. */
const withTags = (s: Snippet): Snippet => ({
  ...s,
  tags: Array.isArray(s.tags) ? s.tags.filter((t): t is string => typeof t === 'string') : [],
});

/** Spaces tidied, so that "  start   script " and "start script" are the same tag. */
export const cleanTag = (tag: string) => tag.trim().replace(/\s+/g, ' ');

/** Tags are the same whatever their case. */
export const sameTag = (a: string, b: string) => cleanTag(a).toLowerCase() === cleanTag(b).toLowerCase();

function createStore() {
  const { subscribe, update: change } = savedList<Snippet>('snippet', {
    legacy: { key: STORAGE_KEY, read: (saved) => (Array.isArray(saved) ? saved.filter(isSnippet).map(withTags) : []) },
  });

  return {
    subscribe,
    /** Makes an empty one at the top of the list and gives back its id. */
    add(language = 'plaintext'): string {
      const snippet: Snippet = { id: crypto.randomUUID(), title: '', language, code: '', tags: [], updated: Date.now() };
      change((list) => [snippet, ...list]);
      return snippet.id;
    },
    edit: (id: string, changes: Partial<Omit<Snippet, 'id' | 'updated'>>) =>
      change((list) => list.map((s) => (s.id === id ? { ...s, ...changes, updated: Date.now() } : s))),
    remove: (id: string) => change((list) => list.filter((s) => s.id !== id)),
  };
}

export const snippets = createStore();

/** A snippet that another tool, like the Project page, wants the Snippets tool to open. */
export const snippetToOpen = writable<string | null>(null);

/** Every tag in use, A to Z, with how many snippets have it. A tag no snippet has any more is gone. */
export const snippetTags = derived(snippets, ($snippets) => {
  const counts = new Map<string, { name: string; count: number }>();
  for (const s of $snippets) {
    for (const tag of s.tags) {
      const key = tag.toLowerCase();
      const entry = counts.get(key);
      if (entry) entry.count++;
      else counts.set(key, { name: tag, count: 1 });
    }
  }
  return [...counts.values()].sort((a, b) => a.name.localeCompare(b.name, undefined, { sensitivity: 'base' }));
});

/** A color for a tag that stays the same every time, so that tags are told apart at a glance. */
export function tagHue(tag: string): number {
  let hash = 0;
  for (const ch of tag.toLowerCase()) hash = (hash * 31 + ch.charCodeAt(0)) | 0;
  return Math.abs(hash) % 360;
}
