//! The loops that go over every sample of a sound, for the sound and video editors. They're in
//! a crate of their own so that development builds can build just this optimized (see
//! `[profile.dev.package.sound-levels]` in the app's Cargo.toml): unoptimized, reading an
//! hour of sound takes over 20 seconds instead of a few.

/// The highest sample and the average level (root mean square) of each stretch of `bucket`
/// frames, taken from interleaved little-endian 32-bit float samples as they're read.
pub struct Levels {
    channels: usize,
    bucket: usize,
    peak: f32,
    squares: f64,
    count: usize,
    pub frames: usize,
    pub peaks: Vec<f32>,
    pub rms: Vec<f32>,
}

impl Levels {
    pub fn new(channels: usize, bucket: usize) -> Self {
        Levels { channels: channels.max(1), bucket: bucket.max(1), peak: 0.0, squares: 0.0, count: 0, frames: 0, peaks: Vec::new(), rms: Vec::new() }
    }

    /// Takes whole frames (a sample for each channel); a part frame at the end is ignored.
    pub fn push(&mut self, bytes: &[u8]) {
        let frame = 4 * self.channels;
        for chunk in bytes.chunks_exact(frame) {
            for b in chunk.chunks_exact(4) {
                let s = f32::from_le_bytes([b[0], b[1], b[2], b[3]]);
                self.peak = self.peak.max(s.abs());
                self.squares += s as f64 * s as f64;
            }
            self.count += 1;
            if self.count == self.bucket {
                self.close();
            }
        }
        self.frames += bytes.len() / frame;
    }

    fn close(&mut self) {
        self.peaks.push(self.peak);
        self.rms.push((self.squares / (self.count * self.channels) as f64).sqrt() as f32);
        (self.peak, self.squares, self.count) = (0.0, 0.0, 0);
    }

    /// Ends the last, shorter stretch.
    pub fn finish(&mut self) {
        if self.count > 0 {
            self.close();
        }
    }
}

/// The volume line's level (as a multiplier) at time `t`, from points of (seconds, decibels)
/// in time order: straight lines in decibels between them, flat beyond. `at` remembers where
/// the last lookup was, as times only go forward.
pub fn envelope(keys: &[(f64, f64)], t: f64, at: &mut usize) -> f64 {
    let db = match keys {
        [] => 0.0,
        [only] => only.1,
        _ => {
            while *at + 1 < keys.len() && keys[*at + 1].0 <= t {
                *at += 1;
            }
            let (a, b) = (keys[*at], keys[(*at + 1).min(keys.len() - 1)]);
            if t <= a.0 {
                a.1
            } else if t >= b.0 || b.0 <= a.0 {
                b.1
            } else {
                a.1 + (b.1 - a.1) * (t - a.0) / (b.0 - a.0)
            }
        }
    };
    10f64.powf(db / 20.0)
}

/// Makes the sound editors' changes to interleaved little-endian 32-bit float samples as
/// they're read: drops what's cut, follows the volume line, and fades.
pub struct Shaper {
    rate: f64,
    channels: usize,
    /// The parts kept, in seconds of the original, in order.
    parts: Vec<(f64, f64)>,
    keys: Vec<(f64, f64)>,
    master: f64,
    fade_in: f64,
    fade_out: f64,
    /// Seconds of the saved sound.
    length: f64,
    /// How long the fades are at the joins of cut parts, so a cut doesn't click.
    join_fade: f64,
    frame_no: usize,
    part: usize,
    key_at: usize,
    /// Seconds written so far.
    pub written: f64,
}

impl Shaper {
    #[allow(clippy::too_many_arguments)]
    pub fn new(rate: f64, channels: usize, parts: Vec<(f64, f64)>, keys: Vec<(f64, f64)>, gain_db: f64, fade_in: f64, fade_out: f64, join_fade: f64) -> Self {
        let length: f64 = parts.iter().map(|(a, b)| b - a).sum();
        Shaper {
            rate,
            channels: channels.max(1),
            parts,
            keys,
            master: 10f64.powf(gain_db / 20.0),
            fade_in: fade_in.max(0.0).min(length),
            fade_out: fade_out.max(0.0).min(length),
            length,
            join_fade,
            frame_no: 0,
            part: 0,
            key_at: 0,
            written: 0.0,
        }
    }

    /// Whether everything kept has been through.
    pub fn done(&self) -> bool {
        self.part >= self.parts.len()
    }

    /// The edited samples of the whole frames in `input`, added to `out`.
    pub fn process(&mut self, input: &[u8], out: &mut Vec<u8>) {
        if self.parts.is_empty() {
            return;
        }
        let first = self.parts[0].0;
        let last = self.parts[self.parts.len() - 1].1;
        for frame in input.chunks_exact(4 * self.channels) {
            let t = self.frame_no as f64 / self.rate;
            self.frame_no += 1;
            while self.part < self.parts.len() && t >= self.parts[self.part].1 {
                self.part += 1;
            }
            if self.part >= self.parts.len() || t < self.parts[self.part].0 {
                continue;
            }
            let (a, b) = self.parts[self.part];
            let mut gain = self.master * envelope(&self.keys, t, &mut self.key_at);
            // The ends of the file need no join fade; trims and cuts in the middle do.
            if a > first && t - a < self.join_fade {
                gain *= (t - a) / self.join_fade;
            }
            if b < last && b - t < self.join_fade {
                gain *= (b - t) / self.join_fade;
            }
            let written = self.written;
            if self.fade_in > 0.0 && written < self.fade_in {
                gain *= written / self.fade_in;
            }
            if self.fade_out > 0.0 && self.length - written < self.fade_out {
                gain *= ((self.length - written) / self.fade_out).max(0.0);
            }
            for b in frame.chunks_exact(4) {
                let s = f32::from_le_bytes([b[0], b[1], b[2], b[3]]);
                out.extend_from_slice(&((s as f64 * gain) as f32).to_le_bytes());
            }
            self.written += 1.0 / self.rate;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measures_buckets() {
        let samples: Vec<f32> = vec![0.5, -1.0, 0.0, 0.0, 0.25, 0.25];
        let bytes: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
        let mut levels = Levels::new(2, 2);
        levels.push(&bytes[..8]);
        levels.push(&bytes[8..]);
        levels.finish();
        assert_eq!(levels.frames, 3);
        assert_eq!(levels.peaks, vec![1.0, 0.25]);
        assert!((levels.rms[0] - (1.25f32 / 4.0).sqrt()).abs() < 1e-6);
        assert!((levels.rms[1] - 0.25).abs() < 1e-6);
    }
}
