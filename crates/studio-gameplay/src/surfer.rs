//! **Minecraft Surfer** — complete, deterministic infinite 3-lane arcade runner engine,
//! procedural Horizon Minecraft 26.3 track block generator, Warden chaser AI,
//! dynamic chase camera, and custom arcade `egui 0.38` overlays (Start Menu, Live HUD,
//! and Busted Game Over screen).
//!
//! Coordinate convention (matching Horizon Minecraft 26.3, running South along `+Z`):
//! - Track floor sits at `y = origin.y`; standing surface is `y = origin.y + 1.0`.
//! - Lanes are indexed `-1`, `0`, `+1`, centered at `x = origin.x + 0.5 + lane * lane_spacing`
//!   (with default `lane_spacing = 3.0`, rails sit on integer blocks `x = -3, 0, +3`).
//! - Looking down `+Z` with `+Y` up, screen-left is `+X` (`lane + 1`) and screen-right is `-X`
//!   (`lane - 1`), matching [`crate::controller_modes::PlayerControllerMode::LaneRunner3D`].

use egui::{
    Align2, Color32, CornerRadius, FontId, Painter, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2,
};
use glam::{IVec3, Vec3};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

const JUMP_VELOCITY: f32 = 11.5;
const STARTLED_JUMP_VELOCITY: f32 = 6.2;
const GRAVITY: f32 = 30.0;
const FAST_FALL_VELOCITY: f32 = -22.0;
const TRAIN_HEIGHT: f32 = 3.0;
const TRAIN_LENGTH: f32 = 8.0;
const RAMP_LENGTH: f32 = 3.0;
const COIN_PICKUP_RADIUS: f32 = 1.35;
const COIN_SCORE_VALUE: u64 = 100;
const DISTANCE_SCORE_PER_BLOCK: f32 = 10.0;
const WARDEN_START_DISTANCE: f32 = 4.5;
const WARDEN_STUMBLE_DISTANCE: f32 = 2.2;
const WARDEN_DANGER_THRESHOLD: f32 = 3.4;
const WARDEN_MAX_DISTANCE: f32 = 8.5;
const STUMBLE_DURATION_S: f32 = 4.5;

/// Relative Z coordinate (from `config.origin.z`) where procedural dynamic track segments begin.
///
/// Everything in `z = origin.z - 10 .. origin.z + DYNAMIC_START_Z` is the permanent pre-built
/// Subway Station Start Plaza and is NEVER cleared by `restart_run()` or behind-player cleanup.
pub const DYNAMIC_START_Z: i32 = 28;

const PLAZA_START_Z_REL: i32 = -10;
const PLAZA_PLAYER_START_Z_REL: f32 = 4.0;
const PLAZA_INTRO_SPRINT_END_Z_REL: f32 = 15.0;
const PLAZA_WARDEN_SHADOW_Z_REL: f32 = -5.5;
const PLAZA_WARDEN_APPROACH_Z_REL: f32 = -0.2;
const PLAZA_WARDEN_STARTLED_Z_REL: f32 = 1.1;
const TITLE_PLAYER_YAW_DEG: f32 = 165.0;
const INTRO_ROAR_TIME_S: f32 = 0.35;
const INTRO_APPROACH_END_S: f32 = 0.85;
const INTRO_STARTLED_END_S: f32 = 1.40;
const INTRO_TOTAL_DURATION_S: f32 = 2.10;

/// High-level game phase for [`SurferEngine`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum SurferPhase {
    #[default]
    TitleMenu,
    IntroCutscene,
    Running,
    BustedByWarden,
}

/// Per-frame discrete & held player inputs for [`SurferEngine::step`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SurferInput {
    /// Edge-triggered left lane switch (`A` / Left Arrow; shifts toward `+X`, screen-left along `+Z`).
    pub move_left_pressed: bool,
    /// Edge-triggered right lane switch (`D` / Right Arrow; shifts toward `-X`, screen-right along `+Z`).
    pub move_right_pressed: bool,
    /// Edge-triggered jump (`Space` / `W` / Up Arrow).
    pub jump_pressed: bool,
    /// Held duck / fast-fall (`S` / `Shift` / Down Arrow).
    pub duck_held: bool,
}

/// Collectible golden coin placed along tracks, hurdle arcs, or train roofs.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SurferCoin {
    pub id: u64,
    pub pos: Vec3,
    pub lane: i8,
    pub collected: bool,
    pub spin_phase: f32,
}

/// Obstacle archetype spawned on a single track lane.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum SurferObstacleKind {
    TrainCar {
        length: f32,
        height: f32,
        has_ramp: bool,
    },
    LowHurdle,
    OverheadArch,
}

/// Physical collision volume for a track obstacle.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SurferObstacle {
    pub id: u64,
    pub lane: i8,
    pub z_start: f32,
    pub z_end: f32,
    pub base_y: f32,
    pub top_y: f32,
    pub kind: SurferObstacleKind,
}

/// Real Horizon Minecraft 26.3 block mutations emitted by procedural track streaming & cleanup.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SurferTrackDelta {
    /// Block states to set in the live Horizon world (`(world_block_pos, canonical_block_state)`).
    pub place_blocks: Vec<(IVec3, String)>,
    /// Block positions to clear back to `"minecraft:air"` as old segments fall behind.
    pub clear_blocks: Vec<(IVec3, String)>,
}

impl SurferTrackDelta {
    /// Returns `true` when neither placements nor clears were emitted this step.
    pub fn is_empty(&self) -> bool {
        self.place_blocks.is_empty() && self.clear_blocks.is_empty()
    }

    /// Appends another delta's placements and clears onto `self`.
    pub fn extend(&mut self, other: Self) {
        self.place_blocks.extend(other.place_blocks);
        self.clear_blocks.extend(other.clear_blocks);
    }
}

/// Discrete gameplay feedback events returned by [`SurferEngine::step`] for SFX/VFX hooks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SurferEvents {
    pub collected_coins: u32,
    pub stumbled: bool,
    pub busted: bool,
    pub jumped: bool,
    pub lane_changed: bool,
    pub new_best: bool,
    pub warden_roar: bool,
    pub startled: bool,
}

/// Tuning & world-origin configuration for [`SurferEngine`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SurferConfig {
    pub origin: IVec3,
    pub lane_spacing: f32,
    pub base_speed: f32,
    pub max_speed: f32,
    pub accel_per_sec: f32,
    pub segment_length: i32,
    pub lookahead_segments: i32,
    pub cleanup_behind_segments: i32,
}

impl Default for SurferConfig {
    fn default() -> Self {
        Self::at_origin(IVec3::new(0, 64, 0))
    }
}

impl SurferConfig {
    /// Creates a default runner configuration anchored at floor block `origin`.
    pub fn at_origin(origin: IVec3) -> Self {
        Self {
            origin,
            lane_spacing: 3.0,
            base_speed: 10.0,
            max_speed: 23.5,
            accel_per_sec: 0.28,
            segment_length: 12,
            lookahead_segments: 7,
            cleanup_behind_segments: 3,
        }
    }
}

/// Action returned by [`draw_surfer_menu_overlay`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SurferMenuAction {
    StartRun,
    OpenEditor,
}

/// Action returned by [`draw_surfer_busted_overlay`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SurferBustedAction {
    PlayAgain,
    ReturnToEditor,
}

/// Deterministic infinite 3-lane **Minecraft Surfer** simulation & procedural block streamer.
#[derive(Clone, Debug)]
pub struct SurferEngine {
    pub config: SurferConfig,
    pub phase: SurferPhase,
    pub player_lane: i8,
    pub player_x: f32,
    pub player_y: f32,
    pub player_z: f32,
    pub player_yaw: f32,
    pub vel_y: f32,
    pub grounded: bool,
    pub duck_timer: f32,
    pub intro_timer: f32,
    pub speed: f32,
    pub distance: f32,
    pub score: u64,
    pub best_score: u64,
    pub coins_collected: u32,
    pub elapsed_run_s: f32,
    pub warden_pos: Vec3,
    pub warden_distance: f32,
    pub stumble_timer: f32,
    pub shake_intensity: f32,
    pub hit_flash: f32,
    pub coins: Vec<SurferCoin>,
    pub obstacles: Vec<SurferObstacle>,
    pub next_segment_idx: i32,
    pub oldest_active_segment: i32,
    pub seed: u64,

    // Private deterministic simulation & cleanup bookkeeping
    next_entity_id: u64,
    hit_obstacle_ids: Vec<u64>,
    distance_score_accum: f32,
    achieved_new_best_this_run: bool,
    intro_roar_emitted: bool,
    intro_startled_emitted: bool,
    menu_anim_time: f32,
    busted_anim_time: f32,
    active_segments: BTreeMap<i32, Vec<IVec3>>,
}

impl SurferEngine {
    /// Creates a new [`SurferEngine`] in [`SurferPhase::TitleMenu`], positioned idle on the
    /// permanent Start Plaza at `(origin.x + 0.5, origin.y + 1, origin.z + 4)` with Officer Warden
    /// lurking back in the shadows at `origin.z - 5.5`.
    pub fn new(origin: IVec3, seed: u64) -> Self {
        Self::with_config(SurferConfig::at_origin(origin), seed)
    }

    /// Creates a new [`SurferEngine`] with a custom [`SurferConfig`].
    pub fn with_config(config: SurferConfig, seed: u64) -> Self {
        let surface_y = config.origin.y as f32 + 1.0;
        let start_x = config.origin.x as f32 + 0.5;
        let start_z = config.origin.z as f32 + PLAZA_PLAYER_START_Z_REL;
        let warden_z = config.origin.z as f32 + PLAZA_WARDEN_SHADOW_Z_REL;
        let speed = config.base_speed;
        Self {
            config,
            phase: SurferPhase::TitleMenu,
            player_lane: 0,
            player_x: start_x,
            player_y: surface_y,
            player_z: start_z,
            player_yaw: TITLE_PLAYER_YAW_DEG,
            vel_y: 0.0,
            grounded: true,
            duck_timer: 0.0,
            intro_timer: 0.0,
            speed,
            distance: 0.0,
            score: 0,
            best_score: 0,
            coins_collected: 0,
            elapsed_run_s: 0.0,
            warden_pos: Vec3::new(start_x, surface_y, warden_z),
            warden_distance: start_z - warden_z,
            stumble_timer: 0.0,
            shake_intensity: 0.0,
            hit_flash: 0.0,
            coins: Vec::new(),
            obstacles: Vec::new(),
            next_segment_idx: 0,
            oldest_active_segment: 0,
            seed,
            next_entity_id: 1,
            hit_obstacle_ids: Vec::new(),
            distance_score_accum: 0.0,
            achieved_new_best_this_run: false,
            intro_roar_emitted: false,
            intro_startled_emitted: false,
            menu_anim_time: 0.0,
            busted_anim_time: 0.0,
            active_segments: BTreeMap::new(),
        }
    }

    /// Returns the world X coordinate at the center of `lane` (`-1`, `0`, or `+1`).
    #[inline]
    pub fn lane_center_x(&self, lane: i8) -> f32 {
        self.config.origin.x as f32 + 0.5 + (lane.clamp(-1, 1) as f32) * self.config.lane_spacing
    }

    /// Returns the track standing surface Y coordinate (`origin.y + 1.0`).
    #[inline]
    pub fn track_surface_y(&self) -> f32 {
        self.config.origin.y as f32 + 1.0
    }

    /// Returns the player's current world-space feet position.
    #[inline]
    pub fn player_pos(&self) -> Vec3 {
        Vec3::new(self.player_x, self.player_y, self.player_z)
    }

    /// Returns the player's current facing yaw in degrees (Minecraft convention: `0°` = `+Z`, `180°` = `-Z`).
    #[inline]
    pub fn player_yaw(&self) -> f32 {
        self.player_yaw
    }

    /// Returns the world Z block coordinate where dynamic procedural segments begin (`origin.z + DYNAMIC_START_Z`).
    #[inline]
    pub fn dynamic_start_world_z(&self) -> i32 {
        self.config.origin.z + DYNAMIC_START_Z
    }

