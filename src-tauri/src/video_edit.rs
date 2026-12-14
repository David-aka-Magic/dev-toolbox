//! The video editor's work: what's in a video (its picture and each sound track), small
//! pictures along it, a copy of each sound track the editor can play, and saving the edited
//! video. Sound tracks are edited the way the sound editor does it (audio_edit.rs), and the
//! picture is cut with FFmpeg, on the graphics card when there's one that can do it.

use base64::{engine::general_purpose, Engine as _};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{LazyLock, Mutex};
use tauri::ipc::Channel;

use crate::audio_edit::{self, Edits};
use crate::ffmpeg::{create_ffmpeg_command, find_ffmpeg};
use crate::file_settings::get_preview_cache_dir;
use crate::files::{cache_key, conversion_lock, ffmpeg_to_cache};

static CANCELLED: AtomicBool = AtomicBool::new(false);

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SoundTrack {
    /// Its name in the file, or "Track 2" and so on.
    name: String,
    codec: String,
    channels: u32,
    sample_rate: u32,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct VideoInfo {
    duration: f64,
    width: u32,
    height: u32,
    fps: f64,
    video_codec: String,
    tracks: Vec<SoundTrack>,
}

fn ffmpeg_info(ffmpeg: &str, path: &str) -> Result<String, String> {
    let out = create_ffmpeg_command(ffmpeg)
        .args(["-hide_banner", "-i", path])
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("Couldn't run FFmpeg: {e}"))?;
    Ok(String::from_utf8_lossy(&out.stderr).into_owned())
}

/// Names that say nothing, which programs put on every track.
fn plain_name(name: &str) -> bool {
    let lower = name.to_lowercase();
    lower.is_empty() || lower.contains("soundhandler") || lower.contains("sound media handler") || lower.contains("core media audio")
}

fn parse_info(text: &str) -> Result<VideoInfo, String> {
    static DURATION: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"Duration: (\d+):(\d\d):(\d\d(?:\.\d+)?)").unwrap());
    static VIDEO: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"Video: (\w+)").unwrap());
    static SIZE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r", (\d{2,5})x(\d{2,5})[ ,\[]").unwrap());
    static FPS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r", ([\d.]+) fps").unwrap());
    static AUDIO: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"Audio: (\w+)[^\n]*?(\d+) Hz, ([^,\n]+)").unwrap());
    static NAME: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^\s+(title|name|handler_name)\s*:\s*(.*?)\s*$").unwrap());

    let duration = DURATION
        .captures(text)
        .map(|c| {
            c[1].parse::<f64>().unwrap_or(0.0) * 3600.0
                + c[2].parse::<f64>().unwrap_or(0.0) * 60.0
                + c[3].parse::<f64>().unwrap_or(0.0)
        })
        .ok_or("FFmpeg couldn't tell how long this video is.")?;

    let mut video: Option<(String, u32, u32, f64)> = None;
    let mut tracks: Vec<(SoundTrack, HashMap<String, String>)> = Vec::new();
    // Which stream the metadata lines belong to: a sound track's number, or None.
    let mut current: Option<usize> = None;
    for line in text.lines() {
        if line.trim_start().starts_with("Stream #") {
            current = None;
            if let Some(v) = VIDEO.captures(line) {
                // A music file's cover, or a thumbnail inside an MP4, is not the video.
                if video.is_none() && !line.contains("attached pic") {
                    let (w, h) = SIZE
                        .captures(line)
                        .map(|c| (c[1].parse().unwrap_or(0), c[2].parse().unwrap_or(0)))
                        .unwrap_or((0, 0));
                    let fps = FPS.captures(line).and_then(|c| c[1].parse().ok()).unwrap_or(30.0);
                    video = Some((v[1].to_string(), w, h, fps));
                }
            } else if let Some(a) = AUDIO.captures(line) {
                let layout = a[3].trim();
                let channels = match layout {
                    "mono" => 1,
                    "stereo" | "2 channels" => 2,
                    "quad" => 4,
                    l if l.starts_with("5.1") => 6,
                    l if l.starts_with("7.1") => 8,
                    l => l.split_whitespace().next().and_then(|n| n.parse().ok()).unwrap_or(2),
                };
                current = Some(tracks.len());
                tracks.push((
                    SoundTrack {
                        name: String::new(),
                        codec: a[1].to_string(),
                        channels,
                        sample_rate: a[2].parse().unwrap_or(48000),
                    },
                    HashMap::new(),
                ));
            }
        } else if let (Some(i), Some(c)) = (current, NAME.captures(line)) {
            tracks[i].1.insert(c[1].to_string(), c[2].to_string());
        }
    }
    let (video_codec, width, height, fps) = video.ok_or("This file has no video in it.")?;
    let tracks = tracks
        .into_iter()
        .enumerate()
        .map(|(i, (mut track, names))| {
            track.name = ["title", "name", "handler_name"]
                .iter()
                .filter_map(|k| names.get(*k))
                .find(|n| !plain_name(n))
                .cloned()
                .unwrap_or_else(|| format!("Track {}", i + 1));
            track
        })
        .collect();
    Ok(VideoInfo { duration, width, height, fps, video_codec, tracks })
}

