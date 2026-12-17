//! Continuous-time keyframe sequencer and Minecraft-style hierarchical rig evaluator.
//!
//! Designed to run at arbitrary frame rates (60/120+ FPS, slow-motion time-warping,
//! bidirectional scrubbing, and deterministic offline export) completely decoupled from
//! Minecraft's fixed 20 TPS simulation tick.

use glam::{Mat4, Quat, Vec3};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;
use studio_rigging::{skin::SkinPart, solve_two_bone_ik};

pub mod clips;
pub mod cutscene;
pub mod moveset;
pub mod parenting;
pub mod sequencer;

pub use clips::{
    AnimNotify, AnimNotifyKind, AnimWindow, AnimWindowKind, AnimationClip, AnimationClipLibrary,
    BoneMask, BoneTransformTrack, ClipScope, ClipTargetKind,
};
pub use cutscene::{CutsceneFrame, CutscenePlayer, CutsceneState};
pub use moveset::{
    ActorAnimController, AnimTickOutput, CombatDummyState, CombatInput, ComboEdge, MovesetAction,
    MovesetAsset, MovesetLibrary, hitbox_overlaps_aabb,
};
pub use parenting::*;
pub use sequencer::{
    CameraCut, CutsceneClipDef, EnvChannelId, EnvCurves, EnvSample, NamedCamera, ReturnCamera,
    SEQUENCER_EXTENSION_KEY, SequencerDoc, SequencerEvent, SequencerEventKind, lerp_camera_pose,
};

/// Curve interpolation mode between two keyframes (Blender / BBS 2 inspired).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Interpolation {
    Constant,
    #[default]
    Linear,
    SmoothStep,
    CatmullRom,
    Bezier,
}

impl Interpolation {
    pub const ALL: [Self; 5] = [
        Self::Constant,
        Self::Linear,
        Self::SmoothStep,
        Self::CatmullRom,
        Self::Bezier,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Constant => "Step",
            Self::Linear => "Linear",
            Self::SmoothStep => "Ease (Smooth)",
            Self::CatmullRom => "Catmull-Rom",
            Self::Bezier => "Bezier (Handles)",
        }
    }
}

fn default_in_tangent() -> [f32; 2] {
    [-0.33, 0.0]
}

fn default_out_tangent() -> [f32; 2] {
    [0.33, 0.0]
}

/// A single keyframe on a scalar `f32` channel at continuous time `time` (in seconds).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Keyframe {
    pub time: f64,
    pub value: f32,
    pub interpolation: Interpolation,
    /// Incoming Bezier handle offset `[dt_frac (-0.95..-0.02), dv_offset]` relative to this keyframe.
    #[serde(default = "default_in_tangent")]
    pub in_tangent: [f32; 2],
    /// Outgoing Bezier handle offset `[dt_frac (0.02..0.95), dv_offset]` relative to this keyframe.
    #[serde(default = "default_out_tangent")]
    pub out_tangent: [f32; 2],
}

/// A sorted keyframe track for a single scalar property (e.g., `rig.head.yaw` or `camera.fov`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Channel {
    pub keys: Vec<Keyframe>,
}

impl Channel {
    pub fn new() -> Self {
        Self::default()
    }

    /// Inserts or replaces a keyframe within `1e-4` seconds of `time`, keeping keys sorted.
    pub fn set_key(&mut self, time: f64, value: f32, interpolation: Interpolation) {
        let time = time.max(0.0);
        if let Some(existing) = self.keys.iter_mut().find(|k| (k.time - time).abs() < 1e-4) {
            existing.value = value;
            existing.interpolation = interpolation;
            return;
        }
        self.keys.push(Keyframe {
            time,
            value,
            interpolation,
            in_tangent: default_in_tangent(),
            out_tangent: default_out_tangent(),
        });
        self.keys.sort_by(|a, b| a.time.total_cmp(&b.time));
    }

    /// Removes any keyframe within `epsilon` seconds of `time`.
    pub fn remove_key_near(&mut self, time: f64, epsilon: f64) -> bool {
        let before = self.keys.len();
        self.keys.retain(|k| (k.time - time).abs() > epsilon);
        self.keys.len() != before
    }

    /// Evaluates the channel at continuous time `t`, falling back to `default` if empty.
    pub fn sample(&self, t: f64, default: f32) -> f32 {
        match self.keys.as_slice() {
            [] => default,
            [only] => only.value,
            keys => {
                if t <= keys[0].time {
                    return keys[0].value;
                }
                let last = keys.len() - 1;
                if t >= keys[last].time {
                    return keys[last].value;
                }
                let idx = keys.partition_point(|k| k.time <= t).saturating_sub(1);
                let a = keys[idx];
                let b = keys[idx + 1];
                let dt = (b.time - a.time).max(1e-9);
                let u = ((t - a.time) / dt).clamp(0.0, 1.0) as f32;

                match a.interpolation {
                    Interpolation::Constant => a.value,
                    Interpolation::Linear => a.value + (b.value - a.value) * u,
                    Interpolation::SmoothStep => {
                        let s = u * u * (3.0 - 2.0 * u);
                        a.value + (b.value - a.value) * s
                    }
                    Interpolation::CatmullRom => {
                        let p0 = if idx > 0 { keys[idx - 1].value } else { a.value };
                        let p1 = a.value;
                        let p2 = b.value;
                        let p3 = if idx + 2 < keys.len() {
                            keys[idx + 2].value
                        } else {
                            b.value
                        };
                        catmull_rom(p0, p1, p2, p3, u)
                    }
                    Interpolation::Bezier => eval_bezier_segment(a, b, u),
                }
            }
        }
    }
}

/// Evaluates a Blender/BBS-style 2D cubic Bezier F-curve segment between keyframes `a` and `b`
/// at normalized time `u in [0, 1]`, solving `x(s) = u` via Newton-Raphson + bisection.
fn eval_bezier_segment(a: Keyframe, b: Keyframe, u: f32) -> f32 {
    let x1 = a.out_tangent[0].clamp(0.01, 0.99);
    let y1 = a.value + a.out_tangent[1];
    let x2 = (1.0 + b.in_tangent[0]).clamp(0.01, 0.99);
    let y2 = b.value + b.in_tangent[1];

    // Solve cubic Bezier X(s) = u for parameter s in [0, 1]
    let mut lo = 0.0f32;
    let mut hi = 1.0f32;
    let mut s = u;
    for _ in 0..8 {
        let inv = 1.0 - s;
        let x = 3.0 * inv * inv * s * x1 + 3.0 * inv * s * s * x2 + s * s * s;
        let err = x - u;
        if err.abs() < 1e-5 {
            break;
        }
        if err < 0.0 {
            lo = s;
        } else {
            hi = s;
        }
        let dx = 3.0 * inv * inv * x1 + 6.0 * inv * s * (x2 - x1) + 3.0 * s * s * (1.0 - x2);
        if dx.abs() > 1e-5 {
            let next = s - err / dx;
            s = if next > lo && next < hi {
                next
            } else {
                0.5 * (lo + hi)
            };
        } else {
            s = 0.5 * (lo + hi);
        }
    }
    let inv = 1.0 - s;
    inv * inv * inv * a.value
        + 3.0 * inv * inv * s * y1
        + 3.0 * inv * s * s * y2
        + s * s * s * b.value
}

fn catmull_rom(p0: f32, p1: f32, p2: f32, p3: f32, t: f32) -> f32 {
    let t2 = t * t;
    let t3 = t2 * t;
    0.5 * ((2.0 * p1)
        + (-p0 + p2) * t
        + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * t2
        + (-p0 + 3.0 * p1 - 3.0 * p2 + p3) * t3)
}

/// A 3D vector animated by three independent scalar channels (`x`, `y`, `z`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Vec3Track {
    pub x: Channel,
    pub y: Channel,
    pub z: Channel,
}

impl Vec3Track {
    pub fn is_empty(&self) -> bool {
        self.x.keys.is_empty() && self.y.keys.is_empty() && self.z.keys.is_empty()
    }

    pub fn set_key(&mut self, time: f64, value: Vec3, interp: Interpolation) {
        self.x.set_key(time, value.x, interp);
        self.y.set_key(time, value.y, interp);
        self.z.set_key(time, value.z, interp);
    }

    pub fn remove_key_near(&mut self, time: f64, epsilon: f64) -> bool {
        let rx = self.x.remove_key_near(time, epsilon);
        let ry = self.y.remove_key_near(time, epsilon);
        let rz = self.z.remove_key_near(time, epsilon);
        rx || ry || rz
    }

    pub fn sample(&self, t: f64, default: Vec3) -> Vec3 {
        Vec3::new(
            self.x.sample(t, default.x),
            self.y.sample(t, default.y),
            self.z.sample(t, default.z),
        )
    }

    pub fn key_times(&self) -> Vec<f64> {
        let mut times: Vec<f64> = self
            .x
            .keys
            .iter()
            .chain(self.y.keys.iter())
            .chain(self.z.keys.iter())
            .map(|k| k.time)
            .collect();
        times.sort_by(|a, b| a.total_cmp(b));
        times.dedup_by(|a, b| (*a - *b).abs() < 1e-4);
        times
    }
}

/// Director camera pose evaluated at a point in time (supports roll & FOV like BBS 2 / Flashback).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CameraPose {
    pub position: Vec3,
    pub target: Vec3,
    pub fov_degrees: f32,
    pub roll_degrees: f32,
}

impl Default for CameraPose {
    fn default() -> Self {
        Self {
            position: Vec3::new(6.5, 4.2, 7.5),
            target: Vec3::new(0.0, 1.3, 0.0),
            fov_degrees: 55.0,
            roll_degrees: 0.0,
        }
    }
}

/// Animated camera track.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CameraTrack {
    pub position: Vec3Track,
    pub target: Vec3Track,
    pub fov: Channel,
    pub roll: Channel,
}

impl CameraTrack {
    pub fn has_keys(&self) -> bool {
        !self.position.x.keys.is_empty()
            || !self.position.y.keys.is_empty()
            || !self.position.z.keys.is_empty()
            || !self.target.x.keys.is_empty()
            || !self.target.y.keys.is_empty()
            || !self.target.z.keys.is_empty()
            || !self.fov.keys.is_empty()
            || !self.roll.keys.is_empty()
    }

    pub fn set_key(&mut self, time: f64, pose: CameraPose, interp: Interpolation) {
        self.position.set_key(time, pose.position, interp);
        self.target.set_key(time, pose.target, interp);
        self.fov.set_key(time, pose.fov_degrees, interp);
        self.roll.set_key(time, pose.roll_degrees, interp);
    }

    pub fn sample(&self, t: f64) -> CameraPose {
        let def = CameraPose::default();
        CameraPose {
            position: self.position.sample(t, def.position),
            target: self.target.sample(t, def.target),
            fov_degrees: self.fov.sample(t, def.fov_degrees).clamp(15.0, 120.0),
            roll_degrees: self.roll.sample(t, def.roll_degrees),
        }
    }
}

/// Bones of a standard Minecraft humanoid character rig (1 unit = 1 block = 16 pixels).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum BoneId {
    Root,
    Body,
    Head,
    RightArm,
    LeftArm,
    RightLeg,
    LeftLeg,
}

impl BoneId {
    pub const ALL: [Self; 7] = [
        Self::Root,
        Self::Body,
        Self::Head,
        Self::RightArm,
        Self::LeftArm,
        Self::RightLeg,
        Self::LeftLeg,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Root => "Root",
            Self::Body => "Torso",
            Self::Head => "Head",
            Self::RightArm => "Right Arm",
            Self::LeftArm => "Left Arm",
            Self::RightLeg => "Right Leg",
            Self::LeftLeg => "Left Leg",
        }
    }

    pub fn parent(self) -> Option<Self> {
        match self {
            Self::Root => None,
            Self::Body => Some(Self::Root),
            Self::Head | Self::RightArm | Self::LeftArm | Self::RightLeg | Self::LeftLeg => {
                Some(Self::Body)
            }
        }
    }

    pub fn is_limb(self) -> bool {
        matches!(
            self,
            Self::RightArm | Self::LeftArm | Self::RightLeg | Self::LeftLeg
        )
    }

    /// Pivot offset from parent in Minecraft block units (16 px = 1.0).
    pub fn pivot_offset(self) -> Vec3 {
        match self {
            Self::Root => Vec3::ZERO,
            Self::Body => Vec3::new(0.0, 0.75, 0.0), // hips at 12 px
            Self::Head => Vec3::new(0.0, 0.75, 0.0), // neck at +12 px above hips (24 px total)
            Self::RightArm => Vec3::new(-0.375, 0.625, 0.0),
            Self::LeftArm => Vec3::new(0.375, 0.625, 0.0),
            Self::RightLeg => Vec3::new(-0.125, 0.0, 0.0),
            Self::LeftLeg => Vec3::new(0.125, 0.0, 0.0),
        }
    }

    /// Visual box dimensions (width, height, depth) and local box center relative to pivot.
    pub fn box_geometry(self) -> Option<(Vec3, Vec3, [f32; 3])> {
        // Classic Minecraft proportions (16 px = 1.0 block)
        match self {
            Self::Root => None,
            Self::Body => Some((
                Vec3::new(0.5, 0.75, 0.25),
                Vec3::new(0.0, 0.375, 0.0),
                [0.14, 0.62, 0.70], // cyan shirt
            )),
            Self::Head => Some((
                Vec3::new(0.5, 0.5, 0.5),
                Vec3::new(0.0, 0.25, 0.0),
                [0.84, 0.65, 0.50], // skin tone
            )),
            Self::RightArm => Some((
                Vec3::new(0.25, 0.75, 0.25),
                Vec3::new(0.0, -0.25, 0.0),
                [0.80, 0.60, 0.46],
            )),
            Self::LeftArm => Some((
                Vec3::new(0.25, 0.75, 0.25),
                Vec3::new(0.0, -0.25, 0.0),
                [0.80, 0.60, 0.46],
            )),
            Self::RightLeg => Some((
                Vec3::new(0.25, 0.75, 0.25),
                Vec3::new(0.0, -0.375, 0.0),
                [0.24, 0.28, 0.62], // denim pants
            )),
            Self::LeftLeg => Some((
                Vec3::new(0.25, 0.75, 0.25),
                Vec3::new(0.0, -0.375, 0.0),
                [0.24, 0.28, 0.62],
            )),
        }
    }

    /// Local-space attachment / hand-grip socket offset relative to this bone's pivot
    /// in Minecraft block units (`16 px = 1.0 blk`).
    ///
    /// - `RightArm` / `LeftArm`: arm box spans `y = +0.125` (shoulder top) down to `y = -0.625`
    ///   (fingertips, 12 px total); grip sits at `(0.0, -0.5625, 0.0625)` (1 px above fingertips,
    ///   1 px forward into the palm).
    /// - `RightLeg` / `LeftLeg`: distal foot sole at `(0.0, -0.75, 0.0)`.
    /// - `Head`: head center `(0.0, 0.25, 0.0)`; `Body`: torso center `(0.0, 0.375, 0.0)`; `Root`: `Vec3::ZERO`.
    pub fn hand_socket_local_offset(self) -> Vec3 {
        match self {
            Self::Root => Vec3::ZERO,
            Self::Body => Vec3::new(0.0, 0.375, 0.0),
            Self::Head => Vec3::new(0.0, 0.25, 0.0),
            Self::RightArm | Self::LeftArm => Vec3::new(0.0, -0.5625, 0.0625),
            Self::RightLeg | Self::LeftLeg => Vec3::new(0.0, -0.75, 0.0),
        }
    }
}

