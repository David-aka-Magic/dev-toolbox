import { derived, get, writable } from 'svelte/store';
import { invoke } from '@tauri-apps/api/core';
import { settings } from '$lib/stores/settingsStore';
import { forgetLinkedTarget, retargetLinks } from '$lib/stores/projectStore';
import { stickyNotes, updateStickyNote } from '$lib/stores/stickyNoteStore';
import { graphColorsFile, parseGraphColors, type GraphColors } from '$lib/utils/graphColors';
import { detectLineEnding, editorTextToFileText } from '$lib/utils/editorText';
import {
  noteName,
  parentOf,
  parseVaultColors,
  renameColorInText,
  rewriteLinks,
  setVaultTextColors,
  vaultColorsFile,
  type TextNote,
  type VaultColor,
} from '$lib/utils/vaultLinks';

type VaultContents = { root: string; nodes: string[]; notes: TextNote[]; images: string[]; colors: string | null; graph: string | null };

const COLORS_FILE = '.vault-colors.json';
const GRAPH_FILE = '.vault-graph.json';

export const vaultRoot = writable('');
export const vaultNodes = writable<string[]>([]);
/** A node that another tool, like the Project page, wants the Vault to show in its tree. */
export const vaultNodeToShow = writable<string | null>(null);
export const vaultNotes = writable<TextNote[]>([]);
export const vaultImages = writable<string[]>([]);
/** This vault's own named text colors. */
export const vaultColors = writable<VaultColor[]>([]);
/** The colors chosen for circles in this vault's graph. */
export const graphColors = writable<GraphColors>(new Map());
/** Goes up when a note's text was changed by something other than typing. */
export const openNoteVersion = writable(0);
/** A line for the editor showing that note to go to. */
export const pendingLine = writable<{ path: string; line: number } | null>(null);

/**
 * A picture waiting to be moved to another note, while the note to move it to is picked.
 * remove() takes it out of the note it's in, and says whether it could.
 */
export type PictureMove = { note: string; text: string; remove: () => boolean };
export const pictureToMove = writable<PictureMove | null>(null);

/** The picture being shown large, to zoom in on. */
export const pictureToView = writable<{ src: string; name: string } | null>(null);

// ── Tabs and panes ───────────────────────────────────────────────────────────
// Each tab has its own Back and Forward. A note is only ever open in one tab, so that two
// editors can't overwrite each other: opening it again goes to the tab it's in.

/** Stands in for a note's path in a tab that shows the graph. */
export const GRAPH_TAB = '::graph';

export type VaultTab = { id: number; history: string[]; index: number };
export type VaultPane = { id: number; tabs: VaultTab[]; active: number | null };
export type VaultLayout = { panes: VaultPane[]; focused: number };
/** Where to open a note: in the current tab, in a new one, or in the other pane. */
export type OpenWhere = 'current' | 'tab' | 'side';

const MAX_PANES = 2;
const LAYOUT_KEY = 'vault-layout';

let nextId = 1;
const newPane = (): VaultPane => ({ id: nextId++, tabs: [], active: null });
function freshLayout(): VaultLayout {
  const pane = newPane();
  return { panes: [pane], focused: pane.id };
}

export const vaultLayout = writable<VaultLayout>(freshLayout());
export const tabPath = (tab: VaultTab) => tab.history[tab.index];
export const activeTab = (pane: VaultPane) => pane.tabs.find((tab) => tab.id === pane.active) ?? null;

/** The note in the tab being worked in, or null if that isn't a note. */
export const openNotePath = derived(vaultLayout, (layout) => {
  const pane = layout.panes.find((candidate) => candidate.id === layout.focused);
  const tab = pane && activeTab(pane);
  const path = tab ? tabPath(tab) : null;
  return path === GRAPH_TAB ? null : path;
});

/** The note most recently worked in, which the graph centers on while it's showing. */
export const lastNotePath = (() => {
  let last: string | null = null;
  return derived(openNotePath, (path) => {
    if (path) last = path;
    return last;
  });
})();

