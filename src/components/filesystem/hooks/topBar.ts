/**
 * Shows a view's own bar across the top of the file manager, over the left side bar too.
 * Each view keeps its bar in its own code, but it's moved into FilesView's `.top-bar`.
 */
export function topBar(bar: HTMLElement) {
  bar.closest('.files-area')?.querySelector('.top-bar')?.append(bar);
  // It's not inside the view anymore, so it doesn't go away with it.
  return { destroy: () => bar.remove() };
}