/// Visual color theme for a humanoid actor rig (shirt, pants, hair, skin).
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct RigPalette {
    pub skin: [f32; 3],
    pub hair: [f32; 3],
    pub shirt: [f32; 3],
    pub pants: [f32; 3],
}

impl Default for RigPalette {
    fn default() -> Self {
        Self::steve()
    }
}

impl RigPalette {
    pub fn steve() -> Self {
        Self {
            skin: [0.84, 0.65, 0.50],
            hair: [0.24, 0.16, 0.10],
            shirt: [0.14, 0.62, 0.70],
            pants: [0.24, 0.28, 0.62],
        }
    }

    pub fn guardian() -> Self {
        Self {
            skin: [0.78, 0.62, 0.48],
            hair: [0.16, 0.14, 0.16],
            shirt: [0.68, 0.22, 0.24],
            pants: [0.22, 0.24, 0.28],
        }
    }

    pub fn color_for_bone(self, bone: BoneId) -> [f32; 3] {
        match bone {
            BoneId::Body => self.shirt,
            BoneId::Head => self.skin,
            BoneId::RightArm | BoneId::LeftArm => [
                self.skin[0] * 0.95,
                self.skin[1] * 0.92,
                self.skin[2] * 0.92,
            ],
            BoneId::RightLeg | BoneId::LeftLeg => self.pants,
            BoneId::Root => [1.0, 1.0, 1.0],
        }
    }
}

fn default_true() -> bool {
    true
}

fn default_skin_name() -> String {
    "steve".to_string()
}

/// Equipment slot on a rigged humanoid Minecraft actor (4 armor slots + main/off hand).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ActorEquipmentSlot {
    Head,
    Chest,
    Legs,
    Feet,
    MainHand,
    OffHand,
}

impl ActorEquipmentSlot {
    pub const ALL: [Self; 6] = [
        Self::Head,
        Self::Chest,
        Self::Legs,
        Self::Feet,
        Self::MainHand,
        Self::OffHand,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Head => "Head",
            Self::Chest => "Chest",
            Self::Legs => "Legs",
            Self::Feet => "Feet",
            Self::MainHand => "Main Hand",
            Self::OffHand => "Off Hand",
        }
    }

    /// Infers the natural equipment slot for a Minecraft item ID (accepting optional
    /// `"minecraft:"` or custom namespaces). Returns `None` for non-equipment items/blocks.
    pub fn infer_from_item_id(item_id: &str) -> Option<Self> {
        let normalized = item_id.trim().to_ascii_lowercase();
        let path = normalized
            .rsplit_once(':')
            .map(|(_, p)| p)
            .unwrap_or(normalized.as_str());
        if path.is_empty() {
            return None;
        }

        if path.ends_with("_helmet")
            || path == "turtle_helmet"
            || path == "carved_pumpkin"
            || path.ends_with("_skull")
            || (path.ends_with("_head") && path != "piston_head")
        {
            return Some(Self::Head);
        }

        if path.ends_with("_chestplate") || path == "elytra" || path == "leather_tunic" {
            return Some(Self::Chest);
        }

        if path.ends_with("_leggings") {
            return Some(Self::Legs);
        }

        if path.ends_with("_boots") {
            return Some(Self::Feet);
        }

        if path == "shield" || path.ends_with("_shield") || path == "totem_of_undying" {
            return Some(Self::OffHand);
        }

        if path.ends_with("_sword")
            || path.ends_with("_axe")
            || path.ends_with("_pickaxe")
            || path.ends_with("_shovel")
            || path.ends_with("_hoe")
            || path.ends_with("_spear")
            || path == "torch"
            || path.ends_with("_torch")
            || path == "lantern"
            || (path.ends_with("_lantern") && path != "sea_lantern" && path != "jack_o_lantern")
            || path.ends_with("_bucket")
            || path.ends_with("_potion")
            || path.ends_with("_candle")
            || path.ends_with("_banner")
            || matches!(
                path,
                "bow"
                    | "crossbow"
                    | "trident"
                    | "mace"
                    | "fishing_rod"
                    | "carrot_on_a_stick"
                    | "warped_fungus_on_a_stick"
                    | "flint_and_steel"
                    | "shears"
                    | "brush"
                    | "spyglass"
                    | "goat_horn"
                    | "compass"
                    | "recovery_compass"
                    | "clock"
                    | "lead"
                    | "name_tag"
                    | "stick"
                    | "blaze_rod"
                    | "breeze_rod"
                    | "bone"
                    | "feather"
                    | "book"
                    | "writable_book"
                    | "written_book"
                    | "map"
                    | "filled_map"
                    | "ender_pearl"
                    | "ender_eye"
                    | "fire_charge"
                    | "wind_charge"
                    | "snowball"
                    | "egg"
                    | "experience_bottle"
                    | "potion"
                    | "bucket"
            )
        {
            return Some(Self::MainHand);
        }

        None
    }
}

/// Worn armor and held hand items attached to a rigged [`RigTrack`] actor.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ActorEquipment {
    #[serde(default)]
    pub head: Option<String>,
    #[serde(default)]
    pub chest: Option<String>,
    #[serde(default)]
    pub legs: Option<String>,
    #[serde(default)]
    pub feet: Option<String>,
    #[serde(default)]
    pub main_hand: Option<String>,
    #[serde(default)]
    pub off_hand: Option<String>,
}

impl ActorEquipment {
    pub fn get(&self, slot: ActorEquipmentSlot) -> Option<&str> {
        let val = match slot {
            ActorEquipmentSlot::Head => &self.head,
            ActorEquipmentSlot::Chest => &self.chest,
            ActorEquipmentSlot::Legs => &self.legs,
            ActorEquipmentSlot::Feet => &self.feet,
            ActorEquipmentSlot::MainHand => &self.main_hand,
            ActorEquipmentSlot::OffHand => &self.off_hand,
        };
        val.as_deref().map(str::trim).filter(|s| !s.is_empty())
    }

    pub fn set(&mut self, slot: ActorEquipmentSlot, item_id: Option<String>) {
        let normalized = item_id.and_then(|s| {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_string())
            }
        });
        match slot {
            ActorEquipmentSlot::Head => self.head = normalized,
            ActorEquipmentSlot::Chest => self.chest = normalized,
            ActorEquipmentSlot::Legs => self.legs = normalized,
            ActorEquipmentSlot::Feet => self.feet = normalized,
            ActorEquipmentSlot::MainHand => self.main_hand = normalized,
            ActorEquipmentSlot::OffHand => self.off_hand = normalized,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.count() == 0
    }

    pub fn count(&self) -> usize {
        ActorEquipmentSlot::ALL
            .into_iter()
            .filter(|slot| self.get(*slot).is_some())
            .count()
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }
}

fn default_nla_speed() -> f32 {
    1.0
}

fn default_nla_weight() -> f32 {
    1.0
}

fn smoothstep01(u: f32) -> f32 {
    let x = u.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// A non-destructive Non-Linear Animation (NLA) clip strip placed on a [`RigTrack`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NlaStrip {
    pub id: u64,
    pub clip_id: String,
    pub start_s: f32,
    pub duration_s: f32,
    #[serde(default)]
    pub trim_in_s: f32,
    #[serde(default = "default_nla_speed")]
    pub speed: f32,
    #[serde(default)]
    pub repeat: bool,
    #[serde(default)]
    pub blend_in_s: f32,
    #[serde(default)]
    pub blend_out_s: f32,
    #[serde(default = "default_nla_weight")]
    pub weight: f32,
    #[serde(default)]
    pub mask: BoneMask,
    #[serde(default)]
    pub muted: bool,
}

impl Default for NlaStrip {
    fn default() -> Self {
        Self {
            id: 0,
            clip_id: String::new(),
            start_s: 0.0,
            duration_s: 1.0,
            trim_in_s: 0.0,
            speed: 1.0,
            repeat: false,
            blend_in_s: 0.0,
            blend_out_s: 0.0,
            weight: 1.0,
            mask: BoneMask::FullBody,
            muted: false,
        }
    }
}

impl NlaStrip {
    /// Returns the effective strip blend weight in `[0.0, 1.0]` at scene time `time_s`,
    /// smoothly ramping across `blend_in_s` and `blend_out_s`. Returns `0.0` outside
    /// `[start_s, start_s + duration_s]` or when muted.
    pub fn weight_at(&self, time_s: f32) -> f32 {
        if self.muted
            || !time_s.is_finite()
            || !self.duration_s.is_finite()
            || self.duration_s <= 0.0
            || self.weight <= 0.0
        {
            return 0.0;
        }
        let end_s = self.start_s + self.duration_s;
        if time_s < self.start_s || time_s > end_s {
            return 0.0;
        }
        let local = time_s - self.start_s;
        let remain = end_s - time_s;
        let fade_in = if self.blend_in_s > 1e-5 && local < self.blend_in_s {
            smoothstep01(local / self.blend_in_s)
        } else {
            1.0
        };
        let fade_out = if self.blend_out_s > 1e-5 && remain < self.blend_out_s {
            smoothstep01(remain / self.blend_out_s)
        } else {
            1.0
        };
        (self.weight * fade_in * fade_out).clamp(0.0, 1.0)
    }

    /// Maps scene time `time_s` into local clip playback time, honoring `trim_in_s`, `speed`,
    /// and `repeat`.
    pub fn sample_local_time(&self, time_s: f32, clip_duration: f32) -> f32 {
        if !clip_duration.is_finite() || clip_duration <= 1e-6 {
            return 0.0;
        }
        let elapsed = (time_s - self.start_s).max(0.0);
        let raw = self.trim_in_s.max(0.0) + elapsed * self.speed.max(0.0);
        if self.repeat {
            raw.rem_euclid(clip_duration)
        } else {
            raw.clamp(0.0, clip_duration)
        }
    }
}

/// Keyframed actor rig (root translation, bone rotations, bendable limbs, 2-Bone IK, skin, equipment & NLA strips).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RigTrack {
    pub name: String,
    #[serde(default = "default_skin_name")]
    pub skin_name: String,
    #[serde(default)]
    pub palette: RigPalette,
    #[serde(default = "default_true")]
    pub bendable_limbs: bool,
    pub root_position: Vec3Track,
    pub bone_rotations_deg: BTreeMap<BoneId, Vec3Track>,
    #[serde(default)]
    pub limb_bends_deg: BTreeMap<BoneId, Channel>,
    #[serde(default)]
    pub ik_enabled: BTreeMap<BoneId, bool>,
    #[serde(default)]
    pub ik_targets: BTreeMap<BoneId, Vec3Track>,
    #[serde(default)]
    pub equipment: ActorEquipment,
    #[serde(default)]
    pub nla_strips: Vec<NlaStrip>,
    #[serde(default = "default_true")]
    pub override_additive: bool,
}

impl Default for RigTrack {
    fn default() -> Self {
        Self {
            name: String::new(),
            skin_name: default_skin_name(),
            palette: RigPalette::default(),
            bendable_limbs: true,
            root_position: Vec3Track::default(),
            bone_rotations_deg: BTreeMap::new(),
            limb_bends_deg: BTreeMap::new(),
            ik_enabled: BTreeMap::new(),
            ik_targets: BTreeMap::new(),
            equipment: ActorEquipment::default(),
            nla_strips: Vec::new(),
            override_additive: true,
        }
    }
}

/// A posed mesh box belonging to an actor (supports bendable upper/lower limbs & skin overlays).
#[derive(Clone, Debug)]
pub struct EvaluatedMeshPart {
    pub bone: BoneId,
    pub skin_part: SkinPart,
    /// Center-aligned world transform of this box.
    pub world_matrix: Mat4,
    /// Box dimensions `(width, height, depth)` in Minecraft blocks.
    pub size: Vec3,
    /// Fallback tint color when rendering without a skin atlas (e.g., standalone `studio-editor`).
    pub fallback_color: [f32; 3],
    pub is_overlay: bool,
}

/// Evaluated world-space transform for each bone in a rig (including optional elbow/knee & IK).
#[derive(Clone, Debug)]
pub struct EvaluatedBone {
    pub id: BoneId,
    pub world_matrix: Mat4,
    pub world_pivot: Vec3,
    pub parent_pivot: Option<Vec3>,
    pub mid_joint: Option<Vec3>,
    pub end_effector: Option<Vec3>,
    pub local_rotation_deg: Vec3,
    /// Distal segment world transform (origin at elbow/knee) when bendable limbs or 2-bone IK are active.
    pub lower_world_matrix: Option<Mat4>,
}

impl EvaluatedBone {
    /// World-space transform at this bone's hand/attachment socket, preserving rotation & scale
    /// with origin translated to the socket. Follows elbow/knee bends and 2-bone IK on limbs.
    pub fn hand_socket_world_matrix(&self) -> Mat4 {
        if let Some(lower) = self.lower_world_matrix
            && lower.is_finite()
            && lower.determinant().abs() > 1e-6
        {
            let distal_offset = match self.id {
                BoneId::RightArm | BoneId::LeftArm => Vec3::new(0.0, -0.3125, 0.0625),
                BoneId::RightLeg | BoneId::LeftLeg => Vec3::new(0.0, -0.375, 0.0),
                _ => Vec3::ZERO,
            };
            return lower * Mat4::from_translation(distal_offset);
        }
        self.world_matrix * Mat4::from_translation(self.id.hand_socket_local_offset())
    }

    /// World-space position of this bone's hand/attachment socket.
    pub fn hand_socket_world_pos(&self) -> Vec3 {
        self.hand_socket_world_matrix().transform_point3(Vec3::ZERO)
    }
}

impl RigTrack {
    pub fn bone_rotation_at(&self, bone: BoneId, t: f64) -> Vec3 {
        self.bone_rotations_deg
            .get(&bone)
            .map(|tr| tr.sample(t, Vec3::ZERO))
            .unwrap_or(Vec3::ZERO)
    }

    pub fn set_bone_rotation(
        &mut self,
        bone: BoneId,
        time: f64,
        rot_deg: Vec3,
        interp: Interpolation,
    ) {
        self.bone_rotations_deg
            .entry(bone)
            .or_default()
            .set_key(time, rot_deg, interp);
    }

    pub fn limb_bend_at(&self, bone: BoneId, t: f64) -> f32 {
        self.limb_bends_deg
            .get(&bone)
            .map(|ch| ch.sample(t, 0.0))
            .unwrap_or(0.0)
    }

    pub fn set_limb_bend(&mut self, bone: BoneId, time: f64, deg: f32, interp: Interpolation) {
        self.limb_bends_deg
            .entry(bone)
            .or_default()
            .set_key(time, deg.clamp(-135.0, 135.0), interp);
    }

    pub fn is_ik_enabled(&self, bone: BoneId) -> bool {
        bone.is_limb() && self.ik_enabled.get(&bone).copied().unwrap_or(false)
    }

