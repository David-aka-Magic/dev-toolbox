import { readable } from 'svelte/store';
import { invoke } from '@tauri-apps/api/core';
import { RECYCLE_BIN } from '../../components/filesystem/hooks/fileUtils';

/** Somewhere people often want to go in the file manager. Matches Place in src-tauri/src/files.rs. */
export interface Place {
  id: string;
  name: string;
  path: string;
}

const bin: Place = { id: 'recycle-bin', name: 'Recycle Bin', path: RECYCLE_BIN };

/** Desktop, Downloads and so on, with the Recycle Bin last. Looked up when first needed. */
export const places = readable<Place[]>([bin], (set) => {
  invoke<Place[]>('get_places')
    .then((folders) => set([...folders, bin]))
    .catch((e) => console.error('Could not find Downloads and the other folders:', e));
});
