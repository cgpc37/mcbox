//! Master Sequencer document stored non-destructively inside `Sequence.extensions["sequencer"]`.
//!
//! Provides named cameras, multi-camera cut tracks with optional smooth blending,
//! typed gameplay/narrative/audio/fade events, environment curves (time-of-day, PostFX blend,
//! fade, letterbox), and reusable cutscene clip definitions.

use crate::{CameraPose, CameraTrack, Channel, Sequence};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Extension key inside [`Sequence::extensions`] storing [`SequencerDoc`].
pub const SEQUENCER_EXTENSION_KEY: &str = "sequencer";

fn default_lens_mm() -> f32 {
    50.0
}

fn default_true() -> bool {
    true
}

fn default_blend_s() -> f32 {
    0.5
}

fn default_one_f32() -> f32 {
    1.0
}

fn default_subtitle_seconds() -> f32 {
    3.0
}

/// Linearly interpolates between two [`CameraPose`] values by `t` clamped to `[0.0, 1.0]`.
pub fn lerp_camera_pose(a: CameraPose, b: CameraPose, t: f32) -> CameraPose {
    let t = t.clamp(0.0, 1.0);
    CameraPose {
        position: a.position.lerp(b.position, t),
        target: a.target.lerp(b.target, t),
        fov_degrees: a.fov_degrees + (b.fov_degrees - a.fov_degrees) * t,
        roll_degrees: a.roll_degrees + (b.roll_degrees - a.roll_degrees) * t,
    }
}

/// A named keyframed camera stored in [`SequencerDoc::cameras`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct NamedCamera {
    pub id: u32,
    pub name: String,
    pub track: CameraTrack,
    #[serde(default = "default_lens_mm")]
    pub lens_mm: f32,
}

impl Default for NamedCamera {
    fn default() -> Self {
        Self {
            id: 0,
            name: String::new(),
            track: CameraTrack::default(),
            lens_mm: default_lens_mm(),
        }
    }
}

/// A timed cut on the Master Sequencer camera track referencing a [`NamedCamera`] by ID.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CameraCut {
    pub id: u32,
    pub camera_id: u32,
    pub start: f64,
    pub end: f64,
    pub blend_s: f32,
}

/// Payload for a timed [`SequencerEvent`] fired when playback crosses its timestamp.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum SequencerEventKind {
    FireLogicEvent {
        #[serde(default)]
        name: String,
    },
    Subtitle {
        #[serde(default)]
        speaker: String,
        #[serde(default)]
        text: String,
        #[serde(default = "default_subtitle_seconds")]
        seconds: f32,
    },
    PlaySfx {
        #[serde(default)]
        sound: String,
        #[serde(default = "default_one_f32")]
        volume: f32,
    },
    SetVar {
        #[serde(default)]
        name: String,
        #[serde(default)]
        value: serde_json::Value,
    },
    PlayActorPose {
        #[serde(default)]
        actor: String,
        #[serde(default)]
        pose: String,
    },
    Fade {
        #[serde(default)]
        to_black: f32,
        #[serde(default = "default_blend_s")]
        seconds: f32,
    },
}

impl Default for SequencerEventKind {
    fn default() -> Self {
        Self::FireLogicEvent {
            name: String::new(),
        }
    }
}

impl SequencerEventKind {
    /// Short category badge for timeline flags and event lists.
    pub fn kind_tag(&self) -> &'static str {
        match self {
            Self::FireLogicEvent { .. } => "EVT",
            Self::Subtitle { .. } => "SUB",
            Self::PlaySfx { .. } => "SFX",
            Self::SetVar { .. } => "VAR",
            Self::PlayActorPose { .. } => "POSE",
            Self::Fade { .. } => "FADE",
        }
    }

    /// Compact human-readable summary of this event payload.
    pub fn summary(&self) -> String {
        match self {
            Self::FireLogicEvent { name } => format!("Event: {name}"),
            Self::Subtitle { speaker, text, .. } => {
                if speaker.is_empty() {
                    text.clone()
                } else {
                    format!("{speaker}: {text}")
                }
            }
            Self::PlaySfx { sound, volume } => format!("SFX {sound} ({:.0}%)", volume * 100.0),
            Self::SetVar { name, value } => format!("{name} = {value}"),
            Self::PlayActorPose { actor, pose } => format!("{actor} -> {pose}"),
            Self::Fade { to_black, seconds } => {
                format!("Fade {:.0}% ({seconds:.1}s)", to_black * 100.0)
            }
        }
    }
}

