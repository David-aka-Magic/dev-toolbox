// The soft sound a pop-up makes, in place of the one Windows plays for its own. It's two
// low, round notes, made here so there's no sound file to load.
const NOTES = [
  { pitch: 392, at: 0 },
  { pitch: 523.25, at: 0.09 },
];
const LOUDNESS = 0.07;
const FADE_IN = 0.015;
const LENGTH = 0.4;

/** Puts the notes on `context`, starting right away. Returns the last one. */
export function playNotes(context: BaseAudioContext): OscillatorNode {
  const start = context.currentTime + 0.01;
  return NOTES.map(({ pitch, at }) => {
    const note = context.createOscillator();
    const volume = context.createGain();
    note.type = 'sine';
    note.frequency.value = pitch;
    // Easing in and fading away is what makes it soft: a sudden start or stop clicks.
    volume.gain.setValueAtTime(0, start + at);
    volume.gain.linearRampToValueAtTime(LOUDNESS, start + at + FADE_IN);
    volume.gain.exponentialRampToValueAtTime(0.0001, start + at + LENGTH);
    note.connect(volume).connect(context.destination);
    note.start(start + at);
    note.stop(start + at + LENGTH);
    return note;
  })[NOTES.length - 1];
}

export async function playPopupSound(): Promise<void> {
  // Sound isn't allowed before the first click or key press, and would come late, on that click.
  if (!navigator.userActivation.hasBeenActive) return;
  const context = new AudioContext();
  try {
    await context.resume();
    const last = playNotes(context);
    // Closed afterwards, so the app doesn't keep the speakers busy.
    last.onended = () => void context.close();
  } catch (e) {
    context.close().catch(() => {});
    throw e;
  }
}
