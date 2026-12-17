//! Reusable animation clips, notifies, temporal combat/action windows, and clip libraries.
//!
//! Decouples animation authoring from any single scene timeline so clips can be edited in
//! Clip Studio, imported from Blockbench (`.bbmodel`) or `.mcanim.json`, layered non-destructively
//! on [`crate::RigTrack`] NLA strips, and driven at runtime by [`crate::ActorAnimController`].

use crate::{BoneId, Interpolation, Vec3Track};
use glam::Vec3;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use studio_rigging::{CustomModel, ImportedBbAnimation, load_bbmodel_animations};

fn default_one() -> f32 {
    1.0
}

fn default_clip_duration() -> f32 {
    1.0
}

fn default_clip_fps() -> f32 {
    60.0
}

fn default_hitbox_half_extents() -> [f32; 3] {
    [0.35, 0.35, 0.45]
}

/// Target skeleton / entity class an [`AnimationClip`] is authored for.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ClipTargetKind {
    #[default]
    Humanoid7,
    McMob {
        kind: String,
    },
    BbModel {
        model_name: String,
    },
    GenericProp,
}

impl ClipTargetKind {
    pub fn label(&self) -> String {
        match self {
            Self::Humanoid7 => "Humanoid (7-Bone)".to_string(),
            Self::McMob { kind } => format!("MC Mob ({kind})"),
            Self::BbModel { model_name } => format!("Blockbench ({model_name})"),
            Self::GenericProp => "Generic Prop".to_string(),
        }
    }
}

/// Bone filtering mask used by NLA strips and layered animation playback.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BoneMask {
    #[default]
    FullBody,
    UpperBody,
    LowerBody,
    ArmsOnly,
}

impl BoneMask {
    pub const ALL: [Self; 4] = [
        Self::FullBody,
        Self::UpperBody,
        Self::LowerBody,
        Self::ArmsOnly,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::FullBody => "Full Body",
            Self::UpperBody => "Upper Body",
            Self::LowerBody => "Lower Body",
            Self::ArmsOnly => "Arms Only",
        }
    }

    pub const fn allows_bone(self, bone: BoneId) -> bool {
        match self {
            Self::FullBody => true,
            Self::UpperBody => matches!(
                bone,
                BoneId::Body | BoneId::Head | BoneId::RightArm | BoneId::LeftArm
            ),
            Self::LowerBody => matches!(bone, BoneId::Root | BoneId::RightLeg | BoneId::LeftLeg),
            Self::ArmsOnly => matches!(bone, BoneId::RightArm | BoneId::LeftArm),
        }
    }
}

/// Keyframed translation (blocks), Euler rotation (degrees), and scale channels for one bone.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BoneTransformTrack {
    #[serde(default)]
    pub position: Vec3Track,
    #[serde(default)]
    pub rotation_deg: Vec3Track,
    #[serde(default)]
    pub scale: Vec3Track,
}

impl BoneTransformTrack {
    pub fn sample_pos(&self, time_s: f32) -> Vec3 {
        self.position.sample(f64::from(time_s), Vec3::ZERO)
    }

    pub fn sample_rot(&self, time_s: f32) -> Vec3 {
        self.rotation_deg.sample(f64::from(time_s), Vec3::ZERO)
    }

    pub fn sample_scale(&self, time_s: f32) -> Vec3 {
        self.scale.sample(f64::from(time_s), Vec3::ONE)
    }

    pub fn is_empty(&self) -> bool {
        self.position.is_empty() && self.rotation_deg.is_empty() && self.scale.is_empty()
    }

    pub fn key_times(&self) -> Vec<f64> {
        let mut times = self.position.key_times();
        times.extend(self.rotation_deg.key_times());
        times.extend(self.scale.key_times());
        times.sort_by(|a, b| a.total_cmp(b));
        times.dedup_by(|a, b| (*a - *b).abs() < 1e-4);
        times
    }
}

/// Point-in-time event payload attached to an [`AnimationClip`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum AnimNotifyKind {
    PlaySfx {
        sound_id: String,
        #[serde(default = "default_one")]
        volume: f32,
        #[serde(default = "default_one")]
        pitch: f32,
    },
    SpawnVfx {
        kind: String,
        bone: String,
    },
    EmitLogicEvent {
        event_name: String,
    },
    CameraShake {
        intensity: f32,
        duration_s: f32,
    },
    Footstep,
}

impl AnimNotifyKind {
    pub const fn label(&self) -> &'static str {
        match self {
            Self::PlaySfx { .. } => "Play SFX",
            Self::SpawnVfx { .. } => "Spawn VFX",
            Self::EmitLogicEvent { .. } => "Emit Logic Event",
            Self::CameraShake { .. } => "Camera Shake",
            Self::Footstep => "Footstep",
        }
    }
}

/// A point-in-time notify fired when clip playback crosses `time_s`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AnimNotify {
    pub id: u64,
    pub time_s: f32,
    pub label: String,
    pub kind: AnimNotifyKind,
}

/// Temporal combat/action window payload active over `[start_s, end_s]`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum AnimWindowKind {
    Hitbox {
        bone: String,
        #[serde(default)]
        offset: [f32; 3],
        #[serde(default = "default_hitbox_half_extents")]
        half_extents: [f32; 3],
        damage: f32,
        #[serde(default)]
        knockback: [f32; 3],
        #[serde(default)]
        hitstop_s: f32,
    },
    HurtboxState {
        #[serde(default)]
        invulnerable: bool,
        #[serde(default)]
        guard: bool,
        #[serde(default)]
        parry: bool,
    },
    CancelWindow {
        #[serde(default)]
        group: String,
    },
    InputBufferWindow,
    RootImpulse {
        velocity: [f32; 3],
    },
}

impl AnimWindowKind {
    pub const fn label(&self) -> &'static str {
        match self {
            Self::Hitbox { .. } => "Hitbox",
            Self::HurtboxState { .. } => "Hurtbox State",
            Self::CancelWindow { .. } => "Cancel Window",
            Self::InputBufferWindow => "Input Buffer",
            Self::RootImpulse { .. } => "Root Impulse",
        }
    }
}

/// A temporal window `[start_s, end_s]` authored on an [`AnimationClip`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AnimWindow {
    pub id: u64,
    pub name: String,
    pub start_s: f32,
    pub end_s: f32,
    pub kind: AnimWindowKind,
}

impl AnimWindow {
    pub fn contains(&self, time_s: f32) -> bool {
        let lo = self.start_s.min(self.end_s);
        let hi = self.start_s.max(self.end_s);
        time_s >= lo && time_s <= hi
    }
}

/// Reusable, target-typed animation clip asset (`.mcanim.json`) with bone curves,
/// point-in-time notifies, and temporal combat/action windows.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AnimationClip {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub target: ClipTargetKind,
    #[serde(default = "default_clip_duration")]
    pub duration_s: f32,
    #[serde(default)]
    pub looping: bool,
    #[serde(default = "default_clip_fps")]
    pub fps: f32,
    #[serde(default)]
    pub tracks: BTreeMap<String, BoneTransformTrack>,
    #[serde(default)]
    pub notifies: Vec<AnimNotify>,
    #[serde(default)]
    pub windows: Vec<AnimWindow>,
}

impl AnimationClip {
    /// Creates a blank animation clip with a clean slug ID derived from `name`.
    pub fn empty(
        name: impl Into<String>,
        target: ClipTargetKind,
        duration_s: f32,
        looping: bool,
    ) -> Self {
        let name = name.into();
        let id = slugify_id(&name, "clip");
        Self {
            id,
            name,
            target,
            duration_s: duration_s.max(0.01),
            looping,
            fps: default_clip_fps(),
            tracks: BTreeMap::new(),
            notifies: Vec::new(),
            windows: Vec::new(),
        }
    }

    /// Converts an [`ImportedBbAnimation`] parsed from a Blockbench `.bbmodel` file
    /// directly into a reusable [`AnimationClip`].
    pub fn from_imported_bb_animation(anim: &ImportedBbAnimation, model_name: &str) -> Self {
        let mut tracks = BTreeMap::new();
        for (bone_name, bb_track) in &anim.bone_tracks {
            let mut tr = BoneTransformTrack::default();
            for kf in &bb_track.position {
                tr.position.set_key(
                    f64::from(kf.time_s),
                    Vec3::from_array(kf.value),
                    map_bb_interpolation(&kf.interpolation),
                );
            }
            for kf in &bb_track.rotation_deg {
                tr.rotation_deg.set_key(
                    f64::from(kf.time_s),
                    Vec3::from_array(kf.value),
                    map_bb_interpolation(&kf.interpolation),
                );
            }
            for kf in &bb_track.scale {
                tr.scale.set_key(
                    f64::from(kf.time_s),
                    Vec3::from_array(kf.value),
                    map_bb_interpolation(&kf.interpolation),
                );
            }
            tracks.insert(bone_name.clone(), tr);
        }

        let trimmed_model = model_name.trim();
        let id_source = if trimmed_model.is_empty() {
            anim.name.clone()
        } else {
            format!("{trimmed_model}_{}", anim.name)
        };
        Self {
            id: slugify_id(&id_source, "bb_clip"),
            name: anim.name.clone(),
            target: ClipTargetKind::BbModel {
                model_name: trimmed_model.to_string(),
            },
            duration_s: anim.length_s.max(0.01),
            looping: anim.looping,
            fps: default_clip_fps(),
            tracks,
            notifies: Vec::new(),
            windows: Vec::new(),
        }
    }

    /// Serializes this clip to formatted `.mcanim.json`.
    pub fn to_json_pretty(&self) -> Result<String, String> {
        serde_json::to_string_pretty(self)
            .map_err(|e| format!("Failed to serialize AnimationClip '{}': {e}", self.id))
    }

