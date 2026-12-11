// What joins the Vault and sticky notes. A sticky note leads to a Vault note with the
// same [[link]] the Vault uses, and a Vault note leads to a sticky note with [words](sticky:id).
import { derived, get, writable } from 'svelte/store';
import { invoke } from '@tauri-apps/api/core';
import { settings } from '$lib/stores/settingsStore';
import { runCodeInTerminal } from '$lib/stores/terminalStore';
import { currentView } from '$lib/stores/viewStore';
import { vaultFolder, vaultNotes } from '$lib/stores/vaultStore';
import {
  NOTE_COLORS,
  NOTE_SIZES,
  createStickyNote,
  focusFloatingStickyNote,
  stickyNotes,
  stickyNoteToShow,
  type StickyNoteSize,
} from '$lib/stores/stickyNoteStore';
import { checklistItem } from '$lib/utils/checklist';
import { sizeThatFits } from '$lib/utils/noteFit';
import { linkTargetFor, noteName, resolveLink } from '$lib/utils/vaultLinks';

const STICKY_URL = 'sticky:';
const TITLE_LENGTH = 40;
/** New notes step down and across from the corner, so that none lands exactly on the last. */
const CASCADE_START = 24;
const CASCADE_STEP = 28;
const CASCADE_STEPS = 8;

export const stickyIdFromUrl = (url: string) => (url.startsWith(STICKY_URL) ? url.slice(STICKY_URL.length) : null);
export const stickyUrl = (id: string) => `${STICKY_URL}${id}`;

// ── Notes a sticky note can link to ──────────────────────────────────────────
// A floating sticky note is its own window with its own stores, so it asks for the list
// itself. It's only asked for once a note has a link, since reading the vault makes its
// folder if there isn't one, and nothing should appear in Documents until it's wanted.

/** Null until the vault has been read. */
export const linkablePaths = writable<string[] | null>(null);
let asking: Promise<void> | null = null;
let watchingFocus = false;

function readLinkablePaths() {
  asking ??= vaultFolder()
    .then((root) => invoke<{ notes: { path: string }[] }>('vault_load', { root }))
    .then(({ notes }) => linkablePaths.set(notes.map((note) => note.path)))
    .catch((e) => console.error('Could not read the Vault for sticky note links:', e))
    .finally(() => {
      asking = null;
    });
}

export function wantLinkablePaths() {
  if (watchingFocus) return;
  watchingFocus = true;
  readLinkablePaths();
  window.addEventListener('focus', readLinkablePaths);
}

// The Vault tool knows sooner when it has changed something itself.
vaultNotes.subscribe((notes) => {
  if (notes.length && watchingFocus) linkablePaths.set(notes.map((note) => note.path));
});

/** What a [[link]] on a sticky note leads to. Treated as fine until the vault has been read. */
export function stickyLinkStatus(target: string, paths: string[] | null) {
  return paths ? resolveLink(target, '', paths).status : 'ok';
}

// ── From a Vault note to a sticky note ───────────────────────────────────────

/** Something short to call a sticky note: its first line that isn't a fence or a lone link. */
export function stickyTitle(text: string): string {
  const line = text
    .split(/\r?\n/)
    .map((part) => (checklistItem(part)?.words ?? part).trim())
    .find((part) => part && !/^```\S*$/.test(part) && !/^\[\[[^\]]*\]\]$/.test(part));
  return (line ?? '').replace(/```/g, '').replace(/[[\]]/g, '').trim().slice(0, TITLE_LENGTH);
}

/** The sticky note already holding this code as a code block, if there is one. */
export function stickyHolding(code: string): string | null {
  const block = `\n${code}\n\`\`\``;
  return get(stickyNotes).find((note) => note.text.replace(/\r\n/g, '\n').includes(block))?.id ?? null;
}

/** Changes only when a note's words do, and not each time one is dragged. */
export const stickyWords = derived(stickyNotes, (notes) => notes.map((note) => `${note.id}\n${note.text}`).join('\n\n'));

export const stickyExists = (id: string) => get(stickyNotes).some((note) => note.id === id);

/** Bring a sticky note into view, on the board or in its own window. */
export async function showStickyNote(id: string) {
  const note = get(stickyNotes).find((candidate) => candidate.id === id);
  if (!note) throw new Error('That sticky note has been deleted.');
  if (note.popped_out) {
    await focusFloatingStickyNote(id);
    return;
  }
  currentView.set('notes');
  stickyNoteToShow.set(id);
}

/**
 * Make a sticky note from part of a Vault note, with a link back to it. A language of
 * null means ordinary words. It's a copy, so changing one doesn't change the other.
 */
export async function putOnStickyNote(content: string, language: string | null, fromPath: string) {
  const body = language === null ? content.trim() : `\`\`\`${language}\n${content}\n\`\`\``;
  const paths = get(vaultNotes).map((note) => note.path);
  return addStickyNote(`${body}\n[[${paths.includes(fromPath) ? linkTargetFor('', fromPath, paths) : noteName(fromPath)}]]`);
}

/** Make a sticky note without going to the board: in the usual color, and in a size that the text fits on. */
export function addStickyNote(text: string) {
  const { notesDefaultColor, notesDefaultSize } = get(settings);
  const count = get(stickyNotes).length;
  const color = notesDefaultColor === 'rotate' ? NOTE_COLORS[count % NOTE_COLORS.length] : notesDefaultColor;
  const order: StickyNoteSize[] = ['small', 'medium', 'large'];
  const sizes = order.slice(order.indexOf(notesDefaultSize));
  const size = sizeThatFits(text, sizes.map((name) => ({ name, ...NOTE_SIZES[name] })));
  const spot = CASCADE_START + (count % CASCADE_STEPS) * CASCADE_STEP;
  return createStickyNote(text, spot, spot, color, size);
}

/** Type a code block into a new terminal tab, running it too if Settings says to. */
export function runVaultCode(code: string, language: string): Promise<void> {
  currentView.set('terminal');
  return runCodeInTerminal(code, get(settings).vaultRunPressEnter, language);
}

// ── The command palette's way into the editor ────────────────────────────────

let focusedEditorAction: (() => void) | null = null;

/** The editor with the keyboard offers this, for the palette's "put on a sticky note". */
export function setFocusedEditorAction(action: (() => void) | null) {
  focusedEditorAction = action;
}

export function putFocusedSelectionOnStickyNote() {
  focusedEditorAction?.();
}