    pub fn ik_target_at(&self, bone: BoneId, t: f64) -> Vec3 {
        if let Some(tr) = self.ik_targets.get(&bone)
            && (!tr.x.keys.is_empty() || !tr.y.keys.is_empty() || !tr.z.keys.is_empty())
        {
            return tr.sample(t, Vec3::ZERO);
        }
        // Fallback: current FK hand/foot position
        let (_, bones) = self.evaluate_full_fk(t);
        bones
            .iter()
            .find(|b| b.id == bone)
            .and_then(|b| b.end_effector)
            .unwrap_or(Vec3::new(0.0, 1.0, 0.5))
    }

    pub fn set_ik_target(&mut self, bone: BoneId, time: f64, target: Vec3, interp: Interpolation) {
        self.ik_targets
            .entry(bone)
            .or_default()
            .set_key(time, target, interp);
    }

    pub fn set_ik_enabled(&mut self, bone: BoneId, enabled: bool, t: f64, interp: Interpolation) {
        if !bone.is_limb() {
            return;
        }
        if enabled && !self.is_ik_enabled(bone) {
            // Seed the IK target smoothly at the limb's current FK end-effector position!
            let current_end = self.ik_target_at(bone, t);
            self.set_ik_target(bone, t, current_end, interp);
        }
        self.ik_enabled.insert(bone, enabled);
    }

    pub fn next_nla_strip_id(&self) -> u64 {
        self.nla_strips.iter().map(|s| s.id).max().unwrap_or(0) + 1
    }

    pub fn add_nla_strip(&mut self, mut strip: NlaStrip) -> u64 {
        if strip.id == 0 || self.nla_strips.iter().any(|s| s.id == strip.id) {
            strip.id = self.next_nla_strip_id();
        }
        let id = strip.id;
        self.nla_strips.push(strip);
        id
    }

    /// Evaluates forward kinematics (FK) + active 2-Bone IK + bendable limb meshes at time `t`.
    pub fn evaluate_full(&self, t: f64) -> (Vec<EvaluatedMeshPart>, Vec<EvaluatedBone>) {
        let (fk_meshes, bones) = self.evaluate_full_fk(t);
        self.apply_bendable_limbs(t, fk_meshes, bones, true)
    }

    /// Evaluates this rig at `time_s` by blending active [`Self::nla_strips`] via `Quat::slerp`
    /// with per-strip [`BoneMask`] filtering, then layering scene keyframes according to
    /// [`Self::override_additive`].
    pub fn evaluate_full_with_clips(
        &self,
        time_s: f32,
        clips: &AnimationClipLibrary,
    ) -> (Vec<EvaluatedMeshPart>, Vec<EvaluatedBone>) {
        let t_f64 = f64::from(time_s);
        if self.nla_strips.is_empty() {
            return self.evaluate_full(t_f64);
        }

        // Collect active strips that resolve to a clip in `clips` with positive weight.
        let mut active_strips: Vec<(&NlaStrip, &AnimationClip, f32, f32)> = Vec::new();
        for strip in &self.nla_strips {
            let w = strip.weight_at(time_s);
            if w <= 1e-5 {
                continue;
            }
            if let Some(clip) = clips.find(&strip.clip_id) {
                let local_t = strip.sample_local_time(time_s, clip.duration_s);
                active_strips.push((strip, clip, w, local_t));
            }
        }
        if active_strips.is_empty() {
            return self.evaluate_full(t_f64);
        }

        // Blend root offset from strips that cover `BoneId::Root`.
        let mut root_offset = Vec3::ZERO;
        let mut root_cov = 0.0f32;
        for &(strip, clip, w, local_t) in &active_strips {
            if !strip.mask.allows_bone(BoneId::Root) {
                continue;
            }
            let off = clip.sample_root_offset(local_t);
            if root_cov <= 1e-5 {
                root_offset = off;
                root_cov = w;
            } else if root_cov + w <= 1.0 {
                let alpha = w / (root_cov + w);
                root_offset = root_offset.lerp(off, alpha);
                root_cov += w;
            } else {
                root_offset = root_offset.lerp(off, w.clamp(0.0, 1.0));
                root_cov = 1.0;
            }
        }
        let final_root_offset = if root_cov > 1e-5 && root_cov < 1.0 - 1e-5 {
            Vec3::ZERO.lerp(root_offset, root_cov)
        } else if root_cov > 1e-5 {
            root_offset
        } else {
            Vec3::ZERO
        };
        let final_root_pos = self.root_position.sample(t_f64, Vec3::ZERO) + final_root_offset;

        // Blend per-bone rotations using `Quat::slerp`, respecting each strip's `BoneMask`,
        // then apply the scene override/additive layer.
        let mut bone_rots = BTreeMap::new();
        for bone in BoneId::ALL {
            let mut nla_q = Quat::IDENTITY;
            let mut nla_cov = 0.0f32;
            for &(strip, clip, w, local_t) in &active_strips {
                if !strip.mask.allows_bone(bone) {
                    continue;
                }
                let q_i = euler_deg_to_quat(clip.sample_humanoid_bone_rot(bone, local_t));
                if nla_cov <= 1e-5 {
                    nla_q = q_i;
                    nla_cov = w;
                } else if nla_cov + w <= 1.0 {
                    let alpha = w / (nla_cov + w);
                    nla_q = nla_q.slerp(q_i, alpha);
                    nla_cov += w;
                } else {
                    nla_q = nla_q.slerp(q_i, w.clamp(0.0, 1.0));
                    nla_cov = 1.0;
                }
            }

            let has_scene_keys = self
                .bone_rotations_deg
                .get(&bone)
                .is_some_and(|tr| !tr.is_empty());
            let scene_rot_deg = self.bone_rotation_at(bone, t_f64);

            let final_rot_deg = if nla_cov > 1e-5 {
                let blended_nla_q = if nla_cov < 1.0 - 1e-5 {
                    Quat::IDENTITY.slerp(nla_q, nla_cov)
                } else {
                    nla_q
                };
                if self.override_additive {
                    if has_scene_keys {
                        let combined = (blended_nla_q * euler_deg_to_quat(scene_rot_deg)).normalize();
                        quat_to_euler_deg(combined)
                    } else {
                        quat_to_euler_deg(blended_nla_q)
                    }
                } else if has_scene_keys {
                    scene_rot_deg
                } else {
                    quat_to_euler_deg(blended_nla_q)
                }
            } else {
                scene_rot_deg
            };
            bone_rots.insert(bone, final_rot_deg);
        }

        let (fk_meshes, bones) = self.evaluate_fk_from_pose(final_root_pos, &bone_rots);
        self.apply_bendable_limbs(t_f64, fk_meshes, bones, true)
    }

    /// Evaluates bone world transforms at `time_s` using NLA strips from `clips` plus the override layer.
    pub fn evaluate_bones_with_clips(
        &self,
        time_s: f32,
        clips: &AnimationClipLibrary,
    ) -> Vec<EvaluatedBone> {
        self.evaluate_full_with_clips(time_s, clips).1
    }

    /// Evaluates posed mesh parts at `time_s` using NLA strips from `clips` plus the override layer.
    pub fn evaluate_mesh_parts_with_clips(
        &self,
        time_s: f32,
        clips: &AnimationClipLibrary,
    ) -> Vec<EvaluatedMeshPart> {
        self.evaluate_full_with_clips(time_s, clips).0
    }

    /// Poses this rig directly from blended clip rotations (`clip_rot_deg`) and `root_offset`,
    /// returning `(EvaluatedBone, EvaluatedMeshPart)` for live preview in Clip Studio and
    /// [`ActorAnimController`].
    pub fn evaluate_from_clip_pose(
        &self,
        clip_rot_deg: &BTreeMap<BoneId, Vec3>,
        root_offset: Vec3,
    ) -> (Vec<EvaluatedBone>, Vec<EvaluatedMeshPart>) {
        let base_root = self.root_position.sample(0.0, Vec3::ZERO);
        let (fk_meshes, bones) = self.evaluate_fk_from_pose(base_root + root_offset, clip_rot_deg);
        let (meshes, bones) = self.apply_bendable_limbs(0.0, fk_meshes, bones, false);
        (bones, meshes)
    }

    fn apply_bendable_limbs(
        &self,
        t: f64,
        fk_meshes: Vec<EvaluatedMeshPart>,
        mut bones: Vec<EvaluatedBone>,
        use_scene_bends_and_ik: bool,
    ) -> (Vec<EvaluatedMeshPart>, Vec<EvaluatedBone>) {
        if !self.bendable_limbs {
            return (fk_meshes, bones);
        }

        let body_mat = bones
            .iter()
            .find(|b| b.id == BoneId::Body)
            .map(|b| b.world_matrix)
            .unwrap_or(Mat4::IDENTITY);
        let body_forward = body_mat.transform_vector3(Vec3::Z).normalize_or_zero();
        let body_right = body_mat.transform_vector3(Vec3::X).normalize_or_zero();

        let mut meshes = Vec::with_capacity(fk_meshes.len() + 8);
        // Keep non-limb meshes from FK (Head, HeadOverlay, Torso, TorsoOverlay)
        for m in fk_meshes {
            if !m.bone.is_limb() {
                meshes.push(m);
            }
        }

        // Build each limb as bendable Upper + Lower segments (using 2-Bone IK if enabled, else FK+bend)
        let seg_len = 0.375f32; // 6 px upper + 6 px lower = 12 px Minecraft limb
        let seg_size = Vec3::new(0.25, seg_len, 0.25);

        for bone in &mut bones {
            if !bone.id.is_limb() {
                continue;
            }
            let (upper_part, lower_part) = match bone.id {
                BoneId::RightArm => (SkinPart::RightArmUpper, SkinPart::RightArmLower),
                BoneId::LeftArm => (SkinPart::LeftArmUpper, SkinPart::LeftArmLower),
                BoneId::RightLeg => (SkinPart::RightLegUpper, SkinPart::RightLegLower),
                BoneId::LeftLeg => (SkinPart::LeftLegUpper, SkinPart::LeftLegLower),
                _ => continue,
            };
            let is_arm = matches!(bone.id, BoneId::RightArm | BoneId::LeftArm);
            let fallback_color = self.palette.color_for_bone(bone.id);

            let (upper_mat, lower_mat, mid_joint, end_effector) =
                if use_scene_bends_and_ik && self.is_ik_enabled(bone.id) {
                    let root = bone.world_pivot;
                    let target = self
                        .ik_targets
                        .get(&bone.id)
                        .map(|tr| tr.sample(t, root + Vec3::new(0.0, -0.6, 0.3)))
                        .unwrap_or(root + Vec3::new(0.0, -0.6, 0.3));
                    // Natural Minecraft pole vector: elbows bend backward (-Z), knees bend forward (+Z)
                    let pole_dir = if is_arm { -body_forward } else { body_forward };
                    let pole = root + pole_dir * 1.5 + Vec3::new(0.0, -0.25, 0.0);
                    let ik = solve_two_bone_ik(root, target, pole, seg_len, seg_len);
                    let upper_m = align_limb_segment(root, ik.upper_dir, body_right);
                    let lower_m = align_limb_segment(ik.mid_joint, ik.lower_dir, body_right);
                    (upper_m, lower_m, ik.mid_joint, ik.end_effector)
                } else {
                    // FK upper segment + elbow/knee bend around local X axis
                    let bend_deg = if use_scene_bends_and_ik {
                        self.limb_bend_at(bone.id, t)
                    } else {
                        0.0
                    };
                    let upper_origin = if is_arm {
                        Vec3::new(0.0, 0.125, 0.0)
                    } else {
                        Vec3::ZERO
                    };
                    let upper_root_mat = bone.world_matrix * Mat4::from_translation(upper_origin);
                    let elbow_local = Vec3::new(0.0, -seg_len, 0.0);
                    let bend_q = Quat::from_rotation_x(bend_deg.to_radians());
                    let lower_root_mat = upper_root_mat
                        * Mat4::from_translation(elbow_local)
                        * Mat4::from_quat(bend_q);
                    let mid = upper_root_mat.transform_point3(elbow_local);
                    let end = lower_root_mat.transform_point3(Vec3::new(0.0, -seg_len, 0.0));
                    (upper_root_mat, lower_root_mat, mid, end)
                };

            bone.mid_joint = Some(mid_joint);
            bone.end_effector = Some(end_effector);
            bone.lower_world_matrix = Some(lower_mat);

            meshes.push(EvaluatedMeshPart {
                bone: bone.id,
                skin_part: upper_part,
                world_matrix: upper_mat
                    * Mat4::from_translation(Vec3::new(0.0, -seg_len * 0.5, 0.0)),
                size: seg_size,
                fallback_color,
                is_overlay: false,
            });
            meshes.push(EvaluatedMeshPart {
                bone: bone.id,
                skin_part: lower_part,
                world_matrix: lower_mat
                    * Mat4::from_translation(Vec3::new(0.0, -seg_len * 0.5, 0.0)),
                size: seg_size,
                fallback_color,
                is_overlay: false,
            });
        }

        (meshes, bones)
    }

    fn evaluate_full_fk(&self, t: f64) -> (Vec<EvaluatedMeshPart>, Vec<EvaluatedBone>) {
        let root_pos = self.root_position.sample(t, Vec3::ZERO);
        let mut rots = BTreeMap::new();
        for bone in BoneId::ALL {
            rots.insert(bone, self.bone_rotation_at(bone, t));
        }
        self.evaluate_fk_from_pose(root_pos, &rots)
    }

    fn evaluate_fk_from_pose(
        &self,
        root_pos: Vec3,
        bone_rots_deg: &BTreeMap<BoneId, Vec3>,
    ) -> (Vec<EvaluatedMeshPart>, Vec<EvaluatedBone>) {
        let mut world_by_bone: BTreeMap<BoneId, Mat4> = BTreeMap::new();
        let mut bones = Vec::with_capacity(BoneId::ALL.len());
        let mut meshes = Vec::with_capacity(10);

        for bone in BoneId::ALL {
            let rot_deg = bone_rots_deg.get(&bone).copied().unwrap_or(Vec3::ZERO);
            let rot = Quat::from_euler(
                glam::EulerRot::YXZ,
                rot_deg.y.to_radians(),
                rot_deg.x.to_radians(),
                rot_deg.z.to_radians(),
            );
            let translation = if bone == BoneId::Root {
                root_pos
            } else {
                bone.pivot_offset()
            };
            let local = Mat4::from_rotation_translation(rot, translation);
            let parent_mat = bone
                .parent()
                .and_then(|p| world_by_bone.get(&p).copied())
                .unwrap_or(Mat4::IDENTITY);
            let world = parent_mat * local;
            let world_pivot = world.transform_point3(Vec3::ZERO);
            let parent_pivot = bone
                .parent()
                .and_then(|p| world_by_bone.get(&p))
                .map(|m| m.transform_point3(Vec3::ZERO));
            let end_effector = if bone.is_limb() {
                Some(world.transform_point3(Vec3::new(0.0, -0.75, 0.0)))
            } else {
                None
            };
            world_by_bone.insert(bone, world);

            bones.push(EvaluatedBone {
                id: bone,
                world_matrix: world,
                world_pivot,
                parent_pivot,
                mid_joint: None,
                end_effector,
                local_rotation_deg: rot_deg,
                lower_world_matrix: None,
            });

            if let Some((size, center, _)) = bone.box_geometry() {
                let skin_part = match bone {
                    BoneId::Head => SkinPart::Head,
                    BoneId::Body => SkinPart::Torso,
                    BoneId::RightArm => SkinPart::RightArmFull,
                    BoneId::LeftArm => SkinPart::LeftArmFull,
                    BoneId::RightLeg => SkinPart::RightLegFull,
                    BoneId::LeftLeg => SkinPart::LeftLegFull,
                    BoneId::Root => continue,
                };
                let fallback_color = self.palette.color_for_bone(bone);
                let center_mat = world * Mat4::from_translation(center);
                meshes.push(EvaluatedMeshPart {
                    bone,
                    skin_part,
                    world_matrix: center_mat,
                    size,
                    fallback_color,
                    is_overlay: false,
                });
                // Second skin layer (hat / jacket) inflated slightly like vanilla Minecraft!
                if bone == BoneId::Head {
                    meshes.push(EvaluatedMeshPart {
                        bone,
                        skin_part: SkinPart::HeadOverlay,
                        world_matrix: center_mat,
                        size: size + Vec3::splat(0.0625),
                        fallback_color: self.palette.hair,
                        is_overlay: true,
                    });
                }
            }
        }
        (meshes, bones)
    }