    /// Deserializes a clip from `.mcanim.json` text.
    pub fn from_json(json: &str) -> Result<Self, String> {
        let cleaned = json.trim_start_matches('\u{feff}');
        serde_json::from_str(cleaned).map_err(|e| format!("Invalid AnimationClip JSON: {e}"))
    }

    /// Imports one or more [`AnimationClip`]s from a `.mcanim.json` (single clip or JSON array)
    /// or a Blockbench `.bbmodel` file.
    pub fn import_from_path(path: &Path) -> Result<Vec<Self>, String> {
        let is_bbmodel = path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("bbmodel"));
        if is_bbmodel {
            let anims = load_bbmodel_animations(path)?;
            if anims.is_empty() {
                return Err(format!(
                    "No animations found in Blockbench file {}",
                    path.display()
                ));
            }
            let model_name = CustomModel::load_bbmodel(path)
                .map(|m| m.name)
                .ok()
                .filter(|n| !n.trim().is_empty())
                .unwrap_or_else(|| {
                    path.file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or("bbmodel")
                        .to_string()
                });
            return Ok(anims
                .iter()
                .map(|anim| Self::from_imported_bb_animation(anim, &model_name))
                .collect());
        }

        let text = std::fs::read_to_string(path)
            .map_err(|e| format!("Failed to read {}: {e}", path.display()))?;
        let cleaned = text.trim_start_matches('\u{feff}');
        if let Ok(single) = Self::from_json(cleaned) {
            return Ok(vec![single]);
        }
        serde_json::from_str::<Vec<Self>>(cleaned)
            .map_err(|e| format!("Failed to parse animation clip(s) from {}: {e}", path.display()))
    }

    /// Exports this clip as formatted `.mcanim.json` at `path`, creating parent directories.
    pub fn export_to_path(&self, path: &Path) -> Result<(), String> {
        let json = self.to_json_pretty()?;
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create directory {}: {e}", parent.display()))?;
        }
        std::fs::write(path, json)
            .map_err(|e| format!("Failed to write {}: {e}", path.display()))
    }

    /// Canonical bone track name used by standard 7-bone humanoid rigs.
    pub const fn bone_canonical_name(bone: BoneId) -> &'static str {
        match bone {
            BoneId::Root => "Root",
            BoneId::Body => "Body",
            BoneId::Head => "Head",
            BoneId::RightArm => "RightArm",
            BoneId::LeftArm => "LeftArm",
            BoneId::RightLeg => "RightLeg",
            BoneId::LeftLeg => "LeftLeg",
        }
    }

    /// Resolves a canonical or friendly humanoid bone name (e.g. `"RightArm"`, `"Torso"`, `"right_arm"`)
    /// into a [`BoneId`].
    pub fn bone_from_name(name: &str) -> Option<BoneId> {
        let compact: String = name
            .trim()
            .chars()
            .filter(|c| *c != '_' && *c != ' ' && *c != '-')
            .map(|c| c.to_ascii_lowercase())
            .collect();
        match compact.as_str() {
            "root" => Some(BoneId::Root),
            "body" | "torso" | "chest" => Some(BoneId::Body),
            "head" => Some(BoneId::Head),
            "rightarm" | "rarm" | "armright" => Some(BoneId::RightArm),
            "leftarm" | "larm" | "armleft" => Some(BoneId::LeftArm),
            "rightleg" | "rleg" | "legright" => Some(BoneId::RightLeg),
            "leftleg" | "lleg" | "legleft" => Some(BoneId::LeftLeg),
            _ => None,
        }
    }

    /// Wraps `time_s` into `[0.0, duration_s)` when [`Self::looping`] is true, or clamps
    /// into `[0.0, duration_s]` for one-shot clips.
    pub fn wrap_time(&self, time_s: f32) -> f32 {
        if !self.duration_s.is_finite() || self.duration_s <= 1e-6 {
            return 0.0;
        }
        if !time_s.is_finite() {
            return 0.0;
        }
        if self.looping {
            time_s.rem_euclid(self.duration_s)
        } else {
            time_s.clamp(0.0, self.duration_s)
        }
    }

    /// Samples `(position, rotation_deg, scale)` for `bone_name` at `time_s`.
    /// Defaults to `(Vec3::ZERO, Vec3::ZERO, Vec3::ONE)` when the bone has no track.
    pub fn sample_bone(&self, bone_name: &str, time_s: f32) -> (Vec3, Vec3, Vec3) {
        let t = self.wrap_time(time_s);
        let track = self.tracks.get(bone_name).or_else(|| {
            self.tracks
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(bone_name))
                .map(|(_, v)| v)
        });
        match track {
            Some(tr) => (tr.sample_pos(t), tr.sample_rot(t), tr.sample_scale(t)),
            None => (Vec3::ZERO, Vec3::ZERO, Vec3::ONE),
        }
    }

    /// Samples Euler rotation in degrees for a standard 7-bone humanoid [`BoneId`].
    pub fn sample_humanoid_bone_rot(&self, bone: BoneId, time_s: f32) -> Vec3 {
        self.sample_bone(Self::bone_canonical_name(bone), time_s).1
    }

    /// Samples root translation offset (in blocks) for the `"Root"` bone track.
    pub fn sample_root_offset(&self, time_s: f32) -> Vec3 {
        self.sample_bone(Self::bone_canonical_name(BoneId::Root), time_s)
            .0
    }

    /// Returns every [`AnimWindow`] active at `time_s`.
    pub fn active_windows_at(&self, time_s: f32) -> Vec<&AnimWindow> {
        let t = self.wrap_time(time_s);
        self.windows.iter().filter(|w| w.contains(t)).collect()
    }

    /// Returns every active [`AnimWindowKind::Hitbox`] window at `time_s`.
    pub fn active_hitboxes_at(&self, time_s: f32) -> Vec<&AnimWindow> {
        let t = self.wrap_time(time_s);
        self.windows
            .iter()
            .filter(|w| w.contains(t) && matches!(w.kind, AnimWindowKind::Hitbox { .. }))
            .collect()
    }

    /// Returns whether `time_s` falls inside a [`AnimWindowKind::CancelWindow`].
    /// When `group` is `Some(req)`, matches cancel windows whose `group` is empty or equals `req`
    /// (ASCII case-insensitive).
    pub fn is_in_cancel_window(&self, time_s: f32, group: Option<&str>) -> bool {
        let t = self.wrap_time(time_s);
        self.windows.iter().any(|w| {
            if !w.contains(t) {
                return false;
            }
            match &w.kind {
                AnimWindowKind::CancelWindow { group: win_group } => match group {
                    None => true,
                    Some(req) => win_group.is_empty() || win_group.eq_ignore_ascii_case(req),
                },
                _ => false,
            }
        })
    }

    /// Returns whether `time_s` falls inside an [`AnimWindowKind::InputBufferWindow`].
    pub fn is_in_input_buffer(&self, time_s: f32) -> bool {
        let t = self.wrap_time(time_s);
        self.windows
            .iter()
            .any(|w| w.contains(t) && matches!(w.kind, AnimWindowKind::InputBufferWindow))
    }

    /// Returns whether this clip authors any [`AnimWindowKind::InputBufferWindow`] at all.
    pub fn has_input_buffer_windows(&self) -> bool {
        self.windows
            .iter()
            .any(|w| matches!(w.kind, AnimWindowKind::InputBufferWindow))
    }

    /// Aggregates `(invulnerable, guard, parry)` hurtbox flags active at `time_s`.
    pub fn hurtbox_flags_at(&self, time_s: f32) -> (bool, bool, bool) {
        let t = self.wrap_time(time_s);
        let mut invuln = false;
        let mut guard = false;
        let mut parry = false;
        for w in &self.windows {
            if w.contains(t)
                && let AnimWindowKind::HurtboxState {
                    invulnerable,
                    guard: g,
                    parry: p,
                } = w.kind
            {
                invuln |= invulnerable;
                guard |= g;
                parry |= p;
            }
        }
        (invuln, guard, parry)
    }

    /// Returns the combined active [`AnimWindowKind::RootImpulse`] velocity at `time_s`, if any.
    pub fn root_impulse_at(&self, time_s: f32) -> Option<Vec3> {
        let t = self.wrap_time(time_s);
        let mut sum = Vec3::ZERO;
        let mut found = false;
        for w in &self.windows {
            if w.contains(t)
                && let AnimWindowKind::RootImpulse { velocity } = w.kind
            {
                sum += Vec3::from_array(velocity);
                found = true;
            }
        }
        found.then_some(sum)
    }

    /// Returns all [`AnimNotify`] entries crossed as playback advances from `prev_t` to `curr_t`.
    ///
    /// Supports both wrapped looping intervals (`curr_t < prev_t` on a looping clip) and
    /// unwrapped intervals (`curr_t > duration_s` on a looping clip), returning crossed notifies
    /// in chronological playback order without double-firing boundaries.
    pub fn notifies_crossed(&self, prev_t: f32, curr_t: f32) -> Vec<&AnimNotify> {
        if self.notifies.is_empty() || !prev_t.is_finite() || !curr_t.is_finite() {
            return Vec::new();
        }
        let sort_notifies = |list: &mut Vec<&AnimNotify>| {
            list.sort_by(|a, b| a.time_s.total_cmp(&b.time_s).then_with(|| a.id.cmp(&b.id)));
        };

        if self.looping && self.duration_s > 1e-6 {
            if curr_t < prev_t {
                // Caller already wrapped `curr_t` across loop end -> start.
                let mut tail: Vec<&AnimNotify> = self
                    .notifies
                    .iter()
                    .filter(|n| n.time_s > prev_t && n.time_s <= self.duration_s)
                    .collect();
                sort_notifies(&mut tail);
                let mut head: Vec<&AnimNotify> = self
                    .notifies
                    .iter()
                    .filter(|n| n.time_s >= 0.0 && n.time_s <= curr_t && n.time_s <= prev_t)
                    .collect();
                sort_notifies(&mut head);
                tail.extend(head);
                return tail;
            }
            if curr_t > self.duration_s && prev_t <= self.duration_s {
                // Unwrapped forward step crossing duration boundary.
                let wrapped_curr = curr_t.rem_euclid(self.duration_s);
                let full_loop = (curr_t - prev_t) >= self.duration_s;
                let mut tail: Vec<&AnimNotify> = self
                    .notifies
                    .iter()
                    .filter(|n| n.time_s > prev_t && n.time_s <= self.duration_s)
                    .collect();
                sort_notifies(&mut tail);
                let head_limit = if full_loop { prev_t } else { wrapped_curr.min(prev_t) };
                let mut head: Vec<&AnimNotify> = self
                    .notifies
                    .iter()
                    .filter(|n| n.time_s >= 0.0 && n.time_s <= head_limit)
                    .collect();
                sort_notifies(&mut head);
                tail.extend(head);
                return tail;
            }
        }

        if curr_t <= prev_t {
            return Vec::new();
        }
        let mut hit: Vec<&AnimNotify> = self
            .notifies
            .iter()
            .filter(|n| n.time_s > prev_t && n.time_s <= curr_t)
            .collect();
        sort_notifies(&mut hit);
        hit
    }

    /// Inserts or updates a rotation keyframe (degrees) on `bone_name` at `time_s`.
    pub fn set_bone_rot_key(
        &mut self,
        bone_name: &str,
        time_s: f32,
        rot_deg: Vec3,
        interp: Interpolation,
    ) {
        self.tracks
            .entry(bone_name.to_string())
            .or_default()
            .rotation_deg
            .set_key(f64::from(time_s.max(0.0)), rot_deg, interp);
    }

    /// Inserts or updates a position keyframe (blocks) on `bone_name` at `time_s`.
    pub fn set_bone_pos_key(
        &mut self,
        bone_name: &str,
        time_s: f32,
        pos: Vec3,
        interp: Interpolation,
    ) {
        self.tracks
            .entry(bone_name.to_string())
            .or_default()
            .position
            .set_key(f64::from(time_s.max(0.0)), pos, interp);
    }

    /// Inserts or updates a scale keyframe on `bone_name` at `time_s`.
    pub fn set_bone_scale_key(
        &mut self,
        bone_name: &str,
        time_s: f32,
        scale: Vec3,
        interp: Interpolation,
    ) {
        self.tracks
            .entry(bone_name.to_string())
            .or_default()
            .scale
            .set_key(f64::from(time_s.max(0.0)), scale, interp);
    }

    pub fn next_notify_id(&self) -> u64 {
        self.notifies.iter().map(|n| n.id).max().unwrap_or(0) + 1
    }

    pub fn next_window_id(&self) -> u64 {
        self.windows.iter().map(|w| w.id).max().unwrap_or(0) + 1
    }

    pub fn add_notify(&mut self, time_s: f32, label: impl Into<String>, kind: AnimNotifyKind) -> u64 {
        let id = self.next_notify_id();
        self.notifies.push(AnimNotify {
            id,
            time_s: time_s.clamp(0.0, self.duration_s),
            label: label.into(),
            kind,
        });
        self.notifies
            .sort_by(|a, b| a.time_s.total_cmp(&b.time_s).then_with(|| a.id.cmp(&b.id)));
        id
    }

    pub fn add_window(
        &mut self,
        name: impl Into<String>,
        start_s: f32,
        end_s: f32,
        kind: AnimWindowKind,
    ) -> u64 {
        let id = self.next_window_id();
        let lo = start_s.min(end_s).clamp(0.0, self.duration_s);
        let hi = start_s.max(end_s).clamp(lo, self.duration_s);
        self.windows.push(AnimWindow {
            id,
            name: name.into(),
            start_s: lo,
            end_s: hi,
            kind,
        });
        self.windows
            .sort_by(|a, b| a.start_s.total_cmp(&b.start_s).then_with(|| a.id.cmp(&b.id)));
        id
    }
}

