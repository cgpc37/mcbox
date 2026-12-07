//! Configurable, deterministic, 100% safe-Rust physics simulation engine for dynamic rigid-body
//! Minecraft blocks and articulated 6-part Verlet character ragdolls colliding against live
//! Minecraft 26.3 solid voxels (`is_solid: impl Fn(IVec3) -> bool`).
//!
//! Designed to be toggled on at any time from the Studio Physics inspector ([`draw_physics_panel`])
//! and rendered solidly inside Horizon via [`PhysicsBlock::world_matrix`] and
//! [`RagdollBody::limbs`].

use egui::{CornerRadius, RichText, Stroke, Ui};
use glam::{IVec3, Mat4, Quat, Vec3};
use serde::{Deserialize, Serialize};
use studio_ui_kit::{
    BG_VOID, BORDER_SUBTLE, ButtonRole, CHIP_RADIUS_U8, PillTone, TEXT_PRIMARY, TEXT_SECONDARY,
    collapsible_section, property_slider, status_pill, styled_button,
};

const DEFAULT_BLOCK_HALF_EXTENT: f32 = 0.48;
const RAGDOLL_SOLVER_ITERS: usize = 4;
const MAX_SUBSTEP_DT: f32 = 1.0 / 60.0;
const IMPACT_SPEED_THRESHOLD: f32 = 2.2;
const SLEEP_TIME_THRESHOLD_S: f32 = 0.42;

fn default_gravity() -> f32 {
    22.0
}

fn default_restitution() -> f32 {
    0.38
}

fn default_friction() -> f32 {
    0.78
}

fn default_air_drag() -> f32 {
    0.04
}

fn default_ragdoll_stiffness() -> f32 {
    0.85
}

/// Global user-configurable parameters for [`PhysicsSimWorld`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PhysicsConfig {
    /// Master toggle (`false` by default — user turns physics ON whenever desired).
    pub enabled: bool,
    /// Downward gravitational acceleration in m/s² (default `22.0`).
    #[serde(default = "default_gravity")]
    pub gravity: f32,
    /// Bounce factor in `0.0..=0.95` (default `0.38`).
    #[serde(default = "default_restitution")]
    pub restitution: f32,
    /// Surface contact friction in `0.0..=1.0` (default `0.78`).
    #[serde(default = "default_friction")]
    pub friction: f32,
    /// Linear aerodynamic damping coefficient (default `0.04`).
    #[serde(default = "default_air_drag")]
    pub air_drag: f32,
    /// Ragdoll distance-constraint stiffness in `0.1..=1.0` (default `0.85`).
    #[serde(default = "default_ragdoll_stiffness")]
    pub ragdoll_stiffness: f32,
}

impl Default for PhysicsConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            gravity: default_gravity(),
            restitution: default_restitution(),
            friction: default_friction(),
            air_drag: default_air_drag(),
            ragdoll_stiffness: default_ragdoll_stiffness(),
        }
    }
}

impl PhysicsConfig {
    /// Returns a sanitized copy with every numeric parameter clamped to stable ranges.
    pub fn sanitized(&self) -> Self {
        Self {
            enabled: self.enabled,
            gravity: self.gravity.clamp(0.0, 80.0),
            restitution: self.restitution.clamp(0.0, 0.95),
            friction: self.friction.clamp(0.0, 1.0),
            air_drag: self.air_drag.clamp(0.0, 0.5),
            ragdoll_stiffness: self.ragdoll_stiffness.clamp(0.1, 1.0),
        }
    }
}

/// Discrete feedback returned by [`PhysicsSimWorld::step`] for host SFX/VFX hooks.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PhysicsEvents {
    /// Number of high-energy collisions against solid blocks during this step.
    pub impacts: u32,
    /// Strongest impact speed (m/s) observed during this step.
    pub max_impact_speed: f32,
}

impl PhysicsEvents {
    #[inline]
    fn record_impact(&mut self, speed: f32) {
        if speed >= IMPACT_SPEED_THRESHOLD {
            self.impacts = self.impacts.saturating_add(1);
            if speed > self.max_impact_speed {
                self.max_impact_speed = speed;
            }
        }
    }
}

/// Dynamic rigid-body Minecraft block with gravity, drag, bounce, friction, and tumble torque.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PhysicsBlock {
    pub id: u64,
    pub block_id: String,
    pub color_rgb: [f32; 3],
    pub pos: Vec3,
    pub vel: Vec3,
    pub rot: Quat,
    pub angular_vel: Vec3,
    pub half_extents: Vec3,
    pub restitution: f32,
    pub sleeping: bool,
    #[serde(default)]
    pub sleep_timer: f32,
}

impl PhysicsBlock {
    /// Creates a new dynamic block with standard `0.48` half extents.
    pub fn new(
        id: u64,
        block_id: impl Into<String>,
        color_rgb: [f32; 3],
        pos: Vec3,
        vel: Vec3,
        restitution: f32,
    ) -> Self {
        Self {
            id,
            block_id: block_id.into(),
            color_rgb,
            pos,
            vel,
            rot: Quat::IDENTITY,
            angular_vel: Vec3::ZERO,
            half_extents: Vec3::splat(DEFAULT_BLOCK_HALF_EXTENT),
            restitution: restitution.clamp(0.0, 0.95),
            sleeping: false,
            sleep_timer: 0.0,
        }
    }

    /// World-space transform matrix ready for solid 3D rendering in `studio-engine`.
    #[inline]
    pub fn world_matrix(&self) -> Mat4 {
        Mat4::from_rotation_translation(self.rot.normalize(), self.pos)
    }

    /// Full box extents (`half_extents * 2.0`).
    #[inline]
    pub fn size(&self) -> Vec3 {
        self.half_extents * 2.0
    }

    /// Wakes a sleeping block so it immediately resumes dynamic simulation.
    #[inline]
    pub fn wake(&mut self) {
        self.sleeping = false;
        self.sleep_timer = 0.0;
    }
}

/// Named anatomical joints inside a [`RagdollBody`] Verlet particle skeleton.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(usize)]
pub enum RagdollJoint {
    Pelvis = 0,
    Chest = 1,
    Head = 2,
    LeftShoulder = 3,
    RightShoulder = 4,
    LeftHand = 5,
    RightHand = 6,
    LeftKnee = 7,
    RightKnee = 8,
    LeftFoot = 9,
    RightFoot = 10,
}

impl RagdollJoint {
    pub const COUNT: usize = 11;

    pub const ALL: [Self; Self::COUNT] = [
        Self::Pelvis,
        Self::Chest,
        Self::Head,
        Self::LeftShoulder,
        Self::RightShoulder,
        Self::LeftHand,
        Self::RightHand,
        Self::LeftKnee,
        Self::RightKnee,
        Self::LeftFoot,
        Self::RightFoot,
    ];

    #[inline]
    pub const fn index(self) -> usize {
        self as usize
    }
}

/// A single Verlet integration particle representing one joint of a [`RagdollBody`].
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct RagdollParticle {
    pub pos: Vec3,
    pub prev_pos: Vec3,
    pub radius: f32,
    pub inv_mass: f32,
}

impl RagdollParticle {
    #[inline]
    pub fn new(pos: Vec3, radius: f32, inv_mass: f32) -> Self {
        Self {
            pos,
            prev_pos: pos,
            radius,
            inv_mass,
        }
    }
}

