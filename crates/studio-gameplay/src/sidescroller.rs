//! **Emerald Kingdom 2D** — Reusable, authorable 2D Orthographic Mario-style Side-Scroller
//! Platformer Engine over real Horizon Minecraft 26.3 worlds, blocks, and mobs.
//!
//! Designed as a first-class Studio engine subsystem:
//! - Pure deterministic 2D X/Y platformer physics locked to `Z = origin.z + 0.5` colliding
//!   directly against real Minecraft blocks via an `is_solid(IVec3) -> bool` callback, so any
//!   block a creator places in the Build workspace immediately becomes playable geometry.
//! - Variable-height Mario jump, coyote time, jump buffering, optional double-jump, head-bonk
//!   `?` Gold Lucky Blocks, breakable Brick blocks, Slime bounce pads, patrolling real Minecraft
//!   mobs (Zombie "Goombas", Slimes, Creepers) with stomp-bounce defeat, Golden Apple power-up,
//!   and classic ascending staircase + Goal Flagpole + Castle finish!
//! - Full serializable [`SideScrollerConfig`] + [`draw_sidescroller_config_panel`] for live
//!   in-editor authoring, plus retro Mario-inspired pixel-art Menu, HUD & Course Clear overlays.

use egui::{Align2, Color32, CornerRadius, FontId, Pos2, Rect, RichText, Stroke, StrokeKind, Ui, Vec2};
use glam::{IVec3, Vec3};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use studio_ui_kit::{PillTone, collapsible_section, property_row, property_slider};

/// Extension key used when saving [`SideScrollerConfig`] inside `Sequence.extensions`.
pub const SIDESCROLLER_EXTENSION_KEY: &str = "studio_sidescroller";

/// Authorable physics & gameplay tuning parameters for any 2D Side-Scroller experience.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SideScrollerConfig {
    pub level_title: String,
    pub world_code: String,
    pub walk_speed: f32,
    pub sprint_speed: f32,
    pub ground_accel: f32,
    pub ground_friction: f32,
    pub air_accel: f32,
    pub gravity: f32,
    pub max_fall_speed: f32,
    pub jump_velocity: f32,
    pub jump_cut_multiplier: f32,
    pub coyote_time_s: f32,
    pub jump_buffer_s: f32,
    pub stomp_bounce_velocity: f32,
    pub slime_bounce_velocity: f32,
    pub double_jump_enabled: bool,
    pub max_hearts: u8,
    pub time_limit_s: f32,
}

impl Default for SideScrollerConfig {
    fn default() -> Self {
        Self {
            level_title: "EMERALD KINGDOM".to_string(),
            world_code: "1-1".to_string(),
            walk_speed: 6.4,
            sprint_speed: 9.6,
            ground_accel: 38.0,
            ground_friction: 30.0,
            air_accel: 24.0,
            gravity: 34.0,
            max_fall_speed: 24.0,
            jump_velocity: 14.0,
            jump_cut_multiplier: 0.48,
            coyote_time_s: 0.11,
            jump_buffer_s: 0.12,
            stomp_bounce_velocity: 12.2,
            slime_bounce_velocity: 18.2,
            double_jump_enabled: false,
            max_hearts: 3,
            time_limit_s: 300.0,
        }
    }
}

/// Current lifecycle phase of a 2D Side-Scroller play session.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum SideScrollerPhase {
    #[default]
    TitleMenu,
    Playing,
    FlagpoleSlide,
    CourseClear,
    GameOver,
}

/// Real-time keyboard input sampled each frame for the 2D Side-Scroller.
#[derive(Clone, Copy, Debug, Default)]
pub struct SideScrollerInput {
    pub move_left: bool,
    pub move_right: bool,
    pub jump_held: bool,
    pub jump_just_pressed: bool,
    pub jump_just_released: bool,
    pub sprint: bool,
}

/// Kind of real Minecraft 26.3 enemy patrolling on the 2D platformer plane.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SideScrollerEnemyKind {
    ZombieGoomba,
    SlimeHopper,
    CreeperWalker,
}

impl SideScrollerEnemyKind {
    /// Real Horizon Minecraft 26.3 entity registry ID.
    pub fn mc_entity_id(self) -> &'static str {
        match self {
            Self::ZombieGoomba => "minecraft:zombie",
            Self::SlimeHopper => "minecraft:slime",
            Self::CreeperWalker => "minecraft:creeper",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::ZombieGoomba => "Goomba Zombie",
            Self::SlimeHopper => "Slime Hopper",
            Self::CreeperWalker => "Pipe Creeper",
        }
    }

    pub fn base_speed(self) -> f32 {
        match self {
            Self::ZombieGoomba => 2.1,
            Self::SlimeHopper => 2.5,
            Self::CreeperWalker => 1.8,
        }
    }

    pub fn half_width(self) -> f32 {
        match self {
            Self::ZombieGoomba => 0.36,
            Self::SlimeHopper => 0.44,
            Self::CreeperWalker => 0.36,
        }
    }

    pub fn height(self) -> f32 {
        match self {
            Self::ZombieGoomba => 1.75,
            Self::SlimeHopper => 0.95,
            Self::CreeperWalker => 1.65,
        }
    }

    pub fn stomp_score(self) -> u32 {
        match self {
            Self::ZombieGoomba => 200,
            Self::SlimeHopper => 250,
            Self::CreeperWalker => 400,
        }
    }
}

/// Live patrolling enemy bound to a real Horizon Minecraft 26.3 entity.
#[derive(Clone, Debug)]
pub struct SideScrollerEnemy {
    pub id: u32,
    pub kind: SideScrollerEnemyKind,
    pub pos: Vec3,
    pub vel_x: f32,
    pub vel_y: f32,
    pub min_x: f32,
    pub max_x: f32,
    pub facing_right: bool,
    pub alive: bool,
    pub hop_timer: f32,
}

/// Collectible floating emerald coin or popped Golden Apple power-up on the 2D plane.
#[derive(Clone, Debug)]
pub struct SideScrollerPickup {
    pub id: u32,
    pub pos: Vec3,
    pub vel_y: f32,
    pub is_powerup: bool,
    pub collected: bool,
    pub phase: f32,
}

/// Floating arcade score popup (`+100`, `+200`, `SUPER!`, `FLAG BONUS!`).
#[derive(Clone, Debug)]
pub struct ScorePopup {
    pub pos: Vec3,
    pub text: String,
    pub color: [u8; 3],
    pub age: f32,
    pub duration: f32,
}

/// Short-lived 3D block burst particle spawned when breaking bricks or bonking `?` blocks.
#[derive(Clone, Debug)]
pub struct PlatformerParticle {
    pub pos: Vec3,
    pub vel: Vec3,
    pub color_rgb: [u8; 3],
    pub size: f32,
    pub age: f32,
    pub life: f32,
}

/// What reward pops out of an authored `?` Gold Lucky Block when head-bonked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LuckyBlockReward {
    EmeraldCoin,
    GoldenApplePowerup,
    MultiCoin(u8),
}

/// Events emitted by [`SideScrollerEngine::tick`] for the Studio host (audio + live block edits).
#[derive(Clone, Debug, Default)]
pub struct SideScrollerEvents {
    pub jumped: bool,
    pub bounced: bool,
    pub coin_collected: bool,
    pub powerup_collected: bool,
    pub lucky_block_hit: bool,
    pub brick_broken: bool,
    pub enemy_stomped: bool,
    pub player_hurt: bool,
    pub flagpole_grabbed: bool,
    pub course_cleared: bool,
    pub game_over: bool,
    /// Real Minecraft 26.3 block mutations (`(cell, block_state)`) to apply live in Horizon.
    pub block_edits: Vec<(IVec3, String)>,
}

/// Action returned by the 2D Side-Scroller menu / end / HUD overlays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SideScrollerUiAction {
    None,
    StartGame,
    RestartLevel,
    ToggleRetroCrt,
    ToggleOrthoProjection,
    BackToEditor,
}

/// Complete deterministic runtime for a 2D Orthographic Mario-style Minecraft platformer.
#[derive(Clone, Debug)]
pub struct SideScrollerEngine {
    pub origin: IVec3,
    pub config: SideScrollerConfig,
    pub phase: SideScrollerPhase,
    pub player_pos: Vec3,
    pub player_vel: Vec3,
    pub facing_right: bool,
    pub visual_yaw_deg: f32,
    pub grounded: bool,
    pub coyote_timer: f32,
    pub jump_buffer_timer: f32,
    pub air_jumps_used: u8,
    pub super_form: bool,
    pub hearts: u8,
    pub invuln_timer: f32,
    pub score: u32,
    pub emeralds: u32,
    pub stomp_combo: u32,
    pub time_remaining: f32,
    pub elapsed_time: f32,
    pub flagpole_x: f32,
    pub flagpole_base_y: f32,
    pub flagpole_top_y: f32,
    pub flag_banner_y: f32,
    pub flag_bonus_awarded: u32,
    pub cam_x: f32,
    pub cam_y: f32,
    pub screen_shake: f32,
    pub hit_flash: f32,
    pub enemies: Vec<SideScrollerEnemy>,
    pub pickups: Vec<SideScrollerPickup>,
    pub popups: Vec<ScorePopup>,
    pub particles: Vec<PlatformerParticle>,
    pub lucky_blocks: std::collections::BTreeMap<[i32; 3], LuckyBlockReward>,
    pub breakable_bricks: BTreeSet<[i32; 3]>,
    pub slime_pads: BTreeSet<[i32; 3]>,
    pub lava_cells: BTreeSet<[i32; 3]>,
    next_pickup_id: u32,
}

impl SideScrollerEngine {
    /// Creates a new World 1-1 ("Emerald Kingdom") Side-Scroller anchored at `origin`.
    pub fn new(origin: IVec3) -> Self {
        Self::with_config(origin, SideScrollerConfig::default())
    }

