//! Deterministic offline PNG-sequence and FFmpeg MP4 video exporter for `studio-engine`.
//!
//! Tracks frame-by-frame export jobs (guaranteed fixed timestep `start_time_s + frame / fps`)
//! and invokes external `ffmpeg` to mux `frame_%04d.png` + optional audio track into `render.mp4`,
//! with optional exact resolution & aspect-ratio scaling/center-cropping (`16:9`, `9:16` Shorts,
//! `1:1`, `4:3`, `2.39:1` Anamorphic).

#![allow(dead_code)]

use serde::{Deserialize, Serialize};
use crate::audio_engine::DecodedClip;
use glam::Vec3;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use studio_timeline::Sequence;

/// Sample rate for deterministic offline MP4 audio mixdown (`48 kHz` stereo 16-bit PCM WAV).
pub const MIXDOWN_SAMPLE_RATE: u32 = 48_000;

/// Filename written inside the export output directory for offline multi-track audio mixdowns.
pub const DEFAULT_MIXDOWN_WAV: &str = "mixdown.wav";

/// Resolved offline audio source ready for deterministic frame-locked WAV mixdown.
#[derive(Clone, Debug)]
pub struct OfflineAudioClip {
    pub clip: Arc<DecodedClip>,
    pub start_time_s: f64,
    pub trim_in_s: f64,
    pub trim_out_s: f64,
    pub fade_in_s: f32,
    pub fade_out_s: f32,
    pub volume: f32,
    pub pitch: f32,
    pub pan: f32,
    pub looping: bool,
    pub explicit_duration_s: Option<f64>,
    pub spatial_pos: Option<[f32; 3]>,
    pub attach_actor: Option<String>,
    pub attenuation_radius: f32,
}
use studio_cinematics::AspectRatioGuide;

/// Default FFmpeg input filename pattern for exported PNG sequences.
pub const FRAME_FILE_PATTERN: &str = "frame_%04d.png";

/// Default encoded MP4 filename written inside the export output directory.
pub const DEFAULT_MP4_FILENAME: &str = "render.mp4";

/// Returns the canonical 0-padded PNG filename for `frame_index` (`frame_0000.png`, ...).
pub fn frame_file_name(frame_index: u32) -> String {
    format!("frame_{frame_index:04}.png")
}

/// Returns the full output path for `frame_index` inside `output_dir`.
pub fn frame_file_path(output_dir: &Path, frame_index: u32) -> PathBuf {
    output_dir.join(frame_file_name(frame_index))
}

/// High-level UI / telemetry status for an offline export pipeline.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum ExportStatus {
    #[default]
    Idle,
    Rendering {
        completed_frames: u32,
        total_frames: u32,
        fps: u32,
    },
    EncodingMp4 {
        total_frames: u32,
        fps: u32,
    },
    Completed {
        output_path: PathBuf,
        total_frames: u32,
        fps: u32,
        is_mp4: bool,
    },
    Failed {
        output_dir: PathBuf,
        message: String,
    },
}

impl ExportStatus {
    /// Human-readable one-line status message for the Studio status bar.
    pub fn summary(&self) -> String {
        match self {
            Self::Idle => String::new(),
            Self::Rendering {
                completed_frames,
                total_frames,
                fps,
            } => format!("Exporting frame {completed_frames}/{total_frames} @ {fps} FPS..."),
            Self::EncodingMp4 { total_frames, fps } => {
                format!("Encoding MP4 with FFmpeg ({total_frames} frames @ {fps} FPS)...")
            }
            Self::Completed {
                output_path,
                total_frames,
                fps,
                is_mp4: true,
            } => format!(
                "Export complete: {} ({total_frames} frames @ {fps} FPS)",
                output_path.display()
            ),
            Self::Completed {
                output_path,
                total_frames,
                fps,
                is_mp4: false,
            } => format!(
                "PNG sequence exported: {} ({total_frames} frames @ {fps} FPS)",
                output_path.display()
            ),
            Self::Failed {
                output_dir,
                message,
            } => format!("Export failed in {}: {message}", output_dir.display()),
        }
    }
}

/// Camera source captured during offline video export.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ExportCameraSource {
    #[default]
    DirectorCamera,
    EditorCamera,
    LiveViewport,
}

impl ExportCameraSource {
    /// All camera export source options in UI display order.
    pub const ALL: &'static [Self] =
        &[Self::DirectorCamera, Self::EditorCamera, Self::LiveViewport];