/** Removes empty panes and makes sure that something sensible is active and focused. */
function tidy(layout: VaultLayout): VaultLayout {
  let panes = layout.panes.map((pane) => ({
    ...pane,
    active: pane.tabs.some((tab) => tab.id === pane.active) ? pane.active : (pane.tabs.at(-1)?.id ?? null),
  }));
  const filled = panes.filter((pane) => pane.tabs.length);
  // One pane may stay empty, but only if a split was asked for and the other has something.
  if (panes.length > 1 && filled.length === 0) panes = [panes[0]];
  const focused = panes.some((pane) => pane.id === layout.focused) ? layout.focused : panes[0].id;
  return { panes, focused };
}

function findTabWith(layout: VaultLayout, path: string): { pane: VaultPane; tab: VaultTab } | null {
  for (const pane of layout.panes) {
    for (const tab of pane.tabs) if (tabPath(tab) === path) return { pane, tab };
  }
  return null;
}

export function focusPane(paneId: number) {
  vaultLayout.update((layout) => (layout.focused === paneId ? layout : { ...layout, focused: paneId }));
}

export function activateTab(paneId: number, tabId: number) {
  vaultLayout.update((layout) => ({
    focused: paneId,
    panes: layout.panes.map((pane) => (pane.id === paneId ? { ...pane, active: tabId } : pane)),
  }));
}

export async function closeTab(paneId: number, tabId: number) {
  await flushEditors();
  vaultLayout.update((layout) => {
    const panes = layout.panes.map((pane) => {
      if (pane.id !== paneId) return pane;
      const at = pane.tabs.findIndex((tab) => tab.id === tabId);
      const tabs = pane.tabs.filter((tab) => tab.id !== tabId);
      // The next tab along takes over, as in a browser.
      const active = pane.active === tabId ? (tabs[Math.min(at, tabs.length - 1)]?.id ?? null) : pane.active;
      return { ...pane, tabs, active };
    });
    // A pane with nothing left closes, unless it's the only one.
    const kept = panes.length > 1 ? panes.filter((pane) => pane.tabs.length) : panes;
    return tidy({ ...layout, panes: kept.length ? kept : [panes[0]] });
  });
}

/** Moves a tab within its pane or over to the other one. */
export async function moveTab(fromPaneId: number, tabId: number, toPaneId: number, index: number) {
  await flushEditors();
  vaultLayout.update((layout) => {
    const tab = layout.panes.find((pane) => pane.id === fromPaneId)?.tabs.find((t) => t.id === tabId);
    if (!tab) return layout;
    const panes = layout.panes.map((pane) => {
      let tabs = pane.tabs;
      if (pane.id === fromPaneId) tabs = tabs.filter((t) => t.id !== tabId);
      if (pane.id === toPaneId) {
        tabs = [...tabs];
        tabs.splice(Math.min(index, tabs.length), 0, tab);
      }
      return { ...pane, tabs, active: pane.id === toPaneId ? tabId : pane.active };
    });
    return tidy({ focused: toPaneId, panes: panes.length > 1 ? panes.filter((pane) => pane.tabs.length) : panes });
  });
}

/** Makes a second pane, taking the current tab along if there are others to leave behind. */
export async function splitPane() {
  await flushEditors();
  vaultLayout.update((layout) => {
    if (layout.panes.length >= MAX_PANES) return layout;
    const source = layout.panes[0];
    const target = newPane();
    const moving = source.tabs.length > 1 ? activeTab(source) : null;
    if (moving) {
      target.tabs = [moving];
      target.active = moving.id;
    }
    const left = moving ? { ...source, tabs: source.tabs.filter((tab) => tab.id !== moving.id) } : source;
    return tidy({ panes: [left, target], focused: target.id });
  });
}

/** Back to one pane, keeping every tab. */
export async function unsplitPane() {
  await flushEditors();
  vaultLayout.update((layout) => {
    if (layout.panes.length < 2) return layout;
    const [first, second] = layout.panes;
    const merged = { ...first, tabs: [...first.tabs, ...second.tabs], active: first.active ?? second.active };
    return tidy({ panes: [merged], focused: merged.id });
  });
}

export function cycleTab(direction: 1 | -1) {
  vaultLayout.update((layout) => ({
    ...layout,
    panes: layout.panes.map((pane) => {
      if (pane.id !== layout.focused || pane.tabs.length < 2) return pane;
      const at = pane.tabs.findIndex((tab) => tab.id === pane.active);
      return { ...pane, active: pane.tabs[(at + direction + pane.tabs.length) % pane.tabs.length].id };
    }),
  }));
}