    /// Returns a dramatic `(headline, subline)` intro caption during [`SurferPhase::IntroCutscene`].
    pub fn intro_caption(&self) -> Option<(&'static str, &'static str)> {
        if self.phase != SurferPhase::IntroCutscene {
            return None;
        }
        if self.intro_timer < INTRO_ROAR_TIME_S {
            Some(("SUBWAY STATION", "SOMETHING STIRS IN THE DARK..."))
        } else if self.intro_timer < INTRO_APPROACH_END_S {
            Some(("! OFFICER WARDEN !", "DEEP DARK PATROL SPOTTED YOU"))
        } else if self.intro_timer < INTRO_STARTLED_END_S {
            Some(("! OFFICER WARDEN !", "RUN!"))
        } else {
            Some(("GO! GO! GO!", "DODGE TRAINS • COLLECT COINS"))
        }
    }

    /// Builds the permanent, pre-built Subway Station Start Plaza spanning `z = origin.z - 10 .. origin.z + 28`.
    ///
    /// Includes a solid bedrock sub-floor, stonebrick/deepslate station floor, 3 rail tracks at
    /// `x = -3, 0, +3`, raised side boarding platforms, brick station walls with windows, lamps,
    /// rear shadow portal, and glowing sea-lantern overhead archways at `z = 12` & `z = 24`.
    ///
    /// **NEVER cleared** by [`Self::restart_run`], [`Self::reset_to_menu`], or behind-player cleanup.
    pub fn build_start_plaza_blocks(&self) -> Vec<(IVec3, String)> {
        let ox = self.config.origin.x;
        let oy = self.config.origin.y;
        let oz = self.config.origin.z;
        let mut blocks: BTreeMap<(i32, i32, i32), String> = BTreeMap::new();

        for dz in PLAZA_START_Z_REL..DYNAMIC_START_Z {
            let z = oz + dz;

            // 1. Solid bedrock safety sub-floor (y = oy - 1) so the station can NEVER leak into void
            for dx in -6i32..=6 {
                blocks.insert((ox + dx, oy - 1, z), "minecraft:bedrock".to_string());
            }

            // 2. Rich station floor at y = oy (3 gravel track lanes + polished deepslate + stonebrick curbs)
            let is_arch_band = dz == 0 || dz == 12 || dz == 24;
            for dx in -5i32..=5 {
                let blk = match dx {
                    -5 | 5 => "minecraft:deepslate_bricks",
                    -3 | 0 | 3 => "minecraft:gravel",
                    _ if is_arch_band => "minecraft:stone_bricks",
                    _ => "minecraft:polished_deepslate",
                };
                blocks.insert((ox + dx, oy, z), blk.to_string());
            }

            // 3. Three continuous rail tracks at x = -3, 0, +3 (clear of the rear shadow wall at dz = -10)
            if dz >= PLAZA_START_Z_REL + 2 {
                for &lane_dx in &[-3i32, 0, 3] {
                    blocks.insert(
                        (ox + lane_dx, oy + 1, z),
                        "minecraft:rail[shape=north_south]".to_string(),
                    );
                }
            }

            // 4. Raised station boarding platforms on both sides (dx = -5, +5 at y = oy + 1)
            for &side_dx in &[-5i32, 5] {
                blocks.insert((ox + side_dx, oy + 1, z), "minecraft:stone_bricks".to_string());
            }

            // 5. Station brick & deepslate side walls (dx = -6, +6, y = oy..=oy + 6) with glowing bays
            let mod_z = dz.rem_euclid(6);
            let is_window_z = mod_z == 2 || mod_z == 3;
            for dy in 0i32..=6 {
                let y = oy + dy;
                let wall_blk = if dy == 0 || dy == 1 {
                    "minecraft:deepslate_bricks"
                } else if dy == 6 {
                    "minecraft:deepslate_tiles"
                } else if is_window_z && (dy == 3 || dy == 4) {
                    "minecraft:glass"
                } else {
                    "minecraft:bricks"
                };
                blocks.insert((ox - 6, y, z), wall_blk.to_string());
                blocks.insert((ox + 6, y, z), wall_blk.to_string());
            }
        }

        // 6. Rear station shadow backdrop wall (dz = -10) framing Officer Warden's lurking alcove
        let rear_z = oz + PLAZA_START_Z_REL;
        for dx in -6i32..=6 {
            for dy in 0i32..=6 {
                let blk = if dy == 0 || dx.abs() >= 5 || dy >= 5 {
                    "minecraft:deepslate_bricks"
                } else {
                    "minecraft:polished_blackstone_bricks"
                };
                blocks.insert((ox + dx, oy + dy, rear_z), blk.to_string());
            }
        }
        for &lantern_dx in &[-4i32, 4] {
            blocks.insert(
                (ox + lantern_dx, oy + 3, rear_z + 1),
                "minecraft:soul_lantern".to_string(),
            );
        }

        // 7. Station platform lamps along both sides
        for &lamp_dz in &[-6i32, 2, 18] {
            let z = oz + lamp_dz;
            for &side_dx in &[-5i32, 5] {
                blocks.insert((ox + side_dx, oy + 2, z), "minecraft:iron_bars".to_string());
                blocks.insert((ox + side_dx, oy + 3, z), "minecraft:iron_bars".to_string());
                blocks.insert((ox + side_dx, oy + 4, z), "minecraft:sea_lantern".to_string());
            }
        }

        // 8. Iconic glowing sea-lantern overhead station archways at dz = 12 and dz = 24
        // Raised to y = oy + 7..=8 so the third-person chase camera sails cleanly beneath them.
        for &arch_dz in &[12i32, 24] {
            let z = oz + arch_dz;
            for &side_dx in &[-5i32, 5] {
                blocks.insert((ox + side_dx, oy + 2, z), "minecraft:deepslate_bricks".to_string());
                blocks.insert((ox + side_dx, oy + 3, z), "minecraft:deepslate_bricks".to_string());
                blocks.insert((ox + side_dx, oy + 4, z), "minecraft:cut_copper".to_string());
                blocks.insert((ox + side_dx, oy + 5, z), "minecraft:deepslate_bricks".to_string());
                blocks.insert((ox + side_dx, oy + 6, z), "minecraft:cut_copper".to_string());
                blocks.insert((ox + side_dx, oy + 7, z), "minecraft:deepslate_bricks".to_string());
            }
            for dx in -5i32..=5 {
                let underside = if dx == -3 || dx == 0 || dx == 3 {
                    "minecraft:sea_lantern"
                } else {
                    "minecraft:polished_deepslate"
                };
                blocks.insert((ox + dx, oy + 7, z), underside.to_string());
                blocks.insert((ox + dx, oy + 8, z), "minecraft:deepslate_bricks".to_string());
            }
        }

        blocks
            .into_iter()
            .map(|((x, y, z), state)| (IVec3::new(x, y, z), state))
            .collect()
    }

    /// Returns the permanent Start Plaza blocks so the host can re-assert them if ever needed.
    pub fn ensure_start_plaza_blocks(&self) -> Vec<(IVec3, String)> {
        self.build_start_plaza_blocks()
    }

    /// Returns every Minecraft chunk coordinate `(cx, cz)` touched by dynamic segment `seg_idx` (`>= 0`).
    pub fn segment_required_chunks(&self, seg_idx: i32) -> Vec<(i32, i32)> {
        let seg_idx = seg_idx.max(0);
        let seg_len = self.config.segment_length.max(1);
        let z0 = self.dynamic_start_world_z() + seg_idx * seg_len;
        let z1 = z0 + seg_len - 1;
        let cx_min = (self.config.origin.x - 6).div_euclid(16);
        let cx_max = (self.config.origin.x + 6).div_euclid(16);
        let cz_min = z0.div_euclid(16);
        let cz_max = z1.div_euclid(16);
        let mut chunks = Vec::new();
        for cx in cx_min..=cx_max {
            for cz in cz_min..=cz_max {
                chunks.push((cx, cz));
            }
        }
        chunks
    }

    /// Streams pending dynamic segments (`z >= origin.z + DYNAMIC_START_Z`) ONLY once every
    /// chunk `(cx, cz)` touched by a segment reports `is_chunk_loaded(cx, cz) == true`.
    ///
    /// Guarantees that obstacles and coins for a dynamic segment NEVER exist in simulation until
    /// their real Horizon blocks are stamped into loaded chunks.
    pub fn stream_segments_if_loaded(
        &mut self,
        is_chunk_loaded: impl Fn(i32, i32) -> bool,
    ) -> SurferTrackDelta {
        let mut delta = SurferTrackDelta::default();
        let seg_len = self.config.segment_length.max(1) as f32;
        let rel_dyn_z = self.player_z - self.dynamic_start_world_z() as f32;
        let player_dyn_seg = ((rel_dyn_z / seg_len).floor() as i32).max(0);
        let target_end_seg = player_dyn_seg + self.config.lookahead_segments.max(1);

        if self.next_segment_idx < 0 {
            self.next_segment_idx = 0;
        }
        if self.oldest_active_segment < 0 {
            self.oldest_active_segment = 0;
        }

        while self.next_segment_idx < target_end_seg {
            let seg_idx = self.next_segment_idx;
            let chunks = self.segment_required_chunks(seg_idx);
            if !chunks.iter().all(|&(cx, cz)| is_chunk_loaded(cx, cz)) {
                break;
            }
            let seg_delta = self.generate_segment(seg_idx);
            delta.extend(seg_delta);
            self.next_segment_idx += 1;
        }

        delta
    }

    /// Returns `true` while the player is actively crouching/ducking.
    #[inline]
    pub fn is_ducking(&self) -> bool {
        self.duck_timer > 0.0
    }

    /// Returns the player's effective collision height (`0.9` when grounded & ducking, else `1.8`).
    #[inline]
    pub fn player_height(&self) -> f32 {
        if self.is_ducking() && self.grounded {
            0.9
        } else {
            1.8
        }
    }

    /// Returns normalized Warden proximity danger in `[0.0, 1.0]` (`1.0` = right behind player).
    #[inline]
    pub fn warden_danger_ratio(&self) -> f32 {
        let span = (WARDEN_MAX_DISTANCE - 1.6).max(0.1);
        ((WARDEN_MAX_DISTANCE - self.warden_distance) / span).clamp(0.0, 1.0)
    }

    /// Resets into [`SurferPhase::TitleMenu`], builds the permanent Start Plaza (`z = -10..28`),
    /// places starter plaza coins, and streams initial dynamic segments (`z >= DYNAMIC_START_Z`)
    /// assuming all chunks are loaded (convenient for offline tests and pre-loaded worlds).
    pub fn prepare_initial_track(&mut self) -> SurferTrackDelta {
        self.prepare_initial_track_with_chunks(|_, _| true)
    }

    /// Resets into [`SurferPhase::TitleMenu`], emits the permanent Start Plaza (`z = -10..28`),
    /// clears any stale dynamic segments (`z >= DYNAMIC_START_Z`), and streams dynamic segments
    /// only for chunks confirmed loaded by `is_chunk_loaded`.
    pub fn prepare_initial_track_with_chunks(
        &mut self,
        is_chunk_loaded: impl Fn(i32, i32) -> bool,
    ) -> SurferTrackDelta {
        let mut delta = self.clear_dynamic_segments_and_reset_state(SurferPhase::TitleMenu);
        let old_clears = std::mem::take(&mut delta.clear_blocks);

        delta.place_blocks.extend(self.build_start_plaza_blocks());
        delta.extend(self.stream_segments_if_loaded(is_chunk_loaded));

        if !old_clears.is_empty() {
            let placed_set: BTreeSet<(i32, i32, i32)> = delta
                .place_blocks
                .iter()
                .map(|(p, _)| (p.x, p.y, p.z))
                .collect();
            for (pos, air) in old_clears {
                if !placed_set.contains(&(pos.x, pos.y, pos.z)) {
                    delta.clear_blocks.push((pos, air));
                }
            }
        }

        delta
    }