    /// Human-readable label for export dialogs and badges.
    pub fn label(self) -> &'static str {
        match self {
            Self::DirectorCamera => "Director Camera",
            Self::EditorCamera => "Editor Camera",
            Self::LiveViewport => "Live Viewport",
        }
    }
}

/// Complete user-configurable offline video export specification (resolution, FPS, shot range,
/// aspect preset label, output folder, MP4 toggle, and camera source).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct VideoExportConfig {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub start_time_s: f64,
    pub end_time_s: f64,
    pub encode_mp4: bool,
    pub aspect_label: String,
    pub output_dir: PathBuf,
    pub camera_source: ExportCameraSource,
}

impl Default for VideoExportConfig {
    fn default() -> Self {
        let guide = AspectRatioGuide::Landscape16x9;
        let [width, height] = guide.recommended_resolution();
        Self {
            width,
            height,
            fps: 30,
            start_time_s: 0.0,
            end_time_s: 10.0,
            encode_mp4: true,
            aspect_label: guide.label().to_string(),
            output_dir: PathBuf::from("exports/render"),
            camera_source: ExportCameraSource::DirectorCamera,
        }
    }
}

impl VideoExportConfig {
    /// Applies an [`AspectRatioGuide`], syncing `width`, `height`, and `aspect_label`.
    pub fn apply_aspect_guide(&mut self, guide: AspectRatioGuide) {
        let [w, h] = guide.recommended_resolution();
        self.width = w;
        self.height = h;
        self.aspect_label = guide.label().to_string();
    }

    /// Clamped shot range duration in seconds (`>= 0.0`).
    pub fn duration_s(&self) -> f64 {
        (self.end_time_s - self.start_time_s).max(0.0)
    }

    /// Total frames to render for `[start_time_s..end_time_s]` at `fps` (minimum `1`).
    pub fn total_frames(&self) -> u32 {
        ((self.duration_s() * f64::from(self.fps.max(1))).ceil() as u32).max(1)
    }

    /// Returns `Some((width, height))` when explicit target dimensions are configured (`>= 2`).
    pub fn target_resolution(&self) -> Option<(u32, u32)> {
        if self.width >= 2 && self.height >= 2 {
            Some((self.width, self.height))
        } else {
            None
        }
    }
}

/// Deterministic offline frame-by-frame export job (PNG sequence + optional FFmpeg MP4).
#[derive(Clone, Debug)]
pub struct ExportJob {
    pub output_dir: PathBuf,
    pub fps: u32,
    pub total_frames: u32,
    pub next_frame: u32,
    pub waiting_readback: bool,
    pub encode_mp4: bool,
    pub was_playing: bool,
    pub was_director: bool,
    /// Optional target output width in pixels (`0` = keep native capture width).
    pub target_width: u32,
    /// Optional target output height in pixels (`0` = keep native capture height).
    pub target_height: u32,
    /// Shot start timestamp in timeline seconds (`>= 0.0`).
    pub start_time_s: f64,
    /// Shot end timestamp in timeline seconds (`<= start_time_s` falls back to sequence `max_duration`).
    pub end_time_s: f64,
}

impl ExportJob {
    /// Creates the output directory and initializes a new deterministic [`ExportJob`] covering
    /// `[0.0..sequence_duration]` at native capture resolution (legacy helper).
    pub fn start(
        output_dir: PathBuf,
        fps: u32,
        total_frames: u32,
        encode_mp4: bool,
        was_playing: bool,
        was_director: bool,
    ) -> Result<Self, String> {
        Self::start_range(
            output_dir,
            fps,
            total_frames,
            encode_mp4,
            was_playing,
            was_director,
            0,
            0,
            0.0,
            0.0,
        )
    }

    /// Creates the output directory and initializes an [`ExportJob`] from a [`VideoExportConfig`],
    /// capturing the exact shot range `[config.start_time_s..config.end_time_s]` at exact `fps`
    /// and target output dimensions.
    pub fn start_with_config(
        config: &VideoExportConfig,
        was_playing: bool,
        was_director: bool,
    ) -> Result<Self, String> {
        let fps = config.fps.clamp(1, 240);
        let start_s = config.start_time_s.max(0.0);
        let end_s = config.end_time_s.max(start_s);
        let total_frames = ((end_s - start_s) * f64::from(fps)).ceil().max(1.0) as u32;
        Self::start_range(
            config.output_dir.clone(),
            fps,
            total_frames,
            config.encode_mp4,
            was_playing,
            was_director,
            config.width,
            config.height,
            start_s,
            end_s,
        )
    }