function rememberLayout(layout: VaultLayout) {
  const saved = {
    root: get(vaultRoot),
    focusedIndex: layout.panes.findIndex((pane) => pane.id === layout.focused),
    panes: layout.panes.map((pane) => ({
      activeIndex: pane.tabs.findIndex((tab) => tab.id === pane.active),
      tabs: pane.tabs.map((tab) => ({ history: tab.history, index: tab.index })),
    })),
  };
  localStorage.setItem(LAYOUT_KEY, JSON.stringify(saved));
}

/** Puts back the tabs from last time, for the same vault. */
function restoreLayout(root: string) {
  try {
    const saved = JSON.parse(localStorage.getItem(LAYOUT_KEY) ?? 'null');
    if (!saved || saved.root !== root) return;
    const panes: VaultPane[] = saved.panes.map((pane: any) => {
      const tabs: VaultTab[] = pane.tabs.map((tab: any) => ({ id: nextId++, history: tab.history, index: tab.index }));
      return { id: nextId++, tabs, active: tabs[pane.activeIndex]?.id ?? null };
    });
    if (panes.length) vaultLayout.set({ panes, focused: (panes[saved.focusedIndex] ?? panes[0]).id });
  } catch {
    // Nothing worth keeping, so it starts with no tabs.
  }
}

/** Takes away notes that no longer exist from every tab, closing tabs left with nothing. */
function dropMissingNotes() {
  const exists = (path: string) => path === GRAPH_TAB || noteText(path) !== null;
  vaultLayout.update((layout) => {
    const panes = layout.panes.map((pane) => {
      const tabs = pane.tabs
        .map((tab) => {
          const history = tab.history.filter(exists);
          if (history.length === tab.history.length) return tab;
          const current = tabPath(tab);
          const index = history.indexOf(current);
          const before = tab.history.slice(0, tab.index).filter(exists).length;
          return { ...tab, history, index: index >= 0 ? index : Math.max(0, before - 1) };
        })
        .filter((tab) => tab.history.length);
      return { ...pane, tabs };
    });
    const changed = panes.some((pane, i) => pane.tabs !== layout.panes[i].tabs && pane.tabs.length !== layout.panes[i].tabs.length);
    const kept = changed && panes.length > 1 ? panes.filter((pane) => pane.tabs.length) : panes;
    return tidy({ ...layout, panes: kept.length ? kept : [panes[0]] });
  });
}

// ── Saving ───────────────────────────────────────────────────────────────────

// Each editor's way to get typing that's waiting to be saved onto the disk.
const editorFlushes = new Set<() => Promise<void>>();
export function addEditorFlush(flush: () => Promise<void>) {
  editorFlushes.add(flush);
  return () => editorFlushes.delete(flush);
}
async function flushEditors() {
  await Promise.all([...editorFlushes].map((flush) => flush()));
}

/** Changes a note's text in the editor showing it. Returns false if that editor isn't. */
export type EditorEdit = (path: string, change: (text: string) => string, undoable: boolean) => boolean;
const editorEdits = new Set<EditorEdit>();
export function addEditorEdit(edit: EditorEdit) {
  editorEdits.add(edit);
  return () => editorEdits.delete(edit);
}

/** The folder the Vault is in, whether or not it has been read yet. */
export async function vaultFolder(): Promise<string> {
  return get(settings).vaultPath || (await invoke<string>('vault_default_root'));
}

let restoredFor: string | null = null;
let rememberingLayout = false;

// One at a time, so that an older look at the vault can't replace a newer one.
let loads: Promise<void> = Promise.resolve();

/** Reads the vault again, picking up changes made outside the app. */
export function loadVault(): Promise<void> {
  const loading = loads.then(readVault);
  loads = loading.catch(() => {});
  return loading;
}

/** Settles once nothing is being read and everything typed so far is saved. */
export async function vaultReady() {
  await loads;
  await flushEditors();
}