/// Ownership / persistence scope of a clip stored in [`AnimationClipLibrary`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ClipScope {
    BuiltIn,
    Global,
    Project,
}

impl ClipScope {
    pub const fn label(self) -> &'static str {
        match self {
            Self::BuiltIn => "Built-In",
            Self::Global => "Global",
            Self::Project => "Project",
        }
    }
}

/// Collection of reusable [`AnimationClip`] assets spanning built-in, global, and project scopes.
#[derive(Clone, Debug, Default)]
pub struct AnimationClipLibrary {
    pub clips: Vec<AnimationClip>,
    pub scopes: Vec<ClipScope>,
}

impl AnimationClipLibrary {
    /// Builds a library pre-populated with 10 rich built-in Minecraft locomotion and combat clips.
    pub fn with_starters() -> Self {
        let mut lib = Self::default();
        for clip in starter_clips() {
            lib.add_or_replace_with_scope(clip, ClipScope::BuiltIn);
        }
        lib
    }

    /// Loads all `.mcanim.json`, `.json`, and `.bbmodel` animation files from `dir` under `scope`.
    /// Returns `Ok(0)` gracefully if `dir` does not exist.
    pub fn load_dir(&mut self, dir: &Path, scope: ClipScope) -> Result<usize, String> {
        if !dir.exists() {
            return Ok(0);
        }
        let entries = std::fs::read_dir(dir)
            .map_err(|e| format!("Failed to read clip directory {}: {e}", dir.display()))?;
        let mut paths: Vec<PathBuf> = entries
            .filter_map(|e| e.ok().map(|entry| entry.path()))
            .filter(|p| p.is_file() && is_supported_clip_file(p))
            .collect();
        paths.sort();

        let mut loaded = 0usize;
        for path in paths {
            if let Ok(imported) = AnimationClip::import_from_path(&path) {
                for clip in imported {
                    self.add_or_replace_with_scope(clip, scope);
                    loaded += 1;
                }
            }
        }
        Ok(loaded)
    }

    /// Persists `clip` to `<dir>/<sanitized_id>.mcanim.json`.
    pub fn save_clip_to_dir(clip: &AnimationClip, dir: &Path) -> Result<PathBuf, String> {
        let filename = format!("{}.mcanim.json", slugify_id(&clip.id, "clip"));
        let path = dir.join(filename);
        clip.export_to_path(&path)?;
        Ok(path)
    }

    /// Deletes `<dir>/<sanitized_id>.mcanim.json` if it exists, returning `Ok(true)` if removed.
    pub fn delete_clip_file(id: &str, dir: &Path) -> Result<bool, String> {
        let filename = format!("{}.mcanim.json", slugify_id(id, "clip"));
        let path = dir.join(filename);
        if !path.exists() {
            return Ok(false);
        }
        std::fs::remove_file(&path)
            .map_err(|e| format!("Failed to delete clip file {}: {e}", path.display()))?;
        Ok(true)
    }

    /// Inserts `clip` or replaces an existing clip with the same `id` (ASCII case-insensitive),
    /// updating its [`ClipScope`] and returning its index.
    pub fn add_or_replace_with_scope(&mut self, clip: AnimationClip, scope: ClipScope) -> usize {
        if let Some(idx) = self
            .clips
            .iter()
            .position(|c| c.id.eq_ignore_ascii_case(&clip.id))
        {
            self.clips[idx] = clip;
            if idx < self.scopes.len() {
                self.scopes[idx] = scope;
            } else {
                self.scopes.resize(self.clips.len(), scope);
            }
            idx
        } else {
            self.clips.push(clip);
            self.scopes.push(scope);
            self.clips.len() - 1
        }
    }

    /// Looks up a clip by ID or display name (exact match first, then ASCII case-insensitive).
    pub fn find(&self, id_or_name: &str) -> Option<&AnimationClip> {
        let q = id_or_name.trim();
        if q.is_empty() {
            return None;
        }
        self.clips
            .iter()
            .find(|c| c.id == q)
            .or_else(|| self.clips.iter().find(|c| c.name == q))
            .or_else(|| self.clips.iter().find(|c| c.id.eq_ignore_ascii_case(q)))
            .or_else(|| self.clips.iter().find(|c| c.name.eq_ignore_ascii_case(q)))
    }

    /// Mutably looks up a clip by ID or display name.
    pub fn find_mut(&mut self, id_or_name: &str) -> Option<&mut AnimationClip> {
        let q = id_or_name.trim();
        if q.is_empty() {
            return None;
        }
        let idx = self
            .clips
            .iter()
            .position(|c| c.id == q)
            .or_else(|| self.clips.iter().position(|c| c.name == q))
            .or_else(|| self.clips.iter().position(|c| c.id.eq_ignore_ascii_case(q)))
            .or_else(|| {
                self.clips
                    .iter()
                    .position(|c| c.name.eq_ignore_ascii_case(q))
            })?;
        self.clips.get_mut(idx)
    }

    /// Returns the [`ClipScope`] of the clip at `idx` (defaulting to [`ClipScope::Project`]).
    pub fn scope_of(&self, idx: usize) -> ClipScope {
        self.scopes.get(idx).copied().unwrap_or(ClipScope::Project)
    }

    /// Removes a clip by ID, keeping `clips` and `scopes` synchronized.
    pub fn remove_by_id(&mut self, id: &str) -> bool {
        if let Some(idx) = self.clips.iter().position(|c| c.id.eq_ignore_ascii_case(id)) {
            self.clips.remove(idx);
            if idx < self.scopes.len() {
                self.scopes.remove(idx);
            }
            true
        } else {
            false
        }
    }
}

fn is_supported_clip_file(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".mcanim.json") || lower.ends_with(".bbmodel")
}

