//! Complete deterministic **MCBOX Survivors — Overworld Horde** gameplay engine:
//! smooth Overworld surface movement, Wind Charge Super-Jump + Mace Air-Slam,
//! Ender Pearl Blink, Golden Apple recovery, all 10 auto/active weapons,
//! escalating waves + Ravager/Warden Champions, magnetic XP vacuum, smart 3-card
//! non-duplicate Level-Up drafting, random interactive Overworld chests, and
//! Totem of Undying saves.

use glam::{IVec3, Vec2, Vec3};
use std::collections::BTreeMap;

use crate::controller_modes::{ModeCameraOverride, compute_isometric_arpg_camera};
use crate::ui_anim::UiReactiveAnimator;

use super::types::{
    ArmorSlot, ArmorTier, CardRarity, CardStatDelta, OverworldTileKind, OwnedWeapon,
    PassiveUpgradeKind, SURVIVORS_HERO_SKINS, SurvivorChainVfx, SurvivorEnemy, SurvivorEnemyKind,
    SurvivorFloatingNumber, SurvivorFoxState, SurvivorHitImpact, SurvivorOrb, SurvivorOrbKind,
    SurvivorProjectile, SurvivorProjectileKind, SurvivorShockwaveVfx, SurvivorSlashVfx,
    SurvivorSoundEvent, SurvivorSparkVfx, SurvivorWeaponKind, SurvivorWorldChest, SurvivorsConfig,
    SurvivorsDifficulty, SurvivorsEngine, SurvivorsInput, SurvivorsPhase, SurvivorsStepEvents,
    SurvivorsUiAction, UpgradeCard, UpgradePayload,
};
use super::world::{
    INITIAL_CHEST_OFFSETS, overworld_minimap_grid, overworld_surface_height, overworld_tile_kind,
};

const ARENA_PLAYABLE_LIMIT: f32 = 49.0;
const GRAVITY: f32 = 28.0;
const MAX_ACTIVE_ENEMIES: usize = 140;
const MAX_ACTIVE_CHESTS: usize = 6;
const MAX_WEAPON_LEVEL: u32 = 8;
const MAX_PASSIVE_LEVEL: u32 = 8;
const MINIMAP_DEFAULT_SIZE: usize = 64;
const DEFAULT_CAM_YAW_DEG: f32 = -135.0;
const DEFAULT_CAM_PITCH_DEG: f32 = 30.0;
const DEFAULT_CAM_DIST: f32 = 8.6;
const DEFAULT_CAM_FOV_DEG: f32 = 56.0;
const LEVELUP_SELECT_DURATION_S: f32 = 0.28;
const SPATIAL_CELL_SIZE: f32 = 1.6;
const SPATIAL_BUCKETS: usize = 1024;

/// Builds a realistic [`UpgradeCard`] for unit tests, UI showcases, and headless verification.
pub fn build_upgrade_card_for_test(rarity: CardRarity, payload: UpgradePayload) -> UpgradeCard {
    let engine = SurvivorsEngine::new(IVec3::new(0, 64, 0));
    engine.build_card_for_payload(rarity, payload)
}

impl SurvivorsEngine {
    /// Creates a new Survivors engine anchored at `origin` with default configuration.
    pub fn new(origin: IVec3) -> Self {
        Self::with_config(origin, SurvivorsConfig::default())
    }

    /// Creates a new Survivors engine anchored at `origin` with explicit [`SurvivorsConfig`].
    pub fn with_config(origin: IVec3, config: SurvivorsConfig) -> Self {
        let minimap_grid = overworld_minimap_grid(MINIMAP_DEFAULT_SIZE);
        let start_x = origin.x as f32 + 0.5;
        let start_z = origin.z as f32 + 2.5;
        let start_y = origin.y as f32 + overworld_surface_height(0, 3) as f32 + 1.0;
        let start_pos = Vec3::new(start_x, start_y, start_z);

        let mut engine = Self {
            origin,
            config,
            phase: SurvivorsPhase::TitleMenu,
            elapsed_s: 0.0,
            menu_time_s: 0.0,
            rng_state: 0x9E37_79B9_7F4A_7C15 ^ ((origin.x as u64).wrapping_shl(16)),
            next_id: 1,

            player_pos: start_pos,
            player_vel: Vec3::ZERO,
            player_yaw_deg: 0.0,
            player_altitude: 0.0,
            player_vertical_vel: 0.0,
            player_peak_altitude: 0.0,
            player_on_ground: true,
            player_walk_cycle: 0.0,
            player_swing_timer: 0.0,
            player_swing_weapon: SurvivorWeaponKind::Sword,
            player_lean_pitch: 0.0,
            player_bank_roll: 0.0,
            player_squash_y: 1.0,
            player_move_speed_norm: 0.0,
            hitstop_timer: 0.0,
            aim_world_pos: None,
            cam_yaw_deg: DEFAULT_CAM_YAW_DEG,
            cam_pitch_deg: DEFAULT_CAM_PITCH_DEG,
            cam_yaw_smooth: DEFAULT_CAM_YAW_DEG,
            cam_focus: start_pos + Vec3::Y * 1.25,
            cam_distance_smooth: DEFAULT_CAM_DIST,
            cam_pitch_smooth: DEFAULT_CAM_PITCH_DEG,
            camera_zoom: 1.0,
            screen_shake: 0.0,

            hp: 20.0,
            max_hp: 20.0,
            absorption_hp: 0.0,
            hunger: 20.0,
            invuln_timer: 0.0,
            hurt_flash: 0.0,
            level: 1,
            xp: 0.0,
            xp_to_next: 18.0,
            kills: 0,
            champions_defeated: 0,
            emeralds: 0,
            totems: 1,
            totem_pop_timer: 0.0,
            golden_apples: 3,
            wind_charges: 6,
            wind_charge_cooldown: 0.0,
            ender_pearl_cooldown: 0.0,
            heal_cooldown: 0.0,
            rerolls_left: 3,
            skips_left: 3,

            damage_mult: 1.0,
            attack_speed_mult: 1.0,
            move_speed: 6.8,
            area_mult: 1.0,
            crit_chance: 0.08,
            crit_damage_mult: 1.75,
            flat_armor: 0.0,
            damage_reduction_pct: 0.0,
            hp_regen_per_s: 0.0,
            jump_bonus: 0.0,
            pickup_radius: 4.5,
            xp_bonus_mult: 1.0,
            luck_bonus: 0.0,

            weapons: vec![
                OwnedWeapon {
                    kind: SurvivorWeaponKind::Sword,
                    level: 1,
                    cooldown_remaining: 0.25,
                    total_damage_dealt: 0.0,
                },
                OwnedWeapon {
                    kind: SurvivorWeaponKind::WindCharge,
                    level: 1,
                    cooldown_remaining: 1.4,
                    total_damage_dealt: 0.0,
                },
            ],
            passives: BTreeMap::new(),
            armor: [
                ArmorTier::Iron,
                ArmorTier::None,
                ArmorTier::None,
                ArmorTier::None,
            ],
            active_hotbar_slot: 2,
            blaze_orbit_angle: 0.0,
            fox: SurvivorFoxState {
                active: false,
                pos: start_pos + Vec3::new(1.6, 0.0, 0.8),
                yaw_deg: 0.0,
                bite_cooldown: 0.0,
                horizon_entity_id: None,
            },

            levelup_choices: Vec::new(),
            levelup_anim_t: 0.0,
            levelup_selected_idx: None,
            levelup_select_timer: 0.0,
            pending_levelups: 0,
            chest_reward_card: None,
            chest_reward_title: String::new(),
            chest_reward_emeralds: 0,
            chest_anim_t: 0.0,
            ui_animator: UiReactiveAnimator::new(),

            wave_number: 1,
            spawn_accumulator: 0.0,
            chest_spawn_timer: 25.0,
            next_champion_time_s: 60.0,
            champion_count_spawned: 0,
            announcement_title: String::new(),
            announcement_subtitle: String::new(),
            announcement_timer: 0.0,

            enemies: Vec::new(),
            orbs: Vec::new(),
            chests: Vec::new(),
            projectiles: Vec::new(),
            slashes: Vec::new(),
            shockwaves: Vec::new(),
            chains: Vec::new(),
            sparks: Vec::new(),
            floating_numbers: Vec::new(),

            minimap_grid,
            minimap_size: MINIMAP_DEFAULT_SIZE,
        };
        engine.recompute_stats();
        engine.spawn_initial_chests();
        engine
    }

    /// Convenience associated wrapper matching [`build_upgrade_card_for_test`].
    pub fn build_upgrade_card_for_test(
        rarity: CardRarity,
        payload: UpgradePayload,
    ) -> UpgradeCard {
        build_upgrade_card_for_test(rarity, payload)
    }

    /// Resets all run state, enters [`SurvivorsPhase::Playing`], spawns the 4 starter Overworld
    /// chests, and launches Wave 1 around the campfire clearing.
    pub fn start_run(&mut self) {
        self.reset_core_run_state();
        self.phase = SurvivorsPhase::Playing;
        self.announcement_title = "WAVE 1 · OVERWORLD HORDE".to_string();
        self.announcement_subtitle =
            "Survive the horde! [Space] Wind Air-Slam · [E] Loot Chests".to_string();
        self.announcement_timer = 3.2;

        // Spawn an exciting opening Wave 1 horde: 24+ enemies in 4 tight thematic packs
        // at 8.0..15.0 blocks rushing the campfire clearing immediately!
        let pack_count = 4usize;
        let total_initial = match self.config.difficulty {
            SurvivorsDifficulty::Normal => 24,
            SurvivorsDifficulty::Hardcore => 28,
            SurvivorsDifficulty::Apocalypse => 32,
        };
        let per_pack = total_initial / pack_count;
        for pack_idx in 0..pack_count {
            let base_angle = (pack_idx as f32 / pack_count as f32) * std::f32::consts::TAU
                + self.rand_range(-0.22, 0.22);
            let base_dist = self.rand_range(9.2, 13.4);
            for m in 0..per_pack {
                let angle = base_angle + self.rand_range(-0.26, 0.26);
                let dist = (base_dist + self.rand_range(-1.2, 1.6)).clamp(8.0, 15.0);
                let kind = match pack_idx {
                    0 => SurvivorEnemyKind::Zombie,
                    1 => {
                        if m <= per_pack / 2 {
                            SurvivorEnemyKind::Spider
                        } else {
                            SurvivorEnemyKind::Zombie
                        }
                    }
                    2 => {
                        if m % 3 == 0 {
                            SurvivorEnemyKind::Creeper
                        } else {
                            SurvivorEnemyKind::Zombie
                        }
                    }
                    _ => {
                        if m == 0 {
                            SurvivorEnemyKind::Creeper
                        } else if m % 2 == 0 {
                            SurvivorEnemyKind::Spider
                        } else {
                            SurvivorEnemyKind::Zombie
                        }
                    }
                };
                self.spawn_enemy_at_angle(kind, angle, dist);
            }
        }
    }

    /// Resets cleanly back to [`SurvivorsPhase::TitleMenu`] with fresh hero & arena state.
    pub fn reset_run(&mut self) {
        self.reset_core_run_state();
        self.phase = SurvivorsPhase::TitleMenu;
        self.announcement_title.clear();
        self.announcement_subtitle.clear();
        self.announcement_timer = 0.0;
    }

    /// Returns the currently active alive Champion boss (`Ravager` or `Warden`), if any.
    pub fn active_champion(&self) -> Option<&SurvivorEnemy> {
        self.enemies
            .iter()
            .find(|e| e.alive && e.kind.is_champion())
    }

    /// Returns the nearest unopened Overworld treasure chest within `max_dist` blocks of player.
    pub fn nearest_unopened_chest(&self, max_dist: f32) -> Option<&SurvivorWorldChest> {
        let max_sq = max_dist.max(0.1) * max_dist.max(0.1);
        let p = self.player_pos;
        self.chests
            .iter()
            .filter(|c| !c.opened)
            .filter_map(|c| {
                let d2 = Vec2::new(c.pos.x - p.x, c.pos.z - p.z).length_squared();
                (d2 <= max_sq).then_some((d2, c))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, c)| c)
    }

    /// Computes total effective armor points across all 4 equipment slots plus `Defense` passive.
    pub fn total_armor(&self) -> f32 {
        let gear_armor: f32 = ArmorSlot::ALL
            .iter()
            .enumerate()
            .map(|(i, &slot)| self.armor[i].armor_points(slot))
            .sum();
        gear_armor + self.flat_armor
    }

    /// Returns the hero's currently featured primary melee/ranged weapon for HUD & 3D hand display.
    pub fn primary_weapon(&self) -> SurvivorWeaponKind {
        self.weapons
            .iter()
            .filter(|w| w.kind != SurvivorWeaponKind::WindCharge)
            .max_by_key(|w| w.level)
            .or_else(|| self.weapons.first())
            .map(|w| w.kind)
            .unwrap_or(SurvivorWeaponKind::Sword)
    }

    /// Recomputes all derived combat stats from `passives`, `armor`, and `config`.
    pub fn recompute_stats(&mut self) {
        let p = |k: PassiveUpgradeKind| self.passives.get(&k).copied().unwrap_or(0) as f32;

        let sharpness = p(PassiveUpgradeKind::Sharpness);
        let haste = p(PassiveUpgradeKind::Haste);
        let swiftness = p(PassiveUpgradeKind::Swiftness);
        let size = p(PassiveUpgradeKind::Size);
        let crit = p(PassiveUpgradeKind::CriticalChance);
        let crit_dmg = p(PassiveUpgradeKind::CriticalDamage);
        let defense = p(PassiveUpgradeKind::Defense);
        let protection = p(PassiveUpgradeKind::Protection);
        let vitality = p(PassiveUpgradeKind::Vitality);
        let appetite = p(PassiveUpgradeKind::Appetite);
        let jump = p(PassiveUpgradeKind::JumpBoost);
        let magnet = p(PassiveUpgradeKind::XpMagnet);
        let luck = p(PassiveUpgradeKind::FortuneLuck);

        // Subtle class flavor bonuses matching SURVIVORS_HERO_SKINS taglines
        let (skin_speed, skin_crit, skin_armor, skin_luck) = match self.config.hero_skin.as_str() {
            "alex" => (0.45, 0.0, 0.0, 0.0),
            "kai" => (0.0, 0.0, 2.0, 0.0),
            "noor" => (0.2, 0.06, 0.0, 0.0),
            "zuri" => (0.0, 0.0, 0.0, 0.15),
            _ => (0.0, 0.0, 0.0, 0.0),
        };

        self.damage_mult = 1.0 + 0.16 * sharpness;
        self.attack_speed_mult = 1.0 + 0.14 * haste;
        self.move_speed = 6.8 + 0.75 * swiftness + skin_speed;
        self.area_mult = 1.0 + 0.15 * size;
        self.crit_chance = (0.08 + 0.08 * crit + skin_crit).min(0.85);
        self.crit_damage_mult = 1.75 + 0.35 * crit_dmg;
        self.flat_armor = 2.0 * defense + skin_armor;
        self.damage_reduction_pct = (0.06 * protection).min(0.60);
        self.max_hp = 20.0 + 4.0 * vitality;
        self.hp = self.hp.min(self.max_hp);
        self.hp_regen_per_s = 0.35 * appetite;
        self.jump_bonus = 0.45 * jump;
        self.pickup_radius = 4.5 + 1.4 * magnet;
        self.xp_bonus_mult = (1.0 + 0.12 * magnet) * self.config.xp_gain_mult.max(0.25);
        self.luck_bonus = 0.18 * luck + skin_luck;

        let has_fox = self
            .weapons
            .iter()
            .any(|w| w.kind == SurvivorWeaponKind::CompanionFox);
        self.fox.active = has_fox;
    }

    /// Computes the tight 3rd-person mouse-orbit action camera pose (~30° pitch, 8.6-block
    /// distance, 56° FOV on ground, smoothly pulling out and pitching upward during high Wind
    /// Charge super-jumps, with full 360° mouse orbit around Steve and cinematic TitleMenu orbit).
    pub fn camera_pose(
        &self,
        iso_yaw_deg: f32,
        iso_pitch_deg: f32,
        iso_distance: f32,
        iso_fov_deg: f32,
        time_s: f32,
    ) -> ModeCameraOverride {
        let _ = (iso_pitch_deg, iso_distance);
        if self.phase == SurvivorsPhase::TitleMenu {
            let camp_focus = Vec3::new(
                self.origin.x as f32 + 0.5,
                self.origin.y as f32 + 1.5,
                self.origin.z as f32 + 1.4,
            );
            let anchor_yaw = if iso_yaw_deg.is_finite() {
                iso_yaw_deg
            } else {
                self.cam_yaw_deg
            };
            let menu_yaw = wrap_angle_deg(anchor_yaw + time_s * 6.5);
            return compute_isometric_arpg_camera(
                camp_focus,
                menu_yaw,
                28.0,
                10.2,
                52.0,
                Vec3::ZERO,
                0.0,
            );
        }

        let air_t = ((self.player_altitude - 0.6) / 6.0).clamp(0.0, 1.0);
        let air_ease = air_t * air_t * (3.0 - 2.0 * air_t);

        let yaw = self.cam_yaw_smooth;
        let pitch = self.cam_pitch_smooth.clamp(16.0, 72.0);
        let distance = self.cam_distance_smooth.clamp(6.0, 24.0);

        let shake_amp = self.screen_shake * 0.28;
        let shake = if shake_amp > 1e-4 {
            Vec3::new(
                (time_s * 59.0).sin() * shake_amp,
                (time_s * 43.0).cos() * shake_amp * 0.45,
                (time_s * 51.0).cos() * shake_amp,
            )
        } else {
            Vec3::ZERO
        };

        let base_fov = if (50.0..=64.0).contains(&iso_fov_deg) {
            iso_fov_deg
        } else {
            DEFAULT_CAM_FOV_DEG
        };
        let fov = (base_fov + air_ease * 6.0).clamp(50.0, 64.0);

        compute_isometric_arpg_camera(
            self.cam_focus + shake,
            yaw,
            pitch,
            distance,
            fov,
            Vec3::ZERO,
            0.0,
        )
    }

    /// Advances smooth 3rd-person orbit camera damping (`cam_focus`, `cam_yaw_smooth`,
    /// `cam_distance_smooth`, `cam_pitch_smooth`), menu orbit timer, and screen shake decay.
    pub fn step_camera_and_visuals(&mut self, dt: f32, base_distance: f32) {
        let dt = dt.clamp(0.0, 0.05);
        self.menu_time_s += dt;
        self.screen_shake = (self.screen_shake - dt * 3.4).max(0.0);

        let desired_focus = Vec3::new(
            self.player_pos.x,
            self.player_pos.y + 1.25 + self.player_altitude * 0.48,
            self.player_pos.z,
        );
        if self.cam_focus.distance(desired_focus) > 18.0 {
            self.cam_focus = desired_focus;
        } else {
            let alpha = 1.0 - (-13.0 * dt).exp();
            self.cam_focus = self.cam_focus.lerp(desired_focus, alpha);
        }

        // Smooth shortest-angle yaw orbit interpolation
        let yaw_alpha = 1.0 - (-18.0 * dt).exp();
        let yaw_delta = shortest_angle_delta_deg(self.cam_yaw_smooth, self.cam_yaw_deg);
        self.cam_yaw_smooth = wrap_angle_deg(self.cam_yaw_smooth + yaw_delta * yaw_alpha);

        let air_t = ((self.player_altitude - 0.6) / 6.0).clamp(0.0, 1.0);
        let air_ease = air_t * air_t * (3.0 - 2.0 * air_t);
        let aerial_pitch_boost = 24.0 * air_ease;
        let aerial_dist_boost = 5.8 * air_ease;

        let dist_base = if (5.5..=14.0).contains(&base_distance) {
            base_distance
        } else {
            DEFAULT_CAM_DIST
        };
        let desired_dist = (dist_base * self.camera_zoom + aerial_dist_boost).clamp(6.0, 24.0);
        let dist_alpha = 1.0 - (-10.0 * dt).exp();
        self.cam_distance_smooth += (desired_dist - self.cam_distance_smooth) * dist_alpha;

        let desired_pitch = (self.cam_pitch_deg + aerial_pitch_boost).clamp(16.0, 72.0);
        let pitch_alpha = 1.0 - (-12.0 * dt).exp();
        self.cam_pitch_smooth += (desired_pitch - self.cam_pitch_smooth) * pitch_alpha;
    }

    /// Processes a UI button/overlay action and returns sound & voxel block events for Horizon.
    pub fn apply_ui_action(&mut self, action: SurvivorsUiAction) -> SurvivorsStepEvents {
        let mut events = SurvivorsStepEvents::default();
        match action {
            SurvivorsUiAction::None => {}
            SurvivorsUiAction::StartRun | SurvivorsUiAction::RestartRun => {
                // Clear any old dynamically spawned chests before resetting
                for chest in &self.chests {
                    if !chest.opened {
                        events.block_edits.push((chest.cell, "minecraft:air".to_string()));
                    }
                }
                self.start_run();
                // Restore physical minecraft:chest blocks for all 4 starter chests
                for chest in &self.chests {
                    events
                        .block_edits
                        .push((chest.cell, "minecraft:chest".to_string()));
                }
                Self::push_sound(
                    &mut events,
                    "minecraft:block.beacon.activate",
                    None,
                    0.9,
                    1.15,
                );
            }
            SurvivorsUiAction::SelectHeroSkin(idx) => {
                if let Some((skin_id, _, _)) = SURVIVORS_HERO_SKINS.get(idx) {
                    self.config.hero_skin = (*skin_id).to_string();
                    self.recompute_stats();
                    Self::push_sound(&mut events, "minecraft:ui.button.click", None, 0.7, 1.1);
                }
            }
            SurvivorsUiAction::CycleDifficulty => {
                let next = match self.config.difficulty {
                    SurvivorsDifficulty::Normal => SurvivorsDifficulty::Hardcore,
                    SurvivorsDifficulty::Hardcore => SurvivorsDifficulty::Apocalypse,
                    SurvivorsDifficulty::Apocalypse => SurvivorsDifficulty::Normal,
                };
                self.config.difficulty = next;
                Self::push_sound(&mut events, "minecraft:ui.button.click", None, 0.75, 1.0);
            }
            SurvivorsUiAction::PickUpgradeCard(idx) => {
                let _ = self.start_card_selection(idx, &mut events);
            }
            SurvivorsUiAction::RerollCards => {
                self.try_reroll_cards(&mut events);
            }
            SurvivorsUiAction::SkipCards => {
                self.try_skip_cards(&mut events);
            }
            SurvivorsUiAction::DismissChestReward => {
                if self.phase == SurvivorsPhase::ChestReward {
                    self.chest_reward_card = None;
                    self.resume_or_open_pending_levelup(&mut events);
                    Self::push_sound(&mut events, "minecraft:ui.button.click", None, 0.75, 1.05);
                }
            }
            SurvivorsUiAction::TogglePause => {
                match self.phase {
                    SurvivorsPhase::Playing => {
                        self.phase = SurvivorsPhase::Paused;
                        Self::push_sound(&mut events, "minecraft:ui.button.click", None, 0.7, 0.9);
                    }
                    SurvivorsPhase::Paused => {
                        self.phase = SurvivorsPhase::Playing;
                        Self::push_sound(&mut events, "minecraft:ui.button.click", None, 0.7, 1.1);
                    }
                    _ => {}
                }
            }
            SurvivorsUiAction::ExitToTitle => {
                for chest in &self.chests {
                    if !chest.opened {
                        events.block_edits.push((chest.cell, "minecraft:air".to_string()));
                    }
                }
                self.reset_run();
                for chest in &self.chests {
                    events
                        .block_edits
                        .push((chest.cell, "minecraft:chest".to_string()));
                }
                Self::push_sound(&mut events, "minecraft:ui.button.click", None, 0.75, 0.95);
            }
        }
        events
    }