    /// Creates a Side-Scroller with custom authorable [`SideScrollerConfig`].
    pub fn with_config(origin: IVec3, config: SideScrollerConfig) -> Self {
        let mut engine = Self {
            origin,
            config,
            phase: SideScrollerPhase::TitleMenu,
            player_pos: Vec3::ZERO,
            player_vel: Vec3::ZERO,
            facing_right: true,
            visual_yaw_deg: -90.0,
            grounded: true,
            coyote_timer: 0.0,
            jump_buffer_timer: 0.0,
            air_jumps_used: 0,
            super_form: false,
            hearts: 3,
            invuln_timer: 0.0,
            score: 0,
            emeralds: 0,
            stomp_combo: 0,
            time_remaining: 300.0,
            elapsed_time: 0.0,
            flagpole_x: (origin.x + 104) as f32 + 0.5,
            flagpole_base_y: origin.y as f32,
            flagpole_top_y: (origin.y + 10) as f32,
            flag_banner_y: (origin.y + 9) as f32,
            flag_bonus_awarded: 0,
            cam_x: origin.x as f32 + 6.0,
            cam_y: origin.y as f32 + 3.2,
            screen_shake: 0.0,
            hit_flash: 0.0,
            enemies: Vec::new(),
            pickups: Vec::new(),
            popups: Vec::new(),
            particles: Vec::new(),
            lucky_blocks: std::collections::BTreeMap::new(),
            breakable_bricks: BTreeSet::new(),
            slime_pads: BTreeSet::new(),
            lava_cells: BTreeSet::new(),
            next_pickup_id: 1,
        };
        engine.reset_level_state(SideScrollerPhase::TitleMenu);
        engine
    }

    /// Starts active gameplay from the Title Menu or restarts immediately.
    pub fn start_run(&mut self) {
        self.reset_level_state(SideScrollerPhase::Playing);
    }

    /// Resets player, enemies, coins, lucky blocks, timer, and camera to the level start.
    pub fn reset_level_state(&mut self, next_phase: SideScrollerPhase) {
        let ox = self.origin.x;
        let oy = self.origin.y;
        let oz = self.origin.z;
        let play_z = oz as f32 + 0.5;

        self.phase = next_phase;
        self.player_pos = Vec3::new(ox as f32 + 2.5, oy as f32, play_z);
        self.player_vel = Vec3::ZERO;
        self.facing_right = true;
        self.visual_yaw_deg = -90.0;
        self.grounded = true;
        self.coyote_timer = 0.0;
        self.jump_buffer_timer = 0.0;
        self.air_jumps_used = 0;
        self.super_form = false;
        self.hearts = self.config.max_hearts.max(1);
        self.invuln_timer = 0.0;
        self.score = 0;
        self.emeralds = 0;
        self.stomp_combo = 0;
        self.time_remaining = self.config.time_limit_s.max(30.0);
        self.elapsed_time = 0.0;
        self.flagpole_x = (ox + 104) as f32 + 0.5;
        self.flagpole_base_y = oy as f32;
        self.flagpole_top_y = (oy + 10) as f32;
        self.flag_banner_y = (oy + 9) as f32;
        self.flag_bonus_awarded = 0;
        self.cam_x = self.player_pos.x + 4.5;
        self.cam_y = oy as f32 + 3.4;
        self.screen_shake = 0.0;
        self.hit_flash = 0.0;
        self.popups.clear();
        self.particles.clear();
        self.next_pickup_id = 1;

        // Populate authored `?` Gold Lucky Blocks, Breakable Bricks, Slime Pads & Lava cells
        // matching `build_sidescroller_world_blocks(origin)` 1:1.
        self.lucky_blocks.clear();
        let lucky_defs: &[(i32, i32, LuckyBlockReward)] = &[
            (10, 3, LuckyBlockReward::EmeraldCoin),
            (14, 3, LuckyBlockReward::GoldenApplePowerup),
            (16, 3, LuckyBlockReward::EmeraldCoin),
            (15, 7, LuckyBlockReward::MultiCoin(3)),
            (31, 8, LuckyBlockReward::GoldenApplePowerup),
            (55, 6, LuckyBlockReward::MultiCoin(3)),
            (74, 3, LuckyBlockReward::EmeraldCoin),
            (78, 7, LuckyBlockReward::GoldenApplePowerup),
            (84, 4, LuckyBlockReward::MultiCoin(3)),
        ];
        for &(dx, dy, reward) in lucky_defs {
            self.lucky_blocks.insert([ox + dx, oy + dy, oz], reward);
        }

        self.breakable_bricks.clear();
        for &(dx, dy) in &[
            (13, 3),
            (15, 3),
            (17, 3),
            (54, 6),
            (56, 6),
            (73, 3),
            (75, 3),
            (77, 7),
            (79, 7),
        ] {
            self.breakable_bricks.insert([ox + dx, oy + dy, oz]);
        }

        self.slime_pads.clear();
        for &(dx, dy) in &[(29, 0), (30, 0), (65, 0), (80, 0)] {
            self.slime_pads.insert([ox + dx, oy + dy, oz]);
        }

        self.lava_cells.clear();
        for dx in 48..=62 {
            self.lava_cells.insert([ox + dx, oy - 3, oz]);
            self.lava_cells.insert([ox + dx, oy - 2, oz]);
        }

        // Patrolling real Minecraft 26.3 enemies along the level
        self.enemies = vec![
            SideScrollerEnemy {
                id: 1,
                kind: SideScrollerEnemyKind::ZombieGoomba,
                pos: Vec3::new(ox as f32 + 15.5, oy as f32, play_z),
                vel_x: -SideScrollerEnemyKind::ZombieGoomba.base_speed(),
                vel_y: 0.0,
                min_x: ox as f32 + 9.0,
                max_x: ox as f32 + 22.5,
                facing_right: false,
                alive: true,
                hop_timer: 0.0,
            },
            SideScrollerEnemy {
                id: 2,
                kind: SideScrollerEnemyKind::SlimeHopper,
                pos: Vec3::new(ox as f32 + 37.0, oy as f32, play_z),
                vel_x: -SideScrollerEnemyKind::SlimeHopper.base_speed(),
                vel_y: 0.0,
                min_x: ox as f32 + 34.5,
                max_x: ox as f32 + 39.8,
                facing_right: false,
                alive: true,
                hop_timer: 0.4,
            },
            SideScrollerEnemy {
                id: 3,
                kind: SideScrollerEnemyKind::ZombieGoomba,
                pos: Vec3::new(ox as f32 + 44.0, oy as f32, play_z),
                vel_x: -SideScrollerEnemyKind::ZombieGoomba.base_speed(),
                vel_y: 0.0,
                min_x: ox as f32 + 42.5,
                max_x: ox as f32 + 47.0,
                facing_right: false,
                alive: true,
                hop_timer: 0.0,
            },
            SideScrollerEnemy {
                id: 4,
                kind: SideScrollerEnemyKind::CreeperWalker,
                pos: Vec3::new(ox as f32 + 55.5, oy as f32 + 2.0, play_z),
                vel_x: SideScrollerEnemyKind::CreeperWalker.base_speed(),
                vel_y: 0.0,
                min_x: ox as f32 + 53.2,
                max_x: ox as f32 + 57.8,
                facing_right: true,
                alive: true,
                hop_timer: 0.0,
            },
            SideScrollerEnemy {
                id: 5,
                kind: SideScrollerEnemyKind::ZombieGoomba,
                pos: Vec3::new(ox as f32 + 74.5, oy as f32, play_z),
                vel_x: -SideScrollerEnemyKind::ZombieGoomba.base_speed(),
                vel_y: 0.0,
                min_x: ox as f32 + 68.5,
                max_x: ox as f32 + 79.0,
                facing_right: false,
                alive: true,
                hop_timer: 0.0,
            },
            SideScrollerEnemy {
                id: 6,
                kind: SideScrollerEnemyKind::SlimeHopper,
                pos: Vec3::new(ox as f32 + 85.0, oy as f32, play_z),
                vel_x: -SideScrollerEnemyKind::SlimeHopper.base_speed(),
                vel_y: 0.0,
                min_x: ox as f32 + 81.5,
                max_x: ox as f32 + 89.5,
                facing_right: false,
                alive: true,
                hop_timer: 0.2,
            },
        ];

        // Gleaming Emerald Coins placed along classic Mario jump arcs & secret sky platforms
        self.pickups.clear();
        let coin_coords: &[(f32, f32)] = &[
            // Meadow intro arc
            (6.5, 1.3),
            (7.5, 2.1),
            (8.5, 1.3),
            // Above first brick row
            (13.5, 5.2),
            (14.5, 5.2),
            (15.5, 5.2),
            (16.5, 5.2),
            // Between pipes
            (28.5, 3.6),
            (36.5, 3.4),
            (37.5, 4.0),
            (38.5, 3.4),
            // Secret Cloud Skyway above Pipe Valley
            (27.5, 8.2),
            (29.0, 8.2),
            (30.5, 8.2),
            (32.5, 8.2),
            (34.0, 8.2),
            (35.5, 8.2),
            // Ravine jump arcs
            (49.5, 3.8),
            (51.0, 4.3),
            (54.5, 4.2),
            (56.5, 4.2),
            (59.5, 4.6),
            (61.0, 4.6),
            // Deepslate Ruins upper bonus path
            (72.5, 5.2),
            (74.5, 5.2),
            (76.5, 9.2),
            (78.5, 9.2),
            (80.5, 9.2),
            // Pre-staircase sprint line
            (87.5, 2.2),
            (88.5, 2.2),
            (89.5, 2.2),
            // Staircase ascent coins
            (93.5, 4.5),
            (95.5, 6.5),
            (97.5, 8.5),
        ];
        for (idx, &(dx, dy)) in coin_coords.iter().enumerate() {
            let id = self.next_pickup_id;
            self.next_pickup_id += 1;
            self.pickups.push(SideScrollerPickup {
                id,
                pos: Vec3::new(ox as f32 + dx, oy as f32 + dy, play_z),
                vel_y: 0.0,
                is_powerup: false,
                collected: false,
                phase: idx as f32 * 0.45,
            });
        }
    }

    /// World-space orthographic camera position `(x, y, z)` looking North (`-Z`, `yaw = 180°`).
    pub fn camera_position(&self, camera_distance: f32) -> Vec3 {
        Vec3::new(
            self.cam_x + self.shake_offset_x(),
            self.cam_y + self.shake_offset_y(),
            self.origin.z as f32 + 0.5 + camera_distance.clamp(8.0, 40.0),
        )
    }

    /// World-space camera look target directly on the gameplay plane (`Z = origin.z + 0.5`).
    pub fn camera_target(&self) -> Vec3 {
        Vec3::new(
            self.cam_x + self.shake_offset_x(),
            self.cam_y + self.shake_offset_y(),
            self.origin.z as f32 + 0.5,
        )
    }