/// Distance constraint linking two Verlet particles in a [`RagdollBody`].
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct RagdollConstraint {
    pub a: usize,
    pub b: usize,
    pub min_dist: f32,
    pub max_dist: f32,
    pub stiffness_scale: f32,
}

impl RagdollConstraint {
    #[inline]
    fn exact(a: RagdollJoint, b: RagdollJoint, dist: f32, stiffness_scale: f32) -> Self {
        Self {
            a: a.index(),
            b: b.index(),
            min_dist: dist,
            max_dist: dist,
            stiffness_scale,
        }
    }

    #[inline]
    fn range(
        a: RagdollJoint,
        b: RagdollJoint,
        min_dist: f32,
        max_dist: f32,
        stiffness_scale: f32,
    ) -> Self {
        Self {
            a: a.index(),
            b: b.index(),
            min_dist,
            max_dist,
            stiffness_scale,
        }
    }
}

/// One of the 6 articulated rendered Minecraft humanoid limb boxes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RagdollLimbKind {
    Head,
    Torso,
    LeftArm,
    RightArm,
    LeftLeg,
    RightLeg,
}

impl RagdollLimbKind {
    pub const ALL: [Self; 6] = [
        Self::Head,
        Self::Torso,
        Self::LeftArm,
        Self::RightArm,
        Self::LeftLeg,
        Self::RightLeg,
    ];
}

/// Solid render-ready limb segment produced by [`RagdollBody::limbs`] for `studio-engine`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RagdollLimb {
    pub kind: RagdollLimbKind,
    pub world: Mat4,
    pub size: Vec3,
    pub color_rgb: [f32; 3],
}

/// Articulated 6-part Minecraft humanoid Verlet ragdoll colliding against real voxels.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RagdollBody {
    pub id: u64,
    pub skin_name: String,
    pub particles: Vec<RagdollParticle>,
    pub constraints: Vec<RagdollConstraint>,
    pub skin_color: [f32; 3],
    pub shirt_color: [f32; 3],
    pub pants_color: [f32; 3],
}

impl RagdollBody {
    /// Spawns a standing Minecraft humanoid ragdoll whose feet rest at `feet_pos` with an initial
    /// world-space velocity impulse.
    pub fn spawn(
        id: u64,
        feet_pos: Vec3,
        skin_name: impl Into<String>,
        initial_impulse: Vec3,
        dt_hint: f32,
    ) -> Self {
        let skin_name = skin_name.into();
        let (skin_color, shirt_color, pants_color) = palette_for_skin(&skin_name);
        let step_dt = dt_hint.clamp(1.0 / 120.0, 1.0 / 30.0);

        // Local Minecraft Steve joint offsets above feet_pos (total standing height ~1.98m).
        let offsets: [(Vec3, f32, f32); RagdollJoint::COUNT] = [
            (Vec3::new(0.0, 0.78, 0.0), 0.17, 0.75),    // Pelvis
            (Vec3::new(0.0, 1.46, 0.0), 0.19, 0.75),    // Chest
            (Vec3::new(0.0, 1.76, 0.0), 0.24, 1.00),    // Head
            (Vec3::new(-0.34, 1.42, 0.0), 0.13, 1.00),  // LeftShoulder
            (Vec3::new(0.34, 1.42, 0.0), 0.13, 1.00),   // RightShoulder
            (Vec3::new(-0.39, 0.74, 0.04), 0.12, 1.25), // LeftHand
            (Vec3::new(0.39, 0.74, -0.04), 0.12, 1.25), // RightHand
            (Vec3::new(-0.14, 0.42, 0.03), 0.13, 1.05), // LeftKnee
            (Vec3::new(0.14, 0.42, -0.02), 0.13, 1.05), // RightKnee
            (Vec3::new(-0.14, 0.12, 0.0), 0.12, 1.15),  // LeftFoot
            (Vec3::new(0.14, 0.12, 0.0), 0.12, 1.15),   // RightFoot
        ];

        let mut particles = Vec::with_capacity(RagdollJoint::COUNT);
        for (idx, (off, radius, inv_mass)) in offsets.iter().enumerate() {
            let world_p = feet_pos + *off;
            // Subtle upper-body torque variation so ragdolls collapse dynamically rather than rigidly.
            let spin_bias = if idx == RagdollJoint::Head.index() || idx == RagdollJoint::Chest.index()
            {
                Vec3::new(0.35, 0.15, -0.25)
            } else if idx == RagdollJoint::LeftHand.index() {
                Vec3::new(-0.4, 0.25, 0.3)
            } else if idx == RagdollJoint::RightHand.index() {
                Vec3::new(0.4, 0.25, -0.3)
            } else {
                Vec3::ZERO
            };
            let v = initial_impulse + spin_bias;
            particles.push(RagdollParticle {
                pos: world_p,
                prev_pos: world_p - v * step_dt,
                radius: *radius,
                inv_mass: *inv_mass,
            });
        }

        let dist = |a: RagdollJoint, b: RagdollJoint| -> f32 {
            offsets[a.index()].0.distance(offsets[b.index()].0)
        };

        let constraints = vec![
            // Spine & torso box bracing
            RagdollConstraint::exact(RagdollJoint::Pelvis, RagdollJoint::Chest, dist(RagdollJoint::Pelvis, RagdollJoint::Chest), 1.0),
            RagdollConstraint::exact(RagdollJoint::Chest, RagdollJoint::Head, dist(RagdollJoint::Chest, RagdollJoint::Head), 1.0),
            RagdollConstraint::exact(RagdollJoint::Chest, RagdollJoint::LeftShoulder, dist(RagdollJoint::Chest, RagdollJoint::LeftShoulder), 1.0),
            RagdollConstraint::exact(RagdollJoint::Chest, RagdollJoint::RightShoulder, dist(RagdollJoint::Chest, RagdollJoint::RightShoulder), 1.0),
            RagdollConstraint::exact(RagdollJoint::LeftShoulder, RagdollJoint::RightShoulder, dist(RagdollJoint::LeftShoulder, RagdollJoint::RightShoulder), 0.95),
            RagdollConstraint::exact(RagdollJoint::Pelvis, RagdollJoint::LeftShoulder, dist(RagdollJoint::Pelvis, RagdollJoint::LeftShoulder), 0.9),
            RagdollConstraint::exact(RagdollJoint::Pelvis, RagdollJoint::RightShoulder, dist(RagdollJoint::Pelvis, RagdollJoint::RightShoulder), 0.9),
            // Neck stabilization so head stays proudly attached to upper torso
            RagdollConstraint::range(RagdollJoint::Head, RagdollJoint::LeftShoulder, 0.36, 0.56, 0.65),
            RagdollConstraint::range(RagdollJoint::Head, RagdollJoint::RightShoulder, 0.36, 0.56, 0.65),
            RagdollConstraint::range(RagdollJoint::Pelvis, RagdollJoint::Head, 0.84, 1.06, 0.7),
            // Arms
            RagdollConstraint::exact(RagdollJoint::LeftShoulder, RagdollJoint::LeftHand, dist(RagdollJoint::LeftShoulder, RagdollJoint::LeftHand), 1.0),
            RagdollConstraint::exact(RagdollJoint::RightShoulder, RagdollJoint::RightHand, dist(RagdollJoint::RightShoulder, RagdollJoint::RightHand), 1.0),
            // Legs (2-segment hip->knee->foot + natural knee bend limit)
            RagdollConstraint::exact(RagdollJoint::Pelvis, RagdollJoint::LeftKnee, dist(RagdollJoint::Pelvis, RagdollJoint::LeftKnee), 1.0),
            RagdollConstraint::exact(RagdollJoint::Pelvis, RagdollJoint::RightKnee, dist(RagdollJoint::Pelvis, RagdollJoint::RightKnee), 1.0),
            RagdollConstraint::exact(RagdollJoint::LeftKnee, RagdollJoint::LeftFoot, dist(RagdollJoint::LeftKnee, RagdollJoint::LeftFoot), 1.0),
            RagdollConstraint::exact(RagdollJoint::RightKnee, RagdollJoint::RightFoot, dist(RagdollJoint::RightKnee, RagdollJoint::RightFoot), 1.0),
            RagdollConstraint::range(RagdollJoint::Pelvis, RagdollJoint::LeftFoot, 0.44, 0.76, 0.6),
            RagdollConstraint::range(RagdollJoint::Pelvis, RagdollJoint::RightFoot, 0.44, 0.76, 0.6),
            // Anti-collapse lateral leg spacing
            RagdollConstraint::range(RagdollJoint::LeftKnee, RagdollJoint::RightKnee, 0.22, 0.72, 0.5),
            RagdollConstraint::range(RagdollJoint::LeftFoot, RagdollJoint::RightFoot, 0.18, 0.95, 0.4),
        ];

        Self {
            id,
            skin_name,
            particles,
            constraints,
            skin_color,
            shirt_color,
            pants_color,
        }
    }