    /// Evaluates bone transforms at continuous time `t`.
    pub fn evaluate(&self, t: f64) -> Vec<EvaluatedBone> {
        self.evaluate_full(t).1
    }
}

/// Builds a world transform whose `-Y` axis points along `limb_dir` from `origin`.
fn align_limb_segment(origin: Vec3, limb_dir: Vec3, hint_right: Vec3) -> Mat4 {
    let y_axis = -limb_dir.normalize_or_zero();
    let mut x_axis = hint_right - y_axis * hint_right.dot(y_axis);
    if x_axis.length_squared() < 1e-5 {
        let fallback = if y_axis.x.abs() < 0.9 { Vec3::X } else { Vec3::Z };
        x_axis = fallback - y_axis * fallback.dot(y_axis);
    }
    x_axis = x_axis.normalize();
    let z_axis = x_axis.cross(y_axis).normalize_or_zero();
    let x_axis = y_axis.cross(z_axis).normalize_or_zero();
    Mat4::from_cols(
        x_axis.extend(0.0),
        y_axis.extend(0.0),
        z_axis.extend(0.0),
        origin.extend(1.0),
    )
}

/// Branching dialogue choice inside an interactive narrative experience.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DialogueChoice {
    pub text: String,
    /// Index of the next dialogue node, or `None` to end dialogue.
    pub next_node: Option<usize>,
    /// Optional action tag (e.g., `"play_cutscene"`, `"set_night"`, `"set_day"`).
    pub action: Option<String>,
}

/// A single dialogue node spoken by an NPC.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DialogueNode {
    pub speaker: String,
    pub text: String,
    pub choices: Vec<DialogueChoice>,
}

/// Spatial trigger box in the world that activates narrative dialogues or cutscenes.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct NarrativeTrigger {
    pub name: String,
    pub center: Vec3,
    pub size: Vec3,
    pub dialogue: Vec<DialogueNode>,
}

impl NarrativeTrigger {
    pub fn contains(&self, point: Vec3) -> bool {
        let half = self.size * 0.5;
        let d = (point - self.center).abs();
        d.x <= half.x && d.y <= half.y && d.z <= half.z
    }

    pub fn demo() -> Self {
        Self {
            name: "Archway_Encounter_Zone".to_string(),
            center: Vec3::new(0.8, 1.0, -0.4),
            size: Vec3::new(2.6, 2.2, 2.6),
            dialogue: vec![
                DialogueNode {
                    speaker: "NPC_Guardian_02".to_string(),
                    text: "Bienvenido al patio del motor. ¿Quieres ver la escena cinematográfica con cámara de director o explorar el escenario libremente?".to_string(),
                    choices: vec![
                        DialogueChoice {
                            text: "🎬 Activar Cinemática (Director Cam)".to_string(),
                            next_node: Some(1),
                            action: Some("play_cutscene".to_string()),
                        },
                        DialogueChoice {
                            text: "🌙 Cambiar a Atardecer dramático".to_string(),
                            next_node: Some(2),
                            action: Some("set_sunset".to_string()),
                        },
                        DialogueChoice {
                            text: "Seguir editando libremente".to_string(),
                            next_node: None,
                            action: None,
                        },
                    ],
                },
                DialogueNode {
                    speaker: "NPC_Guardian_02".to_string(),
                    text: "¡Cámara de director en marcha! Puedes ajustar las curvas F-Curve en tiempo real mientras se reproduce.".to_string(),
                    choices: vec![DialogueChoice {
                        text: "Cerrar diálogo".to_string(),
                        next_node: None,
                        action: None,
                    }],
                },
                DialogueNode {
                    speaker: "NPC_Guardian_02".to_string(),
                    text: "Atardecer aplicado en el cielo real de Minecraft 26.3. Las linternas y el glowstone destacan mucho más ahora.".to_string(),
                    choices: vec![DialogueChoice {
                        text: "☀ Volver al mediodía".to_string(),
                        next_node: None,
                        action: Some("set_day".to_string()),
                    }, DialogueChoice {
                        text: "Dejar atardecer".to_string(),
                        next_node: None,
                        action: None,
                    }],
                },
            ],
        }
    }
}

/// One persisted live voxel block edit saved as a lightweight delta inside `.mcstudio.json`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VoxelBlockPatch {
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub block_id: String,
}

/// Logical audio mixer bus for grouping timeline tracks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AudioBus {
    #[default]
    Sfx,
    Dialogue,
    Music,
    Ambience,
}

impl AudioBus {
    pub const ALL: [Self; 4] = [Self::Sfx, Self::Dialogue, Self::Music, Self::Ambience];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Sfx => "SFX",
            Self::Dialogue => "Dialogue",
            Self::Music => "Music",
            Self::Ambience => "Ambience",
        }
    }

    pub const fn short_tag(self) -> &'static str {
        match self {
            Self::Sfx => "SFX",
            Self::Dialogue => "VO",
            Self::Music => "MUS",
            Self::Ambience => "AMB",
        }
    }

    pub const fn accent_rgb(self) -> [u8; 3] {
        match self {
            Self::Sfx => [72, 168, 224],
            Self::Dialogue => [224, 174, 72],
            Self::Music => [166, 118, 232],
            Self::Ambience => [86, 186, 134],
        }
    }
}

/// Polymorphic, modular audio source referenced by timeline clips and SFX override bindings.
///
/// Legal compliance guarantee: `MinecraftEvent` stores ONLY a logical Mojang event ID
/// (e.g. `"minecraft:block.deepslate.break"`), never audio bytes or copied `.ogg` files.
/// At runtime the host resolves it locally from the user's legally prepared Minecraft resources.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AudioSource {
    /// Creator-owned audio file on disk (`.wav`, `.ogg`, `.mp3`, `.flac`).
    CustomFile { path: String },
    /// Legal Minecraft sound event resolved at runtime from the user's local Minecraft build.
    MinecraftEvent {
        event_id: String,
        #[serde(default)]
        variant_seed: u64,
    },
    /// Built-in procedural placeholder synthesizer cue (key from `StudioSfx`).
    StudioSfx { key: String },
}

impl AudioSource {
    /// Stable cache key shared across PCM decoding and waveform peak lookup.
    pub fn cache_key(&self) -> String {
        match self {
            Self::CustomFile { path } => format!("file:{path}"),
            Self::MinecraftEvent {
                event_id,
                variant_seed,
            } => format!("mc:{}#{}", Self::normalize_mc_id(event_id), variant_seed),
            Self::StudioSfx { key } => format!("sfx:{}", key.trim().to_ascii_lowercase()),
        }
    }

    pub fn normalize_mc_id(event_id: &str) -> String {
        let trimmed = event_id.trim();
        if trimmed.is_empty() {
            String::new()
        } else if trimmed.contains(':') {
            trimmed.to_owned()
        } else {
            format!("minecraft:{trimmed}")
        }
    }

    pub fn display_label(&self) -> String {
        match self {
            Self::CustomFile { path } => std::path::Path::new(path)
                .file_name()
                .and_then(|s| s.to_str())
                .filter(|s| !s.is_empty())
                .unwrap_or(path)
                .to_owned(),
            Self::MinecraftEvent { event_id, .. } => event_id
                .trim()
                .strip_prefix("minecraft:")
                .unwrap_or(event_id.trim())
                .to_owned(),
            Self::StudioSfx { key } => format!("Synth: {key}"),
        }
    }

    pub const fn source_badge(&self) -> &'static str {
        match self {
            Self::CustomFile { .. } => "FILE",
            Self::MinecraftEvent { .. } => "MC",
            Self::StudioSfx { .. } => "SYNTH",
        }
    }

    pub const fn is_minecraft(&self) -> bool {
        matches!(self, Self::MinecraftEvent { .. })
    }

    pub const fn is_custom_file(&self) -> bool {
        matches!(self, Self::CustomFile { .. })
    }

    pub const fn is_studio_sfx(&self) -> bool {
        matches!(self, Self::StudioSfx { .. })
    }
}

/// An independent audio lane in the Timeline Dope Sheet (SFX, Dialogue, Music, Ambience, etc.).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AudioTrack {
    pub id: u64,
    pub name: String,
    #[serde(default)]
    pub bus: AudioBus,
    #[serde(default = "default_audio_volume")]
    pub volume: f32,
    #[serde(default)]
    pub pan: f32,
    #[serde(default)]
    pub muted: bool,
    #[serde(default)]
    pub solo: bool,
    #[serde(default)]
    pub locked: bool,
}

impl AudioTrack {
    pub fn new(id: u64, name: impl Into<String>, bus: AudioBus) -> Self {
        Self {
            id,
            name: name.into(),
            bus,
            volume: 1.0,
            pan: 0.0,
            muted: false,
            solo: false,
            locked: false,
        }
    }

    pub fn default_tracks() -> Vec<Self> {
        vec![
            Self::new(1, "SFX", AudioBus::Sfx),
            Self::new(2, "Dialogue", AudioBus::Dialogue),
            Self::new(3, "Music", AudioBus::Music),
            Self::new(4, "Ambience", AudioBus::Ambience),
        ]
    }
}

/// A modular audio clip attached to a Timeline [`AudioTrack`] (supporting custom files,
/// legal runtime Minecraft sound events, and replaceable procedural fallbacks).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AudioTrackClip {
    #[serde(default)]
    pub id: u64,
    #[serde(default = "default_audio_track_id")]
    pub track_id: u64,
    pub name: String,
    /// Legacy file path mirror for backward compatibility with older `.mcstudio.json` files.
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub source: Option<AudioSource>,
    pub start_time: f64,
    #[serde(default)]
    pub duration: Option<f64>,
    #[serde(default)]
    pub trim_in: f64,
    #[serde(default)]
    pub trim_out: f64,
    #[serde(default = "default_audio_volume")]
    pub volume: f32,
    #[serde(default = "default_audio_pitch")]
    pub pitch: f32,
    #[serde(default)]
    pub pan: f32,
    #[serde(default)]
    pub fade_in_s: f32,
    #[serde(default)]
    pub fade_out_s: f32,
    #[serde(default)]
    pub looping: bool,
    #[serde(default)]
    pub muted: bool,
    #[serde(default = "default_true")]
    pub follow_time_scale: bool,
    #[serde(default)]
    pub spatial_pos: Option<[f32; 3]>,
    #[serde(default)]
    pub attach_actor: Option<String>,
    #[serde(default = "default_attenuation_radius")]
    pub attenuation_radius: f32,
    /// Optional procedural `StudioSfx` fallback key used when a `MinecraftEvent` clip plays
    /// before the user has imported sounds from their local legal Minecraft installation.
    #[serde(default)]
    pub fallback_sfx: Option<String>,
}

impl Default for AudioTrackClip {
    fn default() -> Self {
        Self {
            id: 0,
            track_id: default_audio_track_id(),
            name: String::new(),
            path: String::new(),
            source: None,
            start_time: 0.0,
            duration: None,
            trim_in: 0.0,
            trim_out: 0.0,
            volume: 1.0,
            pitch: 1.0,
            pan: 0.0,
            fade_in_s: 0.0,
            fade_out_s: 0.0,
            looping: false,
            muted: false,
            follow_time_scale: true,
            spatial_pos: None,
            attach_actor: None,
            attenuation_radius: default_attenuation_radius(),
            fallback_sfx: None,
        }
    }
}

impl AudioTrackClip {
    pub fn new_custom(
        id: u64,
        track_id: u64,
        name: impl Into<String>,
        path: impl Into<String>,
        start_time: f64,
    ) -> Self {
        let path = path.into();
        Self {
            id,
            track_id,
            name: name.into(),
            path: path.clone(),
            source: Some(AudioSource::CustomFile { path }),
            start_time: start_time.max(0.0),
            ..Self::default()
        }
    }

    pub fn new_minecraft(
        id: u64,
        track_id: u64,
        name: impl Into<String>,
        event_id: impl Into<String>,
        variant_seed: u64,
        start_time: f64,
        fallback_sfx: Option<&str>,
    ) -> Self {
        let event_id = AudioSource::normalize_mc_id(&event_id.into());
        Self {
            id,
            track_id,
            name: name.into(),
            path: String::new(),
            source: Some(AudioSource::MinecraftEvent {
                event_id,
                variant_seed,
            }),
            start_time: start_time.max(0.0),
            fallback_sfx: fallback_sfx.map(str::to_owned),
            ..Self::default()
        }
    }

    pub fn new_studio_sfx(
        id: u64,
        track_id: u64,
        name: impl Into<String>,
        key: impl Into<String>,
        start_time: f64,
    ) -> Self {
        let key = key.into();
        Self {
            id,
            track_id,
            name: name.into(),
            path: String::new(),
            source: Some(AudioSource::StudioSfx { key }),
            start_time: start_time.max(0.0),
            ..Self::default()
        }
    }

    /// Returns the effective modular source, upgrading legacy `path`-only clips seamlessly.
    pub fn effective_source(&self) -> AudioSource {
        if let Some(src) = &self.source {
            src.clone()
        } else {
            AudioSource::CustomFile {
                path: self.path.clone(),
            }
        }
    }

    /// Replaces this clip's source and keeps the legacy `path` mirror synchronized.
    pub fn set_source(&mut self, source: AudioSource) {
        self.path = match &source {
            AudioSource::CustomFile { path } => path.clone(),
            _ => String::new(),
        };
        self.source = Some(source);
    }

    pub fn cache_key(&self) -> String {
        self.effective_source().cache_key()
    }

    /// Visible timeline duration in seconds after applying `trim_in`, `trim_out`, and `pitch`.
    pub fn effective_duration(&self, decoded_duration_s: Option<f64>) -> f64 {
        let raw_source = decoded_duration_s
            .or(self.duration)
            .filter(|d| d.is_finite() && *d > 0.0)
            .unwrap_or(1.0);
        if self.looping
            && let Some(explicit) = self.duration.filter(|d| d.is_finite() && *d > 0.05)
        {
            return explicit;
        }
        let pitch = f64::from(self.pitch.clamp(0.25, 4.0));
        let trimmed = (raw_source - self.trim_in.max(0.0) - self.trim_out.max(0.0)).max(0.05);
        (trimmed / pitch).max(0.05)
    }

