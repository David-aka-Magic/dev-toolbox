import { writable } from 'svelte/store';
import { invoke } from '@tauri-apps/api/core';
import { emitTo, listen } from '@tauri-apps/api/event';

export type StickyNoteSize = 'small' | 'medium' | 'large';

/** Matches StickyNote in src-tauri/src/sticky_db.rs */
export interface StickyNote {
  id: string;
  text: string;
  color: string;
  x: number;
  y: number;
  size: StickyNoteSize;
  width: number;
  height: number;
  rotation: number;
  z: number;
  popped_out: boolean;
  win_x: number | null;
  win_y: number | null;
  on_top: boolean;
}

export type StickyNotePatch = Partial<
  Pick<StickyNote, 'text' | 'color' | 'x' | 'y' | 'size' | 'z' | 'on_top'>
>;

/** Sent by Rust when a floating note is let go over the main window. */
export interface StickyNoteDrop {
  id: string;
  x: number;
  y: number;
  grab_x: number;
  grab_y: number;
}

export const NOTE_COLORS = ['#ffe97f', '#ffb3c7', '#b5eaa0', '#a6dcf7', '#ffc98a', '#d3bdf7'];
/** The names of NOTE_COLORS, in the same order. */
export const NOTE_COLOR_NAMES = ['Yellow', 'Pink', 'Green', 'Blue', 'Orange', 'Purple'];

/** Matches dimensions() in src-tauri/src/sticky_db.rs */
export const NOTE_SIZES: Record<StickyNoteSize, { label: string; width: number; height: number }> = {
  small: { label: 'Small', width: 220, height: 200 },
  medium: { label: 'Medium', width: 280, height: 260 },
  large: { label: 'Large', width: 380, height: 360 },
};

export const stickyNotes = writable<StickyNote[]>([]);

let latestLoad = 0;

async function loadStickyNotes() {
  const load = ++latestLoad;
  const notes = await invoke<StickyNote[]>('get_sticky_notes');
  // An older answer arriving late must not replace a newer one.
  if (load === latestLoad) stickyNotes.set(notes);
}

/** Load the notes and keep them current as any window changes them. Returns a stop function. */
export function watchStickyNotes(): () => void {
  let stopped = false;
  let unlisten: (() => void) | null = null;

  listen('sticky-notes://changed', () => {
    loadStickyNotes().catch((e) => console.error('Could not reload sticky notes:', e));
  }).then((stop) => {
    if (stopped) stop();
    else unlisten = stop;
  });
  loadStickyNotes().catch((e) => console.error('Could not load sticky notes:', e));

  return () => {
    stopped = true;
    unlisten?.();
  };
}

/** Change a note on screen only, for updates during a drag. Save it with updateStickyNote at the end. */
export function previewStickyNote(id: string, patch: StickyNotePatch) {
  const measured = patch.size ? { width: NOTE_SIZES[patch.size].width, height: NOTE_SIZES[patch.size].height } : {};
  stickyNotes.update((notes) => notes.map((n) => (n.id === id ? { ...n, ...patch, ...measured } : n)));
}

export async function updateStickyNote(id: string, patch: StickyNotePatch) {
  previewStickyNote(id, patch);
  await invoke('update_sticky_note', { id, patch });
}

export async function createStickyNote(
  text: string,
  x: number,
  y: number,
  color: string,
  size: StickyNoteSize,
): Promise<StickyNote> {
  const rotation = Math.round((Math.random() * 5 - 2.5) * 10) / 10;
  const note = await invoke<StickyNote>('create_sticky_note', { text, x, y, color, size, rotation });
  stickyNotes.update((notes) => (notes.some((n) => n.id === note.id) ? notes : [...notes, note]));
  return note;
}

export function deleteStickyNote(id: string): Promise<void> {
  return invoke('delete_sticky_note', { id });
}

/** Take a note off the board. Pass the grab point while the mouse button is held to keep dragging it. */
export function popOutStickyNote(id: string, grab?: { x: number; y: number }): Promise<void> {
  return invoke('pop_out_sticky_note', { id, grabX: grab?.x ?? null, grabY: grab?.y ?? null });
}

export function startStickyNoteDrag(id: string, grabX: number, grabY: number): Promise<void> {
  return invoke('start_sticky_note_drag', { id, grabX, grabY });
}

export function returnStickyNote(id: string, position?: { x: number; y: number }): Promise<void> {
  return invoke('return_sticky_note', { id, x: position?.x ?? null, y: position?.y ?? null });
}

/** The terminal lives in the main window, whichever window the note is in. */
export function sendNoteCommand(command: string): Promise<void> {
  return emitTo('main', 'sticky-notes://send-to-terminal', command);
}

export function showFloatingStickyNotes(): Promise<void> {
  return invoke('show_floating_sticky_notes');
}