    /// Returns the world position of a named anatomical joint.
    #[inline]
    pub fn joint_pos(&self, joint: RagdollJoint) -> Vec3 {
        self.particles
            .get(joint.index())
            .map(|p| p.pos)
            .unwrap_or(Vec3::ZERO)
    }

    /// Returns the approximate center of mass (midpoint between pelvis and chest).
    #[inline]
    pub fn center(&self) -> Vec3 {
        (self.joint_pos(RagdollJoint::Pelvis) + self.joint_pos(RagdollJoint::Chest)) * 0.5
    }

    /// Computes the 6 articulated solid render-ready Minecraft character limb boxes
    /// (`Head`, `Torso`, `LeftArm`, `RightArm`, `LeftLeg`, `RightLeg`).
    pub fn limbs(&self) -> [RagdollLimb; 6] {
        let pelvis = self.joint_pos(RagdollJoint::Pelvis);
        let chest = self.joint_pos(RagdollJoint::Chest);
        let head = self.joint_pos(RagdollJoint::Head);
        let l_sh = self.joint_pos(RagdollJoint::LeftShoulder);
        let r_sh = self.joint_pos(RagdollJoint::RightShoulder);
        let l_hand = self.joint_pos(RagdollJoint::LeftHand);
        let r_hand = self.joint_pos(RagdollJoint::RightHand);
        let l_foot = self.joint_pos(RagdollJoint::LeftFoot);
        let r_foot = self.joint_pos(RagdollJoint::RightFoot);

        let body_right_hint = (r_sh - l_sh).normalize_or(Vec3::X);
        let torso_world = segment_transform(pelvis, chest, body_right_hint);
        let torso_right = torso_world.x_axis.truncate().normalize_or(Vec3::X);

        let head_center = chest + (head - chest).normalize_or(Vec3::Y) * 0.28;
        let head_world = basis_transform(
            head_center,
            (head - chest).normalize_or(Vec3::Y),
            torso_right,
        );

        let left_arm_world = segment_transform(l_hand, l_sh, torso_right);
        let right_arm_world = segment_transform(r_hand, r_sh, torso_right);

        let l_hip = pelvis - torso_right * 0.13;
        let r_hip = pelvis + torso_right * 0.13;
        let left_leg_world = segment_transform(l_foot, l_hip, torso_right);
        let right_leg_world = segment_transform(r_foot, r_hip, torso_right);

        [
            RagdollLimb {
                kind: RagdollLimbKind::Head,
                world: head_world,
                size: Vec3::new(0.48, 0.48, 0.48),
                color_rgb: self.skin_color,
            },
            RagdollLimb {
                kind: RagdollLimbKind::Torso,
                world: torso_world,
                size: Vec3::new(0.50, 0.72, 0.26),
                color_rgb: self.shirt_color,
            },
            RagdollLimb {
                kind: RagdollLimbKind::LeftArm,
                world: left_arm_world,
                size: Vec3::new(0.24, 0.72, 0.24),
                color_rgb: self.shirt_color,
            },
            RagdollLimb {
                kind: RagdollLimbKind::RightArm,
                world: right_arm_world,
                size: Vec3::new(0.24, 0.72, 0.24),
                color_rgb: self.shirt_color,
            },
            RagdollLimb {
                kind: RagdollLimbKind::LeftLeg,
                world: left_leg_world,
                size: Vec3::new(0.24, 0.74, 0.24),
                color_rgb: self.pants_color,
            },
            RagdollLimb {
                kind: RagdollLimbKind::RightLeg,
                world: right_leg_world,
                size: Vec3::new(0.24, 0.74, 0.24),
                color_rgb: self.pants_color,
            },
        ]
    }
}

/// Complete deterministic world container for dynamic rigid-body blocks & character ragdolls.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PhysicsSimWorld {
    pub config: PhysicsConfig,
    pub blocks: Vec<PhysicsBlock>,
    pub ragdolls: Vec<RagdollBody>,
    #[serde(default = "default_next_id")]
    next_id: u64,
    #[serde(default = "default_rng_state")]
    rng_state: u64,
}

fn default_next_id() -> u64 {
    1
}

fn default_rng_state() -> u64 {
    0x51A7_C0DE_1234_5678
}

impl Default for PhysicsSimWorld {
    fn default() -> Self {
        Self::new()
    }
}

impl PhysicsSimWorld {
    /// Creates an empty [`PhysicsSimWorld`] with default (disabled) [`PhysicsConfig`].
    pub fn new() -> Self {
        Self {
            config: PhysicsConfig::default(),
            blocks: Vec::new(),
            ragdolls: Vec::new(),
            next_id: default_next_id(),
            rng_state: default_rng_state(),
        }
    }

    /// Total count of active dynamic bodies (`blocks + ragdolls`).
    #[inline]
    pub fn body_count(&self) -> usize {
        self.blocks.len() + self.ragdolls.len()
    }

    /// Spawns a single dynamic rigid-body Minecraft block and returns its unique ID.
    pub fn spawn_block(
        &mut self,
        pos: Vec3,
        block_id: impl Into<String>,
        color_rgb: [f32; 3],
        initial_vel: Vec3,
    ) -> u64 {
        let id = self.alloc_id();
        let mut block = PhysicsBlock::new(
            id,
            block_id,
            color_rgb,
            pos,
            initial_vel,
            self.config.restitution,
        );
        // Subtle spin when launched with initial speed
        if initial_vel.length_squared() > 0.25 {
            block.angular_vel = Vec3::new(
                initial_vel.z * 0.45,
                (self.next_f32() - 0.5) * 2.4,
                -initial_vel.x * 0.45,
            );
        }
        self.blocks.push(block);
        id
    }

