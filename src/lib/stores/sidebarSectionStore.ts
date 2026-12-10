import { writable } from 'svelte/store';

/** The parts of the file manager's side bar, from top to bottom. */
export type SidebarSection = 'pinned' | 'playlists' | 'drives' | 'recent';

interface SidebarSections {
  closed: SidebarSection[];
  /** How much of the side bar each one gets, compared with the others. Only what was dragged is in here. */
  shares: Partial<Record<SidebarSection, number>>;
}

const STORAGE_KEY = 'explorer-sidebar-sections';
const ALL: SidebarSection[] = ['pinned', 'playlists', 'drives', 'recent'];

function load(): SidebarSections {
  const state: SidebarSections = { closed: [], shares: {} };
  try {
    const saved = JSON.parse(localStorage.getItem(STORAGE_KEY) ?? '{}');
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
    setShares: (shares: SidebarSections['shares']) => change((s) => ({ ...s, shares: { ...s.shares, ...shares } })),
    resetShares: () => change((s) => ({ ...s, shares: {} })),
  };
}

export const sidebarSections = createSidebarSectionStore();