    /// Transitions from [`SurferPhase::TitleMenu`] or [`SurferPhase::BustedByWarden`] into the
    /// 2.1s cinematic [`SurferPhase::IntroCutscene`] on the permanent Start Plaza.
    pub fn start_run(&mut self) {
        let surface_y = self.track_surface_y();
        let start_x = self.lane_center_x(0);
        let start_z = self.config.origin.z as f32 + PLAZA_PLAYER_START_Z_REL;
        let warden_z = self.config.origin.z as f32 + PLAZA_WARDEN_SHADOW_Z_REL;

        self.phase = SurferPhase::IntroCutscene;
        self.player_lane = 0;
        self.player_x = start_x;
        self.player_y = surface_y;
        self.player_z = start_z;
        self.player_yaw = TITLE_PLAYER_YAW_DEG;
        self.vel_y = 0.0;
        self.grounded = true;
        self.duck_timer = 0.0;
        self.intro_timer = 0.0;
        self.intro_roar_emitted = false;
        self.intro_startled_emitted = false;
        self.speed = self.config.base_speed;
        self.distance = 0.0;
        self.score = 0;
        self.coins_collected = 0;
        self.elapsed_run_s = 0.0;
        self.warden_pos = Vec3::new(start_x, surface_y, warden_z);
        self.warden_distance = start_z - warden_z;
        self.stumble_timer = 0.0;
        self.shake_intensity = 0.0;
        self.hit_flash = 0.0;
        self.hit_obstacle_ids.clear();
        self.distance_score_accum = 0.0;
        self.achieved_new_best_this_run = false;
        self.busted_anim_time = 0.0;

        for coin in &mut self.coins {
            coin.collected = false;
        }
    }

    /// Immediately skips [`SurferPhase::IntroCutscene`] (or [`SurferPhase::TitleMenu`]) directly
    /// into active [`SurferPhase::Running`], facing forward (`player_yaw = 0.0`) with Officer
    /// Warden at starting chase distance `4.5`. Useful for unit tests and fast autoplay.
    pub fn skip_intro_to_running(&mut self) {
        let surface_y = self.track_surface_y();
        self.phase = SurferPhase::Running;
        self.intro_timer = INTRO_TOTAL_DURATION_S;
        self.intro_roar_emitted = true;
        self.intro_startled_emitted = true;
        self.player_yaw = 0.0;
        self.player_y = surface_y;
        self.vel_y = 0.0;
        self.grounded = true;
        self.duck_timer = 0.0;
        self.speed = self.config.base_speed;
        self.elapsed_run_s = 0.0;
        self.warden_distance = WARDEN_START_DISTANCE;
        self.warden_pos = Vec3::new(
            self.player_x,
            surface_y,
            self.player_z - WARDEN_START_DISTANCE,
        );
    }

    /// Clears ONLY dynamic track segments (`z >= origin.z + DYNAMIC_START_Z`), preserves the
    /// permanent Start Plaza intact, and returns to [`SurferPhase::TitleMenu`].
    pub fn reset_to_menu(&mut self) -> SurferTrackDelta {
        self.clear_dynamic_segments_and_reset_state(SurferPhase::TitleMenu)
    }

    /// Retry / "Play Again": clears ONLY dynamic track segments (`z >= DYNAMIC_START_Z`), leaves
    /// the permanent Start Plaza untouched, resets dynamic obstacles to empty so they re-stream
    /// strictly as Horizon chunks confirm loaded, and launches [`SurferPhase::IntroCutscene`].
    pub fn restart_run(&mut self) -> SurferTrackDelta {
        let delta = self.clear_dynamic_segments_and_reset_state(SurferPhase::TitleMenu);
        self.start_run();
        delta
    }

    fn clear_dynamic_segments_and_reset_state(&mut self, target_phase: SurferPhase) -> SurferTrackDelta {
        let dyn_z0 = self.dynamic_start_world_z();
        let mut clear_set: BTreeSet<(i32, i32, i32)> = BTreeSet::new();
        for positions in self.active_segments.values() {
            for p in positions {
                if p.z >= dyn_z0 {
                    clear_set.insert((p.x, p.y, p.z));
                }
            }
        }
        self.active_segments.clear();

        let surface_y = self.track_surface_y();
        let start_x = self.lane_center_x(0);
        let start_z = self.config.origin.z as f32 + PLAZA_PLAYER_START_Z_REL;
        let warden_z = self.config.origin.z as f32 + PLAZA_WARDEN_SHADOW_Z_REL;

        self.phase = target_phase;
        self.player_lane = 0;
        self.player_x = start_x;
        self.player_y = surface_y;
        self.player_z = start_z;
        self.player_yaw = TITLE_PLAYER_YAW_DEG;
        self.vel_y = 0.0;
        self.grounded = true;
        self.duck_timer = 0.0;
        self.intro_timer = 0.0;
        self.intro_roar_emitted = false;
        self.intro_startled_emitted = false;
        self.speed = self.config.base_speed;
        self.distance = 0.0;
        self.score = 0;
        self.coins_collected = 0;
        self.elapsed_run_s = 0.0;
        self.warden_pos = Vec3::new(start_x, surface_y, warden_z);
        self.warden_distance = start_z - warden_z;
        self.stumble_timer = 0.0;
        self.shake_intensity = 0.0;
        self.hit_flash = 0.0;
        self.coins.clear();
        self.obstacles.clear();
        self.hit_obstacle_ids.clear();
        self.distance_score_accum = 0.0;
        self.achieved_new_best_this_run = false;
        self.next_entity_id = 1;
        self.oldest_active_segment = 0;
        self.next_segment_idx = 0;
        self.menu_anim_time = 0.0;
        self.busted_anim_time = 0.0;

        self.populate_start_plaza_coins();

        SurferTrackDelta {
            place_blocks: Vec::new(),
            clear_blocks: clear_set
                .into_iter()
                .map(|(x, y, z)| (IVec3::new(x, y, z), "minecraft:air".to_string()))
                .collect(),
        }
    }

    fn populate_start_plaza_coins(&mut self) {
        let lane_x = self.lane_center_x(0);
        let surface_y = self.track_surface_y();
        let oz = self.config.origin.z as f32;
        for i in 0..5 {
            let id = self.alloc_id();
            self.coins.push(SurferCoin {
                id,
                pos: Vec3::new(lane_x, surface_y + 0.85, oz + 17.0 + i as f32 * 2.0),
                lane: 0,
                collected: false,
                spin_phase: i as f32 * 0.45,
            });
        }
    }

    /// Advances the simulation by `dt` seconds assuming all chunks are loaded (delegates to
    /// [`Self::step_with_chunks`] with `|_, _| true`).
    pub fn step(&mut self, dt: f32, input: SurferInput) -> (SurferTrackDelta, SurferEvents) {
        self.step_with_chunks(dt, input, |_, _| true)
    }

    /// Advances the simulation by `dt` seconds with chunk-gated dynamic track streaming.
    pub fn step_with_chunks(
        &mut self,
        dt: f32,
        input: SurferInput,
        is_chunk_loaded: impl Fn(i32, i32) -> bool,
    ) -> (SurferTrackDelta, SurferEvents) {
        let dt = dt.clamp(0.0, 0.1);
        let mut delta = SurferTrackDelta::default();
        let mut events = SurferEvents::default();

        if dt <= 0.0 {
            return (delta, events);
        }

        // Visual feedback decay & coin spin animation across all phases.
        self.shake_intensity = (self.shake_intensity - dt * 2.4).max(0.0);
        self.hit_flash = (self.hit_flash - dt * 2.2).max(0.0);
        for coin in &mut self.coins {
            if !coin.collected {
                coin.spin_phase = (coin.spin_phase + dt * 4.0) % std::f32::consts::TAU;
            }
        }

        match self.phase {
            SurferPhase::TitleMenu => {
                self.menu_anim_time += dt;
                self.player_yaw = TITLE_PLAYER_YAW_DEG + (self.menu_anim_time * 0.9).sin() * 6.0;
                delta.extend(self.stream_segments_if_loaded(&is_chunk_loaded));
                return (delta, events);
            }
            SurferPhase::IntroCutscene => {
                self.step_intro_cutscene(dt, &mut events);
                delta.extend(self.stream_segments_if_loaded(&is_chunk_loaded));
                return (delta, events);
            }
            SurferPhase::BustedByWarden => {
                self.busted_anim_time += dt;
                self.warden_distance = (self.warden_distance - dt * 1.5).max(1.35);
                self.warden_pos.z = self.player_z - self.warden_distance;
                return (delta, events);
            }
            SurferPhase::Running => {
                self.player_yaw = 0.0;
            }
        }

        // 1. Speed ramp & forward movement (+Z)
        self.elapsed_run_s += dt;
        self.speed = (self.config.base_speed + self.elapsed_run_s * self.config.accel_per_sec)
            .min(self.config.max_speed);
        let prev_z = self.player_z;
        let dz = self.speed * dt;
        self.player_z += dz;
        self.distance += dz;

        self.distance_score_accum += dz * DISTANCE_SCORE_PER_BLOCK;
        let dist_pts = self.distance_score_accum.floor() as u64;
        if dist_pts > 0 {
            self.distance_score_accum -= dist_pts as f32;
            self.score += dist_pts;
        }

        // 2. Lane switching & side-bump check against adjacent tall train cars
        //    Looking along +Z with +Y up: screen-left = +X (lane + 1), screen-right = -X (lane - 1).
        let desired_delta: i8 = match (input.move_left_pressed, input.move_right_pressed) {
            (true, false) => 1,
            (false, true) => -1,
            _ => 0,
        };
        if desired_delta != 0 {
            let target_lane = (self.player_lane + desired_delta).clamp(-1, 1);
            if target_lane != self.player_lane {
                if self.would_side_bump_train(target_lane) {
                    // Visually nudge toward the side of the train and bounce back to previous lane!
                    let bump_dir = (self.lane_center_x(target_lane) - self.player_x).signum();
                    self.player_x += bump_dir * 0.45;
                    self.apply_stumble(&mut events);
                } else {
                    self.player_lane = target_lane;
                    events.lane_changed = true;
                }
            }
        }

        // Smooth frame-rate-independent lateral lerp toward active lane center
        let target_x = self.lane_center_x(self.player_lane);
        let x_lerp = (1.0 - (-18.0 * dt).exp()).clamp(0.0, 1.0);
        self.player_x += (target_x - self.player_x) * x_lerp;
        if (target_x - self.player_x).abs() < 0.005 {
            self.player_x = target_x;
        }

        // 3. Duck / fast-fall, jump, gravity, and train roof / ramp surface support
        if input.duck_held {
            self.duck_timer = 0.18;
            if !self.grounded {
                self.vel_y = self.vel_y.min(FAST_FALL_VELOCITY);
            }
        } else {
            self.duck_timer = (self.duck_timer - dt).max(0.0);
        }

        if input.jump_pressed && self.grounded {
            self.vel_y = JUMP_VELOCITY;
            self.grounded = false;
            self.duck_timer = 0.0;
            events.jumped = true;
        }

        let prev_y = self.player_y;
        if !self.grounded {
            self.vel_y -= GRAVITY * dt;
            self.player_y += self.vel_y * dt;
        }

        let support_y = self.compute_support_y(prev_y, prev_z);
        if self.player_y <= support_y {
            self.player_y = support_y;
            self.vel_y = 0.0;
            self.grounded = true;
        } else if self.grounded && (self.player_y - support_y) <= 0.08 {
            self.player_y = support_y;
        } else {
            self.grounded = false;
        }

        // 4. Obstacle collision checks (skip if already busted by a side bump)
        if self.phase == SurferPhase::Running {
            self.check_obstacle_collisions(&mut events);
        }

        // 5. Coin collection
        if self.phase == SurferPhase::Running {
            let pickup_center = Vec3::new(
                self.player_x,
                self.player_y + self.player_height() * 0.45,
                self.player_z,
            );
            let r_sq = COIN_PICKUP_RADIUS * COIN_PICKUP_RADIUS;
            for coin in &mut self.coins {
                if !coin.collected && coin.pos.distance_squared(pickup_center) <= r_sq {
                    coin.collected = true;
                    self.coins_collected += 1;
                    self.score += COIN_SCORE_VALUE;
                    events.collected_coins += 1;
                }
            }
        }

        // 6. Best score tracking
        if self.score > self.best_score {
            self.best_score = self.score;
            if !self.achieved_new_best_this_run {
                self.achieved_new_best_this_run = true;
                events.new_best = true;
            }
        }

        // 7. Warden chaser AI update
        if self.phase == SurferPhase::Running {
            if self.stumble_timer > 0.0 {
                self.stumble_timer = (self.stumble_timer - dt).max(0.0);
                // Keep Warden ominously close (< 3.4) for the entire stumble danger window.
                self.warden_distance = (self.warden_distance + dt * 0.15).min(2.9);
            } else {
                // Player is running cleanly: Warden gradually drops back to 8.5 blocks behind.
                self.warden_distance = (self.warden_distance + dt * 1.4).min(WARDEN_MAX_DISTANCE);
            }

            let center_x = self.config.origin.x as f32 + 0.5;
            let target_warden_x = center_x + (self.player_x - center_x) * 0.85;
            let w_lerp = (1.0 - (-8.0 * dt).exp()).clamp(0.0, 1.0);
            self.warden_pos.x += (target_warden_x - self.warden_pos.x) * w_lerp;
            self.warden_pos.y = self.track_surface_y();
            self.warden_pos.z = self.player_z - self.warden_distance;
        } else {
            self.warden_pos.y = self.track_surface_y();
            self.warden_pos.z = self.player_z - self.warden_distance;
        }

        // 8. Chunk-gated infinite dynamic track streaming (z >= DYNAMIC_START_Z) + behind-cleanup
        delta.extend(self.stream_segments_if_loaded(&is_chunk_loaded));

        let seg_len = self.config.segment_length.max(1) as f32;
        let dyn_z0 = self.dynamic_start_world_z();
        let cleanup_threshold_world_z =
            self.player_z - (self.config.cleanup_behind_segments.max(1) as f32) * seg_len;
        while self.oldest_active_segment < self.next_segment_idx {
            let seg_idx = self.oldest_active_segment;
            let seg_end_world_z = dyn_z0 as f32 + ((seg_idx + 1) as f32) * seg_len;
            if seg_end_world_z >= cleanup_threshold_world_z {
                break;
            }
            if let Some(positions) = self.active_segments.remove(&seg_idx) {
                for pos in positions {
                    if pos.z >= dyn_z0 {
                        delta.clear_blocks.push((pos, "minecraft:air".to_string()));
                    }
                }
            }
            self.oldest_active_segment += 1;
        }

        // Prune old dynamic obstacles, hit records, and behind/collected coins to stay O(1) bounded.
        let prune_world_z =
            (dyn_z0 as f32 + (self.oldest_active_segment as f32) * seg_len).min(self.player_z - 12.0);
        self.obstacles.retain(|o| o.z_end >= prune_world_z);
        self.coins
            .retain(|c| !c.collected && c.pos.z >= prune_world_z);
        if !self.hit_obstacle_ids.is_empty() {
            let active_ids: BTreeSet<u64> = self.obstacles.iter().map(|o| o.id).collect();
            self.hit_obstacle_ids.retain(|id| active_ids.contains(id));
        }

        (delta, events)
    }