    /// Full constructor allowing explicit target resolution and `[start_time_s..end_time_s]` shot bounds.
    #[allow(clippy::too_many_arguments)]
    pub fn start_range(
        output_dir: PathBuf,
        fps: u32,
        total_frames: u32,
        encode_mp4: bool,
        was_playing: bool,
        was_director: bool,
        target_width: u32,
        target_height: u32,
        start_time_s: f64,
        end_time_s: f64,
    ) -> Result<Self, String> {
        std::fs::create_dir_all(&output_dir).map_err(|e| {
            format!(
                "Failed to create export directory {}: {e}",
                output_dir.display()
            )
        })?;
        let start_time_s = start_time_s.max(0.0);
        Ok(Self {
            output_dir,
            fps: fps.max(1),
            total_frames: total_frames.max(1),
            next_frame: 0,
            waiting_readback: false,
            encode_mp4,
            was_playing,
            was_director,
            target_width,
            target_height,
            start_time_s,
            end_time_s: if end_time_s > start_time_s {
                end_time_s
            } else {
                0.0
            },
        })
    }

    /// Returns `Some((target_width, target_height))` if explicit output scaling was requested.
    pub fn target_resolution(&self) -> Option<(u32, u32)> {
        if self.target_width >= 2 && self.target_height >= 2 {
            Some((self.target_width, self.target_height))
        } else {
            None
        }
    }

    /// Returns `true` when all frames have been rendered and saved.
    pub fn is_complete(&self) -> bool {
        self.next_frame >= self.total_frames
    }

    /// Returns `(completed_frames, total_frames)` for progress bar rendering.
    pub fn progress(&self) -> (u32, u32) {
        (self.next_frame.min(self.total_frames), self.total_frames)
    }

    /// Computes deterministic timeline timestamp (seconds) for the current frame inside the
    /// active shot range `[start_time_s..end_time_s]`, clamped to `max_duration`.
    pub fn current_time_seconds(&self, max_duration: f64) -> f64 {
        let max_dur = max_duration.max(0.0);
        let range_start = self.start_time_s.clamp(0.0, max_dur);
        let range_end = if self.end_time_s > self.start_time_s {
            self.end_time_s.min(max_dur).max(range_start)
        } else {
            max_dur
        };
        let t = range_start + (f64::from(self.next_frame) / f64::from(self.fps.max(1)));
        t.min(range_end)
    }

    /// Returns the PNG destination path for `self.next_frame`.
    pub fn current_frame_path(&self) -> PathBuf {
        frame_file_path(&self.output_dir, self.next_frame)
    }

    /// Marks the active readback frame as written and advances `next_frame`.
    pub fn mark_frame_saved(&mut self) {
        self.waiting_readback = false;
        self.next_frame = self.next_frame.saturating_add(1);
    }

    /// Converts the active job state into an [`ExportStatus::Rendering`] snapshot.
    pub fn rendering_status(&self) -> ExportStatus {
        ExportStatus::Rendering {
            completed_frames: self.next_frame.min(self.total_frames),
            total_frames: self.total_frames,
            fps: self.fps,
        }
    }
}

/// Builds the FFmpeg `-vf` video filter string for an optional `(width, height)` target.
///
/// When `target_resolution` is `Some((w, h))` (`w >= 2 && h >= 2`), emits an even-dimension
/// `scale=W:H:force_original_aspect_ratio=increase,crop=W:H` filter so exports match exact
/// target aspect ratios (`9:16` Shorts `1080x1920`, `16:9` `1920x1080`, `1:1`, `4:3`, `2.39:1`)
/// with clean center-cropping and zero letterboxing distortion.
pub fn build_ffmpeg_video_filter(target_resolution: Option<(u32, u32)>) -> String {
    match target_resolution {
        Some((w, h)) if w >= 2 && h >= 2 => {
            let even_w = (w + 1) & !1;
            let even_h = (h + 1) & !1;
            format!(
                "scale={even_w}:{even_h}:force_original_aspect_ratio=increase,crop={even_w}:{even_h}"
            )
        }
        _ => "pad=ceil(iw/2)*2:ceil(ih/2)*2".to_string(),
    }
}