/// A single timed event marker on the Master Sequencer event track.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SequencerEvent {
    pub id: u32,
    pub time: f64,
    pub kind: SequencerEventKind,
    #[serde(default)]
    pub label: String,
}

impl SequencerEvent {
    /// Returns the explicit `label` if non-empty, otherwise a compact payload summary.
    pub fn display_label(&self) -> String {
        if !self.label.trim().is_empty() {
            self.label.clone()
        } else {
            self.kind.summary()
        }
    }
}

/// Identifier for one of the four environment animation channels in [`EnvCurves`].
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
pub enum EnvChannelId {
    #[default]
    TimeOfDay,
    PostFxBlend,
    Fade,
    Letterbox,
}

impl EnvChannelId {
    pub const ALL: [Self; 4] = [
        Self::TimeOfDay,
        Self::PostFxBlend,
        Self::Fade,
        Self::Letterbox,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::TimeOfDay => "Time of Day",
            Self::PostFxBlend => "PostFX Blend",
            Self::Fade => "Fade to Black",
            Self::Letterbox => "Letterbox",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::TimeOfDay => "ToD",
            Self::PostFxBlend => "PostFX",
            Self::Fade => "Fade",
            Self::Letterbox => "Letterbox",
        }
    }

    /// Sensible default value when inserting the first keyframe on an empty channel.
    pub fn default_key_value(self) -> f32 {
        match self {
            Self::TimeOfDay => 6000.0,
            Self::PostFxBlend => 1.0,
            Self::Fade => 0.0,
            Self::Letterbox => 2.39,
        }
    }

    /// Typical value bounds `(min, max)` used for Graph Editor framing and clamping.
    pub fn value_range(self) -> (f32, f32) {
        match self {
            Self::TimeOfDay => (0.0, 24_000.0),
            Self::PostFxBlend => (0.0, 1.0),
            Self::Fade => (0.0, 1.0),
            Self::Letterbox => (0.0, 2.76),
        }
    }
}

/// Keyframed environment channels reusing [`Channel`] (supporting Linear, SmoothStep, CatmullRom, Bezier).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EnvCurves {
    pub time_of_day: Channel,
    pub postfx_blend: Channel,
    pub fade: Channel,
    pub letterbox: Channel,
}

impl EnvCurves {
    pub fn channel(&self, id: EnvChannelId) -> &Channel {
        match id {
            EnvChannelId::TimeOfDay => &self.time_of_day,
            EnvChannelId::PostFxBlend => &self.postfx_blend,
            EnvChannelId::Fade => &self.fade,
            EnvChannelId::Letterbox => &self.letterbox,
        }
    }

    pub fn channel_mut(&mut self, id: EnvChannelId) -> &mut Channel {
        match id {
            EnvChannelId::TimeOfDay => &mut self.time_of_day,
            EnvChannelId::PostFxBlend => &mut self.postfx_blend,
            EnvChannelId::Fade => &mut self.fade,
            EnvChannelId::Letterbox => &mut self.letterbox,
        }
    }
}

/// Sampled environment curves at a single point in time.
///
/// Each field is `None` when its underlying [`Channel`] has no keyframes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EnvSample {
    pub time_of_day: Option<f32>,
    pub postfx_blend: Option<f32>,
    pub fade: Option<f32>,
    pub letterbox: Option<f32>,
}

/// Controls which camera pose [`crate::CutscenePlayer`] blends back to when a cutscene finishes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ReturnCamera {
    #[default]
    Player,
    Previous,
}

