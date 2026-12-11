import { writable } from 'svelte/store';

export const currentView = writable<string>('terminal');

/** The helper showing in Dev Utilities. */
export const devUtilsTool = writable<string>(localStorage.getItem('devutils-tool') ?? 'json');

export const sidebarVisible = writable<boolean>(true);