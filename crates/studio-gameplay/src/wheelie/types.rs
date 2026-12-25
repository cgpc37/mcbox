//! Data structures for **MCBOX Wheelie — Sky Balance**.

use glam::{IVec3, Vec3};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Extension key storing [`WheelieConfig`] inside `Sequence.extensions`.
pub const WHEELIE_EXTENSION_KEY: &str = "wheelie_sky_balance";

/// Default sky-course elevation (`Y = 208`, hovering right above Horizon's native 3D cloud deck at `Y = 192.33`).
pub const WHEELIE_DEFAULT_ORIGIN_Y: i32 = 208;

/// Wheel geometry radius in Minecraft blocks (`11.2 / 16.0 = 0.70`, diameter `1.40` blocks).
pub const WHEELIE_WHEEL_RADIUS: f32 = 0.70;

/// Wheel tread half-width in Minecraft blocks (`3.25 / 16.0 ≈ 0.203`).
pub const WHEELIE_WHEEL_HALF_WIDTH: f32 = 0.21;

/// Persistent configuration saved in `Sequence.extensions[WHEELIE_EXTENSION_KEY]`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WheelieConfig {
    /// Selected rider skin (`"steve"` or `"alex"`).
    pub rider_skin: String,
    /// Gravity multiplier (`1.0` = crisp arcade balance).
    pub gravity_scale: f32,
    /// Balance difficulty (`0.7` casual, `1.0` standard, `1.3` pro).
    pub balance_difficulty: f32,
    /// Best completion time achieved in seconds (if any).
    pub best_time_s: Option<f32>,
}

impl Default for WheelieConfig {
    fn default() -> Self {
        Self {
            rider_skin: "steve".to_string(),
            gravity_scale: 1.0,
            balance_difficulty: 1.0,
            best_time_s: None,
        }
    }
}

impl WheelieConfig {
    pub fn load_from_extensions(ext: &BTreeMap<String, serde_json::Value>) -> Self {
        ext.get(WHEELIE_EXTENSION_KEY)
            .and_then(|v| serde_json::from_value(v.clone()).ok())
            .unwrap_or_default()
    }

    pub fn save_to_extensions(&self, ext: &mut BTreeMap<String, serde_json::Value>) {
        if let Ok(v) = serde_json::to_value(self) {
            ext.insert(WHEELIE_EXTENSION_KEY.to_string(), v);
        }
    }
}

/// High-level phase of a Wheelie Sky Balance run.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum WheeliePhase {
    /// On the starting dock waiting for the player's first push (timer starts on movement).
    Ready,
    /// Actively riding & balancing along the sky course.
    Playing,
    /// Tipped off or fell into the clouds — brief dramatic drop before checkpoint respawn.
    Falling,
    /// Paused via top-right `||` button or `Esc`.
    Paused,
    /// Crossed the finish bunting — celebrating on the victory deck with 3/4 orbital camera!
    Victory,
}

/// Material surface type under the rolling wheel (drives audio & dust color).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WheelieSurfaceKind {
    Wood,
    Metal,
}

/// Axis-aligned static platform box in world space (top surface at `y`).
#[derive(Clone, Copy, Debug)]
pub struct WheelieRectPlatform {
    pub min_x: f32,
    pub max_x: f32,
    pub min_z: f32,
    pub max_z: f32,
    pub surface_y: f32,
    pub material: WheelieSurfaceKind,
}

/// Smooth 90-degree circular curved bridge segment (rendered dynamically + analytic collision).
#[derive(Clone, Copy, Debug)]
pub struct WheelieCurvedBridge {
    /// Arc center `(cx, cz)` in world XZ.
    pub center_xz: [f32; 2],
    /// Centerline radius in blocks.
    pub radius: f32,
    /// Half-width of deck in blocks (`r in [radius - half_width, radius + half_width]`).
    pub half_width: f32,
    /// Start angle in radians (`atan2(z - cz, x - cx)`).
    pub start_angle: f32,
    /// End angle in radians (may be `< start_angle` for left turn or `> start_angle` for right turn).
    pub end_angle: f32,
    pub surface_y: f32,
    pub material: WheelieSurfaceKind,
}

/// Giant rotating circular turntable disc (imparts tangential velocity & yaw torque to the wheel!).
#[derive(Clone, Copy, Debug)]
pub struct WheelieRotatingDisc {
    pub center_xz: [f32; 2],
    pub radius: f32,
    pub surface_y: f32,
    /// Angular speed in rad/s (`+` = clockwise in XZ, `-` = counter-clockwise).
    pub angular_speed: f32,
    pub initial_angle: f32,
    pub material: WheelieSurfaceKind,
}

/// Tall timber gantry + giant swinging oak barrel-log pendulum on dual iron chains.
#[derive(Clone, Copy, Debug)]
pub struct WheeliePendulumDef {
    /// Top pivot center in world space `(x, y, z)`.
    pub pivot: Vec3,
    /// Distance from overhead pivot to barrel-log center in blocks.
    pub chain_length: f32,
    /// Peak swing angle in radians (e.g. `0.58` rad ≈ `33°`).
    pub max_angle_rad: f32,
    /// Angular oscillation frequency `omega` in rad/s.
    pub freq_rad_s: f32,
    /// Phase offset in radians.
    pub phase_rad: f32,
    /// Barrel-log collision cylinder radius in X-Y.
    pub log_radius: f32,
    /// Barrel-log half-length along Z.
    pub log_half_len_z: f32,
}

