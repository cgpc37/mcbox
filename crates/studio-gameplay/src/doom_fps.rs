//! **DOOMCRAFT: Deep Dark** — authentic Classic DOOM first-person shooter engine built natively
//! over live Horizon Minecraft 26.3 worlds & mobs.
//!
//! Features:
//! - Complete 4-room industrial E1M1 level **"SCULK HANGAR"** (`build_doom_e1m1_blocks`) using
//!   100% canonical Minecraft 26.3 blocks with recessed `sea_lantern`, `redstone_lamp[lit=true]`,
//!   `slime_block` toxic vats, and Deep Dark `sculk` / `soul_lantern` boss vault lighting.
//! - 4 iconic classic DOOM weapons (`ChainsawAxe`, `CombatShotgun`, `SculkPlasma`, `BfgWardenBuster`)
//!   with hitscan spread, energy projectiles, and BFG splash shockwaves.
//! - 4 Minecraft mob enemy archetypes (`Zombie`, `Skeleton`, `Creeper` with hissing fuse & blast,
//!   and the 360-HP **Cyber-Warden Boss**) with clean `needs_spawn` / `dead_to_despawn` entity
//!   lifecycle tracking for live Horizon mob synchronization at 120 FPS.
//! - Smooth DOOM movement, circle-vs-voxel independent X/Z wall sliding, Red Keycard boss vault
//!   progression, Exit Portal Beacon victory, and pure `egui::Painter` overlays (Title Menu,
//!   first-person animated weapon viewmodels, classic DOOM status bar with reactive Steve face
//!   portrait, Cyber-Warden boss bar, Creeper fuse alert, and Victory/Death summary).
//!
//! Coordinate convention (matching Horizon Minecraft 26.3):
//! - `yaw_deg = 0°` faces `+Z` (South), `+90°` faces `-X` (West / turning right), `180°` faces `-Z`.
//! - `pitch_deg > 0` looks downward, `pitch_deg < 0` looks upward.

use egui::{
    Align2, Color32, CornerRadius, FontId, Painter, Pos2, Rect, Sense, Shape, Stroke, StrokeKind,
    Ui, Vec2,
};
use glam::{IVec3, Vec3};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};

const MAX_HEALTH: i32 = 100;
const MAX_ARMOR: i32 = 100;
const MAX_SHELLS: u32 = 60;
const MAX_CELLS: u32 = 150;
const PICKUP_RADIUS: f32 = 1.45;
const EXIT_BEACON_RADIUS: f32 = 2.4;
const CREEPER_FUSE_TRIGGER_DIST: f32 = 3.2;
const CREEPER_FUSE_CANCEL_DIST: f32 = 5.1;
const CREEPER_FUSE_DURATION_S: f32 = 1.1;
const CREEPER_EXPLOSION_RADIUS: f32 = 4.2;
const CREEPER_EXPLOSION_DAMAGE: f32 = 34.0;
const BFG_DIRECT_DAMAGE: f32 = 140.0;
const BFG_SPLASH_DAMAGE: f32 = 75.0;
const BFG_SPLASH_RADIUS: f32 = 5.5;
const SHOTGUN_PELLETS: usize = 7;
const SHOTGUN_PELLET_DAMAGE: f32 = 12.0;

/// High-level phase of [`DoomFpsEngine`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum DoomPhase {
    #[default]
    TitleMenu,
    Playing,
    Victory,
    Dead,
}

/// The 4 classic DOOMCraft weapons mapped to keys `1..=4`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DoomWeaponKind {
    /// Slot 1 — Diamond Chainsaw/Axe: fast melee buzz-slash, 3.2m reach, 32 dmg, unlimited ammo.
    ChainsawAxe,
    /// Slot 2 — Redstone Combat Shotgun: 7-pellet hitscan spread (12 dmg each = 84 close), Shells.
    CombatShotgun,
    /// Slot 3 — Sculk Plasma Repeater: rapid 34 m/s cyan energy bolts (28 dmg), Cells.
    SculkPlasma,
    /// Slot 4 — Netherite BFG-9000: massive 18 m/s emerald/cyan orb (140 direct + 75 splash / 5.5m), 10 Cells.
    BfgWardenBuster,
}

impl DoomWeaponKind {
    pub const ALL: [Self; 4] = [
        Self::ChainsawAxe,
        Self::CombatShotgun,
        Self::SculkPlasma,
        Self::BfgWardenBuster,
    ];

    #[inline]
    pub fn slot(self) -> u8 {
        match self {
            Self::ChainsawAxe => 1,
            Self::CombatShotgun => 2,
            Self::SculkPlasma => 3,
            Self::BfgWardenBuster => 4,
        }
    }

    #[inline]
    pub fn slot_index(self) -> usize {
        (self.slot() - 1) as usize
    }

    #[inline]
    pub fn from_slot(slot: u8) -> Option<Self> {
        match slot {
            1 => Some(Self::ChainsawAxe),
            2 => Some(Self::CombatShotgun),
            3 => Some(Self::SculkPlasma),
            4 => Some(Self::BfgWardenBuster),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::ChainsawAxe => "DIAMOND CHAINSAW",
            Self::CombatShotgun => "REDSTONE SHOTGUN",
            Self::SculkPlasma => "SCULK PLASMA",
            Self::BfgWardenBuster => "NETHERITE BFG-9000",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::ChainsawAxe => "SAW",
            Self::CombatShotgun => "SHOT",
            Self::SculkPlasma => "PLSM",
            Self::BfgWardenBuster => "BFG",
        }
    }

    #[inline]
    pub fn cooldown_s(self) -> f32 {
        match self {
            Self::ChainsawAxe => 0.24,
            Self::CombatShotgun => 0.72,
            Self::SculkPlasma => 0.14,
            Self::BfgWardenBuster => 1.15,
        }
    }

    #[inline]
    pub fn ammo_cost(self) -> u32 {
        match self {
            Self::ChainsawAxe => 0,
            Self::CombatShotgun => 1,
            Self::SculkPlasma => 1,
            Self::BfgWardenBuster => 10,
        }
    }
}

/// Authentic Horizon Minecraft 26.3 hostile mob archetypes in E1M1 Sculk Hangar.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DoomEnemyKind {
    Zombie,
    Skeleton,
    Creeper,
    WardenBoss,
}

impl DoomEnemyKind {
    pub fn entity_id(self) -> &'static str {
        match self {
            Self::Zombie => "minecraft:zombie",
            Self::Skeleton => "minecraft:skeleton",
            Self::Creeper => "minecraft:creeper",
            Self::WardenBoss => "minecraft:warden",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Zombie => "Hangar Zombie",
            Self::Skeleton => "Bone Marksman",
            Self::Creeper => "Nukage Creeper",
            Self::WardenBoss => "Cyber-Warden",
        }
    }

    #[inline]
    pub fn max_hp(self) -> f32 {
        match self {
            Self::Zombie => 60.0,
            Self::Skeleton => 55.0,
            Self::Creeper => 50.0,
            Self::WardenBoss => 360.0,
        }
    }

    #[inline]
    pub fn move_speed(self) -> f32 {
        match self {
            Self::Zombie => 3.4,
            Self::Skeleton => 3.0,
            Self::Creeper => 4.4,
            Self::WardenBoss => 3.1,
        }
    }

    #[inline]
    pub fn radius(self) -> f32 {
        match self {
            Self::Zombie => 0.45,
            Self::Skeleton => 0.42,
            Self::Creeper => 0.42,
            Self::WardenBoss => 0.68,
        }
    }

    #[inline]
    pub fn height(self) -> f32 {
        match self {
            Self::Zombie => 1.95,
            Self::Skeleton => 1.95,
            Self::Creeper => 1.70,
            Self::WardenBoss => 2.90,
        }
    }

    #[inline]
    pub fn score_value(self) -> u64 {
        match self {
            Self::Zombie => 150,
            Self::Skeleton => 200,
            Self::Creeper => 250,
            Self::WardenBoss => 1500,
        }
    }
}

/// Live enemy state synchronized with a real Horizon entity via `needs_spawn` / `host_entity_id`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DoomEnemy {
    pub id: u64,
    pub kind: DoomEnemyKind,
    pub pos: Vec3,
    pub yaw_deg: f32,
    pub hp: f32,
    pub max_hp: f32,
    pub alive: bool,
    pub alert: bool,
    pub room_index: u8,
    pub attack_cooldown: f32,
    pub hurt_flash: f32,
    pub fuse_timer: f32,
    pub fusing: bool,
    /// `true` until the host (`studio-engine`) summons the live Horizon mob and calls
    /// [`DoomFpsEngine::mark_enemy_spawned`].
    pub needs_spawn: bool,
    /// Live Horizon entity ID bound by the host.
    pub host_entity_id: Option<u64>,
}

/// Visual & physical projectile archetype.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DoomProjectileKind {
    PlayerPlasma,
    PlayerBfgOrb,
    SkeletonBolt,
    WardenSonicWave,
}

/// Active flying projectile in world space.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DoomProjectile {
    pub id: u64,
    pub kind: DoomProjectileKind,
    pub from_player: bool,
    pub pos: Vec3,
    pub vel: Vec3,
    pub damage: f32,
    pub splash_radius: f32,
    pub splash_damage: f32,
    pub lifetime_s: f32,
}

/// Collectible item archetype scattered through E1M1 Sculk Hangar.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DoomPickupKind {
    HealthPack,
    ArmorVest,
    ShotgunShells,
    PlasmaCells,
    UnlockPlasma,
    UnlockBfg,
    RedKeycard,
}

impl DoomPickupKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::HealthPack => "MEDKIT +25 HP",
            Self::ArmorVest => "ARMOR VEST +35%",
            Self::ShotgunShells => "SHOTGUN SHELLS +12",
            Self::PlasmaCells => "PLASMA CELLS +25",
            Self::UnlockPlasma => "SCULK PLASMA REPEATER ACQUIRED!",
            Self::UnlockBfg => "NETHERITE BFG-9000 ACQUIRED!",
            Self::RedKeycard => "RED KEYCARD ACQUIRED — BOSS VAULT UNLOCKED!",
        }
    }
}

/// Placed world pickup item.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DoomPickup {
    pub id: u64,
    pub kind: DoomPickupKind,
    pub pos: Vec3,
    pub collected: bool,
    pub bob_phase: f32,
}

/// Per-frame player controls passed into [`DoomFpsEngine::step`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DoomInput {
    /// Forward (`+1.0` = W) / backward (`-1.0` = S).
    pub move_forward: f32,
    /// Strafe right (`+1.0` = D) / left (`-1.0` = A).
    pub move_strafe: f32,
    /// Classic DOOM keyboard turn left (Left Arrow).
    pub turn_left: bool,
    /// Classic DOOM keyboard turn right (Right Arrow).
    pub turn_right: bool,
    /// Mouse horizontal aim delta in degrees (positive turns right, matching Horizon yaw).
    pub yaw_delta_deg: f32,
    /// Mouse vertical aim delta in degrees (positive looks downward, matching Horizon pitch).
    pub pitch_delta_deg: f32,
    /// Primary fire trigger held (`LMB` / `Space` / `Ctrl`).
    pub fire_held: bool,
    /// Direct weapon slot request (`Some(1..=4)`).
    pub select_weapon: Option<u8>,
    /// Mouse wheel / Q-E weapon cycle (`+1` next owned, `-1` previous owned).
    pub weapon_wheel_delta: i8,
    /// Classic DOOM run modifier (`Shift`).
    pub sprint_held: bool,
}

/// Discrete gameplay events returned by [`DoomFpsEngine::step`] for SFX/VFX/host hooks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DoomEvents {
    pub fired_weapon: Option<DoomWeaponKind>,
    pub weapon_switched: Option<DoomWeaponKind>,
    pub enemy_hit: bool,
    pub enemies_killed: u32,
    pub player_hurt: bool,
    pub pickup_collected: Option<DoomPickupKind>,
    pub creeper_exploded: bool,
    pub boss_awakened: bool,
    pub boss_defeated: bool,
    pub red_door_unlocked: bool,
    pub victory: bool,
    pub player_died: bool,
}

/// Action returned by [`draw_doom_menu_overlay`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DoomMenuAction {
    PlayE1M1,
    ReturnToEditor,
}

/// Action returned by [`draw_doom_end_overlay`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DoomEndAction {
    PlayAgain,
    ReturnToEditor,
}

/// Tuning & world-origin configuration for [`DoomFpsEngine`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DoomFpsConfig {
    pub origin: IVec3,
    pub base_speed: f32,
    pub sprint_multiplier: f32,
    pub turn_speed_deg_per_sec: f32,
    pub player_radius: f32,
    pub eye_height: f32,
    pub fov_deg: f32,
}

impl Default for DoomFpsConfig {
    fn default() -> Self {
        Self::at_origin(IVec3::new(0, 64, 0))
    }
}

impl DoomFpsConfig {
    pub fn at_origin(origin: IVec3) -> Self {
        Self {
            origin,
            base_speed: 9.2,
            sprint_multiplier: 1.24,
            turn_speed_deg_per_sec: 155.0,
            player_radius: 0.38,
            eye_height: 1.62,
            fov_deg: 78.0,
        }
    }
}

/// Complete, self-contained Classic DOOM FPS simulation engine for E1M1 **"SCULK HANGAR"**.
#[derive(Clone, Debug)]
pub struct DoomFpsEngine {
    pub config: DoomFpsConfig,
    pub phase: DoomPhase,
    pub player_pos: Vec3,
    pub player_vel: Vec3,
    pub player_yaw_deg: f32,
    pub player_pitch_deg: f32,
    pub health: i32,
    pub armor: i32,
    pub active_weapon: DoomWeaponKind,
    pub owned_weapons: [bool; 4],
    pub shells: u32,
    pub cells: u32,
    pub has_red_keycard: bool,
    pub weapon_cooldown: f32,
    pub weapon_recoil: f32,
    pub weapon_switch_anim: f32,
    pub muzzle_flash_timer: f32,
    pub walk_bob_phase: f32,
    pub walk_bob_amp: f32,
    pub hurt_flash: f32,
    pub pickup_flash: f32,
    pub bfg_flash: f32,
    pub hitmarker_timer: f32,
    pub shake_intensity: f32,
    pub face_grin_timer: f32,
    pub face_look_dir: i8,
    pub elapsed_s: f32,
    pub menu_anim_time: f32,
    pub score: u64,
    pub kills: u32,
    pub shots_fired: u32,
    pub shots_hit: u32,
    pub pickups_collected: u32,
    pub enemies: Vec<DoomEnemy>,
    pub projectiles: Vec<DoomProjectile>,
    pub pickups: Vec<DoomPickup>,
    /// Horizon entity IDs of killed/cleared enemies waiting for host `despawn_entity`.
    pub dead_to_despawn: Vec<u64>,
    pub status_banner: Option<(String, f32)>,

    next_id: u64,
    rng_state: u64,
    face_look_timer: f32,
    boss_was_awakened: bool,
    boss_was_defeated: bool,
    e1m1_solid_blocks: HashSet<IVec3>,
}

impl DoomFpsEngine {
    /// Creates a new E1M1 Sculk Hangar engine in [`DoomPhase::TitleMenu`] anchored at `origin`.
    pub fn new(origin: IVec3) -> Self {
        Self::with_config(DoomFpsConfig::at_origin(origin))
    }

    /// Creates a new engine with custom [`DoomFpsConfig`].
    pub fn with_config(config: DoomFpsConfig) -> Self {
        let e1m1_solid_blocks = build_e1m1_solid_set(config.origin);
        let spawn = Self::spawn_pos_for(config.origin);
        let mut engine = Self {
            config,
            phase: DoomPhase::TitleMenu,
            player_pos: spawn,
            player_vel: Vec3::ZERO,
            player_yaw_deg: 0.0,
            player_pitch_deg: 0.0,
            health: MAX_HEALTH,
            armor: 25,
            active_weapon: DoomWeaponKind::CombatShotgun,
            owned_weapons: [true, true, false, false],
            shells: 24,
            cells: 0,
            has_red_keycard: false,
            weapon_cooldown: 0.0,
            weapon_recoil: 0.0,
            weapon_switch_anim: 0.0,
            muzzle_flash_timer: 0.0,
            walk_bob_phase: 0.0,
            walk_bob_amp: 0.0,
            hurt_flash: 0.0,
            pickup_flash: 0.0,
            bfg_flash: 0.0,
            hitmarker_timer: 0.0,
            shake_intensity: 0.0,
            face_grin_timer: 0.0,
            face_look_dir: 0,
            elapsed_s: 0.0,
            menu_anim_time: 0.0,
            score: 0,
            kills: 0,
            shots_fired: 0,
            shots_hit: 0,
            pickups_collected: 0,
            enemies: Vec::new(),
            projectiles: Vec::new(),
            pickups: Vec::new(),
            dead_to_despawn: Vec::new(),
            status_banner: None,
            next_id: 1,
            rng_state: 0xD00D_F00D_1993_1210,
            face_look_timer: 1.4,
            boss_was_awakened: false,
            boss_was_defeated: false,
            e1m1_solid_blocks,
        };
        engine.populate_e1m1_entities();
        engine
    }