    fn shake_offset_x(&self) -> f32 {
        if self.screen_shake <= 0.001 {
            0.0
        } else {
            (self.elapsed_time * 61.0).sin() * self.screen_shake * 0.35
        }
    }

    fn shake_offset_y(&self) -> f32 {
        if self.screen_shake <= 0.001 {
            0.0
        } else {
            (self.elapsed_time * 47.0).cos() * self.screen_shake * 0.25
        }
    }

    /// Steps the 2D side-scroller physics, enemies, lucky blocks, pickups, and flagpole by `dt`.
    ///
    /// `is_solid` queries the real live Horizon Minecraft world (or a test closure) for any `IVec3`
    /// block cell, enabling creator-built Minecraft geometry to become live platformer terrain.
    pub fn tick(
        &mut self,
        dt: f32,
        input: SideScrollerInput,
        lookahead: f32,
        is_solid: impl Fn(IVec3) -> bool,
    ) -> SideScrollerEvents {
        let mut ev = SideScrollerEvents::default();
        let dt = dt.clamp(0.0, 0.05);
        self.elapsed_time += dt;
        self.screen_shake = (self.screen_shake - dt * 3.8).max(0.0);
        self.hit_flash = (self.hit_flash - dt * 3.2).max(0.0);
        self.invuln_timer = (self.invuln_timer - dt).max(0.0);

        // Animate popups & particles across all phases
        for p in &mut self.popups {
            p.age += dt;
            p.pos.y += dt * 1.45;
        }
        self.popups.retain(|p| p.age < p.duration);

        for pt in &mut self.particles {
            pt.age += dt;
            pt.vel.y -= 26.0 * dt;
            pt.pos += pt.vel * dt;
        }
        self.particles.retain(|pt| pt.age < pt.life);

        let play_z = self.origin.z;

        match self.phase {
            SideScrollerPhase::TitleMenu => {
                // Gentle framing preview of World 1-1 start meadow
                let desired_x = self.player_pos.x + 5.2;
                let desired_y = self.origin.y as f32 + 3.4;
                self.cam_x += (desired_x - self.cam_x) * (dt * 4.0).min(1.0);
                self.cam_y += (desired_y - self.cam_y) * (dt * 4.0).min(1.0);
                return ev;
            }
            SideScrollerPhase::FlagpoleSlide => {
                self.player_pos.x = self.flagpole_x - 0.32;
                self.facing_right = true;
                self.visual_yaw_deg = -90.0;
                let slide_speed = 6.2;
                self.player_pos.y = (self.player_pos.y - slide_speed * dt).max(self.flagpole_base_y);
                self.flag_banner_y =
                    (self.flag_banner_y - slide_speed * 1.15 * dt).max(self.flagpole_base_y + 1.0);
                self.player_vel = Vec3::new(0.0, -slide_speed, 0.0);

                // Smooth camera pan toward Castle & Flagpole
                let desired_x = self.flagpole_x + 3.0;
                let desired_y = self.origin.y as f32 + 4.2;
                self.cam_x += (desired_x - self.cam_x) * (dt * 4.5).min(1.0);
                self.cam_y += (desired_y - self.cam_y) * (dt * 4.5).min(1.0);

                if self.player_pos.y <= self.flagpole_base_y + 0.05 {
                    let time_bonus = (self.time_remaining.max(0.0) as u32) * 10;
                    self.score = self.score.saturating_add(time_bonus);
                    self.phase = SideScrollerPhase::CourseClear;
                    ev.course_cleared = true;
                    self.spawn_burst(
                        Vec3::new(self.flagpole_x, self.flagpole_top_y, play_z as f32 + 0.5),
                        [82, 236, 134],
                        18,
                    );
                }
                return ev;
            }
            SideScrollerPhase::CourseClear | SideScrollerPhase::GameOver => {
                return ev;
            }
            SideScrollerPhase::Playing => {}
        }

        // 1. Countdown level timer
        self.time_remaining = (self.time_remaining - dt).max(0.0);
        if self.time_remaining <= 0.0 {
            self.hearts = 0;
            self.phase = SideScrollerPhase::GameOver;
            ev.game_over = true;
            return ev;
        }

        // 2. Horizontal movement with crisp Mario acceleration, sprint & turnaround inertia
        let move_dir: f32 = (if input.move_right { 1.0 } else { 0.0 })
            - (if input.move_left { 1.0 } else { 0.0 });
        let max_speed = if input.sprint {
            self.config.sprint_speed
        } else {
            self.config.walk_speed
        };
        if move_dir.abs() > 0.01 {
            self.facing_right = move_dir > 0.0;
            let accel = if self.grounded {
                if self.player_vel.x * move_dir < -0.5 {
                    // Snappy skid turnaround boost
                    self.config.ground_accel * 1.65
                } else {
                    self.config.ground_accel
                }
            } else {
                self.config.air_accel
            };
            let target_vx = move_dir * max_speed;
            let diff = target_vx - self.player_vel.x;
            let step = accel * dt;
            if diff.abs() <= step {
                self.player_vel.x = target_vx;
            } else {
                self.player_vel.x += diff.signum() * step;
            }
        } else if self.grounded {
            let decel = self.config.ground_friction * dt;
            if self.player_vel.x.abs() <= decel {
                self.player_vel.x = 0.0;
            } else {
                self.player_vel.x -= self.player_vel.x.signum() * decel;
            }
        } else {
            // Subtle air drag
            self.player_vel.x *= (1.0 - dt * 1.6).max(0.0);
        }

        // Smooth character facing yaw (-90 = East/+X right, +90 = West/-X left)
        let target_yaw = if self.facing_right { -90.0 } else { 90.0 };
        self.visual_yaw_deg += (target_yaw - self.visual_yaw_deg) * (dt * 24.0).min(1.0);

        // 3. Coyote Time + Jump Buffering + Variable Jump Height
        if self.grounded {
            self.coyote_timer = self.config.coyote_time_s;
            self.air_jumps_used = 0;
            self.stomp_combo = 0;
        } else {
            self.coyote_timer = (self.coyote_timer - dt).max(0.0);
        }

        if input.jump_just_pressed {
            self.jump_buffer_timer = self.config.jump_buffer_s;
        } else {
            self.jump_buffer_timer = (self.jump_buffer_timer - dt).max(0.0);
        }

        if self.jump_buffer_timer > 0.0 {
            if self.coyote_timer > 0.0 {
                self.player_vel.y = self.config.jump_velocity;
                self.grounded = false;
                self.coyote_timer = 0.0;
                self.jump_buffer_timer = 0.0;
                ev.jumped = true;
            } else if self.config.double_jump_enabled && self.air_jumps_used == 0 {
                self.player_vel.y = self.config.jump_velocity * 0.90;
                self.air_jumps_used = 1;
                self.jump_buffer_timer = 0.0;
                ev.jumped = true;
                self.spawn_burst(self.player_pos + Vec3::new(0.0, 0.2, 0.0), [235, 245, 255], 6);
            }
        }

        if input.jump_just_released && self.player_vel.y > 0.0 {
            self.player_vel.y *= self.config.jump_cut_multiplier.clamp(0.2, 1.0);
        }

        // Gravity (slightly snappier descent like Mario Bros!)
        let grav = if self.player_vel.y < 0.0 {
            self.config.gravity * 1.18
        } else {
            self.config.gravity
        };
        self.player_vel.y = (self.player_vel.y - grav * dt).max(-self.config.max_fall_speed);

        // 4. Swept 2D AABB Collision against REAL Minecraft blocks along Z = play_z
        let half_w = 0.30_f32;
        let player_h = if self.super_form { 1.82_f32 } else { 1.65_f32 };
        let min_world_x = (self.origin.x - 1) as f32 + 0.5;
        let max_world_x = (self.origin.x + 114) as f32;

        // Horizontal step
        let next_x = (self.player_pos.x + self.player_vel.x * dt).clamp(min_world_x, max_world_x);
        if self.player_vel.x > 0.0 {
            let check_ix = (next_x + half_w).floor() as i32;
            let min_iy = (self.player_pos.y + 0.06).floor() as i32;
            let max_iy = (self.player_pos.y + player_h - 0.06).floor() as i32;
            let mut blocked = false;
            for iy in min_iy..=max_iy {
                if is_solid(IVec3::new(check_ix, iy, play_z)) {
                    blocked = true;
                    break;
                }
            }
            if blocked {
                self.player_pos.x = check_ix as f32 - half_w - 0.002;
                self.player_vel.x = 0.0;
            } else {
                self.player_pos.x = next_x;
            }
        } else if self.player_vel.x < 0.0 {
            let check_ix = (next_x - half_w).floor() as i32;
            let min_iy = (self.player_pos.y + 0.06).floor() as i32;
            let max_iy = (self.player_pos.y + player_h - 0.06).floor() as i32;
            let mut blocked = false;
            for iy in min_iy..=max_iy {
                if is_solid(IVec3::new(check_ix, iy, play_z)) {
                    blocked = true;
                    break;
                }
            }
            if blocked {
                self.player_pos.x = (check_ix + 1) as f32 + half_w + 0.002;
                self.player_vel.x = 0.0;
            } else {
                self.player_pos.x = next_x;
            }
        }

        // Vertical step
        let next_y = self.player_pos.y + self.player_vel.y * dt;
        let left_ix = (self.player_pos.x - half_w + 0.04).floor() as i32;
        let right_ix = (self.player_pos.x + half_w - 0.04).floor() as i32;
        if self.player_vel.y <= 0.0 {
            let foot_iy = next_y.floor() as i32;
            let mut landed_cell: Option<IVec3> = None;
            for ix in left_ix..=right_ix {
                let c = IVec3::new(ix, foot_iy, play_z);
                if is_solid(c) {
                    landed_cell = Some(c);
                    break;
                }
            }
            if let Some(cell) = landed_cell {
                self.player_pos.y = (cell.y + 1) as f32;
                // Check Slime Bounce Pad!
                let mut hit_slime = false;
                for ix in left_ix..=right_ix {
                    if self.slime_pads.contains(&[ix, foot_iy, play_z]) {
                        hit_slime = true;
                        break;
                    }
                }
                if hit_slime {
                    self.player_vel.y = self.config.slime_bounce_velocity;
                    self.grounded = false;
                    ev.bounced = true;
                    self.spawn_burst(
                        Vec3::new(self.player_pos.x, self.player_pos.y, play_z as f32 + 0.5),
                        [114, 226, 98],
                        10,
                    );
                    self.push_popup(
                        self.player_pos + Vec3::new(0.0, 1.4, 0.0),
                        "BOING!",
                        [122, 245, 118],
                    );
                } else {
                    self.player_vel.y = 0.0;
                    self.grounded = true;
                }
            } else {
                self.player_pos.y = next_y;
                self.grounded = false;
            }
        } else {
            // Rising — check ceiling & head-bonk `?` Gold Lucky Blocks / Bricks!
            let head_iy = (next_y + player_h).floor() as i32;
            let center_ix = self.player_pos.x.floor() as i32;
            let mut ceiling_hit: Option<IVec3> = None;
            // Prefer the block directly above the player's center for fair Mario bonks
            if is_solid(IVec3::new(center_ix, head_iy, play_z)) {
                ceiling_hit = Some(IVec3::new(center_ix, head_iy, play_z));
            } else {
                for ix in left_ix..=right_ix {
                    let c = IVec3::new(ix, head_iy, play_z);
                    if is_solid(c) {
                        ceiling_hit = Some(c);
                        break;
                    }
                }
            }
            if let Some(hit_cell) = ceiling_hit {
                self.player_pos.y = hit_cell.y as f32 - player_h - 0.002;
                self.player_vel.y = -1.2;
                self.handle_head_bonk(hit_cell, &mut ev);
            } else {
                self.player_pos.y = next_y;
                self.grounded = false;
            }
        }

        // Lock strictly onto gameplay plane Z
        self.player_pos.z = play_z as f32 + 0.5;

        // 5. Lava & Pit fall check
        let foot_cell = [
            self.player_pos.x.floor() as i32,
            (self.player_pos.y + 0.2).floor() as i32,
            play_z,
        ];
        if self.lava_cells.contains(&foot_cell) || self.player_pos.y < (self.origin.y - 4) as f32 {
            self.apply_pit_or_hazard_respawn(&mut ev);
            return ev;
        }

        // 6. Pickups (floating Emeralds & popped Golden Apple power-ups)
        let player_center = self.player_pos + Vec3::new(0.0, player_h * 0.5, 0.0);
        for pk in &mut self.pickups {
            if pk.collected {
                continue;
            }
            pk.phase += dt * 4.0;
            if pk.is_powerup && pk.vel_y.abs() > 0.01 {
                pk.vel_y -= 24.0 * dt;
                pk.pos.y += pk.vel_y * dt;
                let base_iy = (pk.pos.y - 0.25).floor() as i32;
                if pk.vel_y < 0.0 && is_solid(IVec3::new(pk.pos.x.floor() as i32, base_iy, play_z))
                {
                    pk.pos.y = (base_iy + 1) as f32 + 0.35;
                    pk.vel_y = 0.0;
                }
            }
            let d = pk.pos - player_center;
            if d.x * d.x + d.y * d.y <= 0.92 * 0.92 {
                pk.collected = true;
                if pk.is_powerup {
                    self.super_form = true;
                    self.hearts = self.hearts.max(self.config.max_hearts);
                    self.score = self.score.saturating_add(1000);
                    ev.powerup_collected = true;
                    self.popups.push(ScorePopup {
                        pos: pk.pos + Vec3::new(0.0, 0.5, 0.0),
                        text: "SUPER APPLE! +1000".to_string(),
                        color: [255, 218, 68],
                        age: 0.0,
                        duration: 1.35,
                    });
                    self.particles.push(PlatformerParticle {
                        pos: pk.pos,
                        vel: Vec3::new(0.0, 5.0, 0.0),
                        color_rgb: [255, 224, 72],
                        size: 0.22,
                        age: 0.0,
                        life: 0.5,
                    });
                } else {
                    self.emeralds += 1;
                    self.score = self.score.saturating_add(100);
                    ev.coin_collected = true;
                    self.popups.push(ScorePopup {
                        pos: pk.pos + Vec3::new(0.0, 0.35, 0.0),
                        text: "+100".to_string(),
                        color: [94, 242, 138],
                        age: 0.0,
                        duration: 0.75,
                    });
                }
            }
        }

        // 7. Patrolling Real Minecraft Enemies + Jump-Stomp Mechanic
        let mut hurt_triggered = false;
        let mut stomp_popups: Vec<(Vec3, String, [u8; 3])> = Vec::new();
        let mut stomp_bursts: Vec<(Vec3, [u8; 3])> = Vec::new();
        for enemy in &mut self.enemies {
            if !enemy.alive {
                continue;
            }
            let spd = enemy.kind.base_speed();
            enemy.vel_x = if enemy.facing_right { spd } else { -spd };
            let next_ex = enemy.pos.x + enemy.vel_x * dt;
            let wall_ix = if enemy.facing_right {
                (next_ex + enemy.kind.half_width()).floor() as i32
            } else {
                (next_ex - enemy.kind.half_width()).floor() as i32
            };
            let foot_iy = (enemy.pos.y + 0.2).floor() as i32;
            let floor_ahead = is_solid(IVec3::new(wall_ix, foot_iy - 1, play_z));
            let wall_ahead = is_solid(IVec3::new(wall_ix, foot_iy, play_z));
            if next_ex <= enemy.min_x || next_ex >= enemy.max_x || wall_ahead || !floor_ahead {
                enemy.facing_right = !enemy.facing_right;
            } else {
                enemy.pos.x = next_ex;
            }

            // Cute rhythmic hop for Slimes
            if enemy.kind == SideScrollerEnemyKind::SlimeHopper {
                enemy.hop_timer -= dt;
                if enemy.hop_timer <= 0.0 && enemy.vel_y.abs() < 0.05 {
                    enemy.vel_y = 6.2;
                    enemy.hop_timer = 1.15;
                }
                enemy.vel_y -= 26.0 * dt;
                enemy.pos.y += enemy.vel_y * dt;
                let base_iy = enemy.pos.y.floor() as i32;
                if enemy.vel_y < 0.0
                    && is_solid(IVec3::new(enemy.pos.x.floor() as i32, base_iy, play_z))
                {
                    enemy.pos.y = (base_iy + 1) as f32;
                    enemy.vel_y = 0.0;
                }
            }
            enemy.pos.z = play_z as f32 + 0.5;

            // Player vs Enemy AABB overlap check
            let dx = (self.player_pos.x - enemy.pos.x).abs();
            let overlap_x = dx < (half_w + enemy.kind.half_width() + 0.08);
            let p_bottom = self.player_pos.y;
            let p_top = self.player_pos.y + player_h;
            let e_bottom = enemy.pos.y;
            let e_top = enemy.pos.y + enemy.kind.height();
            let overlap_y = p_bottom < e_top && p_top > e_bottom;
            if overlap_x && overlap_y {
                let stomping = self.player_vel.y < -0.4 && p_bottom >= e_bottom + enemy.kind.height() * 0.38;
                if stomping {
                    enemy.alive = false;
                    self.stomp_combo = self.stomp_combo.saturating_add(1);
                    let pts = enemy.kind.stomp_score() * self.stomp_combo.min(4);
                    self.score = self.score.saturating_add(pts);
                    self.player_vel.y = if input.jump_held {
                        self.config.stomp_bounce_velocity * 1.24
                    } else {
                        self.config.stomp_bounce_velocity
                    };
                    self.grounded = false;
                    self.screen_shake = 0.25;
                    ev.enemy_stomped = true;
                    stomp_popups.push((
                        enemy.pos + Vec3::new(0.0, 1.3, 0.0),
                        format!("+{pts}"),
                        [255, 224, 92],
                    ));
                    stomp_bursts.push((enemy.pos + Vec3::new(0.0, 0.7, 0.0), [118, 226, 128]));
                } else if self.invuln_timer <= 0.0 {
                    hurt_triggered = true;
                }
            }
        }
        for (pos, text, color) in stomp_popups {
            self.push_popup(pos, text, color);
        }
        for (pos, color) in stomp_bursts {
            self.spawn_burst(pos, color, 10);
        }
        if hurt_triggered {
            self.apply_enemy_damage(&mut ev);
            if self.phase == SideScrollerPhase::GameOver {
                return ev;
            }
        }

        // 8. Goal Flagpole Grab!
        if self.player_pos.x >= self.flagpole_x - 0.55
            && self.player_pos.x <= self.flagpole_x + 0.75
            && self.player_pos.y <= self.flagpole_top_y + 1.0
        {
            let height_frac = ((self.player_pos.y - self.flagpole_base_y)
                / (self.flagpole_top_y - self.flagpole_base_y).max(1.0))
            .clamp(0.0, 1.0);
            let flag_pts = ((1000.0 + height_frac * 4000.0) / 100.0).round() as u32 * 100;
            self.flag_bonus_awarded = flag_pts;
            self.score = self.score.saturating_add(flag_pts);
            self.phase = SideScrollerPhase::FlagpoleSlide;
            ev.flagpole_grabbed = true;
            self.push_popup(
                self.player_pos + Vec3::new(0.0, 1.8, 0.0),
                format!("FLAG BONUS +{flag_pts}!"),
                [255, 232, 88],
            );
            self.spawn_burst(self.player_pos + Vec3::new(0.0, 1.2, 0.0), [255, 224, 68], 16);
        }

        // 9. Smooth Mario-style horizontal lookahead & vertical deadzone camera follow
        let look_off = if self.facing_right {
            lookahead
        } else {
            -lookahead * 0.55
        };
        let target_cam_x = (self.player_pos.x + look_off)
            .clamp(self.origin.x as f32 + 6.0, self.origin.x as f32 + 106.0);
        let target_cam_y = (self.player_pos.y + 2.6)
            .clamp(self.origin.y as f32 + 3.2, self.origin.y as f32 + 9.5);
        self.cam_x += (target_cam_x - self.cam_x) * (dt * 6.5).min(1.0);
        self.cam_y += (target_cam_y - self.cam_y) * (dt * 4.5).min(1.0);

        ev
    }