/// Builds the exact `ffmpeg` CLI argument vector and expected `render.mp4` output path
/// using native captured frame dimensions (legacy helper).
pub fn build_ffmpeg_args(
    output_dir: &Path,
    fps: u32,
    audio_path: Option<&Path>,
) -> (PathBuf, Vec<String>) {
    build_ffmpeg_args_with_resolution(output_dir, fps, audio_path, None)
}

/// Builds the exact `ffmpeg` CLI argument vector and expected `render.mp4` output path with
/// optional target `(width, height)` aspect-preserving scale + center-crop filtering.
pub fn build_ffmpeg_args_with_resolution(
    output_dir: &Path,
    fps: u32,
    audio_path: Option<&Path>,
    target_resolution: Option<(u32, u32)>,
) -> (PathBuf, Vec<String>) {
    let mp4_path = output_dir.join(DEFAULT_MP4_FILENAME);
    let pattern = output_dir.join(FRAME_FILE_PATTERN);
    let fps_str = fps.max(1).to_string();
    let pat_str = pattern.to_string_lossy().into_owned();
    let mp4_str = mp4_path.to_string_lossy().into_owned();
    let audio_str = audio_path.map(|p| p.to_string_lossy().into_owned());
    let vf_filter = build_ffmpeg_video_filter(target_resolution);

    let mut args = vec![
        "-y".to_string(),
        "-framerate".to_string(),
        fps_str,
        "-i".to_string(),
        pat_str,
    ];
    if let Some(ref a) = audio_str {
        args.push("-i".to_string());
        args.push(a.clone());
    }
    args.extend([
        "-vf".to_string(),
        vf_filter,
        "-c:v".to_string(),
        "libx264".to_string(),
        "-pix_fmt".to_string(),
        "yuv420p".to_string(),
        "-crf".to_string(),
        "18".to_string(),
    ]);
    if audio_str.is_some() {
        args.extend([
            "-c:a".to_string(),
            "aac".to_string(),
            "-b:a".to_string(),
            "192k".to_string(),
        ]);
    }
    args.push(mp4_str);

    (mp4_path, args)
}

#[inline]
fn mixdown_soft_clip(x: f32) -> f32 {
    const KNEE: f32 = 0.68;
    let abs = x.abs();
    if abs <= KNEE {
        x
    } else {
        let excess = (abs - KNEE) / (1.0 - KNEE);
        let shaped = KNEE + (1.0 - KNEE) * excess.tanh();
        shaped.copysign(x)
    }
}

#[inline]
fn mixdown_stereo_gains(gain: f32, pan: f32) -> (f32, f32) {
    let g = gain.clamp(0.0, 2.5);
    let p = pan.clamp(-1.0, 1.0);
    let angle = (p + 1.0) * std::f32::consts::FRAC_PI_4;
    (
        g * angle.cos() * std::f32::consts::SQRT_2 * 0.70710677,
        g * angle.sin() * std::f32::consts::SQRT_2 * 0.70710677,
    )
}