    #[inline]
    fn spawn_pos_for(origin: IVec3) -> Vec3 {
        Vec3::new(origin.x as f32 + 0.5, origin.y as f32 + 1.0, origin.z as f32 + 1.5)
    }

    /// Generates all canonical Minecraft 26.3 blocks for E1M1 **"SCULK HANGAR"** at `config.origin`.
    pub fn build_e1m1_blocks(&self) -> Vec<(IVec3, String)> {
        build_doom_e1m1_blocks(self.config.origin)
    }

    /// Returns `true` if `block` is a solid architectural block in E1M1 Sculk Hangar.
    #[inline]
    pub fn is_e1m1_solid(&self, block: IVec3) -> bool {
        self.e1m1_solid_blocks.contains(&block)
    }

    /// Returns the Exit Portal Beacon world-space center in Room 4 (Boss Vault).
    #[inline]
    pub fn exit_beacon_pos(&self) -> Vec3 {
        Vec3::new(
            self.config.origin.x as f32 + 0.5,
            self.config.origin.y as f32 + 1.0,
            self.config.origin.z as f32 + 54.0,
        )
    }

    /// Starts (or restarts) a fresh run of E1M1 Sculk Hangar in [`DoomPhase::Playing`].
    pub fn start_game(&mut self) {
        self.queue_all_bound_enemies_for_despawn();
        self.reset_run_state(DoomPhase::Playing);
        self.set_banner("E1M1: SCULK HANGAR — CLEAR THE FACILITY!", 3.2);
    }

    /// Alias for [`Self::start_game`] for "Play Again" buttons.
    pub fn restart(&mut self) {
        self.start_game();
    }

    /// Resets back into [`DoomPhase::TitleMenu`] and queues despawn of any bound host mobs.
    pub fn reset_to_menu(&mut self) {
        self.queue_all_bound_enemies_for_despawn();
        self.reset_run_state(DoomPhase::TitleMenu);
    }

    /// Returns alive enemies whose live Horizon mob has not yet been spawned by the host.
    pub fn enemies_needing_spawn(&self) -> Vec<&DoomEnemy> {
        self.enemies
            .iter()
            .filter(|e| e.alive && e.needs_spawn)
            .collect()
    }

    /// Marks enemy `enemy_id` as spawned in Horizon under `host_entity_id`.
    pub fn mark_enemy_spawned(&mut self, enemy_id: u64, host_entity_id: u64) {
        if let Some(enemy) = self.enemies.iter_mut().find(|e| e.id == enemy_id) {
            enemy.needs_spawn = false;
            enemy.host_entity_id = Some(host_entity_id);
        }
    }

    /// Drains all killed/reset Horizon entity IDs waiting to be despawned by the host.
    pub fn drain_dead_to_despawn(&mut self) -> Vec<u64> {
        std::mem::take(&mut self.dead_to_despawn)
    }

    /// Returns `true` if the player currently owns `weapon`.
    #[inline]
    pub fn has_weapon(&self, weapon: DoomWeaponKind) -> bool {
        self.owned_weapons[weapon.slot_index()]
    }

    /// Returns the Cyber-Warden Boss if alive and awakened (for boss health bar display).
    pub fn active_boss(&self) -> Option<&DoomEnemy> {
        self.enemies
            .iter()
            .find(|e| e.kind == DoomEnemyKind::WardenBoss && e.alive && e.alert)
    }

    /// Returns `true` if the Cyber-Warden Boss has been defeated.
    #[inline]
    pub fn boss_defeated(&self) -> bool {
        self.boss_was_defeated
    }

    /// Returns `true` if any alive Creeper is currently hissing / priming its fuse.
    pub fn any_creeper_fusing(&self) -> bool {
        self.enemies
            .iter()
            .any(|e| e.alive && e.kind == DoomEnemyKind::Creeper && e.fusing)
    }

    /// Returns the formatted ammo string for the currently equipped weapon.
    pub fn active_ammo_display(&self) -> String {
        match self.active_weapon {
            DoomWeaponKind::ChainsawAxe => "INF".to_string(),
            DoomWeaponKind::CombatShotgun => format!("{:03}", self.shells),
            DoomWeaponKind::SculkPlasma | DoomWeaponKind::BfgWardenBuster => {
                format!("{:03}", self.cells)
            }
        }
    }

    /// Returns total enemies spawned in E1M1.
    #[inline]
    pub fn total_enemies(&self) -> usize {
        self.enemies.len()
    }

    /// Returns total collectible pickups in E1M1.
    #[inline]
    pub fn total_pickups(&self) -> usize {
        self.pickups.len()
    }

    /// Returns hit accuracy percentage in `0..=100`.
    pub fn accuracy_percent(&self) -> u32 {
        if self.shots_fired == 0 {
            100
        } else {
            ((self.shots_hit as f32 / self.shots_fired as f32) * 100.0)
                .clamp(0.0, 100.0)
                .round() as u32
        }
    }