fn map_bb_interpolation(interp: &str) -> Interpolation {
    match interp.trim().to_ascii_lowercase().as_str() {
        "step" | "constant" => Interpolation::Constant,
        "catmullrom" | "smooth" => Interpolation::CatmullRom,
        "bezier" => Interpolation::Bezier,
        _ => Interpolation::Linear,
    }
}

pub(crate) fn slugify_id(raw: &str, fallback: &str) -> String {
    let mut slug = String::with_capacity(raw.len());
    let mut prev_sep = true;
    for ch in raw.trim().chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
            prev_sep = false;
        } else if !prev_sep {
            slug.push('_');
            prev_sep = true;
        }
    }
    let trimmed = slug.trim_matches('_');
    if trimmed.is_empty() {
        fallback.to_string()
    } else {
        trimmed.to_string()
    }
}

// ================================================================================================
// 10 Built-In Starter Clips
// ================================================================================================

fn starter_clips() -> Vec<AnimationClip> {
    vec![
        build_idle_breathing(),
        build_walk_cycle(),
        build_sprint_run(),
        build_jump_and_land(),
        build_light_jab(),
        build_cross_slash(),
        build_heavy_launcher(),
        build_uppercut_special(),
        build_dodge_roll(),
        build_guard_block(),
    ]
}

fn build_idle_breathing() -> AnimationClip {
    let mut clip = AnimationClip {
        id: "idle_breathing".to_string(),
        name: "Idle Breathing".to_string(),
        target: ClipTargetKind::Humanoid7,
        duration_s: 2.0,
        looping: true,
        fps: 60.0,
        tracks: BTreeMap::new(),
        notifies: Vec::new(),
        windows: Vec::new(),
    };
    let s = Interpolation::SmoothStep;

    clip.set_bone_pos_key("Root", 0.0, Vec3::ZERO, s);
    clip.set_bone_pos_key("Root", 1.0, Vec3::new(0.0, 0.025, 0.0), s);
    clip.set_bone_pos_key("Root", 2.0, Vec3::ZERO, s);

    clip.set_bone_rot_key("Body", 0.0, Vec3::new(1.5, 0.0, 0.0), s);
    clip.set_bone_rot_key("Body", 1.0, Vec3::new(-2.0, 1.5, 0.0), s);
    clip.set_bone_rot_key("Body", 2.0, Vec3::new(1.5, 0.0, 0.0), s);

    clip.set_bone_rot_key("Head", 0.0, Vec3::new(-1.0, -3.0, 0.0), s);
    clip.set_bone_rot_key("Head", 1.0, Vec3::new(1.5, 4.0, 1.0), s);
    clip.set_bone_rot_key("Head", 2.0, Vec3::new(-1.0, -3.0, 0.0), s);

    clip.set_bone_rot_key("RightArm", 0.0, Vec3::new(-4.0, 0.0, 3.0), s);
    clip.set_bone_rot_key("RightArm", 1.0, Vec3::new(3.0, 0.0, 6.0), s);
    clip.set_bone_rot_key("RightArm", 2.0, Vec3::new(-4.0, 0.0, 3.0), s);

    clip.set_bone_rot_key("LeftArm", 0.0, Vec3::new(3.0, 0.0, -3.0), s);
    clip.set_bone_rot_key("LeftArm", 1.0, Vec3::new(-4.0, 0.0, -6.0), s);
    clip.set_bone_rot_key("LeftArm", 2.0, Vec3::new(3.0, 0.0, -3.0), s);

    clip.set_bone_rot_key("RightLeg", 0.0, Vec3::new(2.0, 0.0, -1.5), s);
    clip.set_bone_rot_key("RightLeg", 2.0, Vec3::new(2.0, 0.0, -1.5), s);
    clip.set_bone_rot_key("LeftLeg", 0.0, Vec3::new(-2.0, 0.0, 1.5), s);
    clip.set_bone_rot_key("LeftLeg", 2.0, Vec3::new(-2.0, 0.0, 1.5), s);

    clip
}

fn build_walk_cycle() -> AnimationClip {
    let mut clip = AnimationClip {
        id: "walk_cycle".to_string(),
        name: "Walk Cycle".to_string(),
        target: ClipTargetKind::Humanoid7,
        duration_s: 0.9,
        looping: true,
        fps: 60.0,
        tracks: BTreeMap::new(),
        notifies: Vec::new(),
        windows: Vec::new(),
    };
    let s = Interpolation::SmoothStep;

    // Gentle double-bounce vertical bob per stride
    clip.set_bone_pos_key("Root", 0.0, Vec3::new(0.0, 0.0, 0.0), s);
    clip.set_bone_pos_key("Root", 0.225, Vec3::new(0.0, 0.055, 0.0), s);
    clip.set_bone_pos_key("Root", 0.45, Vec3::new(0.0, 0.0, 0.0), s);
    clip.set_bone_pos_key("Root", 0.675, Vec3::new(0.0, 0.055, 0.0), s);
    clip.set_bone_pos_key("Root", 0.9, Vec3::new(0.0, 0.0, 0.0), s);

    clip.set_bone_rot_key("Body", 0.0, Vec3::new(6.0, 5.0, 0.0), s);
    clip.set_bone_rot_key("Body", 0.45, Vec3::new(6.0, -5.0, 0.0), s);
    clip.set_bone_rot_key("Body", 0.9, Vec3::new(6.0, 5.0, 0.0), s);

    clip.set_bone_rot_key("Head", 0.0, Vec3::new(-3.0, -3.0, 0.0), s);
    clip.set_bone_rot_key("Head", 0.45, Vec3::new(-3.0, 3.0, 0.0), s);
    clip.set_bone_rot_key("Head", 0.9, Vec3::new(-3.0, -3.0, 0.0), s);

    // Legs alternate +-38 deg
    clip.set_bone_rot_key("RightLeg", 0.0, Vec3::new(-38.0, 0.0, 0.0), s);
    clip.set_bone_rot_key("RightLeg", 0.45, Vec3::new(38.0, 0.0, 0.0), s);
    clip.set_bone_rot_key("RightLeg", 0.9, Vec3::new(-38.0, 0.0, 0.0), s);

    clip.set_bone_rot_key("LeftLeg", 0.0, Vec3::new(38.0, 0.0, 0.0), s);
    clip.set_bone_rot_key("LeftLeg", 0.45, Vec3::new(-38.0, 0.0, 0.0), s);
    clip.set_bone_rot_key("LeftLeg", 0.9, Vec3::new(38.0, 0.0, 0.0), s);

    // Arms counter-swing opposite the legs
    clip.set_bone_rot_key("RightArm", 0.0, Vec3::new(30.0, 0.0, 4.0), s);
    clip.set_bone_rot_key("RightArm", 0.45, Vec3::new(-30.0, 0.0, 4.0), s);
    clip.set_bone_rot_key("RightArm", 0.9, Vec3::new(30.0, 0.0, 4.0), s);

    clip.set_bone_rot_key("LeftArm", 0.0, Vec3::new(-30.0, 0.0, -4.0), s);
    clip.set_bone_rot_key("LeftArm", 0.45, Vec3::new(30.0, 0.0, -4.0), s);
    clip.set_bone_rot_key("LeftArm", 0.9, Vec3::new(-30.0, 0.0, -4.0), s);

    clip.add_notify(0.225, "Right Footstep", AnimNotifyKind::Footstep);
    clip.add_notify(0.675, "Left Footstep", AnimNotifyKind::Footstep);
    clip
}

fn build_sprint_run() -> AnimationClip {
    let mut clip = AnimationClip {
        id: "sprint_run".to_string(),
        name: "Sprint Run".to_string(),
        target: ClipTargetKind::Humanoid7,
        duration_s: 0.56,
        looping: true,
        fps: 60.0,
        tracks: BTreeMap::new(),
        notifies: Vec::new(),
        windows: Vec::new(),
    };
    let s = Interpolation::SmoothStep;

    clip.set_bone_pos_key("Root", 0.0, Vec3::new(0.0, -0.02, 0.0), s);
    clip.set_bone_pos_key("Root", 0.14, Vec3::new(0.0, 0.11, 0.0), s);
    clip.set_bone_pos_key("Root", 0.28, Vec3::new(0.0, -0.02, 0.0), s);
    clip.set_bone_pos_key("Root", 0.42, Vec3::new(0.0, 0.11, 0.0), s);
    clip.set_bone_pos_key("Root", 0.56, Vec3::new(0.0, -0.02, 0.0), s);

    // Energetic forward sprint lean + torso twist
    clip.set_bone_rot_key("Body", 0.0, Vec3::new(20.0, 12.0, 0.0), s);
    clip.set_bone_rot_key("Body", 0.28, Vec3::new(20.0, -12.0, 0.0), s);
    clip.set_bone_rot_key("Body", 0.56, Vec3::new(20.0, 12.0, 0.0), s);

    clip.set_bone_rot_key("Head", 0.0, Vec3::new(-14.0, -8.0, 0.0), s);
    clip.set_bone_rot_key("Head", 0.28, Vec3::new(-14.0, 8.0, 0.0), s);
    clip.set_bone_rot_key("Head", 0.56, Vec3::new(-14.0, -8.0, 0.0), s);

    clip.set_bone_rot_key("RightLeg", 0.0, Vec3::new(-62.0, 0.0, 0.0), s);
    clip.set_bone_rot_key("RightLeg", 0.28, Vec3::new(56.0, 0.0, 0.0), s);
    clip.set_bone_rot_key("RightLeg", 0.56, Vec3::new(-62.0, 0.0, 0.0), s);

    clip.set_bone_rot_key("LeftLeg", 0.0, Vec3::new(56.0, 0.0, 0.0), s);
    clip.set_bone_rot_key("LeftLeg", 0.28, Vec3::new(-62.0, 0.0, 0.0), s);
    clip.set_bone_rot_key("LeftLeg", 0.56, Vec3::new(56.0, 0.0, 0.0), s);

    clip.set_bone_rot_key("RightArm", 0.0, Vec3::new(54.0, 0.0, 8.0), s);
    clip.set_bone_rot_key("RightArm", 0.28, Vec3::new(-64.0, 0.0, 6.0), s);
    clip.set_bone_rot_key("RightArm", 0.56, Vec3::new(54.0, 0.0, 8.0), s);

    clip.set_bone_rot_key("LeftArm", 0.0, Vec3::new(-64.0, 0.0, -6.0), s);
    clip.set_bone_rot_key("LeftArm", 0.28, Vec3::new(54.0, 0.0, -8.0), s);
    clip.set_bone_rot_key("LeftArm", 0.56, Vec3::new(-64.0, 0.0, -6.0), s);

    clip.add_notify(0.14, "Sprint Step R", AnimNotifyKind::Footstep);
    clip.add_notify(0.42, "Sprint Step L", AnimNotifyKind::Footstep);
    clip
}