    fn handle_head_bonk(&mut self, cell: IVec3, ev: &mut SideScrollerEvents) {
        let key = cell.to_array();
        let spawn_pos = Vec3::new(cell.x as f32 + 0.5, cell.y as f32 + 1.35, cell.z as f32 + 0.5);
        if let Some(reward) = self.lucky_blocks.get(&key).copied() {
            ev.lucky_block_hit = true;
            self.screen_shake = 0.18;
            match reward {
                LuckyBlockReward::EmeraldCoin => {
                    self.lucky_blocks.remove(&key);
                    ev.block_edits
                        .push((cell, "minecraft:polished_andesite".to_string()));
                    self.emeralds += 1;
                    self.score = self.score.saturating_add(100);
                    ev.coin_collected = true;
                    self.push_popup(spawn_pos, "+100", [94, 242, 138]);
                    self.spawn_burst(spawn_pos, [255, 214, 66], 8);
                }
                LuckyBlockReward::MultiCoin(remaining) => {
                    self.emeralds += 1;
                    self.score = self.score.saturating_add(100);
                    ev.coin_collected = true;
                    self.push_popup(spawn_pos, "+100", [94, 242, 138]);
                    self.spawn_burst(spawn_pos, [86, 238, 136], 6);
                    if remaining <= 1 {
                        self.lucky_blocks.remove(&key);
                        ev.block_edits
                            .push((cell, "minecraft:polished_andesite".to_string()));
                    } else {
                        self.lucky_blocks
                            .insert(key, LuckyBlockReward::MultiCoin(remaining - 1));
                    }
                }
                LuckyBlockReward::GoldenApplePowerup => {
                    self.lucky_blocks.remove(&key);
                    ev.block_edits
                        .push((cell, "minecraft:polished_andesite".to_string()));
                    let id = self.next_pickup_id;
                    self.next_pickup_id += 1;
                    self.pickups.push(SideScrollerPickup {
                        id,
                        pos: spawn_pos,
                        vel_y: 6.0,
                        is_powerup: true,
                        collected: false,
                        phase: 0.0,
                    });
                    self.push_popup(spawn_pos, "POWER UP!", [255, 214, 68]);
                    self.spawn_burst(spawn_pos, [255, 214, 68], 12);
                }
            }
        } else if self.breakable_bricks.remove(&key) {
            ev.brick_broken = true;
            ev.block_edits.push((cell, "minecraft:air".to_string()));
            self.score = self.score.saturating_add(50);
            self.screen_shake = 0.22;
            self.push_popup(spawn_pos, "+50", [235, 132, 92]);
            self.spawn_burst(
                Vec3::new(cell.x as f32 + 0.5, cell.y as f32 + 0.5, cell.z as f32 + 0.5),
                [178, 92, 68],
                12,
            );
        }
    }