    /// Returns the current E1M1 room name based on player Z position.
    pub fn current_room_name(&self) -> &'static str {
        let rel_z = self.player_pos.z - self.config.origin.z as f32;
        if rel_z < 8.5 {
            "SPAWN AIRLOCK"
        } else if rel_z < 24.5 {
            "TECH HALL"
        } else if rel_z < 40.5 {
            "TOXIC SLIME COURTYARD"
        } else {
            "DEEP DARK BOSS VAULT"
        }
    }

    /// Returns `(eye_pos, yaw_deg, pitch_deg, fov_deg)` for Horizon's camera override.
    pub fn camera_override(&self) -> (Vec3, f32, f32, f32) {
        let ox = self.config.origin.x as f32;
        let oy = self.config.origin.y as f32;
        let oz = self.config.origin.z as f32;

        match self.phase {
            DoomPhase::TitleMenu => {
                // Dramatic slow pan down the glowing E1M1 Sculk Hangar corridor
                let t = self.menu_anim_time;
                let pos = Vec3::new(
                    ox + 0.5 + (t * 0.45).sin() * 1.45,
                    oy + 2.85 + (t * 0.35).cos() * 0.12,
                    oz + 0.6 + (t * 0.25).sin() * 1.1,
                );
                let yaw = (t * 0.45).sin() * 8.5;
                let pitch = 4.5;
                (pos, yaw, pitch, 74.0)
            }
            DoomPhase::Playing => {
                let bob_y = (self.walk_bob_phase * 2.0).sin() * 0.045 * self.walk_bob_amp;
                let shake_x = (self.elapsed_s * 57.0).sin() * 0.14 * self.shake_intensity;
                let shake_y = (self.elapsed_s * 71.0).cos() * 0.11 * self.shake_intensity;
                let eye = Vec3::new(
                    self.player_pos.x + shake_x,
                    self.player_pos.y + self.config.eye_height + bob_y + shake_y,
                    self.player_pos.z,
                );
                (eye, self.player_yaw_deg, self.player_pitch_deg, self.config.fov_deg)
            }
            DoomPhase::Dead => {
                let slumped = Vec3::new(
                    self.player_pos.x,
                    self.player_pos.y + 0.46,
                    self.player_pos.z,
                );
                (slumped, self.player_yaw_deg, -16.0, 82.0)
            }
            DoomPhase::Victory => {
                let beacon = self.exit_beacon_pos();
                let orbit = self.menu_anim_time * 0.4;
                let pos = Vec3::new(
                    beacon.x + orbit.sin() * 4.5,
                    oy + 3.6,
                    beacon.z - 5.2 + orbit.cos() * 1.2,
                );
                let dir = (beacon + Vec3::new(0.0, 1.0, 0.0) - pos).normalize_or(Vec3::Z);
                let horiz = (dir.x * dir.x + dir.z * dir.z).sqrt().max(1e-6);
                let yaw = (-dir.x).atan2(dir.z).to_degrees();
                let pitch = (-dir.y).atan2(horiz).to_degrees();
                (pos, yaw, pitch, 68.0)
            }
        }
    }

    /// Steps the Classic DOOM simulation by `dt` seconds with wall collision queried via `is_solid`.
    pub fn step(
        &mut self,
        dt: f32,
        input: DoomInput,
        is_solid: impl Fn(IVec3) -> bool,
    ) -> DoomEvents {
        let dt = dt.clamp(0.0, 0.1);
        let mut events = DoomEvents::default();
        if dt <= 0.0 {
            return events;
        }

        // Visual feedback decay across all phases
        self.hurt_flash = (self.hurt_flash - dt * 2.3).max(0.0);
        self.pickup_flash = (self.pickup_flash - dt * 2.8).max(0.0);
        self.bfg_flash = (self.bfg_flash - dt * 2.2).max(0.0);
        self.hitmarker_timer = (self.hitmarker_timer - dt).max(0.0);
        self.shake_intensity = (self.shake_intensity - dt * 2.8).max(0.0);
        self.face_grin_timer = (self.face_grin_timer - dt).max(0.0);
        self.weapon_cooldown = (self.weapon_cooldown - dt).max(0.0);
        self.weapon_recoil = (self.weapon_recoil - dt * 4.2).max(0.0);
        self.weapon_switch_anim = (self.weapon_switch_anim - dt * 5.2).max(0.0);
        self.muzzle_flash_timer = (self.muzzle_flash_timer - dt).max(0.0);

        if let Some((_, ref mut ttl)) = self.status_banner {
            *ttl -= dt;
            if *ttl <= 0.0 {
                self.status_banner = None;
            }
        }

        for pickup in &mut self.pickups {
            if !pickup.collected {
                pickup.bob_phase = (pickup.bob_phase + dt * 3.2) % std::f32::consts::TAU;
            }
        }

        match self.phase {
            DoomPhase::TitleMenu | DoomPhase::Victory | DoomPhase::Dead => {
                self.menu_anim_time += dt;
                return events;
            }
            DoomPhase::Playing => {}
        }

        self.elapsed_s += dt;

        // Reactive Steve HUD portrait eye glance cadence
        self.face_look_timer -= dt;
        if self.face_look_timer <= 0.0 {
            self.face_look_timer = 1.6 + (self.next_rand_f32() * 1.4);
            let roll = self.next_rand_u64() % 3;
            self.face_look_dir = match roll {
                0 => -1,
                1 => 0,
                _ => 1,
            };
        }

        // 1. Aiming (mouse deltas + classic DOOM arrow turning)
        let key_turn = match (input.turn_left, input.turn_right) {
            (true, false) => -1.0,
            (false, true) => 1.0,
            _ => 0.0,
        };
        let yaw_step = input.yaw_delta_deg + key_turn * self.config.turn_speed_deg_per_sec * dt;
        self.player_yaw_deg = (self.player_yaw_deg + yaw_step).rem_euclid(360.0);
        self.player_pitch_deg = (self.player_pitch_deg + input.pitch_delta_deg).clamp(-55.0, 55.0);

        // 2. Smooth DOOM horizontal movement + independent X/Z circle-vs-voxel wall sliding
        let yaw_rad = self.player_yaw_deg.to_radians();
        let forward_xz = Vec3::new(-yaw_rad.sin(), 0.0, yaw_rad.cos());
        let right_xz = Vec3::new(-yaw_rad.cos(), 0.0, -yaw_rad.sin());

        let mut wish = forward_xz * input.move_forward.clamp(-1.0, 1.0)
            + right_xz * input.move_strafe.clamp(-1.0, 1.0);
        let wish_len = wish.length();
        if wish_len > 1.0 {
            wish /= wish_len;
        }
        let max_speed = self.config.base_speed
            * if input.sprint_held {
                self.config.sprint_multiplier
            } else {
                1.0
            };
        let target_vel = wish * max_speed;
        let rate = if wish_len > 0.01 { 18.0 } else { 14.0 };
        let blend = (1.0 - (-rate * dt).exp()).clamp(0.0, 1.0);
        self.player_vel.x += (target_vel.x - self.player_vel.x) * blend;
        self.player_vel.z += (target_vel.z - self.player_vel.z) * blend;
        if self.player_vel.length_squared() < 1e-4 && wish_len <= 0.01 {
            self.player_vel = Vec3::ZERO;
        }

        let r = self.config.player_radius;
        let next_x = self.player_pos.x + self.player_vel.x * dt;
        if !circle_hits_solid(next_x, self.player_pos.y, self.player_pos.z, r, &is_solid) {
            self.player_pos.x = next_x;
        } else {
            self.player_vel.x = 0.0;
        }

        let next_z = self.player_pos.z + self.player_vel.z * dt;
        let vault_gate_z = (self.config.origin.z + 40) as f32;
        let blocked_by_red_door = !self.has_red_keycard
            && self.player_pos.z < vault_gate_z
            && next_z + r >= vault_gate_z - 0.05;
        if blocked_by_red_door {
            self.player_vel.z = 0.0;
            self.set_banner("LOCKED — FIND RED KEYCARD IN SLIME COURTYARD!", 1.8);
        } else if !circle_hits_solid(self.player_pos.x, self.player_pos.y, next_z, r, &is_solid) {
            self.player_pos.z = next_z;
        } else {
            self.player_vel.z = 0.0;
        }
        self.player_pos.y = self.config.origin.y as f32 + 1.0;

        // Figure-8 weapon & camera walk bob
        let horiz_speed = (self.player_vel.x * self.player_vel.x
            + self.player_vel.z * self.player_vel.z)
            .sqrt();
        let target_bob_amp = (horiz_speed / self.config.base_speed.max(1.0)).clamp(0.0, 1.15);
        self.walk_bob_amp += (target_bob_amp - self.walk_bob_amp) * (1.0 - (-10.0 * dt).exp());
        if horiz_speed > 0.25 {
            self.walk_bob_phase =
                (self.walk_bob_phase + dt * (5.8 + horiz_speed * 0.42)) % std::f32::consts::TAU;
        }

        // 3. Weapon switching (keys 1..=4 or wheel delta)
        if let Some(slot) = input.select_weapon
            && let Some(kind) = DoomWeaponKind::from_slot(slot)
            && self.has_weapon(kind)
            && kind != self.active_weapon
        {
            self.switch_weapon(kind, &mut events);
        } else if input.weapon_wheel_delta != 0 {
            self.cycle_weapon(input.weapon_wheel_delta, &mut events);
        }

        // 4. Weapon firing (Hitscan or Projectile)
        if input.fire_held && self.weapon_cooldown <= 0.0 {
            self.try_fire_active_weapon(&is_solid, &mut events);
        }

        // 5. Pickups collection
        self.step_pickups(&mut events);

        // 6. Projectiles step & collision
        self.step_projectiles(dt, &is_solid, &mut events);

        // 7. Enemy AI & combat
        if self.phase == DoomPhase::Playing {
            self.step_enemies(dt, &is_solid, &mut events);
        }

        // 8. Check Exit Portal Beacon victory condition after Cyber-Warden Boss is defeated
        if self.phase == DoomPhase::Playing && self.boss_was_defeated {
            let beacon = self.exit_beacon_pos();
            let dx = self.player_pos.x - beacon.x;
            let dz = self.player_pos.z - beacon.z;
            if dx * dx + dz * dz <= EXIT_BEACON_RADIUS * EXIT_BEACON_RADIUS {
                self.phase = DoomPhase::Victory;
                self.menu_anim_time = 0.0;
                self.score += 2000;
                events.victory = true;
                self.set_banner("E1M1 SCULK HANGAR CLEARED!", 4.0);
            }
        }

        events
    }

    fn reset_run_state(&mut self, target_phase: DoomPhase) {
        self.phase = target_phase;
        self.player_pos = Self::spawn_pos_for(self.config.origin);
        self.player_vel = Vec3::ZERO;
        self.player_yaw_deg = 0.0;
        self.player_pitch_deg = 0.0;
        self.health = MAX_HEALTH;
        self.armor = 25;
        self.active_weapon = DoomWeaponKind::CombatShotgun;
        self.owned_weapons = [true, true, false, false];
        self.shells = 24;
        self.cells = 0;
        self.has_red_keycard = false;
        self.weapon_cooldown = 0.0;
        self.weapon_recoil = 0.0;
        self.weapon_switch_anim = 0.0;
        self.muzzle_flash_timer = 0.0;
        self.walk_bob_phase = 0.0;
        self.walk_bob_amp = 0.0;
        self.hurt_flash = 0.0;
        self.pickup_flash = 0.0;
        self.bfg_flash = 0.0;
        self.hitmarker_timer = 0.0;
        self.shake_intensity = 0.0;
        self.face_grin_timer = 0.0;
        self.face_look_dir = 0;
        self.elapsed_s = 0.0;
        self.menu_anim_time = 0.0;
        self.score = 0;
        self.kills = 0;
        self.shots_fired = 0;
        self.shots_hit = 0;
        self.pickups_collected = 0;
        self.projectiles.clear();
        self.status_banner = None;
        self.boss_was_awakened = false;
        self.boss_was_defeated = false;
        self.next_id = 1;
        self.populate_e1m1_entities();
    }

    fn queue_all_bound_enemies_for_despawn(&mut self) {
        for enemy in &mut self.enemies {
            if let Some(hid) = enemy.host_entity_id.take() {
                self.dead_to_despawn.push(hid);
            }
        }
    }

    fn populate_e1m1_entities(&mut self) {
        self.enemies.clear();
        self.pickups.clear();

        let ox = self.config.origin.x as f32;
        let oy = self.config.origin.y as f32 + 1.0;
        let oz = self.config.origin.z as f32;

        // Enemies across Rooms 2, 3, and 4 (Room 1 Spawn Airlock is safe staging)
        let enemy_specs: [(DoomEnemyKind, f32, f32, u8); 12] = [
            // Room 2 — Tech Hall
            (DoomEnemyKind::Zombie, -2.0, 15.5, 2),
            (DoomEnemyKind::Zombie, 2.5, 17.5, 2),
            (DoomEnemyKind::Skeleton, -6.5, 16.5, 2),
            (DoomEnemyKind::Skeleton, 6.5, 21.5, 2),
            // Room 3 — Toxic Slime Courtyard
            (DoomEnemyKind::Creeper, -4.5, 32.5, 3),
            (DoomEnemyKind::Creeper, 4.5, 32.5, 3),
            (DoomEnemyKind::Skeleton, -8.5, 37.5, 3),
            (DoomEnemyKind::Skeleton, 8.5, 37.5, 3),
            (DoomEnemyKind::Zombie, 0.5, 35.5, 3),
            // Room 4 — Deep Dark Warden Boss Vault
            (DoomEnemyKind::WardenBoss, 0.5, 50.5, 4),
            (DoomEnemyKind::Zombie, -4.0, 44.5, 4),
            (DoomEnemyKind::Creeper, 4.0, 44.5, 4),
        ];

        for (kind, dx, dz, room) in enemy_specs {
            let id = self.alloc_id();
            self.enemies.push(DoomEnemy {
                id,
                kind,
                pos: Vec3::new(ox + dx, oy, oz + dz),
                yaw_deg: 180.0, // facing North (-Z) toward the approaching player
                hp: kind.max_hp(),
                max_hp: kind.max_hp(),
                alive: true,
                alert: false,
                room_index: room,
                attack_cooldown: 0.45,
                hurt_flash: 0.0,
                fuse_timer: 0.0,
                fusing: false,
                needs_spawn: true,
                host_entity_id: None,
            });
        }

        // Pickups across Rooms 1..4
        let pickup_specs: [(DoomPickupKind, f32, f32); 13] = [
            // Room 1 — Spawn Airlock side alcoves
            (DoomPickupKind::ArmorVest, -3.5, 2.5),
            (DoomPickupKind::ShotgunShells, 3.5, 2.5),
            // Room 2 — Tech Hall
            (DoomPickupKind::HealthPack, -6.5, 11.5),
            (DoomPickupKind::ShotgunShells, 6.5, 11.5),
            // Room 3 — Toxic Slime Courtyard (Plasma Rifle + Red Keycard + supplies)
            (DoomPickupKind::UnlockPlasma, -8.5, 32.5),
            (DoomPickupKind::RedKeycard, 8.5, 32.5),
            (DoomPickupKind::PlasmaCells, -8.5, 26.0),
            (DoomPickupKind::HealthPack, 8.5, 26.0),
            (DoomPickupKind::ArmorVest, 0.5, 38.0),
            // Room 4 — Deep Dark Boss Vault (BFG-9000 + Boss arena supplies)
            (DoomPickupKind::UnlockBfg, -7.5, 44.5),
            (DoomPickupKind::PlasmaCells, 7.5, 44.5),
            (DoomPickupKind::HealthPack, -7.5, 52.0),
            (DoomPickupKind::ShotgunShells, 7.5, 52.0),
        ];

        for (idx, (kind, dx, dz)) in pickup_specs.into_iter().enumerate() {
            let id = self.alloc_id();
            self.pickups.push(DoomPickup {
                id,
                kind,
                pos: Vec3::new(ox + dx, oy + 0.45, oz + dz),
                collected: false,
                bob_phase: idx as f32 * 0.65,
            });
        }
    }

    fn switch_weapon(&mut self, target: DoomWeaponKind, events: &mut DoomEvents) {
        self.active_weapon = target;
        self.weapon_switch_anim = 1.0;
        self.weapon_cooldown = self.weapon_cooldown.max(0.18);
        events.weapon_switched = Some(target);
    }

    fn cycle_weapon(&mut self, delta: i8, events: &mut DoomEvents) {
        let dir: isize = if delta > 0 { 1 } else { -1 };
        let start = self.active_weapon.slot_index() as isize;
        for step in 1..=4 {
            let idx = (start + dir * step).rem_euclid(4) as usize;
            if self.owned_weapons[idx] {
                let candidate = DoomWeaponKind::ALL[idx];
                if candidate != self.active_weapon {
                    self.switch_weapon(candidate, events);
                }
                break;
            }
        }
    }

    fn has_ammo_for(&self, weapon: DoomWeaponKind) -> bool {
        match weapon {
            DoomWeaponKind::ChainsawAxe => true,
            DoomWeaponKind::CombatShotgun => self.shells >= weapon.ammo_cost(),
            DoomWeaponKind::SculkPlasma | DoomWeaponKind::BfgWardenBuster => {
                self.cells >= weapon.ammo_cost()
            }
        }
    }

    fn try_fire_active_weapon(
        &mut self,
        is_solid: &impl Fn(IVec3) -> bool,
        events: &mut DoomEvents,
    ) {
        let weapon = self.active_weapon;
        if !self.has_ammo_for(weapon) {
            // Classic DOOM auto-fallback when dry!
            let fallback = if self.has_weapon(DoomWeaponKind::SculkPlasma) && self.cells >= 1 {
                DoomWeaponKind::SculkPlasma
            } else if self.has_weapon(DoomWeaponKind::CombatShotgun) && self.shells >= 1 {
                DoomWeaponKind::CombatShotgun
            } else {
                DoomWeaponKind::ChainsawAxe
            };
            self.switch_weapon(fallback, events);
            self.set_banner("OUT OF AMMO — SWITCHED WEAPON!", 1.4);
            return;
        }

        // Consume ammo
        match weapon {
            DoomWeaponKind::ChainsawAxe => {}
            DoomWeaponKind::CombatShotgun => {
                self.shells = self.shells.saturating_sub(weapon.ammo_cost());
            }
            DoomWeaponKind::SculkPlasma | DoomWeaponKind::BfgWardenBuster => {
                self.cells = self.cells.saturating_sub(weapon.ammo_cost());
            }
        }

        self.weapon_cooldown = weapon.cooldown_s();
        self.weapon_recoil = 1.0;
        self.muzzle_flash_timer = match weapon {
            DoomWeaponKind::ChainsawAxe => 0.08,
            DoomWeaponKind::CombatShotgun => 0.14,
            DoomWeaponKind::SculkPlasma => 0.09,
            DoomWeaponKind::BfgWardenBuster => 0.24,
        };
        self.shots_fired += 1;
        events.fired_weapon = Some(weapon);

        // Loud weapons alert nearby enemies in the same or adjacent hall
        if weapon != DoomWeaponKind::ChainsawAxe {
            let ppos = self.player_pos;
            for enemy in &mut self.enemies {
                if enemy.alive && !enemy.alert && enemy.pos.distance_squared(ppos) <= 15.0 * 15.0 {
                    enemy.alert = true;
                    if enemy.kind == DoomEnemyKind::WardenBoss && !self.boss_was_awakened {
                        self.boss_was_awakened = true;
                        events.boss_awakened = true;
                    }
                }
            }
        }

        let eye = self.player_pos + Vec3::new(0.0, self.config.eye_height, 0.0);

        match weapon {
            DoomWeaponKind::ChainsawAxe => {
                let dir = look_dir_from_yaw_pitch(self.player_yaw_deg, self.player_pitch_deg);
                if let Some(enemy_idx) = self.raycast_enemy_hit(eye, dir, 3.2, is_solid) {
                    self.damage_enemy(enemy_idx, 32.0, events);
                    self.shots_hit += 1;
                    self.shake_intensity = self.shake_intensity.max(0.28);
                }
            }
            DoomWeaponKind::CombatShotgun => {
                self.shake_intensity = self.shake_intensity.max(0.45);
                let mut any_pellet_hit = false;
                for p in 0..SHOTGUN_PELLETS {
                    // Deterministic classic DOOM horizontal fan + slight jitter
                    let fan = ((p as f32) - 3.0) * 1.65;
                    let jitter_yaw = (self.next_rand_f32() - 0.5) * 1.4;
                    let jitter_pitch = (self.next_rand_f32() - 0.5) * 2.8;
                    let dir = look_dir_from_yaw_pitch(
                        self.player_yaw_deg + fan + jitter_yaw,
                        self.player_pitch_deg + jitter_pitch,
                    );
                    if let Some(enemy_idx) = self.raycast_enemy_hit(eye, dir, 28.0, is_solid) {
                        self.damage_enemy(enemy_idx, SHOTGUN_PELLET_DAMAGE, events);
                        any_pellet_hit = true;
                    }
                }
                if any_pellet_hit {
                    self.shots_hit += 1;
                }
            }
            DoomWeaponKind::SculkPlasma => {
                let dir = look_dir_from_yaw_pitch(self.player_yaw_deg, self.player_pitch_deg);
                let id = self.alloc_id();
                self.projectiles.push(DoomProjectile {
                    id,
                    kind: DoomProjectileKind::PlayerPlasma,
                    from_player: true,
                    pos: eye + dir * 0.55 - Vec3::Y * 0.14,
                    vel: dir * 34.0,
                    damage: 28.0,
                    splash_radius: 0.0,
                    splash_damage: 0.0,
                    lifetime_s: 3.5,
                });
                self.shake_intensity = self.shake_intensity.max(0.14);
            }
            DoomWeaponKind::BfgWardenBuster => {
                let dir = look_dir_from_yaw_pitch(self.player_yaw_deg, self.player_pitch_deg);
                let id = self.alloc_id();
                self.projectiles.push(DoomProjectile {
                    id,
                    kind: DoomProjectileKind::PlayerBfgOrb,
                    from_player: true,
                    pos: eye + dir * 0.75 - Vec3::Y * 0.18,
                    vel: dir * 18.0,
                    damage: BFG_DIRECT_DAMAGE,
                    splash_radius: BFG_SPLASH_RADIUS,
                    splash_damage: BFG_SPLASH_DAMAGE,
                    lifetime_s: 5.0,
                });
                self.bfg_flash = 0.55;
                self.shake_intensity = self.shake_intensity.max(0.75);
            }
        }
    }

    fn raycast_enemy_hit(
        &self,
        origin: Vec3,
        dir: Vec3,
        max_range: f32,
        is_solid: &impl Fn(IVec3) -> bool,
    ) -> Option<usize> {
        let wall_dist = raycast_wall_dist(origin, dir, max_range, is_solid);
        let mut best: Option<(usize, f32)> = None;

        for (idx, enemy) in self.enemies.iter().enumerate() {
            if !enemy.alive {
                continue;
            }
            let r = enemy.kind.radius() + 0.16;
            if let Some(t) = ray_hits_cylinder(
                origin,
                dir,
                enemy.pos,
                r,
                enemy.kind.height(),
                wall_dist,
            ) && best.is_none_or(|(_, best_t)| t < best_t)
            {
                best = Some((idx, t));
            }
        }

        best.map(|(idx, _)| idx)
    }

    fn damage_enemy(&mut self, enemy_idx: usize, dmg: f32, events: &mut DoomEvents) {
        let Some(enemy) = self.enemies.get_mut(enemy_idx) else {
            return;
        };
        if !enemy.alive {
            return;
        }
        enemy.hp -= dmg;
        enemy.hurt_flash = 0.24;
        enemy.alert = true;
        self.hitmarker_timer = 0.18;
        events.enemy_hit = true;

        let is_boss = enemy.kind == DoomEnemyKind::WardenBoss;
        if is_boss && !self.boss_was_awakened {
            self.boss_was_awakened = true;
            events.boss_awakened = true;
        }

        if enemy.hp <= 0.0 {
            enemy.hp = 0.0;
            enemy.alive = false;
            enemy.fusing = false;
            let score_gain = enemy.kind.score_value();
            if let Some(hid) = enemy.host_entity_id.take() {
                self.dead_to_despawn.push(hid);
            }
            self.kills += 1;
            self.score += score_gain;
            self.face_grin_timer = 0.85;
            events.enemies_killed += 1;

            if is_boss {
                self.boss_was_defeated = true;
                events.boss_defeated = true;
                self.bfg_flash = self.bfg_flash.max(0.65);
                self.shake_intensity = 1.0;
                self.set_banner("CYBER-WARDEN SLAIN! STEP INTO THE EXIT BEACON!", 5.0);
            }
        }
    }

    fn apply_player_damage(&mut self, raw_dmg: f32, events: &mut DoomEvents) {
        if self.phase != DoomPhase::Playing || raw_dmg <= 0.0 {
            return;
        }
        let dmg_i = raw_dmg.round().max(1.0) as i32;
        // Classic DOOM armor absorbs 50% of damage up to remaining armor points
        let absorbed = (dmg_i / 2).min(self.armor);
        self.armor = (self.armor - absorbed).max(0);
        let hp_loss = (dmg_i - absorbed).max(1);
        self.health = (self.health - hp_loss).max(0);
        self.hurt_flash = (self.hurt_flash + 0.65).min(1.0);
        self.shake_intensity = (self.shake_intensity + 0.45).min(1.0);
        events.player_hurt = true;

        if self.health <= 0 {
            self.health = 0;
            self.phase = DoomPhase::Dead;
            self.menu_anim_time = 0.0;
            events.player_died = true;
            self.set_banner("YOU WERE SLAYED IN SCULK HANGAR", 4.0);
        }
    }

    fn step_pickups(&mut self, events: &mut DoomEvents) {
        let ppos = self.player_pos;
        let r_sq = PICKUP_RADIUS * PICKUP_RADIUS;

        for idx in 0..self.pickups.len() {
            if self.pickups[idx].collected {
                continue;
            }
            let d_xz = {
                let dx = self.pickups[idx].pos.x - ppos.x;
                let dz = self.pickups[idx].pos.z - ppos.z;
                dx * dx + dz * dz
            };
            if d_xz > r_sq {
                continue;
            }

            let kind = self.pickups[idx].kind;
            let consumed = match kind {
                DoomPickupKind::HealthPack => {
                    if self.health < MAX_HEALTH {
                        self.health = (self.health + 25).min(MAX_HEALTH);
                        true
                    } else {
                        false
                    }
                }
                DoomPickupKind::ArmorVest => {
                    if self.armor < MAX_ARMOR {
                        self.armor = (self.armor + 35).min(MAX_ARMOR);
                        true
                    } else {
                        false
                    }
                }
                DoomPickupKind::ShotgunShells => {
                    if self.shells < MAX_SHELLS {
                        self.shells = (self.shells + 12).min(MAX_SHELLS);
                        true
                    } else {
                        false
                    }
                }
                DoomPickupKind::PlasmaCells => {
                    if self.cells < MAX_CELLS {
                        self.cells = (self.cells + 25).min(MAX_CELLS);
                        true
                    } else {
                        false
                    }
                }
                DoomPickupKind::UnlockPlasma => {
                    self.owned_weapons[DoomWeaponKind::SculkPlasma.slot_index()] = true;
                    self.cells = (self.cells + 30).min(MAX_CELLS);
                    self.switch_weapon(DoomWeaponKind::SculkPlasma, events);
                    true
                }
                DoomPickupKind::UnlockBfg => {
                    self.owned_weapons[DoomWeaponKind::BfgWardenBuster.slot_index()] = true;
                    self.cells = (self.cells + 30).min(MAX_CELLS);
                    self.switch_weapon(DoomWeaponKind::BfgWardenBuster, events);
                    true
                }
                DoomPickupKind::RedKeycard => {
                    self.has_red_keycard = true;
                    events.red_door_unlocked = true;
                    true
                }
            };

            if consumed {
                self.pickups[idx].collected = true;
                self.pickups_collected += 1;
                self.score += 75;
                self.pickup_flash = 0.72;
                self.face_grin_timer = 1.05;
                events.pickup_collected = Some(kind);
                self.set_banner(kind.label(), 2.4);
            }
        }
    }

    fn step_projectiles(
        &mut self,
        dt: f32,
        is_solid: &impl Fn(IVec3) -> bool,
        events: &mut DoomEvents,
    ) {
        let mut remaining = Vec::with_capacity(self.projectiles.len());
        let old = std::mem::take(&mut self.projectiles);

        for mut proj in old {
            proj.lifetime_s -= dt;
            if proj.lifetime_s <= 0.0 {
                continue;
            }

            let step_vec = proj.vel * dt;
            let step_len = step_vec.length();
            let substeps = ((step_len / 0.35).ceil() as usize).clamp(1, 8);
            let sub_delta = step_vec / substeps as f32;
            let mut impacted = false;
            let mut direct_enemy_idx: Option<usize> = None;

            for _ in 0..substeps {
                proj.pos += sub_delta;
                let block = proj.pos.floor().as_ivec3();
                if is_solid(block) {
                    impacted = true;
                    break;
                }

                if proj.from_player {
                    let hit_r_bonus = if proj.kind == DoomProjectileKind::PlayerBfgOrb {
                        0.45
                    } else {
                        0.22
                    };
                    for (idx, enemy) in self.enemies.iter().enumerate() {
                        if !enemy.alive {
                            continue;
                        }
                        let dx = proj.pos.x - enemy.pos.x;
                        let dz = proj.pos.z - enemy.pos.z;
                        let r = enemy.kind.radius() + hit_r_bonus;
                        if dx * dx + dz * dz <= r * r
                            && proj.pos.y >= enemy.pos.y - 0.1
                            && proj.pos.y <= enemy.pos.y + enemy.kind.height() + 0.2
                        {
                            impacted = true;
                            direct_enemy_idx = Some(idx);
                            break;
                        }
                    }
                    if impacted {
                        break;
                    }
                } else {
                    let dx = proj.pos.x - self.player_pos.x;
                    let dz = proj.pos.z - self.player_pos.z;
                    let pr = self.config.player_radius + 0.22;
                    if dx * dx + dz * dz <= pr * pr
                        && proj.pos.y >= self.player_pos.y
                        && proj.pos.y <= self.player_pos.y + 1.85
                    {
                        self.apply_player_damage(proj.damage, events);
                        impacted = true;
                        break;
                    }
                }
            }

            if impacted {
                if proj.from_player {
                    if let Some(eidx) = direct_enemy_idx {
                        self.damage_enemy(eidx, proj.damage, events);
                        self.shots_hit += 1;
                    }
                    if proj.splash_radius > 0.0 && proj.splash_damage > 0.0 {
                        self.bfg_flash = self.bfg_flash.max(0.7);
                        self.shake_intensity = self.shake_intensity.max(0.8);
                        let impact_pos = proj.pos;
                        let r_max = proj.splash_radius;
                        for idx in 0..self.enemies.len() {
                            if Some(idx) == direct_enemy_idx || !self.enemies[idx].alive {
                                continue;
                            }
                            let center = self.enemies[idx].pos + Vec3::Y * 0.9;
                            let dist = center.distance(impact_pos);
                            if dist <= r_max {
                                let falloff = (1.0 - (dist / r_max) * 0.55).clamp(0.45, 1.0);
                                self.damage_enemy(idx, proj.splash_damage * falloff, events);
                            }
                        }
                    }
                }
            } else {
                remaining.push(proj);
            }
        }

        self.projectiles = remaining;
    }

    fn step_enemies(
        &mut self,
        dt: f32,
        is_solid: &impl Fn(IVec3) -> bool,
        events: &mut DoomEvents,
    ) {
        let player_pos = self.player_pos;
        let player_eye = player_pos + Vec3::new(0.0, self.config.eye_height * 0.75, 0.0);
        let player_room = self.player_room_index();
        let mut spawned_projectiles: Vec<DoomProjectile> = Vec::new();
        let mut pending_player_damage = 0.0f32;
        let mut boss_just_woke = false;

        for idx in 0..self.enemies.len() {
            if !self.enemies[idx].alive {
                continue;
            }
            self.enemies[idx].hurt_flash = (self.enemies[idx].hurt_flash - dt).max(0.0);
            self.enemies[idx].attack_cooldown = (self.enemies[idx].attack_cooldown - dt).max(0.0);

            let epos = self.enemies[idx].pos;
            let to_player = Vec3::new(player_pos.x - epos.x, 0.0, player_pos.z - epos.z);
            let dist = to_player.length();
            let dir_xz = if dist > 1e-4 {
                to_player / dist
            } else {
                Vec3::NEG_Z
            };
            let enemy_eye = epos + Vec3::Y * (self.enemies[idx].kind.height() * 0.65);

            // Wake up enemies when player enters their room or gains clear line of sight
            if !self.enemies[idx].alert {
                let in_same_room = self.enemies[idx].room_index == player_room;
                let near_los = dist <= 16.5 && has_line_of_sight(enemy_eye, player_eye, is_solid);
                if in_same_room || near_los {
                    self.enemies[idx].alert = true;
                    if self.enemies[idx].kind == DoomEnemyKind::WardenBoss && !self.boss_was_awakened
                    {
                        self.boss_was_awakened = true;
                        boss_just_woke = true;
                        events.boss_awakened = true;
                    }
                } else {
                    continue;
                }
            }

            // Face player smoothly (Minecraft yaw convention: 0 = +Z, +90 = -X)
            self.enemies[idx].yaw_deg = (-dir_xz.x).atan2(dir_xz.z).to_degrees();
            let kind = self.enemies[idx].kind;
            let radius = kind.radius();
            let speed = kind.move_speed();

            match kind {
                DoomEnemyKind::Zombie => {
                    if dist > 1.55 {
                        let move_step = dir_xz * speed * dt;
                        move_circle_slide(&mut self.enemies[idx].pos, move_step, radius, is_solid);
                    }
                    if dist <= 1.85 && self.enemies[idx].attack_cooldown <= 0.0 {
                        pending_player_damage += 12.0;
                        self.enemies[idx].attack_cooldown = 1.05;
                    }
                }
                DoomEnemyKind::Skeleton => {
                    // Maintain medium combat distance & strafe tactically
                    let move_dir = if dist > 11.0 {
                        dir_xz
                    } else if dist < 5.5 {
                        -dir_xz
                    } else {
                        let side = if self.enemies[idx].id.is_multiple_of(2) {
                            1.0
                        } else {
                            -1.0
                        };
                        Vec3::new(-dir_xz.z * side, 0.0, dir_xz.x * side) * 0.7
                    };
                    move_circle_slide(
                        &mut self.enemies[idx].pos,
                        move_dir * speed * dt,
                        radius,
                        is_solid,
                    );

                    if dist <= 19.0
                        && self.enemies[idx].attack_cooldown <= 0.0
                        && has_line_of_sight(enemy_eye, player_eye, is_solid)
                    {
                        let aim = (player_eye - enemy_eye).normalize_or(dir_xz);
                        let pid = self.alloc_id();
                        spawned_projectiles.push(DoomProjectile {
                            id: pid,
                            kind: DoomProjectileKind::SkeletonBolt,
                            from_player: false,
                            pos: enemy_eye + aim * 0.55,
                            vel: aim * 19.0,
                            damage: 10.0,
                            splash_radius: 0.0,
                            splash_damage: 0.0,
                            lifetime_s: 3.0,
                        });
                        self.enemies[idx].attack_cooldown = 1.55;
                    }
                }
                DoomEnemyKind::Creeper => {
                    if !self.enemies[idx].fusing {
                        if dist <= CREEPER_FUSE_TRIGGER_DIST {
                            self.enemies[idx].fusing = true;
                            self.enemies[idx].fuse_timer = 0.0;
                        } else {
                            move_circle_slide(
                                &mut self.enemies[idx].pos,
                                dir_xz * speed * dt,
                                radius,
                                is_solid,
                            );
                        }
                    } else if dist > CREEPER_FUSE_CANCEL_DIST {
                        self.enemies[idx].fusing = false;
                        self.enemies[idx].fuse_timer = 0.0;
                    } else {
                        // Creeper stalks slowly while hissing & swelling!
                        move_circle_slide(
                            &mut self.enemies[idx].pos,
                            dir_xz * (speed * 0.35) * dt,
                            radius,
                            is_solid,
                        );
                        self.enemies[idx].fuse_timer += dt;
                        if self.enemies[idx].fuse_timer >= CREEPER_FUSE_DURATION_S {
                            // BOOM!
                            self.enemies[idx].alive = false;
                            self.enemies[idx].hp = 0.0;
                            self.enemies[idx].fusing = false;
                            if let Some(hid) = self.enemies[idx].host_entity_id.take() {
                                self.dead_to_despawn.push(hid);
                            }
                            events.creeper_exploded = true;
                            self.shake_intensity = 1.0;
                            if dist <= CREEPER_EXPLOSION_RADIUS {
                                let falloff =
                                    (1.0 - (dist / CREEPER_EXPLOSION_RADIUS) * 0.5).clamp(0.5, 1.0);
                                pending_player_damage += CREEPER_EXPLOSION_DAMAGE * falloff;
                            }
                        }
                    }
                }
                DoomEnemyKind::WardenBoss => {
                    if dist > 2.2 {
                        move_circle_slide(
                            &mut self.enemies[idx].pos,
                            dir_xz * speed * dt,
                            radius,
                            is_solid,
                        );
                    }
                    if dist <= 2.55 && self.enemies[idx].attack_cooldown <= 0.0 {
                        pending_player_damage += 28.0;
                        self.enemies[idx].attack_cooldown = 1.35;
                        self.shake_intensity = self.shake_intensity.max(0.85);
                    } else if dist > 2.55
                        && dist <= 22.0
                        && self.enemies[idx].attack_cooldown <= 0.0
                        && has_line_of_sight(enemy_eye, player_eye, is_solid)
                    {
                        let aim = (player_eye - enemy_eye).normalize_or(dir_xz);
                        let pid = self.alloc_id();
                        spawned_projectiles.push(DoomProjectile {
                            id: pid,
                            kind: DoomProjectileKind::WardenSonicWave,
                            from_player: false,
                            pos: enemy_eye + aim * 0.85,
                            vel: aim * 24.0,
                            damage: 18.0,
                            splash_radius: 0.0,
                            splash_damage: 0.0,
                            lifetime_s: 3.5,
                        });
                        self.enemies[idx].attack_cooldown = 1.45;
                    }
                }
            }
        }

        self.projectiles.extend(spawned_projectiles);
        if boss_just_woke {
            self.set_banner("! CYBER-WARDEN AWAKENS !", 3.0);
        }
        if pending_player_damage > 0.0 {
            self.apply_player_damage(pending_player_damage, events);
        }
    }

    fn player_room_index(&self) -> u8 {
        let rel_z = self.player_pos.z - self.config.origin.z as f32;
        if rel_z < 8.5 {
            1
        } else if rel_z < 24.5 {
            2
        } else if rel_z < 40.5 {
            3
        } else {
            4
        }
    }

    fn set_banner(&mut self, msg: impl Into<String>, duration_s: f32) {
        self.status_banner = Some((msg.into(), duration_s));
    }

    fn alloc_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1);
        id
    }

    fn next_rand_u64(&mut self) -> u64 {
        self.rng_state = self.rng_state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.rng_state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn next_rand_f32(&mut self) -> f32 {
        ((self.next_rand_u64() >> 40) as f32) / ((1u64 << 24) as f32)
    }
}