    fn step_intro_cutscene(&mut self, dt: f32, events: &mut SurferEvents) {
        self.intro_timer += dt;
        let oz = self.config.origin.z as f32;
        let surface_y = self.track_surface_y();
        let start_x = self.lane_center_x(0);
        self.player_x = start_x;
        self.warden_pos.x = start_x;
        self.warden_pos.y = surface_y;

        if self.intro_timer < INTRO_APPROACH_END_S {
            // 0.00..0.85s — Officer Warden stomps forward out of the rear station shadows
            let t = smoothstep((self.intro_timer / INTRO_APPROACH_END_S).clamp(0.0, 1.0));
            let wz = oz
                + lerp(
                    PLAZA_WARDEN_SHADOW_Z_REL,
                    PLAZA_WARDEN_APPROACH_Z_REL,
                    t,
                );
            self.warden_pos.z = wz;
            self.player_z = oz + PLAZA_PLAYER_START_Z_REL;
            self.player_y = surface_y;
            self.player_yaw = lerp(TITLE_PLAYER_YAW_DEG, 180.0, t);

            if !self.intro_roar_emitted && self.intro_timer >= INTRO_ROAR_TIME_S {
                self.intro_roar_emitted = true;
                events.warden_roar = true;
                self.shake_intensity = 0.65;
            }
        } else if self.intro_timer < INTRO_STARTLED_END_S {
            // 0.85..1.40s — Player startled! Surprised jump + "! OFFICER WARDEN !" / "RUN!"
            if !self.intro_roar_emitted {
                self.intro_roar_emitted = true;
                events.warden_roar = true;
            }
            if !self.intro_startled_emitted {
                self.intro_startled_emitted = true;
                events.startled = true;
                self.vel_y = STARTLED_JUMP_VELOCITY;
                self.grounded = false;
                self.shake_intensity = 0.45;
            }

            if !self.grounded {
                self.vel_y -= GRAVITY * dt;
                self.player_y += self.vel_y * dt;
                if self.player_y <= surface_y {
                    self.player_y = surface_y;
                    self.vel_y = 0.0;
                    self.grounded = true;
                }
            }

            let t = smoothstep(
                ((self.intro_timer - INTRO_APPROACH_END_S)
                    / (INTRO_STARTLED_END_S - INTRO_APPROACH_END_S))
                    .clamp(0.0, 1.0),
            );
            self.player_z = oz + PLAZA_PLAYER_START_Z_REL;
            self.warden_pos.z = oz
                + lerp(
                    PLAZA_WARDEN_APPROACH_Z_REL,
                    PLAZA_WARDEN_STARTLED_Z_REL,
                    t,
                );
            self.player_yaw = 180.0;
        } else if self.intro_timer < INTRO_TOTAL_DURATION_S {
            // 1.40..2.10s — Takeoff sprint! Spin forward to 0° & accelerate down the Start Plaza
            if !self.intro_roar_emitted {
                self.intro_roar_emitted = true;
                events.warden_roar = true;
            }
            if !self.intro_startled_emitted {
                self.intro_startled_emitted = true;
                events.startled = true;
            }
            self.player_y = surface_y;
            self.vel_y = 0.0;
            self.grounded = true;

            let raw_t = ((self.intro_timer - INTRO_STARTLED_END_S)
                / (INTRO_TOTAL_DURATION_S - INTRO_STARTLED_END_S))
                .clamp(0.0, 1.0);
            let move_t = smoothstep(raw_t);
            let spin_t = smoothstep((raw_t * 2.1).clamp(0.0, 1.0));

            self.player_yaw = lerp(180.0, 0.0, spin_t);
            self.player_z = oz
                + lerp(
                    PLAZA_PLAYER_START_Z_REL,
                    PLAZA_INTRO_SPRINT_END_Z_REL,
                    move_t,
                );
            let target_warden_end_z = oz + PLAZA_INTRO_SPRINT_END_Z_REL - WARDEN_START_DISTANCE;
            self.warden_pos.z = lerp(
                oz + PLAZA_WARDEN_STARTLED_Z_REL,
                target_warden_end_z,
                move_t,
            );
        } else {
            // 2.10s+ — Seamless handoff to active SurferPhase::Running!
            if !self.intro_roar_emitted {
                self.intro_roar_emitted = true;
                events.warden_roar = true;
            }
            if !self.intro_startled_emitted {
                self.intro_startled_emitted = true;
                events.startled = true;
            }
            self.phase = SurferPhase::Running;
            self.intro_timer = INTRO_TOTAL_DURATION_S;
            self.player_yaw = 0.0;
            self.player_y = surface_y;
            self.player_z = oz + PLAZA_INTRO_SPRINT_END_Z_REL;
            self.vel_y = 0.0;
            self.grounded = true;
            self.speed = self.config.base_speed;
            self.elapsed_run_s = 0.0;
            self.warden_distance = WARDEN_START_DISTANCE;
            self.warden_pos = Vec3::new(
                start_x,
                surface_y,
                self.player_z - WARDEN_START_DISTANCE,
            );
            return;
        }

        self.warden_distance = (self.player_z - self.warden_pos.z).max(1.4);
    }

    /// Computes `(cam_pos, cam_target, fov_deg)` for Horizon's camera override across all phases.
    pub fn camera_override(&self) -> (Vec3, Vec3, f32) {
        let track_center_x = self.config.origin.x as f32 + 0.5;
        let surface_y = self.track_surface_y();
        match self.phase {
            SurferPhase::TitleMenu => {
                // Dramatic angled showcase view ahead-right of player looking back slightly
                // toward idle player on the Start Plaza and Officer Warden lurking in the shadows.
                let sway = (self.menu_anim_time * 0.7).sin() * 0.35;
                let cam_pos = Vec3::new(
                    self.player_x - 3.6 + sway,
                    self.player_y + 2.4,
                    self.player_z + 6.2,
                );
                let cam_target = Vec3::new(
                    self.player_x,
                    self.player_y + 1.35,
                    self.player_z - 1.8,
                );
                (cam_pos, cam_target, 58.0)
            }
            SurferPhase::IntroCutscene => {
                let shake_x = (self.intro_timer * 49.0).sin() * 0.22 * self.shake_intensity;
                let shake_y = (self.intro_timer * 61.0).cos() * 0.16 * self.shake_intensity;
                let shake = Vec3::new(shake_x, shake_y, 0.0);

                if self.intro_timer < INTRO_APPROACH_END_S {
                    // Front-3/4 framing both player and approaching Officer Warden
                    let t = smoothstep((self.intro_timer / INTRO_APPROACH_END_S).clamp(0.0, 1.0));
                    let start_pos = Vec3::new(self.player_x - 3.6, surface_y + 2.4, self.player_z + 6.2);
                    let end_pos = Vec3::new(self.player_x - 4.4, surface_y + 2.1, self.player_z + 4.5);
                    let mid_z = (self.player_z + self.warden_pos.z) * 0.5;
                    let start_tgt = Vec3::new(self.player_x, surface_y + 1.35, self.player_z - 1.8);
                    let end_tgt = Vec3::new(self.player_x, surface_y + 1.45, mid_z);
                    (
                        start_pos.lerp(end_pos, t) + shake,
                        start_tgt.lerp(end_tgt, t),
                        lerp(58.0, 54.0, t),
                    )
                } else if self.intro_timer < INTRO_STARTLED_END_S {
                    // Dramatic orbit around player's side during startled jump
                    let t = smoothstep(
                        ((self.intro_timer - INTRO_APPROACH_END_S)
                            / (INTRO_STARTLED_END_S - INTRO_APPROACH_END_S))
                            .clamp(0.0, 1.0),
                    );
                    let start_pos = Vec3::new(self.player_x - 4.4, surface_y + 2.1, self.player_z + 4.5);
                    let end_pos = Vec3::new(self.player_x - 4.6, surface_y + 2.8, self.player_z + 0.8);
                    let start_tgt = Vec3::new(
                        self.player_x,
                        surface_y + 1.45,
                        (self.player_z + self.warden_pos.z) * 0.5,
                    );
                    let end_tgt = Vec3::new(self.player_x, self.player_y + 1.35, self.player_z + 1.5);
                    (
                        start_pos.lerp(end_pos, t) + shake,
                        start_tgt.lerp(end_tgt, t),
                        lerp(54.0, 58.0, t),
                    )
                } else {
                    // Smooth arc sweep behind player looking down +Z into exact Running chase pose
                    let t = smoothstep(
                        ((self.intro_timer - INTRO_STARTLED_END_S)
                            / (INTRO_TOTAL_DURATION_S - INTRO_STARTLED_END_S))
                            .clamp(0.0, 1.0),
                    );
                    let start_pos = Vec3::new(self.player_x - 4.6, surface_y + 2.8, self.player_z + 0.8);
                    let run_cam_x = track_center_x + (self.player_x - track_center_x) * 0.65;
                    let end_pos = Vec3::new(run_cam_x, self.player_y + 4.4, self.player_z - 6.8);
                    let arc_x = -(t * std::f32::consts::PI).sin() * 2.0;
                    let cam_pos = start_pos.lerp(end_pos, t) + Vec3::new(arc_x, 0.0, 0.0) + shake;

                    let start_tgt = Vec3::new(self.player_x, self.player_y + 1.35, self.player_z + 1.5);
                    let end_tgt = Vec3::new(
                        run_cam_x * 0.8 + self.player_x * 0.2,
                        self.player_y + 1.5,
                        self.player_z + 12.0,
                    );
                    (cam_pos, start_tgt.lerp(end_tgt, t), lerp(58.0, 64.0, t))
                }
            }
            SurferPhase::Running => {
                // Dynamic Subway Surfers 3rd-person chase camera slightly above & behind player.
                let cam_x = track_center_x + (self.player_x - track_center_x) * 0.65;
                let shake_x = (self.elapsed_run_s * 47.0).sin() * 0.32 * self.shake_intensity;
                let shake_y = (self.elapsed_run_s * 59.0).cos() * 0.24 * self.shake_intensity;
                let cam_pos = Vec3::new(
                    cam_x + shake_x,
                    self.player_y + 4.4 + shake_y,
                    self.player_z - 6.8,
                );
                let cam_target = Vec3::new(
                    cam_x * 0.8 + self.player_x * 0.2,
                    self.player_y + 1.5,
                    self.player_z + 12.0,
                );
                let speed_span = (self.config.max_speed - self.config.base_speed).max(0.1);
                let speed_t = ((self.speed - self.config.base_speed) / speed_span).clamp(0.0, 1.0);
                let fov_deg = 64.0 + speed_t * 14.0;
                (cam_pos, cam_target, fov_deg)
            }
            SurferPhase::BustedByWarden => {
                // Dramatic low close-up framing both player and Officer Warden.
                let mid = (self.player_pos() + self.warden_pos) * 0.5 + Vec3::new(0.0, 1.35, 0.0);
                let orbit = (self.busted_anim_time * 0.6).sin() * 0.3;
                let cam_pos = Vec3::new(
                    self.player_x - 3.2 + orbit,
                    self.player_y + 1.85,
                    self.player_z + 3.4,
                );
                (cam_pos, mid, 52.0)
            }
        }
    }

