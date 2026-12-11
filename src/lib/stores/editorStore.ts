import { get, writable } from 'svelte/store';
import { invoke } from '@tauri-apps/api/core';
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

const samePath = (a: string, b: string) =>
  a.replace(/\//g, '\\').toLowerCase() === b.replace(/\//g, '\\').toLowerCase();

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