// ============================================================================
// Pure Math & Voxel Collision Helpers
// ============================================================================

#[inline]
fn look_dir_from_yaw_pitch(yaw_deg: f32, pitch_deg: f32) -> Vec3 {
    let yaw = yaw_deg.to_radians();
    let pitch = pitch_deg.to_radians();
    let cos_p = pitch.cos();
    Vec3::new(-yaw.sin() * cos_p, -pitch.sin(), yaw.cos() * cos_p).normalize_or(Vec3::Z)
}

fn circle_hits_solid(
    x: f32,
    feet_y: f32,
    z: f32,
    radius: f32,
    is_solid: &impl Fn(IVec3) -> bool,
) -> bool {
    let min_bx = (x - radius).floor() as i32;
    let max_bx = (x + radius).floor() as i32;
    let min_bz = (z - radius).floor() as i32;
    let max_bz = (z + radius).floor() as i32;
    let by0 = feet_y.floor() as i32;
    let by1 = (feet_y + 1.0).floor() as i32;

    for by in [by0, by1] {
        for bx in min_bx..=max_bx {
            for bz in min_bz..=max_bz {
                if is_solid(IVec3::new(bx, by, bz)) {
                    return true;
                }
            }
        }
    }
    false
}

fn move_circle_slide(
    pos: &mut Vec3,
    delta: Vec3,
    radius: f32,
    is_solid: &impl Fn(IVec3) -> bool,
) {
    let nx = pos.x + delta.x;
    if !circle_hits_solid(nx, pos.y, pos.z, radius, is_solid) {
        pos.x = nx;
    }
    let nz = pos.z + delta.z;
    if !circle_hits_solid(pos.x, pos.y, nz, radius, is_solid) {
        pos.z = nz;
    }
}

fn raycast_wall_dist(
    origin: Vec3,
    dir: Vec3,
    max_range: f32,
    is_solid: &impl Fn(IVec3) -> bool,
) -> f32 {
    let step = 0.2;
    let mut t = 0.2;
    while t <= max_range {
        let p = origin + dir * t;
        if is_solid(p.floor().as_ivec3()) {
            return t;
        }
        t += step;
    }
    max_range
}

fn has_line_of_sight(from: Vec3, to: Vec3, is_solid: &impl Fn(IVec3) -> bool) -> bool {
    let diff = to - from;
    let dist = diff.length();
    if dist < 0.25 {
        return true;
    }
    let dir = diff / dist;
    raycast_wall_dist(from, dir, dist - 0.25, is_solid) >= dist - 0.35
}

fn ray_hits_cylinder(
    origin: Vec3,
    dir: Vec3,
    cyl_base: Vec3,
    radius: f32,
    height: f32,
    max_t: f32,
) -> Option<f32> {
    let ox = origin.x - cyl_base.x;
    let oz = origin.z - cyl_base.z;
    let dx = dir.x;
    let dz = dir.z;

    let a = dx * dx + dz * dz;
    if a < 1e-6 {
        if ox * ox + oz * oz <= radius * radius {
            let t = ((cyl_base.y + height * 0.5) - origin.y) / dir.y.clamp(-1.0, 1.0).max(1e-4);
            if t >= 0.0 && t <= max_t {
                return Some(t);
            }
        }
        return None;
    }

    let b = 2.0 * (ox * dx + oz * dz);
    let c = ox * ox + oz * oz - radius * radius;
    let disc = b * b - 4.0 * a * c;
    if disc < 0.0 {
        return None;
    }
    let sqrt_disc = disc.sqrt();
    let t0 = (-b - sqrt_disc) / (2.0 * a);
    let t1 = (-b + sqrt_disc) / (2.0 * a);

    for t in [t0, t1] {
        if t >= 0.0 && t <= max_t {
            let hit_y = origin.y + dir.y * t;
            if hit_y >= cyl_base.y - 0.15 && hit_y <= cyl_base.y + height + 0.2 {
                return Some(t);
            }
        }
    }
    None
}