    fn would_side_bump_train(&self, target_lane: i8) -> bool {
        for obs in &self.obstacles {
            if obs.lane != target_lane {
                continue;
            }
            if let SurferObstacleKind::TrainCar { has_ramp, .. } = obs.kind
                && self.player_z >= obs.z_start - 0.35
                && self.player_z <= obs.z_end + 0.35
            {
                let surface_here = if has_ramp {
                    let t = ((self.player_z - obs.z_start) / RAMP_LENGTH).clamp(0.0, 1.0);
                    obs.base_y + t * (obs.top_y - obs.base_y)
                } else {
                    obs.top_y
                };
                if self.player_y < surface_here - 0.45 {
                    return true;
                }
            }
        }
        false
    }

    fn compute_support_y(&self, prev_y: f32, prev_z: f32) -> f32 {
        let mut support_y = self.track_surface_y();
        for obs in &self.obstacles {
            let lane_x = self.lane_center_x(obs.lane);
            if (self.player_x - lane_x).abs() > 1.35 {
                continue;
            }
            if let SurferObstacleKind::TrainCar { has_ramp, .. } = obs.kind
                && self.player_z >= obs.z_start - 0.3
                && self.player_z <= obs.z_end + 0.25
            {
                if has_ramp {
                    let ramp_t = ((self.player_z - obs.z_start) / RAMP_LENGTH).clamp(0.0, 1.0);
                    let ramp_y = obs.base_y + ramp_t * (obs.top_y - obs.base_y);
                    let climbed_from_ramp = prev_z <= obs.z_start + RAMP_LENGTH + 0.25;
                    if prev_y >= ramp_y - 0.75 || climbed_from_ramp {
                        support_y = support_y.max(ramp_y);
                    }
                } else if prev_y >= obs.top_y - 0.55 {
                    support_y = support_y.max(obs.top_y);
                }
            }
        }
        support_y
    }

    fn check_obstacle_collisions(&mut self, events: &mut SurferEvents) {
        // Snapshot matching hits to avoid borrowing self.obstacles while mutating state.
        enum HitResult {
            Fatal(u64),
            Stumble(u64),
        }

        let mut hit: Option<HitResult> = None;
        for obs in &self.obstacles {
            if self.hit_obstacle_ids.contains(&obs.id) {
                continue;
            }
            let lane_x = self.lane_center_x(obs.lane);
            if (self.player_x - lane_x).abs() > 1.15 {
                continue;
            }
            if self.player_z < obs.z_start - 0.3 || self.player_z > obs.z_end + 0.2 {
                continue;
            }

            match obs.kind {
                SurferObstacleKind::TrainCar { has_ramp, .. } => {
                    let on_ramp = has_ramp && self.player_z <= obs.z_start + RAMP_LENGTH + 0.25;
                    if !on_ramp && self.player_y < obs.top_y - 0.5 {
                        hit = Some(HitResult::Fatal(obs.id));
                        break;
                    }
                }
                SurferObstacleKind::LowHurdle => {
                    if self.player_y < obs.base_y + 1.1 {
                        hit = Some(HitResult::Stumble(obs.id));
                        break;
                    }
                }
                SurferObstacleKind::OverheadArch => {
                    if !self.is_ducking() && self.player_y < obs.base_y + 1.6 {
                        hit = Some(HitResult::Stumble(obs.id));
                        break;
                    }
                }
            }
        }

        match hit {
            Some(HitResult::Fatal(id)) => {
                self.hit_obstacle_ids.push(id);
                self.trigger_busted(events);
            }
            Some(HitResult::Stumble(id)) => {
                self.hit_obstacle_ids.push(id);
                self.apply_stumble(events);
            }
            None => {}
        }
    }

    fn apply_stumble(&mut self, events: &mut SurferEvents) {
        if self.warden_distance < WARDEN_DANGER_THRESHOLD {
            self.trigger_busted(events);
        } else {
            self.warden_distance = WARDEN_STUMBLE_DISTANCE;
            self.stumble_timer = STUMBLE_DURATION_S;
            self.shake_intensity = 1.0;
            self.hit_flash = 0.85;
            events.stumbled = true;
        }
    }

    fn trigger_busted(&mut self, events: &mut SurferEvents) {
        self.phase = SurferPhase::BustedByWarden;
        self.warden_distance = 1.6;
        self.shake_intensity = 1.0;
        self.hit_flash = 1.0;
        self.busted_anim_time = 0.0;
        events.busted = true;
        if self.score > self.best_score {
            self.best_score = self.score;
            if !self.achieved_new_best_this_run {
                self.achieved_new_best_this_run = true;
                events.new_best = true;
            }
        }
    }

    fn alloc_id(&mut self) -> u64 {
        let id = self.next_entity_id;
        self.next_entity_id = self.next_entity_id.wrapping_add(1);
        id
    }

    /// Generates all real Minecraft 26.3 blocks, obstacles, and coins for dynamic segment
    /// `seg_idx >= 0` starting at `z = origin.z + DYNAMIC_START_Z + seg_idx * segment_length`.
    fn generate_segment(&mut self, seg_idx: i32) -> SurferTrackDelta {
        let seg_idx = seg_idx.max(0);
        let ox = self.config.origin.x;
        let oy = self.config.origin.y;
        let seg_len = self.config.segment_length.max(1);
        let z0 = self.dynamic_start_world_z() + seg_idx * seg_len;
        let surface_y = self.track_surface_y();

        let mut rng = SegmentRng::new(self.seed, seg_idx);
        let mut blocks: BTreeMap<(i32, i32, i32), String> = BTreeMap::new();

        // 1. Floor (y = origin.y), borders, gravel track ballast, polished deepslate dividers
        for dz in 0..seg_len {
            let z = z0 + dz;
            for dx in -5i32..=5 {
                let blk = match dx {
                    -5 | 5 => "minecraft:deepslate_bricks",
                    -3 | 0 | 3 => "minecraft:gravel",
                    _ => "minecraft:polished_deepslate",
                };
                blocks.insert((ox + dx, oy, z), blk.to_string());
            }
            // Open rails under all 3 tracks at y = origin.y + 1 (obstacles below overwrite where needed)
            for &lane_dx in &[-3i32, 0, 3] {
                blocks.insert(
                    (ox + lane_dx, oy + 1, z),
                    "minecraft:rail[shape=north_south]".to_string(),
                );
            }
        }

        // 2. Urban side city walls (x = origin.x - 6 and +6, y = oy..=oy + 6) + windows + street lamps
        const FACADES: [&str; 3] = [
            "minecraft:bricks",
            "minecraft:deepslate_tiles",
            "minecraft:light_gray_concrete",
        ];
        let left_facade = FACADES[(rng.next_u64() as usize) % FACADES.len()];
        let right_facade = FACADES[(rng.next_u64() as usize) % FACADES.len()];

        for dz in 0..seg_len {
            let z = z0 + dz;
            let is_window_z = matches!(dz, 2 | 3 | 7 | 8);
            for dy in 0i32..=6 {
                let y = oy + dy;
                let is_window_y = dy == 2 || dy == 4;
                let l_blk = if is_window_z && is_window_y {
                    "minecraft:glass"
                } else {
                    left_facade
                };
                let r_blk = if is_window_z && is_window_y {
                    "minecraft:glass"
                } else {
                    right_facade
                };
                blocks.insert((ox - 6, y, z), l_blk.to_string());
                blocks.insert((ox + 6, y, z), r_blk.to_string());
            }
        }

        // Glowing sea lantern street lamps on iron bar posts every segment (every 12 blocks)
        for &side_dx in &[-5i32, 5] {
            for dy in 1..=3 {
                blocks.insert((ox + side_dx, oy + dy, z0), "minecraft:iron_bars".to_string());
            }
            blocks.insert(
                (ox + side_dx, oy + 4, z0),
                "minecraft:sea_lantern".to_string(),
            );
        }

        // 3. Dynamic Obstacles & Coins (seg_idx = 0 begins right past the permanent Start Plaza)
        {
            let lane_plans = self.plan_segment_lanes(seg_idx, &mut rng);
            for (idx, &lane) in [-1i8, 0, 1].iter().enumerate() {
                let lx = ox + (lane as i32) * 3;
                let lane_cx = self.lane_center_x(lane);
                match lane_plans[idx] {
                    LanePlan::Open { coins } => {
                        if coins {
                            for i in 0..4 {
                                let id = self.alloc_id();
                                self.coins.push(SurferCoin {
                                    id,
                                    pos: Vec3::new(
                                        lane_cx,
                                        surface_y + 0.85,
                                        z0 as f32 + 2.5 + i as f32 * 2.0,
                                    ),
                                    lane,
                                    collected: false,
                                    spin_phase: i as f32 * 0.5,
                                });
                            }
                        }
                    }
                    LanePlan::LowHurdle => {
                        let hz = z0 + 5;
                        blocks.insert((lx - 1, oy + 1, hz), "minecraft:oak_fence".to_string());
                        blocks.insert((lx, oy + 1, hz), "minecraft:yellow_concrete".to_string());
                        blocks.insert((lx + 1, oy + 1, hz), "minecraft:oak_fence".to_string());

                        let obs_id = self.alloc_id();
                        self.obstacles.push(SurferObstacle {
                            id: obs_id,
                            lane,
                            z_start: hz as f32,
                            z_end: (hz + 1) as f32,
                            base_y: surface_y,
                            top_y: surface_y + 1.1,
                            kind: SurferObstacleKind::LowHurdle,
                        });

                        // Coin jump arc guiding the player right over the hurdle
                        for (i, (dz_off, dy_off)) in
                            [(3.5f32, 1.35f32), (5.5, 2.25), (7.5, 1.35)].iter().enumerate()
                        {
                            let cid = self.alloc_id();
                            self.coins.push(SurferCoin {
                                id: cid,
                                pos: Vec3::new(lane_cx, surface_y + *dy_off, z0 as f32 + *dz_off),
                                lane,
                                collected: false,
                                spin_phase: i as f32 * 0.6,
                            });
                        }
                    }
                    LanePlan::OverheadArch => {
                        let az = z0 + 5;
                        blocks.insert((lx - 1, oy + 1, az), "minecraft:iron_bars".to_string());
                        blocks.insert((lx + 1, oy + 1, az), "minecraft:iron_bars".to_string());
                        blocks.insert((lx - 1, oy + 2, az), "minecraft:red_concrete".to_string());
                        blocks.insert(
                            (lx, oy + 2, az),
                            "minecraft:lantern[hanging=true]".to_string(),
                        );
                        blocks.insert((lx + 1, oy + 2, az), "minecraft:red_concrete".to_string());
                        for bx in (lx - 1)..=(lx + 1) {
                            blocks.insert((bx, oy + 3, az), "minecraft:red_concrete".to_string());
                        }

                        let obs_id = self.alloc_id();
                        self.obstacles.push(SurferObstacle {
                            id: obs_id,
                            lane,
                            z_start: az as f32,
                            z_end: (az + 1) as f32,
                            base_y: surface_y,
                            top_y: surface_y + 3.0,
                            kind: SurferObstacleKind::OverheadArch,
                        });

                        // Low duck coins tucked cleanly beneath the overhead arch
                        for i in 0..3 {
                            let cid = self.alloc_id();
                            self.coins.push(SurferCoin {
                                id: cid,
                                pos: Vec3::new(
                                    lane_cx,
                                    surface_y + 0.55,
                                    z0 as f32 + 3.8 + i as f32 * 1.6,
                                ),
                                lane,
                                collected: false,
                                spin_phase: i as f32 * 0.5,
                            });
                        }
                    }
                    LanePlan::TrainCar { has_ramp, palette } => {
                        let (primary, stripe) = match palette % 3 {
                            0 => ("minecraft:red_concrete", "minecraft:white_concrete"),
                            1 => ("minecraft:blue_concrete", "minecraft:light_blue_concrete"),
                            _ => ("minecraft:oxidized_copper", "minecraft:cut_copper"),
                        };

                        let train_z_start = z0 + 2;
                        let body_z_start = if has_ramp {
                            // 3-step climbable oak ramp at dz = 2, 3, 4 leading right onto roof (y0 + 3)
                            for bx in (lx - 1)..=(lx + 1) {
                                blocks.insert(
                                    (bx, oy + 1, train_z_start),
                                    "minecraft:oak_stairs[facing=south]".to_string(),
                                );
                                blocks.insert(
                                    (bx, oy + 1, train_z_start + 1),
                                    "minecraft:oak_planks".to_string(),
                                );
                                blocks.insert(
                                    (bx, oy + 2, train_z_start + 1),
                                    "minecraft:oak_stairs[facing=south]".to_string(),
                                );
                                blocks.insert(
                                    (bx, oy + 1, train_z_start + 2),
                                    "minecraft:oak_planks".to_string(),
                                );
                                blocks.insert(
                                    (bx, oy + 2, train_z_start + 2),
                                    "minecraft:oak_planks".to_string(),
                                );
                                blocks.insert(
                                    (bx, oy + 3, train_z_start + 2),
                                    "minecraft:oak_stairs[facing=south]".to_string(),
                                );
                            }
                            train_z_start + 3
                        } else {
                            train_z_start
                        };
                        let train_z_end = train_z_start + TRAIN_LENGTH as i32; // exclusive (dz = 2..10)

                        for tz in body_z_start..train_z_end {
                            let is_front_cab = !has_ramp && tz == train_z_start;
                            let is_side_window = (tz - train_z_start) % 2 == 0;
                            for bx in (lx - 1)..=(lx + 1) {
                                let is_edge = bx == lx - 1 || bx == lx + 1;
                                // Lower hull (y = oy + 1)
                                let b1 = if is_front_cab && is_edge {
                                    "minecraft:sea_lantern"
                                } else {
                                    primary
                                };
                                blocks.insert((bx, oy + 1, tz), b1.to_string());

                                // Mid band with cab windshield & passenger windows (y = oy + 2)
                                let b2 = if is_front_cab || (is_side_window && is_edge) {
                                    "minecraft:tinted_glass"
                                } else {
                                    stripe
                                };
                                blocks.insert((bx, oy + 2, tz), b2.to_string());

                                // Roof (y = oy + 3)
                                blocks.insert((bx, oy + 3, tz), primary.to_string());
                            }
                        }

                        let obs_id = self.alloc_id();
                        self.obstacles.push(SurferObstacle {
                            id: obs_id,
                            lane,
                            z_start: train_z_start as f32,
                            z_end: train_z_end as f32,
                            base_y: surface_y,
                            top_y: surface_y + TRAIN_HEIGHT,
                            kind: SurferObstacleKind::TrainCar {
                                length: TRAIN_LENGTH,
                                height: TRAIN_HEIGHT,
                                has_ramp,
                            },
                        });

                        // Rewarding golden coin line along the train roof!
                        if has_ramp {
                            for i in 0..4 {
                                let cid = self.alloc_id();
                                self.coins.push(SurferCoin {
                                    id: cid,
                                    pos: Vec3::new(
                                        lane_cx,
                                        surface_y + TRAIN_HEIGHT + 0.85,
                                        (body_z_start as f32) + 0.6 + i as f32 * 1.3,
                                    ),
                                    lane,
                                    collected: false,
                                    spin_phase: i as f32 * 0.4,
                                });
                            }
                        }
                    }
                }
            }
        }

        let mut placed_positions = Vec::with_capacity(blocks.len());
        let mut place_blocks = Vec::with_capacity(blocks.len());
        for ((x, y, z), state) in blocks {
            let p = IVec3::new(x, y, z);
            placed_positions.push(p);
            place_blocks.push((p, state));
        }
        self.active_segments.insert(seg_idx, placed_positions);

        SurferTrackDelta {
            place_blocks,
            clear_blocks: Vec::new(),
        }
    }

