import { get, writable } from 'svelte/store';
import {
  activeTabId,
  movePaneBeside,
  movePaneToTab,
  moveTabBeside,
  setActiveTerminal,
  terminals,
} from '$lib/stores/terminalStore';
import type { PaneSide } from '$lib/utils/paneLayout';

/** A tab, or one terminal of a split tab, being dragged with the mouse. */
interface TerminalDrag {
  kind: 'tab' | 'pane';
  id: string;
  label: string;
  x: number;
  y: number;
  /** Where it would go: next to a terminal, or into its own tab. */
  drop: { pane: string; side: PaneSide } | 'own-tab' | null;
}

export const terminalDrag = writable<TerminalDrag | null>(null);

/** How far the mouse moves before it's a drag and not a click. */
const START_DISTANCE = 6;
/** How long to stay on another tab before it's shown. */
const SHOW_TAB_MS = 300;

// The tab that was showing before this one, as that's the likely place to drag this one to.
let showing = '';
let previous = '';
activeTabId.subscribe((id) => {
  if (id === showing) return;
  previous = showing;
  showing = id;
});

const contains = (r: DOMRect, x: number, y: number) => x >= r.left && x < r.right && y >= r.top && y < r.bottom;

function findDrop(kind: 'tab' | 'pane', id: string, x: number, y: number): TerminalDrag['drop'] {
  const strip = document.querySelector('[data-terminal-tabs]')?.getBoundingClientRect();
  if (strip && contains(strip, x, y)) return kind === 'pane' ? 'own-tab' : null;

  for (const el of document.querySelectorAll<HTMLElement>('[data-terminal-pane]')) {
    const r = el.getBoundingClientRect();
    // The ones in other tabs have no size.
    if (!contains(r, x, y)) continue;
    const pane = el.dataset.terminalPane!;
    const isItself = kind === 'pane' ? pane === id : get(terminals).find((t) => t.id === id)?.panes.some((p) => p.id === pane);
    if (isItself) return null;
    // The side it's closest to.
    const left = (x - r.left) / r.width;
    const top = (y - r.top) / r.height;
    const distances: [PaneSide, number][] = [['left', left], ['right', 1 - left], ['up', top], ['down', 1 - top]];
    return { pane, side: distances.reduce((a, b) => (b[1] < a[1] ? b : a))[0] };
  }
  return null;
}

/** For pressing the mouse on a tab or a terminal's bar. Nothing happens until it's moved. */
export function startTerminalDrag(e: PointerEvent, kind: 'tab' | 'pane', id: string, label: string) {
  if (e.button !== 0 || get(terminalDrag)) return;
  const { clientX: startX, clientY: startY, pointerId } = e;
  const root = document.documentElement;
  const cameFrom = get(activeTabId);
  let dragging = false;
  let hovered = '';
  let hoverTimer: ReturnType<typeof setTimeout>;

  function begin() {
    dragging = true;
    // Keeps the terminals under it from selecting text, and the buttons from being clicked.
    root.setPointerCapture(pointerId);
    root.style.cursor = 'grabbing';
    // A tab can't go into itself, so another one is shown to drop it on.
    if (kind === 'tab' && id === cameFrom) {
      const all = get(terminals);
      const at = all.findIndex((t) => t.id === id);
      const other = all.find((t) => t.id === previous && t.id !== id) ?? all[at - 1] ?? all[at + 1];
      if (other) setActiveTerminal(other.id);
    }
  }

  /** Shows another tab after a moment on it, to drop this in. */
  function watchTabs(x: number, y: number) {
    const tab = document.elementFromPoint(x, y)?.closest<HTMLElement>('[data-terminal-tab]')?.dataset.terminalTab ?? '';
    if (tab === hovered) return;
    hovered = tab;
    clearTimeout(hoverTimer);
    if (tab && !(kind === 'tab' && tab === id)) hoverTimer = setTimeout(() => setActiveTerminal(tab), SHOW_TAB_MS);
  }

  function move(event: PointerEvent) {
    if (event.pointerId !== pointerId) return;
    const { clientX: x, clientY: y } = event;
    if (!dragging) {
      if (Math.hypot(x - startX, y - startY) < START_DISTANCE) return;
      begin();
    }
    watchTabs(x, y);
    terminalDrag.set({ kind, id, label, x, y, drop: findDrop(kind, id, x, y) });
  }

  function finish(event?: PointerEvent) {
    window.removeEventListener('pointermove', move);
    window.removeEventListener('pointerup', finish);
    window.removeEventListener('pointercancel', cancel);
    window.removeEventListener('blur', cancel);
    window.removeEventListener('keydown', cancelWithEscape, true);
    clearTimeout(hoverTimer);
    if (!dragging) return;
    root.style.cursor = '';
    if (root.hasPointerCapture(pointerId)) root.releasePointerCapture(pointerId);
    terminalDrag.set(null);

    // Looked up again, as another tab can have been shown since the last move.
    const drop = event && findDrop(kind, id, event.clientX, event.clientY);
    if (!drop) {
      if (get(terminals).some((t) => t.id === cameFrom)) setActiveTerminal(cameFrom);
    } else if (drop === 'own-tab') {
      movePaneToTab(id);
    } else if (kind === 'tab') {
      moveTabBeside(id, drop.pane, drop.side);
    } else {
      movePaneBeside(id, drop.pane, drop.side);
    }
  }

  function cancel() {
    finish();
  }

  function cancelWithEscape(event: KeyboardEvent) {
    if (!dragging || event.key !== 'Escape') return;
    event.preventDefault();
    event.stopPropagation();
    finish();
  }

  window.addEventListener('pointermove', move);
  window.addEventListener('pointerup', finish);
  window.addEventListener('pointercancel', cancel);
  window.addEventListener('blur', cancel);
  window.addEventListener('keydown', cancelWithEscape, true);
}