// ============================================================================
// Authentic Minecraft 26.3 Level Builder: E1M1 "SCULK HANGAR"
// ============================================================================

/// Builds the complete 4-room Classic DOOM E1M1 **"SCULK HANGAR"** industrial facility anchored
/// at floor level `origin` (default `(0, 64, 0)`), emitting 100% canonical Minecraft 26.3 block states.
///
/// Layout (facing South along `+Z`):
/// 1. **Room 1 — Spawn Airlock (`x: -5..=5, z: -2..=8`)**
/// 2. **Room 2 — Tech Hall (`x: -9..=9, z: 9..=24`)** with 4 cover pillars & ledges
/// 3. **Room 3 — Toxic Slime Courtyard (`x: -11..=11, z: 25..=40`)** with glowing slime vats & bridges
/// 4. **Room 4 — Deep Dark Warden Boss Vault (`x: -10..=10, z: 41..=56`)** with sculk veins & Exit Beacon
pub fn build_doom_e1m1_blocks(origin: IVec3) -> Vec<(IVec3, String)> {
    let mut blocks: BTreeMap<(i32, i32, i32), String> = BTreeMap::new();

    // ── Room 1: Spawn Airlock (dx: -5..=5, dz: -2..=8) ───────────────────────
    stamp_room_shell(
        &mut blocks,
        origin,
        (-5, 5, -2, 8),
        "minecraft:deepslate_bricks",
        "minecraft:polished_blackstone_bricks",
        "minecraft:deepslate_tiles",
    );
    // ── Room 2: Tech Hall (dx: -9..=9, dz: 8..=24) ──────────────────────────
    stamp_room_shell(
        &mut blocks,
        origin,
        (-9, 9, 8, 24),
        "minecraft:deepslate_bricks",
        "minecraft:polished_blackstone_bricks",
        "minecraft:deepslate_tiles",
    );
    // ── Room 3: Toxic Slime Courtyard (dx: -11..=11, dz: 24..=40) ───────────
    stamp_room_shell(
        &mut blocks,
        origin,
        (-11, 11, 24, 40),
        "minecraft:polished_blackstone_bricks",
        "minecraft:deepslate_bricks",
        "minecraft:deepslate_tiles",
    );
    // ── Room 4: Deep Dark Warden Boss Vault (dx: -10..=10, dz: 40..=56) ─────
    stamp_room_shell(
        &mut blocks,
        origin,
        (-10, 10, 40, 56),
        "minecraft:deepslate_tiles",
        "minecraft:obsidian",
        "minecraft:obsidian",
    );

    let ox = origin.x;
    let oy = origin.y;
    let oz = origin.z;
    let mut set = |dx: i32, dy: i32, dz: i32, id: &str| {
        blocks.insert((ox + dx, oy + dy, oz + dz), id.to_string());
    };

    // Room 1 details: floor trim, ceiling lights & rear airlock bulkhead
    for dx in -4i32..=4 {
        for dz in -1i32..=7 {
            let floor_blk = if dx == 0 {
                "minecraft:iron_block"
            } else if dx.abs() == 4 {
                "minecraft:cut_copper"
            } else {
                "minecraft:polished_deepslate"
            };
            set(dx, 0, dz, floor_blk);
        }
    }
    for dz in 0..=6 {
        set(0, 6, dz, "minecraft:sea_lantern");
    }
    for &side in &[-5i32, 5] {
        set(side, 3, 2, "minecraft:redstone_lamp[lit=true]");
        set(side, 3, 5, "minecraft:redstone_lamp[lit=true]");
    }
    for dx in -2..=2 {
        set(dx, 2, -2, "minecraft:iron_block");
        set(dx, 3, -2, "minecraft:cut_copper");
    }
    set(0, 4, -2, "minecraft:redstone_lamp[lit=true]");

    // Room 2 details: Tech Hall floor, side ledges, 4 cover pillars & skylight strips
    for dx in -8i32..=8 {
        for dz in 9i32..=23 {
            let floor_blk = if dx == 0 && dz % 2 == 0 {
                "minecraft:sea_lantern"
            } else if dx.abs() <= 1 {
                "minecraft:iron_block"
            } else if (dx + dz) % 4 == 0 {
                "minecraft:deepslate_bricks"
            } else {
                "minecraft:polished_deepslate"
            };
            set(dx, 0, dz, floor_blk);
        }
    }
    for dz in 10..=22 {
        set(-8, 1, dz, "minecraft:polished_blackstone_bricks");
        set(8, 1, dz, "minecraft:polished_blackstone_bricks");
        if dz % 4 == 0 {
            set(-9, 3, dz, "minecraft:redstone_lamp[lit=true]");
            set(9, 3, dz, "minecraft:redstone_lamp[lit=true]");
        }
    }
    for &(px, pz) in &[(-5, 13), (4, 13), (-5, 19), (4, 19)] {
        for ox_p in 0..=1 {
            for oz_p in 0..=1 {
                set(px + ox_p, 1, pz + oz_p, "minecraft:polished_blackstone_bricks");
                set(px + ox_p, 2, pz + oz_p, "minecraft:copper_block");
                set(px + ox_p, 3, pz + oz_p, "minecraft:cut_copper");
                set(px + ox_p, 4, pz + oz_p, "minecraft:redstone_lamp[lit=true]");
                set(px + ox_p, 5, pz + oz_p, "minecraft:polished_blackstone_bricks");
            }
        }
    }
    for dz in 10..=22 {
        set(-3, 6, dz, "minecraft:sea_lantern");
        set(3, 6, dz, "minecraft:sea_lantern");
    }

    // Room 3 details: Toxic Slime Courtyard vats, iron/stone bridges & skylights
    for dx in -10i32..=10 {
        for dz in 25i32..=39 {
            let on_center_walk = dx.abs() <= 2;
            let on_cross_bridge = (31..=34).contains(&dz);
            let on_perimeter = dx.abs() >= 9 || dz <= 26 || dz >= 38;
            let floor_blk = if on_center_walk {
                if dx.abs() == 2 {
                    "minecraft:iron_block"
                } else {
                    "minecraft:stone_bricks"
                }
            } else if on_cross_bridge {
                if dz == 31 || dz == 34 {
                    "minecraft:iron_block"
                } else {
                    "minecraft:stone_bricks"
                }
            } else if on_perimeter {
                "minecraft:polished_deepslate"
            } else {
                // Glowing toxic nukage vat!
                set(dx, -1, dz, "minecraft:sea_lantern");
                if (dx.abs() == 3 || dx.abs() == 8) && (dz == 27 || dz == 30 || dz == 35 || dz == 37)
                {
                    "minecraft:emerald_block"
                } else {
                    "minecraft:slime_block"
                }
            };
            set(dx, 0, dz, floor_blk);
        }
    }
    for dx in [-6i32, 0, 6] {
        for dz in 26..=38 {
            set(dx, 6, dz, "minecraft:sea_lantern");
        }
    }
    for &dz in &[28i32, 32, 36] {
        set(-11, 3, dz, "minecraft:redstone_lamp[lit=true]");
        set(11, 3, dz, "minecraft:redstone_lamp[lit=true]");
    }
    set(8, 0, 32, "minecraft:red_concrete");
    set(-8, 0, 32, "minecraft:sea_lantern");

    // Room 4 details: Deep Dark Sculk Boss Vault, obsidian cover pillars & Exit Portal Beacon
    for dx in -9i32..=9 {
        for dz in 41i32..=55 {
            let is_sculk_vein = (dx * dx + (dz - 48) * (dz - 48)) % 5 == 0 || (dx + dz).abs() % 7 == 0;
            let floor_blk = if is_sculk_vein {
                "minecraft:sculk"
            } else if (dx + dz) % 6 == 0 {
                "minecraft:crying_obsidian"
            } else {
                "minecraft:deepslate_tiles"
            };
            set(dx, 0, dz, floor_blk);
        }
    }
    // Sculk wall veins & hanging soul lanterns for spooky Deep Dark atmosphere
    for dz in 42..=54 {
        if dz % 3 == 0 {
            set(-10, 2, dz, "minecraft:sculk");
            set(-10, 3, dz, "minecraft:crying_obsidian");
            set(10, 2, dz, "minecraft:sculk");
            set(10, 3, dz, "minecraft:crying_obsidian");
        }
    }
    for &(lx, lz) in &[(-6, 43), (6, 43), (-6, 52), (6, 52), (0, 48)] {
        set(lx, 5, lz, "minecraft:soul_lantern[hanging=true]");
    }
    for dz in 42..=54 {
        if dz % 2 == 0 {
            set(-4, 6, dz, "minecraft:sea_lantern");
            set(4, 6, dz, "minecraft:sea_lantern");
        }
    }
    // Two Obsidian Boss Cover Pillars (2x2)
    for &(px, pz) in &[(-6, 47), (5, 47)] {
        for ox_p in 0..=1 {
            for oz_p in 0..=1 {
                set(px + ox_p, 1, pz + oz_p, "minecraft:obsidian");
                set(px + ox_p, 2, pz + oz_p, "minecraft:crying_obsidian");
                set(px + ox_p, 3, pz + oz_p, "minecraft:sculk");
                set(px + ox_p, 4, pz + oz_p, "minecraft:crying_obsidian");
                set(px + ox_p, 5, pz + oz_p, "minecraft:obsidian");
            }
        }
    }
    // Glowing Exit Portal Beacon pad at z = 53..=55
    for dx in -2i32..=2 {
        for dz in 53i32..=55 {
            let blk = if dx == 0 && dz == 54 {
                "minecraft:sea_lantern"
            } else if dx.abs() <= 1 && dz >= 53 {
                "minecraft:emerald_block"
            } else {
                "minecraft:obsidian"
            };
            set(dx, 0, dz, blk);
        }
    }
    set(-2, 1, 55, "minecraft:soul_lantern");
    set(2, 1, 55, "minecraft:soul_lantern");
    // Glowing floor light strips illuminating the Cyber-Warden Boss arena
    for dz in (43..=51).step_by(2) {
        set(-3, 0, dz, "minecraft:sea_lantern");
        set(3, 0, dz, "minecraft:sea_lantern");
    }
    set(0, 0, 48, "minecraft:sea_lantern");
    set(0, 0, 50, "minecraft:sea_lantern");
    for dx in -2..=2 {
        set(dx, 3, 56, "minecraft:crying_obsidian");
        set(dx, 4, 56, "minecraft:sea_lantern");
    }

    // ── Carve & Frame the 3 Central Blast Doorways (GUARANTEED OPEN) ────────
    for &(door_z, frame_blk) in &[
        (8i32, "minecraft:cut_copper"),
        (24i32, "minecraft:iron_block"),
        (40i32, "minecraft:red_concrete"),
    ] {
        for dx in -2..=2 {
            set(dx, 0, door_z, "minecraft:iron_block");
            for dy in 1..=4 {
                set(dx, dy, door_z, "minecraft:air");
            }
            set(
                dx,
                5,
                door_z,
                if dx == 0 {
                    "minecraft:redstone_lamp[lit=true]"
                } else {
                    frame_blk
                },
            );
        }
        for dy in 1..=5 {
            set(-3, dy, door_z, frame_blk);
            set(3, dy, door_z, frame_blk);
        }
    }

    blocks
        .into_iter()
        .map(|((x, y, z), state)| (IVec3::new(x, y, z), state))
        .collect()
}

fn stamp_room_shell(
    blocks: &mut BTreeMap<(i32, i32, i32), String>,
    origin: IVec3,
    bounds: (i32, i32, i32, i32),
    wall: &str,
    trim: &str,
    ceil: &str,
) {
    let (x0, x1, z0, z1) = bounds;
    let ox = origin.x;
    let oy = origin.y;
    let oz = origin.z;
    for dx in x0..=x1 {
        for dz in z0..=z1 {
            blocks.insert((ox + dx, oy - 1, oz + dz), "minecraft:bedrock".to_string());
            blocks.insert(
                (ox + dx, oy, oz + dz),
                "minecraft:polished_deepslate".to_string(),
            );
            blocks.insert((ox + dx, oy + 6, oz + dz), ceil.to_string());

            let on_wall = dx == x0 || dx == x1 || dz == z0 || dz == z1;
            for dy in 1..=5 {
                let blk = if on_wall {
                    if dy == 1 || dy == 5 { trim } else { wall }
                } else {
                    "minecraft:air"
                };
                blocks.insert((ox + dx, oy + dy, oz + dz), blk.to_string());
            }
        }
    }
}

fn build_e1m1_solid_set(origin: IVec3) -> HashSet<IVec3> {
    build_doom_e1m1_blocks(origin)
        .into_iter()
        .filter(|(_, id)| {
            id != "minecraft:air"
                && !id.starts_with("minecraft:soul_lantern")
                && !id.starts_with("minecraft:lantern")
        })
        .map(|(pos, _)| pos)
        .collect()
}

// ============================================================================
// Iconic Classic DOOM egui 0.38 Overlays (100% Pure egui::Painter)
// ============================================================================

const DOOM_CRIMSON: Color32 = Color32::from_rgb(228, 38, 42);
const DOOM_CRIMSON_DARK: Color32 = Color32::from_rgb(86, 12, 16);
const DOOM_AMBER: Color32 = Color32::from_rgb(255, 186, 46);
const DOOM_GOLD: Color32 = Color32::from_rgb(255, 224, 96);
const DOOM_CYAN: Color32 = Color32::from_rgb(46, 232, 255);
const DOOM_EMERALD: Color32 = Color32::from_rgb(54, 240, 128);
const STEEL_DARK: Color32 = Color32::from_rgb(28, 30, 36);
const STEEL_MID: Color32 = Color32::from_rgb(56, 60, 70);
const STEEL_LIGHT: Color32 = Color32::from_rgb(104, 110, 124);

