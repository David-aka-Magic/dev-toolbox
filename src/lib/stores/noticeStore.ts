import { writable } from 'svelte/store';

/** A few words in the corner of the window about something that was done. */
export type Notice = {
  text: string;
  /** Shown in bold after the text. */
  about?: string;
  failed?: boolean;
  action?: { label: string; run: () => unknown };
};

const SHOWN_FOR_MS = 5000;

export const notice = writable<Notice | null>(null);
let timer: ReturnType<typeof setTimeout> | undefined;

/** Takes the place of the one before. One for something that isn't done yet stays until the next. */
export function showNotice(next: Notice, { stays = false } = {}) {
  clearTimeout(timer);
  notice.set(next);
  if (!stays) timer = setTimeout(hideNotice, SHOWN_FOR_MS);
}

export function hideNotice() {
  clearTimeout(timer);
  notice.set(null);
}
