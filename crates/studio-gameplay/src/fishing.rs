//! **Riverfront Fishing — Stardew Horizon Edition** (Showcase #5)
//!
//! A cozy, deterministic Stardew-Valley-inspired Minecraft fishing experience running natively
//! in Horizon Minecraft 26.3:
//! - Scenic river, oak fishing dock with warm lanterns, lush wildflower/reed riverbanks, and a
//!   distant rolling evergreen Spruce & Oak forest (`build_fishing_river_blocks`).
//! - Opening `BoatIntro` cutscene where the player rows out from the wooden dock into the center
//!   of the river as the camera glides smoothly into third-person over-the-shoulder framing.
//! - Cast power meter, parabolic 3D red-and-white bobber cast, concentric ripple wait, snappy
//!   `! BITE !` hook, and an authentic **Stardew Valley vertical fishing bar minigame** across
//!   8 distinct Minecraft-themed fish species (`RiverCod` through legendary `DiamondLeviathan`).
//! - Hero `CatchCelebration` front-3/4 orbit showcasing the 3D voxel fish hoisted above the
//!   player's hands alongside a cozy wooden/gold Catch Showcase Card & Species Journal.
//!
//! Coordinate convention (matching Horizon Minecraft 26.3):
//! - `origin = (0, 64, 0)` places the river water surface at `y = origin.y` (`64.0`).
//! - Boat launches from the dock at `z = origin.z - 7.0` and rows South along `+Z` to `z = origin.z`.
//! - `player_yaw = 0°` faces `+Z` (downriver toward the distant pine forest);
//!   `forward = (-sin(yaw), 0, cos(yaw))`, `right = (-cos(yaw), 0, -sin(yaw))`.

use egui::{
    Align2, Color32, CornerRadius, FontId, Painter, Pos2, Rect, Sense, Stroke, StrokeKind, Ui,
    Vec2,
};
use glam::{IVec3, Vec3};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const BOAT_INTRO_DURATION_S: f32 = 2.6;
const CAST_DURATION_S: f32 = 0.55;
const BITE_AUTO_HOOK_WINDOW_S: f32 = 0.65;
const CELEBRATION_DURATION_S: f32 = 3.2;
const CELEBRATION_SKIP_MIN_S: f32 = 1.1;

const DOCK_LAUNCH_Z_REL: f32 = -7.0;
const RIVER_CENTER_X_REL: f32 = 0.5;
const RIVER_CENTER_Z_REL: f32 = 0.0;

const REEL_BAR_HEIGHT: f32 = 0.26;
const REEL_START_PROGRESS: f32 = 0.26;
const REEL_GRAVITY: f32 = 2.05;
const REEL_THRUST: f32 = 4.25;
const REEL_FILL_RATE: f32 = 0.25;
const REEL_DRAIN_RATE: f32 = 0.14;
const REEL_TICK_INTERVAL_S: f32 = 0.18;

// Cozy Stardew wooden/gold/aqua palette
const WOOD_DARK: Color32 = Color32::from_rgb(56, 36, 22);
const WOOD_MID: Color32 = Color32::from_rgb(92, 58, 34);
const WOOD_BORDER: Color32 = Color32::from_rgb(168, 118, 66);
const PARCHMENT_BG: Color32 = Color32::from_rgb(244, 232, 204);
const PARCHMENT_INK: Color32 = Color32::from_rgb(54, 34, 18);
const GOLD_BRIGHT: Color32 = Color32::from_rgb(252, 208, 72);
const GOLD_DEEP: Color32 = Color32::from_rgb(186, 134, 28);
const AQUA_BRIGHT: Color32 = Color32::from_rgb(72, 224, 212);
const AQUA_DEEP: Color32 = Color32::from_rgb(18, 86, 108);
const EMERALD_BRIGHT: Color32 = Color32::from_rgb(76, 228, 122);
const CORAL_WARN: Color32 = Color32::from_rgb(245, 104, 86);

/// Stardew-style movement AI archetype for the hooked fish inside the vertical column.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FishBehavior {
    /// Gentle, rhythmic drifting up and down the water column.
    Smooth,
    /// Tends to sink toward the bottom with deliberate downward dives.
    Sinker,
    /// Buoyant swimmer that drifts and surges toward the top of the column.
    Floater,
    /// Quick, decisive bursts across the column with brief rests.
    Darting,
    /// Erratic high-speed legendary lunges and sudden reversals.
    Legendary,
}

impl FishBehavior {
    pub fn label(self) -> &'static str {
        match self {
            Self::Smooth => "Smooth",
            Self::Sinker => "Sinker",
            Self::Floater => "Floater",
            Self::Darting => "Darting",
            Self::Legendary => "Legendary",
        }
    }
}

/// 3D voxel rendering hints so `studio-engine` can render every caught fish distinctly in Horizon.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FishGeometryHint {
    pub body_size: Vec3,
    pub tail_size: Vec3,
    pub fin_size: Vec3,
    pub primary_rgb: [f32; 3],
    pub accent_rgb: [f32; 3],
    pub has_crown: bool,
    pub spiky: bool,
    pub emissive: bool,
}

/// The 8 distinct Riverfront Fishing species with Stardew behaviors, rarities, sizes, and values.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum FishSpecies {
    RiverCod,
    GoldenSalmon,
    EmeraldTrout,
    SunburstPuffer,
    PrismarineBass,
    SculkEel,
    AxolotlKoi,
    DiamondLeviathan,
}

impl FishSpecies {
    pub const ALL: [Self; 8] = [
        Self::RiverCod,
        Self::GoldenSalmon,
        Self::EmeraldTrout,
        Self::SunburstPuffer,
        Self::PrismarineBass,
        Self::SculkEel,
        Self::AxolotlKoi,
        Self::DiamondLeviathan,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::RiverCod => "River Cod",
            Self::GoldenSalmon => "Golden Salmon",
            Self::EmeraldTrout => "Emerald Trout",
            Self::SunburstPuffer => "Sunburst Puffer",
            Self::PrismarineBass => "Prismarine Bass",
            Self::SculkEel => "Sculk Eel",
            Self::AxolotlKoi => "Axolotl Koi",
            Self::DiamondLeviathan => "Diamond Leviathan",
        }
    }

    pub fn rarity_label(self) -> &'static str {
        match self {
            Self::RiverCod | Self::GoldenSalmon => "Common",
            Self::EmeraldTrout | Self::SunburstPuffer => "Uncommon",
            Self::PrismarineBass | Self::SculkEel => "Rare",
            Self::AxolotlKoi => "Epic",
            Self::DiamondLeviathan => "Legendary",
        }
    }

    /// Star rating in `1..=5`.
    #[inline]
    pub fn rarity_stars(self) -> u8 {
        match self {
            Self::RiverCod => 1,
            Self::GoldenSalmon | Self::EmeraldTrout => 2,
            Self::SunburstPuffer | Self::PrismarineBass => 3,
            Self::SculkEel | Self::AxolotlKoi => 4,
            Self::DiamondLeviathan => 5,
        }
    }

    pub fn stars_text(self) -> &'static str {
        match self.rarity_stars() {
            1 => "★",
            2 => "★★",
            3 => "★★★",
            4 => "★★★★",
            _ => "★★★★★",
        }
    }

    #[inline]
    pub fn behavior(self) -> FishBehavior {
        match self {
            Self::RiverCod => FishBehavior::Smooth,
            Self::GoldenSalmon => FishBehavior::Sinker,
            Self::EmeraldTrout => FishBehavior::Smooth,
            Self::SunburstPuffer => FishBehavior::Floater,
            Self::PrismarineBass => FishBehavior::Darting,
            Self::SculkEel => FishBehavior::Darting,
            Self::AxolotlKoi => FishBehavior::Floater,
            Self::DiamondLeviathan => FishBehavior::Legendary,
        }
    }

    /// Inclusive `(min_cm, max_cm)` length range.
    #[inline]
    pub fn length_range_cm(self) -> (u32, u32) {
        match self {
            Self::RiverCod => (25, 48),
            Self::GoldenSalmon => (40, 72),
            Self::EmeraldTrout => (35, 65),
            Self::SunburstPuffer => (22, 40),
            Self::PrismarineBass => (55, 90),
            Self::SculkEel => (75, 125),
            Self::AxolotlKoi => (45, 75),
            Self::DiamondLeviathan => (120, 210),
        }
    }

    #[inline]
    pub fn gold_value(self) -> u32 {
        match self {
            Self::RiverCod => 45,
            Self::GoldenSalmon => 85,
            Self::EmeraldTrout => 120,
            Self::SunburstPuffer => 165,
            Self::PrismarineBass => 240,
            Self::SculkEel => 360,
            Self::AxolotlKoi => 480,
            Self::DiamondLeviathan => 1200,
        }
    }

    #[inline]
    pub fn primary_color_rgb(self) -> [f32; 3] {
        match self {
            Self::RiverCod => [0.56, 0.78, 0.78],        // silver-teal
            Self::GoldenSalmon => [0.95, 0.48, 0.34],    // coral-orange
            Self::EmeraldTrout => [0.22, 0.80, 0.46],    // vibrant green-gold
            Self::SunburstPuffer => [0.96, 0.80, 0.24],  // golden-spiky
            Self::PrismarineBass => [0.18, 0.78, 0.82],  // turquoise-cyan
            Self::SculkEel => [0.07, 0.34, 0.42],        // deep-teal
            Self::AxolotlKoi => [0.96, 0.56, 0.76],      // pink-gold shimmering
            Self::DiamondLeviathan => [0.30, 0.88, 0.98], // radiant diamond-blue
        }
    }

    #[inline]
    pub fn accent_color_rgb(self) -> [f32; 3] {
        match self {
            Self::RiverCod => [0.84, 0.92, 0.94],
            Self::GoldenSalmon => [0.98, 0.82, 0.36],
            Self::EmeraldTrout => [0.94, 0.84, 0.30],
            Self::SunburstPuffer => [0.98, 0.94, 0.68],
            Self::PrismarineBass => [0.52, 0.96, 0.92],
            Self::SculkEel => [0.16, 0.94, 0.98],
            Self::AxolotlKoi => [0.98, 0.84, 0.34],
            Self::DiamondLeviathan => [1.0, 0.84, 0.22], // gold crown
        }
    }

    #[inline]
    pub fn ui_color(self) -> Color32 {
        let [r, g, b] = self.primary_color_rgb();
        Color32::from_rgb(
            (r * 255.0).round() as u8,
            (g * 255.0).round() as u8,
            (b * 255.0).round() as u8,
        )
    }

    #[inline]
    pub fn accent_ui_color(self) -> Color32 {
        let [r, g, b] = self.accent_color_rgb();
        Color32::from_rgb(
            (r * 255.0).round() as u8,
            (g * 255.0).round() as u8,
            (b * 255.0).round() as u8,
        )
    }

    /// Relative difficulty scalar in `0.24..=0.92` driving speed and dart frequency.
    #[inline]
    pub fn difficulty(self) -> f32 {
        match self {
            Self::RiverCod => 0.24,
            Self::GoldenSalmon => 0.34,
            Self::EmeraldTrout => 0.42,
            Self::SunburstPuffer => 0.50,
            Self::PrismarineBass => 0.62,
            Self::SculkEel => 0.72,
            Self::AxolotlKoi => 0.78,
            Self::DiamondLeviathan => 0.92,
        }
    }

    /// Base encounter weight; deeper/higher-power casts amplify rarer species odds.
    #[inline]
    pub fn spawn_weight(self) -> f32 {
        match self {
            Self::RiverCod => 28.0,
            Self::GoldenSalmon => 22.0,
            Self::EmeraldTrout => 17.0,
            Self::SunburstPuffer => 13.0,
            Self::PrismarineBass => 9.0,
            Self::SculkEel => 5.5,
            Self::AxolotlKoi => 3.5,
            Self::DiamondLeviathan => 2.0,
        }
    }

    pub fn flavor_note(self) -> &'static str {
        match self {
            Self::RiverCod => "A calm, silver-scaled staple of sun-dappled Minecraft rivers.",
            Self::GoldenSalmon => "Leaps bravely upstream when the spruce shadows lengthen.",
            Self::EmeraldTrout => "Villagers swear its shimmering scales bring good trades.",
            Self::SunburstPuffer => "Puffs up like a miniature sun when surprised on the line!",
            Self::PrismarineBass => "Glints with ocean-monument turquoise in crystal currents.",
            Self::SculkEel => "Hums softly with Deep Dark bioluminescence beneath the surface.",
            Self::AxolotlKoi => "A rare pink-and-gold river jewel that radiates cozy luck.",
            Self::DiamondLeviathan => "Mythic crowned sovereign of the Horizon river — a true trophy!",
        }
    }

    /// Voxel geometry dimensions & accents for solid 3D rendering when hoisted in celebration.
    pub fn geometry_hint(self) -> FishGeometryHint {
        let primary_rgb = self.primary_color_rgb();
        let accent_rgb = self.accent_color_rgb();
        match self {
            Self::RiverCod => FishGeometryHint {
                body_size: Vec3::new(0.22, 0.26, 0.58),
                tail_size: Vec3::new(0.08, 0.24, 0.20),
                fin_size: Vec3::new(0.32, 0.08, 0.16),
                primary_rgb,
                accent_rgb,
                has_crown: false,
                spiky: false,
                emissive: false,
            },
            Self::GoldenSalmon => FishGeometryHint {
                body_size: Vec3::new(0.24, 0.30, 0.72),
                tail_size: Vec3::new(0.08, 0.28, 0.22),
                fin_size: Vec3::new(0.36, 0.08, 0.18),
                primary_rgb,
                accent_rgb,
                has_crown: false,
                spiky: false,
                emissive: false,
            },
            Self::EmeraldTrout => FishGeometryHint {
                body_size: Vec3::new(0.24, 0.28, 0.66),
                tail_size: Vec3::new(0.08, 0.26, 0.22),
                fin_size: Vec3::new(0.36, 0.08, 0.18),
                primary_rgb,
                accent_rgb,
                has_crown: false,
                spiky: false,
                emissive: false,
            },
            Self::SunburstPuffer => FishGeometryHint {
                body_size: Vec3::new(0.44, 0.44, 0.46),
                tail_size: Vec3::new(0.10, 0.18, 0.16),
                fin_size: Vec3::new(0.56, 0.10, 0.14),
                primary_rgb,
                accent_rgb,
                has_crown: false,
                spiky: true,
                emissive: false,
            },
            Self::PrismarineBass => FishGeometryHint {
                body_size: Vec3::new(0.30, 0.38, 0.80),
                tail_size: Vec3::new(0.10, 0.34, 0.24),
                fin_size: Vec3::new(0.44, 0.10, 0.22),
                primary_rgb,
                accent_rgb,
                has_crown: false,
                spiky: false,
                emissive: false,
            },
            Self::SculkEel => FishGeometryHint {
                body_size: Vec3::new(0.20, 0.22, 1.04),
                tail_size: Vec3::new(0.08, 0.20, 0.30),
                fin_size: Vec3::new(0.28, 0.12, 0.42),
                primary_rgb,
                accent_rgb,
                has_crown: false,
                spiky: false,
                emissive: true,
            },
            Self::AxolotlKoi => FishGeometryHint {
                body_size: Vec3::new(0.28, 0.32, 0.72),
                tail_size: Vec3::new(0.10, 0.32, 0.26),
                fin_size: Vec3::new(0.48, 0.14, 0.22),
                primary_rgb,
                accent_rgb,
                has_crown: false,
                spiky: false,
                emissive: true,
            },
            Self::DiamondLeviathan => FishGeometryHint {
                body_size: Vec3::new(0.42, 0.48, 1.24),
                tail_size: Vec3::new(0.12, 0.46, 0.36),
                fin_size: Vec3::new(0.68, 0.14, 0.32),
                primary_rgb,
                accent_rgb,
                has_crown: true,
                spiky: false,
                emissive: true,
            },
        }
    }
}

