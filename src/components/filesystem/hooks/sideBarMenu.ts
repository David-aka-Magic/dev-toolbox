import { getContext, setContext } from 'svelte';
import type { Writable } from 'svelte/store';
import type { MenuOption } from './useContextMenu';

/** Something in a side bar that can be right-clicked. */
export interface SideBarItem {
  path: string;
  name: string;
  is_dir: boolean;
  kind: 'drive' | 'tree' | 'recent' | 'place' | 'pin' | 'playlist';
}

/** An option that only one kind of thing has, with what it does. */
export interface OwnOption extends MenuOption {
  run?: () => void;
}

export const SEPARATOR: OwnOption = { label: 'SEPARATOR', action: '' };

/** What the folders and files in the tree share with the right side bar, which they're in. */
interface SideBarMenu {
  open: (event: MouseEvent, item: SideBarItem) => void;
  /** What the menu is open for. */
  target: Writable<SideBarItem | null>;
  /** The path of what's being renamed in the tree. */
  renaming: Writable<string | null>;
}

const KEY = Symbol('side-bar-menu');
export const setSideBarMenu = (menu: SideBarMenu) => setContext(KEY, menu);
export const getSideBarMenu = () => getContext<SideBarMenu>(KEY);