    /// Spawns a fun, collapsible tower/pile of `count` colorful Minecraft blocks around `center`.
    pub fn spawn_block_pile(&mut self, center: Vec3, count: usize) -> Vec<u64> {
        const PALETTE: [(&str, [f32; 3]); 8] = [
            ("minecraft:oak_planks", [0.76, 0.59, 0.36]),
            ("minecraft:bricks", [0.68, 0.32, 0.26]),
            ("minecraft:gold_block", [0.96, 0.80, 0.24]),
            ("minecraft:emerald_block", [0.22, 0.82, 0.42]),
            ("minecraft:diamond_block", [0.34, 0.86, 0.90]),
            ("minecraft:tnt", [0.85, 0.24, 0.20]),
            ("minecraft:stone_bricks", [0.54, 0.56, 0.58]),
            ("minecraft:copper_block", [0.78, 0.46, 0.32]),
        ];

        let mut ids = Vec::with_capacity(count);
        for i in 0..count {
            let layer = i / 4;
            let slot = i % 4;
            let gx = if slot % 2 == 0 { -0.52 } else { 0.52 };
            let gz = if slot < 2 { -0.52 } else { 0.52 };
            let jitter_x = (self.next_f32() - 0.5) * 0.16;
            let jitter_z = (self.next_f32() - 0.5) * 0.16;
            let pos = center
                + Vec3::new(
                    gx + jitter_x,
                    0.5 + layer as f32 * 1.02,
                    gz + jitter_z,
                );
            let vel = Vec3::new(
                (self.next_f32() - 0.5) * 1.4,
                0.25 + self.next_f32() * 0.8,
                (self.next_f32() - 0.5) * 1.4,
            );
            let (block_id, rgb) = PALETTE[i % PALETTE.len()];
            let id = self.spawn_block(pos, block_id, rgb, vel);
            ids.push(id);
        }
        ids
    }

    /// Spawns an articulated 6-part Minecraft character ragdoll at `pos` with `initial_impulse`.
    pub fn spawn_ragdoll(
        &mut self,
        pos: Vec3,
        skin_name: impl Into<String>,
        initial_impulse: Vec3,
    ) -> u64 {
        let id = self.alloc_id();
        let ragdoll = RagdollBody::spawn(id, pos, skin_name, initial_impulse, MAX_SUBSTEP_DT);
        self.ragdolls.push(ragdoll);
        id
    }

    /// Applies an explosive radial shockwave impulse to all dynamic blocks and ragdolls within `radius`.
    pub fn apply_radial_impulse(&mut self, center: Vec3, radius: f32, strength: f32) {
        let r = radius.max(0.25);
        let r_sq = r * r;

        let rng = &mut self.rng_state;
        for block in &mut self.blocks {
            let delta = block.pos - center;
            let dist_sq = delta.length_squared();
            if dist_sq <= r_sq {
                let dist = dist_sq.sqrt();
                let falloff = (1.0 - dist / r).clamp(0.0, 1.0);
                let dir = if dist > 1e-4 {
                    delta / dist
                } else {
                    Vec3::new(0.2, 0.95, 0.1).normalize()
                };
                let launch = (dir + Vec3::Y * 0.55).normalize() * (strength * (0.35 + 0.65 * falloff));
                block.vel += launch;
                block.angular_vel += Vec3::new(
                    (lcg_next_f32(rng) - 0.5) * strength * 0.9,
                    (lcg_next_f32(rng) - 0.5) * strength * 0.9,
                    (lcg_next_f32(rng) - 0.5) * strength * 0.9,
                );
                block.wake();
            }
        }

        for ragdoll in &mut self.ragdolls {
            let mut touched = false;
            for p in &mut ragdoll.particles {
                let delta = p.pos - center;
                let dist_sq = delta.length_squared();
                if dist_sq <= r_sq {
                    touched = true;
                    let dist = dist_sq.sqrt();
                    let falloff = (1.0 - dist / r).clamp(0.0, 1.0);
                    let dir = if dist > 1e-4 {
                        delta / dist
                    } else {
                        Vec3::new(0.15, 0.98, 0.1).normalize()
                    };
                    let impulse_vel =
                        (dir + Vec3::Y * 0.65).normalize() * (strength * (0.4 + 0.6 * falloff));
                    // Verlet velocity injection: shift prev_pos opposite to velocity * dt
                    p.prev_pos -= impulse_vel * MAX_SUBSTEP_DT;
                }
            }
            if touched {
                // Ensure upper limbs get dramatic ragdoll tumble spread
                if let Some(head) = ragdoll.particles.get_mut(RagdollJoint::Head.index()) {
                    head.prev_pos -= Vec3::new(
                        (lcg_next_f32(rng) - 0.5) * 0.08,
                        0.05,
                        (lcg_next_f32(rng) - 0.5) * 0.08,
                    );
                }
            }
        }
    }

    /// Removes all dynamic blocks and ragdolls from the simulation world.
    pub fn clear_all(&mut self) {
        self.blocks.clear();
        self.ragdolls.clear();
    }

    /// Steps all active blocks and ragdolls forward by `dt` seconds against solid Minecraft blocks.
    ///
    /// Does nothing and returns default events when `self.config.enabled == false`.
    pub fn step(&mut self, dt: f32, is_solid: impl Fn(IVec3) -> bool) -> PhysicsEvents {
        let mut events = PhysicsEvents::default();
        if !self.config.enabled || !dt.is_finite() || dt <= 0.0 {
            return events;
        }

        let cfg = self.config.sanitized();
        let clamped_dt = dt.min(0.08);
        let substeps = ((clamped_dt / MAX_SUBSTEP_DT).ceil() as usize).clamp(1, 5);
        let sub_dt = clamped_dt / substeps as f32;

        for _ in 0..substeps {
            self.step_blocks(sub_dt, &cfg, &is_solid, &mut events);
            self.resolve_block_pair_collisions(&cfg);
            self.step_ragdolls(sub_dt, &cfg, &is_solid, &mut events);
        }

        events
    }