    pub fn end_time(&self, decoded_duration_s: Option<f64>) -> f64 {
        self.start_time + self.effective_duration(decoded_duration_s)
    }
}

fn default_audio_track_id() -> u64 {
    1
}

fn default_audio_volume() -> f32 {
    1.0
}

fn default_audio_pitch() -> f32 {
    1.0
}

fn default_attenuation_radius() -> f32 {
    16.0
}

fn default_sequence_duration() -> f64 {
    6.0
}

fn default_sequence_fps() -> f64 {
    60.0
}

/// A named alternate cutscene / sequence clip stored inside a [`Sequence`] library.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct NamedSequence {
    pub name: String,
    #[serde(default = "default_sequence_duration")]
    pub duration: f64,
    #[serde(default = "default_sequence_fps")]
    pub fps: f64,
    #[serde(default)]
    pub camera: CameraTrack,
    #[serde(default)]
    pub actors: Vec<RigTrack>,
    #[serde(default)]
    pub audio_tracks: Vec<AudioTrack>,
    #[serde(default)]
    pub audio_clips: Vec<AudioTrackClip>,
}

/// Evaluated meshes and bone hierarchy for one actor rig during read-only clip evaluation.
#[derive(Clone, Debug)]
pub struct EvaluatedActorClip {
    pub name: String,
    pub meshes: Vec<EvaluatedMeshPart>,
    pub bones: Vec<EvaluatedBone>,
}

/// Result of non-destructively evaluating a named sequence clip at a timestamp.
#[derive(Clone, Debug)]
pub struct EvaluatedNamedClip {
    pub camera: CameraPose,
    pub actors: Vec<EvaluatedActorClip>,
}

/// Complete Studio Sequencer state: dual-clock transport, camera track, actors, narrative, audio & world edits.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Sequence {
    pub name: String,
    pub fps: f64,
    pub duration: f64,
    pub current_time: f64,
    pub playing: bool,
    pub looping: bool,
    /// Flashback-style playback speed multiplier (0.1x slow-motion .. 4.0x timelapse).
    pub time_scale: f64,
    pub camera: CameraTrack,
    pub actors: Vec<RigTrack>,
    #[serde(default = "NarrativeTrigger::demo")]
    pub trigger: NarrativeTrigger,
    /// Lightweight delta of live Minecraft 26.3 block edits made in the Voxel Block Editor.
    #[serde(default)]
    pub world_edits: Vec<VoxelBlockPatch>,
    /// Multi-track audio lanes (SFX, Dialogue, Music, Ambience) shown in the Dope Sheet.
    #[serde(default)]
    pub audio_tracks: Vec<AudioTrack>,
    /// Synchronized audio clips (custom files, legal MC sound events, or synth fallbacks).
    #[serde(default)]
    pub audio_clips: Vec<AudioTrackClip>,
    /// Project-level SFX override registry mapping logical cue keys (e.g. `"cave_fall.floor_break"`,
    /// `"typewriter_tick"`, `"doom.shotgun"`) to custom files or legal Minecraft sound events.
    #[serde(default)]
    pub audio_overrides: std::collections::BTreeMap<String, AudioSource>,
    /// Named alternate cutscene sequences stored in the same project for multi-sequence playback.
    #[serde(default)]
    pub extra_sequences: Vec<NamedSequence>,
    /// Namespaced project extensions persisted inside `.mcstudio.json` without creating crate cycles.
    /// Well-known keys: `"logic_graph"` (studio-logic), `"game_rules"` / `"behaviors"` (studio-gameplay),
    /// `"scenes"` (studio-world), `"pose_library"` / `"markers"` (studio-editor).
    #[serde(default)]
    pub extensions: std::collections::BTreeMap<String, serde_json::Value>,
}

impl Sequence {
    /// Creates a demo cinematic sequence showcasing two animated actors and an orbiting camera.
    pub fn demo() -> Self {
        let mut camera = CameraTrack::default();
        camera.set_key(
            0.0,
            CameraPose {
                position: Vec3::new(6.0, 3.6, 7.0),
                target: Vec3::new(-1.0, 1.3, -0.4),
                fov_degrees: 52.0,
                roll_degrees: 0.0,
            },
            Interpolation::CatmullRom,
        );
        camera.set_key(
            2.5,
            CameraPose {
                position: Vec3::new(2.2, 2.3, 4.4),
                target: Vec3::new(0.4, 1.45, -0.5),
                fov_degrees: 44.0,
                roll_degrees: -4.0,
            },
            Interpolation::CatmullRom,
        );
        camera.set_key(
            5.0,
            CameraPose {
                position: Vec3::new(-4.8, 3.1, 5.2),
                target: Vec3::new(0.8, 1.4, -0.8),
                fov_degrees: 58.0,
                roll_degrees: 3.0,
            },
            Interpolation::CatmullRom,
        );
        camera.set_key(
            6.0,
            CameraPose {
                position: Vec3::new(6.0, 3.6, 7.0),
                target: Vec3::new(-1.0, 1.3, -0.4),
                fov_degrees: 52.0,
                roll_degrees: 0.0,
            },
            Interpolation::CatmullRom,
        );

        let mut actor = RigTrack {
            name: "Actor_Steve_01".to_string(),
            skin_name: "steve".to_string(),
            palette: RigPalette::steve(),
            ..Default::default()
        };

        // Walk forward from x = -2.2 into the trigger zone, pause, wave at NPC & camera.
        actor
            .root_position
            .set_key(0.0, Vec3::new(-2.2, 0.0, 0.0), Interpolation::SmoothStep);
        actor
            .root_position
            .set_key(3.0, Vec3::new(0.4, 0.0, 0.0), Interpolation::SmoothStep);
        actor
            .root_position
            .set_key(4.6, Vec3::new(0.4, 0.0, 0.0), Interpolation::SmoothStep);
        actor
            .root_position
            .set_key(6.0, Vec3::new(1.5, 0.0, -0.4), Interpolation::SmoothStep);

        actor.set_bone_rotation(BoneId::Root, 0.0, Vec3::new(0.0, 90.0, 0.0), Interpolation::SmoothStep);
        actor.set_bone_rotation(BoneId::Root, 2.8, Vec3::new(0.0, 82.0, 0.0), Interpolation::SmoothStep);
        actor.set_bone_rotation(BoneId::Root, 3.4, Vec3::new(0.0, 18.0, 0.0), Interpolation::SmoothStep);
        actor.set_bone_rotation(BoneId::Root, 5.0, Vec3::new(0.0, 15.0, 0.0), Interpolation::SmoothStep);
        actor.set_bone_rotation(BoneId::Root, 6.0, Vec3::new(0.0, 65.0, 0.0), Interpolation::SmoothStep);

        // Walk cycle leg/arm swing (0.0s .. 3.0s)
        for step in 0..=6 {
            let t = step as f64 * 0.5;
            let swing = if step == 6 {
                0.0
            } else if step % 2 == 0 {
                34.0
            } else {
                -34.0
            };
            actor.set_bone_rotation(BoneId::LeftLeg, t, Vec3::new(swing, 0.0, 0.0), Interpolation::SmoothStep);
            actor.set_bone_rotation(BoneId::RightLeg, t, Vec3::new(-swing, 0.0, 0.0), Interpolation::SmoothStep);
            actor.set_bone_rotation(BoneId::RightArm, t, Vec3::new(swing * 0.75, 0.0, 4.0), Interpolation::SmoothStep);
            actor.set_bone_rotation(BoneId::LeftArm, t, Vec3::new(-swing * 0.75, 0.0, -4.0), Interpolation::SmoothStep);
        }

        // Wave right arm at camera (3.2s .. 4.8s)
        actor.set_bone_rotation(BoneId::RightArm, 3.3, Vec3::new(-145.0, 0.0, 18.0), Interpolation::SmoothStep);
        actor.set_bone_rotation(BoneId::RightArm, 3.7, Vec3::new(-145.0, 0.0, 42.0), Interpolation::SmoothStep);
        actor.set_bone_rotation(BoneId::RightArm, 4.1, Vec3::new(-145.0, 0.0, 14.0), Interpolation::SmoothStep);
        actor.set_bone_rotation(BoneId::RightArm, 4.5, Vec3::new(-145.0, 0.0, 38.0), Interpolation::SmoothStep);
        actor.set_bone_rotation(BoneId::RightArm, 5.0, Vec3::new(0.0, 0.0, 4.0), Interpolation::SmoothStep);

        // Head look-around
        actor.set_bone_rotation(BoneId::Head, 0.0, Vec3::new(0.0, -8.0, 0.0), Interpolation::SmoothStep);
        actor.set_bone_rotation(BoneId::Head, 3.2, Vec3::new(-6.0, 12.0, 4.0), Interpolation::SmoothStep);
        actor.set_bone_rotation(BoneId::Head, 4.6, Vec3::new(4.0, -10.0, -3.0), Interpolation::SmoothStep);
        actor.set_bone_rotation(BoneId::Head, 6.0, Vec3::new(0.0, 0.0, 0.0), Interpolation::SmoothStep);

        // Natural knee & elbow bends during Steve's walk & wave!
        actor.set_limb_bend(BoneId::LeftArm, 0.0, -22.0, Interpolation::SmoothStep);
        actor.set_limb_bend(BoneId::RightArm, 0.0, -20.0, Interpolation::SmoothStep);
        actor.set_limb_bend(BoneId::RightArm, 3.3, -42.0, Interpolation::SmoothStep);
        actor.set_limb_bend(BoneId::RightArm, 4.5, -36.0, Interpolation::SmoothStep);
        actor.set_limb_bend(BoneId::RightArm, 5.2, -16.0, Interpolation::SmoothStep);
        actor.set_limb_bend(BoneId::LeftLeg, 0.5, 28.0, Interpolation::SmoothStep);
        actor.set_limb_bend(BoneId::LeftLeg, 1.5, 28.0, Interpolation::SmoothStep);
        actor.set_limb_bend(BoneId::LeftLeg, 3.0, 0.0, Interpolation::SmoothStep);
        actor.set_limb_bend(BoneId::RightLeg, 0.0, 26.0, Interpolation::SmoothStep);
        actor.set_limb_bend(BoneId::RightLeg, 1.0, 26.0, Interpolation::SmoothStep);
        actor.set_limb_bend(BoneId::RightLeg, 3.0, 0.0, Interpolation::SmoothStep);

        // Second actor: NPC Guardian (Kai skin) standing beneath the archway
        let mut npc = RigTrack {
            name: "NPC_Guardian_02".to_string(),
            skin_name: "kai".to_string(),
            palette: RigPalette::guardian(),
            ..Default::default()
        };
        npc.set_limb_bend(BoneId::LeftArm, 0.0, -30.0, Interpolation::SmoothStep);
        npc.set_limb_bend(BoneId::RightArm, 0.0, -18.0, Interpolation::SmoothStep);
        npc.root_position
            .set_key(0.0, Vec3::new(0.6, 0.0, -2.8), Interpolation::Linear);
        npc.set_bone_rotation(BoneId::Root, 0.0, Vec3::new(0.0, -10.0, 0.0), Interpolation::SmoothStep);
        npc.set_bone_rotation(BoneId::Head, 0.0, Vec3::new(0.0, -28.0, 0.0), Interpolation::SmoothStep);
        npc.set_bone_rotation(BoneId::Head, 3.0, Vec3::new(4.0, 5.0, 0.0), Interpolation::SmoothStep);
        npc.set_bone_rotation(BoneId::Head, 3.6, Vec3::new(16.0, 5.0, 0.0), Interpolation::SmoothStep);
        npc.set_bone_rotation(BoneId::Head, 4.2, Vec3::new(-2.0, 8.0, 0.0), Interpolation::SmoothStep);
        npc.set_bone_rotation(BoneId::Head, 6.0, Vec3::new(0.0, 22.0, 0.0), Interpolation::SmoothStep);
        npc.set_bone_rotation(BoneId::LeftArm, 0.0, Vec3::new(-18.0, 0.0, -6.0), Interpolation::SmoothStep);
        npc.set_bone_rotation(BoneId::LeftArm, 3.5, Vec3::new(-55.0, 0.0, -12.0), Interpolation::SmoothStep);
        npc.set_bone_rotation(BoneId::LeftArm, 5.0, Vec3::new(-18.0, 0.0, -6.0), Interpolation::SmoothStep);

        Self {
            name: "Cutscene_01_Intro".to_string(),
            fps: 60.0,
            duration: 6.0,
            current_time: 0.0,
            playing: true,
            looping: true,
            time_scale: 1.0,
            camera,
            actors: vec![actor, npc],
            trigger: NarrativeTrigger::demo(),
            world_edits: Vec::new(),
            extensions: std::collections::BTreeMap::new(),
            audio_tracks: AudioTrack::default_tracks(),
            audio_clips: Vec::new(),
            audio_overrides: std::collections::BTreeMap::new(),
            extra_sequences: Vec::new(),
        }
    }

    /// Ensures the sequence has default audio tracks (`SFX`, `Dialogue`, `Music`, `Ambience`)
    /// and that every clip has a unique non-zero `id` and valid `track_id`.
    pub fn ensure_audio_tracks_and_ids(&mut self) {
        if self.audio_tracks.is_empty() {
            self.audio_tracks = AudioTrack::default_tracks();
        }
        let default_track = self.audio_tracks.first().map_or(1, |t| t.id);
        let mut next_id = self
            .audio_clips
            .iter()
            .map(|c| c.id)
            .max()
            .unwrap_or(0)
            .max(1);
        let mut seen = std::collections::HashSet::new();
        for clip in &mut self.audio_clips {
            if clip.id == 0 || !seen.insert(clip.id) {
                while !seen.insert(next_id) {
                    next_id += 1;
                }
                clip.id = next_id;
                next_id += 1;
            }
            if !self.audio_tracks.iter().any(|t| t.id == clip.track_id) {
                clip.track_id = default_track;
            }
            if clip.source.is_none() && !clip.path.trim().is_empty() {
                clip.source = Some(AudioSource::CustomFile {
                    path: clip.path.clone(),
                });
            }
        }
    }

    pub fn next_audio_clip_id(&self) -> u64 {
        self.audio_clips.iter().map(|c| c.id).max().unwrap_or(0) + 1
    }

    pub fn next_audio_track_id(&self) -> u64 {
        self.audio_tracks.iter().map(|t| t.id).max().unwrap_or(0) + 1
    }

    pub fn add_audio_track(&mut self, name: impl Into<String>, bus: AudioBus) -> u64 {
        self.ensure_audio_tracks_and_ids();
        let id = self.next_audio_track_id();
        self.audio_tracks.push(AudioTrack::new(id, name, bus));
        id
    }

    pub fn add_audio_clip(&mut self, mut clip: AudioTrackClip) -> u64 {
        self.ensure_audio_tracks_and_ids();
        if clip.id == 0 || self.audio_clips.iter().any(|c| c.id == clip.id) {
            clip.id = self.next_audio_clip_id();
        }
        if !self.audio_tracks.iter().any(|t| t.id == clip.track_id) {
            clip.track_id = self.audio_tracks.first().map_or(1, |t| t.id);
        }
        let id = clip.id;
        self.audio_clips.push(clip);
        id
    }

