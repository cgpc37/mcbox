//! Pure camera & input translation math for modular player controller paradigms
//! (`VanillaMinecraft`, `TopDownRpg`, `SideScroller2D`, `LaneRunner3D`, `ClassicDoomFps`,
//! `OverTheShoulderFishing`, `LockedCinematic`).
//!
//! Real movement physics, collision, and jumping are owned natively by Horizon (`horizon-client`);
//! this module computes camera pose overrides (`Hooks::camera_pose`) and WASD movement remapping
//! (`Hooks::movement_input`) with zero custom voxel physics dependencies.

use glam::Vec3;
use serde::{Deserialize, Serialize};

/// Selectable gameplay movement & camera paradigm for any Studio experience.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum PlayerControllerMode {
    #[default]
    VanillaMinecraft,
    TopDownRpg,
    SideScroller2D,
    LaneRunner3D,
    ClassicDoomFps,
    OverTheShoulderFishing,
    IsometricArpg,
    LockedCinematic,
}

impl PlayerControllerMode {
    pub const ALL: [Self; 8] = [
        Self::VanillaMinecraft,
        Self::TopDownRpg,
        Self::SideScroller2D,
        Self::LaneRunner3D,
        Self::ClassicDoomFps,
        Self::OverTheShoulderFishing,
        Self::IsometricArpg,
        Self::LockedCinematic,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::VanillaMinecraft => "Vanilla Minecraft",
            Self::TopDownRpg => "Top-Down RPG",
            Self::SideScroller2D => "Side-Scroller 2D",
            Self::LaneRunner3D => "Lane Runner 3D",
            Self::ClassicDoomFps => "Classic DOOM FPS",
            Self::OverTheShoulderFishing => "Over-Shoulder Fishing",
            Self::IsometricArpg => "Isometric ARPG (Dungeons)",
            Self::LockedCinematic => "Locked Cinematic",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::VanillaMinecraft => {
                "Standard 1st/3rd-person Minecraft movement, jump, sprint, and block interaction."
            }
            Self::TopDownRpg => {
                "Isometric overhead camera with screen-aligned 8-directional walking."
            }
            Self::SideScroller2D => {
                "Side-view 2.5D platformer constrained to the horizontal X/Y plane."
            }
            Self::LaneRunner3D => {
                "3-lane endless runner with auto-forward speed ramp, jumping, sliding, and coins."
            }
            Self::ClassicDoomFps => {
                "Classic DOOM first-person movement, strafing, aiming, and 4-weapon combat."
            }
            Self::OverTheShoulderFishing => {
                "Cozy third-person over-the-shoulder fishing controls with cast & reel actions."
            }
            Self::IsometricArpg => {
                "Diablo / Minecraft Dungeons 3/4 isometric ARPG with click-to-move, WASD, dodge roll, combat, and artifacts."
            }
            Self::LockedCinematic => {
                "Player input locked while cutscene cameras or story dialogues play."
            }
        }
    }

    /// Parses a mode name (case-insensitive, tolerating spaces/underscores/hyphens) from logic graphs or scripts.
    pub fn from_name(name: &str) -> Option<Self> {
        let norm: String = name
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .map(|c| c.to_ascii_lowercase())
            .collect();
        match norm.as_str() {
            "vanilla" | "vanillaminecraft" | "minecraft" | "default" => {
                Some(Self::VanillaMinecraft)
            }
            "topdown" | "topdownrpg" | "rpg" | "isometric" => Some(Self::TopDownRpg),
            "sidescroller" | "sidescroller2d" | "2d" | "platformer" => Some(Self::SideScroller2D),
            "lanerunner" | "lanerunner3d" | "runner" | "subwaysurfers" => Some(Self::LaneRunner3D),
            "doom" | "doomfps" | "classicdoom" | "classicdoomfps" | "doomcraft" | "fps" => {
                Some(Self::ClassicDoomFps)
            }
            "fishing" | "overshoulderfishing" | "overtheshoulderfishing" | "riverfrontfishing"
            | "stardewfishing" => Some(Self::OverTheShoulderFishing),
            "isometricarpg" | "arpg" | "dungeons" | "minecraftdungeons" | "diablo" => {
                Some(Self::IsometricArpg)
            }
            "locked" | "lockedcinematic" | "cinematic" | "cutscene" => Some(Self::LockedCinematic),
            _ => None,
        }
    }
}