/// Reusable cutscene clip definition over a time span `[start, end]` inside a [`SequencerDoc`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CutsceneClipDef {
    pub name: String,
    pub start: f64,
    pub end: f64,
    #[serde(default = "default_true")]
    pub lock_input: bool,
    pub letterbox_aspect: f32,
    #[serde(default = "default_blend_s")]
    pub blend_in_s: f32,
    #[serde(default = "default_blend_s")]
    pub blend_out_s: f32,
    #[serde(default = "default_true")]
    pub skippable: bool,
    pub return_camera: ReturnCamera,
}

impl Default for CutsceneClipDef {
    fn default() -> Self {
        Self {
            name: String::new(),
            start: 0.0,
            end: 0.0,
            lock_input: true,
            letterbox_aspect: 0.0,
            blend_in_s: default_blend_s(),
            blend_out_s: default_blend_s(),
            skippable: true,
            return_camera: ReturnCamera::Player,
        }
    }
}

/// Root Master Sequencer document stored under `Sequence.extensions["sequencer"]`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SequencerDoc {
    pub cameras: Vec<NamedCamera>,
    pub cuts: Vec<CameraCut>,
    pub events: Vec<SequencerEvent>,
    pub env: EnvCurves,
    pub clips: Vec<CutsceneClipDef>,
}

impl SequencerDoc {
    /// Extension key in [`Sequence::extensions`].
    pub const EXTENSION_KEY: &'static str = SEQUENCER_EXTENSION_KEY;

    /// Deserializes a [`SequencerDoc`] from a `Sequence.extensions` map, returning defaults if absent or invalid.
    pub fn from_extensions(extensions: &BTreeMap<String, serde_json::Value>) -> Self {
        extensions
            .get(SEQUENCER_EXTENSION_KEY)
            .and_then(|v| serde_json::from_value::<Self>(v.clone()).ok())
            .unwrap_or_default()
    }

    /// Writes this [`SequencerDoc`] into a `Sequence.extensions` map under [`SEQUENCER_EXTENSION_KEY`].
    pub fn write_extensions(&self, extensions: &mut BTreeMap<String, serde_json::Value>) {
        if let Ok(value) = serde_json::to_value(self) {
            extensions.insert(SEQUENCER_EXTENSION_KEY.to_string(), value);
        }
    }

    /// Reads the [`SequencerDoc`] stored on `seq` (defaulting cleanly if not present).
    pub fn from_sequence(seq: &Sequence) -> Self {
        Self::from_extensions(&seq.extensions)
    }

    /// Persists this [`SequencerDoc`] into `seq.extensions["sequencer"]`.
    pub fn write_to(&self, seq: &mut Sequence) {
        self.write_extensions(&mut seq.extensions);
    }

    /// Returns the next unused positive numeric ID across cameras, cuts, and events.
    pub fn next_id(&self) -> u32 {
        let max_cam = self.cameras.iter().map(|c| c.id).max().unwrap_or(0);
        let max_cut = self.cuts.iter().map(|c| c.id).max().unwrap_or(0);
        let max_evt = self.events.iter().map(|e| e.id).max().unwrap_or(0);
        max_cam.max(max_cut).max(max_evt).saturating_add(1).max(1)
    }

    /// Adds a new [`NamedCamera`] and returns its allocated ID.
    pub fn add_camera(&mut self, name: impl Into<String>, track: CameraTrack, lens_mm: f32) -> u32 {
        let id = self.next_id();
        self.cameras.push(NamedCamera {
            id,
            name: name.into(),
            track,
            lens_mm: lens_mm.clamp(8.0, 400.0),
        });
        id
    }

    /// Adds a new [`CameraCut`], keeps cuts sorted by `start`, and returns its allocated ID.
    pub fn add_cut(&mut self, camera_id: u32, start: f64, end: f64, blend_s: f32) -> u32 {
        let id = self.next_id();
        let start = start.max(0.0);
        let end = end.max(start);
        self.cuts.push(CameraCut {
            id,
            camera_id,
            start,
            end,
            blend_s: blend_s.max(0.0),
        });
        self.cuts
            .sort_by(|a, b| a.start.total_cmp(&b.start).then_with(|| a.id.cmp(&b.id)));
        id
    }