/// Draws the bold metallic **`DOOMCRAFT`** Title Menu overlay over the live 3D Sculk Hangar corridor.
pub fn draw_doom_menu_overlay(
    ui: &mut Ui,
    rect: Rect,
    engine: &DoomFpsEngine,
) -> Option<DoomMenuAction> {
    let painter = ui.painter().with_clip_rect(rect);

    // 1. Atmospheric crimson/obsidian gradient scrim letting the live 3D corridor glow behind
    let mid_y = rect.center().y;
    painter.rect_filled(
        Rect::from_min_max(rect.min, Pos2::new(rect.right(), mid_y)),
        CornerRadius::ZERO,
        Color32::from_rgba_unmultiplied(18, 6, 8, 128),
    );
    painter.rect_filled(
        Rect::from_min_max(Pos2::new(rect.left(), mid_y), rect.max),
        CornerRadius::ZERO,
        Color32::from_rgba_unmultiplied(10, 8, 12, 192),
    );

    // 2. Iconic metallic crimson/amber DOOMCRAFT logo banner
    let title_y = rect.top() + (rect.height() * 0.23).clamp(56.0, 155.0);
    let title_size = (rect.width() * 0.068).clamp(34.0, 68.0);
    let title_font = FontId::monospace(title_size);
    let title_pos = Pos2::new(rect.center().x, title_y);

    // Outer fiery bevel & drop shadow
    painter.text(
        title_pos + Vec2::new(4.5, 5.0),
        Align2::CENTER_CENTER,
        "DOOMCRAFT",
        title_font.clone(),
        Color32::from_black_alpha(240),
    );
    painter.text(
        title_pos + Vec2::new(-2.0, -2.0),
        Align2::CENTER_CENTER,
        "DOOMCRAFT",
        title_font.clone(),
        DOOM_AMBER,
    );
    painter.text(
        title_pos + Vec2::new(2.0, 1.5),
        Align2::CENTER_CENTER,
        "DOOMCRAFT",
        title_font.clone(),
        DOOM_CRIMSON_DARK,
    );
    painter.text(
        title_pos,
        Align2::CENTER_CENTER,
        "DOOMCRAFT",
        title_font,
        DOOM_CRIMSON,
    );

    // Industrial double rule
    let rule_half = (rect.width() * 0.24).clamp(110.0, 260.0);
    let rule_y = title_y + title_size * 0.56;
    painter.line_segment(
        [
            Pos2::new(rect.center().x - rule_half, rule_y),
            Pos2::new(rect.center().x + rule_half, rule_y),
        ],
        Stroke::new(3.0, DOOM_AMBER),
    );
    painter.line_segment(
        [
            Pos2::new(rect.center().x - rule_half * 0.72, rule_y + 5.0),
            Pos2::new(rect.center().x + rule_half * 0.72, rule_y + 5.0),
        ],
        Stroke::new(1.5, DOOM_CRIMSON),
    );

    // Subtitle
    let sub_y = rule_y + 24.0;
    let sub_font = FontId::monospace((title_size * 0.24).clamp(12.0, 16.5));
    let subtitle = "DEEP DARK • E1M1: SCULK HANGAR";
    painter.text(
        Pos2::new(rect.center().x + 1.5, sub_y + 1.5),
        Align2::CENTER_CENTER,
        subtitle,
        sub_font.clone(),
        Color32::from_black_alpha(230),
    );
    painter.text(
        Pos2::new(rect.center().x, sub_y),
        Align2::CENTER_CENTER,
        subtitle,
        sub_font,
        DOOM_GOLD,
    );

    // Threat summary pill
    let info_y = sub_y + 24.0;
    let info_text = format!(
        "{} HOSTILES • 4 WEAPONS • CYBER-WARDEN BOSS",
        engine.total_enemies()
    );
    painter.text(
        Pos2::new(rect.center().x, info_y),
        Align2::CENTER_CENTER,
        info_text,
        FontId::monospace(11.5),
        Color32::from_rgb(206, 214, 226),
    );

    // 3. Fiery PLAY E1M1 CTA button
    let mut action = None;
    let play_w = (rect.width() * 0.30).clamp(230.0, 320.0);
    let play_h = 54.0;
    let play_y = (info_y + 28.0).max(rect.center().y + 6.0);
    let play_rect = Rect::from_min_size(
        Pos2::new(rect.center().x - play_w * 0.5, play_y),
        Vec2::new(play_w, play_h),
    );
    let play_resp = ui.interact(
        play_rect,
        ui.scope_id().with("doom_menu_play_btn"),
        Sense::click(),
    );
    let hovered = play_resp.hovered();
    if hovered {
        painter.rect_stroke(
            play_rect.expand(3.5),
            CornerRadius::same(10),
            Stroke::new(3.0, Color32::from_rgba_unmultiplied(255, 186, 46, 175)),
            StrokeKind::Outside,
        );
    }
    painter.rect_filled(
        play_rect,
        CornerRadius::same(8),
        if hovered {
            Color32::from_rgb(248, 62, 52)
        } else {
            DOOM_CRIMSON
        },
    );
    painter.rect_stroke(
        play_rect,
        CornerRadius::same(8),
        Stroke::new(2.2, if hovered { DOOM_GOLD } else { DOOM_AMBER }),
        StrokeKind::Inside,
    );
    painter.text(
        play_rect.center() + Vec2::new(1.5, 1.5),
        Align2::CENTER_CENTER,
        "PLAY E1M1",
        FontId::monospace(23.0),
        DOOM_CRIMSON_DARK,
    );
    painter.text(
        play_rect.center(),
        Align2::CENTER_CENTER,
        "PLAY E1M1",
        FontId::monospace(23.0),
        Color32::WHITE,
    );
    if play_resp.clicked() {
        action = Some(DoomMenuAction::PlayE1M1);
    }

    // Secondary Back to Studio Editor button
    let edit_w = (play_w * 0.84).max(204.0);
    let edit_h = 34.0;
    let edit_rect = Rect::from_min_size(
        Pos2::new(rect.center().x - edit_w * 0.5, play_rect.bottom() + 12.0),
        Vec2::new(edit_w, edit_h),
    );
    let edit_resp = ui.interact(
        edit_rect,
        ui.scope_id().with("doom_menu_editor_btn"),
        Sense::click(),
    );
    let edit_hov = edit_resp.hovered();
    painter.rect_filled(
        edit_rect,
        CornerRadius::same(7),
        if edit_hov {
            Color32::from_rgba_unmultiplied(46, 34, 38, 232)
        } else {
            Color32::from_rgba_unmultiplied(22, 18, 24, 212)
        },
    );
    painter.rect_stroke(
        edit_rect,
        CornerRadius::same(7),
        Stroke::new(
            1.2,
            if edit_hov {
                DOOM_AMBER
            } else {
                Color32::from_rgba_unmultiplied(178, 166, 178, 115)
            },
        ),
        StrokeKind::Inside,
    );
    painter.text(
        edit_rect.center(),
        Align2::CENTER_CENTER,
        "Back to Studio Editor",
        FontId::proportional(13.5),
        if edit_hov {
            Color32::WHITE
        } else {
            Color32::from_rgb(212, 214, 224)
        },
    );
    if edit_resp.clicked() {
        action = Some(DoomMenuAction::ReturnToEditor);
    }

    // 4. Bottom controls bar
    let strip_text = "WASD Move/Strafe • Mouse/Arrows Aim • LMB/Space Fire • 1-4 Weapons";
    let strip_w = 520.0f32.min(rect.width() - 24.0).max(240.0);
    let strip_h = 28.0;
    let strip_y = (rect.bottom() - strip_h - 16.0).max(edit_rect.bottom() + 12.0);
    let strip_rect = Rect::from_min_size(
        Pos2::new(rect.center().x - strip_w * 0.5, strip_y),
        Vec2::new(strip_w, strip_h),
    );
    painter.rect_filled(
        strip_rect,
        CornerRadius::same(12),
        Color32::from_rgba_unmultiplied(14, 12, 16, 214),
    );
    painter.rect_stroke(
        strip_rect,
        CornerRadius::same(12),
        Stroke::new(1.0, Color32::from_rgba_unmultiplied(228, 38, 42, 120)),
        StrokeKind::Inside,
    );
    painter.text(
        strip_rect.center(),
        Align2::CENTER_CENTER,
        strip_text,
        FontId::monospace(11.0),
        Color32::from_rgb(232, 226, 224),
    );

    action
}

/// Draws the full Classic DOOM in-game HUD: centered animated 1st-person weapon viewmodel
/// (4 distinct weapons + muzzle flash), beveled steel bottom status bar with reactive Steve
/// face portrait, crosshair + hitmarker, damage/pickup screen flashes, Cyber-Warden boss bar,
/// and Creeper fuse alert.
pub fn draw_doom_hud_and_weapon_overlay(ui: &mut Ui, rect: Rect, engine: &DoomFpsEngine) {
    paint_doom_hud_and_weapon(ui.painter(), rect, engine);
}

/// Painter-only entry point for [`draw_doom_hud_and_weapon_overlay`].
pub fn paint_doom_hud_and_weapon(painter: &Painter, rect: Rect, engine: &DoomFpsEngine) {
    let painter = painter.with_clip_rect(rect);

    // 0. Screen-edge hurt / pickup / BFG flashes
    if engine.hurt_flash > 0.01 {
        let alpha = (engine.hurt_flash.clamp(0.0, 1.0) * 145.0).round() as u8;
        painter.rect_stroke(
            rect.shrink(4.0),
            CornerRadius::ZERO,
            Stroke::new(14.0, Color32::from_rgba_unmultiplied(240, 22, 32, alpha)),
            StrokeKind::Inside,
        );
    }
    if engine.pickup_flash > 0.01 {
        let alpha = (engine.pickup_flash.clamp(0.0, 1.0) * 105.0).round() as u8;
        painter.rect_stroke(
            rect.shrink(3.0),
            CornerRadius::ZERO,
            Stroke::new(10.0, Color32::from_rgba_unmultiplied(255, 214, 72, alpha)),
            StrokeKind::Inside,
        );
    }
    if engine.bfg_flash > 0.01 {
        let alpha = (engine.bfg_flash.clamp(0.0, 1.0) * 90.0).round() as u8;
        painter.rect_filled(
            rect,
            CornerRadius::ZERO,
            Color32::from_rgba_unmultiplied(40, 236, 178, alpha),
        );
    }

    // Reserve classic DOOM bottom status bar height
    let bar_h = (rect.height() * 0.115).clamp(66.0, 84.0);
    let bar_rect = Rect::from_min_max(
        Pos2::new(rect.left(), rect.bottom() - bar_h),
        rect.max,
    );
    let view_rect = Rect::from_min_max(rect.min, Pos2::new(rect.right(), bar_rect.top()));

    // 1. Centered First-Person Classic DOOM Weapon Viewmodel (clipped cleanly above status bar)
    draw_first_person_weapon(&painter.with_clip_rect(view_rect), view_rect, engine);

    // 2. Crisp Center Crosshair + Hitmarker X
    let aim_center = view_rect.center();
    let spread_px = 5.0 + engine.weapon_recoil * 6.0;
    let tick_len = 6.5;
    let cross_shadow = Stroke::new(3.0, Color32::from_black_alpha(190));
    let cross_main = Stroke::new(1.6, Color32::from_rgba_unmultiplied(240, 250, 255, 220));
    for (dx, dy) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
        let a = aim_center + Vec2::new(dx * spread_px, dy * spread_px);
        let b = aim_center + Vec2::new(dx * (spread_px + tick_len), dy * (spread_px + tick_len));
        painter.line_segment([a, b], cross_shadow);
        painter.line_segment([a, b], cross_main);
    }
    painter.circle_filled(aim_center, 1.6, DOOM_AMBER);

    if engine.hitmarker_timer > 0.01 {
        let hm_alpha = ((engine.hitmarker_timer / 0.18).clamp(0.0, 1.0) * 255.0) as u8;
        let hm_stroke = Stroke::new(2.2, Color32::from_rgba_unmultiplied(255, 48, 52, hm_alpha));
        for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
            painter.line_segment(
                [
                    aim_center + Vec2::new(sx * 4.5, sy * 4.5),
                    aim_center + Vec2::new(sx * 11.0, sy * 11.0),
                ],
                hm_stroke,
            );
        }
    }

    // 3. Top-Center CYBER-WARDEN Boss Bar / Room Badge / Creeper Fuse Alert / Status Toast
    let mut top_cursor_y = rect.top() + 14.0;
    if let Some(boss) = engine.active_boss() {
        let bw = (rect.width() * 0.44).clamp(280.0, 480.0);
        let bh = 42.0;
        let brect = Rect::from_min_size(
            Pos2::new(rect.center().x - bw * 0.5, top_cursor_y),
            Vec2::new(bw, bh),
        );
        painter.rect_filled(
            brect,
            CornerRadius::same(7),
            Color32::from_rgba_unmultiplied(12, 16, 24, 224),
        );
        painter.rect_stroke(
            brect,
            CornerRadius::same(7),
            Stroke::new(1.8, DOOM_CYAN),
            StrokeKind::Inside,
        );
        painter.text(
            Pos2::new(brect.left() + 10.0, brect.top() + 7.0),
            Align2::LEFT_TOP,
            "CYBER-WARDEN • DEEP DARK BOSS",
            FontId::monospace(10.5),
            DOOM_CYAN,
        );
        painter.text(
            Pos2::new(brect.right() - 10.0, brect.top() + 7.0),
            Align2::RIGHT_TOP,
            format!("{:.0} / {:.0}", boss.hp.max(0.0), boss.max_hp),
            FontId::monospace(10.5),
            Color32::WHITE,
        );
        let track = Rect::from_min_size(
            Pos2::new(brect.left() + 10.0, brect.bottom() - 15.0),
            Vec2::new(bw - 20.0, 9.0),
        );
        painter.rect_filled(track, CornerRadius::same(4), Color32::from_rgb(26, 20, 32));
        let hp_ratio = (boss.hp / boss.max_hp.max(1.0)).clamp(0.0, 1.0);
        if hp_ratio > 0.005 {
            painter.rect_filled(
                Rect::from_min_size(
                    track.min,
                    Vec2::new((track.width() * hp_ratio).max(5.0), track.height()),
                ),
                CornerRadius::same(4),
                if hp_ratio < 0.3 {
                    DOOM_CRIMSON
                } else {
                    DOOM_CYAN
                },
            );
        }
        top_cursor_y = brect.bottom() + 8.0;
    } else {
        // Compact room & objective pill top-left
        let room_pill = Rect::from_min_size(
            Pos2::new(rect.left() + 14.0, rect.top() + 12.0),
            Vec2::new(230.0, 26.0),
        );
        painter.rect_filled(
            room_pill,
            CornerRadius::same(6),
            Color32::from_rgba_unmultiplied(14, 16, 22, 188),
        );
        painter.rect_stroke(
            room_pill,
            CornerRadius::same(6),
            Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 186, 46, 110)),
            StrokeKind::Inside,
        );
        painter.text(
            room_pill.center(),
            Align2::CENTER_CENTER,
            format!("E1M1 • {}", engine.current_room_name()),
            FontId::monospace(10.5),
            DOOM_AMBER,
        );
    }

    if engine.any_creeper_fusing() {
        let pulse = ((engine.elapsed_s * 18.0).sin() * 0.5 + 0.5).clamp(0.0, 1.0);
        let cw = 300.0f32.min(rect.width() - 32.0);
        let crect = Rect::from_min_size(
            Pos2::new(rect.center().x - cw * 0.5, top_cursor_y),
            Vec2::new(cw, 28.0),
        );
        painter.rect_filled(
            crect,
            CornerRadius::same(6),
            Color32::from_rgba_unmultiplied(48, 12, 12, (205.0 + 45.0 * pulse) as u8),
        );
        painter.rect_stroke(
            crect,
            CornerRadius::same(6),
            Stroke::new(1.8, DOOM_EMERALD),
            StrokeKind::Inside,
        );
        painter.text(
            crect.center(),
            Align2::CENTER_CENTER,
            "! CREEPER HISSING — SHOOT OR BACK OFF !",
            FontId::monospace(11.0),
            Color32::from_rgb(220, 255, 168),
        );
        top_cursor_y = crect.bottom() + 6.0;
    }

    if let Some((ref msg, ttl)) = engine.status_banner {
        let fade = (ttl * 1.4).clamp(0.0, 1.0);
        let bw = (msg.len() as f32 * 8.2 + 28.0).clamp(200.0, rect.width() - 32.0);
        let trect = Rect::from_min_size(
            Pos2::new(rect.center().x - bw * 0.5, top_cursor_y),
            Vec2::new(bw, 26.0),
        );
        painter.rect_filled(
            trect,
            CornerRadius::same(6),
            Color32::from_rgba_unmultiplied(16, 14, 20, (210.0 * fade) as u8),
        );
        painter.rect_stroke(
            trect,
            CornerRadius::same(6),
            Stroke::new(
                1.2,
                Color32::from_rgba_unmultiplied(255, 186, 46, (215.0 * fade) as u8),
            ),
            StrokeKind::Inside,
        );
        painter.text(
            trect.center(),
            Align2::CENTER_CENTER,
            msg,
            FontId::monospace(11.5),
            Color32::from_rgba_unmultiplied(255, 232, 138, (255.0 * fade) as u8),
        );
    }

    // 4. Classic DOOM Beveled Steel Bottom Status Bar
    draw_doom_status_bar(&painter, bar_rect, engine);
}