    pub fn audio_clip_by_id(&self, id: u64) -> Option<&AudioTrackClip> {
        self.audio_clips.iter().find(|c| c.id == id)
    }

    pub fn audio_clip_by_id_mut(&mut self, id: u64) -> Option<&mut AudioTrackClip> {
        self.audio_clips.iter_mut().find(|c| c.id == id)
    }

    pub fn audio_track_by_id(&self, id: u64) -> Option<&AudioTrack> {
        self.audio_tracks.iter().find(|t| t.id == id)
    }

    pub fn audio_track_by_id_mut(&mut self, id: u64) -> Option<&mut AudioTrack> {
        self.audio_tracks.iter_mut().find(|t| t.id == id)
    }

    /// Returns whether `track_id` should be heard after applying per-track Mute and Solo flags.
    pub fn is_audio_track_audible(&self, track_id: u64) -> bool {
        let any_solo = self.audio_tracks.iter().any(|t| t.solo);
        match self.audio_track_by_id(track_id) {
            Some(track) => {
                if track.muted {
                    false
                } else if any_solo {
                    track.solo
                } else {
                    true
                }
            }
            None => !any_solo,
        }
    }

    /// Splits an existing audio clip non-destructively at `time_s`, returning the new right-hand clip ID.
    pub fn split_audio_clip_at(
        &mut self,
        clip_id: u64,
        time_s: f64,
        decoded_duration_s: Option<f64>,
    ) -> Option<u64> {
        let idx = self.audio_clips.iter().position(|c| c.id == clip_id)?;
        let clip = self.audio_clips[idx].clone();
        let dur = clip.effective_duration(decoded_duration_s);
        let split_offset = time_s - clip.start_time;
        if split_offset <= 0.05 || split_offset >= dur - 0.05 {
            return None;
        }
        let pitch = f64::from(clip.pitch.clamp(0.25, 4.0));
        let source_total = decoded_duration_s
            .or(clip.duration)
            .filter(|d| d.is_finite() && *d > 0.0)
            .unwrap_or(dur * pitch + clip.trim_in + clip.trim_out);
        let split_src_time = clip.trim_in + split_offset * pitch;

        // Left half trims the tail to the split point.
        let left = &mut self.audio_clips[idx];
        left.trim_out = (source_total - split_src_time).max(0.0);
        left.fade_out_s = left.fade_out_s.min((split_offset * 0.5) as f32);

        // Right half starts at `time_s` with `trim_in` advanced to the split point.
        let new_id = self.next_audio_clip_id();
        let mut right = clip;
        right.id = new_id;
        right.name = format!("{} (2)", right.name);
        right.start_time = time_s;
        right.trim_in = split_src_time;
        right.fade_in_s = right.fade_in_s.min(((dur - split_offset) * 0.5) as f32);
        self.audio_clips.push(right);
        Some(new_id)
    }

    /// Snapshots the currently active camera, actors, duration, fps, and audio tracks/clips
    /// into `extra_sequences` under `name` (replacing an existing clip if one matches).
    pub fn save_current_as_named(&mut self, name: impl Into<String>) {
        let name = name.into();
        let snapshot = NamedSequence {
            name: name.clone(),
            duration: self.duration,
            fps: self.fps,
            camera: self.camera.clone(),
            actors: self.actors.clone(),
            audio_tracks: self.audio_tracks.clone(),
            audio_clips: self.audio_clips.clone(),
        };
        if let Some(existing) = self.extra_sequences.iter_mut().find(|s| s.name == name) {
            *existing = snapshot;
        } else {
            self.extra_sequences.push(snapshot);
        }
    }

    /// Activates a named cutscene from `extra_sequences` (or replays the active sequence if its
    /// name matches), swapping the previously active sequence into `extra_sequences` so it can be
    /// switched back to later, and resets `current_time = 0.0`, `playing = true`.
    ///
    /// Returns `true` if a matching sequence was found and activated, or `false` otherwise.
    pub fn load_named_sequence(&mut self, name: &str) -> bool {
        let target_idx = self
            .extra_sequences
            .iter()
            .position(|s| s.name == name)
            .or_else(|| {
                self.extra_sequences
                    .iter()
                    .position(|s| s.name.eq_ignore_ascii_case(name))
            });

        if let Some(idx) = target_idx {
            let target = self.extra_sequences[idx].clone();
            if !self.name.is_empty() && !self.name.eq_ignore_ascii_case(&target.name) {
                let prev_name = self.name.clone();
                self.save_current_as_named(prev_name);
            }
            self.name = target.name;
            self.duration = target.duration.max(0.001);
            self.fps = target.fps.max(1.0);
            self.camera = target.camera;
            self.actors = target.actors;
            self.audio_tracks = target.audio_tracks;
            self.audio_clips = target.audio_clips;
            self.ensure_audio_tracks_and_ids();
            self.current_time = 0.0;
            self.playing = true;
            return true;
        }

        if self.name == name || self.name.eq_ignore_ascii_case(name) {
            self.current_time = 0.0;
            self.playing = true;
            return true;
        }

        false
    }

    /// Returns the list of all available sequence names (active sequence first, followed by
    /// unique names stored in `extra_sequences`).
    pub fn sequence_names(&self) -> Vec<String> {
        let mut names = Vec::with_capacity(1 + self.extra_sequences.len());
        if !self.name.is_empty() {
            names.push(self.name.clone());
        }
        for seq in &self.extra_sequences {
            if !names.iter().any(|n| n == &seq.name) {
                names.push(seq.name.clone());
            }
        }
        names
    }

    /// Read-only lookup of a named alternate sequence in `extra_sequences` (exact then case-insensitive).
    pub fn find_named_sequence(&self, name: &str) -> Option<&NamedSequence> {
        self.extra_sequences
            .iter()
            .find(|s| s.name == name)
            .or_else(|| {
                self.extra_sequences
                    .iter()
                    .find(|s| s.name.eq_ignore_ascii_case(name))
            })
    }

    /// Evaluates camera pose and all actor rigs for a named sequence (either the active sequence
    /// or an entry in `extra_sequences`) at time `t` without mutating `self`.
    pub fn evaluate_named_clip(&self, name: &str, t: f64) -> Option<EvaluatedNamedClip> {
        let (camera, actors): (&CameraTrack, &[RigTrack]) =
            if self.name == name || self.name.eq_ignore_ascii_case(name) {
                (&self.camera, &self.actors)
            } else if let Some(named) = self.find_named_sequence(name) {
                (&named.camera, &named.actors)
            } else {
                return None;
            };
        let pose = camera.sample(t);
        let evaluated_actors = actors
            .iter()
            .map(|rig| {
                let (meshes, bones) = rig.evaluate_full(t);
                EvaluatedActorClip {
                    name: rig.name.clone(),
                    meshes,
                    bones,
                }
            })
            .collect();
        Some(EvaluatedNamedClip {
            camera: pose,
            actors: evaluated_actors,
        })
    }

    /// Reads the non-destructive [`SequencerDoc`] stored in `self.extensions["sequencer"]`.
    pub fn sequencer_doc(&self) -> SequencerDoc {
        SequencerDoc::from_sequence(self)
    }

    /// Persists `doc` into `self.extensions["sequencer"]`.
    pub fn set_sequencer_doc(&mut self, doc: &SequencerDoc) {
        doc.write_to(self);
    }

    /// Records or updates a persisted live voxel block edit at `(x, y, z)`.
    pub fn upsert_world_edit(&mut self, x: i32, y: i32, z: i32, block_id: String) {
        if let Some(existing) = self
            .world_edits
            .iter_mut()
            .find(|e| e.x == x && e.y == y && e.z == z)
        {
            existing.block_id = block_id;
        } else {
            self.world_edits.push(VoxelBlockPatch { x, y, z, block_id });
        }
    }