    /// Selects obstacles for all 3 lanes with a strict **solvability invariant**:
    /// every segment MUST leave at least one lane strictly passable (`Open`, `LowHurdle`,
    /// or `TrainCar { has_ramp: true }`) so no 3-wall deadlock can ever spawn.
    fn plan_segment_lanes(&self, seg_idx: i32, rng: &mut SegmentRng) -> [LanePlan; 3] {
        // First dynamic segment (seg_idx == 0 at z = 28..40) is an iconic onboarding showcase:
        // 1 ramp train, 1 open coin lane, 1 low hurdle right beyond the Start Plaza arch.
        if seg_idx == 0 {
            return [
                LanePlan::TrainCar {
                    has_ramp: true,
                    palette: 0,
                },
                LanePlan::Open { coins: true },
                LanePlan::LowHurdle,
            ];
        }

        let mut plans = [LanePlan::Open { coins: false }; 3];
        for slot in &mut plans {
            let roll = rng.next_u64() % 100;
            *slot = if roll < 26 {
                LanePlan::Open {
                    coins: (rng.next_u64() % 100) < 65,
                }
            } else if roll < 46 {
                LanePlan::LowHurdle
            } else if roll < 62 {
                LanePlan::OverheadArch
            } else if roll < 80 {
                LanePlan::TrainCar {
                    has_ramp: true,
                    palette: (rng.next_u64() % 3) as u8,
                }
            } else {
                LanePlan::TrainCar {
                    has_ramp: false,
                    palette: (rng.next_u64() % 3) as u8,
                }
            };
        }

        // Solvability Guarantee: at least one lane MUST be Open, LowHurdle, or ramp TrainCar.
        let has_passable_lane = plans.iter().any(|p| p.is_strictly_passable());
        if !has_passable_lane {
            let pick = (rng.next_u64() as usize) % 3;
            plans[pick] = match rng.next_u64() % 3 {
                0 => LanePlan::Open { coins: true },
                1 => LanePlan::LowHurdle,
                _ => LanePlan::TrainCar {
                    has_ramp: true,
                    palette: (rng.next_u64() % 3) as u8,
                },
            };
        }

        // Also guarantee at least one coin opportunity per segment for great arcade pacing.
        if plans
            .iter()
            .all(|p| matches!(p, LanePlan::Open { coins: false } | LanePlan::TrainCar { has_ramp: false, .. }))
            && let Some(open) = plans
                .iter_mut()
                .find(|p| matches!(p, LanePlan::Open { coins: false }))
        {
            *open = LanePlan::Open { coins: true };
        }

        plans
    }
}

#[derive(Clone, Copy, Debug)]
enum LanePlan {
    Open { coins: bool },
    LowHurdle,
    OverheadArch,
    TrainCar { has_ramp: bool, palette: u8 },
}

impl LanePlan {
    fn is_strictly_passable(self) -> bool {
        matches!(
            self,
            Self::Open { .. } | Self::LowHurdle | Self::TrainCar { has_ramp: true, .. }
        )
    }
}

/// Deterministic SplitMix64 PRNG seeded per `(world_seed, segment_idx)`.
struct SegmentRng {
    state: u64,
}

#[inline]
fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

