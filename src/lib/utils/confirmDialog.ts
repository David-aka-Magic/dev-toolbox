import { writable } from 'svelte/store';

/** A question or message for ConfirmDialog, which every window has one of. */
export type DialogRequest = {
  message: string;
  title?: string;
  /** The button that says yes. */
  confirm: string;
  /** The button that says no. A message has none: there is only OK. */
  cancel?: string;
  danger: boolean;
  /** Code to show under the message, as it is, like a command that's about to run. */
  code?: string;
  /** Start on the button that says no, for a question where yes shouldn't be one key away. */
  safe?: boolean;
  answer: (yes: boolean) => void;
};

/** What's waiting to be shown, one at a time, first come first served. */
export const dialogRequests = writable<DialogRequest[]>([]);

function ask(request: Omit<DialogRequest, 'answer'>): Promise<boolean> {
  return new Promise((resolve) => {
    const entry: DialogRequest = {
      ...request,
      answer: (yes) => {
        dialogRequests.update((all) => all.filter((r) => r !== entry));
        resolve(yes);
      },
    };
    dialogRequests.update((all) => [...all, entry]);
  });
}

/**
 * Ask before doing something, in the app's own style, and wait for the answer. Closing
 * it any other way than with the button that says yes means no.
 *
 * Use this instead of window.confirm(), which shows a Windows dialog and, in Tauri,
 * returns a Promise, so `if (!confirm(...)) return;` never stops anything.
 */
export function confirmAction(
  message: string,
  {
    title,
    confirm = 'Yes',
    cancel = 'Cancel',
    danger = false,
    code,
    safe,
  }: { title?: string; confirm?: string; cancel?: string; danger?: boolean; code?: string; safe?: boolean } = {}
): Promise<boolean> {
  return ask({ message, title, confirm, cancel, danger, code, safe });
}

/** Tell the user something. This is also what alert() does in the app. */
export async function showMessage(message: string, { title }: { title?: string } = {}): Promise<void> {
  await ask({ message, title, confirm: 'OK', danger: false });
}
