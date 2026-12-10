/**
 * Where a picture or video should start, along one side of its viewer, after zooming.
 * Called once for each side.
 */
export function zoomedPoint(
  /** Where it starts now. */
  point: number,
  /** How long this side of the viewer is, and of the picture at a scale of 1. */
  viewer: number,
  content: number,
  /** Where the mouse is in the viewer. */
  mouse: number,
  scale: number,
  newScale: number,
  /** The scale that shows all of it. */
  fitScale: number
): number {
  const centered = (s: number) => (viewer - content * s) / 2;
  // All of it shows: always in the middle.
  if (newScale <= fitScale) return centered(newScale);
  // Zooming in goes to what's under the mouse.
  if (newScale > scale) return mouse - ((mouse - point) / scale) * newScale;
  // Zooming out drifts back, to be in the middle by the time all of it shows.
  if (newScale < scale) {
    return centered(newScale) + (point - centered(scale)) * ((newScale - fitScale) / (scale - fitScale));
  }
  return point;
}