fn build_jump_and_land() -> AnimationClip {
    let mut clip = AnimationClip {
        id: "jump_and_land".to_string(),
        name: "Jump & Land".to_string(),
        target: ClipTargetKind::Humanoid7,
        duration_s: 0.70,
        looping: false,
        fps: 60.0,
        tracks: BTreeMap::new(),
        notifies: Vec::new(),
        windows: Vec::new(),
    };
    let s = Interpolation::SmoothStep;

    // Crouch -> leap -> apex tuck -> land -> recover
    clip.set_bone_pos_key("Root", 0.0, Vec3::ZERO, s);
    clip.set_bone_pos_key("Root", 0.11, Vec3::new(0.0, -0.18, 0.0), s);
    clip.set_bone_pos_key("Root", 0.34, Vec3::new(0.0, 0.72, 0.0), s);
    clip.set_bone_pos_key("Root", 0.54, Vec3::new(0.0, -0.14, 0.0), s);
    clip.set_bone_pos_key("Root", 0.70, Vec3::ZERO, s);

    clip.set_bone_rot_key("Body", 0.0, Vec3::ZERO, s);
    clip.set_bone_rot_key("Body", 0.11, Vec3::new(22.0, 0.0, 0.0), s);
    clip.set_bone_rot_key("Body", 0.34, Vec3::new(-8.0, 0.0, 0.0), s);
    clip.set_bone_rot_key("Body", 0.54, Vec3::new(18.0, 0.0, 0.0), s);
    clip.set_bone_rot_key("Body", 0.70, Vec3::ZERO, s);

    clip.set_bone_rot_key("RightArm", 0.0, Vec3::ZERO, s);
    clip.set_bone_rot_key("RightArm", 0.11, Vec3::new(38.0, 0.0, 10.0), s);
    clip.set_bone_rot_key("RightArm", 0.34, Vec3::new(-145.0, 0.0, 22.0), s);
    clip.set_bone_rot_key("RightArm", 0.54, Vec3::new(24.0, 0.0, 14.0), s);
    clip.set_bone_rot_key("RightArm", 0.70, Vec3::ZERO, s);

    clip.set_bone_rot_key("LeftArm", 0.0, Vec3::ZERO, s);
    clip.set_bone_rot_key("LeftArm", 0.11, Vec3::new(38.0, 0.0, -10.0), s);
    clip.set_bone_rot_key("LeftArm", 0.34, Vec3::new(-145.0, 0.0, -22.0), s);
    clip.set_bone_rot_key("LeftArm", 0.54, Vec3::new(24.0, 0.0, -14.0), s);
    clip.set_bone_rot_key("LeftArm", 0.70, Vec3::ZERO, s);

    clip.set_bone_rot_key("RightLeg", 0.0, Vec3::ZERO, s);
    clip.set_bone_rot_key("RightLeg", 0.11, Vec3::new(-28.0, 0.0, 0.0), s);
    clip.set_bone_rot_key("RightLeg", 0.34, Vec3::new(-42.0, 0.0, 0.0), s);
    clip.set_bone_rot_key("RightLeg", 0.54, Vec3::new(-24.0, 0.0, 0.0), s);
    clip.set_bone_rot_key("RightLeg", 0.70, Vec3::ZERO, s);

    clip.set_bone_rot_key("LeftLeg", 0.0, Vec3::ZERO, s);
    clip.set_bone_rot_key("LeftLeg", 0.11, Vec3::new(-22.0, 0.0, 0.0), s);
    clip.set_bone_rot_key("LeftLeg", 0.34, Vec3::new(24.0, 0.0, 0.0), s);
    clip.set_bone_rot_key("LeftLeg", 0.54, Vec3::new(-20.0, 0.0, 0.0), s);
    clip.set_bone_rot_key("LeftLeg", 0.70, Vec3::ZERO, s);

    clip.add_notify(0.54, "Landing Thud", AnimNotifyKind::Footstep);
    clip
}

fn build_light_jab() -> AnimationClip {
    let mut clip = AnimationClip {
        id: "light_jab".to_string(),
        name: "Light Jab (Hit 1)".to_string(),
        target: ClipTargetKind::Humanoid7,
        duration_s: 0.42,
        looping: false,
        fps: 60.0,
        tracks: BTreeMap::new(),
        notifies: Vec::new(),
        windows: Vec::new(),
    };
    let s = Interpolation::SmoothStep;

    // Step forward into punch
    clip.set_bone_pos_key("Root", 0.0, Vec3::ZERO, s);
    clip.set_bone_pos_key("Root", 0.14, Vec3::new(0.0, -0.04, 0.22), s);
    clip.set_bone_pos_key("Root", 0.28, Vec3::new(0.0, -0.02, 0.20), s);
    clip.set_bone_pos_key("Root", 0.42, Vec3::ZERO, s);

    // Torso winds back slightly then snaps right shoulder forward (+Y rotates RightArm toward +Z)
    clip.set_bone_rot_key("Body", 0.0, Vec3::new(4.0, -14.0, 0.0), s);
    clip.set_bone_rot_key("Body", 0.14, Vec3::new(12.0, 26.0, 0.0), s);
    clip.set_bone_rot_key("Body", 0.26, Vec3::new(10.0, 22.0, 0.0), s);
    clip.set_bone_rot_key("Body", 0.42, Vec3::ZERO, s);

    clip.set_bone_rot_key("Head", 0.0, Vec3::new(0.0, 12.0, 0.0), s);
    clip.set_bone_rot_key("Head", 0.14, Vec3::new(-6.0, -22.0, 0.0), s);
    clip.set_bone_rot_key("Head", 0.42, Vec3::ZERO, s);

    // Crisp straight right jab (-92 deg X points straight forward along +Z)
    clip.set_bone_rot_key("RightArm", 0.0, Vec3::new(-32.0, 0.0, 12.0), s);
    clip.set_bone_rot_key("RightArm", 0.14, Vec3::new(-92.0, 8.0, 4.0), s);
    clip.set_bone_rot_key("RightArm", 0.24, Vec3::new(-88.0, 8.0, 4.0), s);
    clip.set_bone_rot_key("RightArm", 0.42, Vec3::ZERO, s);

    // Left arm chambers in defensive guard
    clip.set_bone_rot_key("LeftArm", 0.0, Vec3::new(-45.0, -10.0, -8.0), s);
    clip.set_bone_rot_key("LeftArm", 0.14, Vec3::new(-55.0, -24.0, -14.0), s);
    clip.set_bone_rot_key("LeftArm", 0.42, Vec3::ZERO, s);

    clip.set_bone_rot_key("LeftLeg", 0.0, Vec3::new(-10.0, 0.0, 0.0), s);
    clip.set_bone_rot_key("LeftLeg", 0.14, Vec3::new(-24.0, 0.0, 0.0), s);
    clip.set_bone_rot_key("LeftLeg", 0.42, Vec3::ZERO, s);
    clip.set_bone_rot_key("RightLeg", 0.0, Vec3::new(12.0, 0.0, 0.0), s);
    clip.set_bone_rot_key("RightLeg", 0.14, Vec3::new(26.0, 0.0, 0.0), s);
    clip.set_bone_rot_key("RightLeg", 0.42, Vec3::ZERO, s);

    clip.add_notify(
        0.10,
        "Jab Whoosh",
        AnimNotifyKind::PlaySfx {
            sound_id: "combat.whoosh_light".to_string(),
            volume: 0.85,
            pitch: 1.15,
        },
    );
    clip.add_window(
        "Jab Hitbox",
        0.12,
        0.24,
        AnimWindowKind::Hitbox {
            bone: "RightArm".to_string(),
            offset: [0.0, -0.75, 0.0],
            half_extents: [0.42, 0.42, 0.55],
            damage: 4.0,
            knockback: [0.0, 0.10, 0.22],
            hitstop_s: 0.04,
        },
    );
    clip.add_window(
        "Combo Cancel",
        0.18,
        0.38,
        AnimWindowKind::CancelWindow {
            group: "combo".to_string(),
        },
    );
    clip.add_window("Combo Input Buffer", 0.10, 0.38, AnimWindowKind::InputBufferWindow);
    clip.add_window(
        "Forward Lunge",
        0.06,
        0.18,
        AnimWindowKind::RootImpulse {
            velocity: [0.0, 0.0, 0.22],
        },
    );
    clip
}

