import { get, writable } from 'svelte/store';
import { invoke } from '@tauri-apps/api/core';
import { confirmAction } from '$lib/utils/confirmDialog';
import { detectLineEnding, fileTextToEditorHtml, type LineEnding } from '$lib/utils/editorText';

export type EditorTab = {
  id: string;
  name: string;
  path: string | null;
  content: string;
  isDirty: boolean;
  lineEnding?: LineEnding;
};

const initialTab: EditorTab = {
  id: crypto.randomUUID(),
  name: 'Untitled',
  path: null,
  content: '',
  isDirty: false
};

export const editorTabs = writable<EditorTab[]>([initialTab]);
export const activeEditorTabId = writable<string>(initialTab.id);

export function newEditorTab() {
  const tab: EditorTab = { id: crypto.randomUUID(), name: 'Untitled', path: null, content: '', isDirty: false };
  editorTabs.update((tabs) => [...tabs, tab]);
  activeEditorTabId.set(tab.id);
}

/** Closes a tab, after asking if it isn't saved. The last one stays. */
export async function closeEditorTab(id: string) {
  const tab = get(editorTabs).find((t) => t.id === id);
  if (!tab || get(editorTabs).length === 1) return;
  if (tab.isDirty) {
    if (!(await confirmAction(`Close "${tab.name}" without saving?`, { title: 'Unsaved changes', confirm: 'Close without saving', danger: true }))) return;
  }
  const remaining = get(editorTabs).filter((t) => t.id !== id);
  editorTabs.set(remaining);
  if (get(activeEditorTabId) === id) activeEditorTabId.set(remaining[remaining.length - 1].id);
}

export const samePath = (a: string, b: string) =>
  a.replace(/\//g, '\\').toLowerCase() === b.replace(/\//g, '\\').toLowerCase();

/** A line to go to in a file once it's shown in the editor, counted from 1. */
export const editorLineToShow = writable<{ path: string; line: number } | null>(null);

/** Shows a file in the editor at a line, like one a log or an error message points to. */
export async function openFileInEditorAt(path: string, name: string, line: number) {
  await openFileInEditor(path, name);
  editorLineToShow.set({ path, line });
}

/**
 * Show a file in the editor, going to its tab if it's already open, so that two tabs
 * can't save over each other. Throws if the file can't be read as text.
 */
export async function openFileInEditor(path: string, name: string) {
  const open = get(editorTabs).find((tab) => tab.path && samePath(tab.path, path));
  if (open) {
    activeEditorTabId.set(open.id);
    return;
  }

  const text = await invoke<string>('read_file', { path }).catch((e) => {
    if (!String(e).includes('valid UTF-8')) throw e;
    throw `${name} isn't a text file, so the editor can't open it.`;
  });
  const tab: EditorTab = {
    id: crypto.randomUUID(),
    name,
    path,
    content: fileTextToEditorHtml(text),
    isDirty: false,
    lineEnding: detectLineEnding(text),
  };
  editorTabs.update((tabs) => [...tabs, tab]);
  activeEditorTabId.set(tab.id);
}

const isIn = (folder: string, path: string | null) =>
  !!path && path.replace(/\//g, '\\').toLowerCase().startsWith(`${folder.replace(/\//g, '\\').toLowerCase()}\\`);

/** The files in a folder that are open with changes that aren't saved. */
export const unsavedIn = (folder: string) =>
  get(editorTabs).filter((tab) => tab.isDirty && isIn(folder, tab.path)).map((tab) => tab.name);

/**
 * Read the open files in a folder again, after something else changed them. Otherwise the
 * old text would be saved over the new one.
 */
export async function rereadFilesIn(folder: string) {
  await Promise.all(
    get(editorTabs)
      .filter((tab) => !tab.isDirty && isIn(folder, tab.path))
      .map(async ({ id, path }) => {
        const text = await invoke<string>('read_file', { path }).catch(() => null);
        // A file that's gone stays open, but isn't put back unless it's saved somewhere.
        const changes: Partial<EditorTab> =
          text === null
            ? { path: null, isDirty: true }
            : { content: fileTextToEditorHtml(text), lineEnding: detectLineEnding(text) };
        editorTabs.update((tabs) => tabs.map((tab) => (tab.id === id && !tab.isDirty ? { ...tab, ...changes } : tab)));
      })
  );
}