    fn apply_enemy_damage(&mut self, ev: &mut SideScrollerEvents) {
        ev.player_hurt = true;
        self.hit_flash = 0.85;
        self.screen_shake = 0.45;
        self.invuln_timer = 1.6;
        if self.super_form {
            self.super_form = false;
            self.player_vel.y = 8.0;
            self.push_popup(
                self.player_pos + Vec3::new(0.0, 1.5, 0.0),
                "SHIELD LOST!",
                [255, 168, 72],
            );
            return;
        }
        self.hearts = self.hearts.saturating_sub(1);
        self.player_vel.y = 8.5;
        self.player_vel.x = if self.facing_right { -5.0 } else { 5.0 };
        if self.hearts == 0 {
            self.phase = SideScrollerPhase::GameOver;
            ev.game_over = true;
        }
    }

    fn apply_pit_or_hazard_respawn(&mut self, ev: &mut SideScrollerEvents) {
        ev.player_hurt = true;
        self.hit_flash = 0.9;
        self.screen_shake = 0.5;
        self.super_form = false;
        self.hearts = self.hearts.saturating_sub(1);
        if self.hearts == 0 {
            self.phase = SideScrollerPhase::GameOver;
            ev.game_over = true;
        } else {
            // Checkpoint respawn: halfway checkpoint after the Ravine (X >= 64) or Start Meadow
            let safe_dx = if self.player_pos.x >= self.origin.x as f32 + 64.0 {
                66.5
            } else if self.player_pos.x >= self.origin.x as f32 + 24.0 {
                23.5
            } else {
                2.5
            };
            self.player_pos = Vec3::new(
                self.origin.x as f32 + safe_dx,
                self.origin.y as f32 + 0.5,
                self.origin.z as f32 + 0.5,
            );
            self.player_vel = Vec3::ZERO;
            self.invuln_timer = 2.0;
            self.push_popup(
                self.player_pos + Vec3::new(0.0, 1.6, 0.0),
                "RESPAWN!",
                [255, 146, 98],
            );
        }
    }

    fn push_popup(&mut self, pos: Vec3, text: impl Into<String>, color: [u8; 3]) {
        self.popups.push(ScorePopup {
            pos,
            text: text.into(),
            color,
            age: 0.0,
            duration: 0.95,
        });
    }

    fn spawn_burst(&mut self, center: Vec3, color_rgb: [u8; 3], count: usize) {
        for i in 0..count {
            let a = (i as f32 / count.max(1) as f32) * std::f32::consts::TAU;
            let spd = 2.5 + (i % 3) as f32 * 1.6;
            self.particles.push(PlatformerParticle {
                pos: center,
                vel: Vec3::new(a.cos() * spd, a.sin().abs() * 4.5 + 3.2, 0.0),
                color_rgb,
                size: 0.14 + (i % 2) as f32 * 0.05,
                age: 0.0,
                life: 0.55 + (i % 3) as f32 * 0.12,
            });
        }
    }
}