fn build_cross_slash() -> AnimationClip {
    let mut clip = AnimationClip {
        id: "cross_slash".to_string(),
        name: "Cross Slash (Hit 2)".to_string(),
        target: ClipTargetKind::Humanoid7,
        duration_s: 0.48,
        looping: false,
        fps: 60.0,
        tracks: BTreeMap::new(),
        notifies: Vec::new(),
        windows: Vec::new(),
    };
    let s = Interpolation::SmoothStep;

    clip.set_bone_pos_key("Root", 0.0, Vec3::ZERO, s);
    clip.set_bone_pos_key("Root", 0.18, Vec3::new(0.0, -0.05, 0.26), s);
    clip.set_bone_pos_key("Root", 0.32, Vec3::new(0.0, -0.03, 0.22), s);
    clip.set_bone_pos_key("Root", 0.48, Vec3::ZERO, s);

    // Dramatic diagonal slash torso whip
    clip.set_bone_rot_key("Body", 0.0, Vec3::new(6.0, -28.0, -6.0), s);
    clip.set_bone_rot_key("Body", 0.12, Vec3::new(8.0, -34.0, -8.0), s);
    clip.set_bone_rot_key("Body", 0.24, Vec3::new(14.0, 34.0, 8.0), s);
    clip.set_bone_rot_key("Body", 0.48, Vec3::ZERO, s);

    clip.set_bone_rot_key("Head", 0.0, Vec3::new(0.0, 24.0, 0.0), s);
    clip.set_bone_rot_key("Head", 0.24, Vec3::new(-4.0, -28.0, 0.0), s);
    clip.set_bone_rot_key("Head", 0.48, Vec3::ZERO, s);

    // Sweeping diagonal slash across center
    clip.set_bone_rot_key("RightArm", 0.0, Vec3::new(-125.0, -28.0, -32.0), s);
    clip.set_bone_rot_key("RightArm", 0.18, Vec3::new(-94.0, 14.0, 12.0), s);
    clip.set_bone_rot_key("RightArm", 0.28, Vec3::new(-54.0, 42.0, 32.0), s);
    clip.set_bone_rot_key("RightArm", 0.48, Vec3::ZERO, s);

    clip.set_bone_rot_key("LeftArm", 0.0, Vec3::new(-38.0, -18.0, -12.0), s);
    clip.set_bone_rot_key("LeftArm", 0.24, Vec3::new(28.0, -22.0, -24.0), s);
    clip.set_bone_rot_key("LeftArm", 0.48, Vec3::ZERO, s);

    clip.set_bone_rot_key("RightLeg", 0.0, Vec3::new(14.0, 0.0, 0.0), s);
    clip.set_bone_rot_key("RightLeg", 0.22, Vec3::new(-28.0, 0.0, 0.0), s);
    clip.set_bone_rot_key("RightLeg", 0.48, Vec3::ZERO, s);
    clip.set_bone_rot_key("LeftLeg", 0.0, Vec3::new(-14.0, 0.0, 0.0), s);
    clip.set_bone_rot_key("LeftLeg", 0.22, Vec3::new(28.0, 0.0, 0.0), s);
    clip.set_bone_rot_key("LeftLeg", 0.48, Vec3::ZERO, s);

    clip.add_notify(
        0.12,
        "Cross Slash SFX",
        AnimNotifyKind::PlaySfx {
            sound_id: "combat.slash_cross".to_string(),
            volume: 0.9,
            pitch: 1.0,
        },
    );
    clip.add_window(
        "Cross Slash Hitbox",
        0.14,
        0.28,
        AnimWindowKind::Hitbox {
            bone: "RightArm".to_string(),
            offset: [0.0, -0.78, 0.0],
            half_extents: [0.46, 0.42, 0.58],
            damage: 5.5,
            knockback: [0.0, 0.14, 0.28],
            hitstop_s: 0.05,
        },
    );
    clip.add_window(
        "Combo Cancel",
        0.22,
        0.42,
        AnimWindowKind::CancelWindow {
            group: "combo".to_string(),
        },
    );
    clip.add_window("Combo Input Buffer", 0.12, 0.42, AnimWindowKind::InputBufferWindow);
    clip.add_window(
        "Slash Step Impulse",
        0.08,
        0.22,
        AnimWindowKind::RootImpulse {
            velocity: [0.0, 0.0, 0.28],
        },
    );
    clip
}

fn build_heavy_launcher() -> AnimationClip {
    let mut clip = AnimationClip {
        id: "heavy_launcher".to_string(),
        name: "Heavy Launcher (Hit 3)".to_string(),
        target: ClipTargetKind::Humanoid7,
        duration_s: 0.68,
        looping: false,
        fps: 60.0,
        tracks: BTreeMap::new(),
        notifies: Vec::new(),
        windows: Vec::new(),
    };
    let s = Interpolation::SmoothStep;

    // Deep windup crouch -> explosive upward launch -> follow-through
    clip.set_bone_pos_key("Root", 0.0, Vec3::ZERO, s);
    clip.set_bone_pos_key("Root", 0.16, Vec3::new(0.0, -0.22, -0.08), s);
    clip.set_bone_pos_key("Root", 0.28, Vec3::new(0.0, 0.16, 0.30), s);
    clip.set_bone_pos_key("Root", 0.48, Vec3::new(0.0, 0.02, 0.24), s);
    clip.set_bone_pos_key("Root", 0.68, Vec3::ZERO, s);

    clip.set_bone_rot_key("Body", 0.0, Vec3::new(10.0, -18.0, 0.0), s);
    clip.set_bone_rot_key("Body", 0.16, Vec3::new(28.0, -32.0, -8.0), s);
    clip.set_bone_rot_key("Body", 0.28, Vec3::new(-16.0, 28.0, 6.0), s);
    clip.set_bone_rot_key("Body", 0.48, Vec3::new(-8.0, 18.0, 0.0), s);
    clip.set_bone_rot_key("Body", 0.68, Vec3::ZERO, s);

    clip.set_bone_rot_key("Head", 0.0, Vec3::new(0.0, 14.0, 0.0), s);
    clip.set_bone_rot_key("Head", 0.16, Vec3::new(-16.0, 22.0, 0.0), s);
    clip.set_bone_rot_key("Head", 0.28, Vec3::new(-12.0, -20.0, 0.0), s);
    clip.set_bone_rot_key("Head", 0.68, Vec3::ZERO, s);

    // Low scoop to skyward heavy smash
    clip.set_bone_rot_key("RightArm", 0.0, Vec3::new(24.0, -10.0, 18.0), s);
    clip.set_bone_rot_key("RightArm", 0.16, Vec3::new(48.0, -18.0, 24.0), s);
    clip.set_bone_rot_key("RightArm", 0.24, Vec3::new(-95.0, 12.0, 6.0), s);
    clip.set_bone_rot_key("RightArm", 0.36, Vec3::new(-155.0, 14.0, 10.0), s);
    clip.set_bone_rot_key("RightArm", 0.68, Vec3::ZERO, s);

    clip.set_bone_rot_key("LeftArm", 0.0, Vec3::new(-24.0, 0.0, -12.0), s);
    clip.set_bone_rot_key("LeftArm", 0.16, Vec3::new(-54.0, -16.0, -16.0), s);
    clip.set_bone_rot_key("LeftArm", 0.32, Vec3::new(38.0, -18.0, -28.0), s);
    clip.set_bone_rot_key("LeftArm", 0.68, Vec3::ZERO, s);

    clip.set_bone_rot_key("LeftLeg", 0.0, Vec3::new(-16.0, 0.0, 0.0), s);
    clip.set_bone_rot_key("LeftLeg", 0.16, Vec3::new(-36.0, 0.0, 0.0), s);
    clip.set_bone_rot_key("LeftLeg", 0.30, Vec3::new(22.0, 0.0, 0.0), s);
    clip.set_bone_rot_key("LeftLeg", 0.68, Vec3::ZERO, s);

    clip.set_bone_rot_key("RightLeg", 0.0, Vec3::new(16.0, 0.0, 0.0), s);
    clip.set_bone_rot_key("RightLeg", 0.16, Vec3::new(32.0, 0.0, 0.0), s);
    clip.set_bone_rot_key("RightLeg", 0.30, Vec3::new(-26.0, 0.0, 0.0), s);
    clip.set_bone_rot_key("RightLeg", 0.68, Vec3::ZERO, s);

    clip.add_notify(
        0.18,
        "Heavy Swing SFX",
        AnimNotifyKind::PlaySfx {
            sound_id: "combat.heavy_launch".to_string(),
            volume: 1.0,
            pitch: 0.88,
        },
    );
    clip.add_notify(
        0.22,
        "Launcher Impact Shake",
        AnimNotifyKind::CameraShake {
            intensity: 0.35,
            duration_s: 0.22,
        },
    );
    clip.add_notify(
        0.22,
        "Heavy Finisher Event",
        AnimNotifyKind::EmitLogicEvent {
            event_name: "heavy_finisher".to_string(),
        },
    );

    clip.add_window(
        "Heavy Launcher Hitbox",
        0.20,
        0.36,
        AnimWindowKind::Hitbox {
            bone: "RightArm".to_string(),
            offset: [0.0, -0.78, 0.0],
            half_extents: [0.48, 0.50, 0.62],
            damage: 9.0,
            knockback: [0.0, 0.48, 0.35],
            hitstop_s: 0.07,
        },
    );
    clip.add_window(
        "Dodge Cancel",
        0.38,
        0.60,
        AnimWindowKind::CancelWindow {
            group: "dodge".to_string(),
        },
    );
    clip.add_window("Dodge Input Buffer", 0.26, 0.60, AnimWindowKind::InputBufferWindow);
    clip.add_window(
        "Launcher Surge",
        0.16,
        0.30,
        AnimWindowKind::RootImpulse {
            velocity: [0.0, 0.12, 0.32],
        },
    );
    clip
}