    fn step_blocks(
        &mut self,
        sub_dt: f32,
        cfg: &PhysicsConfig,
        is_solid: &impl Fn(IVec3) -> bool,
        events: &mut PhysicsEvents,
    ) {
        let lin_drag = (1.0 - cfg.air_drag * sub_dt).clamp(0.0, 1.0);
        let ang_drag = (1.0 - (cfg.air_drag * 2.2) * sub_dt).clamp(0.0, 1.0);

        for block in &mut self.blocks {
            let he = block.half_extents;
            if block.sleeping {
                // Wake automatically if supporting floor block was mined away
                if !has_voxel_support(block.pos, he, is_solid) {
                    block.wake();
                } else {
                    continue;
                }
            }

            let bounce = block.restitution.clamp(0.0, 0.95);
            block.vel.y -= cfg.gravity * sub_dt;
            block.vel *= lin_drag;
            block.angular_vel *= ang_drag;

            let mut grounded = false;

            // --- Y Axis (Floor & Ceiling) ---
            let next_y = block.pos.y + block.vel.y * sub_dt;
            let x_min = (block.pos.x - he.x + 0.02).floor() as i32;
            let x_max = (block.pos.x + he.x - 0.02).floor() as i32;
            let z_min = (block.pos.z - he.z + 0.02).floor() as i32;
            let z_max = (block.pos.z + he.z - 0.02).floor() as i32;

            if block.vel.y <= 0.0 {
                let start_by = (block.pos.y - he.y).floor() as i32;
                let end_by = (next_y - he.y).floor() as i32;
                let mut hit_surface_y: Option<f32> = None;
                for by in (end_by..=start_by).rev() {
                    if any_solid_xz(x_min, x_max, z_min, z_max, by, is_solid) {
                        hit_surface_y = Some((by + 1) as f32);
                        break;
                    }
                }
                if let Some(surface_y) = hit_surface_y {
                    block.pos.y = surface_y + he.y;
                    let impact = -block.vel.y;
                    events.record_impact(impact);
                    if impact > 1.0 && bounce > 0.02 {
                        block.vel.y = impact * bounce;
                    } else {
                        block.vel.y = 0.0;
                        grounded = true;
                    }
                    // Apply ground friction & tumbling roll torque
                    let fric_mul = (1.0 - cfg.friction * 10.0 * sub_dt).clamp(0.0, 1.0);
                    let prev_vx = block.vel.x;
                    let prev_vz = block.vel.z;
                    block.vel.x *= fric_mul;
                    block.vel.z *= fric_mul;
                    let roll_torque = Vec3::new(prev_vz, 0.0, -prev_vx) * (cfg.friction * 3.5 * sub_dt);
                    block.angular_vel = block.angular_vel * (1.0 - cfg.friction * 6.0 * sub_dt).clamp(0.0, 1.0)
                        + roll_torque;
                } else {
                    block.pos.y = next_y;
                }
            } else {
                let by = (next_y + he.y).floor() as i32;
                if any_solid_xz(x_min, x_max, z_min, z_max, by, is_solid) {
                    block.pos.y = by as f32 - he.y;
                    events.record_impact(block.vel.y);
                    block.vel.y = -block.vel.y * bounce;
                } else {
                    block.pos.y = next_y;
                }
            }

            // --- X Axis (East/West Walls) ---
            let y_min = (block.pos.y - he.y + 0.04).floor() as i32;
            let y_max = (block.pos.y + he.y - 0.04).floor() as i32;
            let next_x = block.pos.x + block.vel.x * sub_dt;
            if block.vel.x.abs() > 1e-5 {
                let bx = if block.vel.x > 0.0 {
                    (next_x + he.x).floor() as i32
                } else {
                    (next_x - he.x).floor() as i32
                };
                if any_solid_yz(bx, y_min, y_max, z_min, z_max, is_solid) {
                    let impact = block.vel.x.abs();
                    events.record_impact(impact);
                    block.pos.x = if block.vel.x > 0.0 {
                        bx as f32 - he.x
                    } else {
                        (bx + 1) as f32 + he.x
                    };
                    block.vel.x = -block.vel.x * bounce;
                    block.angular_vel.z += block.vel.y * 0.45;
                    block.angular_vel.y -= block.vel.z * 0.45;
                } else {
                    block.pos.x = next_x;
                }
            }

            // --- Z Axis (North/South Walls) ---
            let x_min_now = (block.pos.x - he.x + 0.02).floor() as i32;
            let x_max_now = (block.pos.x + he.x - 0.02).floor() as i32;
            let next_z = block.pos.z + block.vel.z * sub_dt;
            if block.vel.z.abs() > 1e-5 {
                let bz = if block.vel.z > 0.0 {
                    (next_z + he.z).floor() as i32
                } else {
                    (next_z - he.z).floor() as i32
                };
                if any_solid_xy(x_min_now, x_max_now, y_min, y_max, bz, is_solid) {
                    let impact = block.vel.z.abs();
                    events.record_impact(impact);
                    block.pos.z = if block.vel.z > 0.0 {
                        bz as f32 - he.z
                    } else {
                        (bz + 1) as f32 + he.z
                    };
                    block.vel.z = -block.vel.z * bounce;
                    block.angular_vel.x -= block.vel.y * 0.45;
                    block.angular_vel.y += block.vel.x * 0.45;
                } else {
                    block.pos.z = next_z;
                }
            }

            // --- Integrate Angular Velocity ---
            let omega = block.angular_vel.length();
            if omega > 1e-4 {
                let dq = Quat::from_axis_angle(block.angular_vel / omega, omega * sub_dt);
                block.rot = (dq * block.rot).normalize();
            }

            // --- Gentle rest settling & sleep ---
            if grounded
                && block.vel.length_squared() < 0.02
                && block.angular_vel.length_squared() < 0.05
            {
                block.sleep_timer += sub_dt;
                if block.sleep_timer >= SLEEP_TIME_THRESHOLD_S {
                    block.vel = Vec3::ZERO;
                    block.angular_vel = Vec3::ZERO;
                    block.sleeping = true;
                }
            } else {
                block.sleep_timer = 0.0;
            }
        }
    }

    fn resolve_block_pair_collisions(&mut self, cfg: &PhysicsConfig) {
        let len = self.blocks.len();
        if len < 2 {
            return;
        }
        let bounce = cfg.restitution.clamp(0.0, 0.95) * 0.65;
        for i in 0..len {
            for j in (i + 1)..len {
                let (left, right) = self.blocks.split_at_mut(j);
                let a = &mut left[i];
                let b = &mut right[0];
                if a.sleeping && b.sleeping {
                    continue;
                }

                let delta = b.pos - a.pos;
                let sum_he = a.half_extents + b.half_extents;
                let ox = sum_he.x - delta.x.abs();
                let oy = sum_he.y - delta.y.abs();
                let oz = sum_he.z - delta.z.abs();
                if ox <= 0.0 || oy <= 0.0 || oz <= 0.0 {
                    continue;
                }

                // Push apart along minimum penetration axis
                let (normal, overlap) = if oy <= ox && oy <= oz {
                    (Vec3::new(0.0, if delta.y >= 0.0 { 1.0 } else { -1.0 }, 0.0), oy)
                } else if ox <= oz {
                    (Vec3::new(if delta.x >= 0.0 { 1.0 } else { -1.0 }, 0.0, 0.0), ox)
                } else {
                    (Vec3::new(0.0, 0.0, if delta.z >= 0.0 { 1.0 } else { -1.0 }), oz)
                };

                let sep = normal * (overlap * 0.5);
                a.pos -= sep;
                b.pos += sep;

                let rel_v = b.vel - a.vel;
                let vn = rel_v.dot(normal);
                if vn < 0.0 {
                    let j_imp = -(1.0 + bounce) * vn * 0.5;
                    let impulse = normal * j_imp;
                    a.vel -= impulse;
                    b.vel += impulse;
                    if j_imp > 0.35 {
                        a.wake();
                        b.wake();
                        let spin = normal.cross(rel_v) * 0.35;
                        a.angular_vel -= spin;
                        b.angular_vel += spin;
                    }
                }
            }
        }
    }

