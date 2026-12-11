import { readable, type Readable } from 'svelte/store';
import type { Command } from '$lib/stores/commandStore';

/** A list for the palette that has to be looked up first. */
export function lookedUp(look: () => Promise<Command[] | string>): Readable<Command[] | string | null> {
  return readable<Command[] | string | null>(null, (set) => {
    let wanted = true;
    look()
      .catch((e) => String(e))
      .then((found) => {
        if (wanted) set(found);
      });
    return () => {
      wanted = false;
    };
  });
}

/** A longer text, like a task or a note, cut to fit in a title. */
export const short = (text: string, length = 60) => (text.length > length ? `${text.slice(0, length).trimEnd()}…` : text);
