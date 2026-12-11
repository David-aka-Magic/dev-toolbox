// What the audio player draws: the sound wave of a whole file, and the bars that move with it.

/** How many slices a file's sound wave is measured in. */
const WAVE_SLICES = 4000;
/** Reading the wave unpacks the whole file into memory, so very large ones go without. */
const MAX_WAVE_BYTES = 300 * 1024 * 1024;
/** Plenty for a picture of the loudness, and takes far less memory than full quality. */
const WAVE_SAMPLE_RATE = 8000;

export const BAR_COUNT = 72;
const LOWEST_HZ = 40;
const HIGHEST_HZ = 16000;

/** The loudest point in each slice of the sound, from 0 to 1, with the loudest of all at 1. */
export function loudness(channels: Float32Array[], slices = WAVE_SLICES): Float32Array {
  const length = channels[0]?.length ?? 0;
  const result = new Float32Array(Math.min(slices, length));
  let loudest = 0;
  for (let i = 0; i < result.length; i++) {
    const from = Math.floor((i / result.length) * length);
    const to = Math.floor(((i + 1) / result.length) * length);
    let peak = 0;
    for (const samples of channels) {
      for (let n = from; n < to; n++) peak = Math.max(peak, Math.abs(samples[n]));
    }
    result[i] = peak;
    loudest = Math.max(loudest, peak);
  }
  // Silence stays flat rather than having its noise blown up.
  if (loudest > 0.001) for (let i = 0; i < result.length; i++) result[i] /= loudest;
  return result;
}

/** Reads a sound file's wave, or null if the file is too big for it. */
export async function readWaveform(src: string): Promise<Float32Array | null> {
  const response = await fetch(src);
  if (!response.ok) throw new Error(`The file couldn't be read (${response.status})`);
  if (Number(response.headers.get('content-length')) > MAX_WAVE_BYTES) {
    await response.body?.cancel();
    return null;
  }
  const bytes = await response.arrayBuffer();
  if (bytes.byteLength > MAX_WAVE_BYTES) return null;
  const sound = await new OfflineAudioContext(1, 1, WAVE_SAMPLE_RATE).decodeAudioData(bytes);
  return loudness(Array.from({ length: sound.numberOfChannels }, (_, i) => sound.getChannelData(i)));
}

/**
 * The height of each bar, from 0 to 1, from low sounds to high. Each covers the same musical
 * distance, the way we hear, instead of giving the bass only a bar or two.
 */
export function barLevels(levels: Uint8Array, sampleRate: number): Float32Array {
  const bars = new Float32Array(BAR_COUNT);
  const hzPerLevel = sampleRate / 2 / levels.length;
  const edge = (i: number) => (LOWEST_HZ * (HIGHEST_HZ / LOWEST_HZ) ** (i / BAR_COUNT)) / hzPerLevel;
  for (let i = 0; i < BAR_COUNT; i++) {
    const from = Math.min(levels.length - 1, Math.floor(edge(i)));
    const to = Math.min(levels.length, Math.max(from + 1, Math.floor(edge(i + 1))));
    let highest = 0;
    for (let n = from; n < to; n++) highest = Math.max(highest, levels[n]);
    bars[i] = highest / 255;
  }
  return bars;
}

export function formatTime(seconds: number): string {
  const whole = Math.max(0, Math.floor(seconds || 0));
  const [h, m, s] = [Math.floor(whole / 3600), Math.floor(whole / 60) % 60, whole % 60];
  const two = (n: number) => String(n).padStart(2, '0');
  return h ? `${h}:${two(m)}:${two(s)}` : `${m}:${two(s)}`;
}
