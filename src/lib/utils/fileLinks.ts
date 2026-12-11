// Links from a note to a file or folder on this computer. They're ordinary Markdown links
// to file:/// addresses, so other Markdown apps can follow them too. Plain Windows paths
// work as well, for links typed by hand: [main](C:\project\main.rs) or, with spaces,
// [main](<C:\my project\main.rs>).

/** The path a link's address points to, or null if it isn't a local file or folder. */
export function filePathFromUrl(url: string): string | null {
  const address = url.trim().replace(/^<(.*)>$/, '$1');
  if (/^[a-zA-Z]:[\\/]/.test(address) || address.startsWith('\\\\')) return address;

  const file = address.match(/^file:\/\/(.*)$/i);
  if (!file) return null;
  let rest = file[1];
  try {
    rest = decodeURIComponent(rest);
  } catch {
    // A stray % in a typed address: use it as written.
  }
  const local = rest.match(/^\/([a-zA-Z]:.*)$/);
  if (local) return local[1].replace(/\//g, '\\');
  // file://server/share is a network path. file:///share has no drive to go with it.
  if (rest && !rest.startsWith('/')) return `\\\\${rest.replace(/\//g, '\\')}`;
  return null;
}

/** The file:/// address for a path, with anything that would break a link encoded. */
export function fileUrlFromPath(path: string): string {
  const network = path.startsWith('\\\\');
  const parts = path.replace(/^\\\\/, '').split(/[\\/]/);
  const encoded = parts
    .map((part, i) =>
      !network && i === 0 && /^[a-zA-Z]:$/.test(part)
        ? part
        : encodeURIComponent(part).replace(/[()']/g, (c) => `%${c.charCodeAt(0).toString(16).toUpperCase()}`),
    )
    .join('/');
  return network ? `file://${encoded}` : `file:///${encoded}`;
}

/** The last part of a path, which is what a link shows unless it's given other text. */
export function pathName(path: string): string {
  return path.replace(/[\\/]+$/, '').split(/[\\/]/).pop() || path;
}

/** A finished Markdown link to a path. */
export function fileLinkMarkdown(path: string, text?: string): string {
  const shown = (text ?? pathName(path)).replace(/[\\[\]]/g, '\\$&');
  return `[${shown}](${fileUrlFromPath(path)})`;
}