    /// Starts the `0.28s` celebratory selection confirmation animation for card `idx` (`0..3`),
    /// emitting crisp selection chimes; `tick()` automatically commits the upgrade via
    /// [`Self::pick_upgrade_card`] once `levelup_select_timer >= 0.28`.
    pub fn start_card_selection(&mut self, idx: usize, events: &mut SurvivorsStepEvents) -> bool {
        if self.phase != SurvivorsPhase::LevelUpChoice
            || self.levelup_selected_idx.is_some()
            || idx >= self.levelup_choices.len()
        {
            return false;
        }
        self.levelup_selected_idx = Some(idx);
        self.levelup_select_timer = 0.0;
        Self::push_sound(
            events,
            "minecraft:entity.experience_orb.pickup",
            None,
            0.90,
            1.45,
        );
        Self::push_sound(
            events,
            "minecraft:block.enchantment_table.use",
            None,
            0.82,
            1.20,
        );
        true
    }

    /// Selects card `idx` (`0..3`) from `self.levelup_choices`, applies its upgrade payload
    /// immediately, recalculates stats, and returns to gameplay (or opens the next queued level-up).
    pub fn pick_upgrade_card(&mut self, idx: usize, events: &mut SurvivorsStepEvents) -> bool {
        if self.phase != SurvivorsPhase::LevelUpChoice || idx >= self.levelup_choices.len() {
            return false;
        }
        let card = self.levelup_choices[idx].clone();
        self.levelup_selected_idx = None;
        self.levelup_select_timer = 0.0;
        self.player_vel = Vec3::ZERO;
        self.apply_upgrade_payload(&card.payload, events);
        self.recompute_stats();
        self.levelup_choices.clear();

        Self::push_sound(
            events,
            "minecraft:entity.experience_orb.pickup",
            None,
            0.9,
            1.35,
        );
        self.spawn_floating_number(
            self.player_pos + Vec3::Y * 2.1,
            format!("{} LV.{}", card.title, card.next_level),
            [255, 224, 96, 255],
            1.15,
        );

        self.resume_or_open_pending_levelup(events);
        true
    }

    /// Opens an unopened Overworld treasure chest by `chest_id`, removes its voxel block,
    /// awards a randomized high-value upgrade card + Emeralds, and opens [`SurvivorsPhase::ChestReward`].
    pub fn open_chest_by_id(&mut self, chest_id: u32, events: &mut SurvivorsStepEvents) {
        let Some(pos_idx) = self
            .chests
            .iter()
            .position(|c| c.id == chest_id && !c.opened)
        else {
            return;
        };

        let chest_cell = self.chests[pos_idx].cell;
        let chest_pos = self.chests[pos_idx].pos;
        let chest_rarity = self.chests[pos_idx].rarity;
        self.chests[pos_idx].opened = true;
        self.chests[pos_idx].open_anim = 1.0;

        events
            .block_edits
            .push((chest_cell, "minecraft:air".to_string()));
        Self::push_sound(
            events,
            "minecraft:block.chest.open",
            Some(chest_pos),
            1.0,
            1.0,
        );
        Self::push_sound(
            events,
            "minecraft:entity.player.levelup",
            Some(chest_pos),
            0.65,
            1.35,
        );

        let card = self.roll_chest_reward_card(chest_rarity);
        let bonus_emeralds = match card.rarity {
            CardRarity::Common => 8,
            CardRarity::Rare | CardRarity::WeaponSwap => 14,
            CardRarity::Epic => 20,
            CardRarity::Legendary => 30,
        };
        self.emeralds += bonus_emeralds;
        self.ui_animator.trigger_pulse("hud_emeralds");
        self.apply_upgrade_payload(&card.payload, events);
        self.recompute_stats();

        self.spawn_spark_burst(chest_pos + Vec3::Y * 0.6, [255, 214, 68, 255], 16, 4.8);
        self.spawn_floating_number(
            chest_pos + Vec3::Y * 1.4,
            format!("+{} EMERALDS", bonus_emeralds),
            [68, 240, 126, 255],
            1.2,
        );

        self.chest_reward_title = format!("{} TREASURE CHEST!", card.rarity.label());
        self.chest_reward_emeralds = bonus_emeralds;
        self.chest_reward_card = Some(card);
        self.chest_anim_t = 0.0;
        self.phase = SurvivorsPhase::ChestReward;
    }

    /// Main deterministic simulation tick advancing movement, abilities, all 10 weapons,
    /// wave spawning, enemy AI, projectiles, XP vacuum, random chests, and 3D VFX.
    pub fn tick(
        &mut self,
        dt: f32,
        input: SurvivorsInput,
        is_solid: impl Fn(IVec3) -> bool,
    ) -> SurvivorsStepEvents {
        let mut events = SurvivorsStepEvents::default();
        let dt = dt.clamp(0.0, 0.05);

        // Decay live HUD reactive pulse animations smoothly every frame
        for st in self.ui_animator.states.values_mut() {
            if st.pulse_t > 0.0 {
                st.pulse_t = (st.pulse_t - dt * 3.8).max(0.0);
            }
        }

        if input.zoom_delta.abs() > 1e-4 {
            self.camera_zoom = (self.camera_zoom - input.zoom_delta * 0.10).clamp(0.70, 1.45);
        }

        if input.pause_pressed {
            match self.phase {
                SurvivorsPhase::Playing => {
                    self.phase = SurvivorsPhase::Paused;
                    Self::push_sound(&mut events, "minecraft:ui.button.click", None, 0.7, 0.9);
                    return events;
                }
                SurvivorsPhase::Paused => {
                    self.phase = SurvivorsPhase::Playing;
                    Self::push_sound(&mut events, "minecraft:ui.button.click", None, 0.7, 1.1);
                    return events;
                }
                _ => {}
            }
        }

        match self.phase {
            SurvivorsPhase::LevelUpChoice => {
                self.levelup_anim_t = (self.levelup_anim_t + dt * 1.6).min(1.0);
                if let Some(sel_idx) = self.levelup_selected_idx {
                    self.levelup_select_timer += dt;
                    if self.levelup_select_timer >= LEVELUP_SELECT_DURATION_S {
                        let _ = self.pick_upgrade_card(sel_idx, &mut events);
                    }
                } else if let Some(idx) = input.pick_card_idx {
                    let _ = self.start_card_selection(idx, &mut events);
                } else if input.reroll_pressed {
                    self.try_reroll_cards(&mut events);
                } else if input.skip_pressed {
                    self.try_skip_cards(&mut events);
                }
                self.step_camera_and_visuals(dt, DEFAULT_CAM_DIST);
                return events;
            }
            SurvivorsPhase::ChestReward => {
                self.chest_anim_t = (self.chest_anim_t + dt * 2.5).min(1.0);
                if input.jump_pressed || input.interact_pressed {
                    self.chest_reward_card = None;
                    self.resume_or_open_pending_levelup(&mut events);
                    Self::push_sound(&mut events, "minecraft:ui.button.click", None, 0.75, 1.05);
                }
                self.step_camera_and_visuals(dt, DEFAULT_CAM_DIST);
                return events;
            }
            SurvivorsPhase::TitleMenu | SurvivorsPhase::Paused | SurvivorsPhase::GameOver => {
                self.step_camera_and_visuals(dt, DEFAULT_CAM_DIST);
                return events;
            }
            SurvivorsPhase::Playing => {}
        }

        // Apply live 3rd-person mouse-orbit camera deltas (360° yaw wrap + 16°..66° pitch clamp)
        if input.cam_orbit_delta.length_squared() > 1e-8 {
            self.cam_yaw_deg = wrap_angle_deg(self.cam_yaw_deg + input.cam_orbit_delta.x);
            self.cam_pitch_deg = (self.cam_pitch_deg + input.cam_orbit_delta.y).clamp(16.0, 66.0);
        }

        // Micro hitstop on massive Mace Air-Slams / Champion crits: slows combat motion to 0.15x
        // while keeping camera smoothing & VFX crisp and fluid!
        let sim_dt = if self.hitstop_timer > 0.0 {
            self.hitstop_timer = (self.hitstop_timer - dt).max(0.0);
            dt * 0.15
        } else {
            dt
        };

        // ── Active Run Simulation ────────────────────────────────────────────
        self.elapsed_s += dt;
        self.invuln_timer = (self.invuln_timer - sim_dt).max(0.0);
        self.hurt_flash = (self.hurt_flash - dt * 2.5).max(0.0);
        self.totem_pop_timer = (self.totem_pop_timer - dt).max(0.0);
        self.player_swing_timer = (self.player_swing_timer - dt).max(0.0);
        self.wind_charge_cooldown = (self.wind_charge_cooldown - sim_dt).max(0.0);
        self.ender_pearl_cooldown = (self.ender_pearl_cooldown - sim_dt).max(0.0);
        self.heal_cooldown = (self.heal_cooldown - sim_dt).max(0.0);
        self.announcement_timer = (self.announcement_timer - dt).max(0.0);

        // Passive Appetite regeneration
        if self.hp_regen_per_s > 0.0 && self.hp < self.max_hp {
            self.hp = (self.hp + self.hp_regen_per_s * sim_dt).min(self.max_hp);
        }

        // Gentle wind charge stamina refill (every ~4.5s)
        if self.wind_charges < 6 {
            let prev_bucket = ((self.elapsed_s - dt) / 4.5).floor() as i32;
            let curr_bucket = (self.elapsed_s / 4.5).floor() as i32;
            if curr_bucket > prev_bucket {
                self.wind_charges = (self.wind_charges + 1).min(6);
            }
        }

        // 1. Player horizontal movement, dynamic lean/bank/squash & terrain following
        self.step_player_movement(sim_dt, &input, &is_solid);

        // 2. Active abilities: Wind Charge Super-Jump, Mace Air-Slam, Ender Pearl Blink, Golden Apple, Chest Open
        self.step_player_abilities(sim_dt, &input, &is_solid, &mut events);
        if self.phase != SurvivorsPhase::Playing {
            self.step_camera_and_visuals(dt, DEFAULT_CAM_DIST);
            return events;
        }

        // 3. All 10 auto/active weapons + Companion Fox
        self.step_weapons(sim_dt, &mut events);

        // 4. Projectiles (player arrows, razor cards, enemy arrows, witch potions)
        self.step_projectiles(sim_dt, &mut events);

        // 5. Escalating Wave Director & Champion Boss Spawner
        self.step_wave_director(sim_dt, &mut events);

        // 6. Periodic Random Overworld Loot Chest Spawner (every 25s, up to 6 active)
        self.step_chest_spawner(sim_dt, &mut events);

        // 7. Enemy AI, O(N) spatial grid separation, knockback hops, Creeper fuses & contact damage
        self.step_enemies(sim_dt, dt, &mut events);
        if self.phase != SurvivorsPhase::Playing {
            self.step_camera_and_visuals(dt, DEFAULT_CAM_DIST);
            return events;
        }

        // 8. XP Orbs, Emeralds, Hearts vacuum magnet & Level-Up triggers
        self.step_orbs_and_levelups(sim_dt, &mut events);

        // 9. Advance 3D combat VFX & ballistic floating damage numbers (full real dt!)
        self.step_vfx(dt);

        // 10. Smooth 3rd-person orbit camera & aerial zoom tracking (full real dt!)
        self.step_camera_and_visuals(dt, DEFAULT_CAM_DIST);

        events
    }

    // ── Core Reset & Deterministic RNG Helpers ───────────────────────────────

    fn reset_core_run_state(&mut self) {
        self.elapsed_s = 0.0;
        self.rng_state =
            0xD1B5_4A32_D192_ED03 ^ ((self.origin.x as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15));
        if self.rng_state == 0 {
            self.rng_state = 0xCAFE_BABE_1234_5678;
        }
        self.next_id = 1;

        let start_x = self.origin.x as f32 + 0.5;
        let start_z = self.origin.z as f32 + 2.5;
        let start_y = self.ground_y_at(start_x, start_z);
        self.player_pos = Vec3::new(start_x, start_y, start_z);
        self.player_vel = Vec3::ZERO;
        self.player_yaw_deg = 0.0;
        self.player_altitude = 0.0;
        self.player_vertical_vel = 0.0;
        self.player_peak_altitude = 0.0;
        self.player_on_ground = true;
        self.player_walk_cycle = 0.0;
        self.player_swing_timer = 0.0;
        self.player_swing_weapon = SurvivorWeaponKind::Sword;
        self.player_lean_pitch = 0.0;
        self.player_bank_roll = 0.0;
        self.player_squash_y = 1.0;
        self.player_move_speed_norm = 0.0;
        self.hitstop_timer = 0.0;
        self.aim_world_pos = None;
        self.cam_yaw_deg = DEFAULT_CAM_YAW_DEG;
        self.cam_pitch_deg = DEFAULT_CAM_PITCH_DEG;
        self.cam_yaw_smooth = DEFAULT_CAM_YAW_DEG;
        self.cam_focus = self.player_pos + Vec3::Y * 1.25;
        self.cam_distance_smooth = DEFAULT_CAM_DIST;
        self.cam_pitch_smooth = DEFAULT_CAM_PITCH_DEG;
        self.camera_zoom = 1.0;
        self.screen_shake = 0.0;

        self.hp = 20.0;
        self.max_hp = 20.0;
        self.absorption_hp = 0.0;
        self.hunger = 20.0;
        self.invuln_timer = 1.2;
        self.hurt_flash = 0.0;
        self.level = 1;
        self.xp = 0.0;
        self.xp_to_next = 18.0;
        self.kills = 0;
        self.champions_defeated = 0;
        self.emeralds = 0;
        self.totems = 1;
        self.totem_pop_timer = 0.0;
        self.golden_apples = 3;
        self.wind_charges = 6;
        self.wind_charge_cooldown = 0.0;
        self.ender_pearl_cooldown = 0.0;
        self.heal_cooldown = 0.0;
        self.rerolls_left = 3;
        self.skips_left = 3;

        self.weapons = vec![
            OwnedWeapon {
                kind: SurvivorWeaponKind::Sword,
                level: 1,
                cooldown_remaining: 0.2,
                total_damage_dealt: 0.0,
            },
            OwnedWeapon {
                kind: SurvivorWeaponKind::WindCharge,
                level: 1,
                cooldown_remaining: 1.3,
                total_damage_dealt: 0.0,
            },
        ];
        self.passives.clear();
        self.armor = [
            ArmorTier::Iron,
            ArmorTier::None,
            ArmorTier::None,
            ArmorTier::None,
        ];
        self.active_hotbar_slot = 2;
        self.blaze_orbit_angle = 0.0;
        self.fox = SurvivorFoxState {
            active: false,
            pos: self.player_pos + Vec3::new(1.6, 0.0, 0.8),
            yaw_deg: 0.0,
            bite_cooldown: 0.0,
            horizon_entity_id: None,
        };

        self.levelup_choices.clear();
        self.levelup_anim_t = 0.0;
        self.levelup_selected_idx = None;
        self.levelup_select_timer = 0.0;
        self.pending_levelups = 0;
        self.chest_reward_card = None;
        self.chest_reward_title.clear();
        self.chest_reward_emeralds = 0;
        self.chest_anim_t = 0.0;
        self.ui_animator = UiReactiveAnimator::new();

        self.wave_number = 1;
        self.spawn_accumulator = 0.0;
        self.chest_spawn_timer = 25.0;
        self.next_champion_time_s = 60.0;
        self.champion_count_spawned = 0;

        self.enemies.clear();
        self.orbs.clear();
        self.chests.clear();
        self.projectiles.clear();
        self.slashes.clear();
        self.shockwaves.clear();
        self.chains.clear();
        self.sparks.clear();
        self.floating_numbers.clear();

        self.recompute_stats();
        self.hp = self.max_hp;
        self.spawn_initial_chests();
    }

    fn spawn_initial_chests(&mut self) {
        self.chests.clear();
        let rarities = [
            CardRarity::Rare,
            CardRarity::Rare,
            CardRarity::Epic,
            CardRarity::Epic,
        ];
        for (idx, &(rx, rz)) in INITIAL_CHEST_OFFSETS.iter().enumerate() {
            let h = overworld_surface_height(rx, rz);
            let cell = IVec3::new(self.origin.x + rx, self.origin.y + h + 1, self.origin.z + rz);
            let id = self.alloc_id();
            self.chests.push(SurvivorWorldChest {
                id,
                cell,
                pos: Vec3::new(cell.x as f32 + 0.5, cell.y as f32, cell.z as f32 + 0.5),
                rarity: rarities[idx % rarities.len()],
                opened: false,
                open_anim: 0.0,
                spawn_age: 0.0,
            });
        }
    }