fn build_uppercut_special() -> AnimationClip {
    let mut clip = AnimationClip {
        id: "uppercut_special".to_string(),
        name: "Uppercut Special".to_string(),
        target: ClipTargetKind::Humanoid7,
        duration_s: 0.56,
        looping: false,
        fps: 60.0,
        tracks: BTreeMap::new(),
        notifies: Vec::new(),
        windows: Vec::new(),
    };
    let s = Interpolation::SmoothStep;

    clip.set_bone_pos_key("Root", 0.0, Vec3::ZERO, s);
    clip.set_bone_pos_key("Root", 0.09, Vec3::new(0.0, -0.20, 0.04), s);
    clip.set_bone_pos_key("Root", 0.28, Vec3::new(0.0, 0.82, 0.26), s);
    clip.set_bone_pos_key("Root", 0.44, Vec3::new(0.0, 0.18, 0.28), s);
    clip.set_bone_pos_key("Root", 0.56, Vec3::ZERO, s);

    // Rising 360 spinning uppercut
    clip.set_bone_rot_key("Root", 0.0, Vec3::ZERO, s);
    clip.set_bone_rot_key("Root", 0.12, Vec3::new(0.0, 45.0, 0.0), s);
    clip.set_bone_rot_key("Root", 0.32, Vec3::new(0.0, 360.0, 0.0), s);
    clip.set_bone_rot_key("Root", 0.56, Vec3::new(0.0, 360.0, 0.0), s);

    clip.set_bone_rot_key("Body", 0.0, Vec3::new(20.0, -24.0, 0.0), s);
    clip.set_bone_rot_key("Body", 0.16, Vec3::new(-14.0, 26.0, 0.0), s);
    clip.set_bone_rot_key("Body", 0.36, Vec3::new(-6.0, 12.0, 0.0), s);
    clip.set_bone_rot_key("Body", 0.56, Vec3::ZERO, s);

    clip.set_bone_rot_key("RightArm", 0.0, Vec3::new(30.0, 0.0, 12.0), s);
    clip.set_bone_rot_key("RightArm", 0.14, Vec3::new(-98.0, 12.0, 8.0), s);
    clip.set_bone_rot_key("RightArm", 0.26, Vec3::new(-168.0, 8.0, 8.0), s);
    clip.set_bone_rot_key("RightArm", 0.56, Vec3::ZERO, s);

    clip.set_bone_rot_key("LeftArm", 0.0, Vec3::new(-40.0, -14.0, -12.0), s);
    clip.set_bone_rot_key("LeftArm", 0.26, Vec3::new(36.0, -20.0, -24.0), s);
    clip.set_bone_rot_key("LeftArm", 0.56, Vec3::ZERO, s);

    clip.set_bone_rot_key("RightLeg", 0.0, Vec3::new(-24.0, 0.0, 0.0), s);
    clip.set_bone_rot_key("RightLeg", 0.26, Vec3::new(-52.0, 0.0, 0.0), s);
    clip.set_bone_rot_key("RightLeg", 0.56, Vec3::ZERO, s);

    clip.set_bone_rot_key("LeftLeg", 0.0, Vec3::new(16.0, 0.0, 0.0), s);
    clip.set_bone_rot_key("LeftLeg", 0.26, Vec3::new(18.0, 0.0, 0.0), s);
    clip.set_bone_rot_key("LeftLeg", 0.56, Vec3::ZERO, s);

    clip.add_notify(
        0.12,
        "Uppercut Whoosh",
        AnimNotifyKind::PlaySfx {
            sound_id: "combat.uppercut_special".to_string(),
            volume: 0.95,
            pitch: 1.05,
        },
    );
    clip.add_notify(
        0.14,
        "Uppercut Burst VFX",
        AnimNotifyKind::SpawnVfx {
            kind: "uppercut_burst".to_string(),
            bone: "RightArm".to_string(),
        },
    );
    clip.add_notify(
        0.14,
        "Uppercut Shake",
        AnimNotifyKind::CameraShake {
            intensity: 0.28,
            duration_s: 0.18,
        },
    );

    clip.add_window(
        "Uppercut Hitbox",
        0.12,
        0.32,
        AnimWindowKind::Hitbox {
            bone: "RightArm".to_string(),
            offset: [0.0, -0.75, 0.0],
            half_extents: [0.46, 0.52, 0.56],
            damage: 8.0,
            knockback: [0.0, 0.58, 0.22],
            hitstop_s: 0.06,
        },
    );
    clip.add_window(
        "Uppercut Rise Impulse",
        0.10,
        0.30,
        AnimWindowKind::RootImpulse {
            velocity: [0.0, 0.38, 0.25],
        },
    );
    clip.add_window(
        "Dodge Cancel",
        0.34,
        0.52,
        AnimWindowKind::CancelWindow {
            group: "dodge".to_string(),
        },
    );
    clip.add_window("Input Buffer", 0.24, 0.52, AnimWindowKind::InputBufferWindow);
    clip
}

fn build_dodge_roll() -> AnimationClip {
    let mut clip = AnimationClip {
        id: "dodge_roll".to_string(),
        name: "Dodge Roll".to_string(),
        target: ClipTargetKind::Humanoid7,
        duration_s: 0.48,
        looping: false,
        fps: 60.0,
        tracks: BTreeMap::new(),
        notifies: Vec::new(),
        windows: Vec::new(),
    };
    let s = Interpolation::SmoothStep;

    clip.set_bone_pos_key("Root", 0.0, Vec3::ZERO, s);
    clip.set_bone_pos_key("Root", 0.14, Vec3::new(0.0, -0.32, 0.35), s);
    clip.set_bone_pos_key("Root", 0.30, Vec3::new(0.0, -0.24, 0.72), s);
    clip.set_bone_pos_key("Root", 0.48, Vec3::new(0.0, 0.0, 0.85), s);

    // Forward evasive somersault tuck
    clip.set_bone_rot_key("Body", 0.0, Vec3::new(20.0, 0.0, 0.0), s);
    clip.set_bone_rot_key("Body", 0.16, Vec3::new(145.0, 0.0, 0.0), s);
    clip.set_bone_rot_key("Body", 0.32, Vec3::new(310.0, 0.0, 0.0), s);
    clip.set_bone_rot_key("Body", 0.48, Vec3::new(360.0, 0.0, 0.0), s);

    clip.set_bone_rot_key("Head", 0.0, Vec3::new(24.0, 0.0, 0.0), s);
    clip.set_bone_rot_key("Head", 0.24, Vec3::new(38.0, 0.0, 0.0), s);
    clip.set_bone_rot_key("Head", 0.48, Vec3::ZERO, s);

    clip.set_bone_rot_key("RightArm", 0.0, Vec3::new(-55.0, 12.0, 16.0), s);
    clip.set_bone_rot_key("RightArm", 0.24, Vec3::new(-95.0, 24.0, 22.0), s);
    clip.set_bone_rot_key("RightArm", 0.48, Vec3::ZERO, s);

    clip.set_bone_rot_key("LeftArm", 0.0, Vec3::new(-55.0, -12.0, -16.0), s);
    clip.set_bone_rot_key("LeftArm", 0.24, Vec3::new(-95.0, -24.0, -22.0), s);
    clip.set_bone_rot_key("LeftArm", 0.48, Vec3::ZERO, s);

    clip.set_bone_rot_key("RightLeg", 0.0, Vec3::new(-40.0, 0.0, 0.0), s);
    clip.set_bone_rot_key("RightLeg", 0.24, Vec3::new(-78.0, 0.0, 0.0), s);
    clip.set_bone_rot_key("RightLeg", 0.48, Vec3::ZERO, s);

    clip.set_bone_rot_key("LeftLeg", 0.0, Vec3::new(-32.0, 0.0, 0.0), s);
    clip.set_bone_rot_key("LeftLeg", 0.24, Vec3::new(-72.0, 0.0, 0.0), s);
    clip.set_bone_rot_key("LeftLeg", 0.48, Vec3::ZERO, s);

    clip.add_notify(
        0.04,
        "Dodge Whoosh",
        AnimNotifyKind::PlaySfx {
            sound_id: "combat.dodge_roll".to_string(),
            volume: 0.8,
            pitch: 1.1,
        },
    );
    clip.add_window(
        "Dodge I-Frames",
        0.05,
        0.34,
        AnimWindowKind::HurtboxState {
            invulnerable: true,
            guard: false,
            parry: false,
        },
    );
    clip.add_window(
        "Dodge Dash Impulse",
        0.04,
        0.30,
        AnimWindowKind::RootImpulse {
            velocity: [0.0, 0.05, 0.48],
        },
    );
    clip.add_window(
        "Roll Recovery Cancel",
        0.34,
        0.46,
        AnimWindowKind::CancelWindow {
            group: "combo".to_string(),
        },
    );
    clip.add_window("Roll Input Buffer", 0.22, 0.46, AnimWindowKind::InputBufferWindow);
    clip
}