    fn step_ragdolls(
        &mut self,
        sub_dt: f32,
        cfg: &PhysicsConfig,
        is_solid: &impl Fn(IVec3) -> bool,
        events: &mut PhysicsEvents,
    ) {
        let drag = (1.0 - cfg.air_drag * sub_dt).clamp(0.0, 1.0);
        let grav_step = Vec3::new(0.0, -cfg.gravity * sub_dt * sub_dt, 0.0);

        for ragdoll in &mut self.ragdolls {
            // 1. Verlet integration
            for p in &mut ragdoll.particles {
                let vel = (p.pos - p.prev_pos) * drag;
                p.prev_pos = p.pos;
                p.pos += vel + grav_step;
            }

            // 2. Iterative distance constraint relaxation + voxel collision (4 iterations)
            for iter in 0..RAGDOLL_SOLVER_ITERS {
                for c in &ragdoll.constraints {
                    if c.a >= ragdoll.particles.len() || c.b >= ragdoll.particles.len() {
                        continue;
                    }
                    let pa = ragdoll.particles[c.a];
                    let pb = ragdoll.particles[c.b];
                    let delta = pb.pos - pa.pos;
                    let dist = delta.length();
                    if dist < 1e-6 {
                        continue;
                    }

                    let target = if dist < c.min_dist {
                        c.min_dist
                    } else if dist > c.max_dist {
                        c.max_dist
                    } else {
                        continue;
                    };

                    let total_inv_mass = pa.inv_mass + pb.inv_mass;
                    if total_inv_mass <= 1e-6 {
                        continue;
                    }

                    let stiffness = (cfg.ragdoll_stiffness * c.stiffness_scale).clamp(0.05, 1.0);
                    let correction = delta * (((dist - target) / dist) * stiffness);
                    let wa = pa.inv_mass / total_inv_mass;
                    let wb = pb.inv_mass / total_inv_mass;

                    ragdoll.particles[c.a].pos += correction * wa;
                    ragdoll.particles[c.b].pos -= correction * wb;
                }

                // Collide EVERY ragdoll joint against real solid Minecraft blocks
                let record_impacts = iter == 0;
                for p in &mut ragdoll.particles {
                    let impact = collide_sphere_with_voxels(
                        &mut p.pos,
                        &mut p.prev_pos,
                        p.radius,
                        cfg.restitution * 0.55,
                        cfg.friction,
                        sub_dt,
                        is_solid,
                    );
                    if record_impacts {
                        events.record_impact(impact);
                    }
                }
            }
        }
    }

    #[inline]
    fn alloc_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        id
    }

    #[inline]
    fn next_f32(&mut self) -> f32 {
        lcg_next_f32(&mut self.rng_state)
    }
}

#[inline]
fn lcg_next_f32(state: &mut u64) -> f32 {
    *state = state
        .wrapping_mul(6364136223846793005)
        .wrapping_add(1442695040888963407);
    let bits = (*state >> 40) as u32;
    (bits as f32) / ((1u32 << 24) as f32)
}

fn any_solid_xz(
    x_min: i32,
    x_max: i32,
    z_min: i32,
    z_max: i32,
    by: i32,
    is_solid: &impl Fn(IVec3) -> bool,
) -> bool {
    for bx in x_min..=x_max {
        for bz in z_min..=z_max {
            if is_solid(IVec3::new(bx, by, bz)) {
                return true;
            }
        }
    }
    false
}

fn any_solid_yz(
    bx: i32,
    y_min: i32,
    y_max: i32,
    z_min: i32,
    z_max: i32,
    is_solid: &impl Fn(IVec3) -> bool,
) -> bool {
    for by in y_min..=y_max {
        for bz in z_min..=z_max {
            if is_solid(IVec3::new(bx, by, bz)) {
                return true;
            }
        }
    }
    false
}

fn any_solid_xy(
    x_min: i32,
    x_max: i32,
    y_min: i32,
    y_max: i32,
    bz: i32,
    is_solid: &impl Fn(IVec3) -> bool,
) -> bool {
    for bx in x_min..=x_max {
        for by in y_min..=y_max {
            if is_solid(IVec3::new(bx, by, bz)) {
                return true;
            }
        }
    }
    false
}

fn has_voxel_support(pos: Vec3, he: Vec3, is_solid: &impl Fn(IVec3) -> bool) -> bool {
    let x_min = (pos.x - he.x + 0.02).floor() as i32;
    let x_max = (pos.x + he.x - 0.02).floor() as i32;
    let z_min = (pos.z - he.z + 0.02).floor() as i32;
    let z_max = (pos.z + he.z - 0.02).floor() as i32;
    let by = (pos.y - he.y - 0.05).floor() as i32;
    any_solid_xz(x_min, x_max, z_min, z_max, by, is_solid)
}

/// Resolves sphere-vs-voxel overlaps for a Verlet particle and returns the peak impact speed (m/s).
fn collide_sphere_with_voxels(
    pos: &mut Vec3,
    prev_pos: &mut Vec3,
    radius: f32,
    restitution: f32,
    friction: f32,
    sub_dt: f32,
    is_solid: &impl Fn(IVec3) -> bool,
) -> f32 {
    let mut peak_impact = 0.0f32;
    let min_b = (*pos - Vec3::splat(radius)).floor().as_ivec3();
    let max_b = (*pos + Vec3::splat(radius)).floor().as_ivec3();
    let r_sq = radius * radius;

    for bx in min_b.x..=max_b.x {
        for by in min_b.y..=max_b.y {
            for bz in min_b.z..=max_b.z {
                let cell = IVec3::new(bx, by, bz);
                if !is_solid(cell) {
                    continue;
                }
                let bmin = Vec3::new(bx as f32, by as f32, bz as f32);
                let bmax = bmin + Vec3::ONE;
                let closest = pos.clamp(bmin, bmax);
                let delta = *pos - closest;
                let dist_sq = delta.length_squared();
                if dist_sq >= r_sq {
                    continue;
                }

                let (normal, penetration) = if dist_sq > 1e-8 {
                    let dist = dist_sq.sqrt();
                    (delta / dist, radius - dist)
                } else {
                    // Sphere center penetrated voxel interior: push out along nearest face (prefer +Y).
                    let d_top = bmax.y - pos.y;
                    let d_bot = pos.y - bmin.y;
                    let d_px = bmax.x - pos.x;
                    let d_nx = pos.x - bmin.x;
                    let d_pz = bmax.z - pos.z;
                    let d_nz = pos.z - bmin.z;
                    let min_d = d_top.min(d_bot).min(d_px).min(d_nx).min(d_pz).min(d_nz);
                    if (d_top - min_d).abs() < 1e-4 {
                        (Vec3::Y, d_top + radius)
                    } else if (d_bot - min_d).abs() < 1e-4 {
                        (Vec3::NEG_Y, d_bot + radius)
                    } else if (d_px - min_d).abs() < 1e-4 {
                        (Vec3::X, d_px + radius)
                    } else if (d_nx - min_d).abs() < 1e-4 {
                        (Vec3::NEG_X, d_nx + radius)
                    } else if (d_pz - min_d).abs() < 1e-4 {
                        (Vec3::Z, d_pz + radius)
                    } else {
                        (Vec3::NEG_Z, d_nz + radius)
                    }
                };

                let disp = *pos - *prev_pos;
                *pos += normal * penetration;

                let vn = disp.dot(normal);
                if vn < 0.0 {
                    let impact_speed = (-vn) / sub_dt.max(1e-4);
                    if impact_speed > peak_impact {
                        peak_impact = impact_speed;
                    }
                    let tangent = disp - normal * vn;
                    let tang_keep = (1.0 - friction * 0.65).clamp(0.05, 1.0);
                    let bounce_n = if impact_speed > 1.2 {
                        -vn * restitution.clamp(0.0, 0.85)
                    } else {
                        0.0
                    };
                    let new_disp = tangent * tang_keep + normal * bounce_n;
                    *prev_pos = *pos - new_disp;
                }
            }
        }
    }

    peak_impact
}

/// Builds a right-handed world transform centered between `start` and `end`, with local `+Y`
/// pointing from `start` toward `end`.
fn segment_transform(start: Vec3, end: Vec3, right_hint: Vec3) -> Mat4 {
    let center = (start + end) * 0.5;
    let up = (end - start).normalize_or(Vec3::Y);
    basis_transform(center, up, right_hint)
}