async function readVault() {
  await flushEditors();
  await graphSaves;
  const root = await vaultFolder();
  const contents = await invoke<VaultContents>('vault_load', { root });

  const oldNotes = get(vaultNotes);
  const openPaths = new Set(get(vaultLayout).panes.flatMap((pane) => pane.tabs.map(tabPath)));

  if (restoredFor !== null && restoredFor !== root) vaultLayout.set(freshLayout());
  vaultRoot.set(root);
  vaultNodes.set(contents.nodes);
  vaultNotes.set(contents.notes);
  vaultImages.set(contents.images);
  showColors(parseVaultColors(contents.colors));
  graphColors.set(parseGraphColors(contents.graph));

  if (restoredFor !== root) {
    restoredFor = root;
    restoreLayout(root);
  }
  dropMissingNotes();
  if (!rememberingLayout) {
    rememberingLayout = true;
    vaultLayout.subscribe(rememberLayout);
  }

  const changed = contents.notes.some(
    (note) => openPaths.has(note.path) && oldNotes.find((old) => old.path === note.path)?.content !== note.content,
  );
  if (changed) openNoteVersion.update((version) => version + 1);
}

/** Reads the vault if it hasn't been yet, for when it's needed without the Vault tool open. */
export async function ensureVaultLoaded() {
  if (get(vaultRoot) !== (await vaultFolder())) await loadVault();
}

function showColors(colors: VaultColor[]) {
  setVaultTextColors(colors);
  vaultColors.set(colors);
}

async function saveColors(colors: VaultColor[]) {
  await invoke('vault_write_note', { root: get(vaultRoot), path: COLORS_FILE, content: vaultColorsFile(colors) });
  showColors(colors);
}

export async function addVaultColors(colors: VaultColor[]) {
  if (colors.length) await saveColors([...get(vaultColors), ...colors]);
}

export async function recolorVaultColor(name: string, value: string) {
  await saveColors(get(vaultColors).map((color) => (color.name === name ? { ...color, value } : color)));
}

export async function deleteVaultColor(name: string) {
  await saveColors(get(vaultColors).filter((color) => color.name !== name));
}

/**
 * Renames a color, and updates every note that uses it, as notes refer to colors by name.
 * Returns how many notes changed.
 */
export async function renameVaultColor(name: string, newName: string): Promise<number> {
  if (get(vaultColors).some((color) => color.name === newName)) throw new Error(`You already have a color called ${newName}.`);
  await flushEditors();
  const root = get(vaultRoot);
  const failures: string[] = [];
  let changed = 0;
  for (const note of get(vaultNotes)) {
    if (note.content === null) continue;
    const updated = renameColorInText(note.content, name, newName);
    if (updated === note.content) continue;
    try {
      await invoke('vault_write_note', { root, path: note.path, content: updated });
      changed += 1;
    } catch {
      failures.push(noteName(note.path));
    }
  }
  await saveColors(get(vaultColors).map((color) => (color.name === name ? { ...color, name: newName } : color)));
  await loadVault();
  openNoteVersion.update((version) => version + 1);
  if (failures.length) throw new Error(`Renamed, but these notes couldn't be updated: ${failures.join(', ')}`);
  return changed;
}

/** Settles once the graph's colors are on the disk. Saved one at a time, so the last choice wins. */
let graphSaves: Promise<void> = Promise.resolve();

function saveGraphColors(): Promise<void> {
  const root = get(vaultRoot);
  const content = graphColorsFile(get(graphColors));
  const saving = graphSaves.then(() => invoke<void>('vault_write_note', { root, path: GRAPH_FILE, content }));
  graphSaves = saving.catch((e) => console.error("Could not save the graph's colors:", e));
  return saving;
}

/**
 * Colors a circle in the graph, or with null, lets it have its automatic color again. Not
 * saved while a color is still being picked.
 */
export async function setGraphColor(path: string, color: string | null, save = true) {
  graphColors.update((colors) => {
    const next = new Map(colors);
    if (color) next.set(path, color);
    else next.delete(path);
    return next;
  });
  if (save) await saveGraphColors();
}

export function noteText(path: string): string | null {
  return get(vaultNotes).find((note) => note.path === path)?.content ?? null;
}