fn default_lane_spacing() -> f32 {
    2.0
}

fn default_base_speed() -> f32 {
    9.0
}

fn default_max_speed() -> f32 {
    22.0
}

fn default_accel_per_sec() -> f32 {
    0.45
}

fn default_jump_velocity() -> f32 {
    10.5
}

fn default_slide_duration() -> f32 {
    0.65
}

/// Tuning parameters for [`PlayerControllerMode::LaneRunner3D`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LaneRunnerConfig {
    #[serde(default = "default_lane_spacing")]
    pub lane_spacing: f32,
    #[serde(default = "default_base_speed")]
    pub base_speed: f32,
    #[serde(default = "default_max_speed")]
    pub max_speed: f32,
    #[serde(default = "default_accel_per_sec")]
    pub accel_per_sec: f32,
    #[serde(default = "default_jump_velocity")]
    pub jump_velocity: f32,
    #[serde(default = "default_slide_duration")]
    pub slide_duration: f32,
    #[serde(default)]
    pub start_z: f32,
}

impl Default for LaneRunnerConfig {
    fn default() -> Self {
        Self {
            lane_spacing: default_lane_spacing(),
            base_speed: default_base_speed(),
            max_speed: default_max_speed(),
            accel_per_sec: default_accel_per_sec(),
            jump_velocity: default_jump_velocity(),
            slide_duration: default_slide_duration(),
            start_z: 0.0,
        }
    }
}

/// Collectible coin, gem, or item pickup placed along a track or world.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CollectibleItem {
    pub id: u32,
    pub pos: Vec3,
    pub item_id: String,
    pub points: u32,
    #[serde(default)]
    pub collected: bool,
}

impl CollectibleItem {
    /// Checks whether `player_pos` is within `pickup_radius` of an uncollected item and marks it collected.
    pub fn try_collect(&mut self, player_pos: Vec3, pickup_radius: f32) -> bool {
        if self.collected {
            return false;
        }
        let r = pickup_radius.max(0.25);
        if self.pos.distance_squared(player_pos) <= r * r {
            self.collected = true;
            true
        } else {
            false
        }
    }
}

/// Pure camera pose override ready to feed into Horizon's `Hooks::camera_pose`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ModeCameraOverride {
    pub position: Vec3,
    pub target: Vec3,
    /// Horizontal camera yaw in degrees (Minecraft convention: `0°` = +Z, `90°` = -X, `180°` = -Z).
    pub yaw_deg: f32,
    /// Vertical camera pitch in degrees (positive pitches downward in Minecraft).
    pub pitch_deg: f32,
    pub fov_deg: f32,
    pub hide_first_person_hand: bool,
}

impl ModeCameraOverride {
    fn look_at(position: Vec3, target: Vec3, fov_deg: f32) -> Self {
        let dir = (target - position).normalize_or(Vec3::NEG_Z);
        let horiz = (dir.x * dir.x + dir.z * dir.z).sqrt().max(1e-6);
        // Minecraft yaw: +Z is 0 deg, -X is +90 deg, -Z is +/-180 deg, +X is -90 deg.
        let yaw_deg = (-dir.x).atan2(dir.z).to_degrees();
        // Minecraft pitch: positive tilts downward.
        let pitch_deg = (-dir.y).atan2(horiz).to_degrees();
        Self {
            position,
            target,
            yaw_deg,
            pitch_deg,
            fov_deg,
            hide_first_person_hand: true,
        }
    }
}