/// Builds the complete **"WORLD 1-1: EMERALD KINGDOM"** real Minecraft 26.3 level along `Z = origin.z`,
/// with layered 3D Minecraft diorama background hills, clouds, oak/birch trees, waterfall, green
/// terracotta Mario warp pipes, `?` gold lucky blocks, breakable bricks, slime bounce pads,
/// lava ravine, stone staircase, tall goal flagpole, and brick castle!
pub fn build_sidescroller_world_blocks(origin: IVec3) -> Vec<(IVec3, String)> {
    let mut blocks: Vec<(IVec3, String)> = Vec::with_capacity(6500);
    let ox = origin.x;
    let oy = origin.y;
    let oz = origin.z;

    let mut set = |dx: i32, dy: i32, dz: i32, id: &str| {
        blocks.push((IVec3::new(ox + dx, oy + dy, oz + dz), id.to_string()));
    };

    // 1. Clear foreground viewing corridor (Z = +1..+4) & play slice sky (Z = 0) so ortho camera is 100% unobstructed
    for dx in -6..=120 {
        for dy in 0..=16 {
            set(dx, dy, 0, "minecraft:air");
            set(dx, dy, 1, "minecraft:air");
        }
    }

    // 2. Main Ground Slice (Z = 0 & Z = -1 for clean crisp side thickness) with Lava Ravine at X = 48..=62
    for dx in -6..=120 {
        let in_ravine = (48..=62).contains(&dx);
        let in_flag_gap = (98..=101).contains(&dx);
        for dz in -1..=0 {
            if in_ravine {
                // Deep volcanic ravine with glowing lava pool at bottom
                set(dx, -6, dz, "minecraft:deepslate_bricks");
                set(dx, -5, dz, "minecraft:deepslate_bricks");
                set(dx, -4, dz, "minecraft:deepslate_bricks");
                set(dx, -3, dz, "minecraft:lava");
                set(dx, -2, dz, "minecraft:lava");
                set(dx, -1, dz, "minecraft:air");
            } else if in_flag_gap {
                // Classic post-staircase shallow emerald water moat
                set(dx, -6, dz, "minecraft:stone_bricks");
                set(dx, -5, dz, "minecraft:stone_bricks");
                set(dx, -4, dz, "minecraft:stone_bricks");
                set(dx, -3, dz, "minecraft:stone_bricks");
                set(dx, -2, dz, "minecraft:water");
                set(dx, -1, dz, "minecraft:water");
            } else {
                set(dx, -6, dz, "minecraft:deepslate_bricks");
                set(dx, -5, dz, "minecraft:cobblestone");
                set(dx, -4, dz, "minecraft:cobblestone");
                set(dx, -3, dz, "minecraft:dirt");
                set(dx, -2, dz, "minecraft:dirt");
                set(dx, -1, dz, "minecraft:grass_block");
            }
        }
    }

    // 3. Starting Meadow Wooden Signpost & Welcome Arch (X = 0..4)
    set(0, 0, -1, "minecraft:oak_fence");
    set(0, 1, -1, "minecraft:oak_fence");
    set(0, 2, -1, "minecraft:lantern");

    // 4. Zone 1: Classic Mario `?` Gold Lucky Blocks & Brick Row (X = 10..17)
    set(10, 3, 0, "minecraft:gold_block");
    set(13, 3, 0, "minecraft:bricks");
    set(14, 3, 0, "minecraft:gold_block");
    set(15, 3, 0, "minecraft:bricks");
    set(16, 3, 0, "minecraft:gold_block");
    set(17, 3, 0, "minecraft:bricks");
    // Upper secret `?` Multi-Coin block
    set(15, 7, 0, "minecraft:gold_block");

    // 5. Zone 2: Iconic Green Terracotta Mario Warp Pipes (X = 25..42)
    let pipes: &[(i32, i32)] = &[(25, 2), (32, 3), (40, 4)];
    for &(px, height) in pipes {
        for dy in 0..height {
            let mat = if dy == height - 1 {
                "minecraft:lime_terracotta"
            } else {
                "minecraft:green_terracotta"
            };
            set(px, dy, 0, mat);
            set(px + 1, dy, 0, mat);
            set(px, dy, -1, mat);
            set(px + 1, dy, -1, mat);
        }
    }

    // Slime Bounce Pad before Pipe 2 -> launches to Secret Cloud Skyway!
    set(29, 0, 0, "minecraft:slime_block");
    set(30, 0, 0, "minecraft:slime_block");
    for dx in 27..=36 {
        set(dx, 7, 0, if dx % 2 == 0 { "minecraft:white_wool" } else { "minecraft:quartz_block" });
    }
    set(31, 8, 0, "minecraft:gold_block"); // Power-Up `?` on Cloud Skyway!

    // 6. Zone 3: Lava Ravine Floating Stepping Platforms (X = 48..62)
    for dx in 49..=51 {
        set(dx, 1, 0, "minecraft:stone_bricks");
    }
    for dx in 53..=57 {
        set(dx, 1, 0, "minecraft:oak_planks");
    }
    // Suspended brick + `?` bridge above center platform
    set(54, 6, 0, "minecraft:bricks");
    set(55, 6, 0, "minecraft:gold_block");
    set(56, 6, 0, "minecraft:bricks");
    for dx in 59..=61 {
        set(dx, 2, 0, "minecraft:stone_bricks");
    }
    // Warm lanterns framing the Ravine
    set(47, 0, -1, "minecraft:cobblestone_wall");
    set(47, 1, -1, "minecraft:cobblestone_wall");
    set(47, 2, -1, "minecraft:lantern");
    set(63, 0, -1, "minecraft:cobblestone_wall");
    set(63, 1, -1, "minecraft:cobblestone_wall");
    set(63, 2, -1, "minecraft:lantern");

    // 7. Zone 4: Deepslate Ruins, Split Sky Route & Slime Springs (X = 65..89)
    set(65, 0, 0, "minecraft:slime_block");
    // Decorative Ruin Arch behind play plane (Z = -1)
    for dy in 0..=5 {
        set(69, dy, -1, "minecraft:deepslate_bricks");
        set(76, dy, -1, "minecraft:deepslate_bricks");
    }
    for dx in 69..=76 {
        set(dx, 5, -1, "minecraft:deepslate_bricks");
    }
    set(72, 4, -1, "minecraft:lantern");
    set(73, 4, -1, "minecraft:lantern");

    // Mid tier brick + `?` row
    set(73, 3, 0, "minecraft:bricks");
    set(74, 3, 0, "minecraft:gold_block");
    set(75, 3, 0, "minecraft:bricks");

    // Upper Sky Terrace
    set(77, 7, 0, "minecraft:bricks");
    set(78, 7, 0, "minecraft:gold_block");
    set(79, 7, 0, "minecraft:bricks");
    for dx in 76..=81 {
        set(dx, 6, -1, "minecraft:mossy_stone_bricks");
    }

    // Second Slime Pad + Elevated Gold Block
    set(80, 0, 0, "minecraft:slime_block");
    set(84, 4, 0, "minecraft:gold_block");

    // 8. Zone 5: Classic Ascending Mario Staircase (X = 91..97, height 1..7)
    for step in 0..7 {
        let sx = 91 + step;
        for dy in 0..=step {
            set(sx, dy, 0, "minecraft:stone_bricks");
            set(sx, dy, -1, "minecraft:stone_bricks");
        }
    }

    // 9. Tall Goal Flagpole (X = 104, Y = 0..10)
    set(104, 0, 0, "minecraft:chiseled_stone_bricks");
    for dy in 1..=9 {
        set(104, dy, 0, "minecraft:iron_bars");
    }
    set(104, 10, 0, "minecraft:gold_block");
    // Emerald Victory Pennant (behind flagpole at Z = -1 so player never clips it)
    set(103, 9, -1, "minecraft:emerald_block");
    set(102, 9, -1, "minecraft:emerald_block");
    set(103, 8, -1, "minecraft:lime_wool");

    // 10. Emerald Kingdom Stone Brick Castle (X = 108..116, Z = -2..0, doorway open at Z = 0)
    for dx in 108..=115 {
        for dy in 0..=5 {
            let is_door = (111..=112).contains(&dx) && dy <= 2;
            let mat = if is_door {
                "minecraft:black_concrete"
            } else if (dx + dy) % 5 == 0 {
                "minecraft:mossy_stone_bricks"
            } else {
                "minecraft:stone_bricks"
            };
            set(dx, dy, -1, mat);
            if dy == 5 && dx % 2 == 0 {
                set(dx, 6, -1, "minecraft:stone_bricks");
            }
        }
    }
    // Castle central tower + gold crown + warm torches
    for dx in 110..=113 {
        for dy in 6..=9 {
            set(dx, dy, -2, "minecraft:stone_bricks");
        }
    }
    set(110, 10, -2, "minecraft:gold_block");
    set(113, 10, -2, "minecraft:gold_block");
    set(111, 7, -1, "minecraft:glowstone");
    set(112, 7, -1, "minecraft:glowstone");
    set(109, 3, 0, "minecraft:lantern");
    set(114, 3, 0, "minecraft:lantern");

    // 11. Layered 3D Minecraft Diorama Background Scenery (Z = -3 .. -9)
    //     Creates rich Paper-Mario / 2.5D depth behind the orthographic play plane!
    // Background grass hills (Z = -4..-5)
    let hill_centers: &[(i32, i32, i32)] = &[
        (4, 4, -5),
        (19, 6, -6),
        (36, 5, -5),
        (67, 7, -6),
        (86, 5, -5),
        (103, 6, -7),
    ];
    for &(cx, peak_h, bz) in hill_centers {
        for dy in 0..peak_h {
            let half_span = (peak_h - dy) + 1;
            for dx in (cx - half_span)..=(cx + half_span) {
                let mat = if dy == peak_h - 1 || dx == cx - half_span || dx == cx + half_span {
                    "minecraft:grass_block"
                } else {
                    "minecraft:dirt"
                };
                set(dx, dy, bz, mat);
            }
        }
    }

    // Background Oak & Birch trees (Z = -3..-4)
    let trees: &[(i32, i32, bool)] = &[
        (7, -3, false),
        (22, -4, true),
        (44, -3, false),
        (65, -4, true),
        (82, -3, false),
        (90, -4, true),
        (106, -4, false),
    ];
    for &(tx, tz, is_birch) in trees {
        let log = if is_birch {
            "minecraft:birch_log"
        } else {
            "minecraft:oak_log"
        };
        let leaves = if is_birch {
            "minecraft:birch_leaves"
        } else {
            "minecraft:oak_leaves"
        };
        for dy in 0..=3 {
            set(tx, dy, tz, log);
        }
        for lx in (tx - 1)..=(tx + 1) {
            for ly in 3..=5 {
                set(lx, ly, tz, leaves);
            }
        }
        set(tx, 6, tz, leaves);
    }

    // Fluffy pixel-art White Wool Clouds floating high in the sky (Z = -6..-8)
    let clouds: &[(i32, i32, i32)] = &[
        (6, 10, -7),
        (18, 12, -8),
        (33, 11, -7),
        (50, 12, -8),
        (66, 10, -7),
        (82, 12, -8),
        (98, 11, -7),
        (112, 12, -8),
    ];
    for &(cx, cy, cz) in clouds {
        for dx in (cx - 2)..=(cx + 2) {
            set(dx, cy, cz, "minecraft:white_wool");
        }
        for dx in (cx - 1)..=(cx + 1) {
            set(dx, cy + 1, cz, "minecraft:white_wool");
        }
    }

    // Scenic Waterfall behind the Ravine (X = 55..56, Z = -6)
    for dy in -2..=9 {
        set(54, dy, -6, "minecraft:stone_bricks");
        set(55, dy, -6, "minecraft:water");
        set(56, dy, -6, "minecraft:water");
        set(57, dy, -6, "minecraft:stone_bricks");
    }

    // Wildflower accents along Z = -2 behind the meadow floor
    for dx in (1..=45).step_by(5) {
        set(
            dx,
            0,
            -2,
            if dx % 2 == 0 {
                "minecraft:poppy"
            } else {
                "minecraft:dandelion"
            },
        );
    }

    blocks
}

// ---------------------------------------------------------------------------
// Retro Pixel-Art Overlays (Title Menu, Mario-Style HUD & Course Clear / Game Over)
// ---------------------------------------------------------------------------

const PIXEL_BG: Color32 = Color32::from_rgba_unmultiplied_const(16, 18, 28, 226);
const PIXEL_BORDER: Color32 = Color32::from_rgb(76, 86, 112);
const GOLD_ACCENT: Color32 = Color32::from_rgb(252, 212, 68);
const EMERALD_ACCENT: Color32 = Color32::from_rgb(86, 232, 128);
const HEART_RED: Color32 = Color32::from_rgb(236, 68, 76);

/// Draws the Mario-style 2D Orthographic Side-Scroller Title Screen over the live world.
pub fn draw_sidescroller_menu_overlay(
    ui: &mut Ui,
    viewport_rect: Rect,
    engine: &SideScrollerEngine,
    retro_crt_on: bool,
    ortho_on: bool,
) -> SideScrollerUiAction {
    let mut action = SideScrollerUiAction::None;
    let painter = ui.painter_at(viewport_rect);
    painter.rect_filled(
        viewport_rect,
        CornerRadius::ZERO,
        Color32::from_rgba_unmultiplied(8, 12, 22, 115),
    );

    let card_w = (viewport_rect.width() * 0.56).clamp(360.0, 520.0);
    let card_h = 318.0;
    let card_rect = Rect::from_center_size(viewport_rect.center(), Vec2::new(card_w, card_h));

    let area_id = ui.scope_id().with("sidescroller_menu_area");
    egui::Area::new(area_id)
        .order(egui::Order::Foreground)
        .fixed_pos(card_rect.min)
        .show(ui.ctx(), |ui| {
            egui::Frame::NONE
                .fill(PIXEL_BG)
                .stroke(Stroke::new(2.0, GOLD_ACCENT))
                .corner_radius(CornerRadius::same(4))
                .inner_margin(egui::Margin::same(18))
                .show(ui, |ui| {
                    ui.set_min_size(Vec2::new(card_w - 36.0, card_h - 36.0));
                    ui.vertical_centered(|ui| {
                        ui.label(
                            RichText::new("MC RUST STUDIO  •  2D ORTHOGRAPHIC PLATFORMER")
                                .size(10.5)
                                .strong()
                                .color(EMERALD_ACCENT),
                        );
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(format!(
                                "{}  —  WORLD {}",
                                engine.config.level_title, engine.config.world_code
                            ))
                            .size(23.0)
                            .strong()
                            .color(GOLD_ACCENT),
                        );
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(
                                "True Orthographic 2D Minecraft World • ? Lucky Blocks • Real Mob Stomps • Goal Flagpole",
                            )
                            .size(11.5)
                            .color(Color32::from_rgb(206, 214, 232)),
                        );
                        ui.add_space(16.0);

                        if ui
                            .add_sized(
                                Vec2::new(240.0, 38.0),
                                egui::Button::new(
                                    RichText::new("▶  PLAY WORLD 1-1")
                                        .size(15.0)
                                        .strong()
                                        .color(Color32::from_rgb(16, 24, 16)),
                                )
                                .fill(EMERALD_ACCENT)
                                .corner_radius(CornerRadius::same(4)),
                            )
                            .clicked()
                        {
                            action = SideScrollerUiAction::StartGame;
                        }

                        ui.add_space(10.0);
                        ui.horizontal(|ui| {
                            let avail = ui.available_width();
                            let pad = ((avail - 320.0) * 0.5).max(0.0);
                            ui.add_space(pad);
                            let crt_label = if retro_crt_on {
                                "Retro CRT Fisheye: ON"
                            } else {
                                "Retro CRT Fisheye: OFF"
                            };
                            let crt_fill = if retro_crt_on {
                                Color32::from_rgb(186, 118, 42)
                            } else {
                                Color32::from_rgb(44, 50, 68)
                            };
                            if ui
                                .add_sized(
                                    Vec2::new(164.0, 28.0),
                                    egui::Button::new(
                                        RichText::new(crt_label).size(11.5).strong().color(Color32::WHITE),
                                    )
                                    .fill(crt_fill)
                                    .corner_radius(CornerRadius::same(4)),
                                )
                                .clicked()
                            {
                                action = SideScrollerUiAction::ToggleRetroCrt;
                            }
                            ui.add_space(8.0);
                            let cam_label = if ortho_on {
                                "View: Ortho 2D"
                            } else {
                                "View: 2.5D Shaders"
                            };
                            if ui
                                .add_sized(
                                    Vec2::new(146.0, 28.0),
                                    egui::Button::new(
                                        RichText::new(cam_label).size(11.5).strong().color(Color32::WHITE),
                                    )
                                    .fill(Color32::from_rgb(52, 92, 146))
                                    .corner_radius(CornerRadius::same(4)),
                                )
                                .clicked()
                            {
                                action = SideScrollerUiAction::ToggleOrthoProjection;
                            }
                        });

                        ui.add_space(14.0);
                        egui::Frame::NONE
                            .fill(Color32::from_rgba_unmultiplied(24, 28, 42, 210))
                            .stroke(Stroke::new(1.0, PIXEL_BORDER))
                            .corner_radius(CornerRadius::same(4))
                            .inner_margin(egui::Margin::symmetric(12, 8))
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new(
                                        "[A/D] or [←/→] Move   •   [Space / W / ↑] Jump (Hold = Higher)   •   [Shift] Sprint",
                                    )
                                    .size(11.0)
                                    .color(Color32::from_rgb(224, 232, 248)),
                                );
                                ui.label(
                                    RichText::new(
                                        "Bonk Gold ? Blocks from below • Stomp Zombies/Slimes/Creepers • [C] Toggle CRT • [R] Restart",
                                    )
                                    .size(10.5)
                                    .color(Color32::from_rgb(168, 178, 200)),
                                );
                            });
                    });
                });
        });

    action
}

