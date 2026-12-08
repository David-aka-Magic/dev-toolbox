import { ask } from '@tauri-apps/plugin-dialog';

/**
 * Show a native Yes/No confirmation and wait for the answer.
 *
 * Use this instead of window.confirm(): the Tauri dialog plugin replaces
 * window.confirm with an async version that returns a Promise, so
 * `if (!confirm(...)) return;` never stops anything (a Promise is always truthy).
 *
 * Fails safe: if the dialog can't be shown, the answer is "no".
 */
export async function confirmAction(
  message: string,
  { title = 'Confirm', danger = false }: { title?: string; danger?: boolean } = {}
): Promise<boolean> {
  try {
    return await ask(message, { title, kind: danger ? 'warning' : 'info' });
  } catch (err) {
    console.error('Confirmation dialog failed:', err);
    return false;
  }
}