/// Computes the camera pose override for a given [`PlayerControllerMode`].
///
/// Returns `None` for [`PlayerControllerMode::VanillaMinecraft`] (native Horizon camera) and
/// [`PlayerControllerMode::LockedCinematic`] (driven externally by the Studio Director timeline).
pub fn compute_mode_camera_override(
    mode: PlayerControllerMode,
    player_pos: Vec3,
    player_yaw_deg: f32,
    lane_cfg: &LaneRunnerConfig,
) -> Option<ModeCameraOverride> {
    match mode {
        PlayerControllerMode::VanillaMinecraft | PlayerControllerMode::LockedCinematic => None,
        PlayerControllerMode::TopDownRpg => {
            let target = player_pos + Vec3::new(0.0, 0.9, 0.0);
            let position = player_pos + Vec3::new(0.0, 12.0, 9.0);
            Some(ModeCameraOverride::look_at(position, target, 50.0))
        }
        PlayerControllerMode::SideScroller2D => {
            let target = player_pos + Vec3::new(0.0, 1.2, 0.0);
            let position = player_pos + Vec3::new(0.0, 2.2, 11.5);
            Some(ModeCameraOverride::look_at(position, target, 45.0))
        }
        PlayerControllerMode::LaneRunner3D => {
            let track_span = lane_cfg.lane_spacing.max(1.0);
            let cam_x = (player_pos.x * 0.45).clamp(-track_span, track_span);
            let position = Vec3::new(cam_x, player_pos.y + 4.2, player_pos.z - 6.5);
            let target = Vec3::new(cam_x * 0.7, player_pos.y + 1.5, player_pos.z + 8.0);
            Some(ModeCameraOverride::look_at(position, target, 65.0))
        }
        PlayerControllerMode::ClassicDoomFps => {
            let yaw_rad = player_yaw_deg.to_radians();
            let eye = player_pos + Vec3::new(0.0, 1.62, 0.0);
            let forward = Vec3::new(-yaw_rad.sin(), 0.0, yaw_rad.cos());
            Some(ModeCameraOverride {
                position: eye,
                target: eye + forward * 10.0,
                yaw_deg: player_yaw_deg,
                pitch_deg: 0.0,
                fov_deg: 78.0,
                hide_first_person_hand: true,
            })
        }
        PlayerControllerMode::OverTheShoulderFishing => {
            let yaw_rad = player_yaw_deg.to_radians();
            let forward = Vec3::new(-yaw_rad.sin(), 0.0, yaw_rad.cos());
            let right = Vec3::new(-yaw_rad.cos(), 0.0, -yaw_rad.sin());
            let position = player_pos - forward * 2.55 + right * 0.92 + Vec3::new(0.0, 1.92, 0.0);
            let target = player_pos + forward * 12.5 + Vec3::new(0.0, 0.45, 0.0);
            Some(ModeCameraOverride::look_at(position, target, 62.0))
        }
        PlayerControllerMode::IsometricArpg => Some(compute_isometric_arpg_camera(
            player_pos + Vec3::new(0.0, 1.0, 0.0),
            -135.0,
            40.0,
            15.5,
            36.0,
            Vec3::ZERO,
            0.0,
        )),
    }
}

/// Computes an authorable 3/4 isometric ARPG camera pose (Minecraft Dungeons style).
pub fn compute_isometric_arpg_camera(
    focus: Vec3,
    yaw_deg: f32,
    pitch_deg: f32,
    distance: f32,
    fov_deg: f32,
    lookahead_dir: Vec3,
    lookahead: f32,
) -> ModeCameraOverride {
    let yaw_r = yaw_deg.to_radians();
    let pitch_r = pitch_deg.clamp(15.0, 75.0).to_radians();
    let dist = distance.clamp(6.0, 36.0);
    let forward = Vec3::new(
        -yaw_r.sin() * pitch_r.cos(),
        -pitch_r.sin(),
        yaw_r.cos() * pitch_r.cos(),
    )
    .normalize_or(Vec3::NEG_Y);
    let flat_ahead = Vec3::new(lookahead_dir.x, 0.0, lookahead_dir.z);
    let len = flat_ahead.length();
    let offset = if len > 1e-4 {
        // Scale smoothly with magnitude in [0, 1] so small velocities never step-jump,
        // while unit vectors (len == 1.0) keep identical full lookahead!
        (flat_ahead / len) * (len.min(1.0) * lookahead.clamp(0.0, 6.0))
    } else {
        Vec3::ZERO
    };
    let target = focus + offset;
    let position = target - forward * dist;
    ModeCameraOverride::look_at(position, target, fov_deg.clamp(22.0, 68.0))
}