/// The video's size, speed and sound tracks.
#[tauri::command]
pub async fn video_probe(path: String) -> Result<VideoInfo, String> {
    tokio::task::spawn_blocking(move || parse_info(&ffmpeg_info(&find_ffmpeg()?, &path)?))
        .await
        .map_err(|e| format!("Task join error: {e}"))?
}

/// The video's codec, for deciding whether it can be put into an MP4 as it is.
pub(crate) fn video_codec(ffmpeg: &str, path: &str) -> Option<String> {
    parse_info(&ffmpeg_info(ffmpeg, path).ok()?).ok().map(|info| info.video_codec)
}

/// One of the video's sound tracks on its own, for playing along with the picture, as the
/// browser only plays a video's first one. Copied as it is when the browser can play it,
/// which is quick; kept with the previews.
#[tauri::command]
pub async fn video_audio_track(path: String, track: usize) -> Result<String, String> {
    tokio::task::spawn_blocking(move || {
        let ffmpeg = find_ffmpeg()?;
        let info = parse_info(&ffmpeg_info(&ffmpeg, &path)?)?;
        let codec = info.tracks.get(track).map(|t| t.codec.clone()).ok_or("There's no such sound track.")?;
        let (ext, muxer, copy) = match codec.as_str() {
            "aac" => ("m4a", "ipod", true),
            "mp3" => ("mp3", "mp3", true),
            "opus" | "vorbis" => ("ogg", "ogg", true),
            "flac" => ("flac", "flac", true),
            _ => ("ogg", "ogg", false),
        };
        let cached = get_preview_cache_dir()?.join(format!("{}.{ext}", cache_key(Path::new(&path), &format!("track{track}"))?));
        let lock = conversion_lock(&cached);
        let _working = lock.lock().unwrap_or_else(|e| e.into_inner());
        if cached.exists() {
            return Ok(cached.to_string_lossy().to_string());
        }
        let map = format!("0:a:{track}");
        let mut args: Vec<&str> = vec!["-v", "error", "-i", &path, "-map", &map, "-vn", "-sn", "-dn"];
        if copy {
            args.extend(["-c:a", "copy"]);
        } else {
            args.extend(["-c:a", "libopus", "-b:a", "192k", "-ar", "48000"]);
        }
        args.extend(["-f", muxer]);
        let args: Vec<String> = args.into_iter().map(String::from).collect();
        ffmpeg_to_cache(&ffmpeg, &args, &cached).map_err(|_| format!("FFmpeg couldn't read sound track {}.", track + 1))?;
        Ok(cached.to_string_lossy().to_string())
    })
    .await
    .map_err(|e| format!("Task join error: {e}"))?
}

#[derive(Clone, Serialize)]
pub struct Thumb {
    index: usize,
    /// A JPEG, as base64.
    data: String,
}