#[inline]
fn smoothstep(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

impl SegmentRng {
    fn new(seed: u64, seg_idx: i32) -> Self {
        let mixed = seed
            ^ ((seg_idx as i64 as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15))
            ^ 0xD1B5_4A32_D192_ED03;
        Self { state: mixed }
    }

    fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
}

// ============================================================================
// Custom Arcade egui Overlays (Title Menu, Live HUD, Busted Game Over Screen)
// ============================================================================

const GOLD_BRIGHT: Color32 = Color32::from_rgb(255, 214, 68);
const GOLD_DEEP: Color32 = Color32::from_rgb(198, 134, 18);
const EMERALD_BRIGHT: Color32 = Color32::from_rgb(64, 232, 132);
const EMERALD_DARK: Color32 = Color32::from_rgb(14, 72, 40);
const CRIMSON_BRIGHT: Color32 = Color32::from_rgb(245, 62, 74);
const CRIMSON_DARK: Color32 = Color32::from_rgb(78, 14, 22);
const CYAN_ACCENT: Color32 = Color32::from_rgb(88, 224, 255);

/// Draws the vibrant arcade **`MINECRAFT SURFER`** start menu overlay over the live Horizon view.
pub fn draw_surfer_menu_overlay(
    ui: &mut Ui,
    rect: Rect,
    best_score: u64,
) -> Option<SurferMenuAction> {
    let painter = ui.painter().with_clip_rect(rect);

    // 1. Subtle 2-band translucent scrim so the live 3D Horizon world, coins & Warden shine through
    let mid_y = rect.center().y;
    painter.rect_filled(
        Rect::from_min_max(rect.min, Pos2::new(rect.right(), mid_y)),
        CornerRadius::ZERO,
        Color32::from_rgba_unmultiplied(8, 14, 22, 118),
    );
    painter.rect_filled(
        Rect::from_min_max(Pos2::new(rect.left(), mid_y), rect.max),
        CornerRadius::ZERO,
        Color32::from_rgba_unmultiplied(6, 10, 18, 178),
    );

    // 2. Glowing gold/emerald title banner
    let title_y = rect.top() + (rect.height() * 0.22).clamp(52.0, 150.0);
    let title_size = (rect.width() * 0.052).clamp(26.0, 54.0);
    let title_font = FontId::monospace(title_size);
    let title_pos = Pos2::new(rect.center().x, title_y);

    // Layered emerald glow + bold shadow + golden arcade face
    painter.text(
        title_pos + Vec2::new(-2.0, -1.5),
        Align2::CENTER_CENTER,
        "MINECRAFT SURFER",
        title_font.clone(),
        Color32::from_rgba_unmultiplied(64, 232, 132, 150),
    );
    painter.text(
        title_pos + Vec2::new(3.5, 4.0),
        Align2::CENTER_CENTER,
        "MINECRAFT SURFER",
        title_font.clone(),
        Color32::from_black_alpha(230),
    );
    painter.text(
        title_pos,
        Align2::CENTER_CENTER,
        "MINECRAFT SURFER",
        title_font,
        GOLD_BRIGHT,
    );

    // Decorative gold/emerald underline rule
    let rule_half = (rect.width() * 0.22).clamp(90.0, 230.0);
    let rule_y = title_y + title_size * 0.62;
    painter.line_segment(
        [
            Pos2::new(rect.center().x - rule_half, rule_y),
            Pos2::new(rect.center().x, rule_y),
        ],
        Stroke::new(2.5, EMERALD_BRIGHT),
    );
    painter.line_segment(
        [
            Pos2::new(rect.center().x, rule_y),
            Pos2::new(rect.center().x + rule_half, rule_y),
        ],
        Stroke::new(2.5, GOLD_BRIGHT),
    );

    // Subtitle
    let sub_y = rule_y + 18.0;
    let sub_font = FontId::monospace((title_size * 0.28).clamp(11.0, 15.5));
    let subtitle = "INFINITE HORIZON EDITION • ESCAPE THE WARDEN";
    painter.text(
        Pos2::new(rect.center().x + 1.5, sub_y + 1.5),
        Align2::CENTER_CENTER,
        subtitle,
        sub_font.clone(),
        Color32::from_black_alpha(210),
    );
    painter.text(
        Pos2::new(rect.center().x, sub_y),
        Align2::CENTER_CENTER,
        subtitle,
        sub_font,
        Color32::from_rgb(206, 246, 224),
    );

    // 3. High Score gold badge
    let badge_w = 216.0;
    let badge_h = 30.0;
    let badge_rect = Rect::from_min_size(
        Pos2::new(rect.center().x - badge_w * 0.5, sub_y + 20.0),
        Vec2::new(badge_w, badge_h),
    );
    painter.rect_filled(
        badge_rect,
        CornerRadius::same(15),
        Color32::from_rgba_unmultiplied(16, 20, 30, 215),
    );
    painter.rect_stroke(
        badge_rect,
        CornerRadius::same(15),
        Stroke::new(1.5, GOLD_BRIGHT),
        StrokeKind::Inside,
    );
    painter.circle_filled(
        Pos2::new(badge_rect.left() + 18.0, badge_rect.center().y),
        5.5,
        GOLD_BRIGHT,
    );
    painter.text(
        Pos2::new(badge_rect.center().x + 6.0, badge_rect.center().y),
        Align2::CENTER_CENTER,
        format!("HIGH SCORE  {best_score:06}"),
        FontId::monospace(12.5),
        GOLD_BRIGHT,
    );

    // 4. Primary PLAY button + secondary Back to Studio Editor button
    let mut action = None;
    let play_w = (rect.width() * 0.28).clamp(210.0, 300.0);
    let play_h = 52.0;
    let play_y = (badge_rect.bottom() + 26.0).max(rect.center().y + 4.0);
    let play_rect = Rect::from_min_size(
        Pos2::new(rect.center().x - play_w * 0.5, play_y),
        Vec2::new(play_w, play_h),
    );
    let play_resp = ui.interact(
        play_rect,
        ui.scope_id().with("surfer_menu_play_btn"),
        Sense::click(),
    );
    let play_hovered = play_resp.hovered();

    if play_hovered {
        painter.rect_stroke(
            play_rect.expand(3.0),
            CornerRadius::same(12),
            Stroke::new(3.0, Color32::from_rgba_unmultiplied(255, 214, 68, 160)),
            StrokeKind::Outside,
        );
    }
    painter.rect_filled(
        play_rect,
        CornerRadius::same(10),
        if play_hovered {
            Color32::from_rgb(76, 245, 146)
        } else {
            EMERALD_BRIGHT
        },
    );
    painter.rect_stroke(
        play_rect,
        CornerRadius::same(10),
        Stroke::new(2.0, if play_hovered { GOLD_BRIGHT } else { Color32::WHITE }),
        StrokeKind::Inside,
    );
    painter.text(
        play_rect.center() + Vec2::new(0.0, 1.5),
        Align2::CENTER_CENTER,
        "PLAY",
        FontId::monospace(24.0),
        EMERALD_DARK,
    );
    painter.text(
        play_rect.center(),
        Align2::CENTER_CENTER,
        "PLAY",
        FontId::monospace(24.0),
        Color32::from_rgb(10, 26, 16),
    );
    if play_resp.clicked() {
        action = Some(SurferMenuAction::StartRun);
    }

    // Secondary Back to Studio Editor button
    let edit_w = (play_w * 0.84).max(196.0);
    let edit_h = 34.0;
    let edit_rect = Rect::from_min_size(
        Pos2::new(rect.center().x - edit_w * 0.5, play_rect.bottom() + 12.0),
        Vec2::new(edit_w, edit_h),
    );
    let edit_resp = ui.interact(
        edit_rect,
        ui.scope_id().with("surfer_menu_editor_btn"),
        Sense::click(),
    );
    let edit_hovered = edit_resp.hovered();
    painter.rect_filled(
        edit_rect,
        CornerRadius::same(8),
        if edit_hovered {
            Color32::from_rgba_unmultiplied(38, 46, 62, 225)
        } else {
            Color32::from_rgba_unmultiplied(18, 22, 32, 200)
        },
    );
    painter.rect_stroke(
        edit_rect,
        CornerRadius::same(8),
        Stroke::new(
            1.2,
            if edit_hovered {
                GOLD_BRIGHT
            } else {
                Color32::from_rgba_unmultiplied(180, 195, 218, 120)
            },
        ),
        StrokeKind::Inside,
    );
    painter.text(
        edit_rect.center(),
        Align2::CENTER_CENTER,
        "Back to Studio Editor",
        FontId::proportional(13.5),
        if edit_hovered {
            Color32::WHITE
        } else {
            Color32::from_rgb(212, 220, 232)
        },
    );
    if edit_resp.clicked() {
        action = Some(SurferMenuAction::OpenEditor);
    }

    // 5. Concise controls strip along the bottom
    let strip_text = "A / D: Switch Lanes • Space: Jump • S: Duck";
    let strip_w = 340.0f32.min(rect.width() - 24.0).max(200.0);
    let strip_h = 28.0;
    let strip_y = (rect.bottom() - strip_h - 18.0).max(edit_rect.bottom() + 14.0);
    let strip_rect = Rect::from_min_size(
        Pos2::new(rect.center().x - strip_w * 0.5, strip_y),
        Vec2::new(strip_w, strip_h),
    );
    painter.rect_filled(
        strip_rect,
        CornerRadius::same(14),
        Color32::from_rgba_unmultiplied(10, 14, 22, 196),
    );
    painter.rect_stroke(
        strip_rect,
        CornerRadius::same(14),
        Stroke::new(1.0, Color32::from_rgba_unmultiplied(64, 232, 132, 95)),
        StrokeKind::Inside,
    );
    painter.text(
        strip_rect.center(),
        Align2::CENTER_CENTER,
        strip_text,
        FontId::monospace(11.5),
        Color32::from_rgb(224, 234, 245),
    );

    action
}

/// Draws the live in-run **Minecraft Surfer** arcade HUD (Score/Coins/Distance/Speed top-right,
/// Warden Proximity danger bar top-left, subtle controls pill bottom-center, and hit flash).
pub fn draw_surfer_hud_overlay(painter: &Painter, rect: Rect, engine: &SurferEngine) {
    let painter = painter.with_clip_rect(rect);

    // 0. Subtle crimson hit flash border on stumble / collision
    if engine.hit_flash > 0.01 {
        let alpha = (engine.hit_flash.clamp(0.0, 1.0) * 140.0).round() as u8;
        painter.rect_stroke(
            rect.shrink(3.0),
            CornerRadius::ZERO,
            Stroke::new(10.0, Color32::from_rgba_unmultiplied(245, 42, 58, alpha)),
            StrokeKind::Inside,
        );
    }

    // 0b. Cinematic Intro Cutscene letterbox + dramatic "! OFFICER WARDEN !" / "RUN!" banner
    if engine.phase == SurferPhase::IntroCutscene {
        let fade_out = if engine.intro_timer > INTRO_STARTLED_END_S {
            1.0 - ((engine.intro_timer - INTRO_STARTLED_END_S)
                / (INTRO_TOTAL_DURATION_S - INTRO_STARTLED_END_S))
                .clamp(0.0, 1.0)
        } else {
            1.0
        };
        let bar_h = (rect.height() * 0.06).clamp(18.0, 38.0) * fade_out;
        if bar_h > 1.0 {
            let bar_col = Color32::from_rgba_unmultiplied(6, 8, 14, (215.0 * fade_out) as u8);
            painter.rect_filled(
                Rect::from_min_size(rect.min, Vec2::new(rect.width(), bar_h)),
                CornerRadius::ZERO,
                bar_col,
            );
            painter.rect_filled(
                Rect::from_min_size(
                    Pos2::new(rect.left(), rect.bottom() - bar_h),
                    Vec2::new(rect.width(), bar_h),
                ),
                CornerRadius::ZERO,
                bar_col,
            );
        }

        if let Some((headline, subline)) = engine.intro_caption() {
            let urgent = engine.intro_timer >= INTRO_ROAR_TIME_S;
            let pulse = ((engine.intro_timer * 14.0).sin() * 0.5 + 0.5).clamp(0.0, 1.0);
            let card_w = (rect.width() * 0.44).clamp(280.0, 480.0);
            let card_h = 84.0;
            let card_y = rect.top() + (rect.height() * 0.16).clamp(36.0, 110.0);
            let card_rect = Rect::from_min_size(
                Pos2::new(rect.center().x - card_w * 0.5, card_y),
                Vec2::new(card_w, card_h),
            );
            let border_col = if urgent {
                Color32::from_rgba_unmultiplied(
                    255,
                    (62.0 + 70.0 * pulse) as u8,
                    (66.0 + 28.0 * pulse) as u8,
                    (245.0 * fade_out.max(0.35)) as u8,
                )
            } else {
                Color32::from_rgba_unmultiplied(88, 224, 255, 220)
            };
            let bg_col = if urgent {
                Color32::from_rgba_unmultiplied(44, 10, 16, (226.0 * fade_out.max(0.35)) as u8)
            } else {
                Color32::from_rgba_unmultiplied(12, 18, 28, 218)
            };

            painter.rect_filled(card_rect, CornerRadius::same(12), bg_col);
            painter.rect_stroke(
                card_rect,
                CornerRadius::same(12),
                Stroke::new(2.2, border_col),
                StrokeKind::Inside,
            );
            let head_pos = Pos2::new(card_rect.center().x, card_rect.top() + 29.0);
            painter.text(
                head_pos + Vec2::new(2.0, 2.0),
                Align2::CENTER_CENTER,
                headline,
                FontId::monospace(23.0),
                Color32::from_black_alpha(220),
            );
            painter.text(
                head_pos,
                Align2::CENTER_CENTER,
                headline,
                FontId::monospace(23.0),
                if urgent { CRIMSON_BRIGHT } else { CYAN_ACCENT },
            );

            let sub_pos = Pos2::new(card_rect.center().x, card_rect.bottom() - 22.0);
            let sub_size = if subline == "RUN!" { 20.0 } else { 13.0 };
            painter.text(
                sub_pos + Vec2::new(1.5, 1.5),
                Align2::CENTER_CENTER,
                subline,
                FontId::monospace(sub_size),
                Color32::from_black_alpha(220),
            );
            painter.text(
                sub_pos,
                Align2::CENTER_CENTER,
                subline,
                FontId::monospace(sub_size),
                if subline == "RUN!" {
                    GOLD_BRIGHT
                } else {
                    Color32::from_rgb(232, 240, 250)
                },
            );
        }
        return;
    }

    // 1. Top-Right: SCORE, COINS, DISTANCE & SPEED arcade card
    let card_w = 228.0;
    let card_h = 104.0;
    let card_rect = Rect::from_min_size(
        Pos2::new(rect.right() - card_w - 16.0, rect.top() + 16.0),
        Vec2::new(card_w, card_h),
    );
    painter.rect_filled(
        card_rect,
        CornerRadius::same(10),
        Color32::from_rgba_unmultiplied(12, 16, 26, 214),
    );
    painter.rect_stroke(
        card_rect,
        CornerRadius::same(10),
        Stroke::new(1.5, CYAN_ACCENT),
        StrokeKind::Inside,
    );

    // Score row (big tabular digits)
    painter.text(
        Pos2::new(card_rect.left() + 12.0, card_rect.top() + 12.0),
        Align2::LEFT_TOP,
        "SCORE",
        FontId::monospace(10.5),
        CYAN_ACCENT,
    );
    painter.text(
        Pos2::new(card_rect.right() - 12.0, card_rect.top() + 7.0),
        Align2::RIGHT_TOP,
        format!("{:06}", engine.score),
        FontId::monospace(21.0),
        Color32::WHITE,
    );

    // Coins golden pill
    let coin_pill = Rect::from_min_size(
        Pos2::new(card_rect.left() + 10.0, card_rect.top() + 40.0),
        Vec2::new(card_w - 20.0, 26.0),
    );
    painter.rect_filled(
        coin_pill,
        CornerRadius::same(13),
        Color32::from_rgba_unmultiplied(54, 42, 12, 200),
    );
    painter.rect_stroke(
        coin_pill,
        CornerRadius::same(13),
        Stroke::new(1.1, GOLD_BRIGHT),
        StrokeKind::Inside,
    );
    painter.circle_filled(
        Pos2::new(coin_pill.left() + 14.0, coin_pill.center().y),
        5.5,
        GOLD_BRIGHT,
    );
    painter.circle_stroke(
        Pos2::new(coin_pill.left() + 14.0, coin_pill.center().y),
        5.5,
        Stroke::new(1.1, GOLD_DEEP),
    );
    painter.text(
        Pos2::new(coin_pill.left() + 26.0, coin_pill.center().y),
        Align2::LEFT_CENTER,
        "COINS",
        FontId::monospace(10.5),
        GOLD_BRIGHT,
    );
    painter.text(
        Pos2::new(coin_pill.right() - 12.0, coin_pill.center().y),
        Align2::RIGHT_CENTER,
        format!("{}", engine.coins_collected),
        FontId::monospace(14.5),
        Color32::from_rgb(255, 236, 148),
    );

    // Distance (m) & Speed (m/s) bottom row
    let foot_y = card_rect.bottom() - 15.0;
    painter.text(
        Pos2::new(card_rect.left() + 12.0, foot_y),
        Align2::LEFT_CENTER,
        format!("DIST {:.0}m", engine.distance),
        FontId::monospace(11.0),
        Color32::from_rgb(186, 198, 218),
    );
    painter.text(
        Pos2::new(card_rect.right() - 12.0, foot_y),
        Align2::RIGHT_CENTER,
        format!("{:.1} m/s", engine.speed),
        FontId::monospace(11.0),
        EMERALD_BRIGHT,
    );

    // 2. Top-Left: WARDEN PROXIMITY danger bar
    let danger_close = engine.warden_distance < 4.0;
    let pulse = ((engine.elapsed_run_s * 9.0).sin() * 0.5 + 0.5).clamp(0.0, 1.0);
    let warn_w = 220.0;
    let warn_h = 54.0;
    let warn_rect = Rect::from_min_size(
        Pos2::new(rect.left() + 16.0, rect.top() + 16.0),
        Vec2::new(warn_w, warn_h),
    );
    let border_col = if danger_close {
        Color32::from_rgba_unmultiplied(
            255,
            (46.0 + 48.0 * pulse) as u8,
            (62.0 + 30.0 * pulse) as u8,
            255,
        )
    } else {
        Color32::from_rgb(64, 198, 178)
    };
    let bg_col = if danger_close {
        Color32::from_rgba_unmultiplied(54, 12, 18, (205.0 + 35.0 * pulse) as u8)
    } else {
        Color32::from_rgba_unmultiplied(12, 18, 26, 205)
    };

    painter.rect_filled(warn_rect, CornerRadius::same(8), bg_col);
    painter.rect_stroke(
        warn_rect,
        CornerRadius::same(8),
        Stroke::new(if danger_close { 2.0 } else { 1.3 }, border_col),
        StrokeKind::Inside,
    );

    let header_label = if danger_close {
        "WARDEN CLOSE!"
    } else {
        "WARDEN PROXIMITY"
    };
    painter.text(
        Pos2::new(warn_rect.left() + 10.0, warn_rect.top() + 10.0),
        Align2::LEFT_TOP,
        header_label,
        FontId::monospace(if danger_close { 11.5 } else { 10.0 }),
        if danger_close {
            CRIMSON_BRIGHT
        } else {
            Color32::from_rgb(142, 224, 212)
        },
    );
    painter.text(
        Pos2::new(warn_rect.right() - 10.0, warn_rect.top() + 10.0),
        Align2::RIGHT_TOP,
        format!("{:.1}m", engine.warden_distance),
        FontId::monospace(10.5),
        Color32::from_rgb(225, 232, 240),
    );

    // Progress bar track + fill
    let bar_rect = Rect::from_min_size(
        Pos2::new(warn_rect.left() + 10.0, warn_rect.bottom() - 18.0),
        Vec2::new(warn_w - 20.0, 9.0),
    );
    painter.rect_filled(
        bar_rect,
        CornerRadius::same(4),
        Color32::from_rgba_unmultiplied(24, 28, 38, 220),
    );
    let fill_ratio = engine.warden_danger_ratio();
    if fill_ratio > 0.01 {
        let fill_rect = Rect::from_min_size(
            bar_rect.min,
            Vec2::new((bar_rect.width() * fill_ratio).max(6.0), bar_rect.height()),
        );
        let fill_col = if danger_close {
            CRIMSON_BRIGHT
        } else if fill_ratio > 0.45 {
            GOLD_BRIGHT
        } else {
            EMERALD_BRIGHT
        };
        painter.rect_filled(fill_rect, CornerRadius::same(4), fill_col);
    }

    // 3. Bottom-Center subtle controls pill
    let hint_text = "A/D Lanes • Space Jump • S Duck • Shift+F5 Editor";
    let pill_w = 356.0f32.min(rect.width() - 24.0).max(200.0);
    let pill_h = 24.0;
    let pill_rect = Rect::from_min_size(
        Pos2::new(rect.center().x - pill_w * 0.5, rect.bottom() - pill_h - 14.0),
        Vec2::new(pill_w, pill_h),
    );
    painter.rect_filled(
        pill_rect,
        CornerRadius::same(12),
        Color32::from_rgba_unmultiplied(10, 14, 20, 165),
    );
    painter.rect_stroke(
        pill_rect,
        CornerRadius::same(12),
        Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 42)),
        StrokeKind::Inside,
    );
    painter.text(
        pill_rect.center(),
        Align2::CENTER_CENTER,
        hint_text,
        FontId::monospace(10.5),
        Color32::from_rgb(206, 216, 230),
    );
}