fn basis_transform(center: Vec3, up: Vec3, right_hint: Vec3) -> Mat4 {
    let up = up.normalize_or(Vec3::Y);
    let hint = if right_hint.cross(up).length_squared() > 1e-5 {
        right_hint
    } else if Vec3::X.cross(up).length_squared() > 1e-5 {
        Vec3::X
    } else {
        Vec3::Z
    };
    let forward = hint.cross(up).normalize_or(Vec3::Z);
    let right = up.cross(forward).normalize_or(Vec3::X);
    Mat4::from_cols(
        right.extend(0.0),
        up.extend(0.0),
        forward.extend(0.0),
        center.extend(1.0),
    )
}

fn palette_for_skin(skin_name: &str) -> ([f32; 3], [f32; 3], [f32; 3]) {
    let lower = skin_name.trim().to_ascii_lowercase();
    if lower.contains("alex") {
        ([0.92, 0.74, 0.58], [0.34, 0.68, 0.30], [0.40, 0.30, 0.22])
    } else if lower.contains("zombie") {
        ([0.36, 0.62, 0.30], [0.16, 0.58, 0.64], [0.28, 0.24, 0.56])
    } else if lower.contains("warden") {
        ([0.07, 0.22, 0.28], [0.12, 0.72, 0.78], [0.06, 0.16, 0.22])
    } else if lower.contains("skeleton") {
        ([0.84, 0.84, 0.80], [0.76, 0.76, 0.72], [0.68, 0.68, 0.65])
    } else {
        // Classic Minecraft Steve
        ([0.86, 0.66, 0.50], [0.08, 0.68, 0.72], [0.24, 0.26, 0.62])
    }
}