    /// Adds a new [`SequencerEvent`], keeps events sorted by `time`, and returns its allocated ID.
    pub fn add_event(
        &mut self,
        time: f64,
        kind: SequencerEventKind,
        label: impl Into<String>,
    ) -> u32 {
        let id = self.next_id();
        self.events.push(SequencerEvent {
            id,
            time: time.max(0.0),
            kind,
            label: label.into(),
        });
        self.events
            .sort_by(|a, b| a.time.total_cmp(&b.time).then_with(|| a.id.cmp(&b.id)));
        id
    }

    /// Looks up a named camera by ID.
    pub fn camera(&self, id: u32) -> Option<&NamedCamera> {
        self.cameras.iter().find(|c| c.id == id)
    }

    /// Mutably looks up a named camera by ID.
    pub fn camera_mut(&mut self, id: u32) -> Option<&mut NamedCamera> {
        self.cameras.iter_mut().find(|c| c.id == id)
    }

    /// Looks up a named camera by name (exact first, then ASCII case-insensitive).
    pub fn find_camera_by_name(&self, name: &str) -> Option<&NamedCamera> {
        let trimmed = name.trim();
        self.cameras
            .iter()
            .find(|c| c.name == trimmed)
            .or_else(|| {
                self.cameras
                    .iter()
                    .find(|c| c.name.trim().eq_ignore_ascii_case(trimmed))
            })
    }

    /// Looks up a cutscene clip definition by name (exact first, then ASCII case-insensitive).
    pub fn clip(&self, name: &str) -> Option<&CutsceneClipDef> {
        self.clips.iter().find(|c| c.name == name).or_else(|| {
            self.clips
                .iter()
                .find(|c| c.name.eq_ignore_ascii_case(name))
        })
    }

    /// Returns the active `(cut_index, &CameraCut)` at continuous time `t`.
    ///
    /// Prefers half-open `[start, end)` so abutting cuts switch cleanly at boundaries, falling back
    /// to inclusive `[start, end]` at the terminal frame of a cut.
    pub fn active_cut_at(&self, t: f64) -> Option<(usize, &CameraCut)> {
        if let Some(found) = self
            .cuts
            .iter()
            .enumerate()
            .rfind(|(_, c)| c.end > c.start && t >= c.start && t < c.end)
        {
            return Some(found);
        }
        self.cuts
            .iter()
            .enumerate()
            .rfind(|(_, c)| c.end > c.start && t >= c.start && t <= c.end)
    }

    /// Evaluates the active camera pose at time `t`.
    ///
    /// Prefers the active [`CameraCut`]'s [`NamedCamera`] (smoothly blending over `cut.blend_s`
    /// from the immediately preceding cut camera or director camera when applicable) and falls
    /// back to `seq.camera` when no cut covers `t` (returning `None` if `seq.camera` has no keys).
    pub fn active_camera_pose(&self, seq: &Sequence, t: f64) -> Option<CameraPose> {
        if let Some((cut_idx, cut)) = self.active_cut_at(t)
            && let Some(cam) = self.camera(cut.camera_id)
        {
            let target_pose = cam.track.sample(t);
            let blend_s = f64::from(cut.blend_s.max(0.0));
            if blend_s > 1e-4 && t < cut.start + blend_s {
                let prev_pose = self
                    .cuts
                    .iter()
                    .enumerate()
                    .filter(|&(idx, c)| idx != cut_idx && c.start < cut.start && c.end > c.start)
                    .max_by(|(_, a), (_, b)| {
                        a.end
                            .total_cmp(&b.end)
                            .then_with(|| a.start.total_cmp(&b.start))
                    })
                    .and_then(|(_, prev_cut)| self.camera(prev_cut.camera_id))
                    .map(|prev_cam| prev_cam.track.sample(t))
                    .or_else(|| seq.camera.has_keys().then(|| seq.camera.sample(t)));

                if let Some(from_pose) = prev_pose {
                    let raw_u = ((t - cut.start) / blend_s).clamp(0.0, 1.0) as f32;
                    let smooth = raw_u * raw_u * (3.0 - 2.0 * raw_u);
                    return Some(lerp_camera_pose(from_pose, target_pose, smooth));
                }
            }
            return Some(target_pose);
        }

        seq.camera.has_keys().then(|| seq.camera.sample(t))
    }