/// Draws the dramatic crimson-accented **`BUSTED BY THE WARDEN!`** game over overlay.
pub fn draw_surfer_busted_overlay(
    ui: &mut Ui,
    rect: Rect,
    engine: &SurferEngine,
) -> Option<SurferBustedAction> {
    let painter = ui.painter().with_clip_rect(rect);

    // 1. Crimson-tinted dramatic dark backdrop
    painter.rect_filled(
        rect,
        CornerRadius::ZERO,
        Color32::from_rgba_unmultiplied(20, 6, 10, 178),
    );

    // 2. Centered crimson-accented card
    let card_w = (rect.width() * 0.52).clamp(320.0, 460.0);
    let card_h = 316.0;
    let card_rect = Rect::from_center_size(rect.center(), Vec2::new(card_w, card_h));

    painter.rect_filled(
        card_rect,
        CornerRadius::same(14),
        Color32::from_rgba_unmultiplied(18, 14, 20, 238),
    );
    painter.rect_stroke(
        card_rect,
        CornerRadius::same(14),
        Stroke::new(2.2, CRIMSON_BRIGHT),
        StrokeKind::Inside,
    );

    // Top crimson header strip
    let header_rect = Rect::from_min_size(card_rect.min, Vec2::new(card_w, 64.0));
    painter.rect_filled(
        header_rect,
        CornerRadius {
            nw: 14,
            ne: 14,
            sw: 0,
            se: 0,
        },
        CRIMSON_DARK,
    );
    painter.text(
        Pos2::new(header_rect.center().x, header_rect.top() + 26.0),
        Align2::CENTER_CENTER,
        "BUSTED BY THE WARDEN!",
        FontId::monospace(21.0),
        Color32::from_rgb(255, 224, 226),
    );
    painter.text(
        Pos2::new(header_rect.center().x, header_rect.top() + 48.0),
        Align2::CENTER_CENTER,
        "THE DEEP DARK OFFICER CAUGHT YOU",
        FontId::monospace(10.5),
        Color32::from_rgb(255, 134, 142),
    );

    // 3. 2x2 Stats grid: Final Score, Best Score, Coins, Distance
    let pad = 18.0;
    let gap = 10.0;
    let cell_w = (card_w - pad * 2.0 - gap) * 0.5;
    let cell_h = 54.0;
    let grid_top = header_rect.bottom() + 16.0;

    let stats = [
        (
            "FINAL SCORE",
            format!("{:06}", engine.score),
            Color32::WHITE,
            Color32::from_rgba_unmultiplied(255, 255, 255, 38),
        ),
        (
            "BEST SCORE",
            format!("{:06}", engine.best_score),
            GOLD_BRIGHT,
            GOLD_DEEP,
        ),
        (
            "COINS",
            format!("{}", engine.coins_collected),
            GOLD_BRIGHT,
            Color32::from_rgba_unmultiplied(255, 214, 68, 70),
        ),
        (
            "DISTANCE",
            format!("{:.0} m", engine.distance),
            CYAN_ACCENT,
            Color32::from_rgba_unmultiplied(88, 224, 255, 70),
        ),
    ];

    for (idx, (label, value, val_col, stroke_col)) in stats.iter().enumerate() {
        let col = (idx % 2) as f32;
        let row = (idx / 2) as f32;
        let cell_rect = Rect::from_min_size(
            Pos2::new(
                card_rect.left() + pad + col * (cell_w + gap),
                grid_top + row * (cell_h + gap),
            ),
            Vec2::new(cell_w, cell_h),
        );
        painter.rect_filled(
            cell_rect,
            CornerRadius::same(8),
            Color32::from_rgba_unmultiplied(26, 24, 34, 220),
        );
        painter.rect_stroke(
            cell_rect,
            CornerRadius::same(8),
            Stroke::new(1.0, *stroke_col),
            StrokeKind::Inside,
        );
        painter.text(
            Pos2::new(cell_rect.left() + 10.0, cell_rect.top() + 8.0),
            Align2::LEFT_TOP,
            *label,
            FontId::monospace(9.5),
            Color32::from_rgb(168, 176, 192),
        );
        painter.text(
            Pos2::new(cell_rect.left() + 10.0, cell_rect.bottom() - 10.0),
            Align2::LEFT_BOTTOM,
            value,
            FontId::monospace(18.0),
            *val_col,
        );
    }

    // 4. Primary PLAY AGAIN button & Secondary Return to Editor button
    let mut action = None;
    let btn_w = card_w - pad * 2.0;
    let play_y = grid_top + cell_h * 2.0 + gap + 16.0;
    let again_rect = Rect::from_min_size(
        Pos2::new(card_rect.left() + pad, play_y),
        Vec2::new(btn_w, 42.0),
    );
    let again_resp = ui.interact(
        again_rect,
        ui.scope_id().with("surfer_busted_play_again"),
        Sense::click(),
    );
    let again_hovered = again_resp.hovered();
    painter.rect_filled(
        again_rect,
        CornerRadius::same(8),
        if again_hovered {
            Color32::from_rgb(80, 245, 148)
        } else {
            EMERALD_BRIGHT
        },
    );
    painter.rect_stroke(
        again_rect,
        CornerRadius::same(8),
        Stroke::new(1.6, if again_hovered { GOLD_BRIGHT } else { Color32::WHITE }),
        StrokeKind::Inside,
    );
    painter.text(
        again_rect.center(),
        Align2::CENTER_CENTER,
        "PLAY AGAIN",
        FontId::monospace(17.5),
        Color32::from_rgb(10, 26, 16),
    );
    if again_resp.clicked() {
        action = Some(SurferBustedAction::PlayAgain);
    }

    let ret_rect = Rect::from_min_size(
        Pos2::new(card_rect.left() + pad, again_rect.bottom() + 10.0),
        Vec2::new(btn_w, 34.0),
    );
    let ret_resp = ui.interact(
        ret_rect,
        ui.scope_id().with("surfer_busted_return_editor"),
        Sense::click(),
    );
    let ret_hovered = ret_resp.hovered();
    painter.rect_filled(
        ret_rect,
        CornerRadius::same(8),
        if ret_hovered {
            Color32::from_rgba_unmultiplied(46, 36, 44, 230)
        } else {
            Color32::from_rgba_unmultiplied(28, 24, 32, 215)
        },
    );
    painter.rect_stroke(
        ret_rect,
        CornerRadius::same(8),
        Stroke::new(
            1.1,
            if ret_hovered {
                CRIMSON_BRIGHT
            } else {
                Color32::from_rgba_unmultiplied(164, 152, 168, 110)
            },
        ),
        StrokeKind::Inside,
    );
    painter.text(
        ret_rect.center(),
        Align2::CENTER_CENTER,
        "Return to Editor",
        FontId::proportional(13.5),
        if ret_hovered {
            Color32::WHITE
        } else {
            Color32::from_rgb(210, 206, 218)
        },
    );
    if ret_resp.clicked() {
        action = Some(SurferBustedAction::ReturnToEditor);
    }

    action
}