/// High-level phase of the Riverfront Fishing gameplay loop.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum FishingPhase {
    #[default]
    TitleMenu,
    BoatIntro,
    IdleReady,
    Casting,
    WaitingForBite,
    ReelingMinigame,
    CatchCelebration,
}

/// Per-frame player inputs fed to [`FishingEngine::step`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FishingInput {
    /// `Space` or Left Mouse Button currently held (charges cast / lifts Stardew bar).
    pub action_held: bool,
    /// Edge-triggered press this frame (hooks bite / skips celebration after 1.1s).
    pub action_pressed: bool,
    /// Edge-triggered release this frame (launches charged cast).
    pub action_released: bool,
    /// Optional gentle horizontal yaw nudge in degrees (e.g. `A`/`D` or mouse drag).
    pub look_yaw_delta: f32,
}

/// Discrete audio/VFX trigger events emitted by [`FishingEngine::step`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FishingEvents {
    pub cast_launched: bool,
    pub water_splash: bool,
    pub fish_bite: bool,
    pub reel_tick: bool,
    pub fish_caught: Option<FishSpecies>,
    pub fish_escaped: bool,
    pub row_stroke: bool,
}

/// Menu action returned by [`draw_fishing_menu_overlay`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FishingMenuAction {
    StartFishing,
    ReturnToEditor,
}

/// Summary of the most recently caught fish displayed during [`FishingPhase::CatchCelebration`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CatchRecord {
    pub species: FishSpecies,
    pub length_cm: u32,
    pub gold_earned: u32,
    pub new_record: bool,
}

/// Complete deterministic **Riverfront Fishing** game state & Stardew minigame engine.
#[derive(Clone, Debug)]
pub struct FishingEngine {
    pub origin: IVec3,
    pub phase: FishingPhase,
    pub seed: u64,

    // Boat & player state
    pub boat_x: f32,
    pub boat_z: f32,
    pub player_yaw_deg: f32,
    pub water_time_s: f32,

    // Intro cutscene
    pub intro_timer: f32,

    // Casting & bobber state
    pub cast_charging: bool,
    pub cast_power: f32,
    cast_power_dir: f32,
    pub cast_timer: f32,
    bobber_start: Vec3,
    bobber_target: Vec3,
    bobber_current: Vec3,

    // Waiting for bite
    pub wait_timer: f32,
    pub bite_delay_s: f32,
    pub bite_active: bool,
    pub bite_window_timer: f32,
    pub ripple_phase: f32,

    // Stardew Valley vertical fishing bar minigame
    pub active_fish: FishSpecies,
    pub bar_bottom: f32,
    pub bar_height: f32,
    pub bar_vel: f32,
    pub fish_pos: f32,
    pub fish_vel: f32,
    pub fish_target: f32,
    pub fish_ai_timer: f32,
    pub progress: f32,
    pub fish_in_bar: bool,
    reel_tick_accum: f32,
    reel_splash_accum: f32,

    // Celebration & notice feedback
    pub celebration_timer: f32,
    pub last_catch: Option<CatchRecord>,
    pub escaped_notice_timer: f32,

    // Persistent session journal & gold
    pub total_gold: u32,
    pub total_catches: u32,
    pub best_lengths_cm: BTreeMap<FishSpecies, u32>,

    // Internal deterministic PRNG & oar stroke tracking
    rng_state: u64,
    last_row_stroke_idx: i32,
}

impl FishingEngine {
    /// Creates a new [`FishingEngine`] anchored at `origin` (water surface at `y = origin.y`).
    pub fn new(origin: IVec3, seed: u64) -> Self {
        let boat_x = origin.x as f32 + RIVER_CENTER_X_REL;
        let boat_z = origin.z as f32 + DOCK_LAUNCH_Z_REL;
        let water_y = origin.y as f32 + 0.05;
        let bobber_init = Vec3::new(boat_x, water_y, boat_z + 6.0);
        Self {
            origin,
            phase: FishingPhase::TitleMenu,
            seed,
            boat_x,
            boat_z,
            player_yaw_deg: 0.0,
            water_time_s: 0.0,
            intro_timer: 0.0,
            cast_charging: false,
            cast_power: 0.0,
            cast_power_dir: 1.0,
            cast_timer: 0.0,
            bobber_start: bobber_init,
            bobber_target: bobber_init,
            bobber_current: bobber_init,
            wait_timer: 0.0,
            bite_delay_s: 2.2,
            bite_active: false,
            bite_window_timer: 0.0,
            ripple_phase: 0.0,
            active_fish: FishSpecies::RiverCod,
            bar_bottom: 0.22,
            bar_height: REEL_BAR_HEIGHT,
            bar_vel: 0.0,
            fish_pos: 0.42,
            fish_vel: 0.0,
            fish_target: 0.55,
            fish_ai_timer: 0.6,
            progress: REEL_START_PROGRESS,
            fish_in_bar: false,
            reel_tick_accum: 0.0,
            reel_splash_accum: 0.0,
            celebration_timer: 0.0,
            last_catch: None,
            escaped_notice_timer: 0.0,
            total_gold: 0,
            total_catches: 0,
            best_lengths_cm: BTreeMap::new(),
            rng_state: seed ^ 0xA5A5_F15B_1234_5679,
            last_row_stroke_idx: -1,
        }
    }

    /// Starts the fishing session, transitioning from `TitleMenu` into the `BoatIntro` cutscene.
    pub fn start_fishing(&mut self) {
        self.phase = FishingPhase::BoatIntro;
        self.intro_timer = 0.0;
        self.boat_x = self.origin.x as f32 + RIVER_CENTER_X_REL;
        self.boat_z = self.origin.z as f32 + DOCK_LAUNCH_Z_REL;
        self.player_yaw_deg = 0.0;
        self.cast_charging = false;
        self.cast_power = 0.0;
        self.cast_power_dir = 1.0;
        self.bite_active = false;
        self.escaped_notice_timer = 0.0;
        self.last_row_stroke_idx = -1;
    }

    /// Immediately positions the boat in the center of the river in [`FishingPhase::IdleReady`].
    pub fn skip_intro_to_ready(&mut self) {
        self.phase = FishingPhase::IdleReady;
        self.intro_timer = BOAT_INTRO_DURATION_S;
        self.boat_x = self.origin.x as f32 + RIVER_CENTER_X_REL;
        self.boat_z = self.origin.z as f32 + RIVER_CENTER_Z_REL;
        self.player_yaw_deg = 0.0;
        self.cast_charging = false;
        self.cast_power = 0.0;
        self.cast_power_dir = 1.0;
        self.bite_active = false;
    }

    /// Returns cleanly to the scenic [`FishingPhase::TitleMenu`] overlooking the dock & river.
    pub fn reset_to_menu(&mut self) {
        self.phase = FishingPhase::TitleMenu;
        self.intro_timer = 0.0;
        self.boat_x = self.origin.x as f32 + RIVER_CENTER_X_REL;
        self.boat_z = self.origin.z as f32 + DOCK_LAUNCH_Z_REL;
        self.player_yaw_deg = 0.0;
        self.cast_charging = false;
        self.cast_power = 0.0;
        self.bite_active = false;
    }

    /// Water surface height in world coordinates.
    #[inline]
    pub fn water_surface_y(&self) -> f32 {
        self.origin.y as f32 + 0.05
    }

    /// World position of the wooden fishing boat floating on the river.
    #[inline]
    pub fn boat_pos(&self) -> Vec3 {
        let bob = (self.water_time_s * 2.1).sin() * 0.045;
        Vec3::new(self.boat_x, self.water_surface_y() + bob, self.boat_z)
    }

    /// World position of the player standing/sitting inside the wooden fishing boat.
    #[inline]
    pub fn player_pos(&self) -> Vec3 {
        self.boat_pos() + Vec3::new(0.0, 0.28, 0.0)
    }

    /// Player horizontal facing yaw in degrees (`0°` = South `+Z` downriver).
    #[inline]
    pub fn player_yaw(&self) -> f32 {
        self.player_yaw_deg
    }

    /// Current oar sweep angle in radians (`0.0` when resting, rhythmic stroke during `BoatIntro`).
    #[inline]
    pub fn row_angle(&self) -> f32 {
        if self.phase == FishingPhase::BoatIntro {
            let fade = (1.0 - ((self.intro_timer - 2.15) / 0.45).clamp(0.0, 1.0)).clamp(0.0, 1.0);
            (self.intro_timer * std::f32::consts::TAU * 1.35).sin() * 0.72 * fade
        } else {
            (self.water_time_s * 1.1).sin() * 0.04
        }
    }

    /// Normalized fishing rod flex in `0.0..=1.0` (useful for bending the 3D fishing pole).
    #[inline]
    pub fn rod_bend(&self) -> f32 {
        match self.phase {
            FishingPhase::IdleReady if self.cast_charging => (self.cast_power * 0.65).clamp(0.0, 1.0),
            FishingPhase::Casting => ((1.0 - self.cast_timer / CAST_DURATION_S) * 0.45).clamp(0.0, 1.0),
            FishingPhase::WaitingForBite if self.bite_active => 0.55,
            FishingPhase::ReelingMinigame => {
                let struggle = (self.water_time_s * 14.0).sin() * 0.12;
                let base = if self.fish_in_bar { 0.72 } else { 0.46 };
                (base + struggle + self.active_fish.difficulty() * 0.2).clamp(0.15, 1.0)
            }
            _ => 0.0,
        }
    }

    /// World position of the fishing rod tip (aligned with the seated angler's rod grip).
    pub fn rod_tip_pos(&self) -> Vec3 {
        let p = self.player_pos();
        let (fwd, right) = yaw_basis(self.player_yaw_deg);
        let bend = self.rod_bend();

        match self.phase {
            FishingPhase::IdleReady if self.cast_charging => {
                let back = 0.72 * self.cast_power;
                p + right * 0.36 + fwd * (0.95 - back * 1.45) + Vec3::Y * (1.58 + back * 0.62)
            }
            FishingPhase::Casting => {
                let t = (self.cast_timer / CAST_DURATION_S).clamp(0.0, 1.0);
                let whip = (1.0 - t).powi(2);
                p + right * 0.36 + fwd * (1.72 - whip * 0.55) + Vec3::Y * (1.42 + whip * 0.45)
            }
            FishingPhase::ReelingMinigame => {
                let jitter = (self.water_time_s * 18.0).sin() * 0.05;
                p + right * (0.36 + jitter)
                    + fwd * (1.68 + bend * 0.28)
                    + Vec3::Y * (1.46 - bend * 0.42)
            }
            _ => p + right * 0.36 + fwd * 1.62 + Vec3::Y * 1.48,
        }
    }

    /// Active world position of the 3D red-and-white fishing bobber, if cast into the river.
    pub fn bobber_pos(&self) -> Option<Vec3> {
        match self.phase {
            FishingPhase::Casting | FishingPhase::WaitingForBite | FishingPhase::ReelingMinigame => {
                Some(self.bobber_current)
            }
            _ => None,
        }
    }

    /// World position, caught [`FishSpecies`], and proud roll-wobble angle (radians) of the held
    /// 3D voxel fish during [`FishingPhase::CatchCelebration`], aligned cleanly above the seated
    /// angler's raised hands!
    pub fn held_fish_pose(&self) -> Option<(Vec3, FishSpecies, f32)> {
        if self.phase != FishingPhase::CatchCelebration {
            return None;
        }
        let rec = self.last_catch?;
        let p = self.player_pos();
        let (fwd, _right) = yaw_basis(self.player_yaw_deg);
        // Nestled directly between the seated angler's two raised hands above the straw hat!
        let hands_target = p + fwd * 0.08 + Vec3::Y * 1.72;

        let pop_t = (self.celebration_timer / 0.52).clamp(0.0, 1.0);
        let smooth_t = smoothstep(pop_t);
        let arc_y = (pop_t * std::f32::consts::PI).sin() * 0.95;

        let start = self.bobber_current;
        let base_pos = start.lerp(hands_target, smooth_t) + Vec3::Y * arc_y;

        let settle_t = ((self.celebration_timer - 0.52) / 0.35).clamp(0.0, 1.0);
        let hover = (self.celebration_timer * 4.2).sin() * 0.06 * settle_t;
        let wobble = (self.celebration_timer * 6.8).sin() * 0.22 * settle_t;

        Some((base_pos + Vec3::Y * hover, rec.species, wobble))
    }

    /// Alias for [`Self::held_fish_pose`] returning `(world_pos, species, wobble_rad)`.
    #[inline]
    pub fn held_fish_world_pos(&self) -> Option<(Vec3, FishSpecies, f32)> {
        self.held_fish_pose()
    }

    /// Number of unique fish species caught in this session (`0..=8`).
    #[inline]
    pub fn discovered_species_count(&self) -> usize {
        self.best_lengths_cm.len()
    }

    /// Returns `true` while the hooked fish icon overlaps the green catch zone bar.
    #[inline]
    pub fn is_fish_in_bar(&self) -> bool {
        self.fish_in_bar
    }

