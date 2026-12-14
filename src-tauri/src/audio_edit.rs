//! The sound editor's work: reading a file's sound wave and loudness for drawing, and
//! saving a copy with the edits made. FFmpeg decodes to plain 32-bit samples, Rust changes
//! them, and a second FFmpeg encodes them, so any kind FFmpeg reads can be edited.

use base64::{engine::general_purpose, Engine as _};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::io::{BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdout, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::LazyLock;
use tauri::ipc::Channel;

use crate::ffmpeg::{create_ffmpeg_command, find_ffmpeg};

/// Samples of 5.1 and other layouts are mixed down to stereo: the editor works in two.
const MAX_CHANNELS: usize = 2;
/// How long the fades are at the joins of cut parts, so a cut doesn't click.
const JOIN_FADE: f64 = 0.005;
/// Waveform values are sent as 16-bit numbers, where this is 65535.
const TOP_LEVEL: f32 = 2.0;

pub(crate) static CANCELLED: AtomicBool = AtomicBool::new(false);

#[derive(Debug, Clone, Copy, PartialEq)]
struct Format {
    rate: u32,
    channels: usize,
    /// Seconds, when FFmpeg knows it before reading the whole file.
    duration: Option<f64>,
}

/// What FFmpeg says about one of the file's sound tracks (0 is the first).
fn probe(ffmpeg: &str, path: &str, track: usize) -> Result<Format, String> {
    let out = create_ffmpeg_command(ffmpeg)
        .args(["-hide_banner", "-i", path])
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("Couldn't run FFmpeg: {e}"))?;
    parse_probe(&String::from_utf8_lossy(&out.stderr), track)
}

fn parse_probe(text: &str, track: usize) -> Result<Format, String> {
    static DURATION: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"Duration: (\d+):(\d\d):(\d\d(?:\.\d+)?)").unwrap());
    static AUDIO: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"Stream #\d+:\d+.*?: Audio: [^\n]*?(\d+) Hz, ([^,\n]+)").unwrap());
    let audio = AUDIO.captures_iter(text).nth(track).ok_or(if track == 0 {
        "This file has no sound in it.".to_string()
    } else {
        format!("This file has no sound track {}.", track + 1)
    })?;
    let rate: u32 = audio[1].parse().map_err(|_| "Unknown sample rate")?;
    let layout = audio[2].trim();
    let channels = if layout == "mono" || layout == "1 channels" { 1 } else { MAX_CHANNELS };
    let duration = DURATION.captures(text).map(|c| {
        c[1].parse::<f64>().unwrap_or(0.0) * 3600.0
            + c[2].parse::<f64>().unwrap_or(0.0) * 60.0
            + c[3].parse::<f64>().unwrap_or(0.0)
    });
    Ok(Format { rate: rate.clamp(8000, 192_000), channels, duration })
}