/// `count` small pictures evenly along the video, `height` pixels tall, sent as each is made.
/// They're kept with the previews, so opening the video again is quick.
#[tauri::command]
pub async fn video_thumbnails(path: String, count: usize, height: u32, thumbs: Channel<Thumb>) -> Result<(), String> {
    tokio::task::spawn_blocking(move || {
        let ffmpeg = find_ffmpeg()?;
        let info = parse_info(&ffmpeg_info(&ffmpeg, &path)?)?;
        let count = count.clamp(1, 400);
        let height = height.clamp(16, 360);
        let dir = get_preview_cache_dir()?;
        let key = cache_key(Path::new(&path), &format!("strip{count}x{height}"))?;
        let next = AtomicUsize::new(0);
        std::thread::scope(|scope| {
            for _ in 0..4 {
                scope.spawn(|| loop {
                    let i = next.fetch_add(1, Ordering::SeqCst);
                    if i >= count {
                        break;
                    }
                    let file = dir.join(format!("{key}-{i}.jpg"));
                    let bytes = std::fs::read(&file).ok().or_else(|| {
                        let t = (i as f64 + 0.5) * info.duration / count as f64;
                        let out = create_ffmpeg_command(&ffmpeg)
                            .args(["-v", "error", "-ss", &format!("{t:.3}"), "-i", &path, "-frames:v", "1"])
                            .args(["-vf", &format!("scale=-2:{height}"), "-q:v", "5", "-f", "image2pipe", "-c:v", "mjpeg", "-"])
                            .stdin(Stdio::null())
                            .stderr(Stdio::null())
                            .output()
                            .ok()?;
                        if out.stdout.is_empty() {
                            return None;
                        }
                        let _ = std::fs::write(&file, &out.stdout);
                        Some(out.stdout)
                    });
                    if let Some(bytes) = bytes {
                        let _ = thumbs.send(Thumb { index: i, data: general_purpose::STANDARD.encode(bytes) });
                    }
                });
            }
        });
        Ok(())
    })
    .await
    .map_err(|e| format!("Task join error: {e}"))?
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrackEdit {
    /// Which of the file's sound tracks.
    index: usize,
    name: String,
    /// Its own volume line and fades, with the same cuts as the video.
    edits: Edits,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VideoEdits {
    start: f64,
    end: f64,
    #[serde(default)]
    cuts: Vec<(f64, f64)>,
    /// The sound tracks to keep, in order. Left out ones are dropped.
    tracks: Vec<TrackEdit>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportOptions {
    /// mp4 or mkv.
    container: String,
    /// h264 or hevc.
    codec: String,
    /// high, medium or small.
    quality: String,
    /// Whether the graphics card may be used.
    gpu: bool,
    /// One sound track with all of them mixed, or each kept as its own.
    mix: bool,
    /// Keep the picture exactly as it is, when only the ends are trimmed. Quick, but the
    /// start can only be where the video has a full picture (a keyframe), so it may begin a
    /// little early.
    copy_video: bool,
    /// FLAC sound instead of AAC (MKV only).
    #[serde(default)]
    lossless_audio: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Encoder {
    Nvidia,
    Amd,
    Intel,
    Cpu,
}

impl Encoder {
    fn label(self) -> &'static str {
        match self {
            Encoder::Nvidia => "NVIDIA graphics card (NVENC)",
            Encoder::Amd => "AMD graphics card (AMF)",
            Encoder::Intel => "Intel graphics (Quick Sync)",
            Encoder::Cpu => "processor",
        }
    }

    fn name(self, hevc: bool) -> &'static str {
        match (self, hevc) {
            (Encoder::Nvidia, false) => "h264_nvenc",
            (Encoder::Nvidia, true) => "hevc_nvenc",
            (Encoder::Amd, false) => "h264_amf",
            (Encoder::Amd, true) => "hevc_amf",
            (Encoder::Intel, false) => "h264_qsv",
            (Encoder::Intel, true) => "hevc_qsv",
            (Encoder::Cpu, false) => "libx264",
            (Encoder::Cpu, true) => "libx265",
        }
    }

    fn args(self, hevc: bool, quality: &str) -> Vec<String> {
        let level = match quality {
            "high" => 0,
            "small" => 2,
            _ => 1,
        };
        let q = |values: [u32; 3]| values[level].to_string();
        let mut args: Vec<String> = vec!["-c:v".into(), self.name(hevc).into()];
        let more: Vec<String> = match self {
            Encoder::Nvidia => vec!["-preset", "p5", "-tune", "hq", "-rc", "vbr", "-cq", &q([19, 24, 29]), "-b:v", "0"]
                .into_iter()
                .map(String::from)
                .collect(),
            Encoder::Amd => {
                let qp = q([18, 23, 28]);
                ["-quality", "quality", "-rc", "cqp", "-qp_i", &qp, "-qp_p", &qp, "-qp_b", &qp].into_iter().map(String::from).collect()
            }
            Encoder::Intel => ["-global_quality", &q([19, 24, 29]), "-preset", "medium"].into_iter().map(String::from).collect(),
            Encoder::Cpu if hevc => ["-preset", "medium", "-crf", &q([20, 25, 30])].into_iter().map(String::from).collect(),
            Encoder::Cpu => ["-preset", "medium", "-crf", &q([18, 22, 27])].into_iter().map(String::from).collect(),
        };
        args.extend(more);
        args.extend(["-pix_fmt", "yuv420p"].map(String::from));
        if hevc {
            // So Apple's and Windows' players open HEVC in MP4.
            args.extend(["-tag:v", "hvc1"].map(String::from));
        }
        args
    }
}

/// The graphics card encoders that work here, found once by making a short test video.
fn gpu_encoder(ffmpeg: &str, hevc: bool) -> Option<Encoder> {
    static FOUND: LazyLock<Mutex<HashMap<bool, Option<Encoder>>>> = LazyLock::new(Default::default);
    if let Some(known) = FOUND.lock().unwrap().get(&hevc) {
        return *known;
    }
    let found = [Encoder::Nvidia, Encoder::Amd, Encoder::Intel].into_iter().find(|e| {
        create_ffmpeg_command(ffmpeg)
            .args(["-v", "error", "-f", "lavfi", "-i", "color=c=black:s=640x360:d=0.2", "-c:v", e.name(hevc), "-f", "null", "-"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    });
    FOUND.lock().unwrap().insert(hevc, found);
    found
}

#[derive(Serialize)]
pub struct Exported {
    /// What made the picture, such as "NVIDIA graphics card (NVENC)", or "copied".
    encoder: String,
}

/// Saves the edited video to `out`. Sends how far it is (0 to 1) as it goes. Fails with
/// "cancelled" when video_export_cancel is called.
#[tauri::command]
pub async fn video_export(
    path: String,
    out: String,
    edits: VideoEdits,
    options: ExportOptions,
    progress: Channel<f64>,
) -> Result<Exported, String> {
    CANCELLED.store(false, Ordering::SeqCst);
    tokio::task::spawn_blocking(move || {
        export(&path, Path::new(&out), &edits, &options, &|done| {
            let _ = progress.send(done);
        })
    })
    .await
    .map_err(|e| format!("Task join error: {e}"))?
}

#[tauri::command]
pub fn video_export_cancel() {
    CANCELLED.store(true, Ordering::SeqCst);
}

/// A folder for the edited sound tracks while saving, removed afterwards.
struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn export(path: &str, out: &Path, edits: &VideoEdits, options: &ExportOptions, progress: &dyn Fn(f64)) -> Result<Exported, String> {
    let ffmpeg = find_ffmpeg()?;
    let info = parse_info(&ffmpeg_info(&ffmpeg, path)?)?;
    let mut start = edits.start;
    let copy = options.copy_video && audio_edit::kept_parts(&Edits::cut(start, edits.end, edits.cuts.clone()), info.duration).len() == 1;
    if copy && start > 0.0 {
        // A copied picture can only start on a full picture (a keyframe), so the sound starts
        // there too.
        start = keyframe_before(&ffmpeg, path, start).unwrap_or(0.0);
    }
    let whole = Edits::cut(start, edits.end, edits.cuts.clone());
    let parts = audio_edit::kept_parts(&whole, info.duration);
    let length: f64 = parts.iter().map(|(a, b)| b - a).sum();
    if length <= 0.0 {
        return Err("Nothing is left to save: everything has been cut.".into());
    }
    let mkv = options.container == "mkv";
    let hevc = options.codec == "hevc";

    // The sound tracks first, edited the way the sound editor does it.
    let scratch = Scratch(std::env::temp_dir().join(format!("dev-toolkit-video-{}", uuid::Uuid::new_v4().simple())));
    std::fs::create_dir_all(&scratch.0).map_err(|e| e.to_string())?;
    let sound_share = if edits.tracks.is_empty() { 0.0 } else { 0.12 };
    let mut sounds = Vec::new();
    for (n, track) in edits.tracks.iter().enumerate() {
        if track.index >= info.tracks.len() {
            return Err(format!("There's no sound track {}.", track.index + 1));
        }
        let file = scratch.0.join(format!("track{n}.flac"));
        let mut track_edits = track.edits.clone();
        track_edits.set_cuts(start, edits.end, edits.cuts.clone());
        let share = sound_share / edits.tracks.len() as f64;
        audio_edit::export(path, track.index, &file, &track_edits, "flac", 0, &CANCELLED, |done| {
            progress(share * (n as f64 + done))
        })?;
        sounds.push((file, track.name.clone()));
    }

    let part_file = out.with_file_name(format!(
        ".{}.{}.part",
        out.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(),
        &uuid::Uuid::new_v4().simple().to_string()[..8]
    ));
    let tries: Vec<Option<Encoder>> = if copy {
        vec![None]
    } else if options.gpu {
        match gpu_encoder(&ffmpeg, hevc) {
            // The card may not take every size of video, so the processor is the backup.
            Some(e) => vec![Some(e), Some(Encoder::Cpu)],
            None => vec![Some(Encoder::Cpu)],
        }
    } else {
        vec![Some(Encoder::Cpu)]
    };
    let mut last_error = String::new();
    for encoder in tries {
        let args = command_args(path, &part_file, &parts, &sounds, options, encoder, mkv, hevc);
        match run_ffmpeg(&ffmpeg, &args, length, &|done| progress(sound_share + (1.0 - sound_share) * done)) {
            Ok(()) => {
                std::fs::rename(&part_file, out).map_err(|e| {
                    let _ = std::fs::remove_file(&part_file);
                    format!("Couldn't write {}: {e}", out.display())
                })?;
                progress(1.0);
                return Ok(Exported { encoder: encoder.map(|e| e.label().to_string()).unwrap_or_else(|| "copied".into()) });
            }
            Err(e) => {
                let _ = std::fs::remove_file(&part_file);
                if e == "cancelled" {
                    return Err(e);
                }
                last_error = e;
            }
        }
    }
    Err(format!("FFmpeg couldn't save the video: {last_error}"))
}

/// ffprobe, which comes with FFmpeg.
fn ffprobe_for(ffmpeg: &str) -> String {
    let path = Path::new(ffmpeg);
    match path.parent() {
        Some(folder) if !folder.as_os_str().is_empty() => folder.join("ffprobe.exe").to_string_lossy().to_string(),
        _ => "ffprobe".to_string(),
    }
}

/// The time of the last full picture (keyframe) at or before `t`.
fn keyframe_before(ffmpeg: &str, path: &str, t: f64) -> Option<f64> {
    let out = create_ffmpeg_command(&ffprobe_for(ffmpeg))
        .args(["-v", "error", "-select_streams", "v:0", "-skip_frame", "nokey", "-show_entries", "frame=pts_time"])
        .args(["-of", "csv=p=0", "-read_intervals", &format!("{:.3}%{:.3}", (t - 20.0).max(0.0), t + 0.05), path])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|l| l.split(',').next()?.trim().parse::<f64>().ok())
        .filter(|k| *k <= t + 0.001)
        .reduce(f64::max)
}

#[allow(clippy::too_many_arguments)]
fn command_args(
    path: &str,
    part_file: &Path,
    parts: &[(f64, f64)],
    sounds: &[(PathBuf, String)],
    options: &ExportOptions,
    encoder: Option<Encoder>,
    mkv: bool,
    hevc: bool,
) -> Vec<String> {
    let first = parts[0].0;
    let last = parts[parts.len() - 1].1;
    let mut args: Vec<String> = ["-v", "error", "-nostats", "-progress", "pipe:1"].map(String::from).to_vec();
    // Reading starts at the first part kept, so nothing before it is decoded.
    args.extend(["-ss".into(), format!("{first:.3}"), "-to".into(), format!("{last:.3}"), "-i".into(), path.into()]);
    for (file, _) in sounds {
        args.extend(["-i".into(), file.to_string_lossy().to_string()]);
    }

    let mut filters = Vec::new();
    let video_out = if parts.len() == 1 {
        "0:v:0".to_string()
    } else {
        let labels: Vec<String> = (0..parts.len()).map(|i| format!("[s{i}]")).collect();
        filters.push(format!("[0:v:0]split={}{}", parts.len(), labels.concat()));
        for (i, (a, b)) in parts.iter().enumerate() {
            filters.push(format!("[s{i}]trim=start={:.4}:end={:.4},setpts=PTS-STARTPTS[v{i}]", a - first, b - first));
        }
        let all: String = (0..parts.len()).map(|i| format!("[v{i}]")).collect();
        filters.push(format!("{all}concat=n={}:v=1:a=0[vout]", parts.len()));
        "[vout]".to_string()
    };
    let mut audio_maps: Vec<String> = Vec::new();
    if options.mix && sounds.len() > 1 {
        let inputs: String = (1..=sounds.len()).map(|i| format!("[{i}:a]")).collect();
        filters.push(format!("{inputs}amix=inputs={}:normalize=0:duration=longest[aout]", sounds.len()));
        audio_maps.push("[aout]".into());
    } else {
        audio_maps.extend((1..=sounds.len()).map(|i| format!("{i}:a")));
    }
    if !filters.is_empty() {
        args.extend(["-filter_complex".into(), filters.join(";")]);
    }
    args.extend(["-map".into(), video_out]);
    for map in &audio_maps {
        args.extend(["-map".into(), map.clone()]);
    }

    match encoder {
        Some(e) => args.extend(e.args(hevc, &options.quality)),
        None => args.extend(["-c:v", "copy"].map(String::from)),
    }
    if !audio_maps.is_empty() {
        if mkv && options.lossless_audio {
            args.extend(["-c:a", "flac"].map(String::from));
        } else {
            args.extend(["-c:a", "aac", "-b:a", "192k"].map(String::from));
        }
    }
    // Track names, so they're still told apart in other editors.
    if !options.mix || sounds.len() == 1 {
        for (i, (_, name)) in sounds.iter().enumerate() {
            args.extend([format!("-metadata:s:a:{i}"), format!("title={name}")]);
            args.extend([format!("-metadata:s:a:{i}"), format!("handler_name={name}")]);
        }
    }
    args.extend(["-map_metadata", "0", "-map_chapters", "-1"].map(String::from));
    if mkv {
        args.extend(["-f", "matroska"].map(String::from));
    } else {
        args.extend(["-movflags", "+faststart", "-f", "mp4"].map(String::from));
    }
    args.extend(["-y".into(), part_file.to_string_lossy().to_string()]);
    args
}

/// Runs FFmpeg, following how far along the output it is.
fn run_ffmpeg(ffmpeg: &str, args: &[String], length: f64, progress: &dyn Fn(f64)) -> Result<(), String> {
    let mut child = create_ffmpeg_command(ffmpeg)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Couldn't run FFmpeg: {e}"))?;
    let mut errors = child.stderr.take().ok_or("No errors from FFmpeg")?;
    let errors = std::thread::spawn(move || {
        let mut text = String::new();
        let _ = errors.read_to_string(&mut text);
        text
    });
    let out = BufReader::new(child.stdout.take().ok_or("No output from FFmpeg")?);
    let mut cancelled = false;
    for line in out.lines().map_while(Result::ok) {
        if CANCELLED.load(Ordering::SeqCst) {
            let _ = child.kill();
            cancelled = true;
            break;
        }
        if let Some(us) = line.strip_prefix("out_time_us=").and_then(|v| v.trim().parse::<f64>().ok()) {
            progress((us / 1e6 / length).clamp(0.0, 0.99));
        }
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    let errors = errors.join().unwrap_or_default();
    if cancelled {
        return Err("cancelled".into());
    }
    if !status.success() {
        let text = errors.trim();
        return Err(text.lines().rev().take(4).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join("\n"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_obs_style_info() {
        let text = "Input #0, mov,mp4,m4a,3gp,3g2,mj2, from 'rec.mp4':
  Duration: 00:01:02.50, start: 0.000000, bitrate: 6000 kb/s
  Stream #0:0[0x1](und): Video: h264 (High) (avc1 / 0x31637661), yuv420p(tv, bt709, progressive), 1920x1080 [SAR 1:1 DAR 16:9], 5800 kb/s, 60 fps, 60 tbr, 15360 tbn (default)
    Metadata:
      handler_name    : VideoHandler
  Stream #0:1[0x2](und): Audio: aac (LC) (mp4a / 0x6134706D), 48000 Hz, stereo, fltp, 160 kb/s (default)
    Metadata:
      handler_name    : SoundHandler
  Stream #0:2[0x3](und): Audio: aac (LC) (mp4a / 0x6134706D), 48000 Hz, mono, fltp, 160 kb/s
    Metadata:
      handler_name    : Mic
  Stream #0:3[0x4](und): Video: mjpeg (Baseline), yuvj420p, 320x180 (attached pic)";
        let info = parse_info(text).unwrap();
        assert_eq!((info.width, info.height, info.fps, info.video_codec.as_str()), (1920, 1080, 60.0, "h264"));
        assert!((info.duration - 62.5).abs() < 1e-9);
        assert_eq!(info.tracks.len(), 2);
        assert_eq!((info.tracks[0].name.as_str(), info.tracks[0].channels), ("Track 1", 2));
        assert_eq!((info.tracks[1].name.as_str(), info.tracks[1].channels), ("Mic", 1));
        assert!(parse_info("Duration: 00:00:01.00\n  Stream #0:0: Audio: mp3, 44100 Hz, stereo").is_err());
    }

    /// Makes a video with two sound tracks like an OBS recording, cuts it, and checks the
    /// result. Skipped without FFmpeg.
    #[test]
    fn edits_a_two_track_video() {
        let Ok(ffmpeg) = find_ffmpeg() else { return };
        let dir = std::env::temp_dir().join(format!("video-edit-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        let source = dir.join("rec.mp4");
        let made = create_ffmpeg_command(&ffmpeg)
            .args(["-v", "error", "-f", "lavfi", "-i", "testsrc=size=320x240:rate=30:duration=6"])
            .args(["-f", "lavfi", "-i", "sine=frequency=440:duration=6", "-f", "lavfi", "-i", "sine=frequency=880:duration=6"])
            .args(["-map", "0", "-map", "1", "-map", "2", "-c:v", "libx264", "-g", "30", "-c:a", "aac", "-metadata:s:a:1", "title=Mic"])
            .arg(&source)
            .status()
            .unwrap();
        assert!(made.success());
        let source = source.to_string_lossy().to_string();
        let info = parse_info(&ffmpeg_info(&ffmpeg, &source).unwrap()).unwrap();
        assert_eq!(info.tracks.len(), 2);
        assert_eq!(info.tracks[1].name, "Mic");

        let track = |index: usize, name: &str| TrackEdit { index, name: name.into(), edits: Edits::cut(0.0, 6.0, vec![]) };
        let edits = VideoEdits { start: 0.5, end: 5.5, cuts: vec![(2.0, 3.0)], tracks: vec![track(0, "Desktop"), track(1, "Mic")] };
        let options = |mix: bool, gpu: bool, container: &str| ExportOptions {
            container: container.into(),
            codec: "h264".into(),
            quality: "small".into(),
            gpu,
            mix,
            copy_video: false,
            lossless_audio: false,
        };
        for (mix, gpu, container) in [(false, false, "mp4"), (true, true, "mkv")] {
            let out = dir.join(format!("out-{mix}.{container}"));
            export(&source, &out, &edits, &options(mix, gpu, container), &|_| {}).unwrap();
            let saved = parse_info(&ffmpeg_info(&ffmpeg, &out.to_string_lossy()).unwrap()).unwrap();
            assert!((saved.duration - 4.0).abs() < 0.1, "{}", saved.duration);
            assert_eq!(saved.tracks.len(), if mix { 1 } else { 2 });
            if !mix {
                assert_eq!(saved.tracks[1].name, "Mic");
            }
        }

        // Keyframes are every second (30 frames), so 1.5 s starts at 1 s.
        assert!((keyframe_before(&ffmpeg, &source, 1.5).unwrap() - 1.0).abs() < 0.01);
        // Trimmed, with the picture copied as it is: it starts on the keyframe before 1.5 s.
        let trimmed = VideoEdits { start: 1.5, end: 4.0, cuts: vec![], tracks: vec![track(0, "Desktop")] };
        let mut quick = options(false, false, "mp4");
        quick.copy_video = true;
        let out = dir.join("quick.mp4");
        let done = export(&source, &out, &trimmed, &quick, &|_| {}).unwrap();
        assert_eq!(done.encoder, "copied");
        let saved = parse_info(&ffmpeg_info(&ffmpeg, &out.to_string_lossy()).unwrap()).unwrap();
        assert!((saved.duration - 3.0).abs() < 0.1, "{}", saved.duration);

        assert!(std::fs::read_dir(&dir).unwrap().all(|e| !e.unwrap().file_name().to_string_lossy().ends_with(".part")));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