/// Remapped movement inputs ready to feed into Horizon's `Hooks::movement_input`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RemappedMoveInput {
    /// Forward/backward impulse in `[-1.0, 1.0]` (`+1.0` = forward).
    pub forward: f32,
    /// Left/right strafe impulse in `[-1.0, 1.0]` (`+1.0` = left in Minecraft, or mode-defined).
    pub strafe: f32,
    pub jump: bool,
    pub sprint: bool,
    pub sneak: bool,
}

/// Translates raw WASD movement inputs for the active [`PlayerControllerMode`].
///
/// - `raw_forward`: `+1.0` for W, `-1.0` for S.
/// - `raw_strafe`: `+1.0` for D (screen-right), `-1.0` for A (screen-left).
/// - `player_yaw_deg`: Minecraft player yaw in degrees (`0°` faces `+Z`, `-90°` faces `+X`, `180°` faces `-Z`).
pub fn remap_wasd_for_mode(
    mode: PlayerControllerMode,
    raw_forward: f32,
    raw_strafe: f32,
    jump: bool,
    sprint: bool,
    sneak: bool,
    player_yaw_deg: f32,
) -> RemappedMoveInput {
    let raw_forward = raw_forward.clamp(-1.0, 1.0);
    let raw_strafe = raw_strafe.clamp(-1.0, 1.0);

    match mode {
        PlayerControllerMode::VanillaMinecraft => RemappedMoveInput {
            forward: raw_forward,
            strafe: raw_strafe,
            jump,
            sprint,
            sneak,
        },
        PlayerControllerMode::TopDownRpg => {
            // Screen-aligned desired world vector: W -> -Z (up on screen), D -> +X (right on screen).
            let desired_x = raw_strafe;
            let desired_z = -raw_forward;
            let (fwd, strf) = project_world_xz_onto_player_yaw(desired_x, desired_z, player_yaw_deg);
            RemappedMoveInput {
                forward: fwd,
                strafe: strf,
                jump,
                sprint,
                sneak,
            }
        }
        PlayerControllerMode::SideScroller2D => {
            // Constrain horizontal motion strictly to the world X axis (+X = D, -X = A).
            let (fwd, strf) = project_world_xz_onto_player_yaw(raw_strafe, 0.0, player_yaw_deg);
            RemappedMoveInput {
                forward: fwd,
                strafe: strf,
                jump,
                sprint,
                sneak,
            }
        }
        PlayerControllerMode::LaneRunner3D => {
            // Auto-run forward along +Z with A/D lane strafing, Space jump, Shift slide.
            let (fwd, strf) =
                project_world_xz_onto_player_yaw(-raw_strafe, 1.0, player_yaw_deg);
            RemappedMoveInput {
                forward: fwd,
                strafe: strf,
                jump,
                sprint: true,
                sneak,
            }
        }
        PlayerControllerMode::ClassicDoomFps => RemappedMoveInput {
            forward: raw_forward,
            strafe: raw_strafe,
            jump: false,
            sprint,
            sneak: false,
        },
        PlayerControllerMode::IsometricArpg => {
            // Isometric camera-aligned WASD (default yaw = -135 deg: W moves up-screen, D moves right-screen).
            let cam_yaw = (-135.0_f32).to_radians();
            let cam_fwd_x = -cam_yaw.sin();
            let cam_fwd_z = cam_yaw.cos();
            let cam_right_x = -cam_yaw.cos();
            let cam_right_z = -cam_yaw.sin();
            let desired_x = cam_fwd_x * raw_forward + cam_right_x * raw_strafe;
            let desired_z = cam_fwd_z * raw_forward + cam_right_z * raw_strafe;
            let (fwd, strf) = project_world_xz_onto_player_yaw(desired_x, desired_z, player_yaw_deg);
            RemappedMoveInput {
                forward: fwd,
                strafe: strf,
                jump: false,
                sprint,
                sneak: false,
            }
        }
        PlayerControllerMode::OverTheShoulderFishing | PlayerControllerMode::LockedCinematic => {
            RemappedMoveInput::default()
        }
    }
}