fn build_guard_block() -> AnimationClip {
    let mut clip = AnimationClip {
        id: "guard_block".to_string(),
        name: "Guard Block".to_string(),
        target: ClipTargetKind::Humanoid7,
        duration_s: 1.0,
        looping: true,
        fps: 60.0,
        tracks: BTreeMap::new(),
        notifies: Vec::new(),
        windows: Vec::new(),
    };
    let s = Interpolation::SmoothStep;

    clip.set_bone_pos_key("Root", 0.0, Vec3::new(0.0, -0.06, 0.0), s);
    clip.set_bone_pos_key("Root", 0.5, Vec3::new(0.0, -0.04, 0.0), s);
    clip.set_bone_pos_key("Root", 1.0, Vec3::new(0.0, -0.06, 0.0), s);

    clip.set_bone_rot_key("Body", 0.0, Vec3::new(10.0, -18.0, 0.0), s);
    clip.set_bone_rot_key("Body", 0.5, Vec3::new(8.0, -16.0, 0.0), s);
    clip.set_bone_rot_key("Body", 1.0, Vec3::new(10.0, -18.0, 0.0), s);

    clip.set_bone_rot_key("Head", 0.0, Vec3::new(-4.0, 16.0, 0.0), s);
    clip.set_bone_rot_key("Head", 1.0, Vec3::new(-4.0, 16.0, 0.0), s);

    // Raised defensive arms/shield stance
    clip.set_bone_rot_key("RightArm", 0.0, Vec3::new(-74.0, 32.0, 14.0), s);
    clip.set_bone_rot_key("RightArm", 0.5, Vec3::new(-70.0, 30.0, 12.0), s);
    clip.set_bone_rot_key("RightArm", 1.0, Vec3::new(-74.0, 32.0, 14.0), s);

    clip.set_bone_rot_key("LeftArm", 0.0, Vec3::new(-80.0, -38.0, -16.0), s);
    clip.set_bone_rot_key("LeftArm", 0.5, Vec3::new(-76.0, -35.0, -14.0), s);
    clip.set_bone_rot_key("LeftArm", 1.0, Vec3::new(-80.0, -38.0, -16.0), s);

    clip.set_bone_rot_key("RightLeg", 0.0, Vec3::new(18.0, 0.0, -4.0), s);
    clip.set_bone_rot_key("RightLeg", 1.0, Vec3::new(18.0, 0.0, -4.0), s);
    clip.set_bone_rot_key("LeftLeg", 0.0, Vec3::new(-22.0, 0.0, 4.0), s);
    clip.set_bone_rot_key("LeftLeg", 1.0, Vec3::new(-22.0, 0.0, 4.0), s);

    clip.add_window(
        "Just-Guard Parry",
        0.0,
        0.18,
        AnimWindowKind::HurtboxState {
            invulnerable: false,
            guard: true,
            parry: true,
        },
    );
    clip.add_window(
        "Active Guard",
        0.18,
        1.0,
        AnimWindowKind::HurtboxState {
            invulnerable: false,
            guard: true,
            parry: false,
        },
    );
    clip
}

#[cfg(test)]
mod tests {
    use super::*;
    use studio_rigging::parse_bbmodel_animations;

    #[test]
    fn clip_json_roundtrip_and_disk_io() {
        let lib = AnimationClipLibrary::with_starters();
        assert_eq!(lib.clips.len(), 10);
        for i in 0..lib.clips.len() {
            assert_eq!(lib.scope_of(i), ClipScope::BuiltIn);
        }
        let expected_ids = [
            "idle_breathing",
            "walk_cycle",
            "sprint_run",
            "jump_and_land",
            "light_jab",
            "cross_slash",
            "heavy_launcher",
            "uppercut_special",
            "dodge_roll",
            "guard_block",
        ];
        for id in expected_ids {
            assert!(lib.find(id).is_some(), "missing starter clip `{id}`");
        }

        let heavy = lib.find("heavy_launcher").expect("heavy_launcher").clone();
        let json = heavy.to_json_pretty().expect("serialize clip");
        let back = AnimationClip::from_json(&json).expect("deserialize clip");
        assert_eq!(back, heavy);

        // Save, reload directory, delete file
        let tmp_dir = std::env::temp_dir().join("studio_timeline_test_clips_io");
        let _ = std::fs::remove_dir_all(&tmp_dir);
        let saved_path =
            AnimationClipLibrary::save_clip_to_dir(&heavy, &tmp_dir).expect("save clip to dir");
        assert!(saved_path.exists());

        let mut loaded_lib = AnimationClipLibrary::default();
        let count = loaded_lib
            .load_dir(&tmp_dir, ClipScope::Project)
            .expect("load_dir");
        assert_eq!(count, 1);
        assert_eq!(loaded_lib.scope_of(0), ClipScope::Project);
        assert_eq!(loaded_lib.find("heavy_launcher"), Some(&heavy));

        assert!(
            AnimationClipLibrary::delete_clip_file(&heavy.id, &tmp_dir).expect("delete clip file")
        );
        assert!(!saved_path.exists());
        let _ = std::fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn bbmodel_to_animation_clip_conversion_and_path_import() {
        let bb_json = r#"{
            "name": "CyberDrone",
            "elements": [],
            "outliner": [],
            "animations": [{
                "name": "hover_pulse",
                "loop": "loop",
                "length": 1.0,
                "animators": {
                    "a1": {
                        "name": "rotor",
                        "type": "bone",
                        "keyframes": [
                            { "channel": "rotation", "time": 0.0, "interpolation": "linear", "data_points": [{ "x": 0, "y": "0", "z": 0 }] },
                            { "channel": "rotation", "time": 1.0, "interpolation": "catmullrom", "data_points": [{ "x": 0, "y": "180.0", "z": 0 }] },
                            { "channel": "position", "time": 0.0, "interpolation": "step", "data_points": [{ "x": 0, "y": 0, "z": 0 }] },
                            { "channel": "position", "time": 0.5, "interpolation": "step", "data_points": [{ "x": 0, "y": "16", "z": 0 }] },
                            { "channel": "scale", "time": 0.0, "interpolation": "linear", "data_points": [{ "x": 1, "y": 1, "z": 1 }] },
                            { "channel": "scale", "time": 1.0, "interpolation": "linear", "data_points": [{ "x": 2, "y": 2, "z": 2 }] }
                        ]
                    }
                }
            }]
        }"#;

        let imported = parse_bbmodel_animations(bb_json).expect("parse bb anim");
        let clip = AnimationClip::from_imported_bb_animation(&imported[0], "CyberDrone");
        assert_eq!(
            clip.target,
            ClipTargetKind::BbModel {
                model_name: "CyberDrone".to_string()
            }
        );
        assert!(clip.looping);
        assert!((clip.duration_s - 1.0).abs() < 1e-5);

        let (pos_early, rot_mid, scale_mid) = clip.sample_bone("rotor", 0.5);
        assert!((pos_early.y - 1.0).abs() < 1e-4); // 16 px = 1.0 block
        assert!((rot_mid.y - 90.0).abs() < 1e-3);
        assert!((scale_mid - Vec3::splat(1.5)).length() < 1e-3);

        // Step interpolation holds 0.0 before t = 0.5
        let (pos_before, _, _) = clip.sample_bone("rotor", 0.25);
        assert!(pos_before.y.abs() < 1e-5);

        // Path import directly from a `.bbmodel` file
        let tmp = std::env::temp_dir().join("studio_timeline_test_import.bbmodel");
        std::fs::write(&tmp, bb_json).expect("write temp bbmodel");
        let clips = AnimationClip::import_from_path(&tmp).expect("import from bbmodel path");
        let _ = std::fs::remove_file(&tmp);
        assert_eq!(clips.len(), 1);
        assert_eq!(clips[0].name, "hover_pulse");
    }

    #[test]
    fn notifies_crossed_handles_forward_boundaries_and_loop_wraparound() {
        let mut clip = AnimationClip::empty("LoopBeat", ClipTargetKind::Humanoid7, 1.0, true);
        let n0 = clip.add_notify(0.0, "Start", AnimNotifyKind::Footstep);
        let n1 = clip.add_notify(0.45, "Mid", AnimNotifyKind::Footstep);
        let n2 = clip.add_notify(0.92, "Tail", AnimNotifyKind::Footstep);

        // Normal forward crossing hits n1 once
        let hit1: Vec<u64> = clip
            .notifies_crossed(0.1, 0.5)
            .into_iter()
            .map(|n| n.id)
            .collect();
        assert_eq!(hit1, vec![n1]);

        // Next forward tick starting at 0.5 does not re-fire n1
        assert!(clip.notifies_crossed(0.5, 0.8).is_empty());

        // Wrapped loop crossing (0.85 -> 0.15) fires Tail (0.92) then Start (0.0) in order
        let wrapped: Vec<u64> = clip
            .notifies_crossed(0.85, 0.15)
            .into_iter()
            .map(|n| n.id)
            .collect();
        assert_eq!(wrapped, vec![n2, n0]);

        // Unwrapped loop crossing (0.85 -> 1.15) fires the exact same ordered sequence
        let unwrapped: Vec<u64> = clip
            .notifies_crossed(0.85, 1.15)
            .into_iter()
            .map(|n| n.id)
            .collect();
        assert_eq!(unwrapped, vec![n2, n0]);

        // Non-looping clip returns nothing on backward scrub
        clip.looping = false;
        assert!(clip.notifies_crossed(0.85, 0.15).is_empty());
    }

    #[test]
    fn starter_clip_window_and_bone_mask_queries() {
        let lib = AnimationClipLibrary::with_starters();

        let jab = lib.find("light_jab").expect("light_jab");
        assert!(jab.active_hitboxes_at(0.16).len() == 1);
        assert!(jab.active_hitboxes_at(0.05).is_empty());
        assert!(jab.is_in_cancel_window(0.25, Some("combo")));
        assert!(!jab.is_in_cancel_window(0.25, Some("dodge")));
        assert!(jab.is_in_input_buffer(0.12));
        assert!(jab.root_impulse_at(0.10).is_some());

        let dodge = lib.find("dodge_roll").expect("dodge_roll");
        assert_eq!(dodge.hurtbox_flags_at(0.15), (true, false, false));
        assert_eq!(dodge.hurtbox_flags_at(0.42), (false, false, false));

        let guard = lib.find("guard_block").expect("guard_block");
        assert_eq!(guard.hurtbox_flags_at(0.08), (false, true, true));
        assert_eq!(guard.hurtbox_flags_at(0.50), (false, true, false));

        assert!(BoneMask::UpperBody.allows_bone(BoneId::RightArm));
        assert!(BoneMask::UpperBody.allows_bone(BoneId::Head));
        assert!(!BoneMask::UpperBody.allows_bone(BoneId::RightLeg));
        assert!(!BoneMask::UpperBody.allows_bone(BoneId::LeftLeg));
        assert!(BoneMask::LowerBody.allows_bone(BoneId::LeftLeg));
        assert!(!BoneMask::ArmsOnly.allows_bone(BoneId::Body));
        assert!(BoneMask::ArmsOnly.allows_bone(BoneId::LeftArm));
    }
}
