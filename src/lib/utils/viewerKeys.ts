/** Whether a key is meant for a dialog or a text box, and not for the media viewer's shortcuts. */
export function keyIsTaken(e: KeyboardEvent): boolean {
  const target = e.target as HTMLElement;
  return !!document.querySelector('.modal-window') || target.matches('input:not([type="range"]), textarea');
}
