//! Deterministic offline PNG-sequence and FFmpeg MP4 video exporter for `studio-engine`.
//!
//! Tracks frame-by-frame export jobs (guaranteed fixed timestep `start_time_s + frame / fps`)
//! and invokes external `ffmpeg` to mux `frame_%04d.png` + optional audio track into `render.mp4`,
//! with optional exact resolution & aspect-ratio scaling/center-cropping (`16:9`, `9:16` Shorts,
//! `1:1`, `4:3`, `2.39:1` Anamorphic).

#![allow(dead_code)]

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::Command;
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
            "-shortest".to_string(),
        ]);
    }
    args.push(mp4_str);

    (mp4_path, args)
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