    /// Computes `(eye_pos, look_target, fov_deg)` across all phases:
    /// - `TitleMenu`: elevated scenic dock & river vista
    /// - `BoatIntro`: sweeping glide from riverside wide shot into over-the-shoulder fishing view
    /// - `IdleReady` / `Casting` / `WaitingForBite` / `ReelingMinigame`: 3rd-person over-the-shoulder
    /// - `CatchCelebration`: hero front-3/4 orbit showcasing player holding the caught fish aloft
    pub fn camera_override(&self) -> (Vec3, Vec3, f32) {
        let p = self.player_pos();
        let (fwd, right) = yaw_basis(self.player_yaw_deg);

        // Over-the-shoulder 3rd-person fishing camera pose framed for the seated angler in the boat,
        // showcasing seated knees, curved 3-segment rod, spinning reel + cranking left hand, and bobber.
        let ots_eye = p - fwd * 2.68 + right * 1.24 + Vec3::Y * 1.84;
        let ots_target = p + fwd * 11.4 + Vec3::Y * 0.44;

        match self.phase {
            FishingPhase::TitleMenu => {
                let sway = (self.water_time_s * 0.35).sin() * 0.9;
                let eye = Vec3::new(
                    self.origin.x as f32 - 8.2 + sway,
                    self.origin.y as f32 + 5.6,
                    self.origin.z as f32 - 13.5,
                );
                let target = Vec3::new(
                    self.origin.x as f32 + 0.5,
                    self.origin.y as f32 + 1.4,
                    self.origin.z as f32 + 11.0,
                );
                (eye, target, 58.0)
            }
            FishingPhase::BoatIntro => {
                // Cinematic front-3/4 riverside shot showcasing the seated angler actively rowing
                // both oars with torso lean & water splashes, then smoothly swinging behind into OTS!
                let row_eye = p + fwd * 3.15 + right * 2.65 + Vec3::Y * 1.88;
                let row_target = p + fwd * 0.15 + Vec3::Y * 0.88;
                let swing_t = smoothstep(
                    ((self.intro_timer - 1.55) / (BOAT_INTRO_DURATION_S - 1.55)).clamp(0.0, 1.0),
                );
                let mid_eye = p + right * 3.10 + Vec3::Y * 2.05;
                let eye = quad_bezier(row_eye, mid_eye, ots_eye, swing_t);
                let target = row_target.lerp(ots_target, swing_t);
                let fov = 54.0 + 8.0 * swing_t;
                (eye, target, fov)
            }
            FishingPhase::IdleReady | FishingPhase::Casting | FishingPhase::WaitingForBite => {
                let target = if self.phase == FishingPhase::IdleReady {
                    ots_target
                } else {
                    ots_target.lerp(self.bobber_current + Vec3::Y * 0.3, 0.32)
                };
                (ots_eye, target, 62.0)
            }
            FishingPhase::ReelingMinigame => {
                // Slight dramatic tension zoom & subtle reel vibration
                let intensity = if self.fish_in_bar { 0.014 } else { 0.030 };
                let shake = Vec3::new(
                    (self.water_time_s * 24.0).sin() * intensity,
                    (self.water_time_s * 31.0).cos() * intensity,
                    0.0,
                );
                let eye = ots_eye + fwd * 0.16 + shake;
                let target = ots_target.lerp(self.bobber_current + Vec3::Y * 0.2, 0.42);
                (eye, target, 59.0)
            }
            FishingPhase::CatchCelebration => {
                let orbit_t = smoothstep((self.celebration_timer / 0.72).clamp(0.0, 1.0));
                let gentle_pan = ((self.celebration_timer - 0.72).max(0.0) * 0.45).sin() * 0.22;
                let hero_eye = p + fwd * 3.05 + right * (1.28 + gentle_pan) + Vec3::Y * 1.56;
                let hero_target = p + fwd * 0.12 + Vec3::Y * 1.24;
                // Orbit smoothly around right side so camera never clips through the player's back
                let mid_eye = p + right * 2.75 + Vec3::Y * 1.82;
                let eye = quad_bezier(ots_eye, mid_eye, hero_eye, orbit_t);
                let target = ots_target.lerp(hero_target, orbit_t);
                let fov = 62.0 - 12.0 * orbit_t;
                (eye, target, fov)
            }
        }
    }

    /// Advances the fishing simulation by `dt` seconds.
    pub fn step(&mut self, dt: f32, input: FishingInput) -> FishingEvents {
        let mut events = FishingEvents::default();
        if !dt.is_finite() || dt <= 0.0 {
            return events;
        }
        let dt = dt.min(0.08);
        self.water_time_s += dt;
        self.ripple_phase = (self.ripple_phase + dt * 0.95) % 1.0;

        if self.escaped_notice_timer > 0.0 {
            self.escaped_notice_timer = (self.escaped_notice_timer - dt).max(0.0);
        }

        match self.phase {
            FishingPhase::TitleMenu => {
                // Boat floats quietly beside the dock
            }
            FishingPhase::BoatIntro => {
                self.intro_timer += dt;
                let t = (self.intro_timer / BOAT_INTRO_DURATION_S).clamp(0.0, 1.0);
                let ease = smoothstep(t);
                let start_z = self.origin.z as f32 + DOCK_LAUNCH_Z_REL;
                let end_z = self.origin.z as f32 + RIVER_CENTER_Z_REL;
                self.boat_z = start_z + (end_z - start_z) * ease;
                self.boat_x =
                    self.origin.x as f32 + RIVER_CENTER_X_REL + (t * std::f32::consts::PI).sin() * 0.18;

                // Rhythmic oar stroke SFX trigger (~3 strokes across 2.6s)
                let stroke_idx = (self.intro_timer * 1.35).floor() as i32;
                if stroke_idx > self.last_row_stroke_idx && self.intro_timer < 2.35 {
                    self.last_row_stroke_idx = stroke_idx;
                    events.row_stroke = true;
                }

                if self.intro_timer >= BOAT_INTRO_DURATION_S {
                    self.boat_z = end_z;
                    self.boat_x = self.origin.x as f32 + RIVER_CENTER_X_REL;
                    self.phase = FishingPhase::IdleReady;
                }
            }
            FishingPhase::IdleReady => {
                if input.look_yaw_delta.is_finite() {
                    self.player_yaw_deg = (self.player_yaw_deg + input.look_yaw_delta).clamp(-35.0, 35.0);
                }

                if input.action_held {
                    if !self.cast_charging {
                        self.cast_charging = true;
                        self.cast_power = 0.08;
                        self.cast_power_dir = 1.0;
                    } else {
                        self.cast_power += self.cast_power_dir * dt * 1.35;
                        if self.cast_power >= 1.0 {
                            self.cast_power = 1.0;
                            self.cast_power_dir = -1.0;
                        } else if self.cast_power <= 0.08 {
                            self.cast_power = 0.08;
                            self.cast_power_dir = 1.0;
                        }
                    }
                } else if self.cast_charging || input.action_released {
                    let power = self.cast_power.clamp(0.22, 1.0);
                    self.cast_charging = false;
                    self.launch_cast(power);
                    events.cast_launched = true;
                }
            }
            FishingPhase::Casting => {
                self.cast_timer += dt;
                let t = (self.cast_timer / CAST_DURATION_S).clamp(0.0, 1.0);
                let peak = 2.6 + self.cast_power * 1.7;
                let arc_y = 4.0 * peak * t * (1.0 - t);
                self.bobber_current = self.bobber_start.lerp(self.bobber_target, t) + Vec3::Y * arc_y;

                if t >= 1.0 {
                    self.bobber_current = self.bobber_target;
                    self.phase = FishingPhase::WaitingForBite;
                    self.wait_timer = 0.0;
                    self.bite_active = false;
                    self.bite_window_timer = 0.0;
                    self.bite_delay_s = 1.6 + self.next_f32() * 1.8;
                    self.active_fish = self.roll_species(self.cast_power);
                    events.water_splash = true;
                }
            }
            FishingPhase::WaitingForBite => {
                self.wait_timer += dt;

                if !self.bite_active {
                    // Gentle floating bob on water surface
                    let bob = (self.water_time_s * 3.8).sin() * 0.045;
                    self.bobber_current = Vec3::new(
                        self.bobber_target.x,
                        self.water_surface_y() + bob,
                        self.bobber_target.z,
                    );

                    if input.action_pressed {
                        // Early recast cancel
                        self.phase = FishingPhase::IdleReady;
                        return events;
                    }

                    if self.wait_timer >= self.bite_delay_s {
                        self.bite_active = true;
                        self.bite_window_timer = 0.0;
                        self.bobber_current.y = self.water_surface_y() - 0.24;
                        events.fish_bite = true;
                        events.water_splash = true;
                    }
                } else {
                    self.bite_window_timer += dt;
                    let tug = (self.bite_window_timer * 26.0).sin() * 0.07;
                    self.bobber_current = Vec3::new(
                        self.bobber_target.x + tug,
                        self.water_surface_y() - 0.24,
                        self.bobber_target.z,
                    );

                    if input.action_pressed || self.bite_window_timer >= BITE_AUTO_HOOK_WINDOW_S {
                        self.begin_reeling_minigame();
                    }
                }
            }
            FishingPhase::ReelingMinigame => {
                self.step_reeling_minigame(dt, input.action_held, &mut events);
            }
            FishingPhase::CatchCelebration => {
                self.celebration_timer += dt;
                if (self.celebration_timer >= CELEBRATION_SKIP_MIN_S && input.action_pressed)
                    || self.celebration_timer >= CELEBRATION_DURATION_S
                {
                    self.phase = FishingPhase::IdleReady;
                    self.cast_charging = false;
                    self.cast_power = 0.0;
                }
            }
        }

        events
    }

    fn launch_cast(&mut self, power: f32) {
        self.cast_power = power.clamp(0.22, 1.0);
        let (fwd, _) = yaw_basis(self.player_yaw_deg);
        let cast_dist = 6.5 + self.cast_power * 9.0;
        let tip = self.rod_tip_pos();
        let target_x = (self.boat_x + fwd.x * cast_dist).clamp(
            self.origin.x as f32 - 9.5,
            self.origin.x as f32 + 9.5,
        );
        let target_z = (self.boat_z + fwd.z * cast_dist).clamp(
            self.origin.z as f32 + 4.0,
            self.origin.z as f32 + 24.0,
        );
        self.bobber_start = tip;
        self.bobber_target = Vec3::new(target_x, self.water_surface_y(), target_z);
        self.bobber_current = tip;
        self.cast_timer = 0.0;
        self.phase = FishingPhase::Casting;
    }

    fn begin_reeling_minigame(&mut self) {
        self.phase = FishingPhase::ReelingMinigame;
        self.bite_active = false;
        self.bar_height = REEL_BAR_HEIGHT;
        self.bar_bottom = 0.24;
        self.bar_vel = 0.0;
        self.fish_pos = 0.36;
        self.fish_vel = 0.0;
        self.fish_target = 0.58;
        self.fish_ai_timer = 0.55;
        self.progress = REEL_START_PROGRESS;
        self.fish_in_bar = true;
        self.reel_tick_accum = 0.0;
        self.reel_splash_accum = 0.0;
    }

    fn step_reeling_minigame(&mut self, dt: f32, action_held: bool, events: &mut FishingEvents) {
        // 1. Player green catch-zone bar physics (authentic Stardew buoyancy & bottom bounce)
        let accel = if action_held {
            REEL_THRUST - REEL_GRAVITY
        } else {
            -REEL_GRAVITY
        };
        self.bar_vel = (self.bar_vel + accel * dt).clamp(-1.55, 1.55);
        self.bar_vel *= (1.0 - 2.6 * dt).clamp(0.0, 1.0);
        self.bar_bottom += self.bar_vel * dt;

        let max_bottom = (1.0 - self.bar_height).max(0.05);
        if self.bar_bottom < 0.0 {
            self.bar_bottom = 0.0;
            if self.bar_vel < -0.18 {
                self.bar_vel = -self.bar_vel * 0.34;
            } else {
                self.bar_vel = 0.0;
            }
        } else if self.bar_bottom > max_bottom {
            self.bar_bottom = max_bottom;
            if self.bar_vel > 0.0 {
                self.bar_vel = 0.0;
            }
        }

        // 2. Species-specific Stardew fish AI movement
        self.step_fish_ai(dt);

        // 3. Overlap check & progress fill/drain
        let tolerance = 0.028;
        let in_bar = self.fish_pos >= (self.bar_bottom - tolerance)
            && self.fish_pos <= (self.bar_bottom + self.bar_height + tolerance);
        self.fish_in_bar = in_bar;

        if in_bar {
            self.progress = (self.progress + REEL_FILL_RATE * dt).min(1.0);
            self.reel_tick_accum += dt;
            if self.reel_tick_accum >= REEL_TICK_INTERVAL_S {
                self.reel_tick_accum -= REEL_TICK_INTERVAL_S;
                events.reel_tick = true;
            }
        } else {
            self.progress = (self.progress - REEL_DRAIN_RATE * dt).max(0.0);
        }

        // Animate bobber fighting & splashing closer toward boat as progress increases
        let pull_t = (self.progress * 0.55).clamp(0.0, 0.6);
        let boat_front = self.boat_pos() + yaw_basis(self.player_yaw_deg).0 * 2.2;
        let fight_lateral = (self.water_time_s * 9.5).sin() * 0.55 * (1.0 - self.progress * 0.4);
        let (_, right) = yaw_basis(self.player_yaw_deg);
        let base_bobber = self.bobber_target.lerp(
            Vec3::new(boat_front.x, self.water_surface_y(), boat_front.z),
            pull_t,
        );
        self.bobber_current =
            base_bobber + right * fight_lateral + Vec3::Y * ((self.water_time_s * 16.0).sin() * 0.10 - 0.08);

        self.reel_splash_accum += dt;
        if self.reel_splash_accum >= 0.72 {
            self.reel_splash_accum = 0.0;
            events.water_splash = true;
        }

        // 4. Win or Escape transitions
        if self.progress >= 1.0 {
            let species = self.active_fish;
            let (min_cm, max_cm) = species.length_range_cm();
            let span = max_cm.saturating_sub(min_cm);
            // Slightly bias larger trophy fish on high-power casts
            let roll = (self.next_f32() * 0.78 + self.cast_power * 0.22).clamp(0.0, 1.0);
            let length_cm = min_cm + ((span as f32) * roll).round() as u32;
            let gold = species.gold_value();

            let prev_best = self.best_lengths_cm.get(&species).copied().unwrap_or(0);
            let new_record = length_cm > prev_best;
            if new_record {
                self.best_lengths_cm.insert(species, length_cm);
            }

            self.total_gold = self.total_gold.saturating_add(gold);
            self.total_catches = self.total_catches.saturating_add(1);
            self.last_catch = Some(CatchRecord {
                species,
                length_cm,
                gold_earned: gold,
                new_record,
            });
            self.celebration_timer = 0.0;
            self.phase = FishingPhase::CatchCelebration;
            events.fish_caught = Some(species);
            events.water_splash = true;
        } else if self.progress <= 0.0 {
            self.phase = FishingPhase::IdleReady;
            self.escaped_notice_timer = 2.2;
            self.cast_charging = false;
            self.cast_power = 0.0;
            events.fish_escaped = true;
        }
    }

    fn step_fish_ai(&mut self, dt: f32) {
        let diff = self.active_fish.difficulty();
        let behavior = self.active_fish.behavior();

        self.fish_ai_timer -= dt;
        if self.fish_ai_timer <= 0.0 {
            let r = self.next_f32();
            match behavior {
                FishBehavior::Smooth => {
                    let delta = (r - 0.5) * 0.52;
                    self.fish_target = (self.fish_pos + delta).clamp(0.08, 0.90);
                    self.fish_ai_timer = 0.85 + self.next_f32() * 0.75;
                }
                FishBehavior::Sinker => {
                    if r < 0.62 {
                        self.fish_target = (0.07 + self.next_f32() * 0.34).clamp(0.07, 0.88);
                    } else {
                        self.fish_target = (0.42 + self.next_f32() * 0.40).clamp(0.07, 0.88);
                    }
                    self.fish_ai_timer = 0.65 + self.next_f32() * 0.65;
                }
                FishBehavior::Floater => {
                    if r < 0.62 {
                        self.fish_target = (0.56 + self.next_f32() * 0.36).clamp(0.08, 0.93);
                    } else {
                        self.fish_target = (0.14 + self.next_f32() * 0.42).clamp(0.08, 0.93);
                    }
                    self.fish_ai_timer = 0.60 + self.next_f32() * 0.65;
                }
                FishBehavior::Darting => {
                    let jump = (0.28 + self.next_f32() * 0.42) * if r < 0.5 { -1.0 } else { 1.0 };
                    self.fish_target = (self.fish_pos + jump).clamp(0.06, 0.94);
                    self.fish_ai_timer = 0.38 + self.next_f32() * 0.48;
                }
                FishBehavior::Legendary => {
                    let burst = 0.06 + self.next_f32() * 0.88;
                    self.fish_target = burst;
                    self.fish_ai_timer = 0.28 + self.next_f32() * 0.38;
                }
            }
        }

        let max_speed = match behavior {
            FishBehavior::Smooth => 0.36 + diff * 0.35,
            FishBehavior::Sinker | FishBehavior::Floater => 0.44 + diff * 0.45,
            FishBehavior::Darting => 0.58 + diff * 0.58,
            FishBehavior::Legendary => 0.74 + diff * 0.55,
        };
        let accel_rate = match behavior {
            FishBehavior::Smooth => 2.4,
            FishBehavior::Sinker | FishBehavior::Floater => 3.2,
            FishBehavior::Darting => 5.2,
            FishBehavior::Legendary => 6.8,
        };

        let diff_y = self.fish_target - self.fish_pos;
        let desired_v = (diff_y * 3.8).clamp(-max_speed, max_speed);
        let bias = match behavior {
            FishBehavior::Sinker => -0.06,
            FishBehavior::Floater => 0.06,
            _ => 0.0,
        };
        self.fish_vel += ((desired_v + bias) - self.fish_vel) * (accel_rate * dt).min(1.0);
        self.fish_pos += self.fish_vel * dt;

        if self.fish_pos < 0.06 {
            self.fish_pos = 0.06;
            self.fish_vel = self.fish_vel.abs() * 0.45;
        } else if self.fish_pos > 0.94 {
            self.fish_pos = 0.94;
            self.fish_vel = -self.fish_vel.abs() * 0.45;
        }
    }