/// Draws the classic retro Mario-inspired top HUD bar + live CRT/Ortho quick toggle pills.
pub fn draw_sidescroller_hud_overlay(
    ui: &mut Ui,
    viewport_rect: Rect,
    engine: &SideScrollerEngine,
    retro_crt_on: bool,
    ortho_on: bool,
) -> SideScrollerUiAction {
    let mut action = SideScrollerUiAction::None;
    let painter = ui.painter_at(viewport_rect);

    // Hit flash tint
    if engine.hit_flash > 0.01 {
        let a = (engine.hit_flash * 95.0).clamp(0.0, 120.0) as u8;
        painter.rect_filled(
            viewport_rect,
            CornerRadius::ZERO,
            Color32::from_rgba_unmultiplied(235, 42, 42, a),
        );
    }

    // Crisp retro top arcade bar
    let bar_h = 46.0;
    let bar_rect = Rect::from_min_size(
        viewport_rect.min + Vec2::new(14.0, 12.0),
        Vec2::new((viewport_rect.width() - 28.0).max(280.0), bar_h),
    );
    painter.rect_filled(bar_rect, CornerRadius::same(4), PIXEL_BG);
    painter.rect_stroke(
        bar_rect,
        CornerRadius::same(4),
        Stroke::new(1.5, PIXEL_BORDER),
        StrokeKind::Inside,
    );

    let y_lbl = bar_rect.min.y + 8.0;
    let y_val = bar_rect.min.y + 24.0;
    let w = bar_rect.width();
    let x0 = bar_rect.min.x + 16.0;

    // Column 1: STEVE SCORE
    painter.text(
        Pos2::new(x0, y_lbl),
        Align2::LEFT_TOP,
        "STEVE",
        FontId::monospace(10.5),
        Color32::from_rgb(176, 186, 212),
    );
    painter.text(
        Pos2::new(x0, y_val),
        Align2::LEFT_TOP,
        format!("{:06}", engine.score),
        FontId::monospace(15.0),
        Color32::WHITE,
    );

    // Column 2: EMERALDS
    let x1 = x0 + (w * 0.17).max(95.0);
    painter.text(
        Pos2::new(x1, y_lbl),
        Align2::LEFT_TOP,
        "EMERALDS",
        FontId::monospace(10.5),
        EMERALD_ACCENT,
    );
    painter.text(
        Pos2::new(x1, y_val),
        Align2::LEFT_TOP,
        format!("◆ x{:02}", engine.emeralds),
        FontId::monospace(15.0),
        GOLD_ACCENT,
    );

    // Column 3: WORLD
    let x2 = x0 + (w * 0.35).max(195.0);
    painter.text(
        Pos2::new(x2, y_lbl),
        Align2::LEFT_TOP,
        "WORLD",
        FontId::monospace(10.5),
        Color32::from_rgb(176, 186, 212),
    );
    painter.text(
        Pos2::new(x2, y_val),
        Align2::LEFT_TOP,
        engine.config.world_code.as_str(),
        FontId::monospace(15.0),
        Color32::WHITE,
    );

    // Column 4: TIME
    let x3 = x0 + (w * 0.49).max(275.0);
    let secs = engine.time_remaining.ceil() as u32;
    let time_col = if secs <= 45 { HEART_RED } else { Color32::WHITE };
    painter.text(
        Pos2::new(x3, y_lbl),
        Align2::LEFT_TOP,
        "TIME",
        FontId::monospace(10.5),
        Color32::from_rgb(176, 186, 212),
    );
    painter.text(
        Pos2::new(x3, y_val),
        Align2::LEFT_TOP,
        format!("{secs:03}"),
        FontId::monospace(15.0),
        time_col,
    );

    // Column 5: HEARTS + SUPER POWER BADGE
    let x4 = x0 + (w * 0.62).max(350.0);
    painter.text(
        Pos2::new(x4, y_lbl),
        Align2::LEFT_TOP,
        if engine.super_form { "HP • SUPER!" } else { "HP" },
        FontId::monospace(10.5),
        if engine.super_form {
            GOLD_ACCENT
        } else {
            Color32::from_rgb(176, 186, 212)
        },
    );
    let hearts_str: String = (0..engine.config.max_hearts.max(1))
        .map(|i| if i < engine.hearts { '♥' } else { '♡' })
        .collect();
    painter.text(
        Pos2::new(x4, y_val),
        Align2::LEFT_TOP,
        hearts_str,
        FontId::monospace(15.0),
        HEART_RED,
    );

    // Right-side interactive quick toggle pills ([C] Retro CRT & [O] Ortho 2D)
    let btn_area_pos = Pos2::new(bar_rect.max.x - 208.0, bar_rect.min.y + 10.0);
    let hud_btn_id = ui.scope_id().with("sidescroller_hud_toggles");
    egui::Area::new(hud_btn_id)
        .order(egui::Order::Foreground)
        .fixed_pos(btn_area_pos)
        .show(ui.ctx(), |ui| {
            ui.horizontal(|ui| {
                let crt_bg = if retro_crt_on {
                    Color32::from_rgb(186, 114, 38)
                } else {
                    Color32::from_rgb(44, 50, 66)
                };
                if ui
                    .add(
                        egui::Button::new(
                            RichText::new(if retro_crt_on { "CRT: ON" } else { "CRT: OFF" })
                                .size(10.5)
                                .strong()
                                .color(Color32::WHITE),
                        )
                        .fill(crt_bg)
                        .corner_radius(CornerRadius::same(3)),
                    )
                    .on_hover_text("Toggle Retro CRT + Fisheye + Analog Noise GPU filter ([C])")
                    .clicked()
                {
                    action = SideScrollerUiAction::ToggleRetroCrt;
                }
                if ui
                    .add(
                        egui::Button::new(
                            RichText::new(if ortho_on { "ORTHO 2D" } else { "2.5D PERSP" })
                                .size(10.5)
                                .strong()
                                .color(Color32::WHITE),
                        )
                        .fill(Color32::from_rgb(52, 88, 142))
                        .corner_radius(CornerRadius::same(3)),
                    )
                    .on_hover_text("Switch between True Orthographic 2D and 2.5D Perspective ([O])")
                    .clicked()
                {
                    action = SideScrollerUiAction::ToggleOrthoProjection;
                }
            });
        });

    // Subtle bottom level progress strip (Start -> Flagpole)
    let prog = ((engine.player_pos.x - engine.origin.x as f32) / 104.0).clamp(0.0, 1.0);
    let track_w = (viewport_rect.width() * 0.34).clamp(160.0, 320.0);
    let track_rect = Rect::from_center_size(
        Pos2::new(viewport_rect.center().x, viewport_rect.max.y - 16.0),
        Vec2::new(track_w, 8.0),
    );
    painter.rect_filled(
        track_rect,
        CornerRadius::same(3),
        Color32::from_rgba_unmultiplied(12, 16, 24, 185),
    );
    let fill_rect = Rect::from_min_size(
        track_rect.min,
        Vec2::new((track_rect.width() * prog).max(4.0), track_rect.height()),
    );
    painter.rect_filled(fill_rect, CornerRadius::same(3), EMERALD_ACCENT);
    painter.rect_stroke(
        track_rect,
        CornerRadius::same(3),
        Stroke::new(1.0, PIXEL_BORDER),
        StrokeKind::Inside,
    );

    action
}

