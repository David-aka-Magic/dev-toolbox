import { writable } from 'svelte/store';

/**
 * The parts of the side bars: the first three on the left of the file manager, the next two on
 * its right, and the last two beside the terminal.
 */
export type SidebarSection = 'places' | 'pinned' | 'playlists' | 'drives' | 'recent' | 'terminalDrives' | 'commands';

interface SidebarSections {
  closed: SidebarSection[];
  /** Whether the left side bar shows only icons. */
  narrow: boolean;
  /** How wide the left side bar is when it shows names too. */
  width: number;
  /** How much of a right side bar each one gets, compared with the others in it. Only what was dragged is in here. */
  shares: Partial<Record<SidebarSection, number>>;
}

const STORAGE_KEY = 'explorer-sidebar-sections';
/** In pixels, for the left side bar. */
export const SIDEBAR_WIDTH = { usual: 165, min: 120, max: 400 };
const ALL: SidebarSection[] = ['places', 'pinned', 'playlists', 'drives', 'recent', 'terminalDrives', 'commands'];

function load(): SidebarSections {
  const state: SidebarSections = { closed: [], narrow: false, width: SIDEBAR_WIDTH.usual, shares: {} };
  try {
    const saved = JSON.parse(localStorage.getItem(STORAGE_KEY) ?? '{}');
    state.narrow = saved.narrow === true;
    if (saved.width >= SIDEBAR_WIDTH.min && saved.width <= SIDEBAR_WIDTH.max) state.width = saved.width;
    for (const id of ALL) {
      if (Array.isArray(saved.closed) && saved.closed.includes(id)) state.closed.push(id);
      const share = saved.shares?.[id];
      if (Number.isFinite(share) && share > 0) state.shares[id] = share;
    }
  } catch {
    // Starts over with the usual sizes.
  }
  return state;
}

function createSidebarSectionStore() {
  const { subscribe, update } = writable<SidebarSections>(load());

  function change(changer: (state: SidebarSections) => SidebarSections) {
    update((state) => {
      const next = changer(state);
      localStorage.setItem(STORAGE_KEY, JSON.stringify(next));
      return next;
    });
  }

  return {
    subscribe,
    toggle: (id: SidebarSection) =>
      change((s) => ({ ...s, closed: s.closed.includes(id) ? s.closed.filter((other) => other !== id) : [...s.closed, id] })),
    setNarrow: (narrow: boolean) => change((s) => ({ ...s, narrow })),
    setWidth: (width: number) => change((s) => ({ ...s, width, narrow: false })),
    setShares: (shares: SidebarSections['shares']) => change((s) => ({ ...s, shares: { ...s.shares, ...shares } })),
    resetShares: (ids: SidebarSection[]) =>
      change((s) => {
        const shares = { ...s.shares };
        for (const id of ids) delete shares[id];
        return { ...s, shares };
      }),
  };
}

export const sidebarSections = createSidebarSectionStore();
