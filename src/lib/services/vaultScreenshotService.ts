import { get } from 'svelte/store';
import { invoke } from '@tauri-apps/api/core';
import { settings } from '$lib/stores/settingsStore';
import { currentView } from '$lib/stores/viewStore';
import {
  appendToNote, ensureVaultLoaded, lastNotePath, loadVault, noteText, vaultImages, vaultNotes, vaultRoot,
} from '$lib/stores/vaultStore';
import { resolveImage } from '$lib/utils/vaultLinks';

/** Where screenshots go when no note has been opened yet. */
const FALLBACK_NOTE = 'Screenshots';

export type Screenshot = { picture: string; note: string };

const two = (n: number) => String(n).padStart(2, '0');

/** "System Monitor 2026-12-09 14-32-05.png": colons aren't allowed in file names. */
function pictureName(tool: string, when = new Date()) {
  const date = `${when.getFullYear()}-${two(when.getMonth() + 1)}-${two(when.getDate())}`;
  const time = `${two(when.getHours())}-${two(when.getMinutes())}-${two(when.getSeconds())}`;
  return `${tool.replace(/[\\/:*?"<>|]/g, ' ').trim() || 'Screenshot'} ${date} ${time}.png`;
}

/** The note a screenshot goes in: the last one worked in, or a Screenshots note. */
function targetNote(): string | null {
  const last = get(lastNotePath);
  if (last && noteText(last) !== null) return last;
  return get(vaultNotes).find((note) => note.path.toLowerCase() === `${FALLBACK_NOTE.toLowerCase()}.md`)?.path ?? null;
}

/**
 * Takes a picture of the given part of the window, saves it in the Vault, and adds it to the
 * end of the last note that was open.
 */
export async function screenshotToVault(area: DOMRect): Promise<Screenshot> {
  const view = get(currentView);
  const tool = get(settings).navItems.find((item) => item.id === view)?.label ?? view;
  await ensureVaultLoaded();
  const root = get(vaultRoot);

  const picture = await invoke<string>('vault_screenshot', {
    root,
    name: pictureName(tool),
    x: area.left,
    y: area.top,
    width: area.width,
    height: area.height,
  });
  vaultImages.update((images) => [...images, picture]);
  const name = picture.slice(picture.lastIndexOf('/') + 1);
  // The short name is enough unless another picture in the vault has it too.
  const embed = resolveImage(name, get(vaultImages)) === picture ? `![[${name}]]` : `![[${picture}]]`;

  const note = targetNote();
  if (note) {
    await appendToNote(note, embed);
    return { picture, note };
  }
  const created = await invoke<string>('vault_create_note', { root, node: '', name: FALLBACK_NOTE, content: `${embed}\n` });
  await loadVault();
  return { picture, note: created };
}