/**
 * Writes what's in the editor, keeping the file's line endings, and gives back what was
 * saved. `base` is the file's text the editing started from. If the file has changed
 * since, as when a sync brought a teammate's edit, the two are merged rather than this
 * replacing it, and the merge is what's saved.
 */
export async function saveNote(path: string, editorText: string, base: string | null = noteText(path)): Promise<string> {
  const old = noteText(path);
  const text = editorTextToFileText(editorText, old === null ? '\n' : detectLineEnding(old));
  if (text === old && text === base) return text;
  const saved = await invoke<string>('vault_write_note', { root: get(vaultRoot), path, content: text, expected: base });
  vaultNotes.update((notes) => notes.map((note) => (note.path === path ? { ...note, content: saved } : note)));
  if (saved !== text) openNoteVersion.update((version) => version + 1);
  return saved;
}

/**
 * Changes part of a note from outside its editor. If it's showing, the change is made there,
 * so that the cursor stays put and nothing being typed is lost.
 */
export async function editNote(path: string, change: (text: string) => string, undoable: boolean) {
  await vaultReady();
  for (const edit of editorEdits) if (edit(path, change, undoable)) return;
  const old = noteText(path);
  if (old === null) throw new Error(`${noteName(path)} isn't in the vault any more.`);
  await saveNote(path, change(old.replace(/\r\n?/g, '\n')));
  // An editor may have opened it meanwhile.
  openNoteVersion.update((version) => version + 1);
}

/** Saves a picture into the vault and returns where it went. */
export async function saveAttachment(name: string, data: string): Promise<string> {
  const path = await invoke<string>('vault_save_attachment', { root: get(vaultRoot), name, data });
  vaultImages.update((images) => [...images, path]);
  return path;
}

/**
 * Adds a line to the end of a note, keeping its line endings. Open editors save first and
 * then pick up the new text, so nothing typed is lost.
 */
export async function appendToNote(path: string, line: string) {
  await flushEditors();
  const old = noteText(path);
  if (old === null) throw new Error(`${noteName(path)} isn't in the vault any more.`);
  const eol = detectLineEnding(old);
  const start = old === '' || old.endsWith('\n') ? old : old + eol;
  await invoke('vault_write_note', { root: get(vaultRoot), path, content: start + line + eol });
  await loadVault();
}

/** Opens a note, or the graph. If it's already in a tab, that tab comes to the front. */
export async function openNote(path: string, line: number | null = null, where: OpenWhere = 'current') {
  await flushEditors();
  if (path !== GRAPH_TAB && noteText(path) === null) {
    throw new Error(`${noteName(path)} isn't a text file, so it can't be opened here.`);
  }
  vaultLayout.update((layout) => {
    const existing = findTabWith(layout, path);
    if (existing) {
      return {
        focused: existing.pane.id,
        panes: layout.panes.map((pane) => (pane.id === existing.pane.id ? { ...pane, active: existing.tab.id } : pane)),
      };
    }

    let { panes, focused } = layout;
    if (where === 'side') {
      let other = panes.find((pane) => pane.id !== focused);
      if (!other) {
        other = newPane();
        panes = [...panes, other];
      }
      focused = other.id;
    }
    const pane = panes.find((candidate) => candidate.id === focused)!;
    const current = activeTab(pane);

    if (where === 'current' && current) {
      const kept = current.history.slice(0, current.index + 1);
      const tab = { ...current, history: [...kept, path], index: kept.length };
      return { focused, panes: panes.map((p) => (p.id === pane.id ? { ...p, tabs: p.tabs.map((t) => (t.id === tab.id ? tab : t)) } : p)) };
    }

    const tab: VaultTab = { id: nextId++, history: [path], index: 0 };
    const at = pane.tabs.findIndex((t) => t.id === pane.active);
    const tabs = [...pane.tabs];
    tabs.splice(at + 1, 0, tab);
    return { focused, panes: panes.map((p) => (p.id === pane.id ? { ...p, tabs, active: tab.id } : p)) };
  });
  if (line !== null) pendingLine.set({ path, line });
}