/// Renders the configurable Studio Physics inspector (`egui 0.38`) with a 1-click enable toggle,
/// collapsible `property_slider` controls (Gravity / Bounce / Friction / Air Drag / Ragdoll
/// Stiffness), 1-click spawn & shockwave actions, and live body counts.
pub fn draw_physics_panel(world: &mut PhysicsSimWorld, focus_pos: Vec3, ui: &mut Ui) {
    let (status_txt, status_tone) = if world.config.enabled {
        ("LIVE", PillTone::Success)
    } else {
        ("PAUSED", PillTone::Neutral)
    };

    // Always-visible 1-click enable toggle + live status pill so physics is 1 click away even when collapsed
    ui.horizontal(|ui| {
        ui.checkbox(
            &mut world.config.enabled,
            RichText::new("Enable Physics Sim")
                .strong()
                .size(12.0)
                .color(TEXT_PRIMARY),
        )
        .on_hover_text(
            "Enable deterministic rigid-body Minecraft blocks and 6-part Verlet character ragdolls",
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            status_pill(ui, status_txt, status_tone);
        });
    });

    ui.add_space(4.0);

    let body_count = world.body_count();
    let section_badge = if body_count > 0 {
        format!("{body_count} bodies")
    } else {
        status_txt.to_string()
    };
    let section_tone = if body_count > 0 {
        PillTone::Info
    } else {
        status_tone
    };

    collapsible_section(
        ui,
        "studio_physics_sim_section",
        "Configurable Physics Sim",
        Some((section_badge.as_str(), section_tone)),
        world.config.enabled,
        |ui| {
            property_slider(
                ui,
                "Gravity",
                &mut world.config.gravity,
                0.0..=50.0,
                " m/s2",
                Some("Downward gravitational acceleration (default 22.0)"),
            );

            let bounce_resp = property_slider(
                ui,
                "Bounce",
                &mut world.config.restitution,
                0.0..=0.95,
                "",
                Some("Surface restitution / bounciness (0.0..0.95)"),
            );
            if bounce_resp.changed() {
                let r = world.config.restitution.clamp(0.0, 0.95);
                for block in &mut world.blocks {
                    block.restitution = r;
                }
            }

            property_slider(
                ui,
                "Friction",
                &mut world.config.friction,
                0.0..=1.0,
                "",
                Some("Surface contact friction & tumble roll damping"),
            );

            property_slider(
                ui,
                "Air Drag",
                &mut world.config.air_drag,
                0.0..=0.35,
                "",
                Some("Aerodynamic linear and angular velocity damping"),
            );

            property_slider(
                ui,
                "Ragdoll Stiffness",
                &mut world.config.ragdoll_stiffness,
                0.2..=1.0,
                "",
                Some("Verlet distance-constraint stiffness for 6-part ragdolls"),
            );

            ui.add_space(6.0);
            ui.label(
                RichText::new("Spawners & Impulses")
                    .strong()
                    .size(11.5)
                    .color(TEXT_PRIMARY),
            );
            ui.add_space(3.0);

            ui.horizontal_wrapped(|ui| {
                if styled_button(ui, "Drop Ragdoll", ButtonRole::Primary)
                    .on_hover_text("Spawn a 6-part Verlet ragdoll at the current focus position")
                    .clicked()
                {
                    world.config.enabled = true;
                    let skins = ["Steve", "Alex", "Zombie"];
                    let skin = skins[world.ragdolls.len() % skins.len()];
                    world.spawn_ragdoll(
                        focus_pos + Vec3::new(0.0, 2.5, 0.0),
                        skin,
                        Vec3::new(1.4, 2.0, -0.8),
                    );
                }

                if styled_button(ui, "Block Pile", ButtonRole::Secondary)
                    .on_hover_text("Drop a 12-block dynamic rigid-body tower")
                    .clicked()
                {
                    world.config.enabled = true;
                    world.spawn_block_pile(focus_pos + Vec3::new(0.0, 1.8, 0.0), 12);
                }

                if styled_button(ui, "Shockwave", ButtonRole::Danger)
                    .on_hover_text("Apply an explosive radial shockwave impulse to nearby bodies")
                    .clicked()
                {
                    world.config.enabled = true;
                    world.apply_radial_impulse(focus_pos, 10.0, 18.0);
                }

                if styled_button(ui, "Clear All", ButtonRole::Secondary).clicked() {
                    world.clear_all();
                }

                if styled_button(ui, "Reset", ButtonRole::Ghost)
                    .on_hover_text("Restore default gravity, bounce, friction, drag & stiffness")
                    .clicked()
                {
                    let enabled = world.config.enabled;
                    world.config = PhysicsConfig {
                        enabled,
                        ..PhysicsConfig::default()
                    };
                }
            });

            ui.add_space(6.0);
            egui::Frame::NONE
                .fill(BG_VOID)
                .stroke(Stroke::new(1.0, BORDER_SUBTLE))
                .corner_radius(CornerRadius::same(CHIP_RADIUS_U8))
                .inner_margin(egui::Margin::symmetric(8, 5))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let sleeping_blocks = world.blocks.iter().filter(|b| b.sleeping).count();
                    let total_joints = world.ragdolls.len() * RagdollJoint::COUNT;
                    ui.label(
                        RichText::new(format!(
                            "Bodies: {}  |  Blocks: {} ({} asleep)  |  Ragdolls: {} ({} joints)",
                            world.body_count(),
                            world.blocks.len(),
                            sleeping_blocks,
                            world.ragdolls.len(),
                            total_joints,
                        ))
                        .small()
                        .color(TEXT_SECONDARY),
                    );
                });
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flat_floor(y_floor: i32) -> impl Fn(IVec3) -> bool {
        move |p: IVec3| p.y <= y_floor
    }

    #[test]
    fn config_defaults_and_serde_roundtrip() {
        let cfg = PhysicsConfig::default();
        assert!(!cfg.enabled);
        assert!((cfg.gravity - 22.0).abs() < 1e-4);
        assert!((cfg.restitution - 0.38).abs() < 1e-4);
        assert!((cfg.friction - 0.78).abs() < 1e-4);
        assert!((cfg.air_drag - 0.04).abs() < 1e-4);
        assert!((cfg.ragdoll_stiffness - 0.85).abs() < 1e-4);

        let json = serde_json::to_string(&cfg).expect("serialize PhysicsConfig");
        let back: PhysicsConfig = serde_json::from_str(&json).expect("deserialize PhysicsConfig");
        assert_eq!(back, cfg);
    }

    #[test]
    fn dynamic_block_gravity_bounce_wall_collision_and_sleep() {
        let mut world = PhysicsSimWorld::new();
        let id = world.spawn_block(
            Vec3::new(0.5, 70.0, 0.5),
            "minecraft:gold_block",
            [0.95, 0.8, 0.25],
            Vec3::new(4.0, 0.0, 0.0),
        );
        assert_eq!(id, 1);

        // Disabled by default: stepping must not move bodies
        let idle_ev = world.step(0.05, flat_floor(63));
        assert_eq!(idle_ev.impacts, 0);
        assert!((world.blocks[0].pos.y - 70.0).abs() < 1e-5);

        // Enable physics with floor at y <= 63 (top surface y = 64.0) and east wall at x >= 4
        world.config.enabled = true;
        let arena = |p: IVec3| p.y <= 63 || p.x >= 4;

        let mut total_impacts = 0u32;
        let mut saw_bounce_up = false;
        let mut min_y = f32::INFINITY;

        for _ in 0..240 {
            let ev = world.step(1.0 / 60.0, arena);
            total_impacts += ev.impacts;
            let b = &world.blocks[0];
            if b.pos.y < min_y {
                min_y = b.pos.y;
            }
            if b.vel.y > 0.5 {
                saw_bounce_up = true;
            }
            // Must never penetrate floor surface (64.0 + 0.48) or east wall (4.0 - 0.48)
            assert!(b.pos.y >= 64.47, "block penetrated floor: y={}", b.pos.y);
            assert!(b.pos.x <= 3.53, "block penetrated east wall: x={}", b.pos.x);
        }

        assert!(total_impacts >= 1, "drop from y=70 must emit impact SFX events");
        assert!(saw_bounce_up, "restitution=0.38 must bounce block upward after impact");
        assert!(
            world.blocks[0].sleeping,
            "block should eventually settle and sleep on flat floor"
        );
        assert!(world.blocks[0].world_matrix().is_finite());
    }

    #[test]
    fn ragdoll_joints_constraints_six_limbs_and_floor_collision() {
        let mut world = PhysicsSimWorld::new();
        world.config.enabled = true;

        let rid = world.spawn_ragdoll(
            Vec3::new(0.5, 68.0, 0.5),
            "Steve",
            Vec3::new(1.5, 1.0, -0.5),
        );
        assert_eq!(rid, 1);
        assert_eq!(world.ragdolls.len(), 1);
        assert_eq!(world.ragdolls[0].particles.len(), RagdollJoint::COUNT);

        // Drop onto floor at y <= 63 (surface y = 64.0) with a ledge drop at x > 2
        let ledge_world = |p: IVec3| p.y <= 63 && p.x <= 2;

        let mut total_impacts = 0u32;
        for _ in 0..180 {
            let ev = world.step(1.0 / 60.0, ledge_world);
            total_impacts += ev.impacts;
        }
        assert!(total_impacts >= 1, "ragdoll drop must trigger collision impacts");

        let ragdoll = &world.ragdolls[0];
        // Verify spine distance constraint stayed coherent (pelvis-to-chest ~0.68m)
        let spine_len = ragdoll
            .joint_pos(RagdollJoint::Pelvis)
            .distance(ragdoll.joint_pos(RagdollJoint::Chest));
        assert!(
            (spine_len - 0.68).abs() < 0.14,
            "spine constraint stretched abnormally: {spine_len}"
        );

        // Verify all 6 articulated limbs produce finite, valid world transforms
        let limbs = ragdoll.limbs();
        assert_eq!(limbs.len(), 6);
        for (i, limb) in limbs.iter().enumerate() {
            assert_eq!(limb.kind, RagdollLimbKind::ALL[i]);
            assert!(limb.world.is_finite());
            assert!(limb.size.x > 0.0 && limb.size.y > 0.0 && limb.size.z > 0.0);
        }

        // Any joint remaining over the ledge (x <= 2) must stay above the floor surface (y = 64.0)
        for p in &ragdoll.particles {
            assert!(p.pos.is_finite());
            if p.pos.x < 1.8 {
                assert!(
                    p.pos.y >= 64.0 + p.radius - 0.05,
                    "ragdoll joint fell through floor: y={} r={}",
                    p.pos.y,
                    p.radius
                );
            }
        }
    }

    #[test]
    fn block_pile_radial_shockwave_and_clear_all() {
        let mut world = PhysicsSimWorld::new();
        world.config.enabled = true;

        let ids = world.spawn_block_pile(Vec3::new(0.5, 64.0, 0.5), 8);
        assert_eq!(ids.len(), 8);
        world.spawn_ragdoll(Vec3::new(2.0, 64.0, 0.5), "Alex", Vec3::ZERO);

        // Settle briefly
        for _ in 0..30 {
            let _ = world.step(1.0 / 60.0, flat_floor(63));
        }

        // Trigger shockwave directly beneath the pile and ragdoll
        world.apply_radial_impulse(Vec3::new(1.0, 64.0, 0.5), 10.0, 20.0);

        let avg_up_vel: f32 =
            world.blocks.iter().map(|b| b.vel.y).sum::<f32>() / world.blocks.len() as f32;
        assert!(
            avg_up_vel > 3.0,
            "shockwave must launch physics blocks upward, got avg_up_vel={avg_up_vel}"
        );
        assert!(world.blocks.iter().all(|b| !b.sleeping));

        let head_before = world.ragdolls[0].joint_pos(RagdollJoint::Head).y;
        for _ in 0..15 {
            let _ = world.step(1.0 / 60.0, flat_floor(63));
        }
        let head_after = world.ragdolls[0].joint_pos(RagdollJoint::Head).y;
        assert!(
            head_after > head_before + 0.3,
            "shockwave must launch ragdoll upward ({head_before} -> {head_after})"
        );

        world.clear_all();
        assert_eq!(world.body_count(), 0);
        assert!(world.blocks.is_empty() && world.ragdolls.is_empty());
    }

    #[test]
    fn physics_panel_renders_headlessly_without_panicking() {
        let ctx = egui::Context::default();
        let mut world = PhysicsSimWorld::new();
        world.config.enabled = true;
        world.spawn_block_pile(Vec3::new(0.0, 65.0, 0.0), 4);
        world.spawn_ragdoll(Vec3::new(2.0, 65.0, 0.0), "Warden", Vec3::ZERO);

        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                ui.set_min_size(egui::vec2(360.0, 520.0));
                draw_physics_panel(&mut world, Vec3::new(0.5, 65.0, 0.5), ui);
            });
        });
        out.textures_delta.clear();
    }
}