/// FFmpeg reading one of the file's sound tracks as 32-bit samples on its output.
fn decoder(ffmpeg: &str, path: &str, track: usize, format: &Format) -> Result<(Child, BufReader<ChildStdout>), String> {
    let mut child = create_ffmpeg_command(ffmpeg)
        .args(["-v", "error", "-i", path, "-map", &format!("0:a:{track}"), "-vn", "-f", "f32le", "-acodec", "pcm_f32le"])
        .args(["-ac", &format.channels.to_string(), "-ar", &format.rate.to_string(), "-"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("Couldn't run FFmpeg: {e}"))?;
    let out = child.stdout.take().ok_or("No output from FFmpeg")?;
    Ok((child, BufReader::with_capacity(1 << 16, out)))
}

/// Reads whole frames (one sample for each channel) into `bytes`, returning how many bytes.
fn read_bytes(reader: &mut impl Read, bytes: &mut [u8], channels: usize) -> std::io::Result<usize> {
    let frame = 4 * channels;
    let mut filled = 0;
    while filled < bytes.len() {
        let n = reader.read(&mut bytes[filled..])?;
        if n == 0 {
            break;
        }
        filled += n;
        if filled % frame == 0 && filled >= bytes.len() / 2 {
            break;
        }
    }
    Ok(filled - filled % frame)
}

fn pack(values: &[f32]) -> String {
    let mut bytes = Vec::with_capacity(values.len() * 2);
    for v in values {
        let n = (v.min(TOP_LEVEL) / TOP_LEVEL * 65535.0).round() as u16;
        bytes.extend_from_slice(&n.to_le_bytes());
    }
    general_purpose::STANDARD.encode(bytes)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Analysis {
    duration: f64,
    sample_rate: u32,
    channels: usize,
    buckets_per_second: f64,
    /// The highest sample in each bucket, as base64 of 16-bit numbers where 65535 is 2.0.
    peaks: String,
    /// The average loudness (root mean square) of each bucket, the same way.
    rms: String,
    top_level: f32,
}

/// Peak and average level of each short stretch of the file, for drawing and for working
/// out loud and quiet parts. `track` picks one of a video's sound tracks (0, the first, when
/// left out). Sends how far it is (0 to 1) as it goes.
#[tauri::command]
pub async fn audio_analyze(path: String, track: Option<usize>, progress: Channel<f64>) -> Result<Analysis, String> {
    tokio::task::spawn_blocking(move || analyze(&path, track.unwrap_or(0), |done| {
        let _ = progress.send(done);
    }))
    .await
    .map_err(|e| format!("Task join error: {e}"))?
}

fn analyze(path: &str, track: usize, progress: impl Fn(f64)) -> Result<Analysis, String> {
    let ffmpeg = find_ffmpeg()?;
    let format = probe(&ffmpeg, path, track)?;
    let guess = format.duration.unwrap_or(600.0).max(0.1);
    let per_second = (400_000.0 / guess).clamp(50.0, 2000.0).round();
    let bucket = ((format.rate as f64 / per_second).round() as usize).max(1);
    let per_second = format.rate as f64 / bucket as f64;

    let (mut child, mut reader) = decoder(&ffmpeg, path, track, &format)?;
    let channels = format.channels;
    let mut bytes = vec![0u8; 4 * channels * 65536];
    let mut levels = sound_levels::Levels::new(channels, bucket);
    let mut last_report = 0usize;
    loop {
        let read = read_bytes(&mut reader, &mut bytes, channels).map_err(|e| e.to_string())?;
        if read == 0 {
            break;
        }
        levels.push(&bytes[..read]);
        if levels.frames - last_report > format.rate as usize * 5 {
            last_report = levels.frames;
            progress((levels.frames as f64 / format.rate as f64 / guess).min(0.99));
        }
    }
    levels.finish();
    let _ = child.wait();
    let frames_total = levels.frames;
    let (peaks, rms) = (levels.peaks, levels.rms);
    if frames_total == 0 {
        return Err("FFmpeg couldn't read any sound from this file.".into());
    }
    Ok(Analysis {
        duration: frames_total as f64 / format.rate as f64,
        sample_rate: format.rate,
        channels,
        buckets_per_second: per_second,
        peaks: pack(&peaks),
        rms: pack(&rms),
        top_level: TOP_LEVEL,
    })
}

#[derive(Debug, Clone, Copy, Deserialize)]
pub struct Key {
    /// Seconds on the original file's timeline.
    t: f64,
    db: f64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Edits {
    /// The part of the file kept, in seconds; `end` past the file's end means to its end.
    start: f64,
    end: f64,
    /// Parts taken out, in seconds of the original file.
    #[serde(default)]
    cuts: Vec<(f64, f64)>,
    /// The volume line: decibels at points in time, straight lines (in decibels) between
    /// them, flat before the first and after the last.
    #[serde(default)]
    keys: Vec<Key>,
    /// Decibels added to everything.
    #[serde(default)]
    gain: f64,
    /// Seconds, on the saved file's timeline.
    #[serde(default)]
    fade_in: f64,
    #[serde(default)]
    fade_out: f64,
}

impl Edits {
    /// Only cutting, with no change of volume.
    pub(crate) fn cut(start: f64, end: f64, cuts: Vec<(f64, f64)>) -> Self {
        Edits { start, end, cuts, keys: vec![], gain: 0.0, fade_in: 0.0, fade_out: 0.0 }
    }

    pub(crate) fn set_cuts(&mut self, start: f64, end: f64, cuts: Vec<(f64, f64)>) {
        (self.start, self.end, self.cuts) = (start, end, cuts);
    }
}

/// The parts of the file that are kept, in order, without overlaps.
pub(crate) fn kept_parts(edits: &Edits, duration: f64) -> Vec<(f64, f64)> {
    let start = edits.start.clamp(0.0, duration);
    let end = edits.end.clamp(start, duration);
    let mut cuts: Vec<(f64, f64)> =
        edits.cuts.iter().map(|&(a, b)| (a.min(b), a.max(b))).filter(|(a, b)| b > a).collect();
    cuts.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut parts = Vec::new();
    let mut from = start;
    for (a, b) in cuts {
        if b <= from {
            continue;
        }
        if a >= end {
            break;
        }
        if a > from {
            parts.push((from, a));
        }
        from = from.max(b);
    }
    if end > from {
        parts.push((from, end));
    }
    parts
}

/// The volume line's level (as a multiplier) at time `t`. `at` remembers where the last
/// lookup was, since times only go forward.
#[cfg(test)]
fn envelope(keys: &[Key], t: f64, at: &mut usize) -> f64 {
    let keys: Vec<(f64, f64)> = keys.iter().map(|k| (k.t, k.db)).collect();
    sound_levels::envelope(&keys, t, at)
}

/// Encoder settings for each kind of file the editor saves.
fn encoder_args(kind: &str, bitrate: u32) -> Result<Vec<String>, String> {
    let rate = format!("{}k", bitrate.clamp(32, 320));
    let cover = ["-map", "1:v?", "-c:v", "copy", "-disposition:v", "attached_pic"];
    let args: Vec<&str> = match kind {
        "mp3" => [&["-c:a", "libmp3lame", "-b:a", &rate, "-id3v2_version", "3"][..], &cover, &["-f", "mp3"]].concat(),
        "m4a" => [&["-c:a", "aac", "-b:a", &rate][..], &cover, &["-f", "ipod"]].concat(),
        "ogg" => vec!["-c:a", "libvorbis", "-b:a", &rate, "-f", "ogg"],
        "opus" => vec!["-c:a", "libopus", "-b:a", &rate, "-ar", "48000", "-f", "opus"],
        "flac" => [&["-c:a", "flac"][..], &cover, &["-f", "flac"]].concat(),
        "wav" => vec!["-c:a", "pcm_s16le", "-f", "wav"],
        other => return Err(format!("Can't save .{other} files.")),
    };
    Ok(args.into_iter().map(String::from).collect())
}

/// Saves a copy of `path` with the edits made, to `out` (which may be `path` itself).
/// `kind` is mp3, m4a, ogg, opus, flac or wav. Sends how far it is (0 to 1) as it goes.
/// Fails with "cancelled" when `audio_export_cancel` is called.
#[tauri::command]
pub async fn audio_export(
    path: String,
    out: String,
    edits: Edits,
    kind: String,
    bitrate: u32,
    progress: Channel<f64>,
) -> Result<(), String> {
    CANCELLED.store(false, Ordering::SeqCst);
    tokio::task::spawn_blocking(move || {
        export(&path, 0, Path::new(&out), &edits, &kind, bitrate, &CANCELLED, |done| {
            let _ = progress.send(done);
        })
    })
    .await
    .map_err(|e| format!("Task join error: {e}"))?
}

#[tauri::command]
pub fn audio_export_cancel() {
    CANCELLED.store(true, Ordering::SeqCst);
}

/// Writes one sound track of `path` with the edits made. Stops with "cancelled" once `cancel`
/// is set.
#[allow(clippy::too_many_arguments)]
pub(crate) fn export(
    path: &str,
    track: usize,
    out: &Path,
    edits: &Edits,
    kind: &str,
    bitrate: u32,
    cancel: &AtomicBool,
    progress: impl Fn(f64),
) -> Result<(), String> {
    let ffmpeg = find_ffmpeg()?;
    let format = probe(&ffmpeg, path, track)?;
    let encode = encoder_args(kind, bitrate)?;
    let duration = format.duration.unwrap_or(f64::MAX);
    let parts = kept_parts(edits, duration.max(edits.end));
    let length: f64 = parts.iter().map(|(a, b)| b - a).sum();
    if length <= 0.0 {
        return Err("Nothing is left to save: everything has been cut.".into());
    }
    let part_file = part_path(out);
    let job = Job { ffmpeg: &ffmpeg, path, track, format: &format, cancel };
    let result = run_export(&job, &part_file, edits, &parts, length, &encode, &progress);
    match result {
        Ok(()) => std::fs::rename(&part_file, out).map_err(|e| {
            let _ = std::fs::remove_file(&part_file);
            format!("Couldn't write {}: {e}", out.display())
        }),
        Err(e) => {
            let _ = std::fs::remove_file(&part_file);
            Err(e)
        }
    }
}

/// A file next to `out` to write to first, so a failed save doesn't leave half a file and
/// saving over the original reads it whole.
fn part_path(out: &Path) -> PathBuf {
    let name = out.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    out.with_file_name(format!(".{name}.{}.part", &uuid::Uuid::new_v4().simple().to_string()[..8]))
}

/// What's being read for saving.
struct Job<'a> {
    ffmpeg: &'a str,
    path: &'a str,
    track: usize,
    format: &'a Format,
    cancel: &'a AtomicBool,
}

fn run_export(
    job: &Job,
    part_file: &Path,
    edits: &Edits,
    parts: &[(f64, f64)],
    length: f64,
    encode: &[String],
    progress: &impl Fn(f64),
) -> Result<(), String> {
    let Job { ffmpeg, path, track, format, cancel } = *job;
    let channels = format.channels;
    let rate = format.rate as f64;
    let (mut decode, mut reader) = decoder(ffmpeg, path, track, format)?;
    let mut encoder = create_ffmpeg_command(ffmpeg)
        .args(["-v", "error", "-f", "f32le", "-ar", &format.rate.to_string(), "-ac", &channels.to_string()])
        .args(["-i", "pipe:0", "-i", path, "-map", "0:a", "-map_metadata", "1"])
        .args(encode)
        .args([std::ffi::OsStr::new("-y"), part_file.as_os_str()])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Couldn't run FFmpeg: {e}"))?;
    let mut input = encoder.stdin.take().ok_or("No input to FFmpeg")?;
    let mut errors = encoder.stderr.take().ok_or("No errors from FFmpeg")?;
    let errors = std::thread::spawn(move || {
        let mut text = String::new();
        let _ = errors.read_to_string(&mut text);
        text
    });

    let mut keys: Vec<(f64, f64)> = edits.keys.iter().map(|k| (k.t, k.db)).collect();
    keys.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut shaper = sound_levels::Shaper::new(rate, channels, parts.to_vec(), keys, edits.gain, edits.fade_in, edits.fade_out, JOIN_FADE);

    let mut bytes = vec![0u8; 4 * channels * 65536];
    let mut output: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut last_report = 0f64;
    let failure = loop {
        if cancel.load(Ordering::SeqCst) {
            break Some("cancelled".to_string());
        }
        let read = match read_bytes(&mut reader, &mut bytes, channels) {
            Ok(0) => break None,
            Ok(n) => n,
            Err(e) => break Some(e.to_string()),
        };
        output.clear();
        shaper.process(&bytes[..read], &mut output);
        if let Err(e) = input.write_all(&output) {
            break Some(format!("FFmpeg stopped taking sound: {e}"));
        }
        if shaper.written - last_report > 2.0 {
            last_report = shaper.written;
            progress((shaper.written / length).min(0.99));
        }
        if shaper.done() {
            break None;
        }
    };
    drop(input);
    let _ = decode.kill();
    let _ = decode.wait();
    if failure.is_some() {
        let _ = encoder.kill();
    }
    let status = encoder.wait().map_err(|e| e.to_string())?;
    let errors = errors.join().unwrap_or_default();
    if let Some(problem) = failure {
        return Err(if errors.trim().is_empty() { problem } else { errors.trim().to_string() });
    }
    if !status.success() {
        return Err(format!("FFmpeg couldn't save it: {}", errors.trim()));
    }
    progress(1.0);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edits(start: f64, end: f64, cuts: Vec<(f64, f64)>) -> Edits {
        Edits { start, end, cuts, keys: vec![], gain: 0.0, fade_in: 0.0, fade_out: 0.0 }
    }

    #[test]
    fn reads_ffmpeg_info() {
        let text = "Input #0, mp3, from 'a.mp3':\n  Duration: 00:03:25.52, start: 0.025057, bitrate: 320 kb/s\n  Stream #0:0: Audio: mp3 (mp3float), 44100 Hz, stereo, fltp, 320 kb/s\n  Stream #0:1: Video: mjpeg";
        assert_eq!(parse_probe(text, 0).unwrap(), Format { rate: 44100, channels: 2, duration: Some(205.52) });
        let mono = "  Duration: N/A\n  Stream #0:1[0x2](und): Audio: aac (LC) (mp4a / 0x6134706D), 48000 Hz, mono, fltp";
        assert_eq!(parse_probe(mono, 0).unwrap(), Format { rate: 48000, channels: 1, duration: None });
        let surround = "Stream #0:0: Audio: ac3, 48000 Hz, 5.1(side), fltp, 448 kb/s";
        assert_eq!(parse_probe(surround, 0).unwrap().channels, 2);
        assert!(parse_probe("Stream #0:0: Video: h264", 0).is_err());
        let two = "Stream #0:1: Audio: aac, 48000 Hz, stereo\n  Stream #0:2: Audio: aac, 44100 Hz, mono";
        assert_eq!(parse_probe(two, 1).unwrap().rate, 44100);
        assert!(parse_probe(two, 2).is_err());
    }

    #[test]
    fn works_out_kept_parts() {
        assert_eq!(kept_parts(&edits(0.0, 10.0, vec![]), 8.0), vec![(0.0, 8.0)]);
        assert_eq!(kept_parts(&edits(1.0, 9.0, vec![(3.0, 4.0), (2.0, 2.5)]), 10.0), vec![(1.0, 2.0), (2.5, 3.0), (4.0, 9.0)]);
        // Overlapping cuts, and cuts past the trimmed ends.
        assert_eq!(kept_parts(&edits(1.0, 9.0, vec![(0.0, 2.0), (3.0, 5.0), (4.0, 6.0), (8.5, 12.0)]), 10.0), vec![(2.0, 3.0), (6.0, 8.5)]);
        assert!(kept_parts(&edits(0.0, 10.0, vec![(0.0, 10.0)]), 10.0).is_empty());
    }

    #[test]
    fn follows_the_volume_line() {
        let keys = [Key { t: 1.0, db: 0.0 }, Key { t: 3.0, db: -20.0 }];
        let mut at = 0;
        let level = |t: f64, at: &mut usize| 20.0 * envelope(&keys, t, at).log10();
        assert!(level(0.0, &mut at).abs() < 1e-9);
        assert!((level(2.0, &mut at) + 10.0).abs() < 1e-9);
        assert!((level(5.0, &mut at) + 20.0).abs() < 1e-9);
        assert_eq!(envelope(&[], 1.0, &mut 0), 1.0);
    }

    /// Makes a test tone with FFmpeg, edits it and checks the result. Skipped without FFmpeg.
    #[test]
    fn edits_a_real_file() {
        let Ok(ffmpeg) = find_ffmpeg() else { return };
        let dir = std::env::temp_dir().join(format!("audio-edit-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        let tone = dir.join("tone.wav");
        let made = create_ffmpeg_command(&ffmpeg)
            .args(["-v", "error", "-f", "lavfi", "-i", "sine=frequency=440:sample_rate=44100:duration=4", "-ac", "2"])
            .arg(&tone)
            .status()
            .unwrap();
        assert!(made.success());
        let tone = tone.to_string_lossy().to_string();

        let analysis = analyze(&tone, 0, |_| {}).unwrap();
        assert!((analysis.duration - 4.0).abs() < 0.01, "{}", analysis.duration);
        assert_eq!((analysis.sample_rate, analysis.channels), (44100, 2));

        // Cut a second out, and turn the rest down by 6 dB.
        let mut change = edits(0.0, 4.0, vec![(1.0, 2.0)]);
        change.gain = -6.0;
        for kind in ["wav", "mp3", "flac", "m4a", "ogg", "opus"] {
            let out = dir.join(format!("out.{kind}"));
            export(&tone, 0, &out, &change, kind, 192, &AtomicBool::new(false), |_| {}).unwrap_or_else(|e| panic!("{kind}: {e}"));
            let saved = analyze(&out.to_string_lossy(), 0, |_| {}).unwrap();
            assert!((saved.duration - 3.0).abs() < 0.1, "{kind}: {}", saved.duration);
        }
        let saved = analyze(&dir.join("out.wav").to_string_lossy(), 0, |_| {}).unwrap();
        let before = general_purpose::STANDARD.decode(&analysis.peaks).unwrap();
        let after = general_purpose::STANDARD.decode(&saved.peaks).unwrap();
        let top = |b: &[u8]| b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).max().unwrap() as f64;
        let ratio = top(&after) / top(&before);
        assert!((ratio - 0.5).abs() < 0.02, "{ratio}");

        // Saving over the file it reads from.
        export(&tone, 0, Path::new(&tone), &edits(0.0, 2.0, vec![]), "wav", 0, &AtomicBool::new(false), |_| {}).unwrap();
        assert!((analyze(&tone, 0, |_| {}).unwrap().duration - 2.0).abs() < 0.01);
        assert!(std::fs::read_dir(&dir).unwrap().all(|e| !e.unwrap().file_name().to_string_lossy().ends_with(".part")));
        let _ = std::fs::remove_dir_all(&dir);
    }
}