    pub fn save_json(&self, path: &Path) -> Result<(), String> {
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| format!("Failed to serialize sequence: {e}"))?;
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create directory: {e}"))?;
        }
        std::fs::write(path, json).map_err(|e| format!("Failed to write {}: {e}", path.display()))
    }

    pub fn load_json(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path)
            .map_err(|e| format!("Failed to read {}: {e}", path.display()))?;
        serde_json::from_str(&text).map_err(|e| format!("Invalid sequence JSON: {e}"))
    }

    pub fn add_actor(&mut self, name: String, position: Vec3, palette: RigPalette) -> usize {
        let mut rig = RigTrack {
            name,
            palette,
            ..Default::default()
        };
        rig.root_position.set_key(0.0, position, Interpolation::SmoothStep);
        self.actors.push(rig);
        self.actors.len() - 1
    }

    /// Evaluates a single named actor's `bone` at `time_s` (exact name match, then case-insensitive).
    pub fn evaluate_bone(&self, actor_name: &str, bone: BoneId, time_s: f32) -> Option<EvaluatedBone> {
        let actor = self
            .actors
            .iter()
            .find(|a| a.name == actor_name)
            .or_else(|| {
                self.actors
                    .iter()
                    .find(|a| a.name.eq_ignore_ascii_case(actor_name))
            })?;
        actor
            .evaluate(f64::from(time_s))
            .into_iter()
            .find(|b| b.id == bone)
    }

    /// Evaluates `actor_name`'s `bone` at `time_s` and returns its FK pivot `world_matrix`.
    pub fn evaluate_bone_world_matrix(
        &self,
        actor_name: &str,
        bone: BoneId,
        time_s: f32,
    ) -> Option<Mat4> {
        self.evaluate_bone(actor_name, bone, time_s)
            .map(|b| b.world_matrix)
    }

    /// Evaluates `actor_name`'s `bone` at `time_s` and returns its distal hand/attachment socket
    /// world matrix (preserving orientation and following elbow/knee bends and 2-bone IK).
    pub fn evaluate_hand_socket_world_matrix(
        &self,
        actor_name: &str,
        bone: BoneId,
        time_s: f32,
    ) -> Option<Mat4> {
        self.evaluate_bone(actor_name, bone, time_s)
            .map(|b| b.hand_socket_world_matrix())
    }

    /// Searches every actor's `RightArm` and `LeftArm` hand sockets at `time_s` and returns
    /// `(actor_name, bone, hand_socket_world_matrix, socket_world_pos, distance)` for the closest hand.
    pub fn find_nearest_hand(
        &self,
        world_pos: Vec3,
        time_s: f32,
    ) -> Option<(String, BoneId, Mat4, Vec3, f32)> {
        let t = f64::from(time_s);
        let mut best: Option<(String, BoneId, Mat4, Vec3, f32)> = None;
        for actor in &self.actors {
            let bones = actor.evaluate(t);
            for eval in bones {
                if !matches!(eval.id, BoneId::RightArm | BoneId::LeftArm) {
                    continue;
                }
                let socket_mat = eval.hand_socket_world_matrix();
                let socket_pos = socket_mat.transform_point3(Vec3::ZERO);
                let dist = world_pos.distance(socket_pos);
                if !dist.is_finite() {
                    continue;
                }
                if best.as_ref().is_none_or(|b| dist < b.4) {
                    best = Some((actor.name.clone(), eval.id, socket_mat, socket_pos, dist));
                }
            }
        }
        best
    }

    pub fn advance(&mut self, dt_seconds: f64) {
        if !self.playing {
            return;
        }
        let next = self.current_time + dt_seconds * self.time_scale;
        if next > self.duration {
            if self.looping && self.duration > 0.0 {
                self.current_time = next % self.duration;
            } else {
                self.current_time = self.duration;
                self.playing = false;
            }
        } else if next < 0.0 {
            self.current_time = 0.0;
        } else {
            self.current_time = next;
        }
    }

    pub fn current_frame(&self) -> u32 {
        (self.current_time * self.fps).round().max(0.0) as u32
    }

    pub fn total_frames(&self) -> u32 {
        (self.duration * self.fps).round().max(1.0) as u32
    }

    pub fn step_frames(&mut self, delta: i32) {
        let next_frame = (self.current_frame() as i64 + delta as i64)
            .clamp(0, self.total_frames() as i64) as u32;
        self.current_time = (next_frame as f64 / self.fps).clamp(0.0, self.duration);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn channel_linear_and_step_interpolation() {
        let mut ch = Channel::new();
        ch.set_key(0.0, 0.0, Interpolation::Linear);
        ch.set_key(2.0, 10.0, Interpolation::Constant);
        ch.set_key(4.0, 20.0, Interpolation::Linear);

        assert!((ch.sample(1.0, 0.0) - 5.0).abs() < 1e-5);
        assert!((ch.sample(3.5, 0.0) - 10.0).abs() < 1e-5);
        assert!((ch.sample(4.0, 0.0) - 20.0).abs() < 1e-5);
    }

    #[test]
    fn demo_rig_evaluates_connected_hierarchy() {
        let seq = Sequence::demo();
        assert_eq!(seq.actors.len(), 2);
        let bones = seq.actors[0].evaluate(1.5);
        assert_eq!(bones.len(), BoneId::ALL.len());
        let body = bones.iter().find(|b| b.id == BoneId::Body).unwrap();
        let head = bones.iter().find(|b| b.id == BoneId::Head).unwrap();
        // Head neck pivot sits 0.75 blocks above torso hips pivot
        assert!((head.world_pivot.y - body.world_pivot.y - 0.75).abs() < 1e-4);
    }

    #[test]
    fn sequence_json_roundtrip() {
        let seq = Sequence::demo();
        let json = serde_json::to_string(&seq).expect("serialize");
        let back: Sequence = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(back.name, seq.name);
        assert_eq!(back.actors.len(), 2);
        assert_eq!(back.trigger.dialogue.len(), 3);
    }

    #[test]
    fn sequence_looping_and_frame_step() {
        let mut seq = Sequence::demo();
        seq.current_time = 5.9;
        seq.advance(0.2);
        assert!(seq.current_time < 0.2);
        seq.playing = false;
        let f0 = seq.current_frame();
        seq.step_frames(5);
        assert_eq!(seq.current_frame(), f0 + 5);
    }

    #[test]
    fn bezier_handles_shape_overshoot_and_roundtrip() {
        let mut ch = Channel::new();
        ch.set_key(0.0, 0.0, Interpolation::Bezier);
        ch.set_key(2.0, 10.0, Interpolation::Bezier);
        // Drag outgoing handle strongly upward to create overshoot above 10.0
        ch.keys[0].out_tangent = [0.4, 24.0];
        ch.keys[1].in_tangent = [-0.4, 8.0];
        let mid = ch.sample(1.0, 0.0);
        assert!(mid > 12.0, "expected Bezier overshoot > 12.0, got {mid}");
        assert!((ch.sample(0.0, 0.0) - 0.0).abs() < 1e-4);
        assert!((ch.sample(2.0, 0.0) - 10.0).abs() < 1e-4);
    }

    #[test]
    fn world_edits_deduplicate_and_serialize_cleanly() {
        let mut seq = Sequence::demo();
        seq.upsert_world_edit(1, 0, 2, "minecraft:gold_block".into());
        seq.upsert_world_edit(1, 0, 2, "minecraft:diamond_block".into());
        seq.upsert_world_edit(2, 0, 2, "minecraft:lantern".into());
        assert_eq!(seq.world_edits.len(), 2);
        assert_eq!(seq.world_edits[0].block_id, "minecraft:diamond_block");

        let json = serde_json::to_string(&seq).expect("serialize");
        let back: Sequence = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(back.world_edits, seq.world_edits);
    }

    #[test]
    fn multi_sequence_save_switch_and_json_roundtrip() {
        let mut seq = Sequence::demo();
        let intro_name = seq.name.clone();
        let intro_cam_pos = seq.camera.sample(0.0).position;
        let intro_actor_count = seq.actors.len();

        // Save current sequence explicitly and build a distinct second cutscene.
        seq.save_current_as_named(&intro_name);
        let mut boss_cam = CameraTrack::default();
        boss_cam.set_key(
            0.0,
            CameraPose {
                position: Vec3::new(12.0, 8.0, -6.0),
                target: Vec3::new(0.0, 2.0, 0.0),
                fov_degrees: 38.0,
                roll_degrees: 5.0,
            },
            Interpolation::Linear,
        );
        let mut boss_actor = RigTrack {
            name: "Boss_Warden".to_string(),
            skin_name: "steve".to_string(),
            ..Default::default()
        };
        boss_actor
            .root_position
            .set_key(0.0, Vec3::new(0.0, 0.0, -5.0), Interpolation::Linear);

        seq.extra_sequences.push(NamedSequence {
            name: "Boss_Reveal".to_string(),
            duration: 10.0,
            fps: 30.0,
            camera: boss_cam,
            actors: vec![boss_actor],
            audio_tracks: Vec::new(),
            audio_clips: Vec::new(),
        });

        let names = seq.sequence_names();
        assert_eq!(names, vec![intro_name.clone(), "Boss_Reveal".to_string()]);

        // Switch to Boss_Reveal and verify playback state resets and tracks activate.
        seq.current_time = 4.25;
        seq.playing = false;
        assert!(seq.load_named_sequence("Boss_Reveal"));
        assert_eq!(seq.name, "Boss_Reveal");
        assert!((seq.duration - 10.0).abs() < 1e-6);
        assert!((seq.fps - 30.0).abs() < 1e-6);
        assert_eq!(seq.current_time, 0.0);
        assert!(seq.playing);
        assert_eq!(seq.actors.len(), 1);
        assert_eq!(seq.actors[0].name, "Boss_Warden");
        assert!((seq.camera.sample(0.0).position - Vec3::new(12.0, 8.0, -6.0)).length() < 1e-4);

        // Switching to a nonexistent sequence returns false without altering state.
        assert!(!seq.load_named_sequence("Nonexistent_Cutscene"));
        assert_eq!(seq.name, "Boss_Reveal");

        // Switch back to the original intro cutscene.
        seq.current_time = 7.5;
        seq.playing = false;
        assert!(seq.load_named_sequence(&intro_name));
        assert_eq!(seq.name, intro_name);
        assert_eq!(seq.current_time, 0.0);
        assert!(seq.playing);
        assert_eq!(seq.actors.len(), intro_actor_count);
        assert!((seq.camera.sample(0.0).position - intro_cam_pos).length() < 1e-4);

        // Full JSON roundtrip preserves extra_sequences cleanly.
        let json = serde_json::to_string_pretty(&seq).expect("serialize multi-sequence");
        let mut back: Sequence = serde_json::from_str(&json).expect("deserialize multi-sequence");
        assert_eq!(back.extra_sequences.len(), 2);
        assert_eq!(
            back.sequence_names(),
            vec![intro_name.clone(), "Boss_Reveal".to_string()]
        );
        assert!(back.load_named_sequence("Boss_Reveal"));
        assert_eq!(back.actors.len(), 1);
        assert_eq!(back.actors[0].name, "Boss_Warden");
    }

    #[test]
    fn sequence_deserializes_legacy_json_without_extra_sequences() {
        let seq = Sequence::demo();
        let mut value = serde_json::to_value(&seq).expect("to_value");
        value
            .as_object_mut()
            .expect("object")
            .remove("extra_sequences");
        let legacy_json = serde_json::to_string(&value).expect("legacy json");
        let restored: Sequence = serde_json::from_str(&legacy_json).expect("legacy deserialize");
        assert!(restored.extra_sequences.is_empty());
        assert_eq!(restored.sequence_names(), vec![seq.name]);
    }

    #[test]
    fn sequencer_doc_empty_defaults_and_roundtrip() {
        let empty: SequencerDoc = serde_json::from_str("{}").expect("empty SequencerDoc");
        assert_eq!(empty, SequencerDoc::default());
        let empty_cam: NamedCamera = serde_json::from_str("{}").expect("empty NamedCamera");
        assert!((empty_cam.lens_mm - 50.0).abs() < 1e-5);
        let empty_cut: CameraCut = serde_json::from_str("{}").expect("empty CameraCut");
        assert_eq!(empty_cut, CameraCut::default());
        let empty_evt: SequencerEvent = serde_json::from_str("{}").expect("empty SequencerEvent");
        assert_eq!(empty_evt, SequencerEvent::default());
        let empty_clip: CutsceneClipDef =
            serde_json::from_str("{}").expect("empty CutsceneClipDef");
        assert_eq!(empty_clip, CutsceneClipDef::default());

        let mut doc = SequencerDoc::default();
        let mut cam_track = CameraTrack::default();
        cam_track.set_key(
            0.0,
            CameraPose {
                position: Vec3::new(1.0, 2.0, 3.0),
                target: Vec3::new(0.0, 1.0, 0.0),
                fov_degrees: 35.0,
                roll_degrees: 2.5,
            },
            Interpolation::SmoothStep,
        );
        let cam_id = doc.add_camera("CloseUp", cam_track, 85.0);
        let cut_id = doc.add_cut(cam_id, 0.5, 3.0, 0.25);
        let evt_id = doc.add_event(
            1.25,
            SequencerEventKind::Subtitle {
                speaker: "Elder".into(),
                text: "Beware the crypt.".into(),
                seconds: 2.5,
            },
            "Elder Warning",
        );
        doc.add_event(
            2.0,
            SequencerEventKind::SetVar {
                name: "crypt_revealed".into(),
                value: serde_json::json!(true),
            },
            "Flag",
        );
        doc.env.time_of_day.set_key(0.0, 6000.0, Interpolation::Linear);
        doc.env.fade.set_key(2.5, 0.5, Interpolation::SmoothStep);
        doc.clips.push(CutsceneClipDef {
            name: "crypt_reveal".into(),
            start: 0.0,
            end: 3.0,
            lock_input: true,
            letterbox_aspect: 2.39,
            blend_in_s: 0.4,
            blend_out_s: 0.6,
            skippable: true,
            return_camera: ReturnCamera::Previous,
        });
        assert!(cam_id > 0 && cut_id > cam_id && evt_id > cut_id);

        let mut seq = Sequence::demo();
        doc.write_to(&mut seq);
        assert!(seq.extensions.contains_key(SEQUENCER_EXTENSION_KEY));

        let seq_json = serde_json::to_string(&seq).expect("serialize seq");
        let seq_back: Sequence = serde_json::from_str(&seq_json).expect("deserialize seq");
        let doc_back = SequencerDoc::from_sequence(&seq_back);
        assert_eq!(doc_back, doc);
    }

    #[test]
    fn old_sequence_json_without_sequencer_ext_loads() {
        let mut seq = Sequence::demo();
        seq.extensions.remove(SEQUENCER_EXTENSION_KEY);
        let json = serde_json::to_string(&seq).expect("serialize old seq");
        let loaded: Sequence = serde_json::from_str(&json).expect("load old seq");
        assert!(!loaded.extensions.contains_key(SEQUENCER_EXTENSION_KEY));
        let doc = SequencerDoc::from_sequence(&loaded);
        assert_eq!(doc, SequencerDoc::default());
        assert!(doc.cameras.is_empty());
        assert!(doc.cuts.is_empty());
        assert!(doc.events.is_empty());
        assert!(doc.clips.is_empty());
    }

    #[test]
    fn active_camera_pose_prefers_cut_camera() {
        let seq = Sequence::demo();
        let mut doc = SequencerDoc::default();

        let pose_a = CameraPose {
            position: Vec3::new(10.0, 5.0, 0.0),
            target: Vec3::new(0.0, 1.0, 0.0),
            fov_degrees: 30.0,
            roll_degrees: 0.0,
        };
        let pose_b = CameraPose {
            position: Vec3::new(20.0, 5.0, 0.0),
            target: Vec3::new(0.0, 1.0, 0.0),
            fov_degrees: 50.0,
            roll_degrees: 10.0,
        };
        let mut track_a = CameraTrack::default();
        track_a.set_key(0.0, pose_a, Interpolation::Linear);
        let mut track_b = CameraTrack::default();
        track_b.set_key(0.0, pose_b, Interpolation::Linear);

        let cam_a = doc.add_camera("CamA", track_a, 50.0);
        let cam_b = doc.add_camera("CamB", track_b, 35.0);
        doc.add_cut(cam_a, 1.0, 3.0, 0.0);
        doc.add_cut(cam_b, 3.0, 5.0, 1.0);

        // Before any cut -> falls back to director seq.camera
        let before = doc
            .active_camera_pose(&seq, 0.5)
            .expect("director fallback");
        assert!((before.position - seq.camera.sample(0.5).position).length() < 1e-4);

        // Inside CamA cut -> prefers CamA
        let in_a = doc.active_camera_pose(&seq, 2.0).expect("CamA pose");
        assert!((in_a.position - pose_a.position).length() < 1e-4);
        assert!((in_a.fov_degrees - 30.0).abs() < 1e-4);

        // Halfway through CamB's 1.0s blend (t = 3.5 -> smoothstep(0.5) = 0.5)
        let mid_blend = doc.active_camera_pose(&seq, 3.5).expect("blended pose");
        assert!((mid_blend.position.x - 15.0).abs() < 1e-3);
        assert!((mid_blend.fov_degrees - 40.0).abs() < 1e-3);

        // After blend finishes -> pure CamB
        let pure_b = doc.active_camera_pose(&seq, 4.5).expect("CamB pose");
        assert!((pure_b.position - pose_b.position).length() < 1e-4);
        assert!((pure_b.roll_degrees - 10.0).abs() < 1e-4);
    }

    #[test]
    fn events_crossed_once_per_crossing_and_on_wrap() {
        let mut doc = SequencerDoc::default();
        let e0 = doc.add_event(
            0.0,
            SequencerEventKind::FireLogicEvent {
                name: "start".into(),
            },
            "Start",
        );
        let e1 = doc.add_event(
            0.5,
            SequencerEventKind::PlaySfx {
                sound: "bell".into(),
                volume: 0.8,
            },
            "Bell",
        );
        let e2 = doc.add_event(
            1.9,
            SequencerEventKind::FireLogicEvent {
                name: "end".into(),
            },
            "End",
        );

        // Crossing 0.5 in [0.0..0.5] fires e1 once
        let hit1: Vec<u32> = doc.events_crossed(0.0, 0.5, false).iter().map(|e| e.id).collect();
        assert_eq!(hit1, vec![e1]);

        // Next tick [0.5..1.0] does NOT re-fire e1
        let hit2 = doc.events_crossed(0.5, 1.0, false);
        assert!(hit2.is_empty());

        // Scrubbing backward fires nothing
        assert!(doc.events_crossed(1.0, 0.2, false).is_empty());

        // Loop wrap from 1.8 across 2.0 to 0.2 fires tail (e2 @ 1.9) then head (e0 @ 0.0) in order
        let wrap_hits: Vec<u32> = doc
            .events_crossed(1.8, 0.2, true)
            .iter()
            .map(|e| e.id)
            .collect();
        assert_eq!(wrap_hits, vec![e2, e0]);

        // Subsequent forward tick from 0.2 to 0.4 does NOT re-fire e0
        assert!(doc.events_crossed(0.2, 0.4, false).is_empty());

        // Migration helpers sanity
        doc.import_legacy_markers(&[(30, "cue_half".into())], 60.0);
        doc.import_legacy_markers(&[(30, "cue_half".into())], 60.0); // idempotent
        assert_eq!(doc.events.len(), 4);
        doc.import_camera_cut_track(&[("Wide".into(), 0.0, 2.0), ("Wide".into(), 0.0, 2.0)]);
        assert_eq!(doc.cameras.len(), 1);
        assert_eq!(doc.cuts.len(), 1);
    }

    #[test]
    fn env_sample_none_when_empty() {
        let mut doc = SequencerDoc::default();
        let empty = doc.sample_env(1.0);
        assert_eq!(empty.time_of_day, None);
        assert_eq!(empty.postfx_blend, None);
        assert_eq!(empty.fade, None);
        assert_eq!(empty.letterbox, None);

        doc.env.fade.set_key(0.0, 0.0, Interpolation::Linear);
        doc.env.fade.set_key(2.0, 1.0, Interpolation::Linear);
        let partial = doc.sample_env(1.0);
        assert_eq!(partial.time_of_day, None);
        assert_eq!(partial.postfx_blend, None);
        assert_eq!(partial.letterbox, None);
        assert!((partial.fade.unwrap() - 0.5).abs() < 1e-5);
    }

    #[test]
    fn cutscene_blend_in_out_and_finish() {
        let seq = Sequence::demo();
        let mut doc = SequencerDoc::default();
        let cut_pose = CameraPose {
            position: Vec3::new(10.0, 4.0, 0.0),
            target: Vec3::new(0.0, 1.0, 0.0),
            fov_degrees: 40.0,
            roll_degrees: 0.0,
        };
        let mut track = CameraTrack::default();
        track.set_key(0.0, cut_pose, Interpolation::Linear);
        let cam_id = doc.add_camera("HeroCam", track, 50.0);
        doc.add_cut(cam_id, 0.0, 2.0, 0.0);
        doc.add_event(
            1.0,
            SequencerEventKind::Subtitle {
                speaker: "Guide".into(),
                text: "Look ahead.".into(),
                seconds: 2.0,
            },
            "Sub1",
        );
        doc.clips.push(CutsceneClipDef {
            name: "intro".into(),
            start: 0.0,
            end: 2.0,
            lock_input: true,
            letterbox_aspect: 2.39,
            blend_in_s: 0.5,
            blend_out_s: 0.5,
            skippable: true,
            return_camera: ReturnCamera::Player,
        });

        let gameplay_pose = CameraPose {
            position: Vec3::new(0.0, 2.0, 0.0),
            target: Vec3::new(0.0, 1.0, -5.0),
            fov_degrees: 70.0,
            roll_degrees: 0.0,
        };

        let mut player = CutscenePlayer::new();
        assert!(!player.is_active());
        assert!(!player.locks_input(&doc));
        assert!(player.start(&doc, "intro", gameplay_pose));
        assert!(player.is_active());
        assert!(player.locks_input(&doc));
        assert_eq!(player.state(), CutsceneState::BlendingIn);
        assert_eq!(player.active_clip_name(), Some("intro"));

        // Halfway through blend-in (0.25s / 0.5s -> smoothstep = 0.5)
        let f_in = player.tick(&doc, &seq, 0.25, gameplay_pose);
        assert!(!f_in.finished);
        assert_eq!(player.state(), CutsceneState::BlendingIn);
        assert!((f_in.camera.unwrap().position.x - 5.0).abs() < 1e-3);
        assert!(f_in.letterbox > 0.5 && f_in.letterbox < 2.39);
        assert!(f_in.fired.is_empty());

        // Complete blend-in -> transitions to Playing
        let f_in_done = player.tick(&doc, &seq, 0.25, gameplay_pose);
        assert!(!f_in_done.finished);
        assert_eq!(player.state(), CutsceneState::Playing);

        // Play across t = 1.0 -> fires subtitle event once
        let f_play1 = player.tick(&doc, &seq, 1.2, gameplay_pose);
        assert_eq!(player.state(), CutsceneState::Playing);
        assert_eq!(f_play1.fired.len(), 1);
        assert!((f_play1.letterbox - 2.39).abs() < 1e-4);
        assert!((f_play1.actor_time - 1.2).abs() < 1e-5);
        assert!((f_play1.camera.unwrap().position.x - 10.0).abs() < 1e-3);

        // Reach clip end (t = 2.0) -> transitions to BlendingOut
        let f_play2 = player.tick(&doc, &seq, 0.8, gameplay_pose);
        assert!(!f_play2.finished);
        assert_eq!(player.state(), CutsceneState::BlendingOut);
        assert!(f_play2.fired.is_empty());

        // Halfway through blend-out -> halfway back to gameplay_pose
        let f_out1 = player.tick(&doc, &seq, 0.25, gameplay_pose);
        assert!(!f_out1.finished);
        assert_eq!(player.state(), CutsceneState::BlendingOut);
        assert!((f_out1.camera.unwrap().position.x - 5.0).abs() < 1e-3);
        assert!(f_out1.letterbox > 0.5 && f_out1.letterbox < 2.39);

        // Complete blend-out -> Finished
        let f_done = player.tick(&doc, &seq, 0.25, gameplay_pose);
        assert!(f_done.finished);
        assert_eq!(player.state(), CutsceneState::Finished);
        assert!(!player.is_active());
        assert!(!player.locks_input(&doc));
        assert_eq!(f_done.letterbox, 0.0);
        assert_eq!(f_done.fade, 0.0);
        assert!((f_done.camera.unwrap().position - gameplay_pose.position).length() < 1e-3);
    }

    #[test]
    fn cutscene_does_not_mutate_sequence() {
        let mut seq = Sequence::demo();
        let mut doc = SequencerDoc::default();
        doc.clips.push(CutsceneClipDef {
            name: "reveal".into(),
            start: 0.0,
            end: 3.0,
            lock_input: true,
            letterbox_aspect: 2.39,
            blend_in_s: 0.2,
            blend_out_s: 0.2,
            skippable: true,
            return_camera: ReturnCamera::Player,
        });
        doc.add_event(
            1.5,
            SequencerEventKind::FireLogicEvent {
                name: "door_open".into(),
            },
            "Door",
        );
        doc.write_to(&mut seq);

        let before_json = serde_json::to_string(&seq).expect("before json");
        let loaded_doc = SequencerDoc::from_sequence(&seq);
        let gameplay_pose = CameraPose::default();
        let mut player = CutscenePlayer::new();
        assert!(player.start(&loaded_doc, "reveal", gameplay_pose));
        for _ in 0..40 {
            let frame = player.tick(&loaded_doc, &seq, 0.1, gameplay_pose);
            if frame.finished {
                break;
            }
        }
        let _eval = seq.evaluate_named_clip(&seq.name, 1.5);
        let after_json = serde_json::to_string(&seq).expect("after json");
        assert_eq!(before_json, after_json);
    }

    #[test]
    fn cutscene_skip_jumps_to_blend_out() {
        let seq = Sequence::demo();
        let mut doc = SequencerDoc::default();
        doc.clips.push(CutsceneClipDef {
            name: "skippable_clip".into(),
            start: 0.0,
            end: 10.0,
            lock_input: true,
            letterbox_aspect: 2.39,
            blend_in_s: 0.0,
            blend_out_s: 0.5,
            skippable: true,
            return_camera: ReturnCamera::Player,
        });
        doc.clips.push(CutsceneClipDef {
            name: "unskippable_clip".into(),
            start: 0.0,
            end: 5.0,
            lock_input: true,
            letterbox_aspect: 0.0,
            blend_in_s: 0.0,
            blend_out_s: 0.5,
            skippable: false,
            return_camera: ReturnCamera::Player,
        });

        let gp = CameraPose::default();
        let mut player = CutscenePlayer::new();
        assert!(player.start(&doc, "skippable_clip", gp));
        assert_eq!(player.state(), CutsceneState::Playing);
        player.tick(&doc, &seq, 1.0, gp);
        assert_eq!(player.state(), CutsceneState::Playing);

        player.skip();
        assert_eq!(player.state(), CutsceneState::BlendingOut);
        assert!(player.is_active());
        let f_mid = player.tick(&doc, &seq, 0.25, gp);
        assert!(!f_mid.finished);
        assert_eq!(player.state(), CutsceneState::BlendingOut);
        let f_end = player.tick(&doc, &seq, 0.25, gp);
        assert!(f_end.finished);
        assert_eq!(player.state(), CutsceneState::Finished);

        // Non-skippable clip ignores skip()
        assert!(player.start(&doc, "unskippable_clip", gp));
        player.skip();
        assert_eq!(player.state(), CutsceneState::Playing);
        player.stop();
        assert_eq!(player.state(), CutsceneState::Idle);
        assert!(!player.is_active());
    }

    #[test]
    fn audio_clip_legacy_json_roundtrip_and_modular_sources() {
        let legacy_json = r#"{"name":"IntroBeat","path":".local/demo_beat.wav","start_time":1.25,"volume":0.8}"#;
        let clip: AudioTrackClip = serde_json::from_str(legacy_json).expect("legacy audio clip");
        assert_eq!(clip.name, "IntroBeat");
        assert_eq!(clip.track_id, 1);
        assert!((clip.pitch - 1.0).abs() < 1e-6);
        assert!(clip.follow_time_scale);
        assert_eq!(
            clip.effective_source(),
            AudioSource::CustomFile {
                path: ".local/demo_beat.wav".to_string()
            }
        );

        let mut seq = Sequence::demo();
        let mc_id = seq.add_audio_clip(AudioTrackClip::new_minecraft(
            0,
            1,
            "Floor Shatter",
            "block.deepslate.break",
            42,
            6.2,
            Some("cave_floor_break"),
        ));
        assert!(mc_id > 0);
        let mc_clip = seq.audio_clip_by_id(mc_id).expect("mc clip");
        assert_eq!(
            mc_clip.effective_source(),
            AudioSource::MinecraftEvent {
                event_id: "minecraft:block.deepslate.break".to_string(),
                variant_seed: 42
            }
        );

        // Verify split at playhead creates two valid adjacent clips.
        let mut long_clip = AudioTrackClip::new_custom(0, 3, "Music", "music.ogg", 0.0);
        long_clip.duration = Some(4.0);
        let long_id = seq.add_audio_clip(long_clip);
        let right_id = seq
            .split_audio_clip_at(long_id, 1.5, Some(4.0))
            .expect("split clip");
        let left = seq.audio_clip_by_id(long_id).unwrap();
        let right = seq.audio_clip_by_id(right_id).unwrap();
        assert!((left.effective_duration(Some(4.0)) - 1.5).abs() < 1e-5);
        assert!((right.start_time - 1.5).abs() < 1e-5);
        assert!((right.effective_duration(Some(4.0)) - 2.5).abs() < 1e-5);

        // Verify mute/solo audibility logic.
        assert!(seq.is_audio_track_audible(1));
        seq.audio_track_by_id_mut(3).unwrap().solo = true;
        assert!(!seq.is_audio_track_audible(1));
        assert!(seq.is_audio_track_audible(3));
    }

    #[test]
    fn nla_strips_crossfade_bone_mask_override_layer_and_legacy_rig_compat() {
        let mut clips = AnimationClipLibrary::with_starters();

        // Build two deterministic clips for exact quaternion crossfade testing:
        // Clip A holds RightArm at +60 deg X; Clip B holds RightArm at -60 deg X.
        let mut clip_a = AnimationClip::empty("ArmPos60", ClipTargetKind::Humanoid7, 2.0, false);
        clip_a.id = "arm_pos_60".to_string();
        clip_a.set_bone_rot_key("RightArm", 0.0, Vec3::new(60.0, 0.0, 0.0), Interpolation::Linear);
        clip_a.set_bone_rot_key("RightArm", 2.0, Vec3::new(60.0, 0.0, 0.0), Interpolation::Linear);
        clip_a.set_bone_rot_key("LeftLeg", 0.0, Vec3::new(35.0, 0.0, 0.0), Interpolation::Linear);
        clip_a.set_bone_rot_key("LeftLeg", 2.0, Vec3::new(35.0, 0.0, 0.0), Interpolation::Linear);

        let mut clip_b = AnimationClip::empty("ArmNeg60", ClipTargetKind::Humanoid7, 2.0, false);
        clip_b.id = "arm_neg_60".to_string();
        clip_b.set_bone_rot_key("RightArm", 0.0, Vec3::new(-60.0, 0.0, 0.0), Interpolation::Linear);
        clip_b.set_bone_rot_key("RightArm", 2.0, Vec3::new(-60.0, 0.0, 0.0), Interpolation::Linear);
        clip_b.set_bone_rot_key("LeftLeg", 0.0, Vec3::new(-40.0, 0.0, 0.0), Interpolation::Linear);
        clip_b.set_bone_rot_key("LeftLeg", 2.0, Vec3::new(-40.0, 0.0, 0.0), Interpolation::Linear);

        clips.add_or_replace_with_scope(clip_a, ClipScope::Project);
        clips.add_or_replace_with_scope(clip_b, ClipScope::Project);

        // 1. Overlapping strips crossfading 50/50 at t = 1.5 via Quat::slerp
        let mut rig = RigTrack {
            name: "NlaActor".to_string(),
            ..Default::default()
        };
        let strip_a = NlaStrip {
            id: 1,
            clip_id: "arm_pos_60".to_string(),
            start_s: 0.0,
            duration_s: 2.0,
            blend_out_s: 1.0, // ramps 1 -> 0 across [1.0..2.0], weight 0.5 at t = 1.5
            ..Default::default()
        };
        let strip_b = NlaStrip {
            id: 2,
            clip_id: "arm_neg_60".to_string(),
            start_s: 1.0,
            duration_s: 2.0,
            blend_in_s: 1.0, // ramps 0 -> 1 across [1.0..2.0], weight 0.5 at t = 1.5
            ..Default::default()
        };
        assert!((strip_a.weight_at(1.5) - 0.5).abs() < 1e-4);
        assert!((strip_b.weight_at(1.5) - 0.5).abs() < 1e-4);
        assert_eq!(strip_a.weight_at(2.5), 0.0);

        rig.add_nla_strip(strip_a);
        rig.add_nla_strip(strip_b);

        let bones_mid = rig.evaluate_bones_with_clips(1.5, &clips);
        let rarm_mid = bones_mid.iter().find(|b| b.id == BoneId::RightArm).unwrap();
        // Slerp halfway between +60 deg and -60 deg around X is ~0 deg!
        assert!(
            rarm_mid.local_rotation_deg.x.abs() < 1e-2,
            "expected ~0 deg midpoint, got {}",
            rarm_mid.local_rotation_deg.x
        );
        let meshes_mid = rig.evaluate_mesh_parts_with_clips(1.5, &clips);
        assert!(!meshes_mid.is_empty());

        // 2. BoneMask::UpperBody layered over FullBody leaves legs untouched!
        let mut masked_rig = RigTrack {
            name: "MaskedActor".to_string(),
            ..Default::default()
        };
        masked_rig.add_nla_strip(NlaStrip {
            clip_id: "arm_pos_60".to_string(),
            start_s: 0.0,
            duration_s: 2.0,
            mask: BoneMask::FullBody,
            ..Default::default()
        });
        masked_rig.add_nla_strip(NlaStrip {
            clip_id: "arm_neg_60".to_string(),
            start_s: 0.0,
            duration_s: 2.0,
            mask: BoneMask::UpperBody,
            ..Default::default()
        });
        let masked_bones = masked_rig.evaluate_bones_with_clips(0.5, &clips);
        let masked_rarm = masked_bones.iter().find(|b| b.id == BoneId::RightArm).unwrap();
        let masked_lleg = masked_bones.iter().find(|b| b.id == BoneId::LeftLeg).unwrap();
        assert!(
            (masked_rarm.local_rotation_deg.x - (-60.0)).abs() < 1e-2,
            "UpperBody strip should drive RightArm to -60, got {}",
            masked_rarm.local_rotation_deg.x
        );
        assert!(
            (masked_lleg.local_rotation_deg.x - 35.0).abs() < 1e-2,
            "UpperBody strip must leave LeftLeg at base strip's +35, got {}",
            masked_lleg.local_rotation_deg.x
        );

        // 3. Override layer: additive mode (default true) adds scene tweak on top of NLA
        let mut override_rig = RigTrack {
            name: "OverrideActor".to_string(),
            override_additive: true,
            ..Default::default()
        };
        override_rig.add_nla_strip(NlaStrip {
            clip_id: "arm_pos_60".to_string(),
            start_s: 0.0,
            duration_s: 2.0,
            ..Default::default()
        });
        override_rig.set_bone_rotation(
            BoneId::RightArm,
            0.5,
            Vec3::new(15.0, 0.0, 0.0),
            Interpolation::Linear,
        );
        let add_bones = override_rig.evaluate_bones_with_clips(0.5, &clips);
        let add_rarm = add_bones.iter().find(|b| b.id == BoneId::RightArm).unwrap();
        assert!(
            (add_rarm.local_rotation_deg.x - 75.0).abs() < 1e-2,
            "additive override should compose 60 + 15 = 75, got {}",
            add_rarm.local_rotation_deg.x
        );

        // Replace mode (override_additive = false): keyed bone overrides NLA, unkeyed leg keeps NLA
        override_rig.override_additive = false;
        let rep_bones = override_rig.evaluate_bones_with_clips(0.5, &clips);
        let rep_rarm = rep_bones.iter().find(|b| b.id == BoneId::RightArm).unwrap();
        let rep_lleg = rep_bones.iter().find(|b| b.id == BoneId::LeftLeg).unwrap();
        assert!((rep_rarm.local_rotation_deg.x - 15.0).abs() < 1e-2);
        assert!((rep_lleg.local_rotation_deg.x - 35.0).abs() < 1e-2);

        // 4. Backward compatibility with legacy RigTrack JSON lacking nla_strips & override_additive
        let legacy_rig_json = r#"{
            "name": "LegacySteve",
            "root_position": { "x": { "keys": [] }, "y": { "keys": [] }, "z": { "keys": [] } },
            "bone_rotations_deg": {}
        }"#;
        let restored: RigTrack =
            serde_json::from_str(legacy_rig_json).expect("legacy RigTrack JSON parses");
        assert_eq!(restored.name, "LegacySteve");
        assert!(restored.nla_strips.is_empty());
        assert!(restored.override_additive);
    }
}
