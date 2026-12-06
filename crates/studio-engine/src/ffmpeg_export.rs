//! Deterministic offline PNG-sequence and FFmpeg MP4 video exporter for `studio-engine`.
//!
//! Tracks frame-by-frame export jobs (guaranteed fixed timestep `frame / fps`) and invokes
//! external `ffmpeg` to mux `frame_%04d.png` + optional audio track into `render.mp4`.

#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::process::Command;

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
}

impl ExportJob {
    /// Creates the output directory and initializes a new deterministic [`ExportJob`].
    pub fn start(
        output_dir: PathBuf,
        fps: u32,
        total_frames: u32,
        encode_mp4: bool,
        was_playing: bool,
        was_director: bool,
    ) -> Result<Self, String> {
        std::fs::create_dir_all(&output_dir).map_err(|e| {
            format!(
                "Failed to create export directory {}: {e}",
                output_dir.display()
            )
        })?;
        Ok(Self {
            output_dir,
            fps: fps.max(1),
            total_frames: total_frames.max(1),
            next_frame: 0,
            waiting_readback: false,
            encode_mp4,
            was_playing,
            was_director,
        })
    }

    /// Returns `true` when all frames have been rendered and saved.
    pub fn is_complete(&self) -> bool {
        self.next_frame >= self.total_frames
    }

    /// Returns `(completed_frames, total_frames)` for progress bar rendering.
    pub fn progress(&self) -> (u32, u32) {
        (self.next_frame.min(self.total_frames), self.total_frames)
    }

    /// Computes deterministic timeline timestamp (seconds) for the current frame, clamped to `max_duration`.
    pub fn current_time_seconds(&self, max_duration: f64) -> f64 {
        (f64::from(self.next_frame) / f64::from(self.fps.max(1))).min(max_duration.max(0.0))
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

/// Builds the exact `ffmpeg` CLI argument vector and expected `render.mp4` output path.
pub fn build_ffmpeg_args(
    output_dir: &Path,
    fps: u32,
    audio_path: Option<&Path>,
) -> (PathBuf, Vec<String>) {
    let mp4_path = output_dir.join(DEFAULT_MP4_FILENAME);
    let pattern = output_dir.join(FRAME_FILE_PATTERN);
    let fps_str = fps.max(1).to_string();
    let pat_str = pattern.to_string_lossy().into_owned();
    let mp4_str = mp4_path.to_string_lossy().into_owned();
    let audio_str = audio_path.map(|p| p.to_string_lossy().into_owned());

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
        "pad=ceil(iw/2)*2:ceil(ih/2)*2".to_string(),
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
/// using the system `ffmpeg` binary (`H.264 / yuv420p / CRF 18`).
pub fn encode_mp4_with_ffmpeg(
    output_dir: &Path,
    fps: u32,
    audio_path: Option<&Path>,
) -> Result<PathBuf, String> {
    let (mp4_path, args) = build_ffmpeg_args(output_dir, fps, audio_path);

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