/// Projects a desired world `(x, z)` direction onto a Minecraft player's local `(forward, right)` basis.
fn project_world_xz_onto_player_yaw(world_x: f32, world_z: f32, player_yaw_deg: f32) -> (f32, f32) {
    let yaw = player_yaw_deg.to_radians();
    // Minecraft forward basis for yaw: (-sin(yaw), cos(yaw))
    let fwd_x = -yaw.sin();
    let fwd_z = yaw.cos();
    // Right basis (90 deg clockwise from forward looking down +Y): (-cos(yaw), -sin(yaw))
    let right_x = -yaw.cos();
    let right_z = -yaw.sin();

    let local_fwd = (world_x * fwd_x + world_z * fwd_z).clamp(-1.0, 1.0);
    let local_right = (world_x * right_x + world_z * right_z).clamp(-1.0, 1.0);
    (local_fwd, local_right)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn isometric_arpg_camera_lookahead_ramps_smoothly_without_jump() {
        let focus = Vec3::new(10.0, 65.0, -4.0);
        let lookahead = 1.6;
        let dir = Vec3::new(3.0, 0.0, 4.0).normalize();
        let magnitudes = [0.0_f32, 0.05, 0.2, 0.5, 1.0];

        let poses: Vec<ModeCameraOverride> = magnitudes
            .iter()
            .map(|&m| {
                compute_isometric_arpg_camera(
                    focus,
                    -135.0,
                    40.0,
                    15.5,
                    36.0,
                    dir * m,
                    lookahead,
                )
            })
            .collect();

        // At magnitude 0.0, target equals focus exactly.
        assert!((poses[0].target - focus).length() < 1e-5);

        // Each ramp step produces proportional offset along `dir` with no step discontinuity.
        let mut prev_dist = -1.0_f32;
        for (&mag, pose) in magnitudes.iter().zip(poses.iter()) {
            let delta = pose.target - focus;
            let expected = dir * (mag * lookahead);
            assert!(
                (delta - expected).length() < 1e-4,
                "magnitude {mag}: expected offset {expected:?}, got {delta:?}"
            );
            assert!(
                delta.length() >= prev_dist,
                "offset magnitude must increase monotonically"
            );
            prev_dist = delta.length();
        }

        // Small transition from 0.0 -> 0.05 must stay tiny (~0.08 blocks), never jumping to 1.6.
        let tiny_step = (poses[1].position - poses[0].position).length();
        assert!(
            tiny_step < 0.12,
            "camera jumped {tiny_step} blocks on tiny 0.05 lookahead velocity"
        );

        // Magnitude > 1.0 clamps cleanly to the same full lookahead as unit magnitude 1.0.
        let over_unit = compute_isometric_arpg_camera(
            focus,
            -135.0,
            40.0,
            15.5,
            36.0,
            dir * 3.5 + Vec3::Y * 10.0,
            lookahead,
        );
        assert!((over_unit.target - poses[4].target).length() < 1e-4);
        assert!((over_unit.position - poses[4].position).length() < 1e-4);
    }
}