    fn roll_species(&mut self, cast_power: f32) -> FishSpecies {
        // High cast power subtly favors rarer deep-river trophies!
        let mut total = 0.0f32;
        let mut weights = [0.0f32; 8];
        for (i, sp) in FishSpecies::ALL.iter().enumerate() {
            let rarity_boost = 1.0 + cast_power * (f32::from(sp.rarity_stars()) - 1.0) * 0.28;
            let w = sp.spawn_weight() * rarity_boost;
            weights[i] = w;
            total += w;
        }
        let mut pick = self.next_f32() * total;
        for (i, sp) in FishSpecies::ALL.iter().enumerate() {
            pick -= weights[i];
            if pick <= 0.0 {
                return *sp;
            }
        }
        FishSpecies::RiverCod
    }

    #[inline]
    fn next_f32(&mut self) -> f32 {
        self.rng_state = self
            .rng_state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let bits = (self.rng_state >> 40) as u32;
        (bits as f32) / ((1u32 << 24) as f32)
    }
}

/// Builds the complete scenic Minecraft 26.3 Riverfront Fishing world anchored at `origin`
/// (typically `(0, 64, 0)`):
/// - Wide 24-block river channel (`x = -12..=12, z = -14..=36`) with sand/gravel/clay riverbed
///   (`y = 61..=62`) and crystal `minecraft:water` (`y = 62..=64`).
/// - Cozy wooden fishing dock (`x = -4..=4, z = -12..=-8`) with oak planks, pilings, railings,
///   tackle barrels, and warm glowing `minecraft:lantern` corner posts.
/// - Lush grass & moss riverbanks (`x = -22..=-13` & `13..=22`) with `minecraft:sugar_cane`,
///   floating `minecraft:lily_pad`s, and wildflower patches.
/// - Distant rolling grassy forest hills (`z = 22..=42, x = -24..=24`, `y = 65..=71`) crowned
///   with **22+ multi-block Spruce & Oak trees** framing the sunlit horizon.
pub fn build_fishing_river_blocks(origin: IVec3) -> Vec<(IVec3, String)> {
    let mut blocks: BTreeMap<(i32, i32, i32), String> = BTreeMap::new();
    let mut set = |dx: i32, dy: i32, dz: i32, id: &str| {
        let p = origin + IVec3::new(dx, dy, dz);
        blocks.insert((p.x, p.y, p.z), id.to_owned());
    };

    // 1. River channel (x = -12..=12, z = -14..=36)
    //    Water surface at dy = 0 (y = 64), water down to dy = -2 (y = 62),
    //    riverbed sand/gravel/clay at dy = -3..=-2 (y = 61..=62), solid subfloor at dy = -4.
    for dz in -14..=36 {
        for dx in -12..=12 {
            let h = coord_hash(dx, dz);
            set(dx, -4, dz, "minecraft:stone");
            let bed_block = match h % 5 {
                0 | 1 => "minecraft:sand",
                2 | 3 => "minecraft:gravel",
                _ => "minecraft:clay",
            };
            set(dx, -3, dz, bed_block);

            // Shallow shelf at the outer river edges (|dx| == 12) for organic shoreline transition
            if dx.abs() == 12 {
                set(dx, -2, dz, bed_block);
                set(dx, -1, dz, "minecraft:water");
                set(dx, 0, dz, "minecraft:water");
            } else {
                set(dx, -2, dz, "minecraft:water");
                set(dx, -1, dz, "minecraft:water");
                set(dx, 0, dz, "minecraft:water");
            }
        }
    }

    // 2. Lush Riverbanks (x = -24..=-13 and x = 13..=24, z = -14..=36)
    for dz in -14i32..=36 {
        for dx in -24i32..=24 {
            if (-12..=12).contains(&dx) {
                continue;
            }
            let dist_from_water = (dx.abs() - 12).max(1);
            let h = coord_hash(dx, dz);

            // Rolling bank elevation rises smoothly away from the water and toward the distant forest
            let forest_lift = if dz >= 22 {
                ((dz - 21) as f32 / 5.0).min(3.0)
            } else {
                0.0
            };
            let hill_wave = ((dx as f32 * 0.24).sin() + (dz as f32 * 0.19).cos()) * 0.85;
            let bank_top = if dist_from_water == 1 {
                0
            } else {
                ((dist_from_water as f32 * 0.36 + forest_lift + hill_wave).round() as i32)
                    .clamp(1, 6)
            };

            set(dx, -4, dz, "minecraft:stone");
            for dy in -3..bank_top {
                set(dx, dy, dz, "minecraft:dirt");
            }
            let top_block = if dist_from_water == 1 && h.is_multiple_of(3) {
                "minecraft:sand"
            } else if h.is_multiple_of(7) {
                "minecraft:moss_block"
            } else {
                "minecraft:grass_block"
            };
            set(dx, bank_top, dz, top_block);

            // Shoreline sugar cane clusters along the water's edge (|dx| == 13)
            if dist_from_water == 1 && dz > -10 && dz < 33 && h.is_multiple_of(6) {
                let cane_h = 2 + (h % 2) as i32;
                for cy in 1..=cane_h {
                    set(dx, bank_top + cy, dz, "minecraft:sugar_cane");
                }
            } else if (2..=8).contains(&dist_from_water) && dz > -12 && dz < 32 {
                // Wildflower patches on lush grass banks
                match h % 19 {
                    1 => set(dx, bank_top + 1, dz, "minecraft:poppy"),
                    4 => set(dx, bank_top + 1, dz, "minecraft:dandelion"),
                    8 => set(dx, bank_top + 1, dz, "minecraft:cornflower"),
                    12 => set(dx, bank_top + 1, dz, "minecraft:oxeye_daisy"),
                    _ => {}
                }
            }
        }
    }

    // 3. Distant Scenic Forest Ridge closing the far horizon (z = 37..=42, x = -24..=24, y = 65..=71)
    let mut ridge_heights: BTreeMap<(i32, i32), i32> = BTreeMap::new();
    for dz in 37..=42 {
        for dx in -24..=24 {
            let h = coord_hash(dx, dz);
            let depth = (dz - 36) as f32;
            let wave = ((dx as f32 * 0.21).cos() * 1.4 + (dz as f32 * 0.35).sin() * 0.9) + depth * 0.72;
            let top_dy = (wave.round() as i32).clamp(1, 7);
            ridge_heights.insert((dx, dz), top_dy);

            set(dx, -4, dz, "minecraft:stone");
            for dy in -3..top_dy {
                set(dx, dy, dz, "minecraft:dirt");
            }
            let top_id = if h.is_multiple_of(6) {
                "minecraft:moss_block"
            } else {
                "minecraft:grass_block"
            };
            set(dx, top_dy, dz, top_id);
        }
    }

    // 4. Floating Lily Pads along calm water edges (well clear of boat & center cast lane)
    const LILY_SPOTS: [(i32, i32); 14] = [
        (-11, -4),
        (-10, -3),
        (-11, 3),
        (-10, 8),
        (-11, 14),
        (-10, 19),
        (-11, 26),
        (11, -5),
        (10, 1),
        (11, 7),
        (10, 12),
        (11, 18),
        (10, 24),
        (11, 30),
    ];
    for (lx, lz) in LILY_SPOTS {
        set(lx, 1, lz, "minecraft:lily_pad");
    }

    // 5. Cozy Wooden Fishing Dock (x = -4..=4, z = -12..=-8) + shoreline boardwalk approach
    // Approach deck connecting back shore to dock
    for dz in -14..=-13 {
        for dx in -2..=2 {
            set(dx, 1, dz, "minecraft:oak_planks");
            if dx == -2 || dx == 2 {
                for py in -3..=0 {
                    set(dx, py, dz, "minecraft:oak_log");
                }
            }
        }
    }
    // Main wooden dock deck at dy = +1 (y = 65)
    for dz in -12..=-8 {
        for dx in -4..=4 {
            set(dx, 1, dz, "minecraft:oak_planks");
        }
    }
    // Oak log pilings reaching deep into the riverbed
    for &(px, pz) in &[
        (-4, -12),
        (0, -12),
        (4, -12),
        (-4, -10),
        (4, -10),
        (-4, -8),
        (4, -8),
    ] {
        for py in -3..=1 {
            set(px, py, pz, "minecraft:oak_log");
        }
    }
    // Dock railings along sides and back (leaving front z = -8 open for boat launch!)
    for dz in -12..=-8 {
        set(-4, 2, dz, "minecraft:oak_fence");
        set(4, 2, dz, "minecraft:oak_fence");
    }
    for dx in -4..=4 {
        if !(-1..=1).contains(&dx) {
            set(dx, 2, -12, "minecraft:oak_fence");
        }
    }
    // Warm glowing lanterns perched atop the four corner posts
    for &(lx, lz) in &[(-4, -8), (4, -8), (-4, -12), (4, -12)] {
        set(lx, 3, lz, "minecraft:lantern");
    }
    // Cozy tackle barrels on the dock
    set(-3, 2, -11, "minecraft:barrel");
    set(3, 2, -11, "minecraft:barrel");

    // 6. Distant Scenic Pine (Spruce) & Oak Forest (24 multi-block trees framing river & horizon!)
    //    Spans z = 22..=41 across both banks and the far ridge, plus 4 scenic flank trees at z = 6..=18.
    let tree_specs: [(i32, i32, bool, i32); 26] = [
        // Scenic riverbank flank trees framing the midground
        (-17, 6, true, 7),
        (17, 8, false, 5),
        (-19, 15, false, 5),
        (18, 17, true, 8),
        // Distant forest flanks (z = 22..=35)
        (-16, 23, true, 7),
        (-21, 25, false, 5),
        (-15, 29, true, 8),
        (-20, 32, true, 7),
        (-16, 35, false, 5),
        (16, 22, true, 8),
        (21, 25, false, 5),
        (15, 28, true, 7),
        (20, 31, true, 8),
        (16, 35, false, 5),
        // Distant horizon ridge forest (z = 37..=41, x = -22..=22) — reflected in the river!
        (-21, 38, true, 8),
        (-16, 40, true, 9),
        (-11, 38, false, 5),
        (-7, 40, true, 8),
        (-2, 38, true, 9),
        (2, 41, false, 5),
        (6, 38, true, 8),
        (11, 40, true, 9),
        (15, 38, false, 5),
        (19, 40, true, 8),
        (-13, 41, true, 7),
        (9, 37, true, 7),
    ];

    for (tx, tz, is_spruce, height) in tree_specs {
        // Find ground surface at (tx, tz)
        let base_dy = if let Some(&h) = ridge_heights.get(&(tx, tz)) {
            h
        } else {
            let dist_from_water = (tx.abs() - 12).max(1);
            let forest_lift = if tz >= 22 {
                ((tz - 21) as f32 / 5.0).min(3.0)
            } else {
                0.0
            };
            let hill_wave = ((tx as f32 * 0.24).sin() + (tz as f32 * 0.19).cos()) * 0.85;
            ((dist_from_water as f32 * 0.36 + forest_lift + hill_wave).round() as i32).clamp(1, 6)
        };

        if is_spruce {
            place_spruce_tree(&mut blocks, origin, tx, base_dy, tz, height);
        } else {
            place_oak_tree(&mut blocks, origin, tx, base_dy, tz, height);
        }
    }

    blocks
        .into_iter()
        .map(|((x, y, z), id)| (IVec3::new(x, y, z), id))
        .collect()
}

fn place_spruce_tree(
    blocks: &mut BTreeMap<(i32, i32, i32), String>,
    origin: IVec3,
    tx: i32,
    base_dy: i32,
    tz: i32,
    height: i32,
) {
    // Trunk
    for y in 1..=height {
        let p = origin + IVec3::new(tx, base_dy + y, tz);
        blocks.insert((p.x, p.y, p.z), "minecraft:spruce_log".to_owned());
    }
    // Layered conical spruce foliage
    let crown_start = (height - 4).max(2);
    for y in crown_start..=height + 1 {
        let layer_from_top = (height + 1) - y;
        let radius: i32 = match layer_from_top {
            0 => 0,
            1 => 1,
            2 | 3 => 2,
            _ => 1,
        };
        for lx in -radius..=radius {
            for lz in -radius..=radius {
                if radius == 2 && lx.abs() == 2 && lz.abs() == 2 {
                    continue;
                }
                if lx == 0 && lz == 0 && y <= height {
                    continue;
                }
                let p = origin + IVec3::new(tx + lx, base_dy + y, tz + lz);
                blocks.insert((p.x, p.y, p.z), "minecraft:spruce_leaves".to_owned());
            }
        }
    }
}

fn place_oak_tree(
    blocks: &mut BTreeMap<(i32, i32, i32), String>,
    origin: IVec3,
    tx: i32,
    base_dy: i32,
    tz: i32,
    height: i32,
) {
    for y in 1..=height {
        let p = origin + IVec3::new(tx, base_dy + y, tz);
        blocks.insert((p.x, p.y, p.z), "minecraft:oak_log".to_owned());
    }
    for dy_off in -1i32..=2 {
        let y = height + dy_off;
        let radius: i32 = if dy_off <= 0 { 2 } else { 1 };
        for lx in -radius..=radius {
            for lz in -radius..=radius {
                if radius == 2 && lx.abs() == 2 && lz.abs() == 2 {
                    continue;
                }
                if dy_off == 2 && lx.abs() == 1 && lz.abs() == 1 {
                    continue;
                }
                if lx == 0 && lz == 0 && y <= height {
                    continue;
                }
                let p = origin + IVec3::new(tx + lx, base_dy + y, tz + lz);
                blocks.insert((p.x, p.y, p.z), "minecraft:oak_leaves".to_owned());
            }
        }
    }
}

#[inline]
fn coord_hash(x: i32, z: i32) -> u32 {
    let mut v = (x as u32).wrapping_mul(374_761_393) ^ (z as u32).wrapping_mul(668_265_263);
    v = (v ^ (v >> 13)).wrapping_mul(1_274_126_177);
    v ^ (v >> 16)
}