    /// Returns all [`SequencerEvent`]s crossed as playback moves from `prev_t` to `t`.
    ///
    /// Uses half-open `(prev_t, t]` when `wrapped == false` so every event fires exactly once per
    /// forward crossing. When `wrapped == true`, returns tail events (`time > prev_t`) followed by
    /// loop-start events (`time <= t && time <= prev_t`) in chronological playback order.
    pub fn events_crossed(&self, prev_t: f64, t: f64, wrapped: bool) -> Vec<&SequencerEvent> {
        if wrapped {
            let mut tail: Vec<&SequencerEvent> =
                self.events.iter().filter(|e| e.time > prev_t).collect();
            tail.sort_by(|a, b| a.time.total_cmp(&b.time).then_with(|| a.id.cmp(&b.id)));
            let mut head: Vec<&SequencerEvent> = self
                .events
                .iter()
                .filter(|e| e.time <= t && e.time <= prev_t)
                .collect();
            head.sort_by(|a, b| a.time.total_cmp(&b.time).then_with(|| a.id.cmp(&b.id)));
            tail.extend(head);
            tail
        } else {
            if t <= prev_t {
                return Vec::new();
            }
            let mut hit: Vec<&SequencerEvent> = self
                .events
                .iter()
                .filter(|e| e.time > prev_t && e.time <= t)
                .collect();
            hit.sort_by(|a, b| a.time.total_cmp(&b.time).then_with(|| a.id.cmp(&b.id)));
            hit
        }
    }

    /// Samples all four environment curves at time `t`, returning `None` for any empty channel.
    pub fn sample_env(&self, t: f64) -> EnvSample {
        fn sample_opt(ch: &Channel, t: f64) -> Option<f32> {
            if ch.keys.is_empty() {
                None
            } else {
                Some(ch.sample(t, 0.0))
            }
        }
        EnvSample {
            time_of_day: sample_opt(&self.env.time_of_day, t),
            postfx_blend: sample_opt(&self.env.postfx_blend, t),
            fade: sample_opt(&self.env.fade, t),
            letterbox: sample_opt(&self.env.letterbox, t),
        }
    }

    /// Migration helper: imports legacy editor timeline markers `(frame, name)` as
    /// [`SequencerEventKind::FireLogicEvent`] markers (skipping duplicates at the same timestamp).
    pub fn import_legacy_markers(&mut self, markers: &[(u32, String)], fps: f64) {
        let fps = fps.max(1.0);
        for (frame, name) in markers {
            let time = f64::from(*frame) / fps;
            let exists = self.events.iter().any(|e| {
                (e.time - time).abs() < 1e-3
                    && matches!(&e.kind, SequencerEventKind::FireLogicEvent { name: n } if n == name)
            });
            if !exists {
                self.add_event(
                    time,
                    SequencerEventKind::FireLogicEvent { name: name.clone() },
                    name.clone(),
                );
            }
        }
    }

    /// Migration helper: imports legacy `(camera_name, start, end)` cut intervals, creating
    /// [`NamedCamera`] entries for any camera names not already present.
    pub fn import_camera_cut_track(&mut self, cuts: &[(String, f64, f64)]) {
        for (camera_name, start, end) in cuts {
            let cam_id = if let Some(existing) = self.find_camera_by_name(camera_name) {
                existing.id
            } else {
                self.add_camera(camera_name.clone(), CameraTrack::default(), default_lens_mm())
            };
            let exists = self.cuts.iter().any(|c| {
                c.camera_id == cam_id
                    && (c.start - *start).abs() < 1e-4
                    && (c.end - *end).abs() < 1e-4
            });
            if !exists {
                self.add_cut(cam_id, *start, *end, 0.0);
            }
        }
    }
}