fn draw_first_person_weapon(painter: &Painter, view_rect: Rect, engine: &DoomFpsEngine) {
    let scale = (view_rect.height() / 560.0).clamp(0.65, 1.35);
    let bob_x = engine.walk_bob_phase.cos() * 14.0 * engine.walk_bob_amp * scale;
    let bob_y = (engine.walk_bob_phase * 2.0).sin().abs() * 11.0 * engine.walk_bob_amp * scale;
    let recoil_y = engine.weapon_recoil * 26.0 * scale;
    let switch_y = engine.weapon_switch_anim * 135.0 * scale;

    let base = Pos2::new(
        view_rect.center().x + bob_x,
        view_rect.bottom() + bob_y + recoil_y + switch_y,
    );

    // Muzzle flash behind weapon tip when firing
    if engine.muzzle_flash_timer > 0.005 {
        let flash_alpha = (engine.muzzle_flash_timer * 7.5).clamp(0.25, 1.0);
        let flash_pos = match engine.active_weapon {
            DoomWeaponKind::ChainsawAxe => base + Vec2::new(26.0 * scale, -148.0 * scale),
            DoomWeaponKind::CombatShotgun => base + Vec2::new(0.0, -172.0 * scale),
            DoomWeaponKind::SculkPlasma => base + Vec2::new(0.0, -156.0 * scale),
            DoomWeaponKind::BfgWardenBuster => base + Vec2::new(0.0, -148.0 * scale),
        };
        let (outer_col, inner_col, radius) = match engine.active_weapon {
            DoomWeaponKind::ChainsawAxe => (
                Color32::from_rgba_unmultiplied(120, 240, 255, (180.0 * flash_alpha) as u8),
                Color32::from_rgba_unmultiplied(255, 255, 255, (220.0 * flash_alpha) as u8),
                26.0 * scale,
            ),
            DoomWeaponKind::CombatShotgun => (
                Color32::from_rgba_unmultiplied(255, 124, 24, (225.0 * flash_alpha) as u8),
                Color32::from_rgba_unmultiplied(255, 248, 178, (250.0 * flash_alpha) as u8),
                52.0 * scale,
            ),
            DoomWeaponKind::SculkPlasma => (
                Color32::from_rgba_unmultiplied(24, 214, 255, (215.0 * flash_alpha) as u8),
                Color32::from_rgba_unmultiplied(210, 255, 255, (250.0 * flash_alpha) as u8),
                38.0 * scale,
            ),
            DoomWeaponKind::BfgWardenBuster => (
                Color32::from_rgba_unmultiplied(46, 246, 152, (235.0 * flash_alpha) as u8),
                Color32::from_rgba_unmultiplied(228, 255, 242, (255.0 * flash_alpha) as u8),
                74.0 * scale,
            ),
        };
        // 8-point fiery starburst polygon
        let mut pts = Vec::with_capacity(16);
        for i in 0..16 {
            let ang = (i as f32) * std::f32::consts::TAU / 16.0;
            let rad = if i % 2 == 0 { radius } else { radius * 0.44 };
            pts.push(flash_pos + Vec2::new(ang.cos() * rad, ang.sin() * rad));
        }
        painter.add(Shape::convex_polygon(pts, outer_col, Stroke::NONE));
        painter.circle_filled(flash_pos, radius * 0.46, inner_col);
    }

    match engine.active_weapon {
        DoomWeaponKind::ChainsawAxe => draw_weapon_chainsaw(painter, base, scale, engine),
        DoomWeaponKind::CombatShotgun => draw_weapon_shotgun(painter, base, scale, engine),
        DoomWeaponKind::SculkPlasma => draw_weapon_plasma(painter, base, scale, engine),
        DoomWeaponKind::BfgWardenBuster => draw_weapon_bfg(painter, base, scale, engine),
    }
}

fn draw_weapon_chainsaw(painter: &Painter, base: Pos2, s: f32, engine: &DoomFpsEngine) {
    let buzz = if engine.muzzle_flash_timer > 0.0 {
        (engine.elapsed_s * 90.0).sin() * 4.0 * s
    } else {
        (engine.elapsed_s * 24.0).sin() * 1.1 * s
    };
    let b = base + Vec2::new(buzz, 0.0);

    // Angled Diamond Chainsaw Blade bar
    let blade_poly = vec![
        b + Vec2::new(-10.0 * s, -68.0 * s),
        b + Vec2::new(28.0 * s, -172.0 * s),
        b + Vec2::new(56.0 * s, -162.0 * s),
        b + Vec2::new(24.0 * s, -62.0 * s),
    ];
    painter.add(Shape::convex_polygon(
        blade_poly,
        Color32::from_rgb(56, 214, 232),
        Stroke::new(2.0, Color32::from_rgb(16, 62, 74)),
    ));
    // Inner metallic guide rail
    let inner_poly = vec![
        b + Vec2::new(0.0, -76.0 * s),
        b + Vec2::new(31.0 * s, -158.0 * s),
        b + Vec2::new(45.0 * s, -152.0 * s),
        b + Vec2::new(15.0 * s, -72.0 * s),
    ];
    painter.add(Shape::convex_polygon(
        inner_poly,
        Color32::from_rgb(44, 52, 64),
        Stroke::NONE,
    ));
    // Animated moving metallic saw teeth
    let teeth_phase = (engine.elapsed_s * if engine.muzzle_flash_timer > 0.0 { 22.0 } else { 6.0 }) % 1.0;
    for i in 0..6 {
        let t = ((i as f32 + teeth_phase) / 6.0).clamp(0.05, 0.95);
        let lp = (b + Vec2::new(-10.0 * s, -68.0 * s)).lerp(b + Vec2::new(28.0 * s, -172.0 * s), t);
        let rp = (b + Vec2::new(24.0 * s, -62.0 * s)).lerp(b + Vec2::new(56.0 * s, -162.0 * s), t);
        painter.circle_filled(lp, 3.6 * s, Color32::from_rgb(218, 248, 255));
        painter.circle_filled(rp, 3.6 * s, Color32::from_rgb(218, 248, 255));
    }
    // Redstone motor body
    let body = Rect::from_min_max(
        b + Vec2::new(-52.0 * s, -84.0 * s),
        b + Vec2::new(48.0 * s, 12.0 * s),
    );
    painter.rect_filled(body, CornerRadius::same(10), Color32::from_rgb(154, 30, 32));
    painter.rect_stroke(body, CornerRadius::same(10), Stroke::new(2.2, STEEL_DARK), StrokeKind::Inside);
    // Top handle & iron vents
    painter.rect_filled(
        Rect::from_min_max(b + Vec2::new(-40.0 * s, -98.0 * s), b + Vec2::new(30.0 * s, -82.0 * s)),
        CornerRadius::same(4),
        STEEL_MID,
    );
    for i in 0..3 {
        let vy = -66.0 * s + i as f32 * 14.0 * s;
        painter.rect_filled(
            Rect::from_min_max(b + Vec2::new(-38.0 * s, vy), b + Vec2::new(14.0 * s, vy + 7.0 * s)),
            CornerRadius::same(2),
            STEEL_DARK,
        );
    }
}

fn draw_weapon_shotgun(painter: &Painter, base: Pos2, s: f32, engine: &DoomFpsEngine) {
    // Twin dark steel barrels converging cleanly toward crosshair center
    let left_barrel = vec![
        base + Vec2::new(-32.0 * s, -18.0 * s),
        base + Vec2::new(-18.0 * s, -168.0 * s),
        base + Vec2::new(-2.0 * s, -168.0 * s),
        base + Vec2::new(-2.0 * s, -18.0 * s),
    ];
    let right_barrel = vec![
        base + Vec2::new(2.0 * s, -18.0 * s),
        base + Vec2::new(2.0 * s, -168.0 * s),
        base + Vec2::new(18.0 * s, -168.0 * s),
        base + Vec2::new(32.0 * s, -18.0 * s),
    ];
    let barrel_fill = Color32::from_rgb(66, 72, 82);
    let barrel_stroke = Stroke::new(2.0, Color32::from_rgb(20, 22, 28));
    painter.add(Shape::convex_polygon(left_barrel, barrel_fill, barrel_stroke));
    painter.add(Shape::convex_polygon(right_barrel, barrel_fill, barrel_stroke));

    // Metallic specular highlight ribs along barrels
    painter.line_segment(
        [base + Vec2::new(-11.0 * s, -162.0 * s), base + Vec2::new(-19.0 * s, -24.0 * s)],
        Stroke::new(3.0 * s, STEEL_LIGHT),
    );
    painter.line_segment(
        [base + Vec2::new(11.0 * s, -162.0 * s), base + Vec2::new(19.0 * s, -24.0 * s)],
        Stroke::new(3.0 * s, STEEL_LIGHT),
    );

    // Glowing Redstone iron-sight bead at muzzle tip
    painter.circle_filled(base + Vec2::new(0.0, -166.0 * s), 4.2 * s, DOOM_CRIMSON);
    painter.circle_filled(base + Vec2::new(0.0, -166.0 * s), 2.0 * s, DOOM_AMBER);

    // Ribbed tactical pump forend (slides down visibly during pump reload cooldown)
    let pump_slide = if engine.weapon_cooldown > 0.15 {
        ((engine.weapon_cooldown - 0.15) * 42.0).sin().abs() * 24.0 * s
    } else {
        0.0
    };
    let forend = Rect::from_min_max(
        base + Vec2::new(-38.0 * s, -108.0 * s + pump_slide),
        base + Vec2::new(38.0 * s, -48.0 * s + pump_slide),
    );
    painter.rect_filled(forend, CornerRadius::same(6), Color32::from_rgb(104, 62, 34));
    painter.rect_stroke(forend, CornerRadius::same(6), Stroke::new(2.0, Color32::from_rgb(42, 24, 14)), StrokeKind::Inside);
    for i in 0..4 {
        let ry = forend.top() + (10.0 + i as f32 * 12.0) * s;
        painter.line_segment(
            [Pos2::new(forend.left() + 6.0 * s, ry), Pos2::new(forend.right() - 6.0 * s, ry)],
            Stroke::new(2.0, Color32::from_rgb(64, 36, 18)),
        );
    }

    // Heavy receiver & dark oak stock at bottom
    let receiver = Rect::from_min_max(
        base + Vec2::new(-46.0 * s, -52.0 * s),
        base + Vec2::new(46.0 * s, 16.0 * s),
    );
    painter.rect_filled(receiver, CornerRadius::same(8), STEEL_DARK);
    painter.rect_stroke(receiver, CornerRadius::same(8), Stroke::new(2.0, STEEL_MID), StrokeKind::Inside);
    // Redstone charge core inlay on receiver
    painter.rect_filled(
        Rect::from_center_size(base + Vec2::new(0.0, -24.0 * s), Vec2::new(26.0 * s, 8.0 * s)),
        CornerRadius::same(3),
        DOOM_CRIMSON,
    );
}

fn draw_weapon_plasma(painter: &Painter, base: Pos2, s: f32, engine: &DoomFpsEngine) {
    let pulse = ((engine.elapsed_s * 7.5).sin() * 0.5 + 0.5).clamp(0.0, 1.0);
    // Sleek obsidian/deepslate twin-rail chassis
    let chassis = vec![
        base + Vec2::new(-58.0 * s, 14.0 * s),
        base + Vec2::new(-32.0 * s, -152.0 * s),
        base + Vec2::new(32.0 * s, -152.0 * s),
        base + Vec2::new(58.0 * s, 14.0 * s),
    ];
    painter.add(Shape::convex_polygon(
        chassis,
        Color32::from_rgb(28, 34, 46),
        Stroke::new(2.2, Color32::from_rgb(12, 16, 24)),
    ));

    // Glowing cyan Sculk accelerator coils
    let coil_col = Color32::from_rgb(
        (24.0 + 38.0 * pulse) as u8,
        (210.0 + 40.0 * pulse) as u8,
        255,
    );
    for i in 0..4 {
        let y = -132.0 * s + i as f32 * 24.0 * s;
        let hw = (22.0 + i as f32 * 5.0) * s;
        painter.rect_filled(
            Rect::from_min_max(
                base + Vec2::new(-hw, y),
                base + Vec2::new(hw, y + 10.0 * s),
            ),
            CornerRadius::same(4),
            coil_col,
        );
    }

    // Twin protruding muzzle forks
    for sx in [-1.0f32, 1.0] {
        painter.rect_filled(
            Rect::from_min_max(
                base + Vec2::new((sx * 20.0 - 7.0) * s, -170.0 * s),
                base + Vec2::new((sx * 20.0 + 7.0) * s, -138.0 * s),
            ),
            CornerRadius::same(3),
            STEEL_MID,
        );
    }
    // Glowing core emitter between forks
    painter.circle_filled(base + Vec2::new(0.0, -152.0 * s), 9.0 * s, DOOM_CYAN);
    painter.circle_filled(base + Vec2::new(0.0, -152.0 * s), 4.5 * s, Color32::WHITE);
}

fn draw_weapon_bfg(painter: &Painter, base: Pos2, s: f32, engine: &DoomFpsEngine) {
    let pulse = ((engine.elapsed_s * 6.0).sin() * 0.5 + 0.5).clamp(0.0, 1.0);
    // Massive chunky Netherite BFG-9000 cannon housing
    let hull = vec![
        base + Vec2::new(-118.0 * s, 18.0 * s),
        base + Vec2::new(-86.0 * s, -124.0 * s),
        base + Vec2::new(-44.0 * s, -152.0 * s),
        base + Vec2::new(44.0 * s, -152.0 * s),
        base + Vec2::new(86.0 * s, -124.0 * s),
        base + Vec2::new(118.0 * s, 18.0 * s),
    ];
    painter.add(Shape::convex_polygon(
        hull,
        Color32::from_rgb(44, 40, 48),
        Stroke::new(2.8, Color32::from_rgb(18, 16, 22)),
    ));
    // Armored gilded blackstone upper cowl
    painter.rect_filled(
        Rect::from_min_max(base + Vec2::new(-64.0 * s, -142.0 * s), base + Vec2::new(64.0 * s, -96.0 * s)),
        CornerRadius::same(8),
        Color32::from_rgb(68, 62, 74),
    );
    painter.rect_stroke(
        Rect::from_min_max(base + Vec2::new(-64.0 * s, -142.0 * s), base + Vec2::new(64.0 * s, -96.0 * s)),
        CornerRadius::same(8),
        Stroke::new(2.0, Color32::from_rgb(206, 158, 52)),
        StrokeKind::Inside,
    );
    // Side radiator cooling grilles
    for sx in [-1.0f32, 1.0] {
        for row in 0..3 {
            let y = (-84.0 + row as f32 * 22.0) * s;
            let x0 = if sx < 0.0 { -96.0 * s } else { 52.0 * s };
            let x1 = if sx < 0.0 { -52.0 * s } else { 96.0 * s };
            painter.rect_filled(
                Rect::from_min_max(base + Vec2::new(x0, y), base + Vec2::new(x1, y + 11.0 * s)),
                CornerRadius::same(3),
                STEEL_DARK,
            );
        }
    }
    // Huge pulsing emerald-cyan plasma core chamber!
    let core_center = base + Vec2::new(0.0, -58.0 * s);
    painter.circle_filled(core_center, 36.0 * s, Color32::from_rgb(12, 34, 28));
    painter.circle_stroke(core_center, 36.0 * s, Stroke::new(2.5, DOOM_CYAN));
    painter.circle_filled(
        core_center,
        (24.0 + 5.0 * pulse) * s,
        Color32::from_rgb(38, 236, 146),
    );
    painter.circle_filled(
        core_center,
        (13.0 + 3.0 * pulse) * s,
        Color32::from_rgb(212, 255, 240),
    );
}