    #[inline]
    fn alloc_id(&mut self) -> u32 {
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1).max(1);
        id
    }

    #[inline]
    fn next_rand_u64(&mut self) -> u64 {
        let mut x = self.rng_state;
        if x == 0 {
            x = 0x9E37_79B9_7F4A_7C15;
        }
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.rng_state = x;
        x
    }

    #[inline]
    fn rand_f32(&mut self) -> f32 {
        ((self.next_rand_u64() >> 40) as f32) / ((1u32 << 24) as f32)
    }

    #[inline]
    fn rand_range(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (hi - lo) * self.rand_f32()
    }

    #[inline]
    fn ground_y_at(&self, world_x: f32, world_z: f32) -> f32 {
        let rx = (world_x.floor() as i32 - self.origin.x).clamp(-56, 56);
        let rz = (world_z.floor() as i32 - self.origin.z).clamp(-56, 56);
        self.origin.y as f32 + overworld_surface_height(rx, rz) as f32 + 1.0
    }

    #[inline]
    fn weapon_level(&self, kind: SurvivorWeaponKind) -> u32 {
        self.weapons
            .iter()
            .find(|w| w.kind == kind)
            .map(|w| w.level)
            .unwrap_or(0)
    }

    #[inline]
    fn passive_level(&self, kind: PassiveUpgradeKind) -> u32 {
        self.passives.get(&kind).copied().unwrap_or(0)
    }

    fn push_sound(
        events: &mut SurvivorsStepEvents,
        sound_id: &str,
        pos: Option<Vec3>,
        volume: f32,
        pitch: f32,
    ) {
        events.sounds.push(SurvivorSoundEvent {
            sound_id: sound_id.to_string(),
            pos,
            volume,
            pitch,
        });
    }

    fn is_obstacle_blocked(
        &self,
        world_x: f32,
        world_z: f32,
        is_solid: &impl Fn(IVec3) -> bool,
    ) -> bool {
        if self.player_altitude >= 1.4 {
            return false;
        }
        let bx = world_x.floor() as i32;
        let bz = world_z.floor() as i32;
        let rx = (bx - self.origin.x).clamp(-56, 56);
        let rz = (bz - self.origin.z).clamp(-56, 56);
        let gy = self.origin.y + overworld_surface_height(rx, rz) + 1;
        // Require a 2-block-tall solid obstacle (trunk/pillar) so 1-block terraces never snag
        is_solid(IVec3::new(bx, gy, bz)) && is_solid(IVec3::new(bx, gy + 1, bz))
    }

    // ── Player Movement & Active Abilities ───────────────────────────────────

    fn step_player_movement(
        &mut self,
        dt: f32,
        input: &SurvivorsInput,
        is_solid: &impl Fn(IVec3) -> bool,
    ) {
        self.aim_world_pos = input.aim_world_pos;
        let prev_yaw = self.player_yaw_deg;
        let prev_walk_cycle = self.player_walk_cycle;

        let mut wish = input.move_wasd;
        if wish.length_squared() < 1e-4 {
            if let Some(target) = input.click_move_target {
                let d = Vec2::new(target.x - self.player_pos.x, target.z - self.player_pos.z);
                if d.length_squared() > 0.35 * 0.35 {
                    wish = d.normalize();
                }
            }
        } else if wish.length_squared() > 1.0 {
            wish = wish.normalize();
        }

        let air_boost = if self.player_on_ground { 1.0 } else { 1.12 };
        let desired_vx = wish.x * self.move_speed * air_boost;
        let desired_vz = wish.y * self.move_speed * air_boost;
        let accel = 1.0 - (-18.0 * dt).exp();
        self.player_vel.x += (desired_vx - self.player_vel.x) * accel;
        self.player_vel.z += (desired_vz - self.player_vel.z) * accel;

        let min_x = self.origin.x as f32 - ARENA_PLAYABLE_LIMIT;
        let max_x = self.origin.x as f32 + ARENA_PLAYABLE_LIMIT;
        let min_z = self.origin.z as f32 - ARENA_PLAYABLE_LIMIT;
        let max_z = self.origin.z as f32 + ARENA_PLAYABLE_LIMIT;

        let next_x = (self.player_pos.x + self.player_vel.x * dt).clamp(min_x, max_x);
        if !self.is_obstacle_blocked(next_x, self.player_pos.z, is_solid) {
            self.player_pos.x = next_x;
        } else {
            self.player_vel.x = 0.0;
        }

        let next_z = (self.player_pos.z + self.player_vel.z * dt).clamp(min_z, max_z);
        if !self.is_obstacle_blocked(self.player_pos.x, next_z, is_solid) {
            self.player_pos.z = next_z;
        } else {
            self.player_vel.z = 0.0;
        }

        // Smooth Overworld terrain height tracking
        let target_ground_y = self.ground_y_at(self.player_pos.x, self.player_pos.z);
        let y_alpha = 1.0 - (-20.0 * dt).exp();
        self.player_pos.y += (target_ground_y - self.player_pos.y) * y_alpha;

        let horiz_speed = Vec2::new(self.player_vel.x, self.player_vel.z).length();
        let raw_speed_norm = (horiz_speed / self.move_speed.max(0.1)).clamp(0.0, 1.0);
        let speed_alpha = 1.0 - (-16.0 * dt).exp();
        self.player_move_speed_norm += (raw_speed_norm - self.player_move_speed_norm) * speed_alpha;

        if horiz_speed > 0.25 && self.player_on_ground {
            self.player_walk_cycle += horiz_speed * dt * 1.45;
            self.hunger = (self.hunger - dt * 0.045).max(8.0);
            // Emit subtle grass/dust sprint footstep sparks on each fast stride!
            if self.player_move_speed_norm > 0.52 {
                let prev_step = (prev_walk_cycle / std::f32::consts::PI).floor() as i32;
                let curr_step = (self.player_walk_cycle / std::f32::consts::PI).floor() as i32;
                if curr_step > prev_step {
                    self.spawn_footstep_dust();
                }
            }
        }

        let target_yaw = if wish.length_squared() > 0.04 {
            Some((-wish.x).atan2(wish.y).to_degrees())
        } else if let Some(aim) = input.aim_world_pos {
            let d = Vec2::new(aim.x - self.player_pos.x, aim.z - self.player_pos.z);
            (d.length_squared() > 0.09).then(|| (-d.x).atan2(d.y).to_degrees())
        } else {
            None
        };
        if let Some(ty) = target_yaw {
            let turn_alpha = 1.0 - (-22.0 * dt).exp();
            let d_yaw = shortest_angle_delta_deg(self.player_yaw_deg, ty);
            self.player_yaw_deg = wrap_angle_deg(self.player_yaw_deg + d_yaw * turn_alpha);
        }

        // Expressive dynamic hero lean pitch (sprint lean forward, takeoff tilt back, dive on slam)
        let target_lean = if !self.player_on_ground {
            if self.player_vertical_vel > 1.5 {
                -0.14
            } else if self.player_vertical_vel < -1.0 {
                (0.18 + (-self.player_vertical_vel / 18.0).clamp(0.0, 1.0) * 0.18).min(0.36)
            } else {
                0.06 * self.player_move_speed_norm
            }
        } else {
            let swing_lunge = if self.player_swing_timer > 0.12 {
                0.05
            } else {
                0.0
            };
            (0.26 * self.player_move_speed_norm + swing_lunge).min(0.30)
        };
        let lean_alpha = 1.0 - (-14.0 * dt).exp();
        self.player_lean_pitch += (target_lean - self.player_lean_pitch) * lean_alpha;

        // Expressive lateral banking roll when turning or strafing (±0.22 rad)
        let yaw_delta = shortest_angle_delta_deg(prev_yaw, self.player_yaw_deg);
        let yaw_rate_deg_s = if dt > 1e-4 { yaw_delta / dt } else { 0.0 };
        let turn_bank = (yaw_rate_deg_s / 320.0).clamp(-1.0, 1.0) * 0.22;
        let facing = self.player_facing_xz();
        let right_xz = Vec2::new(-facing.y, facing.x);
        let lateral_norm = (Vec2::new(self.player_vel.x, self.player_vel.z).dot(right_xz)
            / self.move_speed.max(0.1))
        .clamp(-1.0, 1.0);
        let target_bank = (turn_bank + lateral_norm * 0.16).clamp(-0.22, 0.22);
        let bank_alpha = 1.0 - (-13.0 * dt).exp();
        self.player_bank_roll += (target_bank - self.player_bank_roll) * bank_alpha;

        // Spring hero squash/stretch smoothly back to 1.0
        let squash_alpha = 1.0 - (-12.0 * dt).exp();
        self.player_squash_y += (1.0 - self.player_squash_y) * squash_alpha;
    }

    fn spawn_footstep_dust(&mut self) {
        if self.sparks.len() > 380 {
            return;
        }
        let back = -self.player_facing_xz();
        for _ in 0..2 {
            let jx = self.rand_range(-0.28, 0.28);
            let jz = self.rand_range(-0.28, 0.28);
            let color = if (self.next_rand_u64() & 1) == 0 {
                [138, 178, 86, 185]
            } else {
                [196, 182, 148, 170]
            };
            let spd = self.rand_range(0.6, 1.6);
            let vy = self.rand_range(0.9, 1.8);
            let size = self.rand_range(0.08, 0.13);
            let duration = self.rand_range(0.22, 0.36);
            let pos =
                self.player_pos + Vec3::new(back.x * 0.28 + jx, 0.08, back.y * 0.28 + jz);
            self.sparks.push(SurvivorSparkVfx {
                pos,
                vel: Vec3::new(back.x * spd + jx * 1.4, vy, back.y * spd + jz * 1.4),
                color,
                size,
                age: 0.0,
                duration,
            });
        }
    }

    fn step_player_abilities(
        &mut self,
        dt: f32,
        input: &SurvivorsInput,
        is_solid: &impl Fn(IVec3) -> bool,
        events: &mut SurvivorsStepEvents,
    ) {
        // 1. Wind Charge Super-Jump (`Space`)
        if input.jump_pressed && self.player_on_ground && self.wind_charge_cooldown <= 0.0 {
            if self.wind_charges > 0 {
                self.wind_charges -= 1;
            }
            self.player_vertical_vel = 13.5 + self.jump_bonus * 3.0;
            self.player_on_ground = false;
            self.player_peak_altitude = 0.0;
            self.player_squash_y = 1.18;
            self.player_lean_pitch = -0.14;
            self.wind_charge_cooldown = 0.35;

            let p = self.player_pos;
            Self::push_sound(
                events,
                "minecraft:entity.wind_charge.wind_burst",
                Some(p),
                1.0,
                1.05,
            );
            self.shockwaves.push(SurvivorShockwaveVfx {
                pos: p + Vec3::Y * 0.2,
                max_radius: 4.4 * self.area_mult,
                age: 0.0,
                duration: 0.38,
                color: [236, 248, 255, 225],
                heavy: false,
            });
            self.spawn_spark_burst(p + Vec3::Y * 0.3, [235, 248, 255, 230], 10, 5.2);

            // Launch updraft nudges surrounding mobs backward
            let blast_r = 3.8 * self.area_mult;
            let blast_ids = self.enemy_ids_in_radius(p, blast_r);
            for eid in blast_ids {
                self.knockback_enemy(eid, p, 6.5);
            }
        }

        // Vertical gravity & Mace Air-Slam landing check
        if !self.player_on_ground || self.player_altitude > 0.0 {
            self.player_vertical_vel -= GRAVITY * dt;
            self.player_altitude += self.player_vertical_vel * dt;
            if self.player_altitude > self.player_peak_altitude {
                self.player_peak_altitude = self.player_altitude;
            }

            if self.player_altitude <= 0.0 {
                let peak = self.player_peak_altitude;
                self.player_altitude = 0.0;
                self.player_vertical_vel = 0.0;
                self.player_on_ground = true;
                self.player_peak_altitude = 0.0;

                if peak >= 2.2 {
                    self.trigger_air_slam(peak, events);
                } else {
                    self.player_squash_y = 0.88;
                }
            }
        }

        // 2. Ender Pearl Blink (`Q` / `Shift`)
        if input.dash_pressed && self.ender_pearl_cooldown <= 0.0 {
            let dir = if input.move_wasd.length_squared() > 0.04 {
                input.move_wasd.normalize()
            } else if let Some(aim) = input.aim_world_pos {
                let d = Vec2::new(aim.x - self.player_pos.x, aim.z - self.player_pos.z);
                if d.length_squared() > 0.04 {
                    d.normalize()
                } else {
                    self.player_facing_xz()
                }
            } else {
                self.player_facing_xz()
            };

            let old_pos = self.player_pos;
            self.spawn_spark_burst(old_pos + Vec3::Y * 0.9, [196, 76, 255, 245], 12, 4.4);

            let min_x = self.origin.x as f32 - ARENA_PLAYABLE_LIMIT;
            let max_x = self.origin.x as f32 + ARENA_PLAYABLE_LIMIT;
            let min_z = self.origin.z as f32 - ARENA_PLAYABLE_LIMIT;
            let max_z = self.origin.z as f32 + ARENA_PLAYABLE_LIMIT;

            let steps = 13;
            let step_len = 6.5 / steps as f32;
            let mut dest_x = old_pos.x;
            let mut dest_z = old_pos.z;
            for _ in 0..steps {
                let cand_x = (dest_x + dir.x * step_len).clamp(min_x, max_x);
                let cand_z = (dest_z + dir.y * step_len).clamp(min_z, max_z);
                if self.is_obstacle_blocked(cand_x, cand_z, is_solid) {
                    break;
                }
                dest_x = cand_x;
                dest_z = cand_z;
            }
            let dest_y = self.ground_y_at(dest_x, dest_z);
            self.player_pos = Vec3::new(dest_x, dest_y, dest_z);
            self.invuln_timer = self.invuln_timer.max(0.45);
            self.ender_pearl_cooldown = (4.5 / self.attack_speed_mult.sqrt()).clamp(1.8, 4.5);

            self.spawn_spark_burst(
                self.player_pos + Vec3::Y * 0.9,
                [214, 112, 255, 255],
                14,
                5.0,
            );
            Self::push_sound(
                events,
                "minecraft:entity.enderman.teleport",
                Some(self.player_pos),
                0.95,
                1.1,
            );
        }

        // 3. Golden Apple Heal (`F`)
        if input.heal_pressed && self.golden_apples > 0 && self.heal_cooldown <= 0.0 {
            self.golden_apples -= 1;
            let appetite = self.passive_level(PassiveUpgradeKind::Appetite) as f32;
            let heal_amt = 8.0 + appetite * 2.5;
            self.hp = (self.hp + heal_amt).min(self.max_hp);
            self.absorption_hp = (self.absorption_hp + 4.0).min(12.0);
            self.hunger = 20.0;
            self.heal_cooldown = 1.2;

            Self::push_sound(
                events,
                "minecraft:entity.generic.eat",
                Some(self.player_pos),
                1.0,
                1.0,
            );
            self.spawn_spark_burst(
                self.player_pos + Vec3::Y * 1.1,
                [255, 214, 58, 250],
                12,
                3.6,
            );
            self.spawn_floating_number(
                self.player_pos + Vec3::Y * 2.0,
                format!("+{:.0} HP", heal_amt),
                [255, 224, 72, 255],
                1.15,
            );
        }

        // 4. Open Nearby Overworld Loot Chest (`E` / `RMB`)
        if input.interact_pressed
            && let Some(chest_id) = self.nearest_unopened_chest(4.5).map(|c| c.id)
        {
            self.open_chest_by_id(chest_id, events);
        }
    }

    fn trigger_air_slam(&mut self, peak_altitude: f32, events: &mut SurvivorsStepEvents) {
        let p = self.player_pos;
        let mace_lv = self.weapon_level(SurvivorWeaponKind::Mace);
        let height_mult = 1.0 + (peak_altitude - 2.0).max(0.0) * 0.55;
        let mace_mult = if mace_lv > 0 {
            1.50 + 0.38 * mace_lv as f32
        } else {
            1.0
        };
        let slam_radius = (5.4 + peak_altitude * 0.35 + mace_lv as f32 * 0.45) * self.area_mult;
        let raw_dmg = 19.0 * height_mult * mace_mult * self.damage_mult;

        let attribution = if mace_lv > 0 {
            SurvivorWeaponKind::Mace
        } else {
            SurvivorWeaponKind::WindCharge
        };
        self.player_swing_timer = 0.36;
        self.player_swing_weapon = attribution;
        self.player_squash_y = 0.76;
        self.player_lean_pitch = 0.30;
        self.screen_shake = self.screen_shake.max((0.55 + peak_altitude * 0.08).min(1.15));

        Self::push_sound(
            events,
            "minecraft:item.mace.smash_ground_heavy",
            Some(p),
            1.0,
            0.90,
        );
        self.shockwaves.push(SurvivorShockwaveVfx {
            pos: p + Vec3::Y * 0.15,
            max_radius: slam_radius,
            age: 0.0,
            duration: 0.48,
            color: [255, 248, 220, 245],
            heavy: true,
        });
        self.spawn_spark_burst(p + Vec3::Y * 0.35, [255, 246, 210, 250], 20, 7.6);
        self.spawn_floating_number(
            p + Vec3::Y * 2.2,
            if mace_lv > 0 {
                "MACE AIR SLAM!".to_string()
            } else {
                "AIR SLAM!".to_string()
            },
            [255, 224, 88, 255],
            1.35,
        );

        let hit_ids = self.enemy_ids_in_radius(p, slam_radius);
        // Micro hitstop on heavy Mace Air-Slam for crunchy impact punch!
        self.hitstop_timer = self
            .hitstop_timer
            .max(if hit_ids.is_empty() { 0.030 } else { 0.042 });
        for eid in hit_ids {
            self.damage_enemy_with_flags(eid, raw_dmg, Some(attribution), 11.0, p, true, events);
        }
    }

    #[inline]
    fn player_facing_xz(&self) -> Vec2 {
        let r = self.player_yaw_deg.to_radians();
        Vec2::new(-r.sin(), r.cos()).normalize_or(Vec2::Y)
    }

    // ── All 10 Auto/Active Weapons ───────────────────────────────────────────

    fn step_weapons(&mut self, dt: f32, events: &mut SurvivorsStepEvents) {
        let has_blaze = self
            .weapons
            .iter()
            .any(|w| w.kind == SurvivorWeaponKind::BlazeOrbit);
        if has_blaze {
            let lv = self.weapon_level(SurvivorWeaponKind::BlazeOrbit) as f32;
            self.blaze_orbit_angle = (self.blaze_orbit_angle
                + dt * (2.6 + 0.25 * lv) * self.attack_speed_mult)
                % std::f32::consts::TAU;
        }

        // Update Companion Fox locomotion & XP magnet continuously
        if self.fox.active {
            self.step_companion_fox(dt, events);
        }

        // Tick each owned weapon independently
        let weapon_count = self.weapons.len();
        for idx in 0..weapon_count {
            self.weapons[idx].cooldown_remaining -= dt;
            if self.weapons[idx].cooldown_remaining > 0.0 {
                continue;
            }
            let kind = self.weapons[idx].kind;
            let level = self.weapons[idx].level;
            let fired = self.fire_weapon(kind, level, events);
            let cd = self.weapon_cooldown(kind, level);
            self.weapons[idx].cooldown_remaining = if fired { cd } else { 0.12 };
        }
    }

    fn weapon_cooldown(&self, kind: SurvivorWeaponKind, level: u32) -> f32 {
        let lv_scale = (1.0 - 0.045 * level.saturating_sub(1) as f32).max(0.55);
        let base = match kind {
            SurvivorWeaponKind::Sword => 0.92,
            SurvivorWeaponKind::Mace => 1.80,
            SurvivorWeaponKind::WindCharge => 2.35,
            SurvivorWeaponKind::GiantGlove => 1.60,
            SurvivorWeaponKind::CardDeck => 1.10,
            SurvivorWeaponKind::AbyssChains => 2.15,
            SurvivorWeaponKind::Pickaxe => 1.32,
            SurvivorWeaponKind::HunterBow => 0.88,
            SurvivorWeaponKind::BlazeOrbit => 0.34,
            SurvivorWeaponKind::CompanionFox => 0.85,
        };
        (base * lv_scale / self.attack_speed_mult).max(0.16)
    }

    fn weapon_base_damage(&self, kind: SurvivorWeaponKind, level: u32) -> f32 {
        let l = level.saturating_sub(1) as f32;
        let base = match kind {
            SurvivorWeaponKind::Sword => 11.0 + 3.8 * l,
            SurvivorWeaponKind::Mace => 18.0 + 6.0 * l,
            SurvivorWeaponKind::WindCharge => 8.5 + 3.0 * l,
            SurvivorWeaponKind::GiantGlove => 16.5 + 5.5 * l,
            SurvivorWeaponKind::CardDeck => 8.5 + 2.8 * l,
            SurvivorWeaponKind::AbyssChains => 12.5 + 4.2 * l,
            SurvivorWeaponKind::Pickaxe => 14.5 + 4.8 * l,
            SurvivorWeaponKind::HunterBow => 12.5 + 4.0 * l,
            SurvivorWeaponKind::BlazeOrbit => 9.5 + 3.2 * l,
            SurvivorWeaponKind::CompanionFox => 10.5 + 3.6 * l,
        };
        base * self.damage_mult
    }

    fn fire_weapon(
        &mut self,
        kind: SurvivorWeaponKind,
        level: u32,
        events: &mut SurvivorsStepEvents,
    ) -> bool {
        let p = self.player_pos;
        let dmg = self.weapon_base_damage(kind, level);
        let lv_f = level.saturating_sub(1) as f32;

        match kind {
            SurvivorWeaponKind::Sword => {
                let reach = (3.5 + 0.35 * lv_f) * self.area_mult;
                let Some((target_pos, _)) = self.nearest_enemy_in_range(p, reach + 1.2) else {
                    return false;
                };
                let dir = Vec2::new(target_pos.x - p.x, target_pos.z - p.z)
                    .normalize_or(self.player_facing_xz());
                let yaw = (-dir.x).atan2(dir.y).to_degrees();
                self.player_swing_timer = 0.28;
                self.player_swing_weapon = SurvivorWeaponKind::Sword;
                self.slashes.push(SurvivorSlashVfx {
                    pos: p + Vec3::Y * (0.95 + self.player_altitude),
                    yaw_deg: yaw,
                    radius: reach,
                    arc_deg: 145.0,
                    age: 0.0,
                    duration: 0.24,
                    color: [236, 248, 255, 235],
                });
                Self::push_sound(
                    events,
                    "minecraft:entity.player.attack.sweep",
                    Some(p),
                    0.85,
                    1.05,
                );
                let hit_ids = self.enemy_ids_in_cone(p, dir, reach, 75.0);
                for eid in hit_ids {
                    self.damage_enemy(eid, dmg, Some(kind), 4.6, p, events);
                }
                true
            }

            SurvivorWeaponKind::Mace => {
                let radius = (4.0 + 0.40 * lv_f) * self.area_mult;
                let hit_ids = self.enemy_ids_in_radius(p, radius);
                if hit_ids.is_empty() {
                    return false;
                }
                let air_bonus = 1.0 + self.player_altitude * 0.28;
                self.player_swing_timer = 0.32;
                self.player_swing_weapon = SurvivorWeaponKind::Mace;
                self.screen_shake = self.screen_shake.max(0.26);
                self.shockwaves.push(SurvivorShockwaveVfx {
                    pos: p + Vec3::Y * 0.2,
                    max_radius: radius,
                    age: 0.0,
                    duration: 0.36,
                    color: [255, 228, 138, 235],
                    heavy: true,
                });
                Self::push_sound(
                    events,
                    "minecraft:item.mace.smash_ground",
                    Some(p),
                    0.92,
                    0.95,
                );
                for eid in hit_ids {
                    self.damage_enemy(eid, dmg * air_bonus, Some(kind), 7.8, p, events);
                }
                true
            }

            SurvivorWeaponKind::WindCharge => {
                let radius = (4.3 + 0.45 * lv_f) * self.area_mult;
                let hit_ids = self.enemy_ids_in_radius(p, radius);
                if hit_ids.is_empty() {
                    return false;
                }
                self.shockwaves.push(SurvivorShockwaveVfx {
                    pos: p + Vec3::Y * (0.4 + self.player_altitude),
                    max_radius: radius,
                    age: 0.0,
                    duration: 0.34,
                    color: [228, 246, 255, 215],
                    heavy: false,
                });
                Self::push_sound(
                    events,
                    "minecraft:entity.wind_charge.wind_burst",
                    Some(p),
                    0.72,
                    1.18,
                );
                for eid in hit_ids {
                    self.damage_enemy(eid, dmg, Some(kind), 9.6, p, events);
                }
                true
            }

            SurvivorWeaponKind::GiantGlove => {
                let reach = (4.7 + 0.45 * lv_f) * self.area_mult;
                let Some((target_pos, _)) = self.nearest_enemy_in_range(p, reach + 0.6) else {
                    return false;
                };
                let dir = Vec2::new(target_pos.x - p.x, target_pos.z - p.z)
                    .normalize_or(self.player_facing_xz());
                let yaw = (-dir.x).atan2(dir.y).to_degrees();
                self.player_swing_timer = 0.30;
                self.player_swing_weapon = SurvivorWeaponKind::GiantGlove;
                self.screen_shake = self.screen_shake.max(0.24);
                self.slashes.push(SurvivorSlashVfx {
                    pos: p + Vec3::Y * (1.0 + self.player_altitude),
                    yaw_deg: yaw,
                    radius: reach,
                    arc_deg: 125.0,
                    age: 0.0,
                    duration: 0.28,
                    color: [255, 68, 72, 245],
                });
                Self::push_sound(
                    events,
                    "minecraft:entity.player.attack.knockback",
                    Some(p),
                    0.95,
                    0.82,
                );
                let hit_ids = self.enemy_ids_in_cone(p, dir, reach, 68.0);
                for eid in hit_ids {
                    self.damage_enemy(eid, dmg, Some(kind), 14.5, p, events);
                }
                true
            }

            SurvivorWeaponKind::CardDeck => {
                let Some((target_pos, _)) = self.nearest_enemy_in_range(p, 16.0) else {
                    return false;
                };
                let base_dir = Vec2::new(target_pos.x - p.x, target_pos.z - p.z)
                    .normalize_or(self.player_facing_xz());
                let base_angle = base_dir.y.atan2(base_dir.x);
                let card_count = (3 + level.saturating_sub(1).min(5)) as i32;
                let spread_rad = 10.5_f32.to_radians();
                let (roll_dmg, is_crit) = self.roll_crit(dmg);

                for i in 0..card_count {
                    let offset = (i as f32 - (card_count - 1) as f32 * 0.5) * spread_rad;
                    let ang = base_angle + offset;
                    let dir = Vec3::new(ang.cos(), 0.0, ang.sin());
                    let id = self.alloc_id();
                    self.projectiles.push(SurvivorProjectile {
                        id,
                        kind: SurvivorProjectileKind::RazorCard {
                            color_idx: (i as u8) % 4,
                        },
                        pos: p + Vec3::Y * (1.05 + self.player_altitude),
                        vel: dir * 18.5,
                        damage: roll_dmg,
                        crit: is_crit,
                        radius: 0.55 * self.area_mult.sqrt(),
                        pierce_left: 2 + level / 2,
                        from_player: true,
                        age: 0.0,
                        max_age: 1.35,
                        hit_ids: Vec::new(),
                    });
                }
                Self::push_sound(
                    events,
                    "minecraft:entity.snowball.throw",
                    Some(p),
                    0.75,
                    1.40,
                );
                true
            }

            SurvivorWeaponKind::AbyssChains => {
                let max_targets = (2 + level).clamp(3, 7) as usize;
                let chain_range = (9.0 + 0.65 * lv_f) * self.area_mult;
                let mut candidates: Vec<(u32, Vec3, f32)> = self
                    .enemies
                    .iter()
                    .filter(|e| e.alive)
                    .filter_map(|e| {
                        let d = Vec2::new(e.pos.x - p.x, e.pos.z - p.z).length();
                        (d <= chain_range).then_some((e.id, e.pos, d))
                    })
                    .collect();
                if candidates.is_empty() {
                    return false;
                }
                candidates.sort_by(|a, b| a.2.total_cmp(&b.2));
                candidates.truncate(max_targets);

                let mut points = Vec::with_capacity(candidates.len() + 1);
                points.push(p + Vec3::Y * (1.05 + self.player_altitude));
                let root_dur = 1.6 + 0.25 * level as f32;
                for (eid, epos, _) in &candidates {
                    points.push(*epos + Vec3::Y * 0.9);
                    if let Some(enemy) = self.enemies.iter_mut().find(|e| e.id == *eid) {
                        enemy.root_timer = enemy.root_timer.max(root_dur);
                    }
                    self.spawn_spark_burst(*epos + Vec3::Y * 0.9, [186, 82, 255, 245], 6, 3.2);
                    self.damage_enemy(*eid, dmg, Some(kind), 1.2, p, events);
                }
                self.chains.push(SurvivorChainVfx {
                    points,
                    age: 0.0,
                    duration: 0.45,
                });
                Self::push_sound(events, "minecraft:block.chain.place", Some(p), 0.9, 0.78);
                true
            }

            SurvivorWeaponKind::Pickaxe => {
                let reach = (3.4 + 0.32 * lv_f) * self.area_mult;
                let Some((target_pos, _)) = self.nearest_enemy_in_range(p, reach + 0.8) else {
                    return false;
                };
                let dir = Vec2::new(target_pos.x - p.x, target_pos.z - p.z)
                    .normalize_or(self.player_facing_xz());
                let yaw = (-dir.x).atan2(dir.y).to_degrees();
                self.player_swing_timer = 0.28;
                self.player_swing_weapon = SurvivorWeaponKind::Pickaxe;
                self.slashes.push(SurvivorSlashVfx {
                    pos: p + Vec3::Y * (1.0 + self.player_altitude),
                    yaw_deg: yaw,
                    radius: reach,
                    arc_deg: 105.0,
                    age: 0.0,
                    duration: 0.24,
                    color: [78, 242, 146, 235],
                });
                Self::push_sound(events, "minecraft:block.stone.break", Some(p), 0.82, 1.25);

                let hit_ids = self.enemy_ids_in_cone(p, dir, reach, 58.0);
                let mut emerald_dropped = false;
                for eid in hit_ids {
                    let armor_bonus = self
                        .enemies
                        .iter()
                        .find(|e| e.id == eid)
                        .map(|e| {
                            if e.kind == SurvivorEnemyKind::ArmoredZombie || e.kind.is_champion() {
                                1.35
                            } else {
                                1.0
                            }
                        })
                        .unwrap_or(1.0);
                    let pos_before = self
                        .enemies
                        .iter()
                        .find(|e| e.id == eid)
                        .map(|e| e.pos)
                        .unwrap_or(p);
                    self.damage_enemy(eid, dmg * armor_bonus, Some(kind), 5.5, p, events);
                    if !emerald_dropped && self.rand_f32() < (0.45 + self.luck_bonus * 0.25) {
                        emerald_dropped = true;
                        self.spawn_orb(pos_before, SurvivorOrbKind::Emerald, 1.0 + (level / 3) as f32);
                    }
                }
                true
            }

            SurvivorWeaponKind::HunterBow => {
                let target_pos = self
                    .enemies
                    .iter()
                    .filter(|e| e.alive)
                    .filter_map(|e| {
                        let d = Vec2::new(e.pos.x - p.x, e.pos.z - p.z).length();
                        if d > 19.0 {
                            return None;
                        }
                        // Prioritize Champions & ranged threats slightly
                        let prio = match e.kind {
                            SurvivorEnemyKind::RavagerChampion
                            | SurvivorEnemyKind::WardenChampion => d * 0.65,
                            SurvivorEnemyKind::Skeleton
                            | SurvivorEnemyKind::Witch
                            | SurvivorEnemyKind::Creeper => d * 0.80,
                            _ => d,
                        };
                        Some((prio, e.pos))
                    })
                    .min_by(|a, b| a.0.total_cmp(&b.0))
                    .map(|(_, pos)| pos);

                let Some(tpos) = target_pos else {
                    return false;
                };
                let base_dir = Vec2::new(tpos.x - p.x, tpos.z - p.z)
                    .normalize_or(self.player_facing_xz());
                let base_ang = base_dir.y.atan2(base_dir.x);
                let arrow_count = (1 + (level / 3).min(2)) as i32;
                let (roll_dmg, is_crit) = self.roll_crit(dmg);

                for i in 0..arrow_count {
                    let spread = (i as f32 - (arrow_count - 1) as f32 * 0.5) * 0.11;
                    let ang = base_ang + spread;
                    let dir = Vec3::new(ang.cos(), 0.0, ang.sin());
                    let id = self.alloc_id();
                    self.projectiles.push(SurvivorProjectile {
                        id,
                        kind: SurvivorProjectileKind::PlayerArrow,
                        pos: p + Vec3::Y * (1.15 + self.player_altitude),
                        vel: dir * 24.0,
                        damage: roll_dmg,
                        crit: is_crit,
                        radius: 0.45 * self.area_mult.sqrt(),
                        pierce_left: 1 + level / 2,
                        from_player: true,
                        age: 0.0,
                        max_age: 1.5,
                        hit_ids: Vec::new(),
                    });
                }
                Self::push_sound(
                    events,
                    "minecraft:entity.arrow.shoot",
                    Some(p),
                    0.82,
                    1.08,
                );
                true
            }

            SurvivorWeaponKind::BlazeOrbit => {
                let orb_count = (2 + (level / 2).min(4)) as usize;
                let orbit_r = (2.65 + 0.28 * lv_f) * self.area_mult;
                let hit_r = 1.35 * self.area_mult;
                let mut hit_any = false;
                let mut scorched: Vec<u32> = Vec::new();

                for i in 0..orb_count {
                    let ang = self.blaze_orbit_angle
                        + (i as f32 / orb_count as f32) * std::f32::consts::TAU;
                    let fpos = Vec3::new(
                        p.x + ang.cos() * orbit_r,
                        p.y + 1.0 + self.player_altitude,
                        p.z + ang.sin() * orbit_r,
                    );
                    for eid in self.enemy_ids_in_radius(fpos, hit_r) {
                        if !scorched.contains(&eid) {
                            scorched.push(eid);
                            hit_any = true;
                        }
                    }
                }
                if !hit_any {
                    return false;
                }
                Self::push_sound(
                    events,
                    "minecraft:entity.blaze.shoot",
                    Some(p),
                    0.48,
                    1.25,
                );
                for eid in scorched {
                    let epos = self
                        .enemies
                        .iter()
                        .find(|e| e.id == eid)
                        .map(|e| e.pos)
                        .unwrap_or(p);
                    self.spawn_spark_burst(epos + Vec3::Y * 0.8, [255, 136, 32, 245], 5, 3.0);
                    self.damage_enemy(eid, dmg, Some(kind), 2.6, p, events);
                }
                true
            }

            SurvivorWeaponKind::CompanionFox => {
                // Fox bite is handled in step_companion_fox; here trigger an active lunge bite if close
                let fox_pos = self.fox.pos;
                let hit_ids = self.enemy_ids_in_radius(fox_pos, 2.2 * self.area_mult);
                let Some(&eid) = hit_ids.first() else {
                    return false;
                };
                self.spawn_spark_burst(fox_pos + Vec3::Y * 0.5, [255, 152, 64, 240], 6, 3.2);
                Self::push_sound(
                    events,
                    "minecraft:entity.fox.bite",
                    Some(fox_pos),
                    0.7,
                    1.15,
                );
                self.damage_enemy(eid, dmg, Some(kind), 3.2, fox_pos, events);
                true
            }
        }
    }

    fn step_companion_fox(&mut self, dt: f32, _events: &mut SurvivorsStepEvents) {
        self.fox.bite_cooldown = (self.fox.bite_cooldown - dt).max(0.0);
        let fox_lv = self.weapon_level(SurvivorWeaponKind::CompanionFox) as f32;
        let fox_pos = self.fox.pos;

        // Target nearest enemy within 12 blocks of player, else orbit playfully near player
        let target = self
            .nearest_enemy_in_range(self.player_pos, 12.0)
            .map(|(pos, _)| pos)
            .unwrap_or_else(|| {
                let ang = self.elapsed_s * 1.9 + 1.2;
                self.player_pos + Vec3::new(ang.cos() * 2.4, 0.0, ang.sin() * 2.4)
            });

        let delta = Vec2::new(target.x - fox_pos.x, target.z - fox_pos.z);
        let dist = delta.length();
        if dist > 0.35 {
            let dir = delta / dist;
            let fox_speed = 9.5 + 0.6 * fox_lv;
            let step = (fox_speed * dt).min(dist);
            self.fox.pos.x += dir.x * step;
            self.fox.pos.z += dir.y * step;
            self.fox.yaw_deg = (-dir.x).atan2(dir.y).to_degrees();
        }
        self.fox.pos.y = self.ground_y_at(self.fox.pos.x, self.fox.pos.z);

        // Fox fetches nearby XP orbs toward the hero!
        let fetch_r2 = (3.4 + 0.45 * fox_lv).powi(2);
        let fp = self.fox.pos;
        for orb in &mut self.orbs {
            let d2 = Vec2::new(orb.pos.x - fp.x, orb.pos.z - fp.z).length_squared();
            if d2 <= fetch_r2 {
                orb.magnetizing = true;
            }
        }
    }

    // ── Projectiles ──────────────────────────────────────────────────────────

    fn step_projectiles(&mut self, dt: f32, events: &mut SurvivorsStepEvents) {
        let mut idx = 0;
        while idx < self.projectiles.len() {
            self.projectiles[idx].age += dt;
            let vel = self.projectiles[idx].vel;
            self.projectiles[idx].pos += vel * dt;

            let expired = self.projectiles[idx].age >= self.projectiles[idx].max_age;
            let mut remove = expired;

            if !remove && self.projectiles[idx].from_player {
                let ppos = self.projectiles[idx].pos;
                let prad = self.projectiles[idx].radius;
                let pdmg = self.projectiles[idx].damage;
                let is_crit = self.projectiles[idx].crit;
                let pkind = self.projectiles[idx].kind;
                let attr = match pkind {
                    SurvivorProjectileKind::RazorCard { .. } => Some(SurvivorWeaponKind::CardDeck),
                    SurvivorProjectileKind::PlayerArrow => Some(SurvivorWeaponKind::HunterBow),
                    _ => None,
                };

                // Find first alive enemy intersecting this projectile that hasn't been hit yet
                let mut hit_eid = None;
                for enemy in &self.enemies {
                    if !enemy.alive || self.projectiles[idx].hit_ids.contains(&enemy.id) {
                        continue;
                    }
                    let d = Vec2::new(enemy.pos.x - ppos.x, enemy.pos.z - ppos.z).length();
                    if d <= enemy.radius + prad {
                        hit_eid = Some(enemy.id);
                        break;
                    }
                }

                if let Some(eid) = hit_eid {
                    self.projectiles[idx].hit_ids.push(eid);
                    self.damage_enemy_exact(eid, pdmg, is_crit, attr, 3.0, ppos, events);
                    if self.projectiles[idx].pierce_left == 0 {
                        remove = true;
                    } else {
                        self.projectiles[idx].pierce_left -= 1;
                    }
                }
            } else if !remove {
                // Enemy projectile vs player
                let ppos = self.projectiles[idx].pos;
                let prad = self.projectiles[idx].radius;
                let pdmg = self.projectiles[idx].damage;
                let pkind = self.projectiles[idx].kind;
                let d = Vec2::new(self.player_pos.x - ppos.x, self.player_pos.z - ppos.z).length();
                if d <= 0.65 + prad && self.player_altitude < 1.6 {
                    if pkind == SurvivorProjectileKind::WitchPotion {
                        self.spawn_spark_burst(ppos, [120, 235, 88, 240], 10, 3.6);
                        Self::push_sound(
                            events,
                            "minecraft:entity.splash_potion.break",
                            Some(ppos),
                            0.8,
                            1.0,
                        );
                    }
                    self.damage_player(pdmg, events);
                    remove = true;
                }
            }

            if remove {
                self.projectiles.swap_remove(idx);
            } else {
                idx += 1;
            }
        }
    }

    // ── Escalating Wave Director & Champion Bosses ───────────────────────────

    fn step_wave_director(&mut self, dt: f32, events: &mut SurvivorsStepEvents) {
        let new_wave = 1 + (self.elapsed_s / 30.0) as u32;
        if new_wave > self.wave_number {
            self.wave_number = new_wave;
            self.announcement_title = format!("WAVE {} · THE HORDE GROWS", self.wave_number);
            self.announcement_subtitle = match self.wave_number {
                2 => "Skeleton archers & Creepers enter the Overworld!".to_string(),
                3 => "Armored Zombies & Ravager Champions approach!".to_string(),
                4 => "Pillagers & Witches join the onslaught!".to_string(),
                _ => "Endermen & Deep Dark Champions stalk the arena!".to_string(),
            };
            self.announcement_timer = 3.0;
        }

        // Champion Boss Spawn Schedule: 60s Ravager, 120s Warden, then recurring every 95s!
        if self.elapsed_s >= self.next_champion_time_s {
            let champ_kind = if self.champion_count_spawned.is_multiple_of(2) {
                SurvivorEnemyKind::RavagerChampion
            } else {
                SurvivorEnemyKind::WardenChampion
            };
            self.champion_count_spawned += 1;
            self.next_champion_time_s = if self.champion_count_spawned == 1 {
                120.0
            } else {
                (self.next_champion_time_s + 95.0).max(self.elapsed_s + 95.0)
            };

            let angle = self.rand_range(0.0, std::f32::consts::TAU);
            self.spawn_enemy_at_angle(champ_kind, angle, 10.5);
            // Spawn a dramatic 10-mob Champion escort swarm at 8.5..12.5 blocks!
            for k in 0..10 {
                let escort_ang =
                    angle + (k as f32 - 4.5) * 0.26 + self.rand_range(-0.08, 0.08);
                let escort_dist = self.rand_range(8.5, 12.5);
                let escort_kind = match k % 3 {
                    0 => SurvivorEnemyKind::Pillager,
                    1 => SurvivorEnemyKind::ArmoredZombie,
                    _ => SurvivorEnemyKind::Spider,
                };
                self.spawn_enemy_at_angle(escort_kind, escort_ang, escort_dist);
            }

            self.announcement_title = format!("{} HAS ARRIVED!", champ_kind.display_name().to_uppercase());
            self.announcement_subtitle =
                "Defeat the Champion for a massive Treasure Chest & Emerald burst!".to_string();
            self.announcement_timer = 4.2;
            self.screen_shake = self.screen_shake.max(0.65);

            match champ_kind {
                SurvivorEnemyKind::RavagerChampion => {
                    Self::push_sound(events, "minecraft:entity.ravager.roar", None, 1.0, 0.90);
                    Self::push_sound(events, "minecraft:entity.warden.emerge", None, 0.75, 0.95);
                }
                _ => {
                    Self::push_sound(events, "minecraft:entity.warden.roar", None, 1.0, 0.85);
                    Self::push_sound(events, "minecraft:entity.warden.emerge", None, 0.90, 0.90);
                }
            }
        }

        // Continuous escalating wave pack bursts (3..=6 mobs/burst, scaling 3.2/s -> 10.5/s by 2:30)
        let alive_count = self.enemies.iter().filter(|e| e.alive).count();
        if alive_count >= MAX_ACTIVE_ENEMIES {
            return;
        }
        let ramp_t = (self.elapsed_s / 150.0).clamp(0.0, 1.0);
        let base_rate = 3.2 + ramp_t * (10.5 - 3.2);
        let rate = base_rate
            * self.config.difficulty.spawn_mult()
            * self.config.spawn_rate_mult.max(0.25);
        self.spawn_accumulator += rate * dt;

        let base_pack = (3 + (self.elapsed_s / 45.0) as usize).clamp(3, 6);
        let mut spawned_this_tick = 0usize;
        while self.spawn_accumulator >= base_pack as f32
            && alive_count + spawned_this_tick < MAX_ACTIVE_ENEMIES
            && spawned_this_tick < 12
        {
            let target_pack = if base_pack < 6 && self.rand_f32() < 0.35 {
                base_pack + 1
            } else {
                base_pack
            };
            let room = MAX_ACTIVE_ENEMIES - (alive_count + spawned_this_tick);
            let burst = target_pack.min(room).min(12 - spawned_this_tick);
            if burst == 0 {
                break;
            }
            self.spawn_accumulator = (self.spawn_accumulator - burst as f32).max(0.0);

            let pack_angle = self.rand_range(0.0, std::f32::consts::TAU);
            let pack_dist = self.rand_range(12.0, 17.8);
            let lead_kind = self.pick_wave_enemy_kind();
            for m in 0..burst {
                let kind = if m < 2 || self.rand_f32() < 0.65 {
                    lead_kind
                } else {
                    self.pick_wave_enemy_kind()
                };
                let ang = pack_angle + self.rand_range(-0.24, 0.24);
                let dist = (pack_dist + self.rand_range(-1.6, 1.8)).clamp(10.5, 19.5);
                self.spawn_enemy_at_angle(kind, ang, dist);
                spawned_this_tick += 1;
            }
        }
    }

    fn pick_wave_enemy_kind(&mut self) -> SurvivorEnemyKind {
        let t = self.elapsed_s;
        let r = self.rand_f32();
        if t < 25.0 {
            if r < 0.72 {
                SurvivorEnemyKind::Zombie
            } else {
                SurvivorEnemyKind::Spider
            }
        } else if t < 45.0 {
            if r < 0.48 {
                SurvivorEnemyKind::Zombie
            } else if r < 0.76 {
                SurvivorEnemyKind::Spider
            } else {
                SurvivorEnemyKind::Skeleton
            }
        } else if t < 65.0 {
            if r < 0.34 {
                SurvivorEnemyKind::Zombie
            } else if r < 0.56 {
                SurvivorEnemyKind::Spider
            } else if r < 0.80 {
                SurvivorEnemyKind::Skeleton
            } else {
                SurvivorEnemyKind::Creeper
            }
        } else if t < 115.0 {
            if r < 0.22 {
                SurvivorEnemyKind::Zombie
            } else if r < 0.38 {
                SurvivorEnemyKind::ArmoredZombie
            } else if r < 0.54 {
                SurvivorEnemyKind::Spider
            } else if r < 0.72 {
                SurvivorEnemyKind::Skeleton
            } else if r < 0.86 {
                SurvivorEnemyKind::Creeper
            } else {
                SurvivorEnemyKind::Pillager
            }
        } else if r < 0.16 {
            SurvivorEnemyKind::Zombie
        } else if r < 0.32 {
            SurvivorEnemyKind::ArmoredZombie
        } else if r < 0.44 {
            SurvivorEnemyKind::Spider
        } else if r < 0.58 {
            SurvivorEnemyKind::Skeleton
        } else if r < 0.70 {
            SurvivorEnemyKind::Creeper
        } else if r < 0.82 {
            SurvivorEnemyKind::Pillager
        } else if r < 0.91 {
            SurvivorEnemyKind::Witch
        } else {
            SurvivorEnemyKind::Enderman
        }
    }

    fn spawn_enemy_at_angle(&mut self, kind: SurvivorEnemyKind, angle: f32, dist: f32) {
        let min_x = self.origin.x as f32 - ARENA_PLAYABLE_LIMIT;
        let max_x = self.origin.x as f32 + ARENA_PLAYABLE_LIMIT;
        let min_z = self.origin.z as f32 - ARENA_PLAYABLE_LIMIT;
        let max_z = self.origin.z as f32 + ARENA_PLAYABLE_LIMIT;

        let x = (self.player_pos.x + angle.cos() * dist).clamp(min_x, max_x);
        let z = (self.player_pos.z + angle.sin() * dist).clamp(min_z, max_z);
        let y = self.ground_y_at(x, z);
        self.spawn_enemy_at(kind, Vec3::new(x, y, z));
    }

    fn spawn_enemy_at(&mut self, kind: SurvivorEnemyKind, pos: Vec3) {
        let time_scale = 1.0 + self.elapsed_s * 0.0045;
        let hp_mult = self.config.difficulty.hp_mult() * time_scale;
        let dmg_mult = self.config.difficulty.dmg_mult() * (1.0 + self.elapsed_s * 0.002);

        let (base_hp, speed, contact_dmg, xp, radius) = match kind {
            SurvivorEnemyKind::Zombie => (22.0, 2.85, 2.2, 6.0, 0.55),
            SurvivorEnemyKind::ArmoredZombie => (54.0, 2.65, 3.2, 13.0, 0.60),
            SurvivorEnemyKind::Spider => (16.0, 4.15, 2.0, 6.5, 0.62),
            SurvivorEnemyKind::Skeleton => (20.0, 2.95, 2.0, 9.0, 0.52),
            SurvivorEnemyKind::Creeper => (24.0, 3.35, 6.5, 11.0, 0.55),
            SurvivorEnemyKind::Pillager => (34.0, 3.10, 2.8, 12.0, 0.56),
            SurvivorEnemyKind::Witch => (38.0, 2.80, 2.4, 15.0, 0.56),
            SurvivorEnemyKind::Enderman => (58.0, 4.45, 4.2, 18.0, 0.60),
            SurvivorEnemyKind::RavagerChampion => (290.0, 3.30, 5.5, 95.0, 1.25),
            SurvivorEnemyKind::WardenChampion => (460.0, 3.15, 7.2, 140.0, 1.20),
        };

        let hp = (base_hp * hp_mult).round();
        let id = self.alloc_id();
        let attack_cooldown = self.rand_range(0.4, 1.2);
        self.enemies.push(SurvivorEnemy {
            id,
            kind,
            pos,
            vel: Vec3::ZERO,
            yaw_deg: 0.0,
            hp,
            max_hp: hp,
            speed,
            contact_damage: contact_dmg * dmg_mult,
            xp_value: xp,
            radius,
            attack_cooldown,
            hit_flash: 0.0,
            knockback_y: 0.0,
            knockback_vy: 0.0,
            hurt_tilt_deg: 0.0,
            squash: 1.0,
            dying: false,
            death_timer: 0.0,
            root_timer: 0.0,
            fuse_timer: 0.0,
            alive: true,
            horizon_entity_id: None,
        });
    }

    // ── Random Overworld Chest Spawner ───────────────────────────────────────

    fn step_chest_spawner(&mut self, dt: f32, events: &mut SurvivorsStepEvents) {
        for chest in &mut self.chests {
            chest.spawn_age += dt;
            if chest.open_anim > 0.0 {
                chest.open_anim = (chest.open_anim - dt * 2.0).max(0.0);
            }
        }
        let active_unopened = self.chests.iter().filter(|c| !c.opened).count();
        if active_unopened >= MAX_ACTIVE_CHESTS {
            return;
        }
        self.chest_spawn_timer -= dt;
        if self.chest_spawn_timer > 0.0 {
            return;
        }
        self.chest_spawn_timer = 25.0;

        for _ in 0..12 {
            let ang = self.rand_range(0.0, std::f32::consts::TAU);
            let dist = self.rand_range(12.0, 34.0);
            let rx = ((self.player_pos.x + ang.cos() * dist).round() as i32 - self.origin.x)
                .clamp(-44, 44);
            let rz = ((self.player_pos.z + ang.sin() * dist).round() as i32 - self.origin.z)
                .clamp(-44, 44);
            let tile = overworld_tile_kind(rx, rz);
            if matches!(tile, OverworldTileKind::Water | OverworldTileKind::Campfire) {
                continue;
            }
            let h = overworld_surface_height(rx, rz);
            let cell = IVec3::new(self.origin.x + rx, self.origin.y + h + 1, self.origin.z + rz);
            if self.chests.iter().any(|c| !c.opened && c.cell == cell) {
                continue;
            }
            let rarity = self.roll_chest_rarity();
            self.spawn_chest_at_cell(cell, rarity, events);
            break;
        }
    }

    fn spawn_chest_at_cell(
        &mut self,
        cell: IVec3,
        rarity: CardRarity,
        events: &mut SurvivorsStepEvents,
    ) {
        let pos = Vec3::new(cell.x as f32 + 0.5, cell.y as f32, cell.z as f32 + 0.5);
        let id = self.alloc_id();
        self.chests.push(SurvivorWorldChest {
            id,
            cell,
            pos,
            rarity,
            opened: false,
            open_anim: 0.0,
            spawn_age: 0.0,
        });
        events.block_edits.push((cell, "minecraft:chest".to_string()));
        self.spawn_spark_burst(pos + Vec3::Y * 0.7, [255, 224, 96, 245], 12, 3.8);
        Self::push_sound(
            events,
            "minecraft:block.amethyst_block.chime",
            Some(pos),
            0.65,
            1.15,
        );
    }

    // ── Enemy AI, Separation, Creeper Fuses, Ranged Fire & Contact Damage ───

    fn step_enemies(&mut self, sim_dt: f32, real_dt: f32, events: &mut SurvivorsStepEvents) {
        let p = self.player_pos;
        let count = self.enemies.len();

        // Build O(N) 2D spatial hash grid (cell size 1.6 blocks) for smooth 140-mob horde separation
        let positions: Vec<(Vec3, f32, bool, i32, i32)> = self
            .enemies
            .iter()
            .map(|e| {
                let cx = (e.pos.x / SPATIAL_CELL_SIZE).floor() as i32;
                let cz = (e.pos.z / SPATIAL_CELL_SIZE).floor() as i32;
                (e.pos, e.radius, e.alive, cx, cz)
            })
            .collect();

        let mut bucket_head = [u32::MAX; SPATIAL_BUCKETS];
        let mut next_in_bucket = vec![u32::MAX; count];
        for (i, &(_, _, alive, cx, cz)) in positions.iter().enumerate() {
            if !alive {
                continue;
            }
            let b = spatial_cell_hash(cx, cz);
            next_in_bucket[i] = bucket_head[b];
            bucket_head[b] = i as u32;
        }

        let mut creeper_blasts: Vec<(usize, Vec3, f32)> = Vec::new();
        let mut pending_projectiles: Vec<SurvivorProjectile> = Vec::new();
        let mut player_hits: Vec<f32> = Vec::new();
        let mut enderman_blinks: Vec<Vec3> = Vec::new();

        for i in 0..count {
            // Tick visual hit flash, knockback hop, hurt-tilt & squash for both alive & dying mobs
            self.enemies[i].hit_flash = (self.enemies[i].hit_flash - real_dt).max(0.0);

            if self.enemies[i].knockback_y > 0.0 || self.enemies[i].knockback_vy > 0.0 {
                self.enemies[i].knockback_vy -= 22.0 * sim_dt;
                self.enemies[i].knockback_y += self.enemies[i].knockback_vy * sim_dt;
                if self.enemies[i].knockback_y <= 0.0 {
                    self.enemies[i].knockback_y = 0.0;
                    self.enemies[i].knockback_vy = 0.0;
                }
            }

            let tilt_decay = (-11.0 * real_dt).exp();
            self.enemies[i].hurt_tilt_deg *= tilt_decay;
            if self.enemies[i].hurt_tilt_deg.abs() < 0.08 {
                self.enemies[i].hurt_tilt_deg = 0.0;
            }
            let sq_alpha = 1.0 - (-14.0 * real_dt).exp();
            self.enemies[i].squash += (1.0 - self.enemies[i].squash) * sq_alpha;

            if !self.enemies[i].alive {
                if self.enemies[i].dying {
                    self.enemies[i].death_timer = (self.enemies[i].death_timer - real_dt).max(0.0);
                    if self.enemies[i].death_timer <= 0.0 {
                        self.enemies[i].dying = false;
                    }
                }
                continue;
            }

            self.enemies[i].root_timer = (self.enemies[i].root_timer - sim_dt).max(0.0);
            self.enemies[i].attack_cooldown = (self.enemies[i].attack_cooldown - sim_dt).max(0.0);

            let epos = self.enemies[i].pos;
            let ekind = self.enemies[i].kind;
            let eradius = self.enemies[i].radius;
            let to_player = Vec2::new(p.x - epos.x, p.z - epos.z);
            let dist = to_player.length();
            let dir = if dist > 1e-4 {
                to_player / dist
            } else {
                Vec2::Y
            };
            self.enemies[i].yaw_deg = (-dir.x).atan2(dir.y).to_degrees();

            // Creeper fuse logic
            if ekind == SurvivorEnemyKind::Creeper
                && (dist <= 2.9 || self.enemies[i].fuse_timer > 0.0)
            {
                if self.enemies[i].fuse_timer == 0.0 {
                    Self::push_sound(
                        events,
                        "minecraft:entity.creeper.primed",
                        Some(epos),
                        0.95,
                        1.0,
                    );
                }
                self.enemies[i].fuse_timer += sim_dt;
                if self.enemies[i].fuse_timer >= 1.35 {
                    creeper_blasts.push((i, epos, self.enemies[i].contact_damage * 1.45));
                    continue;
                }
            }

            // Ranged mobs: Skeleton, Pillager, Witch
            let is_ranged = matches!(
                ekind,
                SurvivorEnemyKind::Skeleton
                    | SurvivorEnemyKind::Pillager
                    | SurvivorEnemyKind::Witch
            );
            let desired_range = match ekind {
                SurvivorEnemyKind::Skeleton => 10.5,
                SurvivorEnemyKind::Pillager => 9.5,
                SurvivorEnemyKind::Witch => 8.5,
                _ => 0.0,
            };

            if is_ranged && dist <= desired_range + 3.5 && self.enemies[i].attack_cooldown <= 0.0 {
                let (pkind, speed, snd, cd) = match ekind {
                    SurvivorEnemyKind::Witch => (
                        SurvivorProjectileKind::WitchPotion,
                        10.5,
                        "minecraft:entity.witch.throw",
                        2.9,
                    ),
                    SurvivorEnemyKind::Pillager => (
                        SurvivorProjectileKind::EnemyArrow,
                        14.0,
                        "minecraft:item.crossbow.shoot",
                        2.5,
                    ),
                    _ => (
                        SurvivorProjectileKind::EnemyArrow,
                        13.0,
                        "minecraft:entity.skeleton.shoot",
                        2.6,
                    ),
                };
                self.enemies[i].attack_cooldown = cd;
                Self::push_sound(events, snd, Some(epos), 0.72, 1.0);
                let id = self.alloc_id();
                pending_projectiles.push(SurvivorProjectile {
                    id,
                    kind: pkind,
                    pos: epos + Vec3::Y * 1.15,
                    vel: Vec3::new(dir.x * speed, 0.0, dir.y * speed),
                    damage: self.enemies[i].contact_damage,
                    crit: false,
                    radius: 0.42,
                    pierce_left: 0,
                    from_player: false,
                    age: 0.0,
                    max_age: 2.2,
                    hit_ids: Vec::new(),
                });
            }

            // Enderman periodic short blink closer
            if ekind == SurvivorEnemyKind::Enderman
                && self.enemies[i].root_timer <= 0.0
                && dist > 7.0
                && dist < 18.0
                && self.enemies[i].attack_cooldown <= 0.0
            {
                self.enemies[i].attack_cooldown = 4.2;
                let nx = (epos.x + dir.x * 5.0).clamp(
                    self.origin.x as f32 - ARENA_PLAYABLE_LIMIT,
                    self.origin.x as f32 + ARENA_PLAYABLE_LIMIT,
                );
                let nz = (epos.z + dir.y * 5.0).clamp(
                    self.origin.z as f32 - ARENA_PLAYABLE_LIMIT,
                    self.origin.z as f32 + ARENA_PLAYABLE_LIMIT,
                );
                let ny = self.ground_y_at(nx, nz);
                self.enemies[i].pos = Vec3::new(nx, ny, nz);
                enderman_blinks.push(self.enemies[i].pos);
                Self::push_sound(
                    events,
                    "minecraft:entity.enderman.teleport",
                    Some(self.enemies[i].pos),
                    0.7,
                    0.9,
                );
            }

            // O(1) expected spatial hash grid neighborhood separation!
            let (_, _, _, my_cx, my_cz) = positions[i];
            let span = if eradius > 0.9 { 2 } else { 1 };
            let mut sep = Vec2::ZERO;
            for dz in -span..=span {
                for dx in -span..=span {
                    let ncx = my_cx + dx;
                    let ncz = my_cz + dz;
                    let mut cur = bucket_head[spatial_cell_hash(ncx, ncz)];
                    while cur != u32::MAX {
                        let j = cur as usize;
                        cur = next_in_bucket[j];
                        if j == i {
                            continue;
                        }
                        let (opos, orad, _, ocx, ocz) = positions[j];
                        if ocx != ncx || ocz != ncz {
                            continue;
                        }
                        let diff = Vec2::new(epos.x - opos.x, epos.z - opos.z);
                        let min_d = eradius + orad + 0.15;
                        let d2 = diff.length_squared();
                        if d2 > 1e-5 && d2 < min_d * min_d {
                            let d = d2.sqrt();
                            sep += (diff / d) * ((min_d - d) * 4.5);
                        } else if d2 <= 1e-5 {
                            let ang = ((i.wrapping_mul(37) ^ j.wrapping_mul(17)) as f32) * 0.7;
                            sep += Vec2::new(ang.cos(), ang.sin()) * 2.0;
                        }
                    }
                }
            }

            let move_factor = if self.enemies[i].root_timer > 0.0 {
                0.0
            } else if is_ranged && dist < desired_range {
                0.18
            } else if ekind == SurvivorEnemyKind::Creeper && self.enemies[i].fuse_timer > 0.0 {
                0.35
            } else {
                1.0
            };

            let steer = dir * (self.enemies[i].speed * move_factor) + sep.clamp_length_max(4.5);
            // Exponentially damp knockback velocity in `vel`
            let kb_decay = (-8.5 * sim_dt).exp();
            self.enemies[i].vel.x *= kb_decay;
            self.enemies[i].vel.z *= kb_decay;

            let min_x = self.origin.x as f32 - (ARENA_PLAYABLE_LIMIT + 2.0);
            let max_x = self.origin.x as f32 + (ARENA_PLAYABLE_LIMIT + 2.0);
            let min_z = self.origin.z as f32 - (ARENA_PLAYABLE_LIMIT + 2.0);
            let max_z = self.origin.z as f32 + (ARENA_PLAYABLE_LIMIT + 2.0);

            let nx = (self.enemies[i].pos.x + (steer.x + self.enemies[i].vel.x) * sim_dt)
                .clamp(min_x, max_x);
            let nz = (self.enemies[i].pos.z + (steer.y + self.enemies[i].vel.z) * sim_dt)
                .clamp(min_z, max_z);
            let ny = self.ground_y_at(nx, nz);
            self.enemies[i].pos = Vec3::new(nx, ny, nz);

            // Melee contact damage
            if !is_ranged
                && ekind != SurvivorEnemyKind::Creeper
                && dist <= eradius + 0.58
                && self.player_altitude < 1.35
                && self.enemies[i].attack_cooldown <= 0.0
            {
                self.enemies[i].attack_cooldown = 0.85;
                player_hits.push(self.enemies[i].contact_damage);
            }
        }

        self.projectiles.extend(pending_projectiles);
        for bp in enderman_blinks {
            self.spawn_spark_burst(bp + Vec3::Y * 1.1, [186, 72, 255, 240], 8, 3.6);
        }

        // Resolve Creeper explosions
        for (idx, bpos, bdmg) in creeper_blasts {
            if idx < self.enemies.len() {
                self.enemies[idx].alive = false;
                self.enemies[idx].dying = false;
                self.enemies[idx].hp = 0.0;
            }
            Self::push_sound(
                events,
                "minecraft:entity.generic.explode",
                Some(bpos),
                1.0,
                0.95,
            );
            self.screen_shake = self.screen_shake.max(0.55);
            self.shockwaves.push(SurvivorShockwaveVfx {
                pos: bpos + Vec3::Y * 0.3,
                max_radius: 4.0,
                age: 0.0,
                duration: 0.36,
                color: [255, 112, 56, 240],
                heavy: true,
            });
            self.spawn_spark_burst(bpos + Vec3::Y * 0.6, [255, 148, 64, 245], 16, 6.2);
            self.spawn_death_smoke_ring(bpos, false);

            let pd = Vec2::new(self.player_pos.x - bpos.x, self.player_pos.z - bpos.z).length();
            if pd <= 3.7 && self.player_altitude < 2.5 {
                player_hits.push(bdmg);
            }
        }

        // Apply incoming hits to player (with Armor, Protection, Absorption & Totem of Undying!)
        for dmg in player_hits {
            self.damage_player(dmg, events);
            if self.phase != SurvivorsPhase::Playing {
                break;
            }
        }

        // Retain alive enemies, enemies playing their 0.35s death-topple, or entities awaiting host despawn
        self.enemies
            .retain(|e| e.alive || e.dying || e.horizon_entity_id.is_some());
    }

    fn damage_player(&mut self, raw_damage: f32, events: &mut SurvivorsStepEvents) {
        if self.invuln_timer > 0.0 || self.phase != SurvivorsPhase::Playing {
            return;
        }
        let armor = self.total_armor();
        let armor_mitigation = (armor / (armor + 22.0)).min(0.75);
        let final_dmg =
            (raw_damage * (1.0 - armor_mitigation) * (1.0 - self.damage_reduction_pct)).max(0.5);

        self.invuln_timer = 0.55;
        self.hurt_flash = 0.75;
        self.screen_shake = self.screen_shake.max(0.32);

        let mut remaining = final_dmg;
        if self.absorption_hp > 0.0 {
            let absorbed = self.absorption_hp.min(remaining);
            self.absorption_hp -= absorbed;
            remaining -= absorbed;
        }
        self.hp -= remaining;

        Self::push_sound(
            events,
            "minecraft:entity.player.hurt",
            Some(self.player_pos),
            0.95,
            1.0,
        );
        self.spawn_floating_number(
            self.player_pos + Vec3::Y * 1.9,
            format!("-{:.1}", final_dmg),
            [255, 76, 76, 255],
            1.05,
        );

        if self.hp <= 0.0 {
            if self.totems > 0 {
                // TOTEM OF UNDYING REVIVE!
                self.totems -= 1;
                self.totem_pop_timer = 1.45;
                self.hp = (self.max_hp * 0.55).max(8.0);
                self.absorption_hp = self.absorption_hp.max(8.0);
                self.invuln_timer = 2.2;
                self.hurt_flash = 0.0;
                self.screen_shake = 0.90;

                let p = self.player_pos;
                Self::push_sound(events, "minecraft:item.totem.use", Some(p), 1.0, 1.0);
                self.shockwaves.push(SurvivorShockwaveVfx {
                    pos: p + Vec3::Y * 0.35,
                    max_radius: 7.5,
                    age: 0.0,
                    duration: 0.55,
                    color: [255, 224, 72, 245],
                    heavy: true,
                });
                self.spawn_spark_burst(p + Vec3::Y * 1.0, [255, 232, 78, 255], 16, 7.0);
                self.spawn_spark_burst(p + Vec3::Y * 1.0, [86, 246, 128, 255], 14, 6.2);
                self.spawn_floating_number(
                    p + Vec3::Y * 2.4,
                    "TOTEM SAVED!".to_string(),
                    [255, 232, 84, 255],
                    1.45,
                );

                // Blast back all mobs within 7 blocks
                let near_ids = self.enemy_ids_in_radius(p, 7.0);
                for eid in near_ids {
                    self.knockback_enemy(eid, p, 14.0);
                }
            } else {
                self.hp = 0.0;
                self.phase = SurvivorsPhase::GameOver;
                Self::push_sound(
                    events,
                    "minecraft:entity.player.death",
                    Some(self.player_pos),
                    1.0,
                    0.95,
                );
            }
        }
    }

    // ── Combat Damage, Crits, Kills & Drops ──────────────────────────────────

    fn roll_crit(&mut self, base_dmg: f32) -> (f32, bool) {
        if self.rand_f32() < self.crit_chance {
            (base_dmg * self.crit_damage_mult, true)
        } else {
            (base_dmg, false)
        }
    }

    fn damage_enemy(
        &mut self,
        enemy_id: u32,
        base_damage: f32,
        weapon: Option<SurvivorWeaponKind>,
        knockback: f32,
        source_pos: Vec3,
        events: &mut SurvivorsStepEvents,
    ) {
        self.damage_enemy_with_flags(
            enemy_id,
            base_damage,
            weapon,
            knockback,
            source_pos,
            false,
            events,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn damage_enemy_with_flags(
        &mut self,
        enemy_id: u32,
        base_damage: f32,
        weapon: Option<SurvivorWeaponKind>,
        knockback: f32,
        source_pos: Vec3,
        air_slam: bool,
        events: &mut SurvivorsStepEvents,
    ) {
        let (dmg, is_crit) = self.roll_crit(base_damage);
        self.damage_enemy_core(
            enemy_id, dmg, is_crit, weapon, knockback, source_pos, air_slam, events,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn damage_enemy_exact(
        &mut self,
        enemy_id: u32,
        dmg: f32,
        is_crit: bool,
        weapon: Option<SurvivorWeaponKind>,
        knockback: f32,
        source_pos: Vec3,
        events: &mut SurvivorsStepEvents,
    ) {
        self.damage_enemy_core(
            enemy_id, dmg, is_crit, weapon, knockback, source_pos, false, events,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn damage_enemy_core(
        &mut self,
        enemy_id: u32,
        dmg: f32,
        is_crit: bool,
        weapon: Option<SurvivorWeaponKind>,
        knockback: f32,
        source_pos: Vec3,
        air_slam: bool,
        events: &mut SurvivorsStepEvents,
    ) {
        let Some(eidx) = self
            .enemies
            .iter()
            .position(|e| e.id == enemy_id && e.alive)
        else {
            return;
        };

        let sign = if (self.next_rand_u64() & 1) == 0 {
            1.0_f32
        } else {
            -1.0_f32
        };

        self.enemies[eidx].hp -= dmg;
        self.enemies[eidx].hit_flash = 0.28;
        let hop_vy = (4.2 + knockback * 0.35).clamp(3.8, 7.6);
        self.enemies[eidx].knockback_vy = self.enemies[eidx].knockback_vy.max(hop_vy);
        self.enemies[eidx].hurt_tilt_deg = if is_crit { 32.0 } else { 22.0 } * sign;
        self.enemies[eidx].squash = if is_crit { 0.68 } else { 0.78 };

        let epos = self.enemies[eidx].pos;
        let ekind = self.enemies[eidx].kind;
        let exp_val = self.enemies[eidx].xp_value;
        let cur_kb_y = self.enemies[eidx].knockback_y;
        let horizon_eid = self.enemies[eidx].horizon_entity_id;

        // Knockback (Champions resist 70% horizontal knockback so they feel weighty)
        let kb_scale = if ekind.is_champion() { 0.30 } else { 1.0 };
        let away = Vec2::new(epos.x - source_pos.x, epos.z - source_pos.z).normalize_or(Vec2::Y);
        let kb_vec = Vec3::new(away.x * knockback * kb_scale, hop_vy, away.y * knockback * kb_scale);
        self.enemies[eidx].vel.x += kb_vec.x;
        self.enemies[eidx].vel.z += kb_vec.z;

        let killed = self.enemies[eidx].hp <= 0.0;

        // Emit real Horizon 3D combat hit impact (bright crimson hurt-flash, sideways tilt & red death topple!)
        if let Some(hid) = horizon_eid {
            events.hit_impacts.push(SurvivorHitImpact {
                horizon_entity_id: hid,
                pos: epos + Vec3::Y * cur_kb_y,
                knockback: kb_vec,
                lethal: killed,
                crit: is_crit,
            });
        }

        if let Some(wkind) = weapon
            && let Some(owned) = self.weapons.iter_mut().find(|w| w.kind == wkind)
        {
            owned.total_damage_dealt += dmg as f64;
        }

        // Micro hitstop on Champion critical hits or huge crits for crunchy combat punch!
        if ekind.is_champion() && is_crit {
            self.hitstop_timer = self.hitstop_timer.max(0.038);
        } else if is_crit && dmg >= 90.0 {
            self.hitstop_timer = self.hitstop_timer.max(0.030);
        }

        // Vivid crimson red hit sparks + bright white crit sparks (8..14 sparks on crit!)
        let impact_pos = epos + Vec3::Y * (0.95 + cur_kb_y);
        if is_crit {
            self.spawn_spark_burst(impact_pos, [238, 36, 44, 245], 7, 5.2);
            self.spawn_spark_burst(impact_pos, [255, 252, 240, 255], 5, 6.0);
        } else {
            self.spawn_spark_burst(impact_pos, [232, 38, 46, 240], 5, 4.0);
        }

        // Ballistic pop-arc damage number with tier styling (0 white, 1 amber, 2 crimson-orange)
        self.spawn_damage_number(epos + Vec3::Y * (1.45 + cur_kb_y), dmg, is_crit);

        if killed {
            self.enemies[eidx].alive = false;
            self.enemies[eidx].dying = true;
            self.enemies[eidx].death_timer = 0.35;
            self.enemies[eidx].hp = 0.0;
            self.kills += 1;
            self.ui_animator.trigger_pulse("hud_kills");

            Self::push_sound(
                events,
                &format!("minecraft:{}", ekind.death_sound()),
                Some(epos),
                if ekind.is_champion() { 1.0 } else { 0.72 },
                self.rand_range(0.92, 1.08),
            );
            // Thick ring of 10-14 fluffy white Minecraft death smoke puffs (+ extra air-slam ring!)
            self.spawn_death_smoke_ring(epos, air_slam);

            if ekind.is_champion() {
                self.champions_defeated += 1;
                self.announcement_title = "CHAMPION VANQUISHED!".to_string();
                self.announcement_subtitle =
                    "A Legendary Treasure Chest appears at the fallen Champion!".to_string();
                self.announcement_timer = 3.6;

                for _ in 0..6 {
                    let off = Vec3::new(self.rand_range(-1.8, 1.8), 0.0, self.rand_range(-1.8, 1.8));
                    self.spawn_orb(epos + off, SurvivorOrbKind::XpLarge, exp_val / 5.0);
                }
                for _ in 0..8 {
                    let off = Vec3::new(self.rand_range(-2.0, 2.0), 0.0, self.rand_range(-2.0, 2.0));
                    self.spawn_orb(epos + off, SurvivorOrbKind::Emerald, 3.0);
                }
                self.spawn_orb(epos, SurvivorOrbKind::HeartHeal, 6.0);

                // Spawn a guaranteed Epic/Legendary loot chest right where the Champion fell!
                let rx = (epos.x.round() as i32 - self.origin.x).clamp(-45, 45);
                let rz = (epos.z.round() as i32 - self.origin.z).clamp(-45, 45);
                let ch = overworld_surface_height(rx, rz);
                let cell =
                    IVec3::new(self.origin.x + rx, self.origin.y + ch + 1, self.origin.z + rz);
                self.spawn_chest_at_cell(cell, CardRarity::Legendary, events);
            } else {
                let orb_kind = if exp_val >= 12.0 {
                    SurvivorOrbKind::XpLarge
                } else {
                    SurvivorOrbKind::XpSmall
                };
                self.spawn_orb(epos, orb_kind, exp_val);

                if self.rand_f32() < (0.14 + self.luck_bonus * 0.12) {
                    self.spawn_orb(epos + Vec3::new(0.4, 0.0, -0.3), SurvivorOrbKind::Emerald, 1.0);
                }
                if self.rand_f32() < (0.045 + self.luck_bonus * 0.03) {
                    self.spawn_orb(epos + Vec3::new(-0.3, 0.0, 0.4), SurvivorOrbKind::HeartHeal, 4.0);
                }
            }
        } else {
            Self::push_sound(
                events,
                &format!("minecraft:{}", ekind.hurt_sound()),
                Some(epos),
                0.62,
                self.rand_range(0.92, 1.10),
            );
        }
    }

    fn knockback_enemy(&mut self, enemy_id: u32, from_pos: Vec3, strength: f32) {
        if let Some(enemy) = self.enemies.iter_mut().find(|e| e.id == enemy_id && e.alive) {
            let scale = if enemy.kind.is_champion() { 0.32 } else { 1.0 };
            let away =
                Vec2::new(enemy.pos.x - from_pos.x, enemy.pos.z - from_pos.z).normalize_or(Vec2::Y);
            enemy.vel.x += away.x * strength * scale;
            enemy.vel.z += away.y * strength * scale;
        }
    }

    fn nearest_enemy_in_range(&self, center: Vec3, max_dist: f32) -> Option<(Vec3, u32)> {
        let max_sq = max_dist * max_dist;
        self.enemies
            .iter()
            .filter(|e| e.alive)
            .filter_map(|e| {
                let d2 = Vec2::new(e.pos.x - center.x, e.pos.z - center.z).length_squared();
                (d2 <= max_sq).then_some((d2, e.pos, e.id))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, pos, id)| (pos, id))
    }

    fn enemy_ids_in_radius(&self, center: Vec3, radius: f32) -> Vec<u32> {
        self.enemies
            .iter()
            .filter(|e| e.alive)
            .filter(|e| {
                let d = Vec2::new(e.pos.x - center.x, e.pos.z - center.z).length();
                d <= radius + e.radius
            })
            .map(|e| e.id)
            .collect()
    }

    fn enemy_ids_in_cone(
        &self,
        center: Vec3,
        dir_xz: Vec2,
        radius: f32,
        half_angle_deg: f32,
    ) -> Vec<u32> {
        let cos_limit = half_angle_deg.to_radians().cos();
        let dir = dir_xz.normalize_or(Vec2::Y);
        self.enemies
            .iter()
            .filter(|e| e.alive)
            .filter(|e| {
                let delta = Vec2::new(e.pos.x - center.x, e.pos.z - center.z);
                let dist = delta.length();
                if dist > radius + e.radius {
                    return false;
                }
                if dist < 1.1 {
                    return true;
                }
                (delta / dist).dot(dir) >= cos_limit
            })
            .map(|e| e.id)
            .collect()
    }

    // ── XP Orbs, Vacuum Magnet & Level-Up Drafting ───────────────────────────

    fn spawn_orb(&mut self, pos: Vec3, kind: SurvivorOrbKind, value: f32) {
        // Auto-merge excess XP orbs into the nearest existing XP orb so zero XP is lost while
        // keeping orb counts strictly bounded (<= 96) for locked 120+ FPS performance!
        if matches!(kind, SurvivorOrbKind::XpSmall | SurvivorOrbKind::XpLarge)
            && self.orbs.len() >= 96
            && let Some(nearest) = self
                .orbs
                .iter_mut()
                .filter(|o| matches!(o.kind, SurvivorOrbKind::XpSmall | SurvivorOrbKind::XpLarge))
                .min_by(|a, b| {
                    (a.pos - pos)
                        .length_squared()
                        .total_cmp(&(b.pos - pos).length_squared())
                })
        {
            nearest.value += value;
            nearest.kind = SurvivorOrbKind::XpLarge;
            return;
        }
        let id = self.alloc_id();
        let ang = self.rand_range(0.0, std::f32::consts::TAU);
        let spd = self.rand_range(1.0, 2.6);
        self.orbs.push(SurvivorOrb {
            id,
            pos: pos + Vec3::Y * 0.45,
            vel: Vec3::new(ang.cos() * spd, 0.0, ang.sin() * spd),
            kind,
            value,
            age: 0.0,
            magnetizing: false,
        });
    }

    fn step_orbs_and_levelups(&mut self, dt: f32, events: &mut SurvivorsStepEvents) {
        let p = self.player_pos;
        let pickup_r2 = self.pickup_radius * self.pickup_radius;
        let mut idx = 0;

        while idx < self.orbs.len() {
            self.orbs[idx].age += dt;
            let opos = self.orbs[idx].pos;
            let to_p = Vec2::new(p.x - opos.x, p.z - opos.z);
            let d2 = to_p.length_squared();

            if d2 <= pickup_r2 {
                self.orbs[idx].magnetizing = true;
            }

            if self.orbs[idx].magnetizing {
                let d = d2.sqrt().max(1e-4);
                let pull_spd = 12.0 + self.orbs[idx].age.min(2.0) * 6.0;
                let step = (pull_spd * dt).min(d);
                self.orbs[idx].pos.x += (to_p.x / d) * step;
                self.orbs[idx].pos.z += (to_p.y / d) * step;
                let gy = self.ground_y_at(self.orbs[idx].pos.x, self.orbs[idx].pos.z);
                self.orbs[idx].pos.y = gy + 0.55;
            } else {
                let damp = (-6.0 * dt).exp();
                self.orbs[idx].vel *= damp;
                let v = self.orbs[idx].vel;
                self.orbs[idx].pos.x += v.x * dt;
                self.orbs[idx].pos.z += v.z * dt;
                let gy = self.ground_y_at(self.orbs[idx].pos.x, self.orbs[idx].pos.z);
                self.orbs[idx].pos.y = gy + 0.42;
            }

            let new_d2 =
                Vec2::new(p.x - self.orbs[idx].pos.x, p.z - self.orbs[idx].pos.z).length_squared();
            if new_d2 <= 0.95 * 0.95 {
                let orb = self.orbs.swap_remove(idx);
                match orb.kind {
                    SurvivorOrbKind::XpSmall | SurvivorOrbKind::XpLarge => {
                        self.xp += orb.value * self.xp_bonus_mult;
                        let ratio = (self.xp / self.xp_to_next.max(1.0)).clamp(0.0, 1.0);
                        Self::push_sound(
                            events,
                            "minecraft:entity.experience_orb.pickup",
                            Some(p),
                            0.45,
                            0.85 + ratio * 0.65,
                        );
                    }
                    SurvivorOrbKind::Emerald => {
                        let amt = orb.value.round().max(1.0) as u32;
                        self.emeralds += amt;
                        self.ui_animator.trigger_pulse("hud_emeralds");
                        Self::push_sound(
                            events,
                            "minecraft:entity.experience_orb.pickup",
                            Some(p),
                            0.60,
                            1.38,
                        );
                        self.spawn_floating_number(
                            p + Vec3::Y * 1.7,
                            format!("+{amt} Emerald"),
                            [68, 240, 126, 255],
                            0.95,
                        );
                    }
                    SurvivorOrbKind::HeartHeal => {
                        self.hp = (self.hp + orb.value).min(self.max_hp);
                        Self::push_sound(events, "minecraft:entity.generic.eat", Some(p), 0.7, 1.2);
                        self.spawn_floating_number(
                            p + Vec3::Y * 1.8,
                            format!("+{:.0} HP", orb.value),
                            [255, 102, 118, 255],
                            1.05,
                        );
                    }
                }
            } else if self.orbs[idx].age > 45.0 {
                self.orbs.swap_remove(idx);
            } else {
                idx += 1;
            }
        }

        // Trigger Level-Up(s) when XP fills the bar!
        while self.xp >= self.xp_to_next {
            self.xp -= self.xp_to_next;
            self.level += 1;
            self.ui_animator.trigger_pulse("hud_level");
            self.xp_to_next = (18.0
                + (self.level.saturating_sub(1) as f32) * 11.5
                + (self.level as f32).powf(1.32) * 3.5)
                .round();
            self.pending_levelups += 1;
            self.wind_charges = (self.wind_charges + 1).min(6);
            self.hunger = (self.hunger + 3.0).min(20.0);
        }

        if self.pending_levelups > 0 && self.phase == SurvivorsPhase::Playing {
            self.open_next_levelup_modal(events);
        }
    }

    fn open_next_levelup_modal(&mut self, events: &mut SurvivorsStepEvents) {
        if self.pending_levelups > 0 {
            self.pending_levelups -= 1;
        }
        self.levelup_choices = self.roll_upgrade_choices(3);
        self.levelup_anim_t = 0.0;
        self.levelup_selected_idx = None;
        self.levelup_select_timer = 0.0;
        self.phase = SurvivorsPhase::LevelUpChoice;
        Self::push_sound(events, "minecraft:entity.player.levelup", None, 1.0, 1.0);
    }

    fn resume_or_open_pending_levelup(&mut self, events: &mut SurvivorsStepEvents) {
        if self.pending_levelups > 0 {
            self.open_next_levelup_modal(events);
        } else {
            self.phase = SurvivorsPhase::Playing;
        }
    }

    fn try_reroll_cards(&mut self, events: &mut SurvivorsStepEvents) {
        if self.phase != SurvivorsPhase::LevelUpChoice
            || self.rerolls_left == 0
            || self.levelup_selected_idx.is_some()
        {
            return;
        }
        self.rerolls_left -= 1;
        self.levelup_choices = self.roll_upgrade_choices(3);
        self.levelup_anim_t = 0.0;
        self.levelup_selected_idx = None;
        self.levelup_select_timer = 0.0;
        Self::push_sound(events, "minecraft:ui.button.click", None, 0.80, 1.15);
        Self::push_sound(events, "minecraft:item.book.page_turn", None, 0.85, 1.15);
    }

    fn try_skip_cards(&mut self, events: &mut SurvivorsStepEvents) {
        if self.phase != SurvivorsPhase::LevelUpChoice
            || self.skips_left == 0
            || self.levelup_selected_idx.is_some()
        {
            return;
        }
        self.skips_left -= 1;
        let heal = self.max_hp * 0.25;
        self.hp = (self.hp + heal).min(self.max_hp);
        self.xp += self.xp_to_next * 0.18;
        self.levelup_choices.clear();
        Self::push_sound(events, "minecraft:ui.button.click", None, 0.8, 1.1);
        self.spawn_floating_number(
            self.player_pos + Vec3::Y * 2.0,
            format!("SKIP +{:.0} HP", heal),
            [140, 240, 180, 255],
            1.1,
        );
        self.resume_or_open_pending_levelup(events);
    }

    fn roll_card_rarity(&mut self, is_new_weapon: bool) -> CardRarity {
        if is_new_weapon {
            return CardRarity::WeaponSwap;
        }
        let luck = self.luck_bonus.clamp(0.0, 2.5);
        let roll = self.rand_f32();
        let leg_p = (0.06 + luck * 0.08).min(0.28);
        let epic_p = (0.16 + luck * 0.12).min(0.34);
        let rare_p = (0.32 + luck * 0.08).min(0.42);
        if roll < leg_p {
            CardRarity::Legendary
        } else if roll < leg_p + epic_p {
            CardRarity::Epic
        } else if roll < leg_p + epic_p + rare_p {
            CardRarity::Rare
        } else {
            CardRarity::Common
        }
    }

    fn roll_chest_rarity(&mut self) -> CardRarity {
        let luck = self.luck_bonus.clamp(0.0, 2.5);
        let roll = self.rand_f32();
        if roll < (0.16 + luck * 0.12).min(0.42) {
            CardRarity::Legendary
        } else if roll < (0.52 + luck * 0.12).min(0.78) {
            CardRarity::Epic
        } else {
            CardRarity::Rare
        }
    }

    fn roll_upgrade_choices(&mut self, count: usize) -> Vec<UpgradeCard> {
        let mut pool: Vec<(f32, UpgradePayload, bool)> = Vec::new();
        let early_boost = if self.level <= 6 && self.weapons.len() < 5 {
            2.4
        } else {
            1.0
        };

        for &wkind in &SurvivorWeaponKind::ALL {
            let cur_lv = self.weapon_level(wkind);
            if cur_lv == 0 {
                let w = if self.weapons.len() < 6 {
                    2.1 * early_boost
                } else {
                    0.9
                };
                pool.push((w, UpgradePayload::Weapon(wkind), true));
            } else if cur_lv < MAX_WEAPON_LEVEL {
                pool.push((2.6, UpgradePayload::Weapon(wkind), false));
            }
        }

        for &pkind in &PassiveUpgradeKind::ALL {
            let cur_lv = self.passive_level(pkind);
            if cur_lv < MAX_PASSIVE_LEVEL {
                let core = matches!(
                    pkind,
                    PassiveUpgradeKind::Sharpness
                        | PassiveUpgradeKind::Haste
                        | PassiveUpgradeKind::Swiftness
                        | PassiveUpgradeKind::Size
                        | PassiveUpgradeKind::Vitality
                        | PassiveUpgradeKind::XpMagnet
                );
                let w = if core { 1.6 } else { 1.1 };
                pool.push((w, UpgradePayload::Passive(pkind), false));
            }
        }

        for (i, &slot) in ArmorSlot::ALL.iter().enumerate() {
            if let Some(next_tier) = self.armor[i].next() {
                pool.push((
                    1.15,
                    UpgradePayload::ArmorUpgrade {
                        slot,
                        new_tier: next_tier,
                    },
                    false,
                ));
            }
        }

        if self.totems < 3 {
            pool.push((0.45 + self.luck_bonus * 0.2, UpgradePayload::TotemOfUndying, false));
        }

        let mut picked: Vec<UpgradeCard> = Vec::with_capacity(count);
        for _ in 0..count {
            if pool.is_empty() {
                break;
            }
            let total_w: f32 = pool.iter().map(|(w, _, _)| *w).sum();
            let mut cursor = self.rand_f32() * total_w.max(0.001);
            let mut chosen_idx = pool.len() - 1;
            for (idx, (w, _, _)) in pool.iter().enumerate() {
                cursor -= *w;
                if cursor <= 0.0 {
                    chosen_idx = idx;
                    break;
                }
            }
            let (_, payload, is_new_weapon) = pool.swap_remove(chosen_idx);
            let rarity = self.roll_card_rarity(is_new_weapon);
            picked.push(self.build_card_for_payload(rarity, payload));
        }

        // Fallback if player maxed everything out
        while picked.len() < count {
            picked.push(self.build_card_for_payload(
                CardRarity::Epic,
                UpgradePayload::SupplyBundle {
                    golden_apples: 2,
                    wind_charges: 4,
                    emeralds: 12 + picked.len() as u32 * 4,
                },
            ));
        }
        picked
    }

    fn roll_chest_reward_card(&mut self, chest_rarity: CardRarity) -> UpgradeCard {
        let roll = self.rand_f32();
        if roll < 0.36 {
            // Weapon unlock or upgrade
            let candidates: Vec<(SurvivorWeaponKind, bool)> = SurvivorWeaponKind::ALL
                .iter()
                .filter_map(|&k| {
                    let lv = self.weapon_level(k);
                    (lv < MAX_WEAPON_LEVEL).then_some((k, lv == 0))
                })
                .collect();
            if !candidates.is_empty() {
                let idx = (self.next_rand_u64() as usize) % candidates.len();
                let (wkind, is_new) = candidates[idx];
                let rarity = if is_new {
                    CardRarity::WeaponSwap
                } else {
                    chest_rarity
                };
                return self.build_card_for_payload(rarity, UpgradePayload::Weapon(wkind));
            }
        } else if roll < 0.62 {
            // Armor tier upgrade
            let slots: Vec<(ArmorSlot, ArmorTier)> = ArmorSlot::ALL
                .iter()
                .enumerate()
                .filter_map(|(i, &slot)| self.armor[i].next().map(|next| (slot, next)))
                .collect();
            if !slots.is_empty() {
                let idx = (self.next_rand_u64() as usize) % slots.len();
                let (slot, new_tier) = slots[idx];
                return self.build_card_for_payload(
                    chest_rarity,
                    UpgradePayload::ArmorUpgrade { slot, new_tier },
                );
            }
        } else if roll < 0.78 && self.totems < 3 {
            return self.build_card_for_payload(CardRarity::Legendary, UpgradePayload::TotemOfUndying);
        } else if roll < 0.90 {
            let passives: Vec<PassiveUpgradeKind> = PassiveUpgradeKind::ALL
                .iter()
                .copied()
                .filter(|&k| self.passive_level(k) < MAX_PASSIVE_LEVEL)
                .collect();
            if !passives.is_empty() {
                let idx = (self.next_rand_u64() as usize) % passives.len();
                return self
                    .build_card_for_payload(chest_rarity, UpgradePayload::Passive(passives[idx]));
            }
        }

        self.build_card_for_payload(
            chest_rarity,
            UpgradePayload::SupplyBundle {
                golden_apples: 2,
                wind_charges: 4,
                emeralds: 18,
            },
        )
    }

    fn build_card_for_payload(&self, rarity: CardRarity, payload: UpgradePayload) -> UpgradeCard {
        match payload.clone() {
            UpgradePayload::Weapon(wkind) => {
                let cur_lv = self.weapon_level(wkind);
                let next_lv = (cur_lv + 1).min(MAX_WEAPON_LEVEL);
                let before_dmg = if cur_lv == 0 {
                    0.0
                } else {
                    self.weapon_base_damage(wkind, cur_lv)
                };
                let after_dmg = self.weapon_base_damage(wkind, next_lv);
                let after_cd = self.weapon_cooldown(wkind, next_lv);
                let mut stats = vec![CardStatDelta {
                    label: "DAMAGE".to_string(),
                    before: if cur_lv == 0 {
                        "LOCKED".to_string()
                    } else {
                        format!("{before_dmg:.1}")
                    },
                    after: format!("{after_dmg:.1}"),
                }];
                if cur_lv > 0 {
                    let before_cd = self.weapon_cooldown(wkind, cur_lv);
                    stats.push(CardStatDelta {
                        label: "COOLDOWN".to_string(),
                        before: format!("{before_cd:.2}s"),
                        after: format!("{after_cd:.2}s"),
                    });
                } else {
                    stats.push(CardStatDelta {
                        label: "COOLDOWN".to_string(),
                        before: "—".to_string(),
                        after: format!("{after_cd:.2}s"),
                    });
                }
                UpgradeCard {
                    id: format!("weapon_{wkind:?}_{next_lv}"),
                    title: wkind.name().to_string(),
                    subtitle: wkind.description().to_string(),
                    rarity,
                    next_level: next_lv,
                    icon_key: wkind.icon_key().to_string(),
                    stats,
                    payload,
                }
            }
            UpgradePayload::Passive(pkind) => {
                let cur_lv = self.passive_level(pkind);
                let next_lv = (cur_lv + 1).min(MAX_PASSIVE_LEVEL);
                let stat = self.passive_stat_delta(pkind, cur_lv, next_lv);
                UpgradeCard {
                    id: format!("passive_{pkind:?}_{next_lv}"),
                    title: pkind.name().to_string(),
                    subtitle: pkind.description().to_string(),
                    rarity,
                    next_level: next_lv,
                    icon_key: pkind.icon_key().to_string(),
                    stats: vec![stat],
                    payload,
                }
            }
            UpgradePayload::ArmorUpgrade { slot, new_tier } => {
                let cur_tier = self.armor[armor_slot_index(slot)];
                let before_pts = cur_tier.armor_points(slot);
                let after_pts = new_tier.armor_points(slot);
                UpgradeCard {
                    id: format!("armor_{slot:?}_{new_tier:?}"),
                    title: format!("{} {}", new_tier.label(), slot.label()),
                    subtitle: format!(
                        "Forges {} armor plating to shield you from horde blows.",
                        new_tier.label().to_lowercase()
                    ),
                    rarity,
                    next_level: new_tier as u32,
                    icon_key: new_tier.icon_key(slot).to_string(),
                    stats: vec![
                        CardStatDelta {
                            label: "ARMOR".to_string(),
                            before: format!("{before_pts:.1}"),
                            after: format!("{after_pts:.1}"),
                        },
                        CardStatDelta {
                            label: "TIER".to_string(),
                            before: cur_tier.label().to_string(),
                            after: new_tier.label().to_string(),
                        },
                    ],
                    payload,
                }
            }
            UpgradePayload::TotemOfUndying => UpgradeCard {
                id: format!("totem_{}", self.totems + 1),
                title: "TOTEM OF UNDYING".to_string(),
                subtitle: "Defies a lethal hit, blasts back nearby mobs & restores 55% HP!"
                    .to_string(),
                rarity: CardRarity::Legendary,
                next_level: self.totems + 1,
                icon_key: "item:minecraft:totem_of_undying".to_string(),
                stats: vec![CardStatDelta {
                    label: "TOTEMS".to_string(),
                    before: format!("{}", self.totems),
                    after: format!("{}", self.totems + 1),
                }],
                payload,
            },
            UpgradePayload::SupplyBundle {
                golden_apples,
                wind_charges,
                emeralds,
            } => UpgradeCard {
                id: format!("bundle_{golden_apples}_{wind_charges}_{emeralds}"),
                title: "OVERWORLD SUPPLY CACHE".to_string(),
                subtitle: "Golden Apples, Wind Charges & sparkling Emeralds!".to_string(),
                rarity,
                next_level: 1,
                icon_key: "item:minecraft:golden_apple".to_string(),
                stats: vec![
                    CardStatDelta {
                        label: "APPLES".to_string(),
                        before: format!("{}", self.golden_apples),
                        after: format!("{}", self.golden_apples + golden_apples),
                    },
                    CardStatDelta {
                        label: "WIND".to_string(),
                        before: format!("{}", self.wind_charges),
                        after: format!("{}", (self.wind_charges + wind_charges).min(6)),
                    },
                    CardStatDelta {
                        label: "EMERALDS".to_string(),
                        before: format!("{}", self.emeralds),
                        after: format!("{}", self.emeralds + emeralds),
                    },
                ],
                payload,
            },
        }
    }

    fn passive_stat_delta(
        &self,
        kind: PassiveUpgradeKind,
        cur_lv: u32,
        next_lv: u32,
    ) -> CardStatDelta {
        let c = cur_lv as f32;
        let n = next_lv as f32;
        match kind {
            PassiveUpgradeKind::Sharpness => CardStatDelta {
                label: "DAMAGE".to_string(),
                before: format!("+{:.0}%", c * 16.0),
                after: format!("+{:.0}%", n * 16.0),
            },
            PassiveUpgradeKind::Haste => CardStatDelta {
                label: "ATK SPEED".to_string(),
                before: format!("+{:.0}%", c * 14.0),
                after: format!("+{:.0}%", n * 14.0),
            },
            PassiveUpgradeKind::Swiftness => CardStatDelta {
                label: "SPEED".to_string(),
                before: format!("{:.1}", 6.8 + c * 0.75),
                after: format!("{:.1}", 6.8 + n * 0.75),
            },
            PassiveUpgradeKind::Size => CardStatDelta {
                label: "AREA".to_string(),
                before: format!("+{:.0}%", c * 15.0),
                after: format!("+{:.0}%", n * 15.0),
            },
            PassiveUpgradeKind::CriticalChance => CardStatDelta {
                label: "CRIT RATE".to_string(),
                before: format!("{:.0}%", ((0.08 + c * 0.08).min(0.85)) * 100.0),
                after: format!("{:.0}%", ((0.08 + n * 0.08).min(0.85)) * 100.0),
            },
            PassiveUpgradeKind::CriticalDamage => CardStatDelta {
                label: "CRIT DMG".to_string(),
                before: format!("{:.0}%", (1.75 + c * 0.35) * 100.0),
                after: format!("{:.0}%", (1.75 + n * 0.35) * 100.0),
            },
            PassiveUpgradeKind::Defense => CardStatDelta {
                label: "ARMOR".to_string(),
                before: format!("+{:.0}", c * 2.0),
                after: format!("+{:.0}", n * 2.0),
            },
            PassiveUpgradeKind::Protection => CardStatDelta {
                label: "RESIST".to_string(),
                before: format!("{:.0}%", (c * 6.0).min(60.0)),
                after: format!("{:.0}%", (n * 6.0).min(60.0)),
            },
            PassiveUpgradeKind::Vitality => CardStatDelta {
                label: "MAX HP".to_string(),
                before: format!("{:.0}", 20.0 + c * 4.0),
                after: format!("{:.0}", 20.0 + n * 4.0),
            },
            PassiveUpgradeKind::Appetite => CardStatDelta {
                label: "REGEN/S".to_string(),
                before: format!("{:.2}", c * 0.35),
                after: format!("{:.2}", n * 0.35),
            },
            PassiveUpgradeKind::JumpBoost => CardStatDelta {
                label: "JUMP".to_string(),
                before: format!("+{:.0}%", c * 18.0),
                after: format!("+{:.0}%", n * 18.0),
            },
            PassiveUpgradeKind::XpMagnet => CardStatDelta {
                label: "MAGNET".to_string(),
                before: format!("{:.1}m", 4.5 + c * 1.4),
                after: format!("{:.1}m", 4.5 + n * 1.4),
            },
            PassiveUpgradeKind::FortuneLuck => CardStatDelta {
                label: "LUCK".to_string(),
                before: format!("+{:.0}%", c * 18.0),
                after: format!("+{:.0}%", n * 18.0),
            },
        }
    }

    fn apply_upgrade_payload(
        &mut self,
        payload: &UpgradePayload,
        events: &mut SurvivorsStepEvents,
    ) {
        match payload {
            UpgradePayload::Weapon(wkind) => {
                if let Some(existing) = self.weapons.iter_mut().find(|w| w.kind == *wkind) {
                    existing.level = (existing.level + 1).min(MAX_WEAPON_LEVEL);
                } else {
                    self.weapons.push(OwnedWeapon {
                        kind: *wkind,
                        level: 1,
                        cooldown_remaining: 0.15,
                        total_damage_dealt: 0.0,
                    });
                    if *wkind == SurvivorWeaponKind::CompanionFox {
                        self.fox.active = true;
                        self.fox.pos = self.player_pos + Vec3::new(1.8, 0.0, 1.0);
                    }
                }
            }
            UpgradePayload::Passive(pkind) => {
                let entry = self.passives.entry(*pkind).or_insert(0);
                *entry = (*entry + 1).min(MAX_PASSIVE_LEVEL);
                if *pkind == PassiveUpgradeKind::Vitality {
                    // Vitality immediately heals the added hearts + 2 bonus HP
                    self.max_hp += 4.0;
                    self.hp = (self.hp + 6.0).min(self.max_hp);
                }
            }
            UpgradePayload::ArmorUpgrade { slot, new_tier } => {
                let idx = armor_slot_index(*slot);
                if *new_tier > self.armor[idx] {
                    self.armor[idx] = *new_tier;
                    Self::push_sound(
                        events,
                        "minecraft:item.armor.equip_diamond",
                        Some(self.player_pos),
                        0.85,
                        1.0,
                    );
                }
            }
            UpgradePayload::TotemOfUndying => {
                self.totems += 1;
            }
            UpgradePayload::SupplyBundle {
                golden_apples,
                wind_charges,
                emeralds,
            } => {
                self.golden_apples += *golden_apples;
                self.wind_charges = (self.wind_charges + *wind_charges).min(6);
                self.emeralds += *emeralds;
                if *emeralds > 0 {
                    self.ui_animator.trigger_pulse("hud_emeralds");
                }
            }
        }
    }

    // ── 3D VFX & Ballistic Floating Numbers ──────────────────────────────────

    fn spawn_spark_burst(&mut self, center: Vec3, color: [u8; 4], count: usize, speed: f32) {
        if self.sparks.len() >= 150 {
            return;
        }
        let room = 150usize.saturating_sub(self.sparks.len());
        for _ in 0..count.min(room) {
            let ang = self.rand_range(0.0, std::f32::consts::TAU);
            let spd = self.rand_range(speed * 0.35, speed);
            let vy = self.rand_range(1.2, speed * 0.7);
            let dur = self.rand_range(0.25, 0.55);
            let size = self.rand_range(0.10, 0.22);
            self.sparks.push(SurvivorSparkVfx {
                pos: center,
                vel: Vec3::new(ang.cos() * spd, vy, ang.sin() * spd),
                color,
                size,
                age: 0.0,
                duration: dur,
            });
        }
    }

    fn spawn_death_smoke_ring(&mut self, center: Vec3, air_slam_shockwave: bool) {
        if self.sparks.len() >= 180 {
            return;
        }
        // Thick ring of fluffy white Minecraft death smoke puffs rising gently (budgeted for 120 FPS)
        let puff_count = 8usize;
        for i in 0..puff_count {
            let ang = (i as f32 / puff_count as f32) * std::f32::consts::TAU
                + self.rand_range(-0.22, 0.22);
            let spd = self.rand_range(1.1, 2.7);
            let vy = self.rand_range(1.5, 3.0);
            let off_r = self.rand_range(0.15, 0.45);
            let off_y = self.rand_range(0.35, 1.05);
            let size = self.rand_range(0.32, 0.55);
            let duration = self.rand_range(0.52, 0.84);
            self.sparks.push(SurvivorSparkVfx {
                pos: center + Vec3::new(ang.cos() * off_r, off_y, ang.sin() * off_r),
                vel: Vec3::new(ang.cos() * spd, vy, ang.sin() * spd),
                color: [245, 248, 255, 235],
                size,
                age: 0.0,
                duration,
            });
        }
        if air_slam_shockwave {
            // Extra expanding white shockwave puff ring on Mace Air-Slam kills!
            let ring_count = 8usize;
            for i in 0..ring_count {
                let ang = (i as f32 / ring_count as f32) * std::f32::consts::TAU
                    + self.rand_range(-0.12, 0.12);
                let spd = self.rand_range(3.6, 5.4);
                let vy = self.rand_range(1.1, 2.1);
                let size = self.rand_range(0.38, 0.55);
                let duration = self.rand_range(0.48, 0.72);
                self.sparks.push(SurvivorSparkVfx {
                    pos: center + Vec3::new(ang.cos() * 0.45, 0.30, ang.sin() * 0.45),
                    vel: Vec3::new(ang.cos() * spd, vy, ang.sin() * spd),
                    color: [248, 250, 255, 240],
                    size,
                    age: 0.0,
                    duration,
                });
            }
        }
    }

    fn spawn_damage_number(&mut self, pos: Vec3, dmg: f32, is_crit: bool) {
        if self.floating_numbers.len() >= 44 {
            self.floating_numbers.remove(0);
        }
        let tier: u8 = if is_crit || dmg >= 90.0 {
            2
        } else if dmg >= 40.0 {
            1
        } else {
            0
        };
        let (color, scale) = match tier {
            2 => ([255, 59, 40, 255], if is_crit { 1.42 } else { 1.34 }),
            1 => ([255, 210, 63, 255], 1.18),
            _ => ([255, 255, 255, 255], 1.0),
        };
        let text = if is_crit {
            format!("{:.0}!", dmg)
        } else {
            format!("{:.0}", dmg)
        };
        let vx = self.rand_range(-2.4, 2.4);
        let vy = if is_crit { 6.2 } else { 4.6 };
        let vz = self.rand_range(-2.4, 2.4);
        let jitter = Vec3::new(self.rand_range(-0.25, 0.25), 0.0, self.rand_range(-0.25, 0.25));
        self.floating_numbers.push(SurvivorFloatingNumber {
            pos: pos + jitter,
            vel: Vec3::new(vx, vy, vz),
            text,
            color,
            scale,
            is_crit,
            tier,
            age: 0.0,
            duration: if tier == 2 { 1.0 } else { 0.88 },
        });
    }

    fn spawn_floating_number(&mut self, pos: Vec3, text: String, color: [u8; 4], scale: f32) {
        if self.floating_numbers.len() >= 44 {
            self.floating_numbers.remove(0);
        }
        let jitter = Vec3::new(self.rand_range(-0.30, 0.30), 0.0, self.rand_range(-0.30, 0.30));
        let vx = self.rand_range(-0.75, 0.75);
        let vz = self.rand_range(-0.75, 0.75);
        self.floating_numbers.push(SurvivorFloatingNumber {
            pos: pos + jitter,
            vel: Vec3::new(vx, 3.4, vz),
            text,
            color,
            scale,
            is_crit: false,
            tier: 0,
            age: 0.0,
            duration: 0.92,
        });
    }

    fn step_vfx(&mut self, dt: f32) {
        for s in &mut self.slashes {
            s.age += dt;
        }
        self.slashes.retain(|s| s.age < s.duration);

        for w in &mut self.shockwaves {
            w.age += dt;
        }
        self.shockwaves.retain(|w| w.age < w.duration);

        for c in &mut self.chains {
            c.age += dt;
        }
        self.chains.retain(|c| c.age < c.duration);

        for sp in &mut self.sparks {
            sp.age += dt;
            let is_smoke_puff =
                sp.color[0] > 220 && sp.color[1] > 220 && sp.color[2] > 220 && sp.size >= 0.28;
            if is_smoke_puff {
                // Fluffy Minecraft death smoke puffs billow gently upward
                let drag = (-2.6 * dt).exp();
                sp.vel.x *= drag;
                sp.vel.z *= drag;
                sp.vel.y = (sp.vel.y * (-1.2 * dt).exp()).max(0.65);
            } else {
                sp.vel.y -= 12.0 * dt;
            }
            sp.pos += sp.vel * dt;
        }
        self.sparks.retain(|sp| sp.age < sp.duration);

        for n in &mut self.floating_numbers {
            n.age += dt;
            n.pos += n.vel * dt;
            n.vel.y = (n.vel.y - 13.5 * dt).max(-2.6);
            let h_drag = (-1.8 * dt).exp();
            n.vel.x *= h_drag;
            n.vel.z *= h_drag;
        }
        self.floating_numbers.retain(|f| f.age < f.duration);
    }
}

#[inline]
fn wrap_angle_deg(deg: f32) -> f32 {
    let mut d = deg % 360.0;
    if d > 180.0 {
        d -= 360.0;
    } else if d <= -180.0 {
        d += 360.0;
    }
    d
}

#[inline]
fn shortest_angle_delta_deg(from_deg: f32, to_deg: f32) -> f32 {
    let mut d = (to_deg - from_deg) % 360.0;
    if d > 180.0 {
        d -= 360.0;
    } else if d < -180.0 {
        d += 360.0;
    }
    d
}

#[inline]
fn spatial_cell_hash(cx: i32, cz: i32) -> usize {
    let h = (cx.wrapping_mul(73_856_093) ^ cz.wrapping_mul(19_349_663)) as u32;
    (h as usize) & (SPATIAL_BUCKETS - 1)
}

#[inline]
fn armor_slot_index(slot: ArmorSlot) -> usize {
    match slot {
        ArmorSlot::Helmet => 0,
        ArmorSlot::Chestplate => 1,
        ArmorSlot::Leggings => 2,
        ArmorSlot::Boots => 3,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_engine() -> SurvivorsEngine {
        let mut eng = SurvivorsEngine::new(IVec3::new(0, 64, 0));
        eng.start_run();
        eng
    }

    #[test]
    fn start_run_and_wave_spawning_with_champions_work() {
        let mut eng = test_engine();
        assert_eq!(eng.phase, SurvivorsPhase::Playing);
        assert_eq!(eng.chests.len(), 4);
        assert_eq!(eng.enemies.len(), 24, "initial wave must spawn 24 enemies in 4 packs");
        assert_eq!(eng.totems, 1);
        assert_eq!(eng.golden_apples, 3);
        assert_eq!(eng.wind_charges, 6);
        assert_eq!(eng.rerolls_left, 3);
        assert_eq!(eng.skips_left, 3);
        assert_eq!(eng.hp, 20.0);
        assert_eq!(eng.max_hp, 20.0);
        assert!(eng.weapons.iter().any(|w| w.kind == SurvivorWeaponKind::Sword));
        assert!(eng.weapons.iter().any(|w| w.kind == SurvivorWeaponKind::WindCharge));

        // Fast-forward to 60s -> Ravager Champion + 10-mob escort swarm spawns!
        let before_champ1 = eng.enemies.iter().filter(|e| e.alive).count();
        eng.elapsed_s = 59.98;
        let ev1 = eng.tick(0.04, SurvivorsInput::default(), |_| false);
        assert_eq!(
            eng.active_champion().map(|c| c.kind),
            Some(SurvivorEnemyKind::RavagerChampion)
        );
        let after_champ1 = eng.enemies.iter().filter(|e| e.alive).count();
        assert!(
            after_champ1 >= before_champ1 + 11,
            "Ravager Champion must arrive with a 10-mob escort swarm ({before_champ1} -> {after_champ1})"
        );
        assert!(
            ev1.sounds
                .iter()
                .any(|s| s.sound_id.contains("ravager.roar") || s.sound_id.contains("warden.emerge"))
        );

        // Kill Ravager & fast-forward to 120s -> Warden Champion spawns + schedules recurring +95s!
        if let Some(c) = eng.enemies.iter_mut().find(|e| e.kind.is_champion()) {
            c.alive = false;
        }
        eng.elapsed_s = 119.98;
        let ev2 = eng.tick(0.04, SurvivorsInput::default(), |_| false);
        assert_eq!(
            eng.active_champion().map(|c| c.kind),
            Some(SurvivorEnemyKind::WardenChampion)
        );
        assert!(ev2.sounds.iter().any(|s| s.sound_id.contains("warden.roar")));
        assert!(
            eng.next_champion_time_s >= 214.0,
            "recurring champion must schedule +95s later, got {}",
            eng.next_champion_time_s
        );
    }

    #[test]
    fn all_ten_weapons_deal_damage_to_nearby_enemies() {
        for &wkind in &SurvivorWeaponKind::ALL {
            let mut eng = test_engine();
            eng.enemies.clear();
            eng.weapons = vec![OwnedWeapon {
                kind: wkind,
                level: 2,
                cooldown_remaining: 0.0,
                total_damage_dealt: 0.0,
            }];
            eng.recompute_stats();
            eng.fox.pos = eng.player_pos + Vec3::new(1.5, 0.0, 0.0);

            // Spawn target dummies right in front of the player
            let target_pos = eng.player_pos + Vec3::new(2.2, 0.0, 0.0);
            eng.spawn_enemy_at(SurvivorEnemyKind::ArmoredZombie, target_pos);
            eng.spawn_enemy_at(
                SurvivorEnemyKind::ArmoredZombie,
                eng.player_pos + Vec3::new(2.8, 0.0, 0.4),
            );
            let dummy_ids: Vec<u32> = eng.enemies.iter().map(|e| e.id).collect();
            let initial_hp: f32 = eng.enemies.iter().map(|e| e.hp).sum();

            // Tick 1.5s so even projectile/orbit weapons strike reliably
            for _ in 0..45 {
                let _ = eng.tick(0.033, SurvivorsInput::default(), |_| false);
            }
            let remaining_hp: f32 = eng
                .enemies
                .iter()
                .filter(|e| e.alive && dummy_ids.contains(&e.id))
                .map(|e| e.hp)
                .sum();
            let dealt = eng.weapons[0].total_damage_dealt;
            assert!(
                dealt > 0.0 && remaining_hp < initial_hp,
                "weapon {wkind:?} must deal damage (dealt={dealt}, hp {initial_hp} -> {remaining_hp})"
            );
        }
    }

    #[test]
    fn levelup_draft_is_non_duplicate_and_supports_reroll_pick_and_skip() {
        let mut eng = test_engine();
        eng.enemies.clear();
        // Trigger level-up via XP orb pickup
        eng.xp = eng.xp_to_next + 1.0;
        let ev = eng.tick(0.02, SurvivorsInput::default(), |_| false);
        assert_eq!(eng.phase, SurvivorsPhase::LevelUpChoice);
        assert_eq!(eng.level, 2);
        assert_eq!(eng.levelup_choices.len(), 3);
        assert!(ev.sounds.iter().any(|s| s.sound_id.contains("levelup")));

        // Verify all 3 cards have distinct payloads and non-empty stat deltas
        let p0 = &eng.levelup_choices[0].payload;
        let p1 = &eng.levelup_choices[1].payload;
        let p2 = &eng.levelup_choices[2].payload;
        assert_ne!(p0, p1);
        assert_ne!(p1, p2);
        assert_ne!(p0, p2);
        for card in &eng.levelup_choices {
            assert!(!card.stats.is_empty(), "card {} missing stat deltas", card.title);
        }

        // Test Reroll
        let rerolls_before = eng.rerolls_left;
        let _ = eng.apply_ui_action(SurvivorsUiAction::RerollCards);
        assert_eq!(eng.rerolls_left, rerolls_before - 1);
        assert_eq!(eng.phase, SurvivorsPhase::LevelUpChoice);
        assert_eq!(eng.levelup_choices.len(), 3);

        // Test Pick (triggers 0.28s animated confirmation, then auto-commits on tick!)
        let pick_ev = eng.apply_ui_action(SurvivorsUiAction::PickUpgradeCard(1));
        assert_eq!(eng.phase, SurvivorsPhase::LevelUpChoice);
        assert_eq!(eng.levelup_selected_idx, Some(1));
        assert!(!pick_ev.sounds.is_empty());
        for _ in 0..8 {
            let _ = eng.tick(0.04, SurvivorsInput::default(), |_| false);
        }
        assert_eq!(eng.phase, SurvivorsPhase::Playing);
        assert_eq!(eng.levelup_selected_idx, None);

        // Trigger another level-up and test Skip (+25% heal & bonus XP)
        eng.hp = 10.0;
        eng.xp = eng.xp_to_next + 1.0;
        let _ = eng.tick(0.02, SurvivorsInput::default(), |_| false);
        assert_eq!(eng.phase, SurvivorsPhase::LevelUpChoice);
        let skips_before = eng.skips_left;
        let _ = eng.apply_ui_action(SurvivorsUiAction::SkipCards);
        assert_eq!(eng.skips_left, skips_before - 1);
        assert_eq!(eng.phase, SurvivorsPhase::Playing);
        assert!(eng.hp > 10.0, "skip should heal +25% max HP");
        assert!(eng.xp > 0.0, "skip should grant bonus XP");
    }

    #[test]
    fn random_chest_opening_emits_block_clear_sound_and_reward_modal() {
        let mut eng = test_engine();
        let chest_id = eng.chests[0].id;
        let chest_cell = eng.chests[0].cell;
        let emeralds_before = eng.emeralds;

        let mut ev = SurvivorsStepEvents::default();
        eng.open_chest_by_id(chest_id, &mut ev);

        assert_eq!(eng.phase, SurvivorsPhase::ChestReward);
        assert!(eng.chest_reward_card.is_some());
        assert!(eng.emeralds > emeralds_before);
        assert!(eng.chests[0].opened);
        assert!(
            ev.block_edits
                .iter()
                .any(|(c, b)| *c == chest_cell && b == "minecraft:air")
        );
        assert!(ev.sounds.iter().any(|s| s.sound_id.contains("chest.open")));

        let _ = eng.apply_ui_action(SurvivorsUiAction::DismissChestReward);
        assert_eq!(eng.phase, SurvivorsPhase::Playing);
        assert!(eng.chest_reward_card.is_none());
    }

    #[test]
    fn wind_charge_super_jump_and_mace_air_slam_bonus_damage() {
        let mut eng = test_engine();
        eng.enemies.clear();
        eng.weapons.push(OwnedWeapon {
            kind: SurvivorWeaponKind::Mace,
            level: 2,
            cooldown_remaining: 99.0, // disable auto-tick so we isolate the Air-Slam hit
            total_damage_dealt: 0.0,
        });
        for w in &mut eng.weapons {
            w.cooldown_remaining = 99.0;
        }
        eng.spawn_enemy_at(
            SurvivorEnemyKind::RavagerChampion,
            eng.player_pos + Vec3::new(3.0, 0.0, 0.0),
        );
        let hp_before = eng.enemies[0].hp;

        // Press Space to Wind Charge Super-Jump
        let jump_ev = eng.tick(
            0.03,
            SurvivorsInput {
                jump_pressed: true,
                ..Default::default()
            },
            |_| false,
        );
        assert!(!eng.player_on_ground);
        assert!(eng.player_vertical_vel > 10.0);
        assert!(
            jump_ev
                .sounds
                .iter()
                .any(|s| s.sound_id.contains("wind_charge.wind_burst"))
        );

        // Verify aerial camera raises pitch and zooms out at apex
        let mut max_alt = 0.0_f32;
        let mut slam_sound = false;
        for _ in 0..80 {
            let ev = eng.tick(0.03, SurvivorsInput::default(), |_| false);
            max_alt = max_alt.max(eng.player_altitude);
            if ev
                .sounds
                .iter()
                .any(|s| s.sound_id.contains("mace.smash_ground_heavy"))
            {
                slam_sound = true;
            }
            if eng.player_on_ground && max_alt > 2.2 {
                break;
            }
        }
        assert!(max_alt >= 2.5, "Wind Charge jump should soar >= 2.5 blocks, got {max_alt}");
        assert!(slam_sound, "landing must play item.mace.smash_ground_heavy");
        assert!(
            eng.enemies[0].hp < hp_before - 40.0,
            "Mace Air-Slam must deal huge height-scaled bonus damage (before={hp_before}, after={})",
            eng.enemies[0].hp
        );
    }

    #[test]
    fn totem_of_undying_saves_from_lethal_hit_and_blasts_mobs_back() {
        let mut eng = test_engine();
        eng.enemies.clear();
        eng.invuln_timer = 0.0;
        eng.hp = 2.0;
        eng.absorption_hp = 0.0;
        eng.totems = 1;
        eng.spawn_enemy_at(
            SurvivorEnemyKind::Zombie,
            eng.player_pos + Vec3::new(1.5, 0.0, 0.0),
        );

        let mut ev = SurvivorsStepEvents::default();
        eng.damage_player(50.0, &mut ev);

        assert_eq!(eng.phase, SurvivorsPhase::Playing, "Totem must prevent GameOver");
        assert_eq!(eng.totems, 0, "Totem must be consumed");
        assert!(eng.totem_pop_timer > 1.0);
        assert!(eng.hp >= eng.max_hp * 0.50);
        assert!(eng.absorption_hp >= 8.0);
        assert!(eng.invuln_timer >= 2.0);
        assert!(ev.sounds.iter().any(|s| s.sound_id.contains("item.totem.use")));
        assert!(
            eng.enemies[0].vel.length() > 5.0,
            "Totem blast must knock nearby mobs back"
        );

        // Next lethal hit with 0 totems triggers GameOver
        eng.invuln_timer = 0.0;
        eng.hp = 1.0;
        eng.absorption_hp = 0.0;
        let mut ev2 = SurvivorsStepEvents::default();
        eng.damage_player(50.0, &mut ev2);
        assert_eq!(eng.phase, SurvivorsPhase::GameOver);
    }

    #[test]
    fn build_upgrade_card_for_test_produces_valid_cards() {
        let card = build_upgrade_card_for_test(
            CardRarity::Legendary,
            UpgradePayload::Weapon(SurvivorWeaponKind::Mace),
        );
        assert_eq!(card.rarity, CardRarity::Legendary);
        assert_eq!(card.title, "MACE");
        assert!(!card.stats.is_empty());
        assert_eq!(card.icon_key, "item:minecraft:mace");
    }

    #[test]
    fn ender_pearl_blink_golden_apple_heal_and_aerial_camera_work() {
        let mut eng = test_engine();
        eng.enemies.clear();

        // 1. Ender Pearl Blink (Q / Shift)
        let start_pos = eng.player_pos;
        let blink_ev = eng.tick(
            0.02,
            SurvivorsInput {
                move_wasd: Vec2::new(1.0, 0.0),
                dash_pressed: true,
                ..Default::default()
            },
            |_| false,
        );
        let moved = (eng.player_pos - start_pos).length();
        assert!(moved >= 5.5, "Ender Pearl blink should advance ~6.5 blocks, moved {moved}");
        assert!(eng.invuln_timer >= 0.4);
        assert!(
            blink_ev
                .sounds
                .iter()
                .any(|s| s.sound_id.contains("enderman.teleport"))
        );

        // 2. Golden Apple Heal (F)
        eng.hp = 8.0;
        eng.absorption_hp = 0.0;
        let apples_before = eng.golden_apples;
        let heal_ev = eng.tick(
            0.02,
            SurvivorsInput {
                heal_pressed: true,
                ..Default::default()
            },
            |_| false,
        );
        assert_eq!(eng.golden_apples, apples_before - 1);
        assert!(eng.hp >= 16.0, "Golden Apple should restore >= 8 HP");
        assert!(eng.absorption_hp >= 4.0, "Golden Apple should grant 4.0 absorption HP");
        assert!(heal_ev.sounds.iter().any(|s| s.sound_id.contains("generic.eat")));

        // 3. Aerial camera zoom-out & pitch lift toward ~66 deg when player_altitude > 0.6
        let ground_cam = eng.camera_pose(-135.0, 50.0, 18.0, 40.0, 1.0);
        eng.player_altitude = 6.5;
        for _ in 0..40 {
            eng.step_camera_and_visuals(0.03, 18.0);
        }
        let air_cam = eng.camera_pose(-135.0, 50.0, 18.0, 40.0, 1.0);
        assert!(
            air_cam.pitch_deg > ground_cam.pitch_deg + 10.0,
            "aerial pitch ({}) should lift significantly above ground pitch ({})",
            air_cam.pitch_deg,
            ground_cam.pitch_deg
        );
        assert!(
            air_cam.position.distance(air_cam.target)
                > ground_cam.position.distance(ground_cam.target) + 5.0,
            "aerial camera should zoom out smoothly during Wind Charge jumps"
        );
    }

    #[test]
    fn periodic_random_chest_spawns_after_25_seconds_and_emits_block_edit() {
        let mut eng = test_engine();
        eng.enemies.clear();
        let initial_chests = eng.chests.len();
        eng.chest_spawn_timer = 0.01;
        let ev = eng.tick(0.03, SurvivorsInput::default(), |_| false);
        assert_eq!(eng.chests.len(), initial_chests + 1);
        assert!(
            ev.block_edits.iter().any(|(_, b)| b == "minecraft:chest"),
            "spawning a random Overworld chest must emit minecraft:chest block edit"
        );
    }

    #[test]
    fn horde_scales_to_140_enemies_with_spatial_grid_separation() {
        let mut eng = test_engine();
        // Opening Wave 1 spawns 24 mobs in 8..=15 block range
        assert_eq!(eng.enemies.len(), 24);
        for e in &eng.enemies {
            let dist = Vec2::new(e.pos.x - eng.player_pos.x, e.pos.z - eng.player_pos.z).length();
            assert!(
                (7.8..=15.2).contains(&dist),
                "Wave 1 pack enemy should spawn in 8..15 blocks, got {dist}"
            );
        }

        // Disable weapons & champion timer to isolate wave director filling up to MAX_ACTIVE_ENEMIES=140
        eng.weapons.clear();
        eng.invuln_timer = 999.0;
        eng.elapsed_s = 150.0;
        eng.next_champion_time_s = 9999.0;
        for _ in 0..350 {
            let _ = eng.tick(0.04, SurvivorsInput::default(), |_| false);
        }
        let alive_count = eng.enemies.iter().filter(|e| e.alive).count();
        assert_eq!(
            alive_count, MAX_ACTIVE_ENEMIES,
            "escalating horde must fill cleanly up to MAX_ACTIVE_ENEMIES (140), got {alive_count}"
        );

        // Verify O(N) 2D spatial hash grid separates stacked mobs cleanly
        eng.enemies.clear();
        let spot = eng.player_pos + Vec3::new(8.0, 0.0, 0.0);
        eng.spawn_enemy_at(SurvivorEnemyKind::Zombie, spot);
        eng.spawn_enemy_at(SurvivorEnemyKind::Zombie, spot + Vec3::new(0.05, 0.0, 0.0));
        eng.spawn_enemy_at(SurvivorEnemyKind::Zombie, spot);
        let initial_sep = Vec2::new(
            eng.enemies[0].pos.x - eng.enemies[1].pos.x,
            eng.enemies[0].pos.z - eng.enemies[1].pos.z,
        )
        .length();
        for _ in 0..15 {
            let _ = eng.tick(0.03, SurvivorsInput::default(), |_| false);
        }
        let after_sep = Vec2::new(
            eng.enemies[0].pos.x - eng.enemies[1].pos.x,
            eng.enemies[0].pos.z - eng.enemies[1].pos.z,
        )
        .length();
        assert!(
            after_sep > initial_sep + 0.4,
            "spatial grid separation must push overlapping mobs apart ({initial_sep} -> {after_sep})"
        );
    }

    #[test]
    fn third_person_mouse_orbit_camera_wraps_yaw_clamps_pitch_and_orbits() {
        let mut eng = SurvivorsEngine::new(IVec3::new(0, 64, 0));
        assert!((eng.cam_yaw_deg - (-135.0)).abs() < 1e-4);
        assert!((eng.cam_pitch_deg - 30.0).abs() < 1e-4);
        assert!((eng.cam_distance_smooth - 8.6).abs() < 1e-4);

        // TitleMenu camera orbits cinematically over time
        let m0 = eng.camera_pose(-135.0, 30.0, 8.6, 56.0, 0.0);
        let m1 = eng.camera_pose(-135.0, 30.0, 8.6, 56.0, 4.0);
        assert!(
            (m0.position - m1.position).length() > 1.0,
            "TitleMenu camera must orbit cinematically around the campfire glade"
        );

        eng.start_run();
        eng.enemies.clear();

        // Orbit across the -180/+180 wrap seam: -135 - 60 = -195 -> wraps to +165!
        let _ = eng.tick(
            0.03,
            SurvivorsInput {
                cam_orbit_delta: Vec2::new(-60.0, -50.0),
                ..Default::default()
            },
            |_| false,
        );
        assert!(
            (eng.cam_yaw_deg - 165.0).abs() < 1e-3,
            "cam_yaw_deg must wrap cleanly mod 360: got {}",
            eng.cam_yaw_deg
        );
        assert!(
            (eng.cam_pitch_deg - 16.0).abs() < 1e-3,
            "cam_pitch_deg must clamp at lower bound 16.0: got {}",
            eng.cam_pitch_deg
        );

        // Clamp upper pitch bound at 66.0 and let smooth yaw converge via shortest angular path
        let _ = eng.tick(
            0.03,
            SurvivorsInput {
                cam_orbit_delta: Vec2::new(0.0, 99.0),
                ..Default::default()
            },
            |_| false,
        );
        assert!(
            (eng.cam_pitch_deg - 66.0).abs() < 1e-3,
            "cam_pitch_deg must clamp at upper bound 66.0: got {}",
            eng.cam_pitch_deg
        );
        for _ in 0..30 {
            let _ = eng.tick(0.03, SurvivorsInput::default(), |_| false);
        }
        assert!(
            shortest_angle_delta_deg(eng.cam_yaw_smooth, eng.cam_yaw_deg).abs() < 1.0,
            "cam_yaw_smooth ({}) must converge cleanly to cam_yaw_deg ({})",
            eng.cam_yaw_smooth,
            eng.cam_yaw_deg
        );
        let pose = eng.camera_pose(-135.0, 30.0, 8.6, 56.0, 1.0);
        assert!((pose.fov_deg - 56.0).abs() < 0.5);
        assert!((pose.position.distance(pose.target) - 8.6).abs() < 0.35);
    }

    #[test]
    fn enemy_hit_impact_knockback_hop_horizon_event_and_death_smoke_topple() {
        let mut eng = test_engine();
        eng.enemies.clear();
        eng.weapons.clear();
        eng.spawn_enemy_at(
            SurvivorEnemyKind::ArmoredZombie,
            eng.player_pos + Vec3::new(3.0, 0.0, 0.0),
        );
        eng.enemies[0].horizon_entity_id = Some(42);
        let eid = eng.enemies[0].id;
        let player_pos = eng.player_pos;

        // 1. Non-lethal hit sets flash, vertical hop, hurt-tilt, squash & emits SurvivorHitImpact
        let mut ev = SurvivorsStepEvents::default();
        eng.damage_enemy_core(eid, 15.0, true, Some(SurvivorWeaponKind::Sword), 8.0, player_pos, false, &mut ev);
        assert!((eng.enemies[0].hit_flash - 0.28).abs() < 1e-4);
        assert!(eng.enemies[0].knockback_vy >= 3.8 && eng.enemies[0].knockback_vy <= 7.6);
        assert!((eng.enemies[0].hurt_tilt_deg.abs() - 32.0).abs() < 1e-4);
        assert!((eng.enemies[0].squash - 0.68).abs() < 1e-4);
        assert_eq!(ev.hit_impacts.len(), 1);
        assert_eq!(ev.hit_impacts[0].horizon_entity_id, 42);
        assert!(!ev.hit_impacts[0].lethal);
        assert!(ev.hit_impacts[0].crit);
        assert!(eng.sparks.len() >= 10, "crit hit should burst crimson + white sparks");

        // Tick -> enemy visibly hops into the air, then falls back down under -22.0 gravity
        let _ = eng.tick(0.05, SurvivorsInput::default(), |_| false);
        assert!(
            eng.enemies[0].knockback_y > 0.1,
            "struck mob must hop vertically, got {}",
            eng.enemies[0].knockback_y
        );
        for _ in 0..25 {
            let _ = eng.tick(0.04, SurvivorsInput::default(), |_| false);
        }
        assert_eq!(eng.enemies[0].knockback_y, 0.0);
        assert!(eng.enemies[0].hurt_tilt_deg.abs() < 0.5);
        assert!((eng.enemies[0].squash - 1.0).abs() < 0.05);

        // 2. Lethal Air-Slam hit marks dying=true, death_timer=0.35, emits lethal hit_impact + white smoke ring
        eng.sparks.clear();
        let mut kill_ev = SurvivorsStepEvents::default();
        eng.damage_enemy_core(eid, 200.0, true, Some(SurvivorWeaponKind::Mace), 11.0, player_pos, true, &mut kill_ev);
        assert!(!eng.enemies[0].alive);
        assert!(eng.enemies[0].dying);
        assert!((eng.enemies[0].death_timer - 0.35).abs() < 1e-4);
        assert!(kill_ev.hit_impacts.iter().any(|h| h.horizon_entity_id == 42 && h.lethal));
        assert!(
            eng.ui_animator
                .states
                .get("hud_kills")
                .is_some_and(|s| s.pulse_t > 0.9),
            "kill must trigger hud_kills reactive pulse"
        );
        let white_puffs: Vec<&SurvivorSparkVfx> = eng
            .sparks
            .iter()
            .filter(|s| s.color[0] > 220 && s.color[1] > 220 && s.color[2] > 220 && s.size >= 0.32)
            .collect();
        assert!(
            white_puffs.len() >= 16,
            "Air-Slam kill must emit 8 base + 8 extra white death smoke puffs, got {}",
            white_puffs.len()
        );

        // White death puffs billow upward over time while death_timer ticks down and prunes dead mob
        let puff_y0 = white_puffs[0].pos.y;
        if let Some(target) = eng.enemies.iter_mut().find(|e| e.id == eid) {
            target.horizon_entity_id = None;
        }
        for _ in 0..12 {
            let _ = eng.tick(0.04, SurvivorsInput::default(), |_| false);
        }
        assert!(
            !eng.enemies.iter().any(|e| e.id == eid),
            "dying enemy {eid} should prune after 0.35s death_timer"
        );
        assert!(
            eng.sparks
                .iter()
                .any(|s| s.color[0] > 220 && s.size >= 0.32 && s.pos.y > puff_y0 + 0.2),
            "fluffy white death smoke puffs must rise gently upward"
        );
    }

    #[test]
    fn ballistic_damage_numbers_arc_with_gravity_and_tier_colors() {
        let mut eng = test_engine();
        eng.floating_numbers.clear();
        let origin = eng.player_pos + Vec3::Y * 1.5;

        eng.spawn_damage_number(origin, 22.0, false); // Tier 0: crisp white
        eng.spawn_damage_number(origin, 65.0, false); // Tier 1: golden amber
        eng.spawn_damage_number(origin, 110.0, false); // Tier 2: crimson-orange
        eng.spawn_damage_number(origin, 32.0, true); // Tier 2 crit: crimson-orange + higher pop

        assert_eq!(eng.floating_numbers[0].tier, 0);
        assert!(!eng.floating_numbers[0].is_crit);
        assert!((eng.floating_numbers[0].vel.y - 4.6).abs() < 1e-4);

        assert_eq!(eng.floating_numbers[1].tier, 1);
        assert_eq!(eng.floating_numbers[2].tier, 2);
        assert_eq!(eng.floating_numbers[2].color, [255, 59, 40, 255]);

        assert_eq!(eng.floating_numbers[3].tier, 2);
        assert!(eng.floating_numbers[3].is_crit);
        assert!((eng.floating_numbers[3].vel.y - 6.2).abs() < 1e-4);
        assert!(eng.floating_numbers[3].scale > eng.floating_numbers[0].scale);

        let y0 = eng.floating_numbers[3].pos.y;
        let vy0 = eng.floating_numbers[3].vel.y;
        eng.step_vfx(0.10);
        let y1 = eng.floating_numbers[3].pos.y;
        let vy1 = eng.floating_numbers[3].vel.y;
        assert!(y1 > y0, "damage number must pop upward initially ({y0} -> {y1})");
        assert!(vy1 < vy0 - 1.0, "gravity -13.5 must decelerate vertical velocity ({vy0} -> {vy1})");

        // After 0.6s of gravity, vertical velocity arcs downward and clamps gently
        for _ in 0..12 {
            eng.step_vfx(0.05);
        }
        assert!(eng.floating_numbers[3].vel.y >= -2.61);
    }

    #[test]
    fn animated_levelup_selection_confirmation_reroll_reset_and_hud_pulses() {
        let mut eng = test_engine();
        eng.enemies.clear();

        // Level-up triggers hud_level pulse and opens 3-card modal
        eng.xp = eng.xp_to_next + 2.0;
        let _ = eng.tick(0.02, SurvivorsInput::default(), |_| false);
        assert_eq!(eng.phase, SurvivorsPhase::LevelUpChoice);
        assert!(
            eng.ui_animator
                .states
                .get("hud_level")
                .is_some_and(|s| s.pulse_t > 0.9)
        );

        // Advance anim timer, then Reroll resets levelup_anim_t -> 0.0 and plays ui.button.click
        let _ = eng.tick(0.05, SurvivorsInput::default(), |_| false);
        assert!(eng.levelup_anim_t > 0.0);
        let reroll_ev = eng.apply_ui_action(SurvivorsUiAction::RerollCards);
        assert_eq!(eng.levelup_anim_t, 0.0);
        assert_eq!(eng.levelup_selected_idx, None);
        assert!(reroll_ev.sounds.iter().any(|s| s.sound_id.contains("ui.button.click")));

        // Hotkey / UI card pick starts 0.28s animated confirmation with chimes & locks double-picks
        let sel_ev = eng.tick(
            0.02,
            SurvivorsInput {
                pick_card_idx: Some(0),
                ..Default::default()
            },
            |_| false,
        );
        assert_eq!(eng.phase, SurvivorsPhase::LevelUpChoice);
        assert_eq!(eng.levelup_selected_idx, Some(0));
        assert!(sel_ev.sounds.iter().any(|s| s.sound_id.contains("experience_orb.pickup")));
        assert!(sel_ev.sounds.iter().any(|s| s.sound_id.contains("enchantment_table.use")));

        // Second pick attempt mid-animation must be ignored
        let dup_ev = eng.apply_ui_action(SurvivorsUiAction::PickUpgradeCard(2));
        assert_eq!(eng.levelup_selected_idx, Some(0));
        assert!(dup_ev.sounds.is_empty());

        // Mid-animation (0.16s < 0.28s): still confirming
        for _ in 0..4 {
            let _ = eng.tick(0.04, SurvivorsInput::default(), |_| false);
        }
        assert_eq!(eng.phase, SurvivorsPhase::LevelUpChoice);
        assert_eq!(eng.levelup_selected_idx, Some(0));

        // Past 0.28s: automatically commits card & resumes Playing!
        for _ in 0..4 {
            let _ = eng.tick(0.04, SurvivorsInput::default(), |_| false);
        }
        assert_eq!(eng.phase, SurvivorsPhase::Playing);
        assert_eq!(eng.levelup_selected_idx, None);

        // Direct pick_upgrade_card commits immediately for synchronous callers/tests
        eng.xp = eng.xp_to_next + 2.0;
        let _ = eng.tick(0.02, SurvivorsInput::default(), |_| false);
        assert_eq!(eng.phase, SurvivorsPhase::LevelUpChoice);
        let mut imm_ev = SurvivorsStepEvents::default();
        assert!(eng.pick_upgrade_card(0, &mut imm_ev));
        assert_eq!(eng.phase, SurvivorsPhase::Playing);

        // Emerald pickup triggers hud_emeralds pulse
        let p = eng.player_pos;
        eng.spawn_orb(p, SurvivorOrbKind::Emerald, 2.0);
        let _ = eng.tick(0.02, SurvivorsInput::default(), |_| false);
        assert!(
            eng.ui_animator
                .states
                .get("hud_emeralds")
                .is_some_and(|s| s.pulse_t > 0.9)
        );
    }

    #[test]
    fn expressive_hero_lean_bank_squash_footsteps_and_hitstop() {
        let mut eng = test_engine();
        eng.enemies.clear();
        eng.weapons.clear();

        // Sprint straight -> lean forward, build move_speed_norm, emit footstep dust sparks
        eng.sparks.clear();
        for _ in 0..30 {
            let _ = eng.tick(
                0.03,
                SurvivorsInput {
                    move_wasd: Vec2::new(0.0, 1.0),
                    ..Default::default()
                },
                |_| false,
            );
        }
        assert!(eng.player_move_speed_norm > 0.8);
        assert!(eng.player_lean_pitch > 0.18 && eng.player_lean_pitch <= 0.30);
        assert!(!eng.sparks.is_empty(), "sprinting must emit subtle grass/dust footstep sparks");

        // Sharp 90-degree turn -> lateral bank roll engages within ±0.22 rad
        let mut max_bank = 0.0_f32;
        for _ in 0..8 {
            let _ = eng.tick(
                0.03,
                SurvivorsInput {
                    move_wasd: Vec2::new(1.0, 0.0),
                    ..Default::default()
                },
                |_| false,
            );
            max_bank = max_bank.max(eng.player_bank_roll.abs());
        }
        assert!(max_bank > 0.05 && max_bank <= 0.2201, "bank roll={max_bank}");

        // Wind Charge takeoff -> stretch squash_y = 1.18; Mace Air-Slam landing -> squash_y = 0.76 + hitstop!
        eng.spawn_enemy_at(
            SurvivorEnemyKind::RavagerChampion,
            eng.player_pos + Vec3::new(2.0, 0.0, 0.0),
        );
        let _ = eng.tick(
            0.03,
            SurvivorsInput {
                jump_pressed: true,
                ..Default::default()
            },
            |_| false,
        );
        assert!(
            eng.player_squash_y > 1.12,
            "jump takeoff must stretch squash_y near 1.18, got {}",
            eng.player_squash_y
        );

        let mut hitstop_seen = false;
        let mut landing_squash_seen = false;
        for _ in 0..80 {
            let _ = eng.tick(0.03, SurvivorsInput::default(), |_| false);
            if eng.hitstop_timer >= 0.030 {
                hitstop_seen = true;
            }
            if eng.player_on_ground && eng.player_squash_y < 0.85 {
                landing_squash_seen = true;
            }
            if hitstop_seen && landing_squash_seen {
                break;
            }
        }
        assert!(hitstop_seen, "Mace Air-Slam must trigger 0.030-0.045s micro hitstop");
        assert!(landing_squash_seen, "Mace Air-Slam landing must squash player_squash_y to ~0.76");
    }

    #[test]
    fn picking_levelup_card_stops_residual_movement_velocity() {
        let mut eng = SurvivorsEngine::new(IVec3::new(0, 64, 0));
        eng.start_run();
        for _ in 0..10 {
            let _ = eng.tick(
                0.03,
                SurvivorsInput {
                    move_wasd: Vec2::new(1.0, 0.0),
                    ..Default::default()
                },
                |_| false,
            );
        }
        assert!(eng.player_vel.length() > 1.0);

        let mut ev = SurvivorsStepEvents::default();
        eng.open_next_levelup_modal(&mut ev);
        assert_eq!(eng.phase, SurvivorsPhase::LevelUpChoice);
        assert!(eng.pick_upgrade_card(0, &mut ev));
        assert_eq!(eng.phase, SurvivorsPhase::Playing);
        assert_eq!(eng.player_vel, Vec3::ZERO);

        let pos_after_pick = eng.player_pos;
        for _ in 0..10 {
            let _ = eng.tick(0.03, SurvivorsInput::default(), |_| false);
        }
        assert!(
            (eng.player_pos - pos_after_pick).length() < 1e-4,
            "hero must not drift after picking a level-up card with no movement keys held"
        );
    }
}