/// Renders a deterministic 48 kHz 16-bit stereo PCM WAV mixdown covering `[start_time_s..end_time_s]`
/// across all resolved multi-track timeline clips, sequencer SFX cues, trims, fades, pitch, loops,
/// and optional 3D spatial camera attenuation.
///
/// Returns `Ok(None)` if there are no audible clips or audio is muted; otherwise writes `output_wav`
/// with exact length `round((end_time_s - start_time_s) * 48000)` samples so FFmpeg muxing stays
/// frame-accurate without truncating the video stream.
pub fn render_offline_mixdown_wav(
    output_wav: &Path,
    start_time_s: f64,
    end_time_s: f64,
    master_volume: f32,
    muted: bool,
    sequence: &Sequence,
    clips: &[OfflineAudioClip],
) -> Result<Option<PathBuf>, String> {
    let span_s = end_time_s - start_time_s;
    if clips.is_empty() || muted || master_volume <= 1e-4 || !span_s.is_finite() || span_s <= 1e-4 {
        return Ok(None);
    }

    let total_frames = (span_s * f64::from(MIXDOWN_SAMPLE_RATE)).round().max(1.0) as usize;
    let mut mix = vec![[0.0f32; 2]; total_frames];
    let inv_out_sr = 1.0 / f64::from(MIXDOWN_SAMPLE_RATE);

    for item in clips {
        let samples = &item.clip.samples;
        if samples.is_empty() || item.volume <= 1e-4 {
            continue;
        }
        let src_sr = f64::from(item.clip.sample_rate.max(8_000));
        let src_total_s = samples.len() as f64 / src_sr;
        let trim_in_s = item.trim_in_s.clamp(0.0, (src_total_s - 0.02).max(0.0));
        let trim_end_s = (src_total_s - item.trim_out_s.max(0.0))
            .clamp(trim_in_s + 0.02, src_total_s);
        let trimmed_src_s = (trim_end_s - trim_in_s).max(0.02);
        let pitch = f64::from(item.pitch.clamp(0.1, 4.0));
        let clip_dur_s = if item.looping {
            item.explicit_duration_s
                .filter(|d| d.is_finite() && *d > 0.05)
                .unwrap_or(span_s)
        } else {
            (trimmed_src_s / pitch).max(0.02)
        };
        let clip_start = item.start_time_s;
        let clip_end = clip_start + clip_dur_s;
        if clip_end <= start_time_s || clip_start >= end_time_s {
            continue;
        }

        let seg_start_s = clip_start.max(start_time_s);
        let seg_end_s = clip_end.min(end_time_s);
        let f_start = ((seg_start_s - start_time_s) * f64::from(MIXDOWN_SAMPLE_RATE))
            .floor()
            .max(0.0) as usize;
        let f_end = (((seg_end_s - start_time_s) * f64::from(MIXDOWN_SAMPLE_RATE)).ceil() as usize)
            .min(total_frames);

        let trim_start_frame = trim_in_s * src_sr;
        let trim_end_frame = (trim_end_s * src_sr).min(samples.len() as f64);
        let active_src_frames = (trim_end_frame - trim_start_frame).max(1.0);
        let is_spatial = item.spatial_pos.is_some() || item.attach_actor.is_some();
        let (mut cur_gl, mut cur_gr) = mixdown_stereo_gains(item.volume, item.pan);

        for (i, out_frame) in mix[f_start..f_end].iter_mut().enumerate() {
            let out_idx = f_start + i;
            let world_t = start_time_s + out_idx as f64 * inv_out_sr;
            let local_t = world_t - clip_start;
            if local_t < 0.0 || local_t >= clip_dur_s {
                continue;
            }

            // Recompute 3D spatial attenuation/panning every 64 frames (~1.3 ms) along Director camera
            if is_spatial && i % 64 == 0 {
                let src_pos = if let Some(actor_name) = &item.attach_actor {
                    sequence
                        .actors
                        .iter()
                        .find(|a| a.name == *actor_name)
                        .map(|a| a.root_position.sample(world_t, Vec3::ZERO))
                        .or_else(|| item.spatial_pos.map(Vec3::from))
                } else {
                    item.spatial_pos.map(Vec3::from)
                };
                if let Some(pos) = src_pos {
                    let cam = sequence.camera.sample(world_t);
                    let forward = (cam.target - cam.position).normalize_or(Vec3::NEG_Z);
                    let right = forward.cross(Vec3::Y).normalize_or(Vec3::X);
                    let to_src = pos - cam.position;
                    let dist = to_src.length();
                    let radius = item.attenuation_radius.max(1.0);
                    let atten = (1.0 - (dist / radius)).clamp(0.0, 1.0);
                    let spatial_gain = item.volume * atten * atten;
                    let spatial_pan = if dist > 0.01 {
                        (item.pan + (to_src / dist).dot(right)).clamp(-1.0, 1.0)
                    } else {
                        item.pan
                    };
                    let (gl, gr) = mixdown_stereo_gains(spatial_gain, spatial_pan);
                    cur_gl = gl;
                    cur_gr = gr;
                }
            }

            let mut src_pos_frames = trim_start_frame + local_t * pitch * src_sr;
            if item.looping {
                src_pos_frames =
                    trim_start_frame + (src_pos_frames - trim_start_frame).rem_euclid(active_src_frames);
            } else if src_pos_frames >= trim_end_frame {
                continue;
            }

            let idx0 = (src_pos_frames as usize).min(samples.len().saturating_sub(1));
            let idx1 = (idx0 + 1).min(samples.len().saturating_sub(1));
            let frac = (src_pos_frames - idx0 as f64) as f32;
            let s0 = samples[idx0];
            let s1 = samples[idx1];
            let sl = s0[0] + (s1[0] - s0[0]) * frac;
            let sr = s0[1] + (s1[1] - s0[1]) * frac;

            let mut env = 1.0f32;
            if item.fade_in_s > 0.001 && local_t < f64::from(item.fade_in_s) {
                env *= (local_t / f64::from(item.fade_in_s)) as f32;
            }
            if item.fade_out_s > 0.001 && local_t > clip_dur_s - f64::from(item.fade_out_s) {
                env *= ((clip_dur_s - local_t).max(0.0) / f64::from(item.fade_out_s)) as f32;
            }

            out_frame[0] += sl * cur_gl * env;
            out_frame[1] += sr * cur_gr * env;
        }
    }

    // Write 48 kHz stereo 16-bit PCM WAV
    if let Some(parent) = output_wav.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("Failed creating mixdown directory {}: {e}", parent.display()))?;
    }
    let data_bytes = (total_frames * 4) as u32; // 2 channels * 2 bytes (i16)
    let riff_len = 36u32.saturating_add(data_bytes);
    let mut wav = Vec::with_capacity(44 + data_bytes as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&riff_len.to_le_bytes());
    wav.extend_from_slice(b"WAVE");
    wav.extend_from_slice(b"fmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
    wav.extend_from_slice(&2u16.to_le_bytes()); // stereo
    wav.extend_from_slice(&MIXDOWN_SAMPLE_RATE.to_le_bytes());
    wav.extend_from_slice(&(MIXDOWN_SAMPLE_RATE * 4).to_le_bytes()); // byte rate
    wav.extend_from_slice(&4u16.to_le_bytes()); // block align
    wav.extend_from_slice(&16u16.to_le_bytes()); // bits per sample
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_bytes.to_le_bytes());

    let gain = master_volume.clamp(0.0, 1.5);
    for [l, r] in mix {
        let sl = (mixdown_soft_clip(l * gain).clamp(-1.0, 1.0) * 32767.0) as i16;
        let sr = (mixdown_soft_clip(r * gain).clamp(-1.0, 1.0) * 32767.0) as i16;
        wav.extend_from_slice(&sl.to_le_bytes());
        wav.extend_from_slice(&sr.to_le_bytes());
    }

    std::fs::write(output_wav, wav)
        .map_err(|e| format!("Failed writing offline mixdown {}: {e}", output_wav.display()))?;
    Ok(Some(output_wav.to_path_buf()))
}