/** Back or Forward in the current tab. */
export async function stepHistory(direction: -1 | 1) {
  await flushEditors();
  const layout = get(vaultLayout);
  const pane = layout.panes.find((candidate) => candidate.id === layout.focused);
  const tab = pane && activeTab(pane);
  if (!pane || !tab) return;
  const index = tab.index + direction;
  if (index < 0 || index >= tab.history.length) return;
  // It may be open in another tab by now, which is where it should open.
  const elsewhere = findTabWith(layout, tab.history[index]);
  if (elsewhere) {
    activateTab(elsewhere.pane.id, elsewhere.tab.id);
    return;
  }
  vaultLayout.update((current) => ({
    ...current,
    panes: current.panes.map((p) =>
      p.id === pane.id ? { ...p, tabs: p.tabs.map((t) => (t.id === tab.id ? { ...t, index } : t)) } : p,
    ),
  }));
}

export async function createNote(node: string, name: string, where: OpenWhere = 'tab'): Promise<string> {
  await flushEditors();
  const path = await invoke<string>('vault_create_note', { root: get(vaultRoot), node, name, content: '' });
  await loadVault();
  await openNote(path, null, where);
  return path;
}

export async function createNode(parent: string, name: string): Promise<string> {
  const path = await invoke<string>('vault_create_node', { root: get(vaultRoot), parent, name });
  await loadVault();
  return path;
}

/**
 * Renames or moves a note or node, and updates the links in every note to match.
 * Returns the new path.
 */
export async function moveEntry(path: string, parent: string, name: string): Promise<string> {
  await flushEditors();
  const root = get(vaultRoot);
  const notes = get(vaultNotes);
  const isNode = get(vaultNodes).includes(path);
  const newPath = await invoke<string>('vault_move', { root, path, parent, name });
  if (isNode) retargetLinks('vault-node', path, newPath).catch((e) => console.error('Could not move the project links:', e));

  const moved = (old: string) => {
    if (old === path) return newPath;
    return isNode && old.startsWith(`${path}/`) ? newPath + old.slice(path.length) : old;
  };
  const moves = new Map(notes.filter((note) => moved(note.path) !== note.path).map((note) => [note.path, moved(note.path)]));
  const oldPaths = notes.map((note) => note.path);
  const newPaths = oldPaths.map(moved);

  const failures: string[] = [];
  for (const note of notes) {
    if (note.content === null) continue;
    const updated = rewriteLinks(note.content, note.path, moved(note.path), oldPaths, newPaths, moves);
    if (updated === note.content) continue;
    try {
      await invoke('vault_write_note', { root, path: moved(note.path), content: updated });
    } catch {
      failures.push(noteName(note.path));
    }
  }

  // Sticky notes aren't in any node, so their links are read from the top of the vault.
  for (const sticky of get(stickyNotes)) {
    const updated = rewriteLinks(sticky.text, '', '', oldPaths, newPaths, moves);
    if (updated === sticky.text) continue;
    try {
      await updateStickyNote(sticky.id, { text: updated });
    } catch {
      failures.push('a sticky note');
    }
  }

  // Circles in the graph keep their colors.
  const colors = get(graphColors);
  if ([...colors.keys()].some((old) => moved(old) !== old)) {
    graphColors.set(new Map([...colors].map(([old, color]) => [moved(old), color])));
    await saveGraphColors().catch(() => {});
  }

  // The files are in their new places, so the tabs have to be before the vault is read again.
  vaultLayout.update((layout) => ({
    ...layout,
    panes: layout.panes.map((pane) => ({
      ...pane,
      tabs: pane.tabs.map((tab) => ({ ...tab, history: tab.history.map(moved) })),
    })),
  }));
  await loadVault();
  openNoteVersion.update((version) => version + 1);

  if (failures.length) throw new Error(`Moved, but links couldn't be updated in: ${failures.join(', ')}`);
  return newPath;
}

/** Sends a note or node to the Recycle Bin. */
export async function trashEntry(path: string) {
  await flushEditors();
  const isNode = get(vaultNodes).includes(path);
  await invoke('vault_trash', { root: get(vaultRoot), path });
  if (isNode) forgetLinkedTarget('vault-node', path).catch((e) => console.error('Could not unlink the node:', e));
  await loadVault();
}

export const nodeOfOpenNote = () => {
  const open = get(openNotePath);
  return open ? parentOf(open) : '';
};