#[inline]
fn smoothstep(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[inline]
fn quad_bezier(a: Vec3, b: Vec3, c: Vec3, t: f32) -> Vec3 {
    let u = 1.0 - t;
    a * (u * u) + b * (2.0 * u * t) + c * (t * t)
}

#[inline]
fn yaw_basis(yaw_deg: f32) -> (Vec3, Vec3) {
    let yaw = yaw_deg.to_radians();
    // Minecraft yaw: 0 deg = +Z, +90 deg = -X
    let forward = Vec3::new(-yaw.sin(), 0.0, yaw.cos()).normalize_or(Vec3::Z);
    let right = Vec3::new(-yaw.cos(), 0.0, -yaw.sin()).normalize_or(Vec3::NEG_X);
    (forward, right)
}

// ============================================================================
// Pure `egui 0.38` Cozy Stardew Valley Overlays
// ============================================================================

/// Renders the scenic `"RIVERFRONT FISHING — STARDEW HORIZON EDITION"` title overlay with
/// warm wooden/gold `GO FISHING` CTA and `Back to Studio Editor` button.
pub fn draw_fishing_menu_overlay(
    ui: &mut Ui,
    rect: Rect,
    engine: &FishingEngine,
) -> Option<FishingMenuAction> {
    let painter = ui.painter().with_clip_rect(rect);

    // Subtle sunlit river vignette (keeps the dock, boat, and distant forest shining behind!)
    painter.rect_filled(
        rect,
        CornerRadius::ZERO,
        Color32::from_rgba_unmultiplied(10, 24, 34, 118),
    );

    // Crisp Minecraft pixel-art wooden title plaque (0px radius, 3D pixel bevels + oak rivets)
    let card_w = (rect.width() * 0.56).clamp(360.0, 560.0);
    let card_h = 140.0;
    let card_y = rect.top() + (rect.height() * 0.14).clamp(28.0, 110.0);
    let banner_rect = Rect::from_min_size(
        Pos2::new(rect.center().x - card_w * 0.5, card_y),
        Vec2::new(card_w, card_h),
    );

    draw_mc_wood_panel(&painter, banner_rect, true);

    let title_pos = Pos2::new(banner_rect.center().x, banner_rect.top() + 42.0);
    let title_size = (card_w * 0.068).clamp(24.0, 36.0);
    draw_pixel_shadow_text(
        &painter,
        title_pos,
        Align2::CENTER_CENTER,
        "RIVERFRONT FISHING",
        FontId::monospace(title_size),
        GOLD_BRIGHT,
    );

    // Pixel-stepped aquatic wave rule
    let rule_half = (card_w * 0.34).floor();
    let rule_y = (banner_rect.top() + 72.0).floor();
    let mut wx = banner_rect.center().x - rule_half;
    let mut step = 0usize;
    while wx < banner_rect.center().x + rule_half {
        let col = if step.is_multiple_of(2) {
            AQUA_BRIGHT
        } else {
            Color32::from_rgb(44, 152, 174)
        };
        painter.rect_filled(
            Rect::from_min_size(Pos2::new(wx, rule_y), Vec2::new(6.0, 3.0)),
            CornerRadius::ZERO,
            col,
        );
        wx += 6.0;
        step += 1;
    }

    draw_pixel_shadow_text(
        &painter,
        Pos2::new(banner_rect.center().x, rule_y + 20.0),
        Align2::CENTER_CENTER,
        "MINECRAFT PIXEL FISHING EDITION",
        FontId::monospace(13.5),
        Color32::from_rgb(220, 248, 242),
    );

    let sub_info = if engine.total_catches > 0 {
        format!(
            "{} Caught | {} G | {}/{} Species Discovered",
            engine.total_catches,
            engine.total_gold,
            engine.discovered_species_count(),
            FishSpecies::ALL.len()
        )
    } else {
        "Oak Dock | River Boat | 8 Pixel Fish Species | Catch Bar".to_owned()
    };
    draw_pixel_shadow_text(
        &painter,
        Pos2::new(banner_rect.center().x, banner_rect.bottom() - 18.0),
        Align2::CENTER_CENTER,
        &sub_info,
        FontId::monospace(11.0),
        Color32::from_rgb(240, 224, 186),
    );

    // Authentic Minecraft beveled Gold/Emerald "GO FISHING" button
    let mut action = None;
    let play_w = (rect.width() * 0.28).clamp(224.0, 304.0);
    let play_h = 52.0;
    let play_y = (banner_rect.bottom() + 28.0).max(rect.center().y + 10.0);
    let play_rect = Rect::from_min_size(
        Pos2::new(rect.center().x - play_w * 0.5, play_y),
        Vec2::new(play_w, play_h),
    );
    let play_resp = ui.interact(
        play_rect,
        ui.scope_id().with("fishing_menu_start_btn"),
        Sense::click(),
    );
    let play_hov = play_resp.hovered();
    draw_mc_bevel_button(
        &painter,
        play_rect,
        "GO FISHING",
        FontId::monospace(21.0),
        play_hov,
        Color32::from_rgb(66, 158, 72),
        Color32::from_rgb(120, 218, 124),
        Color32::from_rgb(36, 94, 42),
        Color32::WHITE,
    );
    if play_resp.clicked() {
        action = Some(FishingMenuAction::StartFishing);
    }

    // Authentic Minecraft beveled Stone "Back to Studio Editor" button
    let edit_w = (play_w * 0.86).max(204.0);
    let edit_h = 34.0;
    let edit_rect = Rect::from_min_size(
        Pos2::new(rect.center().x - edit_w * 0.5, play_rect.bottom() + 12.0),
        Vec2::new(edit_w, edit_h),
    );
    let edit_resp = ui.interact(
        edit_rect,
        ui.scope_id().with("fishing_menu_editor_btn"),
        Sense::click(),
    );
    let edit_hov = edit_resp.hovered();
    draw_mc_bevel_button(
        &painter,
        edit_rect,
        "Back to Studio Editor",
        FontId::monospace(12.5),
        edit_hov,
        Color32::from_rgb(112, 112, 112),
        Color32::from_rgb(168, 168, 168),
        Color32::from_rgb(64, 64, 64),
        Color32::from_rgb(242, 242, 242),
    );
    if edit_resp.clicked() {
        action = Some(FishingMenuAction::ReturnToEditor);
    }

    // Bottom crisp pixel control bar
    draw_bottom_prompt_pill(
        &painter,
        rect,
        "Hold Space / Click: Cast & Reel | A/D: Aim | Shift+F5: Editor",
    );

    action
}

/// Renders the full in-game Minecraft Pixel-Art Riverfront Fishing HUD overlay:
/// - Top-Left Minecraft inventory-slot Species Journal & Gold coin panel
/// - Minecraft Advancement-style Boat Intro rowing toast
/// - Segmented pixel Cast Power bar
/// - Crisp pixel `"! BITE !"` alert
/// - **Authentic Minecraft Pixel-Art Vertical Fishing Minigame Bar**
/// - **Minecraft Advancement / Book Parchment Catch Showcase Card**
pub fn draw_fishing_hud_overlay(ui: &mut Ui, rect: Rect, engine: &FishingEngine) {
    let painter = ui.painter().with_clip_rect(rect);

    if engine.phase == FishingPhase::TitleMenu {
        return;
    }

    // 1. Top-Left Minecraft Pixel-Art Gold, Catches & Inventory-Slot Species Journal
    draw_journal_hud_card(&painter, rect, engine);

    // 2. Phase-specific gameplay overlays
    match engine.phase {
        FishingPhase::TitleMenu => {}
        FishingPhase::BoatIntro => {
            let bw = 376.0f32.min(rect.width() - 32.0);
            let bh = 58.0;
            let brect = Rect::from_min_size(
                Pos2::new(rect.center().x - bw * 0.5, rect.bottom() - bh - 22.0),
                Vec2::new(bw, bh),
            );
            // Authentic Minecraft Advancement Toast styling (dark stone/oak beveled plaque + pixel boat icon)
            draw_mc_stone_toast(&painter, brect, GOLD_BRIGHT);
            let icon_slot = Rect::from_min_size(
                Pos2::new(brect.left() + 10.0, brect.center().y - 18.0),
                Vec2::splat(36.0),
            );
            draw_mc_slot(&painter, icon_slot, Color32::from_rgb(38, 66, 84));
            paint_pixel_boat_icon(&painter, icon_slot.center(), 3.0);

            draw_pixel_shadow_text(
                &painter,
                Pos2::new(icon_slot.right() + 12.0, brect.top() + 20.0),
                Align2::LEFT_CENTER,
                "ROWING OUT TO THE RIVER...",
                FontId::monospace(13.5),
                GOLD_BRIGHT,
            );
            draw_pixel_shadow_text(
                &painter,
                Pos2::new(icon_slot.right() + 12.0, brect.bottom() - 17.0),
                Align2::LEFT_CENTER,
                "Calm waters ahead beneath the evergreen ridge",
                FontId::monospace(10.5),
                Color32::from_rgb(228, 236, 232),
            );
        }
        FishingPhase::IdleReady => {
            if engine.escaped_notice_timer > 0.01 {
                let nw = 272.0;
                let nh = 38.0;
                let nrect = Rect::from_min_size(
                    Pos2::new(rect.center().x - nw * 0.5, rect.top() + 86.0),
                    Vec2::new(nw, nh),
                );
                draw_mc_stone_toast(&painter, nrect, CORAL_WARN);
                draw_pixel_shadow_text(
                    &painter,
                    nrect.center(),
                    Align2::CENTER_CENTER,
                    "The fish got away...",
                    FontId::monospace(13.0),
                    Color32::from_rgb(255, 224, 212),
                );
            }

            if engine.cast_charging {
                draw_cast_power_meter(&painter, rect, engine.cast_power);
            } else {
                draw_bottom_prompt_pill(
                    &painter,
                    rect,
                    "Hold [Space / Click] Charge Cast | Release Throw | A/D Aim",
                );
            }
        }
        FishingPhase::Casting => {
            draw_bottom_prompt_pill(&painter, rect, "Casting fishing line out into the river...");
        }
        FishingPhase::WaitingForBite => {
            if engine.bite_active {
                draw_bite_exclamation(&painter, rect, engine.bite_window_timer);
            } else {
                draw_bottom_prompt_pill(
                    &painter,
                    rect,
                    "Bobber floating... Watch for a bite! (Space / Click recast)",
                );
            }
        }
        FishingPhase::ReelingMinigame => {
            draw_stardew_reeling_bar(&painter, rect, engine);
        }
        FishingPhase::CatchCelebration => {
            if let Some(rec) = engine.last_catch {
                draw_catch_celebration_card(&painter, rect, engine, rec);
            }
        }
    }
}

/// Crisp Minecraft pixel-art wooden container (0px radius, 2px black outline, 3px bevels, rivets).
fn draw_mc_wood_panel(painter: &Painter, rect: Rect, gold_trim: bool) {
    // 2px black pixel outer border (notched corners like Minecraft GUI textures)
    painter.rect_filled(
        rect.expand(2.0),
        CornerRadius::ZERO,
        Color32::from_rgb(16, 12, 8),
    );
    // Main warm dark-oak base
    painter.rect_filled(rect, CornerRadius::ZERO, Color32::from_rgb(76, 52, 32));
    // Subtle horizontal wooden plank seam lines every 16px
    let mut py = rect.top() + 16.0;
    while py < rect.bottom() - 6.0 {
        painter.rect_filled(
            Rect::from_min_size(Pos2::new(rect.left() + 4.0, py), Vec2::new(rect.width() - 8.0, 2.0)),
            CornerRadius::ZERO,
            Color32::from_rgba_unmultiplied(44, 28, 16, 130),
        );
        py += 16.0;
    }
    // Top & left highlight bevel (3px)
    let hi = if gold_trim {
        Color32::from_rgb(232, 186, 78)
    } else {
        Color32::from_rgb(138, 98, 60)
    };
    let lo = Color32::from_rgb(42, 26, 16);
    painter.rect_filled(
        Rect::from_min_size(rect.min, Vec2::new(rect.width(), 3.0)),
        CornerRadius::ZERO,
        hi,
    );
    painter.rect_filled(
        Rect::from_min_size(rect.min, Vec2::new(3.0, rect.height())),
        CornerRadius::ZERO,
        hi,
    );
    // Bottom & right shadow bevel (3px)
    painter.rect_filled(
        Rect::from_min_size(Pos2::new(rect.left(), rect.bottom() - 3.0), Vec2::new(rect.width(), 3.0)),
        CornerRadius::ZERO,
        lo,
    );
    painter.rect_filled(
        Rect::from_min_size(Pos2::new(rect.right() - 3.0, rect.top()), Vec2::new(3.0, rect.height())),
        CornerRadius::ZERO,
        lo,
    );
    // Four crisp 3x3 pixel corner rivets
    let rivet = if gold_trim { GOLD_BRIGHT } else { WOOD_DARK };
    for (rx, ry) in [
        (rect.left() + 5.0, rect.top() + 5.0),
        (rect.right() - 8.0, rect.top() + 5.0),
        (rect.left() + 5.0, rect.bottom() - 8.0),
        (rect.right() - 8.0, rect.bottom() - 8.0),
    ] {
        painter.rect_filled(
            Rect::from_min_size(Pos2::new(rx, ry), Vec2::splat(3.0)),
            CornerRadius::ZERO,
            rivet,
        );
    }
}

/// Classic Minecraft Advancement Toast / Slate Stone GUI box (`#212121` core + crisp pixel bevel).
fn draw_mc_stone_toast(painter: &Painter, rect: Rect, accent: Color32) {
    painter.rect_filled(
        rect.expand(2.0),
        CornerRadius::ZERO,
        Color32::from_rgb(14, 14, 16),
    );
    painter.rect_filled(rect, CornerRadius::ZERO, Color32::from_rgb(38, 38, 42));
    // Inner 2px bevel highlight & shadow
    painter.rect_filled(
        Rect::from_min_size(rect.min, Vec2::new(rect.width(), 2.0)),
        CornerRadius::ZERO,
        Color32::from_rgb(86, 86, 94),
    );
    painter.rect_filled(
        Rect::from_min_size(rect.min, Vec2::new(2.0, rect.height())),
        CornerRadius::ZERO,
        Color32::from_rgb(86, 86, 94),
    );
    painter.rect_filled(
        Rect::from_min_size(Pos2::new(rect.left(), rect.bottom() - 2.0), Vec2::new(rect.width(), 2.0)),
        CornerRadius::ZERO,
        Color32::from_rgb(20, 20, 22),
    );
    painter.rect_filled(
        Rect::from_min_size(Pos2::new(rect.right() - 2.0, rect.top()), Vec2::new(2.0, rect.height())),
        CornerRadius::ZERO,
        Color32::from_rgb(20, 20, 22),
    );
    // Crisp 2px accent pixel border inside
    painter.rect_stroke(
        rect.shrink(2.0),
        CornerRadius::ZERO,
        Stroke::new(2.0, accent),
        StrokeKind::Inside,
    );
}

/// Classic Minecraft recessed inventory slot (dark shadow top/left, bright highlight bottom/right).
fn draw_mc_slot(painter: &Painter, rect: Rect, fill: Color32) {
    painter.rect_filled(rect, CornerRadius::ZERO, fill);
    // Dark top & left inset shadow
    painter.rect_filled(
        Rect::from_min_size(rect.min, Vec2::new(rect.width(), 2.0)),
        CornerRadius::ZERO,
        Color32::from_rgb(36, 26, 18),
    );
    painter.rect_filled(
        Rect::from_min_size(rect.min, Vec2::new(2.0, rect.height())),
        CornerRadius::ZERO,
        Color32::from_rgb(36, 26, 18),
    );
    // Bright bottom & right inset highlight
    painter.rect_filled(
        Rect::from_min_size(Pos2::new(rect.left(), rect.bottom() - 2.0), Vec2::new(rect.width(), 2.0)),
        CornerRadius::ZERO,
        Color32::from_rgb(168, 138, 102),
    );
    painter.rect_filled(
        Rect::from_min_size(Pos2::new(rect.right() - 2.0, rect.top()), Vec2::new(2.0, rect.height())),
        CornerRadius::ZERO,
        Color32::from_rgb(168, 138, 102),
    );
}

/// Classic Minecraft 3D-beveled pixel button (0px corner radius, hard pixel shadow text).
#[allow(clippy::too_many_arguments)]
fn draw_mc_bevel_button(
    painter: &Painter,
    rect: Rect,
    label: &str,
    font: FontId,
    hovered: bool,
    base_fill: Color32,
    hi_col: Color32,
    lo_col: Color32,
    text_col: Color32,
) {
    let outline = if hovered {
        Color32::WHITE
    } else {
        Color32::from_rgb(16, 16, 16)
    };
    painter.rect_filled(rect.expand(2.0), CornerRadius::ZERO, outline);
    let fill = if hovered {
        Color32::from_rgb(
            base_fill.r().saturating_add(18),
            base_fill.g().saturating_add(18),
            base_fill.b().saturating_add(18),
        )
    } else {
        base_fill
    };
    painter.rect_filled(rect, CornerRadius::ZERO, fill);
    // Top & left bright bevel
    painter.rect_filled(
        Rect::from_min_size(rect.min, Vec2::new(rect.width(), 2.0)),
        CornerRadius::ZERO,
        hi_col,
    );
    painter.rect_filled(
        Rect::from_min_size(rect.min, Vec2::new(2.0, rect.height())),
        CornerRadius::ZERO,
        hi_col,
    );
    // Bottom & right dark bevel
    painter.rect_filled(
        Rect::from_min_size(Pos2::new(rect.left(), rect.bottom() - 3.0), Vec2::new(rect.width(), 3.0)),
        CornerRadius::ZERO,
        lo_col,
    );
    painter.rect_filled(
        Rect::from_min_size(Pos2::new(rect.right() - 3.0, rect.top()), Vec2::new(3.0, rect.height())),
        CornerRadius::ZERO,
        lo_col,
    );
    draw_pixel_shadow_text(
        painter,
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        font,
        if hovered {
            Color32::from_rgb(255, 255, 168)
        } else {
            text_col
        },
    );
}

/// Renders crisp Minecraft-style text with a hard 2px diagonal drop shadow.
fn draw_pixel_shadow_text(
    painter: &Painter,
    pos: Pos2,
    align: Align2,
    text: &str,
    font: FontId,
    color: Color32,
) {
    painter.text(
        pos + Vec2::new(2.0, 2.0),
        align,
        text,
        font.clone(),
        Color32::from_rgb(24, 18, 14),
    );
    painter.text(pos, align, text, font, color);
}

fn draw_journal_hud_card(painter: &Painter, rect: Rect, engine: &FishingEngine) {
    let card_w = 264.0;
    let card_h = 94.0;
    let card = Rect::from_min_size(
        Pos2::new(rect.left() + 16.0, rect.top() + 16.0),
        Vec2::new(card_w, card_h),
    );
    draw_mc_wood_panel(painter, card, false);

    // Pixel-art Gold Coin sprite + balance + catches count
    paint_pixel_coin(painter, Pos2::new(card.left() + 21.0, card.top() + 21.0), 2.5);
    draw_pixel_shadow_text(
        painter,
        Pos2::new(card.left() + 36.0, card.top() + 21.0),
        Align2::LEFT_CENTER,
        &format!("{} G", engine.total_gold),
        FontId::monospace(15.5),
        GOLD_BRIGHT,
    );
    draw_pixel_shadow_text(
        painter,
        Pos2::new(card.right() - 12.0, card.top() + 21.0),
        Align2::RIGHT_CENTER,
        &format!("{} CAUGHT", engine.total_catches),
        FontId::monospace(11.0),
        Color32::from_rgb(232, 224, 206),
    );

    // Species journal title
    draw_pixel_shadow_text(
        painter,
        Pos2::new(card.left() + 12.0, card.top() + 44.0),
        Align2::LEFT_CENTER,
        &format!(
            "FISH LOG  {}/{}",
            engine.discovered_species_count(),
            FishSpecies::ALL.len()
        ),
        FontId::monospace(10.0),
        AQUA_BRIGHT,
    );

    // 8 authentic recessed Minecraft Inventory Slots showing pixel-art fish icons!
    let slot_sz = 26.0;
    let gap = 4.0;
    let start_x = card.left() + 12.0;
    let slot_y = card.bottom() - slot_sz - 10.0;
    for (idx, sp) in FishSpecies::ALL.iter().enumerate() {
        let sx = start_x + idx as f32 * (slot_sz + gap);
        let slot_rect = Rect::from_min_size(Pos2::new(sx, slot_y), Vec2::splat(slot_sz));
        let discovered = engine.best_lengths_cm.contains_key(sp);
        let slot_bg = if discovered {
            Color32::from_rgb(48, 86, 102)
        } else {
            Color32::from_rgb(46, 36, 28)
        };
        draw_mc_slot(painter, slot_rect, slot_bg);
        if discovered {
            paint_pixel_fish_sprite(painter, slot_rect.center(), 1.65, *sp);
        } else {
            painter.text(
                slot_rect.center(),
                Align2::CENTER_CENTER,
                "?",
                FontId::monospace(11.0),
                Color32::from_rgb(104, 86, 68),
            );
        }
    }
}

fn draw_cast_power_meter(painter: &Painter, rect: Rect, power: f32) {
    let meter_w = 296.0;
    let meter_h = 58.0;
    let box_rect = Rect::from_min_size(
        Pos2::new(rect.center().x - meter_w * 0.5, rect.bottom() - meter_h - 28.0),
        Vec2::new(meter_w, meter_h),
    );
    draw_mc_wood_panel(painter, box_rect, power > 0.90);

    let label = if power > 0.90 {
        "CAST POWER - MAX!!"
    } else {
        "CAST POWER (Release to Cast)"
    };
    draw_pixel_shadow_text(
        painter,
        Pos2::new(box_rect.left() + 12.0, box_rect.top() + 16.0),
        Align2::LEFT_CENTER,
        label,
        FontId::monospace(11.0),
        if power > 0.90 {
            GOLD_BRIGHT
        } else {
            Color32::from_rgb(242, 232, 206)
        },
    );
    draw_pixel_shadow_text(
        painter,
        Pos2::new(box_rect.right() - 12.0, box_rect.top() + 16.0),
        Align2::RIGHT_CENTER,
        &format!("{:.0}%", (power * 100.0).round()),
        FontId::monospace(12.0),
        GOLD_BRIGHT,
    );

    // Minecraft XP-bar style segmented pixel power meter
    let track = Rect::from_min_size(
        Pos2::new(box_rect.left() + 12.0, box_rect.bottom() - 22.0),
        Vec2::new(meter_w - 24.0, 12.0),
    );
    draw_mc_slot(painter, track, Color32::from_rgb(22, 18, 14));

    let inner = track.shrink(2.0);
    let fill_w = (inner.width() * power.clamp(0.0, 1.0)).floor().max(4.0);
    let fill_col = if power > 0.90 {
        GOLD_BRIGHT
    } else if power > 0.62 {
        Color32::from_rgb(176, 224, 64)
    } else {
        EMERALD_BRIGHT
    };
    painter.rect_filled(
        Rect::from_min_size(inner.min, Vec2::new(fill_w, inner.height())),
        CornerRadius::ZERO,
        fill_col,
    );
    // 10 crisp pixel notch dividers like Minecraft's Bossbar / XP Bar
    for i in 1..10 {
        let nx = inner.left() + (inner.width() * (i as f32 / 10.0)).floor();
        painter.rect_filled(
            Rect::from_min_size(Pos2::new(nx, inner.top()), Vec2::new(2.0, inner.height())),
            CornerRadius::ZERO,
            if i == 9 {
                Color32::WHITE
            } else {
                Color32::from_rgba_unmultiplied(18, 14, 10, 180)
            },
        );
    }
}

fn draw_bite_exclamation(painter: &Painter, rect: Rect, bite_t: f32) {
    let pulse = if ((bite_t * 14.0).sin()) > 0.0 { 4.0 } else { 0.0 };
    let w = 248.0 + pulse;
    let h = 72.0 + pulse * 0.5;
    let card = Rect::from_center_size(
        Pos2::new(rect.center().x, rect.top() + rect.height() * 0.27),
        Vec2::new(w, h),
    );
    draw_mc_stone_toast(painter, card, GOLD_BRIGHT);
    draw_pixel_shadow_text(
        painter,
        Pos2::new(card.center().x, card.top() + 26.0),
        Align2::CENTER_CENTER,
        "! BITE !",
        FontId::monospace(28.0),
        GOLD_BRIGHT,
    );
    draw_pixel_shadow_text(
        painter,
        Pos2::new(card.center().x, card.bottom() - 16.0),
        Align2::CENTER_CENTER,
        "PRESS SPACE / CLICK TO HOOK!",
        FontId::monospace(10.5),
        Color32::WHITE,
    );
}

/// Renders the authentic **Minecraft Pixel-Art** Stardew-style vertical fishing column,
/// emerald beveled catch bar, 12x8 pixel-art fish sprite, and segmented XP-style progress bar!
fn draw_stardew_reeling_bar(painter: &Painter, rect: Rect, engine: &FishingEngine) {
    let frame_w = 104.0;
    let frame_h = (rect.height() * 0.56).clamp(248.0, 396.0);
    let anchor_x = (rect.center().x + rect.width() * 0.22).min(rect.right() - frame_w - 22.0);
    let frame_rect = Rect::from_min_size(
        Pos2::new(anchor_x.floor(), (rect.center().y - frame_h * 0.5).floor()),
        Vec2::new(frame_w, frame_h),
    );

    // Crisp pixel-beveled Minecraft Oak Plank board
    draw_mc_wood_panel(painter, frame_rect, engine.fish_in_bar);

    let pad = 12.0;
    let col_w = 48.0;
    let prog_w = 16.0;
    let inner_top = frame_rect.top() + pad + 20.0;
    let inner_bot = frame_rect.bottom() - pad;
    let col_h = (inner_bot - inner_top).max(120.0);

    // Pixel header status inside oak frame
    draw_pixel_shadow_text(
        painter,
        Pos2::new(frame_rect.center().x, frame_rect.top() + 16.0),
        Align2::CENTER_CENTER,
        if engine.fish_in_bar { "REELING!" } else { "CATCH!" },
        FontId::monospace(11.5),
        if engine.fish_in_bar {
            EMERALD_BRIGHT
        } else {
            GOLD_BRIGHT
        },
    );

    let water_rect = Rect::from_min_size(
        Pos2::new(frame_rect.left() + pad, inner_top),
        Vec2::new(col_w, col_h),
    );
    draw_mc_slot(painter, water_rect, AQUA_DEEP);

    // Pixel-stepped Minecraft water depth tiles (8 crisp horizontal blocks)
    let water_inner = water_rect.shrink(2.0);
    let bands = 8;
    for i in 0..bands {
        let frac0 = i as f32 / bands as f32;
        let frac1 = (i + 1) as f32 / bands as f32;
        let band_rect = Rect::from_min_max(
            Pos2::new(water_inner.left(), (water_inner.top() + water_inner.height() * frac0).floor()),
            Pos2::new(water_inner.right(), (water_inner.top() + water_inner.height() * frac1).ceil()),
        );
        let col = Color32::from_rgb(
            (48.0 - frac0 * 28.0) as u8,
            (162.0 - frac0 * 90.0) as u8,
            (204.0 - frac0 * 88.0) as u8,
        );
        painter.rect_filled(band_rect, CornerRadius::ZERO, col);
    }

    // Crisp square 4x4 pixel bubbles rising in the water column (ZERO smooth circles!)
    for b in 0..4 {
        let bx = (water_inner.left() + 6.0 + (b as f32) * 10.0).floor();
        let by_norm = (engine.water_time_s * (0.28 + b as f32 * 0.07) + b as f32 * 0.27) % 1.0;
        let by = (water_inner.bottom() - by_norm * water_inner.height()).floor();
        painter.rect_filled(
            Rect::from_min_size(Pos2::new(bx, by), Vec2::splat(4.0)),
            CornerRadius::ZERO,
            Color32::from_rgba_unmultiplied(190, 242, 255, 130),
        );
        painter.rect_filled(
            Rect::from_min_size(Pos2::new(bx, by), Vec2::splat(2.0)),
            CornerRadius::ZERO,
            Color32::from_rgba_unmultiplied(255, 255, 255, 175),
        );
    }

    // Pixel-beveled Minecraft Emerald Catch Zone Bar
    let bar_top_norm = (engine.bar_bottom + engine.bar_height).clamp(0.0, 1.0);
    let bar_bot_norm = engine.bar_bottom.clamp(0.0, 1.0);
    let bar_y_top = (water_inner.bottom() - bar_top_norm * water_inner.height()).floor();
    let bar_y_bot = (water_inner.bottom() - bar_bot_norm * water_inner.height()).floor();
    let bar_rect = Rect::from_min_max(
        Pos2::new(water_inner.left() + 2.0, bar_y_top),
        Pos2::new(water_inner.right() - 2.0, bar_y_bot),
    );
    let (bar_fill, bar_hi, bar_lo, bar_outline) = if engine.fish_in_bar {
        (
            Color32::from_rgba_unmultiplied(74, 218, 108, 228),
            Color32::from_rgb(176, 255, 176),
            Color32::from_rgb(26, 122, 52),
            GOLD_BRIGHT,
        )
    } else {
        (
            Color32::from_rgba_unmultiplied(112, 168, 86, 196),
            Color32::from_rgb(164, 214, 132),
            Color32::from_rgb(48, 86, 38),
            WOOD_DARK,
        )
    };
    painter.rect_filled(bar_rect, CornerRadius::ZERO, bar_fill);
    painter.rect_filled(
        Rect::from_min_size(bar_rect.min, Vec2::new(bar_rect.width(), 2.0)),
        CornerRadius::ZERO,
        bar_hi,
    );
    painter.rect_filled(
        Rect::from_min_size(bar_rect.min, Vec2::new(2.0, bar_rect.height())),
        CornerRadius::ZERO,
        bar_hi,
    );
    painter.rect_filled(
        Rect::from_min_size(Pos2::new(bar_rect.left(), bar_rect.bottom() - 2.0), Vec2::new(bar_rect.width(), 2.0)),
        CornerRadius::ZERO,
        bar_lo,
    );
    painter.rect_filled(
        Rect::from_min_size(Pos2::new(bar_rect.right() - 2.0, bar_rect.top()), Vec2::new(2.0, bar_rect.height())),
        CornerRadius::ZERO,
        bar_lo,
    );
    painter.rect_stroke(
        bar_rect,
        CornerRadius::ZERO,
        Stroke::new(2.0, bar_outline),
        StrokeKind::Outside,
    );

    // Authentic 12x8 Pixel-Art Fish Sprite inside the water column!
    let fish_y = (water_inner.bottom() - engine.fish_pos.clamp(0.0, 1.0) * water_inner.height()).floor();
    let fish_center = Pos2::new(water_inner.center().x.floor(), fish_y);
    paint_pixel_fish_sprite(painter, fish_center, 2.5, engine.active_fish);

    // Right-side Minecraft XP-notched Catch Progress Bar
    let prog_rect = Rect::from_min_size(
        Pos2::new(water_rect.right() + 10.0, inner_top),
        Vec2::new(prog_w, col_h),
    );
    draw_mc_slot(painter, prog_rect, Color32::from_rgb(24, 18, 14));
    let prog_inner = prog_rect.shrink(2.0);
    let p = engine.progress.clamp(0.0, 1.0);
    if p > 0.01 {
        let fill_h = (prog_inner.height() * p).floor().max(4.0);
        let fill_rect = Rect::from_min_max(
            Pos2::new(prog_inner.left(), prog_inner.bottom() - fill_h),
            prog_inner.max,
        );
        let prog_col = if p > 0.72 {
            EMERALD_BRIGHT
        } else if p > 0.38 {
            GOLD_BRIGHT
        } else {
            CORAL_WARN
        };
        painter.rect_filled(fill_rect, CornerRadius::ZERO, prog_col);
        // Bright 2px pixel sheen on left side of fill
        painter.rect_filled(
            Rect::from_min_size(fill_rect.min, Vec2::new(3.0, fill_rect.height())),
            CornerRadius::ZERO,
            Color32::from_rgba_unmultiplied(255, 255, 255, 110),
        );
    }
    // Horizontal pixel segment notches every 14px
    let mut ny = prog_inner.bottom() - 14.0;
    while ny > prog_inner.top() + 4.0 {
        painter.rect_filled(
            Rect::from_min_size(Pos2::new(prog_inner.left(), ny), Vec2::new(prog_inner.width(), 2.0)),
            CornerRadius::ZERO,
            Color32::from_rgba_unmultiplied(18, 14, 10, 165),
        );
        ny -= 14.0;
    }

    draw_bottom_prompt_pill(
        painter,
        rect,
        "HOLD [Space / Click] Rise | RELEASE Drop | Keep fish in green bar!",
    );
}

fn draw_catch_celebration_card(
    painter: &Painter,
    rect: Rect,
    engine: &FishingEngine,
    rec: CatchRecord,
) {
    let sp = rec.species;
    let card_w = (rect.width() * 0.36).clamp(300.0, 392.0);
    let card_h = 266.0;

    // Position on the right-center so the seated angler holding the 3D fish stays proudly visible!
    let card_x = (rect.center().x + rect.width() * 0.12).min(rect.right() - card_w - 20.0);
    let card_y = rect.center().y - card_h * 0.5;
    let card = Rect::from_min_size(
        Pos2::new(card_x.floor(), card_y.floor()),
        Vec2::new(card_w, card_h),
    );

    // Hard Minecraft pixel drop shadow + oak beveled frame + crisp Book & Quill parchment body
    painter.rect_filled(
        card.translate(Vec2::new(5.0, 5.0)),
        CornerRadius::ZERO,
        Color32::from_black_alpha(150),
    );
    draw_mc_wood_panel(painter, card, true);
    let body = Rect::from_min_max(
        Pos2::new(card.left() + 6.0, card.top() + 54.0),
        Pos2::new(card.right() - 6.0, card.bottom() - 6.0),
    );
    painter.rect_filled(body, CornerRadius::ZERO, PARCHMENT_BG);
    painter.rect_stroke(
        body,
        CornerRadius::ZERO,
        Stroke::new(2.0, WOOD_DARK),
        StrokeKind::Inside,
    );

    // Header strip: "CAUGHT!" + 5 crisp Pixel-Art Gold Stars!
    let header = Rect::from_min_size(card.min, Vec2::new(card_w, 54.0));
    draw_pixel_shadow_text(
        painter,
        Pos2::new(header.left() + 14.0, header.top() + 21.0),
        Align2::LEFT_CENTER,
        "CAUGHT!",
        FontId::monospace(20.0),
        GOLD_BRIGHT,
    );
    let subtitle = if sp.rarity_label().eq_ignore_ascii_case(sp.behavior().label()) {
        format!("{} TROPHY", sp.rarity_label().to_uppercase())
    } else {
        format!("{} | {}", sp.rarity_label().to_uppercase(), sp.behavior().label())
    };
    draw_pixel_shadow_text(
        painter,
        Pos2::new(header.left() + 14.0, header.bottom() - 12.0),
        Align2::LEFT_CENTER,
        &subtitle,
        FontId::monospace(9.5),
        AQUA_BRIGHT,
    );

    // 5 crisp Pixel-Art Stars right-aligned in the oak header
    let stars = sp.rarity_stars() as usize;
    for i in 0..5usize {
        let sx = header.right() - 16.0 - (4 - i) as f32 * 18.0;
        let sy = header.top() + 26.0;
        paint_pixel_star(painter, Pos2::new(sx, sy), 2.0, i < stars);
    }

    // Authentic recessed 54x54px Minecraft Inventory Slot holding the 12x8 Pixel-Art Fish Sprite!
    let slot_rect = Rect::from_min_size(
        Pos2::new(body.left() + 12.0, body.top() + 12.0),
        Vec2::splat(54.0),
    );
    draw_mc_slot(painter, slot_rect, Color32::from_rgb(36, 78, 98));
    paint_pixel_fish_sprite(painter, slot_rect.center(), 3.2, sp);

    painter.text(
        Pos2::new(slot_rect.right() + 12.0, body.top() + 26.0),
        Align2::LEFT_CENTER,
        sp.name(),
        FontId::monospace(18.0),
        PARCHMENT_INK,
    );

    // Length + crisp pixel NEW RECORD! tag
    let len_y = body.top() + 52.0;
    painter.text(
        Pos2::new(slot_rect.right() + 12.0, len_y),
        Align2::LEFT_CENTER,
        format!("Length: {} cm", rec.length_cm),
        FontId::monospace(12.5),
        Color32::from_rgb(76, 52, 32),
    );
    if rec.new_record {
        let badge = Rect::from_min_size(
            Pos2::new(body.right() - 96.0, len_y - 10.0),
            Vec2::new(84.0, 20.0),
        );
        painter.rect_filled(badge, CornerRadius::ZERO, GOLD_BRIGHT);
        painter.rect_stroke(
            badge,
            CornerRadius::ZERO,
            Stroke::new(2.0, WOOD_DARK),
            StrokeKind::Inside,
        );
        painter.text(
            badge.center(),
            Align2::CENTER_CENTER,
            "NEW RECORD!",
            FontId::monospace(9.0),
            WOOD_DARK,
        );
    }

    // Recessed Minecraft Gold Value slot bar
    let gold_bar = Rect::from_min_size(
        Pos2::new(body.left() + 12.0, slot_rect.bottom() + 12.0),
        Vec2::new(body.width() - 24.0, 30.0),
    );
    draw_mc_slot(painter, gold_bar, Color32::from_rgb(228, 208, 162));
    paint_pixel_coin(painter, Pos2::new(gold_bar.left() + 16.0, gold_bar.center().y), 2.2);
    painter.text(
        Pos2::new(gold_bar.left() + 30.0, gold_bar.center().y),
        Align2::LEFT_CENTER,
        "MARKET VALUE",
        FontId::monospace(10.5),
        Color32::from_rgb(96, 66, 30),
    );
    painter.text(
        Pos2::new(gold_bar.right() - 10.0, gold_bar.center().y),
        Align2::RIGHT_CENTER,
        format!("+{} G", rec.gold_earned),
        FontId::monospace(15.5),
        Color32::from_rgb(142, 86, 10),
    );

    // Wrapped Minecraft book-style flavor text
    let flavor_galley = painter.layout(
        sp.flavor_note().to_owned(),
        FontId::monospace(10.0),
        Color32::from_rgb(78, 52, 32),
        (body.width() - 28.0).max(120.0),
    );
    let flavor_pos = Pos2::new(
        body.center().x - flavor_galley.size().x * 0.5,
        gold_bar.bottom() + 10.0,
    );
    painter.galley(flavor_pos, flavor_galley, Color32::from_rgb(78, 52, 32));

    // Minecraft beveled Emerald footer action bar
    let prompt_ready = engine.celebration_timer >= CELEBRATION_SKIP_MIN_S;
    let foot_rect = Rect::from_min_size(
        Pos2::new(body.left() + 12.0, body.bottom() - 34.0),
        Vec2::new(body.width() - 24.0, 26.0),
    );
    draw_mc_bevel_button(
        painter,
        foot_rect,
        if prompt_ready {
            "[Space / Click] Cast Again"
        } else {
            "Admiring your trophy catch..."
        },
        FontId::monospace(11.0),
        false,
        if prompt_ready {
            Color32::from_rgb(56, 148, 66)
        } else {
            WOOD_MID
        },
        if prompt_ready {
            Color32::from_rgb(108, 210, 118)
        } else {
            WOOD_BORDER
        },
        if prompt_ready {
            Color32::from_rgb(28, 86, 36)
        } else {
            WOOD_DARK
        },
        Color32::WHITE,
    );
}

fn draw_bottom_prompt_pill(painter: &Painter, rect: Rect, text: &str) {
    let w = (text.len() as f32 * 6.9 + 28.0).clamp(240.0, rect.width() - 24.0);
    let h = 28.0;
    let pill = Rect::from_min_size(
        Pos2::new((rect.center().x - w * 0.5).floor(), (rect.bottom() - h - 14.0).floor()),
        Vec2::new(w, h),
    );
    // Authentic Minecraft dark hotbar/tooltip bar (0px corner radius + 2px pixel outline)
    painter.rect_filled(
        pill.expand(2.0),
        CornerRadius::ZERO,
        Color32::from_rgb(16, 14, 12),
    );
    painter.rect_filled(
        pill,
        CornerRadius::ZERO,
        Color32::from_rgba_unmultiplied(36, 26, 20, 224),
    );
    painter.rect_stroke(
        pill,
        CornerRadius::ZERO,
        Stroke::new(2.0, Color32::from_rgb(122, 92, 62)),
        StrokeKind::Inside,
    );
    draw_pixel_shadow_text(
        painter,
        pill.center(),
        Align2::CENTER_CENTER,
        text,
        FontId::monospace(10.5),
        Color32::from_rgb(242, 232, 206),
    );
}

/// Paints a crisp 7x7 Minecraft Pixel-Art Gold Coin sprite centered at `center`.
fn paint_pixel_coin(painter: &Painter, center: Pos2, px: f32) {
    const MAP: [&str; 7] = [
        "..OOO..",
        ".OYYYO.",
        "OYWYYDO",
        "OYWYYDO",
        "OYYYYDO",
        ".ODDD0.",
        "..OOO..",
    ];
    let ox = center.x - 3.5 * px;
    let oy = center.y - 3.5 * px;
    for (r, row) in MAP.iter().enumerate() {
        for (c, ch) in row.bytes().enumerate() {
            let col = match ch {
                b'O' => Color32::from_rgb(42, 26, 12),
                b'Y' => GOLD_BRIGHT,
                b'W' => Color32::from_rgb(255, 250, 198),
                b'D' | b'0' => GOLD_DEEP,
                _ => continue,
            };
            painter.rect_filled(
                Rect::from_min_size(Pos2::new(ox + c as f32 * px, oy + r as f32 * px), Vec2::splat(px)),
                CornerRadius::ZERO,
                col,
            );
        }
    }
}

/// Paints a crisp 7x7 Pixel-Art Star sprite centered at `center`.
fn paint_pixel_star(painter: &Painter, center: Pos2, px: f32, filled: bool) {
    const MAP: [&str; 7] = [
        "...O...",
        "..OYO..",
        "OOYHYOO",
        ".OYYYO.",
        "..OYO..",
        ".OY.YO.",
        ".O...O.",
    ];
    let ox = center.x - 3.5 * px;
    let oy = center.y - 3.5 * px;
    for (r, row) in MAP.iter().enumerate() {
        for (c, ch) in row.bytes().enumerate() {
            let col = match ch {
                b'O' => Color32::from_rgb(38, 26, 14),
                b'Y' => {
                    if filled {
                        GOLD_BRIGHT
                    } else {
                        Color32::from_rgb(66, 54, 42)
                    }
                }
                b'H' => {
                    if filled {
                        Color32::from_rgb(255, 252, 200)
                    } else {
                        Color32::from_rgb(82, 68, 52)
                    }
                }
                _ => continue,
            };
            painter.rect_filled(
                Rect::from_min_size(Pos2::new(ox + c as f32 * px, oy + r as f32 * px), Vec2::splat(px)),
                CornerRadius::ZERO,
                col,
            );
        }
    }
}

/// Paints a crisp 10x6 Pixel-Art Minecraft Wooden Boat icon centered at `center`.
fn paint_pixel_boat_icon(painter: &Painter, center: Pos2, px: f32) {
    const MAP: [&str; 6] = [
        "....OO....",
        "O..OLLO..O",
        "OBBWWWWBBO",
        ".ODDDDDDO.",
        "..OAAAAO..",
        "AAAAAAAAAA",
    ];
    let ox = center.x - 5.0 * px;
    let oy = center.y - 3.0 * px;
    for (r, row) in MAP.iter().enumerate() {
        for (c, ch) in row.bytes().enumerate() {
            let col = match ch {
                b'O' => Color32::from_rgb(38, 22, 12),
                b'W' => Color32::from_rgb(176, 128, 72),
                b'L' => Color32::from_rgb(212, 166, 102),
                b'B' => Color32::from_rgb(142, 98, 50),
                b'D' => Color32::from_rgb(104, 68, 34),
                b'A' => Color32::from_rgb(84, 198, 224),
                _ => continue,
            };
            painter.rect_filled(
                Rect::from_min_size(Pos2::new(ox + c as f32 * px, oy + r as f32 * px), Vec2::splat(px)),
                CornerRadius::ZERO,
                col,
            );
        }
    }
}

/// Paints an authentic 12x8 **Minecraft Pixel-Art Fish Sprite** on an integer pixel grid (`px`)!
fn paint_pixel_fish_sprite(painter: &Painter, center: Pos2, px: f32, species: FishSpecies) {
    // 12 columns x 8 rows crisp pixel-art Minecraft fish silhouette
    // O = dark pixel outline, B = body, L = light belly, A = accent fin/tail, W = eye white, K = pupil, C = crown
    const STANDARD_FISH: [&str; 8] = [
        ".....AAAA...",
        "....OBBBBO..",
        "AO.OBBBBBBO.",
        "AAOBBBBBWKO.",
        "AAOBBBBLLBO.",
        "AO.OBLLLLBO.",
        "....OOOOOO..",
        "............",
    ];
    const CROWNED_FISH: [&str; 8] = [
        ".....C.C.C..",
        ".....CCCCC..",
        "AO.OBBBBBBO.",
        "AAOBBBBBWKO.",
        "AAOBBBBLLBO.",
        "AO.OBLLLLBO.",
        "....OOOOOO..",
        "............",
    ];
    const PUFFER_FISH: [&str; 8] = [
        "....A..A....",
        "..AOBBBBOA..",
        ".AOBBBBBBOA.",
        "AOBBBBBWKOA.",
        ".AOBBLLLBOA.",
        "..AOLLLLOA..",
        "....A..A....",
        "............",
    ];

    let map = match species {
        FishSpecies::DiamondLeviathan => &CROWNED_FISH,
        FishSpecies::SunburstPuffer => &PUFFER_FISH,
        _ => &STANDARD_FISH,
    };

    let body = species.ui_color();
    let accent = species.accent_ui_color();
    let belly = Color32::from_rgb(
        body.r().saturating_add(44),
        body.g().saturating_add(44),
        body.b().saturating_add(44),
    );
    let outline = Color32::from_rgb(26, 20, 16);

    let ox = (center.x - 6.0 * px).floor();
    let oy = (center.y - 4.0 * px).floor();

    for (r, row) in map.iter().enumerate() {
        for (c, ch) in row.bytes().enumerate() {
            let col = match ch {
                b'O' => outline,
                b'B' => body,
                b'L' => belly,
                b'A' => accent,
                b'W' => Color32::WHITE,
                b'K' => Color32::from_rgb(16, 16, 22),
                b'C' => GOLD_BRIGHT,
                _ => continue,
            };
            painter.rect_filled(
                Rect::from_min_size(Pos2::new(ox + c as f32 * px, oy + r as f32 * px), Vec2::splat(px)),
                CornerRadius::ZERO,
                col,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn fish_species_catalog_has_all_eight_unique_entries() {
        assert_eq!(FishSpecies::ALL.len(), 8);
        let mut names = HashSet::new();
        for sp in FishSpecies::ALL {
            assert!(names.insert(sp.name()), "duplicate fish name {}", sp.name());
            assert!((1..=5).contains(&sp.rarity_stars()));
            let (lo, hi) = sp.length_range_cm();
            assert!(lo > 0 && hi > lo);
            assert!(sp.gold_value() >= 45);
            assert!(!sp.flavor_note().is_empty());
            let geom = sp.geometry_hint();
            assert!(geom.body_size.x > 0.0 && geom.body_size.y > 0.0 && geom.body_size.z > 0.0);
        }
        assert_eq!(FishSpecies::RiverCod.gold_value(), 45);
        assert_eq!(FishSpecies::DiamondLeviathan.gold_value(), 1200);
        assert_eq!(FishSpecies::DiamondLeviathan.rarity_stars(), 5);
        assert!(FishSpecies::DiamondLeviathan.geometry_hint().has_crown);
        assert!(FishSpecies::SunburstPuffer.geometry_hint().spiky);
        assert!(FishSpecies::SculkEel.geometry_hint().emissive);
    }

    #[test]
    fn river_and_distant_forest_world_builder_emits_canonical_minecraft_blocks() {
        let origin = IVec3::new(0, 64, 0);
        let blocks = build_fishing_river_blocks(origin);
        assert!(
            blocks.len() > 8000,
            "scenic river, dock, banks, and distant forest should emit rich block geometry"
        );

        // Unique positions & valid canonical minecraft:* block IDs
        let mut coords = HashSet::new();
        for (pos, id) in &blocks {
            assert!(coords.insert(*pos), "duplicate block coordinate {pos:?}");
            assert!(id.starts_with("minecraft:"), "non-canonical block ID {id}");
        }

        let has = |needle: &str| blocks.iter().any(|(_, id)| id == needle);
        assert!(has("minecraft:water"));
        assert!(has("minecraft:sand"));
        assert!(has("minecraft:gravel"));
        assert!(has("minecraft:clay"));
        assert!(has("minecraft:oak_planks"));
        assert!(has("minecraft:oak_log"));
        assert!(has("minecraft:oak_fence"));
        assert!(has("minecraft:lantern"));
        assert!(has("minecraft:grass_block"));
        assert!(has("minecraft:moss_block"));
        assert!(has("minecraft:sugar_cane"));
        assert!(has("minecraft:lily_pad"));
        assert!(has("minecraft:spruce_log"));
        assert!(has("minecraft:spruce_leaves"));
        assert!(has("minecraft:oak_leaves"));

        // Verify water fills the center boating/fishing channel (x=0, y=62..=64, z=0..=20)
        let block_map: BTreeMap<(i32, i32, i32), &str> = blocks
            .iter()
            .map(|(p, id)| ((p.x, p.y, p.z), id.as_str()))
            .collect();
        for z in 0..=20 {
            for y in 62..=64 {
                assert_eq!(
                    block_map.get(&(0, y, z)).copied(),
                    Some("minecraft:water"),
                    "center river channel at (0, {y}, {z}) must be water"
                );
            }
        }
        // Verify wooden dock deck at (0, 65, -10)
        assert_eq!(
            block_map.get(&(0, 65, -10)).copied(),
            Some("minecraft:oak_planks")
        );
        // Verify distant forest hills contain tall spruce & oak canopy blocks above y=70
        let canopy_count = blocks
            .iter()
            .filter(|(p, id)| {
                p.z >= 22 && p.y >= 70 && (*id == "minecraft:spruce_leaves" || *id == "minecraft:oak_leaves")
            })
            .count();
        assert!(
            canopy_count >= 120,
            "distant forest must have rich multi-block spruce/oak canopies, got {canopy_count}"
        );
    }

    #[test]
    fn boat_intro_cast_bite_stardew_reel_win_and_catch_celebration_lifecycle() {
        let mut engine = FishingEngine::new(IVec3::new(0, 64, 0), 2026);
        assert_eq!(engine.phase, FishingPhase::TitleMenu);

        // 1. BoatIntro rows from dock (z = -7.0) to river center (z = 0.0) with oar strokes
        engine.start_fishing();
        assert_eq!(engine.phase, FishingPhase::BoatIntro);
        assert!((engine.boat_pos().z - (-7.0)).abs() < 0.05);

        let mut strokes = 0u32;
        for _ in 0..160 {
            let ev = engine.step(0.02, FishingInput::default());
            if ev.row_stroke {
                strokes += 1;
            }
            let (eye, tgt, fov) = engine.camera_override();
            assert!(eye.is_finite() && tgt.is_finite() && fov > 40.0);
            if engine.phase == FishingPhase::IdleReady {
                break;
            }
        }
        assert_eq!(engine.phase, FishingPhase::IdleReady);
        assert!(strokes >= 2, "boat intro must emit rhythmic oar stroke events");
        assert!((engine.boat_pos().z - 0.0).abs() < 0.05);
        assert!((engine.boat_pos().x - 0.5).abs() < 0.05);

        // 2. Charge Cast Power Meter and release to launch parabolic bobber cast
        for _ in 0..25 {
            let _ = engine.step(
                0.02,
                FishingInput {
                    action_held: true,
                    ..FishingInput::default()
                },
            );
        }
        assert!(engine.cast_charging && engine.cast_power > 0.5);

        let ev_cast = engine.step(
            0.02,
            FishingInput {
                action_released: true,
                ..FishingInput::default()
            },
        );
        assert!(ev_cast.cast_launched);
        assert_eq!(engine.phase, FishingPhase::Casting);
        assert!(engine.bobber_pos().is_some());

        // 3. Complete cast arc -> water splash -> WaitingForBite
        let mut splashed = false;
        for _ in 0..40 {
            let ev = engine.step(0.02, FishingInput::default());
            if ev.water_splash {
                splashed = true;
            }
            if engine.phase == FishingPhase::WaitingForBite {
                break;
            }
        }
        assert!(splashed);
        assert_eq!(engine.phase, FishingPhase::WaitingForBite);

        // 4. Wait for bite + hook (testing auto-hook or snappy press)
        let mut saw_bite = false;
        for _ in 0..220 {
            let press = engine.bite_active;
            let ev = engine.step(
                0.02,
                FishingInput {
                    action_pressed: press,
                    ..FishingInput::default()
                },
            );
            if ev.fish_bite {
                saw_bite = true;
            }
            if engine.phase == FishingPhase::ReelingMinigame {
                break;
            }
        }
        assert!(saw_bite, "waiting phase must trigger a fish bite");
        assert_eq!(engine.phase, FishingPhase::ReelingMinigame);

        // 5. Play Stardew Valley minigame with closed-loop PD controller holding bar on the fish -> Catch!
        let mut caught_species = None;
        let mut reel_ticks = 0u32;
        for _ in 0..450 {
            let bar_center = engine.bar_bottom + engine.bar_height * 0.5;
            let predicted_center = bar_center + engine.bar_vel * 0.16;
            let hold = engine.fish_pos > predicted_center;
            let ev = engine.step(
                0.02,
                FishingInput {
                    action_held: hold,
                    ..FishingInput::default()
                },
            );
            if ev.reel_tick {
                reel_ticks += 1;
            }
            if let Some(sp) = ev.fish_caught {
                caught_species = Some(sp);
                break;
            }
        }
        assert!(caught_species.is_some(), "tracking fish inside bar must catch the fish");
        assert!(reel_ticks >= 4);
        assert_eq!(engine.phase, FishingPhase::CatchCelebration);
        assert_eq!(engine.total_catches, 1);
        assert!(engine.total_gold > 0);
        assert_eq!(engine.discovered_species_count(), 1);
        assert!(engine.last_catch.unwrap().new_record);

        // 6. Verify CatchCelebration hero camera + held 3D fish pose + skip back to IdleReady
        for _ in 0..60 {
            let _ = engine.step(0.02, FishingInput::default());
            let (fish_pos, sp, wobble) = engine
                .held_fish_pose()
                .expect("held_fish_pose must be Some during CatchCelebration");
            assert_eq!(Some(sp), caught_species);
            assert!(fish_pos.is_finite() && wobble.is_finite());
            assert_eq!(engine.held_fish_world_pos(), Some((fish_pos, sp, wobble)));
        }
        // After 1.2s, pressing Space/Click returns cleanly to IdleReady
        let _ = engine.step(
            0.02,
            FishingInput {
                action_pressed: true,
                ..FishingInput::default()
            },
        );
        assert_eq!(engine.phase, FishingPhase::IdleReady);
    }

    #[test]
    fn stardew_reeling_escape_when_fish_stays_outside_bar() {
        let mut engine = FishingEngine::new(IVec3::new(0, 64, 0), 99);
        engine.skip_intro_to_ready();
        engine.active_fish = FishSpecies::DiamondLeviathan;
        engine.begin_reeling_minigame();
        engine.fish_pos = 0.92;
        engine.fish_target = 0.92;
        engine.bar_bottom = 0.0;

        let mut escaped = false;
        for _ in 0..200 {
            // Keep fish pinned near top while bar drops to bottom -> progress drains to 0
            engine.fish_pos = 0.92;
            let ev = engine.step(0.02, FishingInput::default());
            if ev.fish_escaped {
                escaped = true;
                break;
            }
        }
        assert!(escaped, "letting progress drain to 0 must emit fish_escaped");
        assert_eq!(engine.phase, FishingPhase::IdleReady);
        assert!(engine.escaped_notice_timer > 0.5);
    }

    #[test]
    fn over_the_shoulder_fishing_camera_and_controller_mode_wiring() {
        use crate::controller_modes::{
            LaneRunnerConfig, PlayerControllerMode, RemappedMoveInput,
            compute_mode_camera_override, remap_wasd_for_mode,
        };
        use crate::overrides::CameraOverrideMode;

        assert_eq!(
            CameraOverrideMode::OverTheShoulderFishing.label(),
            "Over-Shoulder Fishing"
        );
        assert!(CameraOverrideMode::ALL.contains(&CameraOverrideMode::OverTheShoulderFishing));

        assert_eq!(
            PlayerControllerMode::OverTheShoulderFishing.label(),
            "Over-Shoulder Fishing"
        );
        assert!(
            PlayerControllerMode::ALL.contains(&PlayerControllerMode::OverTheShoulderFishing)
        );
        assert_eq!(
            PlayerControllerMode::from_name("riverfront_fishing"),
            Some(PlayerControllerMode::OverTheShoulderFishing)
        );

        let cam = compute_mode_camera_override(
            PlayerControllerMode::OverTheShoulderFishing,
            Vec3::new(0.5, 64.3, 0.0),
            0.0,
            &LaneRunnerConfig::default(),
        )
        .expect("OverTheShoulderFishing must provide an over-the-shoulder camera pose");
        assert!(cam.position.z < 0.0 && cam.target.z > 5.0);
        assert!(cam.hide_first_person_hand);

        let mv = remap_wasd_for_mode(
            PlayerControllerMode::OverTheShoulderFishing,
            1.0,
            1.0,
            true,
            true,
            true,
            0.0,
        );
        assert_eq!(mv, RemappedMoveInput::default());
    }

    #[test]
    fn all_eight_fish_species_are_catchable_in_stardew_minigame() {
        for (idx, sp) in FishSpecies::ALL.iter().enumerate() {
            let mut engine = FishingEngine::new(IVec3::new(0, 64, 0), 100 + idx as u64);
            engine.skip_intro_to_ready();
            engine.active_fish = *sp;
            engine.begin_reeling_minigame();

            let mut caught = None;
            for _ in 0..600 {
                let bar_center = engine.bar_bottom + engine.bar_height * 0.5;
                let predicted_center = bar_center + engine.bar_vel * 0.16;
                let hold = engine.fish_pos > predicted_center;
                let ev = engine.step(
                    0.02,
                    FishingInput {
                        action_held: hold,
                        ..FishingInput::default()
                    },
                );
                if let Some(c) = ev.fish_caught {
                    caught = Some(c);
                    break;
                }
            }
            assert_eq!(
                caught,
                Some(*sp),
                "species {:?} ({:?}) must be catchable in Stardew minigame",
                sp,
                sp.behavior()
            );
        }
    }

    #[test]
    fn fishing_overlays_render_headlessly_across_all_phases() {
        let ctx = egui::Context::default();
        let mut engine = FishingEngine::new(IVec3::new(0, 64, 0), 42);
        let viewport = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1280.0, 720.0));

        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                ui.set_min_size(egui::vec2(1280.0, 720.0));

                // TitleMenu
                assert!(draw_fishing_menu_overlay(ui, viewport, &engine).is_none());

                // BoatIntro
                engine.start_fishing();
                engine.intro_timer = 1.2;
                draw_fishing_hud_overlay(ui, viewport, &engine);

                // IdleReady (charging cast meter + escaped notice)
                engine.skip_intro_to_ready();
                engine.cast_charging = true;
                engine.cast_power = 0.94;
                engine.escaped_notice_timer = 1.0;
                draw_fishing_hud_overlay(ui, viewport, &engine);

                // WaitingForBite with active ! BITE !
                engine.phase = FishingPhase::WaitingForBite;
                engine.bite_active = true;
                engine.bite_window_timer = 0.25;
                draw_fishing_hud_overlay(ui, viewport, &engine);

                // ReelingMinigame (Stardew bar with Diamond Leviathan)
                engine.active_fish = FishSpecies::DiamondLeviathan;
                engine.begin_reeling_minigame();
                engine.progress = 0.72;
                engine.fish_in_bar = true;
                draw_fishing_hud_overlay(ui, viewport, &engine);

                // CatchCelebration card with NEW RECORD!
                engine.phase = FishingPhase::CatchCelebration;
                engine.celebration_timer = 1.5;
                engine.total_catches = 3;
                engine.total_gold = 1485;
                engine.best_lengths_cm.insert(FishSpecies::DiamondLeviathan, 188);
                engine.last_catch = Some(CatchRecord {
                    species: FishSpecies::DiamondLeviathan,
                    length_cm: 188,
                    gold_earned: 1200,
                    new_record: true,
                });
                draw_fishing_hud_overlay(ui, viewport, &engine);
            });
        });
        out.textures_delta.clear();
    }
}