/// Encodes `output_dir/frame_%04d.png` (plus an optional audio file) into `output_dir/render.mp4`
/// using the system `ffmpeg` binary (`H.264 / yuv420p / CRF 18`) at native capture dimensions.
pub fn encode_mp4_with_ffmpeg(
    output_dir: &Path,
    fps: u32,
    audio_path: Option<&Path>,
) -> Result<PathBuf, String> {
    encode_mp4_with_resolution(output_dir, fps, audio_path, None)
}

/// Encodes `output_dir/frame_%04d.png` (plus an optional audio file) into `output_dir/render.mp4`
/// with optional target `(width, height)` scaling/center-cropping for 9:16 Vertical Shorts,
/// 16:9 Landscape, 1:1 Square, 4:3 Classic, or 2.39:1 Anamorphic deliverables.
pub fn encode_mp4_with_resolution(
    output_dir: &Path,
    fps: u32,
    audio_path: Option<&Path>,
    target_resolution: Option<(u32, u32)>,
) -> Result<PathBuf, String> {
    let (mp4_path, args) =
        build_ffmpeg_args_with_resolution(output_dir, fps, audio_path, target_resolution);

    let status = Command::new("ffmpeg")
        .args(&args)
        .output()
        .map_err(|e| format!("Could not run ffmpeg: {e}"))?;

    if !status.status.success() {
        let stderr = String::from_utf8_lossy(&status.stderr);
        return Err(stderr.lines().last().unwrap_or("ffmpeg failed").to_string());
    }
    Ok(mp4_path)
}

/// Convenience helper that encodes a completed [`ExportJob`], automatically applying its
/// configured `target_width x target_height` scaling filter if set.
pub fn encode_mp4_for_job(job: &ExportJob, audio_path: Option<&Path>) -> Result<PathBuf, String> {
    encode_mp4_with_resolution(
        &job.output_dir,
        job.fps,
        audio_path,
        job.target_resolution(),
    )
}