impl WheeliePendulumDef {
    /// Returns `(swing_angle_rad, log_center_world, lateral_vel_x)` at simulation time `time_s`.
    pub fn evaluate(&self, time_s: f32) -> (f32, Vec3, f32) {
        let phase = self.freq_rad_s * time_s + self.phase_rad;
        let angle = self.max_angle_rad * phase.sin();
        let ang_vel = self.max_angle_rad * self.freq_rad_s * phase.cos();
        let dx = self.chain_length * angle.sin();
        let dy = -self.chain_length * angle.cos();
        let vx = self.chain_length * angle.cos() * ang_vel;
        (angle, self.pivot + Vec3::new(dx, dy, 0.0), vx)
    }
}

/// Catenary dock rope span between two fence post anchor points.
#[derive(Clone, Copy, Debug)]
pub struct WheelieRopeSpan {
    pub start: Vec3,
    pub end: Vec3,
    pub sag: f32,
}

/// Checkpoint trigger box & respawn pose.
#[derive(Clone, Copy, Debug)]
pub struct WheelieCheckpoint {
    pub index: u32,
    pub label: &'static str,
    pub trigger_min: [f32; 2],
    pub trigger_max: [f32; 2],
    pub respawn_pos: Vec3,
    pub respawn_heading_rad: f32,
}

/// Result of querying the sky-course analytic support surface beneath `(x, z)`.
#[derive(Clone, Copy, Debug)]
pub struct WheelieSurfaceSample {
    pub surface_y: f32,
    pub material: WheelieSurfaceKind,
    /// Tangential surface velocity `(vx, vz)` from rotating discs (zero on static platforms).
    pub surface_vel_xz: [f32; 2],
    /// Angular spin velocity (rad/s) imparted by a rotating disc.
    pub surface_omega: f32,
    /// Signed lateral margin to the nearest drop-off edge (smaller = near edge).
    pub edge_margin: f32,
}

/// Complete compiled course layout anchored at `origin`.
#[derive(Clone, Debug)]
pub struct WheelieCourse {
    pub origin: IVec3,
    pub platforms: Vec<WheelieRectPlatform>,
    pub curves: Vec<WheelieCurvedBridge>,
    pub discs: Vec<WheelieRotatingDisc>,
    pub pendulums: Vec<WheeliePendulumDef>,
    pub ropes: Vec<WheelieRopeSpan>,
    pub checkpoints: Vec<WheelieCheckpoint>,
    /// Finish bunting line anchor posts `[left_top, right_top]`.
    pub finish_posts: [Vec3; 2],
    /// Z threshold on the finish deck (`pos.z <= finish_z` with `x` inside deck) that triggers Victory.
    pub finish_z: f32,
    pub finish_min_x: f32,
    pub finish_max_x: f32,
    /// Target resting spot on the finish deck after crossing the line.
    pub finish_stop_pos: Vec3,
    /// Waypoint centerline for smooth autopilot / deterministic showcase previews.
    pub guide_waypoints: Vec<Vec3>,
}

/// Per-frame player control inputs into [`WheelieEngine::step`].
#[derive(Clone, Copy, Debug, Default)]
pub struct WheelieInput {
    /// Throttle `[-1.0 .. +1.0]` (`W`/`Up` = `+1.0`, `S`/`Down` = `-1.0`).
    pub throttle: f32,
    /// Balance / lean / steer `[-1.0 .. +1.0]` (`A`/`Left` = `-1.0`, `D`/`Right` = `+1.0`).
    pub steer: f32,
    /// Optional subtle mouse horizontal lean nudge (pixels / frame).
    pub mouse_steer_delta: f32,
    /// Edge-triggered jump press (`Space`).
    pub jump_pressed: bool,
    /// Held jump button (variable jump height feel).
    pub jump_held: bool,
    /// Edge-triggered quick checkpoint reset (`R`).
    pub respawn_pressed: bool,
    /// Edge-triggered pause toggle (`Esc` / `P`).
    pub pause_toggled: bool,
}

/// Camera pose returned by [`WheelieEngine::camera_pose`], including dynamic banking roll!
#[derive(Clone, Copy, Debug)]
pub struct WheelieCameraPose {
    pub position: Vec3,
    pub target: Vec3,
    pub fov_deg: f32,
    pub roll_deg: f32,
}

/// Real Minecraft 26.3 sound event emitted by [`WheelieEngine::step`].
#[derive(Clone, Debug)]
pub struct WheelieSoundEvent {
    pub sound_id: String,
    pub pos: Option<Vec3>,
    pub volume: f32,
    pub pitch: f32,
}

/// Lightweight 3D dust / spark / confetti particle spawned by the wheel or victory finish.
#[derive(Clone, Copy, Debug)]
pub struct WheelieParticle {
    pub pos: Vec3,
    pub vel: Vec3,
    pub color: [f32; 3],
    pub size: f32,
    pub age: f32,
    pub lifetime: f32,
}

/// Output events produced during one [`WheelieEngine::step`].
#[derive(Clone, Debug, Default)]
pub struct WheelieStepEvents {
    pub sounds: Vec<WheelieSoundEvent>,
}

/// Actions emitted by the Wheelie HUD / Pause / Victory UI overlays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WheelieUiAction {
    None,
    TogglePause,
    Resume,
    RespawnCheckpoint,
    RideAgain,
    SwitchSkin,
}