fn draw_doom_status_bar(painter: &Painter, bar: Rect, engine: &DoomFpsEngine) {
    // Heavy dark brushed iron/stone beveled status chassis
    painter.rect_filled(bar, CornerRadius::ZERO, Color32::from_rgb(38, 40, 46));
    painter.line_segment(
        [bar.left_top(), bar.right_top()],
        Stroke::new(2.5, STEEL_LIGHT),
    );
    painter.line_segment(
        [bar.left_top() + Vec2::new(0.0, 2.5), bar.right_top() + Vec2::new(0.0, 2.5)],
        Stroke::new(2.0, Color32::from_rgb(18, 19, 22)),
    );

    let pad = 6.0;
    let inner = bar.shrink(pad);
    let w = inner.width();
    let h = inner.height();

    // 6 classic DOOM compartments: AMMO | HEALTH | STEVE FACE | ARMOR | ARMS 1-4 | KILLS+KEY
    let face_w = (h * 0.96).clamp(56.0, 76.0);
    let rem_w = (w - face_w - pad * 5.0).max(160.0);
    let seg_w = rem_w / 5.0;

    let mut x = inner.left();
    let ammo_rect = Rect::from_min_size(Pos2::new(x, inner.top()), Vec2::new(seg_w, h));
    x += seg_w + pad;
    let health_rect = Rect::from_min_size(Pos2::new(x, inner.top()), Vec2::new(seg_w, h));
    x += seg_w + pad;
    let face_rect = Rect::from_min_size(Pos2::new(x, inner.top()), Vec2::new(face_w, h));
    x += face_w + pad;
    let armor_rect = Rect::from_min_size(Pos2::new(x, inner.top()), Vec2::new(seg_w, h));
    x += seg_w + pad;
    let arms_rect = Rect::from_min_size(Pos2::new(x, inner.top()), Vec2::new(seg_w, h));
    x += seg_w + pad;
    let stats_rect = Rect::from_min_size(Pos2::new(x, inner.top()), Vec2::new(seg_w, h));

    // 1. AMMO
    draw_led_slot(
        painter,
        ammo_rect,
        engine.active_weapon.short_label(),
        &engine.active_ammo_display(),
        DOOM_AMBER,
    );

    // 2. HEALTH %
    let hp_col = if engine.health < 35 {
        DOOM_CRIMSON
    } else {
        Color32::from_rgb(255, 76, 72)
    };
    draw_led_slot(
        painter,
        health_rect,
        "HEALTH",
        &format!("{}%", engine.health),
        hp_col,
    );

    // 3. CENTER REACTIVE STEVE FACE PORTRAIT
    draw_reactive_steve_face(painter, face_rect, engine);

    // 4. ARMOR %
    draw_led_slot(
        painter,
        armor_rect,
        "ARMOR",
        &format!("{}%", engine.armor),
        DOOM_CYAN,
    );

    // 5. ARMS [1][2][3][4]
    draw_recessed_box(painter, arms_rect);
    painter.text(
        Pos2::new(arms_rect.center().x, arms_rect.bottom() - 8.0),
        Align2::CENTER_BOTTOM,
        "ARMS",
        FontId::monospace(9.5),
        STEEL_LIGHT,
    );
    let cell_w = ((arms_rect.width() - 16.0) / 4.0).max(14.0);
    let cell_h = (arms_rect.height() - 26.0).max(18.0);
    for (i, weapon) in DoomWeaponKind::ALL.iter().enumerate() {
        let owned = engine.has_weapon(*weapon);
        let active = engine.active_weapon == *weapon;
        let crect = Rect::from_min_size(
            Pos2::new(
                arms_rect.left() + 5.0 + i as f32 * (cell_w + 2.0),
                arms_rect.top() + 5.0,
            ),
            Vec2::new(cell_w, cell_h),
        );
        painter.rect_filled(
            crect,
            CornerRadius::same(3),
            if active {
                Color32::from_rgb(104, 62, 16)
            } else if owned {
                Color32::from_rgb(42, 40, 36)
            } else {
                Color32::from_rgb(20, 22, 26)
            },
        );
        painter.rect_stroke(
            crect,
            CornerRadius::same(3),
            Stroke::new(
                if active { 1.6 } else { 1.0 },
                if active {
                    DOOM_GOLD
                } else if owned {
                    DOOM_AMBER
                } else {
                    STEEL_MID
                },
            ),
            StrokeKind::Inside,
        );
        painter.text(
            crect.center(),
            Align2::CENTER_CENTER,
            format!("{}", weapon.slot()),
            FontId::monospace(14.0),
            if active {
                DOOM_GOLD
            } else if owned {
                DOOM_AMBER
            } else {
                Color32::from_rgb(84, 88, 96)
            },
        );
    }

    // 6. KILLS X/Y + RED KEYCARD SLOT
    draw_recessed_box(painter, stats_rect);
    painter.text(
        Pos2::new(stats_rect.left() + 8.0, stats_rect.top() + 7.0),
        Align2::LEFT_TOP,
        "KILLS",
        FontId::monospace(9.5),
        STEEL_LIGHT,
    );
    painter.text(
        Pos2::new(stats_rect.right() - 8.0, stats_rect.top() + 5.0),
        Align2::RIGHT_TOP,
        format!("{}/{}", engine.kills, engine.total_enemies()),
        FontId::monospace(14.5),
        DOOM_EMERALD,
    );
    // Keycard visual slot along bottom of compartment
    let key_rect = Rect::from_min_max(
        Pos2::new(stats_rect.left() + 7.0, stats_rect.bottom() - 24.0),
        Pos2::new(stats_rect.right() - 7.0, stats_rect.bottom() - 6.0),
    );
    painter.rect_filled(
        key_rect,
        CornerRadius::same(3),
        if engine.has_red_keycard {
            DOOM_CRIMSON
        } else {
            Color32::from_rgb(24, 22, 26)
        },
    );
    painter.rect_stroke(
        key_rect,
        CornerRadius::same(3),
        Stroke::new(
            1.2,
            if engine.has_red_keycard {
                DOOM_GOLD
            } else {
                Color32::from_rgb(92, 46, 48)
            },
        ),
        StrokeKind::Inside,
    );
    painter.text(
        key_rect.center(),
        Align2::CENTER_CENTER,
        if engine.has_red_keycard {
            "RED KEY OK"
        } else {
            "NO KEYCARD"
        },
        FontId::monospace(9.5),
        if engine.has_red_keycard {
            Color32::WHITE
        } else {
            Color32::from_rgb(132, 94, 96)
        },
    );
}

fn draw_recessed_box(painter: &Painter, r: Rect) {
    painter.rect_filled(r, CornerRadius::same(4), Color32::from_rgb(18, 20, 24));
    painter.rect_stroke(
        r,
        CornerRadius::same(4),
        Stroke::new(1.3, STEEL_MID),
        StrokeKind::Inside,
    );
}

fn draw_led_slot(painter: &Painter, r: Rect, label: &str, value: &str, col: Color32) {
    draw_recessed_box(painter, r);
    let val_size = (r.height() * 0.40).clamp(16.0, 26.0);
    painter.text(
        Pos2::new(r.center().x, r.top() + r.height() * 0.38),
        Align2::CENTER_CENTER,
        value,
        FontId::monospace(val_size),
        col,
    );
    painter.text(
        Pos2::new(r.center().x, r.bottom() - 7.0),
        Align2::CENTER_BOTTOM,
        label,
        FontId::monospace(9.5),
        STEEL_LIGHT,
    );
}

/// Draws the classic DOOM centered reactive pixel-styled Minecraft Steve face portrait!
fn draw_reactive_steve_face(painter: &Painter, frame: Rect, engine: &DoomFpsEngine) {
    draw_recessed_box(painter, frame);
    let head = frame.shrink(6.0);
    let side = head.width().min(head.height());
    let face = Rect::from_center_size(head.center(), Vec2::splat(side));
    let u = side / 8.0; // Authentic 8x8 Steve head pixel grid!

    let px = |gx: f32, gy: f32, gw: f32, gh: f32, col: Color32| {
        painter.rect_filled(
            Rect::from_min_size(
                Pos2::new(face.left() + gx * u, face.top() + gy * u),
                Vec2::new(gw * u, gh * u),
            ),
            CornerRadius::ZERO,
            col,
        );
    };

    let skin = Color32::from_rgb(198, 150, 114);
    let hair = Color32::from_rgb(68, 44, 24);
    let nose = Color32::from_rgb(154, 108, 78);
    let beard = Color32::from_rgb(92, 58, 34);
    let iris = Color32::from_rgb(76, 66, 168);

    // Base skin
    px(0.0, 0.0, 8.0, 8.0, skin);
    // Steve's iconic hair cap + sideburns
    px(0.0, 0.0, 8.0, 2.0, hair);
    px(0.0, 2.0, 1.0, 1.0, hair);
    px(7.0, 2.0, 1.0, 1.0, hair);

    // Nose
    px(3.0, 4.0, 2.0, 1.0, nose);

    // Reactive expressions!
    let dead = engine.phase == DoomPhase::Dead || engine.health <= 0;
    let battered = engine.health < 40;
    let firing = engine.muzzle_flash_timer > 0.0 || engine.weapon_recoil > 0.35;
    let grinning = engine.face_grin_timer > 0.0 && !dead;

    if dead {
        // Knocked-out X-eyes
        for ex in [1.5f32, 5.5] {
            let c = Pos2::new(face.left() + ex * u, face.top() + 3.5 * u);
            let r = u * 0.7;
            painter.line_segment([c - Vec2::splat(r), c + Vec2::splat(r)], Stroke::new(2.0, DOOM_CRIMSON));
            painter.line_segment(
                [c + Vec2::new(-r, r), c + Vec2::new(r, -r)],
                Stroke::new(2.0, DOOM_CRIMSON),
            );
        }
        px(2.5, 6.0, 3.0, 1.0, Color32::from_rgb(48, 22, 22));
    } else {
        // Eyes glancing left / center / right
        let pupil_shift = match engine.face_look_dir {
            -1 => 0.0,
            1 => 1.0,
            _ => 0.5,
        };
        px(1.0, 3.0, 2.0, 1.0, Color32::WHITE);
        px(5.0, 3.0, 2.0, 1.0, Color32::WHITE);
        px(1.0 + pupil_shift, 3.0, 1.0, 1.0, iris);
        px(5.0 + pupil_shift, 3.0, 1.0, 1.0, iris);

        // Furrowed intense brows when firing or battered
        if firing || battered {
            px(1.0, 2.2, 2.0, 0.55, hair);
            px(5.0, 2.2, 2.0, 0.55, hair);
        }

        // Mouth: wide victorious grin vs clenched firing grit vs stoic goatee
        if grinning {
            px(2.0, 5.5, 4.0, 1.4, Color32::WHITE);
            px(2.0, 6.8, 4.0, 0.6, beard);
        } else if firing {
            px(2.2, 5.6, 3.6, 1.1, Color32::from_rgb(245, 240, 232));
            px(2.2, 6.1, 3.6, 0.25, Color32::from_rgb(56, 34, 24));
        } else {
            px(2.0, 5.5, 1.0, 1.5, beard);
            px(5.0, 5.5, 1.0, 1.5, beard);
            px(3.0, 6.0, 2.0, 1.0, beard);
        }

        // Visibly scuffed & bandaged when HP < 40%
        if battered {
            px(5.4, 1.6, 1.8, 0.8, Color32::from_rgb(232, 226, 212)); // forehead bandage
            px(1.2, 4.8, 1.0, 0.6, DOOM_CRIMSON); // cheek scrape
            px(5.8, 4.6, 0.9, 0.9, DOOM_CRIMSON); // scuff
        }
    }
}

/// Draws the end-of-run summary overlay for both [`DoomPhase::Victory`] and [`DoomPhase::Dead`].
pub fn draw_doom_end_overlay(
    ui: &mut Ui,
    rect: Rect,
    engine: &DoomFpsEngine,
) -> Option<DoomEndAction> {
    let painter = ui.painter().with_clip_rect(rect);
    let victory = engine.phase == DoomPhase::Victory;
    let accent = if victory { DOOM_EMERALD } else { DOOM_CRIMSON };
    let header_bg = if victory {
        Color32::from_rgb(14, 64, 38)
    } else {
        DOOM_CRIMSON_DARK
    };

    painter.rect_filled(
        rect,
        CornerRadius::ZERO,
        if victory {
            Color32::from_rgba_unmultiplied(6, 18, 14, 180)
        } else {
            Color32::from_rgba_unmultiplied(24, 6, 8, 186)
        },
    );

    let card_w = (rect.width() * 0.54).clamp(340.0, 480.0);
    let card_h = 330.0;
    let card_rect = Rect::from_center_size(rect.center(), Vec2::new(card_w, card_h));

    painter.rect_filled(
        card_rect,
        CornerRadius::same(14),
        Color32::from_rgba_unmultiplied(16, 16, 22, 240),
    );
    painter.rect_stroke(
        card_rect,
        CornerRadius::same(14),
        Stroke::new(2.2, accent),
        StrokeKind::Inside,
    );

    let header_rect = Rect::from_min_size(card_rect.min, Vec2::new(card_w, 68.0));
    painter.rect_filled(
        header_rect,
        CornerRadius {
            nw: 14,
            ne: 14,
            sw: 0,
            se: 0,
        },
        header_bg,
    );
    painter.text(
        Pos2::new(header_rect.center().x, header_rect.top() + 26.0),
        Align2::CENTER_CENTER,
        if victory {
            "E1M1 SCULK HANGAR CLEARED!"
        } else {
            "YOU WERE SLAYED"
        },
        FontId::monospace(20.0),
        Color32::WHITE,
    );
    painter.text(
        Pos2::new(header_rect.center().x, header_rect.top() + 50.0),
        Align2::CENTER_CENTER,
        if victory {
            "CYBER-WARDEN VANQUISHED • EXIT PORTAL REACHED"
        } else {
            "THE DEEP DARK FACILITY CLAIMED ANOTHER MARINE"
        },
        FontId::monospace(10.0),
        if victory { DOOM_GOLD } else { Color32::from_rgb(255, 148, 148) },
    );

    // 2x2 Classic DOOM intermission stats grid
    let pad = 18.0;
    let gap = 10.0;
    let cell_w = (card_w - pad * 2.0 - gap) * 0.5;
    let cell_h = 56.0;
    let grid_top = header_rect.bottom() + 16.0;

    let mins = (engine.elapsed_s / 60.0).floor() as u32;
    let secs = engine.elapsed_s % 60.0;
    let stats = [
        (
            "KILLS",
            format!("{} / {}", engine.kills, engine.total_enemies()),
            DOOM_EMERALD,
        ),
        (
            "ACCURACY / SHOTS",
            format!("{}% ({})", engine.accuracy_percent(), engine.shots_fired),
            DOOM_AMBER,
        ),
        (
            "PICKUPS",
            format!("{} / {}", engine.pickups_collected, engine.total_pickups()),
            DOOM_CYAN,
        ),
        ("TIME", format!("{mins:02}:{secs:04.1}"), DOOM_GOLD),
    ];

    for (idx, (label, val, col)) in stats.iter().enumerate() {
        let c = (idx % 2) as f32;
        let r = (idx / 2) as f32;
        let cell = Rect::from_min_size(
            Pos2::new(
                card_rect.left() + pad + c * (cell_w + gap),
                grid_top + r * (cell_h + gap),
            ),
            Vec2::new(cell_w, cell_h),
        );
        painter.rect_filled(cell, CornerRadius::same(8), Color32::from_rgb(24, 24, 32));
        painter.rect_stroke(cell, CornerRadius::same(8), Stroke::new(1.0, STEEL_MID), StrokeKind::Inside);
        painter.text(
            Pos2::new(cell.left() + 10.0, cell.top() + 8.0),
            Align2::LEFT_TOP,
            *label,
            FontId::monospace(9.5),
            STEEL_LIGHT,
        );
        painter.text(
            Pos2::new(cell.left() + 10.0, cell.bottom() - 10.0),
            Align2::LEFT_BOTTOM,
            val,
            FontId::monospace(17.5),
            *col,
        );
    }

    // Action buttons
    let mut action = None;
    let btn_w = card_w - pad * 2.0;
    let again_y = grid_top + cell_h * 2.0 + gap + 18.0;
    let again_rect = Rect::from_min_size(
        Pos2::new(card_rect.left() + pad, again_y),
        Vec2::new(btn_w, 42.0),
    );
    let again_resp = ui.interact(
        again_rect,
        ui.scope_id().with("doom_end_play_again"),
        Sense::click(),
    );
    let again_hov = again_resp.hovered();
    painter.rect_filled(
        again_rect,
        CornerRadius::same(8),
        if again_hov {
            if victory {
                Color32::from_rgb(76, 250, 146)
            } else {
                Color32::from_rgb(248, 62, 52)
            }
        } else {
            accent
        },
    );
    painter.rect_stroke(
        again_rect,
        CornerRadius::same(8),
        Stroke::new(1.6, if again_hov { DOOM_GOLD } else { Color32::WHITE }),
        StrokeKind::Inside,
    );
    painter.text(
        again_rect.center(),
        Align2::CENTER_CENTER,
        "PLAY AGAIN",
        FontId::monospace(17.5),
        if victory {
            Color32::from_rgb(10, 26, 16)
        } else {
            Color32::WHITE
        },
    );
    if again_resp.clicked() {
        action = Some(DoomEndAction::PlayAgain);
    }

    let ret_rect = Rect::from_min_size(
        Pos2::new(card_rect.left() + pad, again_rect.bottom() + 10.0),
        Vec2::new(btn_w, 34.0),
    );
    let ret_resp = ui.interact(
        ret_rect,
        ui.scope_id().with("doom_end_return_editor"),
        Sense::click(),
    );
    let ret_hov = ret_resp.hovered();
    painter.rect_filled(
        ret_rect,
        CornerRadius::same(8),
        if ret_hov {
            Color32::from_rgb(44, 38, 48)
        } else {
            Color32::from_rgb(26, 24, 32)
        },
    );
    painter.rect_stroke(
        ret_rect,
        CornerRadius::same(8),
        Stroke::new(1.1, if ret_hov { DOOM_AMBER } else { STEEL_MID }),
        StrokeKind::Inside,
    );
    painter.text(
        ret_rect.center(),
        Align2::CENTER_CENTER,
        "Return to Editor",
        FontId::proportional(13.5),
        if ret_hov {
            Color32::WHITE
        } else {
            Color32::from_rgb(212, 212, 222)
        },
    );
    if ret_resp.clicked() {
        action = Some(DoomEndAction::ReturnToEditor);
    }

    action
}