/// Draws the Course Clear victory screen or Game Over retry card.
pub fn draw_sidescroller_end_overlay(
    ui: &mut Ui,
    viewport_rect: Rect,
    engine: &SideScrollerEngine,
    standalone_mode: bool,
) -> SideScrollerUiAction {
    let mut action = SideScrollerUiAction::None;
    let is_victory = engine.phase == SideScrollerPhase::CourseClear;
    let painter = ui.painter_at(viewport_rect);
    painter.rect_filled(
        viewport_rect,
        CornerRadius::ZERO,
        Color32::from_rgba_unmultiplied(8, 10, 18, 150),
    );

    let card_w = 380.0;
    let card_h = 250.0;
    let card_rect = Rect::from_center_size(viewport_rect.center(), Vec2::new(card_w, card_h));
    let accent = if is_victory { GOLD_ACCENT } else { HEART_RED };

    let end_id = ui.scope_id().with("sidescroller_end_area");
    egui::Area::new(end_id)
        .order(egui::Order::Foreground)
        .fixed_pos(card_rect.min)
        .show(ui.ctx(), |ui| {
            egui::Frame::NONE
                .fill(PIXEL_BG)
                .stroke(Stroke::new(2.0, accent))
                .corner_radius(CornerRadius::same(4))
                .inner_margin(egui::Margin::same(18))
                .show(ui, |ui| {
                    ui.set_min_size(Vec2::new(card_w - 36.0, card_h - 36.0));
                    ui.vertical_centered(|ui| {
                        ui.label(
                            RichText::new(if is_victory {
                                "COURSE CLEAR!"
                            } else {
                                "GAME OVER"
                            })
                            .size(26.0)
                            .strong()
                            .color(accent),
                        );
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(format!("FINAL SCORE: {:06}", engine.score))
                                .size(16.0)
                                .strong()
                                .color(Color32::WHITE),
                        );
                        ui.label(
                            RichText::new(format!(
                                "Emeralds Collected: {}   •   Flag Bonus: +{}",
                                engine.emeralds, engine.flag_bonus_awarded
                            ))
                            .size(12.0)
                            .color(EMERALD_ACCENT),
                        );
                        ui.add_space(18.0);
                        if ui
                            .add_sized(
                                Vec2::new(210.0, 34.0),
                                egui::Button::new(
                                    RichText::new("↻  PLAY AGAIN")
                                        .size(14.0)
                                        .strong()
                                        .color(Color32::from_rgb(16, 24, 16)),
                                )
                                .fill(EMERALD_ACCENT)
                                .corner_radius(CornerRadius::same(4)),
                            )
                            .clicked()
                        {
                            action = SideScrollerUiAction::RestartLevel;
                        }
                        if !standalone_mode {
                            ui.add_space(8.0);
                            if ui
                                .add_sized(
                                    Vec2::new(210.0, 28.0),
                                    egui::Button::new(
                                        RichText::new("Back to Studio Editor").size(12.0),
                                    )
                                    .corner_radius(CornerRadius::same(4)),
                                )
                                .clicked()
                            {
                                action = SideScrollerUiAction::BackToEditor;
                            }
                        }
                    });
                });
        });

    action
}

/// Authorable Studio Editor inspector section allowing creators to tune any 2D Side-Scroller's
/// physics, Mario jump feel, double-jump, hearts, and timer live!
pub fn draw_sidescroller_config_panel(ui: &mut Ui, cfg: &mut SideScrollerConfig) -> bool {
    let mut changed = false;
    let code_badge = cfg.world_code.trim().to_owned();
    let badge = if code_badge.is_empty() {
        None
    } else {
        Some((code_badge.as_str(), PillTone::Info))
    };

    collapsible_section(
        ui,
        "sidescroller_platformer_rules",
        "2D Side-Scroller Platformer Rules",
        badge,
        true,
        |ui| {
            property_row(
                ui,
                "Level Title",
                Some("Displayed on the side-scroller title card and HUD"),
                |ui, w| {
                    changed |= ui
                        .add(egui::TextEdit::singleline(&mut cfg.level_title).desired_width(w))
                        .changed();
                },
            );
            property_row(
                ui,
                "World Code",
                Some("Classic stage identifier shown on HUD (e.g. 1-1)"),
                |ui, w| {
                    changed |= ui
                        .add(
                            egui::TextEdit::singleline(&mut cfg.world_code)
                                .desired_width(w.min(96.0)),
                        )
                        .changed();
                },
            );

            ui.add_space(4.0);
            collapsible_section(
                ui,
                "sidescroller_physics_feel",
                "Movement & Jump Physics",
                None,
                true,
                |ui| {
                    changed |= property_slider(
                        ui,
                        "Walk Speed",
                        &mut cfg.walk_speed,
                        3.0..=14.0,
                        " b/s",
                        Some("Horizontal ground walking speed in blocks/sec"),
                    )
                    .changed();
                    changed |= property_slider(
                        ui,
                        "Sprint Speed",
                        &mut cfg.sprint_speed,
                        5.0..=18.0,
                        " b/s",
                        Some("Horizontal sprint speed in blocks/sec"),
                    )
                    .changed();
                    changed |= property_slider(
                        ui,
                        "Jump Impulse",
                        &mut cfg.jump_velocity,
                        8.0..=22.0,
                        " b/s",
                        Some("Initial upward launch velocity on jump"),
                    )
                    .changed();
                    changed |= property_slider(
                        ui,
                        "Gravity",
                        &mut cfg.gravity,
                        15.0..=55.0,
                        "",
                        Some("Downward gravitational acceleration (blocks/s^2)"),
                    )
                    .changed();
                    changed |= property_slider(
                        ui,
                        "Slime Bounce",
                        &mut cfg.slime_bounce_velocity,
                        10.0..=26.0,
                        " b/s",
                        Some("Vertical rebound velocity off Slime Bounce Pads"),
                    )
                    .changed();
                    property_row(
                        ui,
                        "Air Double-Jump",
                        Some("Allow one mid-air double jump before landing"),
                        |ui, _| {
                            changed |= ui
                                .checkbox(&mut cfg.double_jump_enabled, "Enabled")
                                .changed();
                        },
                    );
                },
            );

            ui.add_space(4.0);
            collapsible_section(
                ui,
                "sidescroller_advanced_tuning",
                "Advanced Jump & Course Limits",
                None,
                false,
                |ui| {
                    changed |= property_slider(
                        ui,
                        "Coyote Time",
                        &mut cfg.coyote_time_s,
                        0.0..=0.35,
                        " s",
                        Some("Grace period after stepping off a ledge where jumping still works"),
                    )
                    .changed();
                    changed |= property_slider(
                        ui,
                        "Jump Buffer",
                        &mut cfg.jump_buffer_s,
                        0.0..=0.35,
                        " s",
                        Some("Early jump input buffer window before touching ground"),
                    )
                    .changed();
                    changed |= property_slider(
                        ui,
                        "Stomp Bounce",
                        &mut cfg.stomp_bounce_velocity,
                        6.0..=20.0,
                        " b/s",
                        Some("Upward rebound velocity after stomping an enemy"),
                    )
                    .changed();
                    changed |= property_slider(
                        ui,
                        "Time Limit",
                        &mut cfg.time_limit_s,
                        60.0..=999.0,
                        " s",
                        Some("Countdown timer for clearing the course"),
                    )
                    .changed();
                },
            );
        },
    );

    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sidescroller_world_builder_generates_level_with_pipes_lucky_blocks_and_castle() {
        let origin = IVec3::new(0, 64, 0);
        let blocks = build_sidescroller_world_blocks(origin);
        assert!(blocks.len() > 2500, "World 1-1 must be richly populated");
        assert!(
            blocks.iter().any(|(_, b)| b == "minecraft:gold_block"),
            "Must contain ? Gold Lucky Blocks"
        );
        assert!(
            blocks.iter().any(|(_, b)| b == "minecraft:lime_terracotta"),
            "Must contain Mario-style Green/Lime Terracotta Warp Pipes"
        );
        assert!(
            blocks.iter().any(|(_, b)| b == "minecraft:slime_block"),
            "Must contain Slime Bounce Pads"
        );
        assert!(
            blocks.iter().any(|(_, b)| b == "minecraft:iron_bars"),
            "Must contain Goal Flagpole"
        );
    }

    #[test]
    fn sidescroller_jump_bonk_lucky_block_stomp_enemy_and_flagpole() {
        let origin = IVec3::new(0, 64, 0);
        let mut eng = SideScrollerEngine::new(origin);
        eng.start_run();
        assert_eq!(eng.phase, SideScrollerPhase::Playing);

        let floor_and_lucky = |c: IVec3| -> bool {
            c.y <= 63 || c == IVec3::new(10, 67, 0)
        };

        // Move right & jump
        let ev_jump = eng.tick(
            0.016,
            SideScrollerInput {
                move_right: true,
                jump_held: true,
                jump_just_pressed: true,
                ..Default::default()
            },
            2.2,
            floor_and_lucky,
        );
        assert!(ev_jump.jumped);
        assert!(eng.player_vel.y > 10.0);

        // Head-bonk `?` Gold Lucky Block at (10, 67, 0)
        eng.player_pos = Vec3::new(10.5, 65.3, 0.5);
        eng.player_vel = Vec3::new(0.0, 9.0, 0.0);
        let ev_bonk = eng.tick(0.03, SideScrollerInput::default(), 2.2, floor_and_lucky);
        assert!(ev_bonk.lucky_block_hit);
        assert!(ev_bonk.coin_collected);
        assert!(
            ev_bonk
                .block_edits
                .iter()
                .any(|(c, b)| *c == IVec3::new(10, 67, 0) && b == "minecraft:polished_andesite")
        );

        // Stomp Goomba Zombie from above
        let enemy_pos = eng.enemies[0].pos;
        eng.player_pos = Vec3::new(enemy_pos.x, enemy_pos.y + 1.35, 0.5);
        eng.player_vel = Vec3::new(0.0, -6.0, 0.0);
        let ev_stomp = eng.tick(0.016, SideScrollerInput::default(), 2.2, floor_and_lucky);
        assert!(ev_stomp.enemy_stomped);
        assert!(!eng.enemies[0].alive);
        assert!(eng.player_vel.y > 8.0);

        // Grab Goal Flagpole -> FlagpoleSlide -> CourseClear
        eng.player_pos = Vec3::new(eng.flagpole_x, 70.0, 0.5);
        let ev_flag = eng.tick(0.016, SideScrollerInput::default(), 2.2, floor_and_lucky);
        assert!(ev_flag.flagpole_grabbed);
        assert_eq!(eng.phase, SideScrollerPhase::FlagpoleSlide);
        for _ in 0..80 {
            eng.tick(0.033, SideScrollerInput::default(), 2.2, floor_and_lucky);
        }
        assert_eq!(eng.phase, SideScrollerPhase::CourseClear);
    }
}
