#![forbid(unsafe_code)]
//! **Minecraft Dungeons — Creeper Woods** Reusable Isometric ARPG Engine, World Builder & UI.
//!
//! Designed as a first-class Studio engine subsystem over real Horizon Minecraft 26.3 worlds:
//! - Deterministic isometric ARPG simulation supporting click-to-move, camera-aligned WASD,
//!   solid-block collision + 1-block step-up, 3-hit melee combos with knockback & swirling arcs,
//!   ranged bow volleys, Dodge Roll with i-frames, Healing Potion, 3 active Artifacts
//!   (`Death Cap Mushroom`, `Lightning Rod`, `Shock Powder`, plus `Harvester`, `Boots of Swiftness`,
//!   `Iron Hide Amulet`), Creeper fuse telegraphs, Enchanted Vindicators, and the multi-phase
//!   **Redstone Golem** boss encounter.
//! - Diablo-style gear rarities (`Common`, `Rare`, `Unique`), Enchantments upgradeable with
//!   Enchantment Points earned on level-up, Salvage for Emeralds, Camp Blacksmith upgrading,
//!   Village Merchant shop, Chest loot fountains, and dynamic block-mutating Ambush/Boss Gates.
//! - Hand-crafted 4-zone **Creeper Woods → Ember Citadel** world builder (`~36 × 106` blocks).
//! - Authentic *Minecraft Dungeons* `egui 0.38` overlays: Title Menu, Liquid-Red Heart HUD +
//!   Artifact/Potion/Soul bars + transparent isometric Minimap + Boss Bar, 2-column Gear/Inventory
//!   screen with 3D Hero preview slot, Camp Vendor modal, Controls modal, Victory/Defeat summary,
//!   and a Blender-clean `studio_ui_kit` config panel for the Studio Editor.

use egui::{
    Align2, Color32, CornerRadius, FontId, Pos2, Rect, RichText, Sense, Shape, Stroke, StrokeKind,
    TextureId, Ui,
};
use glam::{IVec3, Mat4, Vec2 as GlamVec2, Vec3};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use studio_ui_kit::{
    PillTone, collapsible_section, property_row, property_slider,
};

/// Extension key used when persisting [`DungeonsConfig`] inside `Sequence.extensions`.
pub const DUNGEONS_EXTENSION_KEY: &str = "dungeons_config";

/// Playable hero skin roster `(skin_id, display_name, class_title)`.
pub const DUNGEONS_HERO_SKINS: [(&str, &str, &str); 9] = [
    ("kai", "Kai", "Vanguard Knight"),
    ("steve", "Steve", "Ironclad Hero"),
    ("alex", "Alex", "Forest Ranger"),
    ("ari", "Ari", "Ember Battlemage"),
    ("noor", "Noor", "Shadow Striker"),
    ("sunny", "Sunny", "Forge Warden"),
    ("zuri", "Zuri", "Runic Paladin"),
    ("makena", "Makena", "Storm Hunter"),
    ("efe", "Efe", "Soul Enchanter"),
];

/// World-space offset from `DungeonsEngine::origin` where the live 3D Hero stands
/// inside the isolated Zone 0 Dark Forest Campfire Glade during Title Menu & Hero Select.
pub const DUNGEONS_GLADE_HERO_OFFSET: Vec3 = Vec3::new(-33.5, 0.0, 5.2);

/// World-space offset from `DungeonsEngine::origin` of the crackling campfire in Zone 0.
pub const DUNGEONS_GLADE_CAMPFIRE_OFFSET: Vec3 = Vec3::new(-35.5, 0.0, 5.0);

/// Evocative 1-sentence lore/playstyle descriptions matching [`DUNGEONS_HERO_SKINS`] order.
pub const DUNGEONS_HERO_DESCRIPTIONS: [&str; 9] = [
    "Frontline vanguard knight who shatters ambush packs with sweeping broadsword cleaves.",
    "Steadfast Overworld champion balanced in melee steel, ranged bows, and dungeon survival.",
    "Agile woodland ranger who kites undead hordes with rapid critical recurve arrows.",
    "Arcane ember battlemage channeling fiery artifact bursts to scorch clustered foes.",
    "Swift shadow striker darting between blades with twin daggers and lethal crits.",
    "Stalwart forge warden built to shrug off heavy Redstone Golem shockwaves.",
    "Oathbound runic paladin harvesting souls to empower radiant shields and enchantments.",
    "Tempest storm hunter calling down crackling Lightning Rods to break armored elites.",
    "Mystic soul enchanter floating above the fray to amplify combos and rare treasure.",
];

/// Campfire glade showcase pose labels matching [`DUNGEONS_HERO_SKINS`] order.
pub const DUNGEONS_HERO_ACTIONS: [&str; 9] = [
    "Broadsword Flourish",
    "Ironclad Ready Guard",
    "Recurve Bow Sighting",
    "Ember Orb Conjuring",
    "Twin Dagger Shadow Stance",
    "Forge Axe & Campfire Warmth",
    "Runic Shield Salute",
    "Storm Rod Sparking",
    "Soul Wisp Levitation",
];

// ── Authentic Minecraft Dungeons Palette ─────────────────────────────────────

const DUNGEONS_BG: Color32 = Color32::from_rgba_premultiplied(15, 13, 21, 232);
const DUNGEONS_PANEL: Color32 = Color32::from_rgba_premultiplied(24, 21, 34, 240);
const DUNGEONS_CARD: Color32 = Color32::from_rgba_premultiplied(33, 29, 46, 235);
const DUNGEONS_GOLD: Color32 = Color32::from_rgb(248, 194, 62);
const DUNGEONS_EMERALD: Color32 = Color32::from_rgb(50, 210, 100);
const DUNGEONS_SOUL_CYAN: Color32 = Color32::from_rgb(66, 224, 245);
const DUNGEONS_XP_PURPLE: Color32 = Color32::from_rgb(172, 92, 255);
const DUNGEONS_HEART_RED: Color32 = Color32::from_rgb(228, 38, 56);
const DUNGEONS_HEART_DARK: Color32 = Color32::from_rgb(82, 16, 26);
const DUNGEONS_COMMON: Color32 = Color32::from_rgb(184, 192, 204);
const DUNGEONS_RARE: Color32 = Color32::from_rgb(50, 210, 100);
const DUNGEONS_UNIQUE: Color32 = Color32::from_rgb(255, 148, 36);
const DUNGEONS_TEXT_DIM: Color32 = Color32::from_rgb(174, 170, 192);

// ── Configuration & Difficulty ───────────────────────────────────────────────

/// Selectable Minecraft Dungeons campaign difficulty tier.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum DungeonsDifficulty {
    #[default]
    Default,
    Adventure,
    Apocalypse,
}

impl DungeonsDifficulty {
    pub const ALL: [Self; 3] = [Self::Default, Self::Adventure, Self::Apocalypse];

    pub fn label(self) -> &'static str {
        match self {
            Self::Default => "Default",
            Self::Adventure => "Adventure",
            Self::Apocalypse => "Apocalypse",
        }
    }

    pub fn hp_mult(self) -> f32 {
        match self {
            Self::Default => 1.0,
            Self::Adventure => 1.45,
            Self::Apocalypse => 2.1,
        }
    }

    pub fn dmg_mult(self) -> f32 {
        match self {
            Self::Default => 1.0,
            Self::Adventure => 1.35,
            Self::Apocalypse => 1.85,
        }
    }

    pub fn power_bonus(self) -> u32 {
        match self {
            Self::Default => 0,
            Self::Adventure => 14,
            Self::Apocalypse => 32,
        }
    }
}

fn default_move_speed() -> f32 {
    7.4
}
fn default_roll_speed() -> f32 {
    14.5
}
fn default_roll_cooldown_s() -> f32 {
    2.6
}
fn default_potion_heal_frac() -> f32 {
    0.75
}
fn default_potion_cooldown_s() -> f32 {
    24.0
}
fn default_one() -> f32 {
    1.0
}
fn default_hero_skin() -> String {
    "kai".to_string()
}

/// Authorable gameplay tuning parameters for any Minecraft Dungeons ARPG experience.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DungeonsConfig {
    pub difficulty: DungeonsDifficulty,
    #[serde(default = "default_move_speed")]
    pub move_speed: f32,
    #[serde(default = "default_roll_speed")]
    pub roll_speed: f32,
    #[serde(default = "default_roll_cooldown_s")]
    pub roll_cooldown_s: f32,
    #[serde(default = "default_potion_heal_frac")]
    pub potion_heal_frac: f32,
    #[serde(default = "default_potion_cooldown_s")]
    pub potion_cooldown_s: f32,
    #[serde(default = "default_one")]
    pub enemy_hp_scale: f32,
    #[serde(default = "default_one")]
    pub enemy_dmg_scale: f32,
    #[serde(default = "default_one")]
    pub drop_rate_mult: f32,
    #[serde(default = "default_hero_skin")]
    pub hero_skin: String,
}

impl Default for DungeonsConfig {
    fn default() -> Self {
        Self {
            difficulty: DungeonsDifficulty::Default,
            move_speed: default_move_speed(),
            roll_speed: default_roll_speed(),
            roll_cooldown_s: default_roll_cooldown_s(),
            potion_heal_frac: default_potion_heal_frac(),
            potion_cooldown_s: default_potion_cooldown_s(),
            enemy_hp_scale: default_one(),
            enemy_dmg_scale: default_one(),
            drop_rate_mult: default_one(),
            hero_skin: default_hero_skin(),
        }
    }
}

impl DungeonsConfig {
    pub fn to_value(&self) -> serde_json::Value {
        serde_json::to_value(self).unwrap_or(serde_json::Value::Null)
    }

    pub fn from_value(value: &serde_json::Value) -> Result<Self, serde_json::Error> {
        serde_json::from_value(value.clone())
    }

    pub fn save_to_extensions(&self, ext: &mut BTreeMap<String, serde_json::Value>) {
        if let Ok(val) = serde_json::to_value(self) {
            ext.insert(DUNGEONS_EXTENSION_KEY.to_string(), val);
        }
    }

    pub fn load_from_extensions(ext: &BTreeMap<String, serde_json::Value>) -> Self {
        ext.get(DUNGEONS_EXTENSION_KEY)
            .and_then(|v| serde_json::from_value::<Self>(v.clone()).ok())
            .unwrap_or_default()
    }
}

// ── Phases, Vendors & Gear Data Model ────────────────────────────────────────

/// Camp NPC vendor screen type.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DungeonsVendorKind {
    Blacksmith,
    VillageMerchant,
    CampElder,
}

impl DungeonsVendorKind {
    pub fn title(self) -> &'static str {
        match self {
            Self::Blacksmith => "CAMP BLACKSMITH - FORGE UPGRADES",
            Self::VillageMerchant => "VILLAGE MERCHANT - RARE WARES",
            Self::CampElder => "CAMP ELDER - CREEPER WOODS BRIEFING",
        }
    }

    pub fn subtitle(self) -> &'static str {
        match self {
            Self::Blacksmith => {
                "Spend Emeralds to temper your equipped weapon, armor, or bow (+6 Power per upgrade)."
            }
            Self::VillageMerchant => {
                "Freshly salvaged gear and powerful artifacts stocked from across the Overworld."
            }
            Self::CampElder => {
                "The Arch-Illager's Redstone Golem guards the Ember Citadel. Clear the woods and shatter the gate!"
            }
        }
    }
}

/// Active screen/lifecycle phase of a Minecraft Dungeons session.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum DungeonsPhase {
    #[default]
    TitleMenu,
    HeroSelect,
    Playing,
    InventoryOpen,
    CampShop {
        vendor: DungeonsVendorKind,
    },
    ControlsModal,
    Victory,
    Defeat,
}

/// Screen corner placement for the semi-transparent architectural minimap.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum DungeonsMinimapCorner {
    #[default]
    BottomLeft,
    TopRight,
    TopLeft,
    BottomRight,
    Hidden,
}

impl DungeonsMinimapCorner {
    pub fn label(self) -> &'static str {
        match self {
            Self::BottomLeft => "Bottom-Left",
            Self::TopRight => "Top-Right",
            Self::TopLeft => "Top-Left",
            Self::BottomRight => "Bottom-Right",
            Self::Hidden => "Hidden",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::BottomLeft => "BL",
            Self::TopRight => "TR",
            Self::TopLeft => "TL",
            Self::BottomRight => "BR",
            Self::Hidden => "OFF",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::BottomLeft => Self::TopRight,
            Self::TopRight => Self::TopLeft,
            Self::TopLeft => Self::BottomRight,
            Self::BottomRight => Self::Hidden,
            Self::Hidden => Self::BottomLeft,
        }
    }
}

/// Category filter tabs in the 3-column Minecraft Dungeons Inventory screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum DungeonsInventoryCategory {
    #[default]
    All,
    Melee,
    Ranged,
    Armor,
    Artifacts,
}

impl DungeonsInventoryCategory {
    pub const ALL: [Self; 5] = [
        Self::All,
        Self::Melee,
        Self::Ranged,
        Self::Armor,
        Self::Artifacts,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "ALL",
            Self::Melee => "MELEE",
            Self::Ranged => "RANGED",
            Self::Armor => "ARMOR",
            Self::Artifacts => "ARTIFACTS",
        }
    }

    pub fn heading(self) -> &'static str {
        match self {
            Self::All => "All Gear",
            Self::Melee => "Melee Weapons",
            Self::Ranged => "Ranged Bows",
            Self::Armor => "Armor",
            Self::Artifacts => "Artifacts",
        }
    }

    pub fn matches(&self, slot: GearSlot) -> bool {
        match self {
            Self::All => true,
            Self::Melee => slot == GearSlot::Melee,
            Self::Ranged => slot == GearSlot::Ranged,
            Self::Armor => slot == GearSlot::Armor,
            Self::Artifacts => slot == GearSlot::Artifact,
        }
    }
}

/// Active item slot highlighted and inspected in the 3-column Inventory screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum DungeonsSelectedSlot {
    #[default]
    EquippedMelee,
    EquippedArmor,
    EquippedRanged,
    EquippedArtifact(usize),
    Backpack(usize),
}

/// Ground click-to-move / combat target marker kind rendered in 3D.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DungeonsClickMarkerKind {
    WalkGround,
    AttackTarget,
    InteractTarget,
}

/// Transient 3D ground ring spawned on click-to-move, drag-hold, or target selection.
#[derive(Clone, Debug)]
pub struct DungeonsClickMarker {
    pub id: u32,
    pub pos: Vec3,
    pub kind: DungeonsClickMarkerKind,
    pub elapsed_s: f32,
    pub duration_s: f32,
    pub is_drag_ripple: bool,
}

impl DungeonsClickMarker {
    pub fn progress(&self) -> f32 {
        (self.elapsed_s / self.duration_s.max(0.05)).clamp(0.0, 1.0)
    }
}

/// Transient 3D hit impact spark emitted at enemy torso upon melee, ranged, or artifact hits.
#[derive(Clone, Debug)]
pub struct DungeonsImpactSpark {
    pub id: u32,
    pub pos: Vec3,
    pub dir: Vec3,
    pub rgb: [f32; 3],
    pub elapsed_s: f32,
    pub duration_s: f32,
    pub is_crit: bool,
}

impl DungeonsImpactSpark {
    pub fn progress(&self) -> f32 {
        (self.elapsed_s / self.duration_s.max(0.05)).clamp(0.0, 1.0)
    }
}

/// Iconic Minecraft Dungeons loot rarity tiers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ItemRarity {
    Common,
    Rare,
    Unique,
}

impl ItemRarity {
    pub fn label(self) -> &'static str {
        match self {
            Self::Common => "COMMON",
            Self::Rare => "RARE",
            Self::Unique => "UNIQUE",
        }
    }

    pub fn color(self) -> Color32 {
        match self {
            Self::Common => DUNGEONS_COMMON,
            Self::Rare => DUNGEONS_RARE,
            Self::Unique => DUNGEONS_UNIQUE,
        }
    }

    pub fn beam_rgb(self) -> [f32; 3] {
        match self {
            Self::Common => [0.72, 0.76, 0.80],
            Self::Rare => [0.20, 0.86, 0.42],
            Self::Unique => [1.0, 0.58, 0.14],
        }
    }
}

/// Equipment slot for hero items.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum GearSlot {
    Melee,
    Armor,
    Ranged,
    Artifact,
}

impl GearSlot {
    pub fn label(self) -> &'static str {
        match self {
            Self::Melee => "Melee",
            Self::Armor => "Armor",
            Self::Ranged => "Ranged",
            Self::Artifact => "Artifact",
        }
    }
}

/// Upgradeable Minecraft Dungeons enchantments (tier 0 = unlocked/available, 1..=3 = active rank).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum EnchantmentKind {
    Sharpness,
    CriticalHit,
    Leeching,
    Swirling,
    Protection,
    Swiftfooted,
}

impl EnchantmentKind {
    pub const ALL: [Self; 6] = [
        Self::Sharpness,
        Self::CriticalHit,
        Self::Leeching,
        Self::Swirling,
        Self::Protection,
        Self::Swiftfooted,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Sharpness => "Sharpness",
            Self::CriticalHit => "Critical Hit",
            Self::Leeching => "Leeching",
            Self::Swirling => "Swirling",
            Self::Protection => "Protection",
            Self::Swiftfooted => "Swiftfooted",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::Sharpness => "+12% / +24% / +36% melee & ranged weapon damage.",
            Self::CriticalHit => "12% / 20% / 28% chance for 2.5x critical strikes.",
            Self::Leeching => "Defeating mobs restores 6% / 10% / 15% of Max HP.",
            Self::Swirling => "3rd combo hit unleashes a 360 deg shockwave cleave.",
            Self::Protection => "Reduces incoming enemy damage by 10% / 18% / 26%.",
            Self::Swiftfooted => "Dodge rolling grants +35% move speed for 2.2s / 3.0s / 3.8s.",
        }
    }
}

/// Active hotbar artifacts triggered by `[1]`, `[2]`, `[3]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ArtifactKind {
    DeathCapMushroom,
    LightningRod,
    ShockPowder,
    Harvester,
    BootsOfSwiftness,
    IronHideAmulet,
}

impl ArtifactKind {
    pub const ALL: [Self; 6] = [
        Self::DeathCapMushroom,
        Self::LightningRod,
        Self::ShockPowder,
        Self::Harvester,
        Self::BootsOfSwiftness,
        Self::IronHideAmulet,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::DeathCapMushroom => "Death Cap Mushroom",
            Self::LightningRod => "Lightning Rod",
            Self::ShockPowder => "Shock Powder",
            Self::Harvester => "Harvester",
            Self::BootsOfSwiftness => "Boots of Swiftness",
            Self::IronHideAmulet => "Iron Hide Amulet",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::DeathCapMushroom => "MUSHROOM",
            Self::LightningRod => "LIGHTNING",
            Self::ShockPowder => "SHOCK",
            Self::Harvester => "HARVESTER",
            Self::BootsOfSwiftness => "SWIFT",
            Self::IronHideAmulet => "IRON HIDE",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::DeathCapMushroom => "Greatly boosts attack speed (+65%) & move speed (+25%) for 7s.",
            Self::LightningRod => "Spends 15 Souls to call a devastating lightning bolt at cursor.",
            Self::ShockPowder => "Unleashes a radial shockwave stunning nearby mobs for 3.2s.",
            Self::Harvester => "Spends 25 Souls for a massive arcane explosion around the hero.",
            Self::BootsOfSwiftness => "Bursts forward with +60% movement speed for 3.5s.",
            Self::IronHideAmulet => "Grants +50% damage reduction and knockback poise for 7s.",
        }
    }

    pub fn cooldown_s(self) -> f32 {
        match self {
            Self::DeathCapMushroom => 18.0,
            Self::LightningRod => 2.5,
            Self::ShockPowder => 12.0,
            Self::Harvester => 4.5,
            Self::BootsOfSwiftness => 6.0,
            Self::IronHideAmulet => 16.0,
        }
    }

    pub fn soul_cost(self) -> u32 {
        match self {
            Self::LightningRod => 15,
            Self::Harvester => 25,
            _ => 0,
        }
    }

    pub fn accent_color(self) -> Color32 {
        match self {
            Self::DeathCapMushroom => Color32::from_rgb(232, 74, 152),
            Self::LightningRod => DUNGEONS_SOUL_CYAN,
            Self::ShockPowder => Color32::from_rgb(245, 220, 72),
            Self::Harvester => DUNGEONS_XP_PURPLE,
            Self::BootsOfSwiftness => DUNGEONS_EMERALD,
            Self::IronHideAmulet => Color32::from_rgb(164, 184, 212),
        }
    }
}

/// Complete equippable weapon, armor, bow, or artifact item.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DungeonsItem {
    pub id: u32,
    pub name: String,
    pub slot: GearSlot,
    pub rarity: ItemRarity,
    pub power: u32,
    /// Melee damage, Armor bonus HP, Ranged arrow damage, or Artifact potency.
    pub base_stat: f32,
    pub bonus_desc: String,
    pub artifact_kind: Option<ArtifactKind>,
    /// Pairs of `(EnchantmentKind, tier)` where `tier == 0` is uninvested and `1..=3` is active.
    pub enchantments: Vec<(EnchantmentKind, u8)>,
    pub salvage_emeralds: u32,
    pub price_emeralds: u32,
}

impl DungeonsItem {
    pub fn stat_label(&self) -> String {
        match self.slot {
            GearSlot::Melee => format!("{:.0} Melee DMG", self.base_stat),
            GearSlot::Armor => format!("+{:.0} Max HP", self.base_stat),
            GearSlot::Ranged => format!("{:.0} Arrow DMG", self.base_stat),
            GearSlot::Artifact => format!("{:.0} Artifact Power", self.base_stat),
        }
    }

    pub fn enchantment_tier(&self, kind: EnchantmentKind) -> u8 {
        self.enchantments
            .iter()
            .filter(|(k, _)| *k == kind)
            .map(|(_, t)| *t)
            .max()
            .unwrap_or(0)
    }
}

// ── World Entities, Combat FX & Gates ────────────────────────────────────────

/// Hostile enemy archetypes populating Creeper Woods, Enchanted Ruins & Ember Citadel.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DungeonsEnemyKind {
    Zombie,
    Skeleton,
    Creeper,
    Vindicator,
    Pillager,
    EnchantedVindicator,
    BossRedstoneGolem,
}

impl DungeonsEnemyKind {
    pub fn mc_entity_kind(self) -> &'static str {
        match self {
            Self::Zombie => "minecraft:zombie",
            Self::Skeleton => "minecraft:skeleton",
            Self::Creeper => "minecraft:creeper",
            Self::Vindicator | Self::EnchantedVindicator => "minecraft:vindicator",
            Self::Pillager => "minecraft:pillager",
            Self::BossRedstoneGolem => "minecraft:iron_golem",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Zombie => "Zombie",
            Self::Skeleton => "Skeleton Archer",
            Self::Creeper => "Creeper",
            Self::Vindicator => "Vindicator",
            Self::Pillager => "Pillager",
            Self::EnchantedVindicator => "Enchanted Vindicator",
            Self::BossRedstoneGolem => "Redstone Golem",
        }
    }

    pub fn is_boss(self) -> bool {
        self == Self::BossRedstoneGolem
    }

    pub fn is_enchanted(self) -> bool {
        self == Self::EnchantedVindicator
    }

    pub fn radius(self) -> f32 {
        match self {
            Self::BossRedstoneGolem => 1.55,
            Self::EnchantedVindicator => 0.72,
            _ => 0.58,
        }
    }

    pub fn height(self) -> f32 {
        match self {
            Self::BossRedstoneGolem => 3.1,
            Self::Creeper => 1.7,
            _ => 1.95,
        }
    }
}

/// Live enemy state simulated at render cadence and synced to Horizon mobs.
#[derive(Clone, Debug)]
pub struct DungeonsEnemy {
    pub id: u32,
    pub kind: DungeonsEnemyKind,
    pub name: String,
    pub pos: Vec3,
    pub home_pos: Vec3,
    pub vel: Vec3,
    pub yaw_deg: f32,
    pub hp: f32,
    pub max_hp: f32,
    pub alive: bool,
    pub zone: u8,
    pub enchanted: bool,
    pub stun_timer: f32,
    pub attack_cooldown: f32,
    pub fuse_timer: f32,
    pub boss_phase: u8,
    pub boss_ability_timer: f32,
    pub hurt_flash: f32,
    pub hit_flash_timer: f32,
    pub attack_anim_timer: f32,
    pub horizon_entity_id: Option<u32>,
}

/// Friendly NPCs stationed in Hero's Camp.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DungeonsNpcKind {
    CampBlacksmith,
    VillageMerchant,
    CampElder,
}

impl DungeonsNpcKind {
    pub fn mc_entity_kind(self) -> &'static str {
        match self {
            Self::CampBlacksmith | Self::CampElder => "minecraft:villager",
            Self::VillageMerchant => "minecraft:wandering_trader",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::CampBlacksmith => "Camp Blacksmith",
            Self::VillageMerchant => "Village Merchant",
            Self::CampElder => "Camp Elder",
        }
    }

    pub fn vendor_kind(self) -> DungeonsVendorKind {
        match self {
            Self::CampBlacksmith => DungeonsVendorKind::Blacksmith,
            Self::VillageMerchant => DungeonsVendorKind::VillageMerchant,
            Self::CampElder => DungeonsVendorKind::CampElder,
        }
    }

    pub fn prompt_label(self) -> &'static str {
        match self {
            Self::CampBlacksmith => "[F] Forge Upgrades - Blacksmith",
            Self::VillageMerchant => "[F] Browse Gear - Village Merchant",
            Self::CampElder => "[F] Mission Briefing - Camp Elder",
        }
    }
}

/// Live Camp NPC instance.
#[derive(Clone, Debug)]
pub struct DungeonsNpc {
    pub kind: DungeonsNpcKind,
    pub pos: Vec3,
    pub yaw_deg: f32,
    pub horizon_entity_id: Option<u32>,
}

/// Lootable treasure chest tiers placed along the dungeon course.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DungeonsChestKind {
    Wooden,
    FancyGold,
    ObsidianBoss,
}

impl DungeonsChestKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Wooden => "Wooden Supply Chest",
            Self::FancyGold => "Fancy Gold Chest",
            Self::ObsidianBoss => "Obsidian Victory Chest",
        }
    }

    pub fn mc_block_id(self) -> &'static str {
        match self {
            Self::Wooden => "minecraft:chest",
            Self::FancyGold => "minecraft:gold_block",
            Self::ObsidianBoss => "minecraft:ender_chest",
        }
    }

    pub fn beam_rgb(self) -> [f32; 3] {
        match self {
            Self::Wooden => [0.85, 0.72, 0.42],
            Self::FancyGold => [1.0, 0.84, 0.22],
            Self::ObsidianBoss => [0.76, 0.34, 1.0],
        }
    }
}

/// World treasure chest instance with articulated rattle/hinge-lid animation and
/// staggered parabolic loot fountain state.
#[derive(Clone, Debug)]
pub struct DungeonsChest {
    pub id: u32,
    pub kind: DungeonsChestKind,
    pub pos: Vec3,
    pub opened: bool,
    pub locked_until_boss: bool,
    pub opening: bool,
    pub open_anim_s: f32,
    pub yaw_deg: f32,
    pub loot_waves_spawned: u8,
    pub victory_timer_s: f32,
}

impl DungeonsChest {
    /// Articulated lid opening angle in radians (`0.0` closed, spring overshoot to ~1.92 rad,
    /// settling cleanly at `1.75` rad / ~100 deg wide open).
    pub fn lid_angle_rad(&self) -> f32 {
        if !self.opening && !self.opened {
            return 0.0;
        }
        if self.opened && !self.opening && self.open_anim_s <= 0.0 {
            return 1.75;
        }
        if self.open_anim_s < 0.16 {
            return 0.0;
        }
        if self.open_anim_s >= 0.56 {
            return 1.75;
        }
        let u = ((self.open_anim_s - 0.16) / 0.40).clamp(0.0, 1.0);
        let base = 1.0 - (1.0 - u).powi(3);
        let overshoot = (u * std::f32::consts::PI).sin() * 0.16;
        (base * 1.75 + overshoot).min(1.92)
    }

    /// Subtle high-frequency pre-burst rattle tremor during `0.0..0.16s` before the lid pops open.
    pub fn rattle_offset(&self) -> Vec3 {
        if self.opening && self.open_anim_s < 0.16 {
            let t = self.open_anim_s;
            Vec3::new(
                (t * 75.0).sin() * 0.045,
                (t / 0.16) * 0.03,
                (t * 68.0).cos() * 0.035,
            )
        } else {
            Vec3::ZERO
        }
    }
}

/// Active player or enemy projectile (arrows / bolts).
#[derive(Clone, Debug)]
pub struct DungeonsProjectile {
    pub id: u32,
    pub from_player: bool,
    pub pos: Vec3,
    pub vel: Vec3,
    pub damage: f32,
    pub radius: f32,
    pub life_s: f32,
    pub is_crit: bool,
    pub piercing: bool,
}

/// Visual/gameplay ground telegraph or instant artifact effect ring.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DungeonsTelegraphKind {
    CreeperFuse,
    BossSeismicSlam,
    BossEmberRing,
    LightningBolt,
    ShockwaveRing,
    HarvesterBlast,
}

/// Expanding danger zone or arcane AoE visual rendered in 3D by `overlay_geometry.rs`.
#[derive(Clone, Debug)]
pub struct DungeonsTelegraph {
    pub id: u32,
    pub kind: DungeonsTelegraphKind,
    pub center: Vec3,
    pub radius: f32,
    pub elapsed_s: f32,
    pub duration_s: f32,
    pub triggered: bool,
    pub damage: f32,
    pub from_player: bool,
}

impl DungeonsTelegraph {
    pub fn progress(&self) -> f32 {
        (self.elapsed_s / self.duration_s.max(0.05)).clamp(0.0, 1.0)
    }
}

/// Glowing melee swing arc emitted during 3-hit combos.
#[derive(Clone, Debug)]
pub struct DungeonsSlashArc {
    pub center: Vec3,
    pub yaw_deg: f32,
    pub combo_step: u8,
    pub radius: f32,
    pub arc_deg: f32,
    pub elapsed_s: f32,
    pub duration_s: f32,
    pub swirling: bool,
}

/// Physical world drop kind sprayed from defeated mobs or chests.
#[derive(Clone, Debug)]
pub enum DungeonsLootKind {
    Emeralds(u32),
    Arrows(u32),
    FoodBread(f32),
    SoulOrb(u32),
    GearItem(Box<DungeonsItem>),
}

/// Parabolic 3D loot drop with rarity beam and hero magnet pickup.
#[derive(Clone, Debug)]
pub struct DungeonsLootDrop {
    pub id: u32,
    pub kind: DungeonsLootKind,
    pub pos: Vec3,
    pub vel: Vec3,
    pub age_s: f32,
    pub pickup_delay_s: f32,
    pub collected: bool,
    pub rarity: ItemRarity,
}

/// Color/style tag for floating combat text numbers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FloatingNumberKind {
    Damage,
    Crit,
    Heal,
    Soul,
    Emerald,
    Status,
}

impl FloatingNumberKind {
    pub fn color(self) -> Color32 {
        match self {
            Self::Damage => Color32::WHITE,
            Self::Crit => DUNGEONS_GOLD,
            Self::Heal => DUNGEONS_EMERALD,
            Self::Soul => DUNGEONS_SOUL_CYAN,
            Self::Emerald => Color32::from_rgb(76, 240, 134),
            Self::Status => Color32::from_rgb(220, 180, 255),
        }
    }
}

/// World-space floating damage/crit/heal/soul popup projected onto the viewport.
#[derive(Clone, Debug)]
pub struct DungeonsFloatingNumber {
    pub world_pos: Vec3,
    pub text: String,
    pub kind: FloatingNumberKind,
    pub age_s: f32,
    pub duration_s: f32,
}

/// Block-mutating dungeon gate (Ambush Gate #1 and Boss Arena Gate).
#[derive(Clone, Debug)]
pub struct DungeonsGate {
    pub id: u32,
    pub name: String,
    pub z_coord: i32,
    pub blocks: Vec<IVec3>,
    pub open: bool,
    pub seal_block: String,
}

/// Hero real-time combat pose & animation state read by `host.rs` for 3D rendering.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum HeroAnimState {
    #[default]
    Idle,
    Run,
    MeleeCombo1,
    MeleeCombo2,
    MeleeCombo3Spin,
    BowShoot,
    DodgeRoll,
    CastArtifact,
    Hurt,
}

// ── Per-Frame Input & Step Events ────────────────────────────────────────────

/// Sampled frame input driving [`DungeonsEngine::tick`].
#[derive(Clone, Copy, Debug, Default)]
pub struct DungeonsInput {
    pub move_wasd: GlamVec2,
    pub click_move_target: Option<Vec3>,
    pub aim_world_pos: Option<Vec3>,
    pub melee_pressed: bool,
    pub melee_held: bool,
    pub ranged_pressed: bool,
    pub roll_pressed: bool,
    pub potion_pressed: bool,
    pub artifact_pressed: [bool; 3],
    pub interact_pressed: bool,
    pub toggle_inventory_pressed: bool,
    pub zoom_delta: f32,
}

/// Audio, VFX, UI, and real Minecraft block-mutation events emitted by [`DungeonsEngine::tick`].
#[derive(Clone, Debug, Default)]
pub struct DungeonsStepEvents {
    pub melee_swing: u8,
    pub bow_fired: bool,
    pub roll_dashed: bool,
    pub potion_used: bool,
    pub artifact_used: Option<ArtifactKind>,
    pub enemy_hit: bool,
    pub crit_hit: bool,
    pub enemy_killed: bool,
    pub creeper_exploded: bool,
    pub boss_slam: bool,
    pub boss_defeated: bool,
    pub loot_picked: bool,
    pub chest_opened: bool,
    pub level_up: bool,
    pub player_hurt: bool,
    pub player_died: bool,
    pub gate_opened: bool,
    pub npc_interacted: Option<DungeonsNpcKind>,
    pub block_edits: Vec<(IVec3, String)>,
}

/// Actions returned by the authentic Minecraft Dungeons UI overlays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DungeonsUiAction {
    StartRun,
    OpenInventory,
    OpenHeroSelect,
    CloseModal,
    EquipItem(usize),
    SalvageItem(usize),
    EnchantItem(usize, usize),
    BuyShopItem(usize),
    UpgradeEquippedGear(GearSlot),
    ResetRun,
    BackToEditor,
    ToggleControls,
    ToggleMinimap,
    CycleHero(i32),
    SelectHeroSkin(usize),
    CycleDifficulty(i32),
    SelectInventoryCategory(DungeonsInventoryCategory),
    SelectInventorySlot(DungeonsSelectedSlot),
    RotateHeroPreview(i32),
    CycleMinimapCorner,
    OpenUiDesigner,
}

// ── Main ARPG Engine ─────────────────────────────────────────────────────────

/// Complete deterministic Minecraft Dungeons ARPG runtime engine.
#[derive(Clone, Debug)]
pub struct DungeonsEngine {
    pub config: DungeonsConfig,
    pub origin: IVec3,
    pub phase: DungeonsPhase,
    pub elapsed_s: f32,

    // Hero transform & animation
    pub player_pos: Vec3,
    pub player_visual_y: f32,
    pub player_vel: Vec3,
    pub player_yaw_deg: f32,
    pub click_move_target: Option<Vec3>,
    pub aim_world_pos: Option<Vec3>,
    pub hero_anim: HeroAnimState,
    pub hero_anim_timer: f32,
    pub hero_anim_elapsed: f32,
    pub hero_anim_duration: f32,
    pub hero_lunge_vel: Vec3,
    pub hero_preview_yaw: f32,
    pub hero_switch_anim: f32,
    pub hero_switch_dir: f32,
    pub camera_zoom: f32,

    // Silky-smooth camera state (zero step-jumps)
    pub cam_focus: Vec3,
    pub cam_lookahead_vec: Vec3,
    pub cam_distance_smooth: f32,
    pub cam_gameplay_blend: f32,

    // Hero vitals, progression & economy
    pub hp: f32,
    pub max_hp: f32,
    pub level: u32,
    pub xp: u32,
    pub xp_to_next: u32,
    pub enchantment_points: u32,
    pub emeralds: u32,
    pub arrows: u32,
    pub souls: u32,
    pub max_souls: u32,

    // Combat timers & buffs
    pub combo_step: u8,
    pub combo_reset_timer: f32,
    pub melee_cooldown: f32,
    pub ranged_cooldown: f32,
    pub roll_timer: f32,
    pub roll_cooldown: f32,
    pub roll_dir: Vec3,
    pub invuln_timer: f32,
    pub potion_cooldown: f32,
    pub hurt_flash: f32,
    pub screen_shake: f32,
    pub death_cap_timer: f32,
    pub iron_hide_timer: f32,
    pub swift_boots_timer: f32,
    pub swiftfooted_timer: f32,

    // Gear, 3 Artifact slots, Backpack & Merchant Stock
    pub equipped_melee: DungeonsItem,
    pub equipped_armor: DungeonsItem,
    pub equipped_ranged: DungeonsItem,
    pub equipped_artifacts: [Option<DungeonsItem>; 3],
    pub artifact_cooldowns: [f32; 3],
    pub backpack: Vec<DungeonsItem>,
    pub shop_stock: Vec<DungeonsItem>,
    pub selected_backpack_idx: Option<usize>,

    // Dungeon entities & interactive elements
    pub enemies: Vec<DungeonsEnemy>,
    pub npcs: Vec<DungeonsNpc>,
    pub chests: Vec<DungeonsChest>,
    pub projectiles: Vec<DungeonsProjectile>,
    pub telegraphs: Vec<DungeonsTelegraph>,
    pub slash_arcs: Vec<DungeonsSlashArc>,
    pub loot_drops: Vec<DungeonsLootDrop>,
    pub floating_numbers: Vec<DungeonsFloatingNumber>,
    pub click_markers: Vec<DungeonsClickMarker>,
    pub impact_sparks: Vec<DungeonsImpactSpark>,
    pub active_target_enemy_id: Option<u32>,
    pub gates: Vec<DungeonsGate>,

    // Mission milestones & UI state
    pub ambush1_cleared: bool,
    pub boss_engaged: bool,
    pub boss_defeated: bool,
    pub show_minimap: bool,
    pub minimap_corner: DungeonsMinimapCorner,
    pub minimap_opacity: f32,
    pub hud_scale: f32,
    pub inventory_category: DungeonsInventoryCategory,
    pub selected_slot: DungeonsSelectedSlot,
    pub menu_time_s: f32,
    pub nearby_prompt: Option<String>,
    pub enemies_slain: u32,
    pub bosses_defeated: u32,
    pub emeralds_earned: u32,
    pub loot_found: u32,
    pub chests_opened: u32,

    modal_return_phase: DungeonsPhase,
    visual_y_ticked: bool,
    rng_state: u64,
    next_id: u32,
}

impl DungeonsEngine {
    /// Creates a new engine anchored at `origin` (walking floor surface at `y = origin.y`).
    pub fn new(origin: IVec3) -> Self {
        Self::with_config(origin, DungeonsConfig::default())
    }

    /// Creates a new engine with custom authorable [`DungeonsConfig`].
    pub fn with_config(origin: IVec3, config: DungeonsConfig) -> Self {
        let spawn = Vec3::new(origin.x as f32 + 0.5, origin.y as f32, origin.z as f32 + 6.5);
        let mut engine = Self {
            config,
            origin,
            phase: DungeonsPhase::TitleMenu,
            elapsed_s: 0.0,
            player_pos: spawn,
            player_visual_y: spawn.y,
            player_vel: Vec3::ZERO,
            player_yaw_deg: 0.0,
            click_move_target: None,
            aim_world_pos: None,
            hero_anim: HeroAnimState::Idle,
            hero_anim_timer: 0.0,
            hero_anim_elapsed: 0.0,
            hero_anim_duration: 0.0,
            hero_lunge_vel: Vec3::ZERO,
            hero_preview_yaw: 0.42,
            hero_switch_anim: 0.0,
            hero_switch_dir: 1.0,
            camera_zoom: 1.0,
            cam_focus: spawn + Vec3::new(0.0, 1.0, 0.0),
            cam_lookahead_vec: Vec3::ZERO,
            cam_distance_smooth: 15.5,
            cam_gameplay_blend: 0.0,
            hp: 140.0,
            max_hp: 140.0,
            level: 1,
            xp: 0,
            xp_to_next: 100,
            enchantment_points: 2,
            emeralds: 65,
            arrows: 40,
            souls: 35,
            max_souls: 100,
            combo_step: 0,
            combo_reset_timer: 0.0,
            melee_cooldown: 0.0,
            ranged_cooldown: 0.0,
            roll_timer: 0.0,
            roll_cooldown: 0.0,
            roll_dir: Vec3::Z,
            invuln_timer: 0.0,
            potion_cooldown: 0.0,
            hurt_flash: 0.0,
            screen_shake: 0.0,
            death_cap_timer: 0.0,
            iron_hide_timer: 0.0,
            swift_boots_timer: 0.0,
            swiftfooted_timer: 0.0,
            equipped_melee: starter_melee(1),
            equipped_armor: starter_armor(2),
            equipped_ranged: starter_ranged(3),
            equipped_artifacts: [
                Some(make_artifact_item(4, ArtifactKind::DeathCapMushroom, 18, ItemRarity::Rare)),
                Some(make_artifact_item(5, ArtifactKind::LightningRod, 19, ItemRarity::Rare)),
                Some(make_artifact_item(6, ArtifactKind::ShockPowder, 17, ItemRarity::Common)),
            ],
            artifact_cooldowns: [0.0; 3],
            backpack: Vec::new(),
            shop_stock: Vec::new(),
            selected_backpack_idx: None,
            enemies: Vec::new(),
            npcs: Vec::new(),
            chests: Vec::new(),
            projectiles: Vec::new(),
            telegraphs: Vec::new(),
            slash_arcs: Vec::new(),
            loot_drops: Vec::new(),
            floating_numbers: Vec::new(),
            click_markers: Vec::new(),
            impact_sparks: Vec::new(),
            active_target_enemy_id: None,
            gates: Vec::new(),
            ambush1_cleared: false,
            boss_engaged: false,
            boss_defeated: false,
            show_minimap: true,
            minimap_corner: DungeonsMinimapCorner::BottomLeft,
            minimap_opacity: 0.78,
            hud_scale: 1.0,
            inventory_category: DungeonsInventoryCategory::All,
            selected_slot: DungeonsSelectedSlot::Backpack(0),
            menu_time_s: 0.0,
            nearby_prompt: None,
            enemies_slain: 0,
            bosses_defeated: 0,
            emeralds_earned: 0,
            loot_found: 0,
            chests_opened: 0,
            modal_return_phase: DungeonsPhase::TitleMenu,
            visual_y_ticked: false,
            rng_state: 0xD046_E045_CAFE_BABEu64,
            next_id: 100,
        };
        engine.populate_initial_run();
        engine
    }

    /// Returns the index in [`DUNGEONS_HERO_SKINS`] matching `config.hero_skin` (or `0` if custom).
    pub fn active_hero_index(&self) -> usize {
        DUNGEONS_HERO_SKINS
            .iter()
            .position(|(id, _, _)| id.eq_ignore_ascii_case(&self.config.hero_skin))
            .unwrap_or(0)
    }

    /// Returns `(skin_id, display_name, class_title)` for the active hero.
    pub fn active_hero_info(&self) -> (&'static str, &'static str, &'static str) {
        DUNGEONS_HERO_SKINS[self.active_hero_index()]
    }

    /// Returns the 1-sentence lore/playstyle description for the active hero.
    pub fn active_hero_description(&self) -> &'static str {
        DUNGEONS_HERO_DESCRIPTIONS[self.active_hero_index()]
    }

    /// Returns the campfire showcase pose tag for the active hero.
    pub fn active_hero_action_label(&self) -> &'static str {
        DUNGEONS_HERO_ACTIONS[self.active_hero_index()]
    }

    /// World-space position where the live 3D Hero stands inside Zone 0 Dark Forest Glade.
    pub fn hero_glade_pos(&self) -> Vec3 {
        self.origin.as_vec3() + DUNGEONS_GLADE_HERO_OFFSET
    }

    /// Normalized `0.0..=1.0` progress of the active one-shot hero action animation
    /// (sword combo swing, bow shot, dodge roll, artifact cast, or hurt recoil).
    pub fn hero_anim_progress(&self) -> f32 {
        if self.hero_anim_duration <= 1e-4 {
            0.0
        } else {
            (self.hero_anim_elapsed / self.hero_anim_duration).clamp(0.0, 1.0)
        }
    }

    /// Spawns a 3D click-to-move or target ground ring marker (capped at 12 active markers).
    pub fn spawn_click_marker(
        &mut self,
        pos: Vec3,
        kind: DungeonsClickMarkerKind,
        is_drag_ripple: bool,
    ) {
        let id = self.alloc_id();
        if self.click_markers.len() >= 12 {
            self.click_markers.remove(0);
        }
        self.click_markers.push(DungeonsClickMarker {
            id,
            pos,
            kind,
            elapsed_s: 0.0,
            duration_s: if is_drag_ripple { 0.42 } else { 0.72 },
            is_drag_ripple,
        });
    }

    /// Advances menu time, smooth camera damping (`cam_focus`, `cam_lookahead_vec`,
    /// `cam_distance_smooth`, `cam_gameplay_blend`), hero switch flourish, and smoothed
    /// hero visual elevation.
    pub fn step_camera_and_visuals(&mut self, dt: f32, ov_distance: f32, ov_lookahead: f32) {
        let dt = dt.clamp(0.0, 0.05);
        self.menu_time_s += dt;
        self.hero_switch_anim = (self.hero_switch_anim - dt * 2.8).max(0.0);

        // Keep cam_gameplay_blend at 0.0 in the isolated Dark Forest Glade menu screens,
        // and 1.0 during Hero's Camp / Dungeon gameplay (instant clean cut on start_run).
        if matches!(self.phase, DungeonsPhase::TitleMenu | DungeonsPhase::HeroSelect) {
            self.cam_gameplay_blend = 0.0;
        } else {
            let blend_step = 1.85 * dt;
            self.cam_gameplay_blend = (self.cam_gameplay_blend + blend_step).min(1.0);
        }

        // Smooth vertical step-up elevation if `tick()` did not already advance it this frame
        if self.visual_y_ticked {
            self.visual_y_ticked = false;
        } else {
            let y_alpha = 1.0 - (-16.0 * dt).exp();
            self.player_visual_y += (self.player_pos.y - self.player_visual_y) * y_alpha;
        }

        // Exponentially damped camera focus (snap only on teleports > 18 blocks)
        let desired_focus = Vec3::new(self.player_pos.x, self.player_visual_y + 1.0, self.player_pos.z);
        if self.cam_focus.distance(desired_focus) > 18.0 {
            self.cam_focus = desired_focus;
        } else {
            let focus_alpha = 1.0 - (-10.5 * dt).exp();
            self.cam_focus = self.cam_focus.lerp(desired_focus, focus_alpha);
        }

        // Continuous speed-proportional lookahead (never binary .normalize()!)
        let max_speed = self.effective_move_speed().max(1.0);
        let horiz_vel = Vec3::new(self.player_vel.x, 0.0, self.player_vel.z);
        let desired_lookahead =
            (horiz_vel / max_speed).clamp_length_max(1.0) * ov_lookahead.clamp(0.0, 4.5);
        let la_alpha = 1.0 - (-3.2 * dt).exp();
        self.cam_lookahead_vec = self.cam_lookahead_vec.lerp(desired_lookahead, la_alpha);

        // Exponentially damped zoom distance
        let desired_dist = (ov_distance * self.camera_zoom).clamp(9.0, 24.0);
        let dist_alpha = 1.0 - (-9.5 * dt).exp();
        self.cam_distance_smooth += (desired_dist - self.cam_distance_smooth) * dist_alpha;
    }

    /// Computes the camera pose: returns the isolated **Dark Forest Campfire Glade** 3/4 view
    /// during [`DungeonsPhase::TitleMenu`] and [`DungeonsPhase::HeroSelect`], and the smooth
    /// zero-jump Gameplay Isometric ARPG view during active runs and in-game overlays.
    pub fn camera_pose(
        &self,
        ov_yaw_deg: f32,
        ov_pitch_deg: f32,
        _ov_distance: f32,
        ov_fov_deg: f32,
        time_s: f32,
    ) -> crate::controller_modes::ModeCameraOverride {
        // 1. Dark Forest Campfire Glade Camera (isolated Zone 0 framing Hero + campfire)
        let glade_center = self.hero_glade_pos() + Vec3::new(-0.35, 1.05, 0.0);
        let camp_yaw = -152.0 + (time_s * 0.22).sin() * 3.5;
        let camp_pitch = 19.5_f32;
        let camp_dist = 5.6_f32;
        let camp_fov = 38.0_f32;
        let yaw_r = camp_yaw.to_radians();
        let pitch_r = camp_pitch.to_radians();
        let camp_forward = Vec3::new(
            -yaw_r.sin() * pitch_r.cos(),
            -pitch_r.sin(),
            yaw_r.cos() * pitch_r.cos(),
        )
        .normalize_or(Vec3::NEG_Y);
        let camp_cam = mode_camera_look_at(
            glade_center - camp_forward * camp_dist,
            glade_center,
            camp_fov,
        );

        if matches!(self.phase, DungeonsPhase::TitleMenu | DungeonsPhase::HeroSelect) {
            return camp_cam;
        }

        let shake_amp = self.screen_shake * 0.20;
        let shake = if shake_amp > 1e-4 {
            Vec3::new(
                (time_s * 53.0).sin() * shake_amp,
                (time_s * 41.0).cos() * shake_amp * 0.5,
                (time_s * 47.0).cos() * shake_amp,
            )
        } else {
            Vec3::ZERO
        };

        // 2. Gameplay Isometric Camera (lookahead smoothly pre-integrated in cam_lookahead_vec)
        let gp_focus = self.cam_focus + self.cam_lookahead_vec + shake;
        let gp_cam = crate::controller_modes::compute_isometric_arpg_camera(
            gp_focus,
            ov_yaw_deg,
            ov_pitch_deg,
            self.cam_distance_smooth,
            ov_fov_deg,
            Vec3::ZERO,
            0.0,
        );

        let t = self.cam_gameplay_blend.clamp(0.0, 1.0);
        if t >= 0.999 {
            return gp_cam;
        }
        let s = t * t * (3.0 - 2.0 * t);
        let pos = camp_cam.position.lerp(gp_cam.position, s);
        let target = camp_cam.target.lerp(gp_cam.target, s);
        let fov = camp_cam.fov_deg + (gp_cam.fov_deg - camp_cam.fov_deg) * s;
        mode_camera_look_at(pos, target, fov)
    }

    fn start_hero_anim(&mut self, anim: HeroAnimState, duration: f32) {
        self.hero_anim = anim;
        self.hero_anim_timer = duration;
        self.hero_anim_duration = duration;
        self.hero_anim_elapsed = 0.0;
    }

    fn alloc_id(&mut self) -> u32 {
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1).max(1);
        id
    }

    fn next_rand_f32(&mut self) -> f32 {
        // SplitMix64 deterministic PRNG
        self.rng_state = self.rng_state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.rng_state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^= z >> 31;
        ((z >> 40) as f32) / ((1u32 << 24) as f32)
    }

    fn populate_initial_run(&mut self) {
        let ox = self.origin.x as f32;
        let oy = self.origin.y as f32;
        let oz = self.origin.z as f32;

        self.elapsed_s = 0.0;
        self.player_pos = Vec3::new(ox + 0.5, oy, oz + 6.5);
        self.player_visual_y = oy;
        self.player_vel = Vec3::ZERO;
        self.player_yaw_deg = 0.0;
        self.click_move_target = None;
        self.hero_anim = HeroAnimState::Idle;
        self.hero_anim_timer = 0.0;
        self.hero_anim_elapsed = 0.0;
        self.hero_anim_duration = 0.0;
        self.hero_lunge_vel = Vec3::ZERO;
        self.cam_focus = self.player_pos + Vec3::new(0.0, 1.0, 0.0);
        self.cam_lookahead_vec = Vec3::ZERO;
        self.cam_distance_smooth = 15.5;
        self.visual_y_ticked = false;

        self.level = 1;
        self.xp = 0;
        self.xp_to_next = 100;
        self.enchantment_points = 2;
        self.emeralds = 65;
        self.arrows = 40;
        self.souls = 35;
        self.max_souls = 100;
        self.combo_step = 0;
        self.combo_reset_timer = 0.0;
        self.melee_cooldown = 0.0;
        self.ranged_cooldown = 0.0;
        self.roll_timer = 0.0;
        self.roll_cooldown = 0.0;
        self.invuln_timer = 0.0;
        self.potion_cooldown = 0.0;
        self.hurt_flash = 0.0;
        self.screen_shake = 0.0;
        self.death_cap_timer = 0.0;
        self.iron_hide_timer = 0.0;
        self.swift_boots_timer = 0.0;
        self.swiftfooted_timer = 0.0;
        self.artifact_cooldowns = [0.0; 3];

        self.equipped_melee = starter_melee(1);
        self.equipped_armor = starter_armor(2);
        self.equipped_ranged = starter_ranged(3);
        self.equipped_artifacts = [
            Some(make_artifact_item(4, ArtifactKind::DeathCapMushroom, 18, ItemRarity::Rare)),
            Some(make_artifact_item(5, ArtifactKind::LightningRod, 19, ItemRarity::Rare)),
            Some(make_artifact_item(6, ArtifactKind::ShockPowder, 17, ItemRarity::Common)),
        ];
        self.max_hp = self.effective_max_hp();
        self.hp = self.max_hp;

        // Seed starter backpack (4 varied items across Melee, Ranged, Armor & Artifacts) + merchant wares
        let bp1_id = self.alloc_id();
        let bp2_id = self.alloc_id();
        let bp3_id = self.alloc_id();
        let bp4_id = self.alloc_id();
        self.backpack = vec![
            DungeonsItem {
                id: bp1_id,
                name: "Emerald Claymore".into(),
                slot: GearSlot::Melee,
                rarity: ItemRarity::Rare,
                power: 22,
                base_stat: 32.0,
                bonus_desc: "Heavy sweeping cleave with extra knockback".into(),
                artifact_kind: None,
                enchantments: vec![
                    (EnchantmentKind::Sharpness, 0),
                    (EnchantmentKind::Swirling, 0),
                    (EnchantmentKind::CriticalHit, 0),
                ],
                salvage_emeralds: 22,
                price_emeralds: 60,
            },
            DungeonsItem {
                id: bp2_id,
                name: "Phantom Bow".into(),
                slot: GearSlot::Ranged,
                rarity: ItemRarity::Rare,
                power: 21,
                base_stat: 28.0,
                bonus_desc: "Spectral arrows strike with amplified soul impact".into(),
                artifact_kind: None,
                enchantments: vec![
                    (EnchantmentKind::CriticalHit, 0),
                    (EnchantmentKind::Sharpness, 0),
                    (EnchantmentKind::Leeching, 0),
                ],
                salvage_emeralds: 20,
                price_emeralds: 55,
            },
            DungeonsItem {
                id: bp3_id,
                name: "Scale Mail".into(),
                slot: GearSlot::Armor,
                rarity: ItemRarity::Rare,
                power: 20,
                base_stat: 62.0,
                bonus_desc: "Layered steel scales built to withstand ambushes".into(),
                artifact_kind: None,
                enchantments: vec![
                    (EnchantmentKind::Protection, 0),
                    (EnchantmentKind::Swiftfooted, 0),
                ],
                salvage_emeralds: 19,
                price_emeralds: 52,
            },
            make_artifact_item(bp4_id, ArtifactKind::Harvester, 21, ItemRarity::Rare),
        ];
        self.selected_backpack_idx = Some(0);
        self.selected_slot = DungeonsSelectedSlot::Backpack(0);

        let s1 = self.alloc_id();
        let s2 = self.alloc_id();
        let s3 = self.alloc_id();
        let s4 = self.alloc_id();
        let power_bonus = self.config.difficulty.power_bonus();
        self.shop_stock = vec![
            DungeonsItem {
                id: s1,
                name: "Diamond Sword".into(),
                slot: GearSlot::Melee,
                rarity: ItemRarity::Unique,
                power: 28 + power_bonus,
                base_stat: 42.0,
                bonus_desc: "Built-in Sharpness | Forged for heroes".into(),
                artifact_kind: None,
                enchantments: vec![
                    (EnchantmentKind::Sharpness, 1),
                    (EnchantmentKind::CriticalHit, 0),
                    (EnchantmentKind::Leeching, 0),
                ],
                salvage_emeralds: 38,
                price_emeralds: 75,
            },
            DungeonsItem {
                id: s2,
                name: "Renegade Armor".into(),
                slot: GearSlot::Armor,
                rarity: ItemRarity::Unique,
                power: 27 + power_bonus,
                base_stat: 95.0,
                bonus_desc: "+20% Weapon Damage Aura | Rugged Plate".into(),
                artifact_kind: None,
                enchantments: vec![
                    (EnchantmentKind::Protection, 1),
                    (EnchantmentKind::Swiftfooted, 0),
                ],
                salvage_emeralds: 36,
                price_emeralds: 70,
            },
            DungeonsItem {
                id: s3,
                name: "Imploding Crossbow".into(),
                slot: GearSlot::Ranged,
                rarity: ItemRarity::Unique,
                power: 26 + power_bonus,
                base_stat: 38.0,
                bonus_desc: "High-velocity bolts that punch through crowds".into(),
                artifact_kind: None,
                enchantments: vec![
                    (EnchantmentKind::CriticalHit, 0),
                    (EnchantmentKind::Sharpness, 0),
                ],
                salvage_emeralds: 32,
                price_emeralds: 65,
            },
            make_artifact_item(
                s4,
                ArtifactKind::IronHideAmulet,
                25 + power_bonus,
                ItemRarity::Rare,
            ),
        ];

        // Camp NPCs in Zone 1 (Hero's Camp, z = 0..18)
        self.npcs = vec![
            DungeonsNpc {
                kind: DungeonsNpcKind::CampBlacksmith,
                pos: Vec3::new(ox - 6.5, oy, oz + 7.5),
                yaw_deg: -70.0,
                horizon_entity_id: None,
            },
            DungeonsNpc {
                kind: DungeonsNpcKind::VillageMerchant,
                pos: Vec3::new(ox + 6.5, oy, oz + 7.5),
                yaw_deg: 70.0,
                horizon_entity_id: None,
            },
            DungeonsNpc {
                kind: DungeonsNpcKind::CampElder,
                pos: Vec3::new(ox + 0.5, oy, oz + 12.5),
                yaw_deg: 180.0,
                horizon_entity_id: None,
            },
        ];

        // Chests across Zones 2, 3 & 4
        let c1 = self.alloc_id();
        let c2 = self.alloc_id();
        let c3 = self.alloc_id();
        self.chests = vec![
            DungeonsChest {
                id: c1,
                kind: DungeonsChestKind::Wooden,
                pos: Vec3::new(ox - 9.5, oy, oz + 30.5),
                opened: false,
                locked_until_boss: false,
                opening: false,
                open_anim_s: 0.0,
                yaw_deg: -90.0,
                loot_waves_spawned: 0,
                victory_timer_s: 0.0,
            },
            DungeonsChest {
                id: c2,
                kind: DungeonsChestKind::FancyGold,
                pos: Vec3::new(ox + 9.5, oy + 1.0, oz + 58.5),
                opened: false,
                locked_until_boss: false,
                opening: false,
                open_anim_s: 0.0,
                yaw_deg: 90.0,
                loot_waves_spawned: 0,
                victory_timer_s: 0.0,
            },
            DungeonsChest {
                id: c3,
                kind: DungeonsChestKind::ObsidianBoss,
                pos: Vec3::new(ox + 0.5, oy + 1.0, oz + 99.5),
                opened: false,
                locked_until_boss: true,
                opening: false,
                open_anim_s: 0.0,
                yaw_deg: 180.0,
                loot_waves_spawned: 0,
                victory_timer_s: 0.0,
            },
        ];

        // Dynamic Iron-Bar Gates (Ambush Gate #1 at z=42, Boss Arena Gate at z=74)
        let mut ambush_blocks = Vec::new();
        for x in -3..=3 {
            for dy in 0..=3 {
                ambush_blocks.push(IVec3::new(self.origin.x + x, self.origin.y + dy, self.origin.z + 42));
            }
        }
        let mut boss_gate_blocks = Vec::new();
        for x in -3..=3 {
            for dy in 0..=3 {
                boss_gate_blocks.push(IVec3::new(self.origin.x + x, self.origin.y + dy, self.origin.z + 74));
            }
        }
        self.gates = vec![
            DungeonsGate {
                id: 1,
                name: "Creeper Woods Ambush Gate".into(),
                z_coord: self.origin.z + 42,
                blocks: ambush_blocks,
                open: false,
                seal_block: "minecraft:iron_bars".into(),
            },
            DungeonsGate {
                id: 2,
                name: "Ember Citadel Boss Gate".into(),
                z_coord: self.origin.z + 74,
                blocks: boss_gate_blocks,
                open: true,
                seal_block: "minecraft:iron_bars".into(),
            },
        ];

        // Spawn Enemies across Zone 2 (Creeper Woods), Zone 3 (Enchanted Ruins), Zone 4 (Boss Arena)
        self.enemies.clear();
        let spawns: &[(DungeonsEnemyKind, f32, f32, u8)] = &[
            // Zone 2 — Creeper Woods Trail (z = 22..40)
            (DungeonsEnemyKind::Zombie, -2.5, 24.5, 2),
            (DungeonsEnemyKind::Zombie, 3.0, 26.5, 2),
            (DungeonsEnemyKind::Skeleton, 5.0, 30.5, 2),
            (DungeonsEnemyKind::Creeper, -1.5, 33.5, 2),
            (DungeonsEnemyKind::Zombie, -4.5, 37.5, 2),
            (DungeonsEnemyKind::Vindicator, 2.5, 38.5, 2),
            // Zone 3 — Enchanted Ruins Clearing (z = 48..69)
            (DungeonsEnemyKind::Skeleton, -5.5, 50.5, 3),
            (DungeonsEnemyKind::Pillager, 5.5, 52.5, 3),
            (DungeonsEnemyKind::Creeper, 0.5, 56.0, 3),
            (DungeonsEnemyKind::Vindicator, -4.0, 61.5, 3),
            (DungeonsEnemyKind::EnchantedVindicator, 2.5, 64.5, 3),
            (DungeonsEnemyKind::Pillager, -1.5, 68.0, 3),
            // Zone 4 — Ember Citadel Boss Arena (z = 88)
            (DungeonsEnemyKind::BossRedstoneGolem, 0.5, 90.0, 4),
        ];
        for &(kind, dx, dz, zone) in spawns {
            self.spawn_enemy(kind, Vec3::new(ox + dx, oy, oz + dz), zone);
        }

        self.projectiles.clear();
        self.telegraphs.clear();
        self.slash_arcs.clear();
        self.loot_drops.clear();
        self.floating_numbers.clear();
        self.click_markers.clear();
        self.impact_sparks.clear();
        self.active_target_enemy_id = None;
        self.ambush1_cleared = false;
        self.boss_engaged = false;
        self.boss_defeated = false;
        self.nearby_prompt = None;
        self.enemies_slain = 0;
        self.bosses_defeated = 0;
        self.emeralds_earned = 0;
        self.loot_found = 0;
        self.chests_opened = 0;
    }

    fn spawn_enemy(&mut self, kind: DungeonsEnemyKind, pos: Vec3, zone: u8) {
        let id = self.alloc_id();
        let base_hp = match kind {
            DungeonsEnemyKind::Zombie => 52.0,
            DungeonsEnemyKind::Skeleton => 40.0,
            DungeonsEnemyKind::Creeper => 46.0,
            DungeonsEnemyKind::Vindicator => 72.0,
            DungeonsEnemyKind::Pillager => 54.0,
            DungeonsEnemyKind::EnchantedVindicator => 135.0,
            DungeonsEnemyKind::BossRedstoneGolem => 560.0,
        };
        let hp_mult = self.config.difficulty.hp_mult() * self.config.enemy_hp_scale.clamp(0.25, 5.0);
        let max_hp = (base_hp * hp_mult).round().max(12.0);
        self.enemies.push(DungeonsEnemy {
            id,
            kind,
            name: kind.display_name().to_string(),
            pos,
            home_pos: pos,
            vel: Vec3::ZERO,
            yaw_deg: 180.0,
            hp: max_hp,
            max_hp,
            alive: true,
            zone,
            enchanted: kind.is_enchanted(),
            stun_timer: 0.0,
            attack_cooldown: 0.6,
            fuse_timer: 0.0,
            boss_phase: 1,
            boss_ability_timer: 2.8,
            hurt_flash: 0.0,
            hit_flash_timer: 0.0,
            attack_anim_timer: 0.0,
            horizon_entity_id: None,
        });
    }

    /// Resets the dungeon run back to Hero's Camp and enters [`DungeonsPhase::Playing`].
    pub fn reset_run(&mut self) {
        self.populate_initial_run();
        self.phase = DungeonsPhase::Playing;
        self.modal_return_phase = DungeonsPhase::Playing;
        self.cam_gameplay_blend = 1.0;
    }

    /// Starts the run from the Title Menu / Dark Forest Glade and snaps the hero &
    /// camera cleanly into Hero's Camp so the transition is instant and never sweeps
    /// across 35 blocks of dark forest trees.
    pub fn start_run(&mut self) {
        let ox = self.origin.x as f32;
        let oy = self.origin.y as f32;
        let oz = self.origin.z as f32;
        if matches!(
            self.phase,
            DungeonsPhase::TitleMenu
                | DungeonsPhase::HeroSelect
                | DungeonsPhase::Victory
                | DungeonsPhase::Defeat
        ) {
            self.reset_run();
            self.player_pos = Vec3::new(ox + 0.5, oy, oz + 6.5);
            self.player_visual_y = oy;
            self.player_yaw_deg = 0.0;
            self.cam_focus = self.player_pos + Vec3::new(0.0, 1.0, 0.0);
            self.cam_lookahead_vec = Vec3::ZERO;
            self.cam_gameplay_blend = 1.0;
        } else {
            self.phase = DungeonsPhase::Playing;
            self.modal_return_phase = DungeonsPhase::Playing;
            self.cam_focus =
                Vec3::new(self.player_pos.x, self.player_visual_y + 1.0, self.player_pos.z);
            self.cam_lookahead_vec = Vec3::ZERO;
            self.cam_gameplay_blend = 1.0;
        }
    }

    /// Teleports the hero back to Hero's Camp at full health without erasing gear/level.
    pub fn return_to_camp(&mut self) {
        self.player_pos = Vec3::new(
            self.origin.x as f32 + 0.5,
            self.origin.y as f32,
            self.origin.z as f32 + 6.5,
        );
        self.player_visual_y = self.player_pos.y;
        self.player_vel = Vec3::ZERO;
        self.player_yaw_deg = 0.0;
        self.hero_lunge_vel = Vec3::ZERO;
        self.cam_focus = self.player_pos + Vec3::new(0.0, 1.0, 0.0);
        self.cam_lookahead_vec = Vec3::ZERO;
        self.click_move_target = None;
        self.click_markers.clear();
        self.max_hp = self.effective_max_hp();
        self.hp = self.max_hp;
        self.potion_cooldown = 0.0;
        self.phase = DungeonsPhase::Playing;
        self.modal_return_phase = DungeonsPhase::Playing;
    }

    /// Computes total hero Power Level across Melee, Armor, Ranged, and 3 Artifacts.
    pub fn power_level(&self) -> u32 {
        let mut sum = self.equipped_melee.power
            + self.equipped_armor.power
            + self.equipped_ranged.power;
        let mut count = 3u32;
        for art in self.equipped_artifacts.iter().flatten() {
            sum += art.power;
            count += 1;
        }
        (sum / count.max(1)).max(1)
    }

    pub fn effective_max_hp(&self) -> f32 {
        100.0 + self.equipped_armor.base_stat + ((self.level.saturating_sub(1)) as f32) * 14.0
    }

    pub fn effective_melee_damage(&self) -> f32 {
        let sharp = self.equipped_melee.enchantment_tier(EnchantmentKind::Sharpness);
        let mult = 1.0 + 0.12 * f32::from(sharp);
        let armor_aura = if self.equipped_armor.name.contains("Renegade") {
            1.20
        } else {
            1.0
        };
        self.equipped_melee.base_stat * mult * armor_aura
    }

    pub fn effective_ranged_damage(&self) -> f32 {
        let sharp = self.equipped_ranged.enchantment_tier(EnchantmentKind::Sharpness);
        self.equipped_ranged.base_stat * (1.0 + 0.12 * f32::from(sharp))
    }

    pub fn effective_move_speed(&self) -> f32 {
        let mut mult = 1.0;
        if self.death_cap_timer > 0.0 {
            mult += 0.25;
        }
        if self.swift_boots_timer > 0.0 {
            mult += 0.60;
        }
        if self.swiftfooted_timer > 0.0 {
            mult += 0.35;
        }
        self.config.move_speed.clamp(3.0, 16.0) * mult
    }

    pub fn effective_attack_speed(&self) -> f32 {
        if self.death_cap_timer > 0.0 {
            1.65
        } else {
            1.0
        }
    }

    pub fn active_boss(&self) -> Option<&DungeonsEnemy> {
        self.enemies
            .iter()
            .find(|e| e.alive && e.kind.is_boss() && (self.boss_engaged || e.pos.distance(self.player_pos) < 26.0))
    }

    pub fn active_zone_name(&self) -> &'static str {
        let rel_z = self.player_pos.z - self.origin.z as f32;
        if rel_z < 18.0 {
            "Hero's Camp"
        } else if rel_z < 44.0 {
            "Creeper Woods Trail"
        } else if rel_z < 72.0 {
            "Enchanted Ruins Clearing"
        } else {
            "Ember Citadel - Boss Arena"
        }
    }

    pub fn active_zone_short_title(&self) -> &'static str {
        let rel_z = self.player_pos.z - self.origin.z as f32;
        if rel_z < 18.0 {
            "CAMP"
        } else if rel_z < 44.0 {
            "CREEPER WOODS"
        } else if rel_z < 72.0 {
            "ENCHANTED RUINS"
        } else {
            "EMBER CITADEL"
        }
    }

    pub fn current_objective(&self) -> &'static str {
        if self.boss_defeated {
            "Open the Obsidian Victory Chest!"
        } else if self.boss_engaged {
            "Defeat the Redstone Golem!"
        } else if !self.ambush1_cleared {
            "Clear Creeper Woods to unlock Ambush Gate"
        } else {
            "Storm the Ember Citadel Boss Arena"
        }
    }

    /// Equips an item from `backpack[idx]` into its matching gear or artifact slot.
    pub fn equip_backpack_item(&mut self, idx: usize) -> bool {
        if idx >= self.backpack.len() {
            return false;
        }
        let item = self.backpack.remove(idx);
        match item.slot {
            GearSlot::Melee => {
                let prev = std::mem::replace(&mut self.equipped_melee, item);
                self.backpack.push(prev);
            }
            GearSlot::Armor => {
                let prev = std::mem::replace(&mut self.equipped_armor, item);
                self.backpack.push(prev);
                let new_max = self.effective_max_hp();
                let delta = (new_max - self.max_hp).max(0.0);
                self.max_hp = new_max;
                self.hp = (self.hp + delta).min(self.max_hp);
            }
            GearSlot::Ranged => {
                let prev = std::mem::replace(&mut self.equipped_ranged, item);
                self.backpack.push(prev);
            }
            GearSlot::Artifact => {
                if let Some(empty) = self.equipped_artifacts.iter_mut().find(|s| s.is_none()) {
                    *empty = Some(item);
                } else {
                    let prev = self.equipped_artifacts[2].replace(item);
                    if let Some(old) = prev {
                        self.backpack.push(old);
                    }
                }
            }
        }
        self.selected_backpack_idx = if self.backpack.is_empty() {
            None
        } else {
            Some(idx.min(self.backpack.len() - 1))
        };
        if let DungeonsSelectedSlot::Backpack(sel) = self.selected_slot {
            self.selected_slot = if self.backpack.is_empty() {
                DungeonsSelectedSlot::EquippedMelee
            } else {
                DungeonsSelectedSlot::Backpack(sel.min(self.backpack.len() - 1))
            };
        }
        true
    }

    /// Salvages `backpack[idx]` for Emeralds + refunds any invested Enchantment Points.
    pub fn salvage_backpack_item(&mut self, idx: usize) -> u32 {
        if idx >= self.backpack.len() {
            return 0;
        }
        let item = self.backpack.remove(idx);
        let refund_pts: u32 = item.enchantments.iter().map(|(_, t)| u32::from(*t)).sum();
        self.enchantment_points += refund_pts;
        self.emeralds += item.salvage_emeralds;
        self.emeralds_earned += item.salvage_emeralds;
        self.selected_backpack_idx = if self.backpack.is_empty() {
            None
        } else {
            Some(idx.min(self.backpack.len() - 1))
        };
        if let DungeonsSelectedSlot::Backpack(sel) = self.selected_slot {
            self.selected_slot = if self.backpack.is_empty() {
                DungeonsSelectedSlot::EquippedMelee
            } else {
                DungeonsSelectedSlot::Backpack(sel.min(self.backpack.len() - 1))
            };
        }
        item.salvage_emeralds
    }

    /// Upgrades an enchantment tier (`0 -> 1 -> 2 -> 3`) on a backpack item using 1 Enchantment Point.
    pub fn enchant_backpack_item(&mut self, item_idx: usize, ench_idx: usize) -> bool {
        if self.enchantment_points == 0 {
            return false;
        }
        let Some(item) = self.backpack.get_mut(item_idx) else {
            return false;
        };
        let Some((_, tier)) = item.enchantments.get_mut(ench_idx) else {
            return false;
        };
        if *tier >= 3 {
            return false;
        }
        *tier += 1;
        self.enchantment_points -= 1;
        true
    }

    /// Upgrades an enchantment tier on an equipped Melee, Armor, or Ranged piece.
    pub fn enchant_equipped_slot(&mut self, slot: GearSlot, ench_idx: usize) -> bool {
        if self.enchantment_points == 0 {
            return false;
        }
        let item = match slot {
            GearSlot::Melee => &mut self.equipped_melee,
            GearSlot::Armor => &mut self.equipped_armor,
            GearSlot::Ranged => &mut self.equipped_ranged,
            GearSlot::Artifact => return false,
        };
        let Some((_, tier)) = item.enchantments.get_mut(ench_idx) else {
            return false;
        };
        if *tier >= 3 {
            return false;
        }
        *tier += 1;
        self.enchantment_points -= 1;
        true
    }

    /// Purchases `shop_stock[idx]` from the Village Merchant using Emeralds.
    pub fn buy_shop_item(&mut self, idx: usize) -> bool {
        let Some(price) = self.shop_stock.get(idx).map(|i| i.price_emeralds) else {
            return false;
        };
        if self.emeralds < price {
            return false;
        }
        self.emeralds -= price;
        let item = self.shop_stock.remove(idx);
        self.backpack.push(item);
        self.loot_found += 1;
        true
    }

    /// Camp Blacksmith upgrade: costs `30` Emeralds to forge `+6 Power` and `+16%` base stat!
    pub fn upgrade_equipped_gear(&mut self, slot: GearSlot) -> bool {
        const UPGRADE_COST: u32 = 30;
        if self.emeralds < UPGRADE_COST {
            return false;
        }
        let item = match slot {
            GearSlot::Melee => &mut self.equipped_melee,
            GearSlot::Armor => &mut self.equipped_armor,
            GearSlot::Ranged => &mut self.equipped_ranged,
            GearSlot::Artifact => return false,
        };
        self.emeralds -= UPGRADE_COST;
        item.power += 6;
        item.base_stat = (item.base_stat * 1.16).round();
        if slot == GearSlot::Armor {
            let new_max = self.effective_max_hp();
            let diff = (new_max - self.max_hp).max(0.0);
            self.max_hp = new_max;
            self.hp = (self.hp + diff).min(self.max_hp);
        }
        true
    }

    /// Applies an action emitted by any Minecraft Dungeons overlay.
    pub fn apply_ui_action(&mut self, action: DungeonsUiAction) -> bool {
        match action {
            DungeonsUiAction::StartRun => {
                self.start_run();
                true
            }
            DungeonsUiAction::OpenInventory => {
                if matches!(self.phase, DungeonsPhase::TitleMenu | DungeonsPhase::HeroSelect) {
                    self.modal_return_phase = DungeonsPhase::TitleMenu;
                } else {
                    self.modal_return_phase = DungeonsPhase::Playing;
                }
                self.phase = DungeonsPhase::InventoryOpen;
                true
            }
            DungeonsUiAction::OpenHeroSelect => {
                if self.phase == DungeonsPhase::TitleMenu {
                    self.modal_return_phase = DungeonsPhase::TitleMenu;
                } else if self.phase == DungeonsPhase::Playing {
                    self.modal_return_phase = DungeonsPhase::Playing;
                }
                self.phase = DungeonsPhase::HeroSelect;
                true
            }
            DungeonsUiAction::CloseModal => {
                self.phase = match self.phase {
                    DungeonsPhase::HeroSelect
                    | DungeonsPhase::InventoryOpen
                    | DungeonsPhase::ControlsModal => self.modal_return_phase,
                    _ => DungeonsPhase::Playing,
                };
                true
            }
            DungeonsUiAction::EquipItem(idx) => self.equip_backpack_item(idx),
            DungeonsUiAction::SalvageItem(idx) => self.salvage_backpack_item(idx) > 0,
            DungeonsUiAction::EnchantItem(item_idx, ench_idx) => {
                // Sentinel `usize::MAX - 0/1/2` addresses equipped Melee/Armor/Ranged slots!
                if item_idx == usize::MAX {
                    self.enchant_equipped_slot(GearSlot::Melee, ench_idx)
                } else if item_idx == usize::MAX - 1 {
                    self.enchant_equipped_slot(GearSlot::Armor, ench_idx)
                } else if item_idx == usize::MAX - 2 {
                    self.enchant_equipped_slot(GearSlot::Ranged, ench_idx)
                } else {
                    self.enchant_backpack_item(item_idx, ench_idx)
                }
            }
            DungeonsUiAction::BuyShopItem(idx) => self.buy_shop_item(idx),
            DungeonsUiAction::UpgradeEquippedGear(slot) => self.upgrade_equipped_gear(slot),
            DungeonsUiAction::ResetRun => {
                self.reset_run();
                true
            }
            DungeonsUiAction::ToggleControls => {
                if self.phase == DungeonsPhase::ControlsModal {
                    self.phase = self.modal_return_phase;
                } else {
                    if matches!(self.phase, DungeonsPhase::TitleMenu | DungeonsPhase::HeroSelect) {
                        self.modal_return_phase = DungeonsPhase::TitleMenu;
                    } else if self.phase == DungeonsPhase::Playing {
                        self.modal_return_phase = DungeonsPhase::Playing;
                    }
                    self.phase = DungeonsPhase::ControlsModal;
                }
                true
            }
            DungeonsUiAction::ToggleMinimap => {
                self.show_minimap = !self.show_minimap;
                if self.show_minimap && self.minimap_corner == DungeonsMinimapCorner::Hidden {
                    self.minimap_corner = DungeonsMinimapCorner::BottomLeft;
                } else if !self.show_minimap {
                    self.minimap_corner = DungeonsMinimapCorner::Hidden;
                }
                true
            }
            DungeonsUiAction::CycleHero(delta) => {
                let len = DUNGEONS_HERO_SKINS.len() as isize;
                let cur = self.active_hero_index() as isize;
                let next = (cur + delta as isize).rem_euclid(len) as usize;
                if next != cur as usize {
                    self.config.hero_skin = DUNGEONS_HERO_SKINS[next].0.to_string();
                    self.hero_switch_anim = 1.0;
                    self.hero_switch_dir = if delta < 0 { -1.0 } else { 1.0 };
                }
                true
            }
            DungeonsUiAction::SelectHeroSkin(idx) => {
                if let Some((skin_id, _, _)) = DUNGEONS_HERO_SKINS.get(idx) {
                    let cur = self.active_hero_index();
                    if idx != cur {
                        self.hero_switch_anim = 1.0;
                        self.hero_switch_dir = if idx < cur { -1.0 } else { 1.0 };
                    }
                    self.config.hero_skin = (*skin_id).to_string();
                    true
                } else {
                    false
                }
            }
            DungeonsUiAction::CycleDifficulty(delta) => {
                let len = DungeonsDifficulty::ALL.len() as isize;
                let cur = DungeonsDifficulty::ALL
                    .iter()
                    .position(|d| *d == self.config.difficulty)
                    .unwrap_or(0) as isize;
                let next = (cur + delta as isize).rem_euclid(len) as usize;
                self.config.difficulty = DungeonsDifficulty::ALL[next];
                true
            }
            DungeonsUiAction::SelectInventoryCategory(cat) => {
                self.inventory_category = cat;
                true
            }
            DungeonsUiAction::SelectInventorySlot(slot) => {
                self.selected_slot = slot;
                if let DungeonsSelectedSlot::Backpack(idx) = slot {
                    self.selected_backpack_idx = Some(idx);
                }
                true
            }
            DungeonsUiAction::RotateHeroPreview(mrad) => {
                self.hero_preview_yaw =
                    (self.hero_preview_yaw + (mrad as f32) * 0.001).rem_euclid(std::f32::consts::TAU);
                true
            }
            DungeonsUiAction::CycleMinimapCorner => {
                self.minimap_corner = self.minimap_corner.next();
                self.show_minimap = self.minimap_corner != DungeonsMinimapCorner::Hidden;
                true
            }
            DungeonsUiAction::OpenUiDesigner | DungeonsUiAction::BackToEditor => false,
        }
    }

    /// Advances the entire ARPG simulation by `dt` seconds against live Horizon solid blocks.
    pub fn tick(
        &mut self,
        dt: f32,
        input: DungeonsInput,
        is_solid: impl Fn(IVec3) -> bool,
    ) -> DungeonsStepEvents {
        let mut events = DungeonsStepEvents::default();
        let dt = dt.clamp(0.0, 0.05);

        if input.zoom_delta.abs() > 1e-4 {
            self.camera_zoom = (self.camera_zoom - input.zoom_delta * 0.1).clamp(0.65, 1.55);
        }

        if input.toggle_inventory_pressed {
            self.phase = match self.phase {
                DungeonsPhase::Playing => {
                    self.modal_return_phase = DungeonsPhase::Playing;
                    DungeonsPhase::InventoryOpen
                }
                DungeonsPhase::InventoryOpen
                | DungeonsPhase::HeroSelect
                | DungeonsPhase::ControlsModal => self.modal_return_phase,
                DungeonsPhase::CampShop { .. } => DungeonsPhase::Playing,
                other => other,
            };
            return events;
        }

        if self.phase != DungeonsPhase::Playing {
            return events;
        }

        self.elapsed_s += dt;
        self.aim_world_pos = input.aim_world_pos;

        // Tick hero timers & buffs
        self.melee_cooldown = (self.melee_cooldown - dt).max(0.0);
        self.ranged_cooldown = (self.ranged_cooldown - dt).max(0.0);
        self.roll_cooldown = (self.roll_cooldown - dt).max(0.0);
        self.invuln_timer = (self.invuln_timer - dt).max(0.0);
        self.potion_cooldown = (self.potion_cooldown - dt).max(0.0);
        self.hurt_flash = (self.hurt_flash - dt * 2.8).max(0.0);
        self.screen_shake = (self.screen_shake - dt * 3.5).max(0.0);
        self.death_cap_timer = (self.death_cap_timer - dt).max(0.0);
        self.iron_hide_timer = (self.iron_hide_timer - dt).max(0.0);
        self.swift_boots_timer = (self.swift_boots_timer - dt).max(0.0);
        self.swiftfooted_timer = (self.swiftfooted_timer - dt).max(0.0);
        if self.hero_anim_timer > 0.0 {
            self.hero_anim_timer = (self.hero_anim_timer - dt).max(0.0);
            self.hero_anim_elapsed = (self.hero_anim_elapsed + dt).min(self.hero_anim_duration);
        } else {
            self.hero_anim_elapsed = 0.0;
            self.hero_anim_duration = 0.0;
        }
        for cd in &mut self.artifact_cooldowns {
            *cd = (*cd - dt).max(0.0);
        }
        if self.combo_reset_timer > 0.0 {
            self.combo_reset_timer = (self.combo_reset_timer - dt).max(0.0);
            if self.combo_reset_timer <= 0.0 {
                self.combo_step = 0;
            }
        }

        // 1. Healing Potion [E]
        if input.potion_pressed && self.potion_cooldown <= 0.0 && self.hp < self.max_hp {
            let heal = (self.max_hp * self.config.potion_heal_frac.clamp(0.15, 1.0)).round();
            self.hp = (self.hp + heal).min(self.max_hp);
            self.potion_cooldown = self.config.potion_cooldown_s.max(2.0);
            events.potion_used = true;
            self.push_floating_number(
                self.player_pos + Vec3::Y * 2.1,
                format!("+{:.0} HP", heal),
                FloatingNumberKind::Heal,
            );
        }

        // 2. Artifacts [1], [2], [3]
        for slot_idx in 0..3 {
            if input.artifact_pressed[slot_idx]
                && self.artifact_cooldowns[slot_idx] <= 0.0
                && let Some(art_kind) = self.equipped_artifacts[slot_idx]
                    .as_ref()
                    .and_then(|i| i.artifact_kind)
            {
                let cost = art_kind.soul_cost();
                if self.souls >= cost {
                    self.souls -= cost;
                    self.artifact_cooldowns[slot_idx] = art_kind.cooldown_s();
                    self.start_hero_anim(HeroAnimState::CastArtifact, 0.28);
                    events.artifact_used = Some(art_kind);
                    self.trigger_artifact(art_kind, input.aim_world_pos, &mut events);
                } else {
                    self.push_floating_number(
                        self.player_pos + Vec3::Y * 2.2,
                        "Need Souls!".into(),
                        FloatingNumberKind::Soul,
                    );
                }
            }
        }

        // 3. Dodge Roll [Space]
        if input.roll_pressed && self.roll_cooldown <= 0.0 && self.roll_timer <= 0.0 {
            let mut dir = Vec3::new(input.move_wasd.x, 0.0, input.move_wasd.y);
            if dir.length_squared() < 1e-4
                && let Some(aim) = input.aim_world_pos
            {
                dir = Vec3::new(aim.x - self.player_pos.x, 0.0, aim.z - self.player_pos.z);
            }
            if dir.length_squared() < 1e-4 {
                let yr = self.player_yaw_deg.to_radians();
                dir = Vec3::new(-yr.sin(), 0.0, yr.cos());
            }
            self.roll_dir = dir.normalize_or(Vec3::Z);
            self.player_yaw_deg = (-self.roll_dir.x).atan2(self.roll_dir.z).to_degrees();
            self.roll_timer = 0.30;
            self.invuln_timer = self.invuln_timer.max(0.38);
            self.roll_cooldown = self.config.roll_cooldown_s.max(0.5);
            self.click_move_target = None;
            self.start_hero_anim(HeroAnimState::DodgeRoll, 0.30);
            let sf_tier = self.equipped_armor.enchantment_tier(EnchantmentKind::Swiftfooted);
            if sf_tier > 0 {
                self.swiftfooted_timer = 1.4 + f32::from(sf_tier) * 0.8;
            }
            events.roll_dashed = true;
        }

        // 4. Movement: Roll OR WASD OR Click-to-Move with smooth accel/decel, shortest-arc turn & lunge
        if let Some(target) = input.click_move_target {
            self.click_move_target = Some(target);
        }
        let mut desired_vel = Vec3::ZERO;
        let is_rolling = self.roll_timer > 0.0;
        if is_rolling {
            self.roll_timer = (self.roll_timer - dt).max(0.0);
            desired_vel = self.roll_dir * self.config.roll_speed.clamp(6.0, 26.0);
            self.player_vel = desired_vel;
        } else {
            let speed = self.effective_move_speed();
            let turn_alpha = 1.0 - (-15.0 * dt).exp();
            if input.move_wasd.length_squared() > 0.01 {
                self.click_move_target = None;
                let dir = Vec3::new(input.move_wasd.x, 0.0, input.move_wasd.y).normalize_or(Vec3::Z);
                desired_vel = dir * speed;
                let target_yaw = (-dir.x).atan2(dir.z).to_degrees();
                self.player_yaw_deg = lerp_angle_deg(self.player_yaw_deg, target_yaw, turn_alpha);
            } else if let Some(target) = self.click_move_target {
                let to = Vec3::new(target.x - self.player_pos.x, 0.0, target.z - self.player_pos.z);
                let dist = to.length();
                if dist <= 0.35 {
                    self.click_move_target = None;
                } else {
                    let dir = to / dist;
                    desired_vel = dir * speed;
                    let target_yaw = (-dir.x).atan2(dir.z).to_degrees();
                    self.player_yaw_deg =
                        lerp_angle_deg(self.player_yaw_deg, target_yaw, turn_alpha);
                }
            }
            let k = if desired_vel.length_squared() > 1e-4 { 22.0 } else { 20.0 };
            let vel_alpha = 1.0 - (-k * dt).exp();
            self.player_vel = self.player_vel.lerp(desired_vel, vel_alpha);
            if desired_vel.length_squared() <= 1e-4 && self.player_vel.length_squared() < 0.0025 {
                self.player_vel = Vec3::ZERO;
            }
        }

        // Decay forward melee lunge smoothly and combine with movement velocity
        if self.hero_lunge_vel.length_squared() > 0.0025 {
            self.hero_lunge_vel *= (-14.0 * dt).exp();
        } else {
            self.hero_lunge_vel = Vec3::ZERO;
        }
        let total_vel = self.player_vel + self.hero_lunge_vel;
        if total_vel.length_squared() > 1e-4 {
            self.move_actor_with_collision(total_vel * dt, &is_solid);
            if self.hero_anim_timer <= 0.0 {
                self.hero_anim = if self.player_vel.length_squared() > 0.16 {
                    HeroAnimState::Run
                } else {
                    HeroAnimState::Idle
                };
            }
        } else if self.hero_anim_timer <= 0.0 {
            self.hero_anim = HeroAnimState::Idle;
        }

        // Smooth vertical step-up elevation so 1-block climbs glide cleanly
        let y_alpha = 1.0 - (-16.0 * dt).exp();
        self.player_visual_y += (self.player_pos.y - self.player_visual_y) * y_alpha;
        self.visual_y_ticked = true;

        // 5. Interact [F] with Camp NPCs or Treasure Chests
        self.update_nearby_prompt_and_interact(input.interact_pressed, &mut events);

        // 6. Melee 3-Hit Combo [LMB / J]
        if (input.melee_pressed || input.melee_held) && self.melee_cooldown <= 0.0 && self.roll_timer <= 0.0 {
            self.perform_melee_attack(input.aim_world_pos, &mut events);
        }

        // 7. Ranged Bow Shot [RMB / K]
        if input.ranged_pressed && self.ranged_cooldown <= 0.0 && self.arrows > 0 && self.roll_timer <= 0.0 {
            self.perform_ranged_attack(input.aim_world_pos, &mut events);
        }

        // 8. Check Boss Arena entry (seal Boss Gate behind hero when stepping past z=76)
        let rel_z = self.player_pos.z - self.origin.z as f32;
        if !self.boss_engaged && !self.boss_defeated && rel_z >= 76.5 {
            self.boss_engaged = true;
            if let Some(gate) = self.gates.iter_mut().find(|g| g.id == 2 && g.open) {
                gate.open = false;
                for &cell in &gate.blocks {
                    events.block_edits.push((cell, gate.seal_block.clone()));
                }
            }
            self.push_floating_number(
                self.player_pos + Vec3::Y * 2.4,
                "BOSS ENCOUNTER!".into(),
                FloatingNumberKind::Status,
            );
        }

        // 9. Tick Chests, Enemies AI, Telegraphs, Projectiles, Slash Arcs, Click Markers, Sparks, Loot & Numbers
        self.tick_chests(dt, &mut events);
        self.tick_enemies(dt, &is_solid, &mut events);
        self.tick_telegraphs(dt, &mut events);
        self.tick_projectiles(dt, &is_solid, &mut events);
        self.tick_slash_arcs(dt);
        self.tick_click_markers(dt);
        self.tick_impact_sparks(dt);
        self.tick_loot_drops(dt, &mut events);
        self.tick_floating_numbers(dt);

        if let Some(tid) = self.active_target_enemy_id {
            let valid = self
                .enemies
                .iter()
                .any(|e| e.id == tid && e.alive && e.pos.distance(self.player_pos) <= 28.0);
            if !valid {
                self.active_target_enemy_id = None;
            }
        }

        // 10. Check Ambush Gate #1 clear condition (all Zone 2 enemies defeated)
        if !self.ambush1_cleared {
            let zone2_alive = self.enemies.iter().any(|e| e.alive && e.zone == 2);
            if !zone2_alive {
                self.ambush1_cleared = true;
                if let Some(gate) = self.gates.iter_mut().find(|g| g.id == 1 && !g.open) {
                    gate.open = true;
                    for &cell in &gate.blocks {
                        events.block_edits.push((cell, "minecraft:air".to_string()));
                    }
                    events.gate_opened = true;
                    self.push_floating_number(
                        self.player_pos + Vec3::Y * 2.4,
                        "AMBUSH GATE OPENED!".into(),
                        FloatingNumberKind::Status,
                    );
                }
            }
        }

        events
    }

    fn move_actor_with_collision(&mut self, delta: Vec3, is_solid: &impl Fn(IVec3) -> bool) {
        let radius = 0.36;
        let flat = Vec3::new(delta.x, 0.0, delta.z);
        let dist = flat.length();
        let steps = if dist > 0.22 {
            (dist / 0.22).ceil() as usize
        } else {
            1
        };
        let step = flat / (steps as f32);

        for _ in 0..steps {
            // Move X then Z with automatic 1-block step-up
            if step.x.abs() > 1e-6 {
                let next_x = Vec3::new(self.player_pos.x + step.x, self.player_pos.y, self.player_pos.z);
                if !self.collides_at(next_x, radius, is_solid) {
                    self.player_pos.x = next_x.x;
                } else {
                    let step_up = Vec3::new(next_x.x, next_x.y + 1.0, next_x.z);
                    if !self.collides_at(step_up, radius, is_solid) {
                        self.player_pos = step_up;
                    }
                }
            }

            if step.z.abs() > 1e-6 {
                let next_z = Vec3::new(self.player_pos.x, self.player_pos.y, self.player_pos.z + step.z);
                if !self.collides_at(next_z, radius, is_solid) {
                    self.player_pos.z = next_z.z;
                } else {
                    let step_up = Vec3::new(next_z.x, next_z.y + 1.0, next_z.z);
                    if !self.collides_at(step_up, radius, is_solid) {
                        self.player_pos = step_up;
                    }
                }
            }
        }

        // Gentle gravity / step-down onto floor
        let feet_cell = IVec3::new(
            self.player_pos.x.floor() as i32,
            (self.player_pos.y - 0.1).floor() as i32,
            self.player_pos.z.floor() as i32,
        );
        if !is_solid(feet_cell) && self.player_pos.y > self.origin.y as f32 {
            self.player_pos.y = (self.player_pos.y - 0.25).max(self.origin.y as f32);
        }

        // Keep hero inside the authored dungeon corridor bounds
        let ox = self.origin.x as f32;
        let oz = self.origin.z as f32;
        self.player_pos.x = self.player_pos.x.clamp(ox - 16.5, ox + 16.5);
        self.player_pos.z = self.player_pos.z.clamp(oz + 1.0, oz + 101.5);
    }

    fn collides_at(&self, pos: Vec3, radius: f32, is_solid: &impl Fn(IVec3) -> bool) -> bool {
        self.collides_volume_at(pos, radius, 1, is_solid)
    }

    fn collides_volume_at(
        &self,
        pos: Vec3,
        radius: f32,
        height_blocks: i32,
        is_solid: &impl Fn(IVec3) -> bool,
    ) -> bool {
        let ox = self.origin.x as f32;
        // 1. Closed Ambush/Boss gates act as solid barriers across the corridor opening
        for gate in &self.gates {
            if !gate.open {
                let gz = gate.z_coord as f32 + 0.5;
                if (pos.x - ox).abs() < 5.5 && (pos.z - gz).abs() < radius + 0.55 {
                    return true;
                }
            }
        }
        // 2. Solid treasure chest footprints prevent Hero and enemies from clipping through chests
        for chest in &self.chests {
            if (pos.x - chest.pos.x).abs() < radius + 0.42
                && (pos.z - chest.pos.z).abs() < radius + 0.42
            {
                return true;
            }
        }
        // 3. Full 3x3 (or 5x5 for wide bosses > 0.9 radius) voxel grid across 0..=height_blocks
        let foot_y = pos.y.floor() as i32;
        let h_max = height_blocks.max(0);
        if radius > 0.9 {
            let samples = [-radius, -radius * 0.5, 0.0, radius * 0.5, radius];
            for dy in 0..=h_max {
                for sx in samples {
                    for sz in samples {
                        let c = IVec3::new(
                            (pos.x + sx).floor() as i32,
                            foot_y + dy,
                            (pos.z + sz).floor() as i32,
                        );
                        if is_solid(c) {
                            return true;
                        }
                    }
                }
            }
        } else {
            let samples = [-radius, 0.0, radius];
            for dy in 0..=h_max {
                for sx in samples {
                    for sz in samples {
                        let c = IVec3::new(
                            (pos.x + sx).floor() as i32,
                            foot_y + dy,
                            (pos.z + sz).floor() as i32,
                        );
                        if is_solid(c) {
                            return true;
                        }
                    }
                }
            }
        }
        false
    }

    fn move_enemy_with_collision(
        &self,
        start: Vec3,
        delta: Vec3,
        radius: f32,
        height_blocks: i32,
        is_solid: &impl Fn(IVec3) -> bool,
    ) -> Vec3 {
        let ox = self.origin.x as f32;
        let oz = self.origin.z as f32;
        let min_x = ox - 16.2;
        let max_x = ox + 16.2;
        let min_z = oz + 1.2;
        let max_z = oz + 101.2;

        let flat_delta = Vec3::new(delta.x, 0.0, delta.z);
        let dist = flat_delta.length();
        if dist <= 1e-6 {
            return start;
        }

        let is_blocked = |candidate: Vec3| -> bool {
            if candidate.x < min_x
                || candidate.x > max_x
                || candidate.z < min_z
                || candidate.z > max_z
            {
                return true;
            }
            // Keep mobs strictly on their own side of any closed Ambush/Boss gate
            for gate in &self.gates {
                if !gate.open {
                    let gz = gate.z_coord as f32 + 0.5;
                    let pad = radius + 0.55;
                    if start.z < gz && candidate.z > gz - pad {
                        return true;
                    }
                    if start.z > gz && candidate.z < gz + pad {
                        return true;
                    }
                }
            }
            self.collides_volume_at(candidate, radius, height_blocks, is_solid)
        };

        let steps = if dist > 0.22 {
            (dist / 0.22).ceil() as usize
        } else {
            1
        };
        let step = flat_delta / (steps as f32);
        let mut pos = start;

        for _ in 0..steps {
            let mut moved_x = false;
            let mut moved_z = false;

            if step.x.abs() > 1e-6 {
                let cand_x = Vec3::new(pos.x + step.x, pos.y, pos.z);
                if !is_blocked(cand_x) {
                    pos.x = cand_x.x;
                    moved_x = true;
                }
            }
            if step.z.abs() > 1e-6 {
                let cand_z = Vec3::new(pos.x, pos.y, pos.z + step.z);
                if !is_blocked(cand_z) {
                    pos.z = cand_z.z;
                    moved_z = true;
                }
            }

            // If both X and Z were blocked, try a subtle perpendicular slide nudge so mobs
            // route smoothly around trees, stone walls, and ruins pillars instead of snagging.
            if !moved_x && !moved_z {
                let step_len = step.length();
                if step_len > 1e-5 {
                    let dir = step / step_len;
                    let perp = Vec3::new(-dir.z, 0.0, dir.x) * (step_len * 0.65);
                    let cand_a = Vec3::new(pos.x + perp.x, pos.y, pos.z + perp.z);
                    let cand_b = Vec3::new(pos.x - perp.x, pos.y, pos.z - perp.z);
                    if !is_blocked(cand_a) {
                        pos.x = cand_a.x;
                        pos.z = cand_a.z;
                    } else if !is_blocked(cand_b) {
                        pos.x = cand_b.x;
                        pos.z = cand_b.z;
                    } else {
                        break;
                    }
                }
            }
        }

        pos.x = pos.x.clamp(min_x, max_x);
        pos.z = pos.z.clamp(min_z, max_z);
        pos
    }

    fn update_nearby_prompt_and_interact(
        &mut self,
        interact_pressed: bool,
        events: &mut DungeonsStepEvents,
    ) {
        self.nearby_prompt = None;

        // Check Camp NPCs
        let mut closest_npc: Option<(DungeonsNpcKind, f32)> = None;
        for npc in &self.npcs {
            let d = npc.pos.distance(self.player_pos);
            if d <= 3.1 && closest_npc.is_none_or(|(_, best)| d < best) {
                closest_npc = Some((npc.kind, d));
            }
        }
        if let Some((kind, _)) = closest_npc {
            self.nearby_prompt = Some(kind.prompt_label().to_string());
            if interact_pressed {
                self.phase = DungeonsPhase::CampShop {
                    vendor: kind.vendor_kind(),
                };
                events.npc_interacted = Some(kind);
                return;
            }
        }

        // Check Treasure Chests
        let mut chest_to_open: Option<usize> = None;
        for (i, chest) in self.chests.iter().enumerate() {
            if chest.opened || chest.opening {
                continue;
            }
            let d = chest.pos.distance(self.player_pos);
            if d <= 3.0 {
                if chest.locked_until_boss && !self.boss_defeated {
                    self.nearby_prompt = Some("Locked - Defeat the Redstone Golem first!".into());
                } else {
                    self.nearby_prompt = Some(format!("[F] Open {}", chest.kind.label()));
                    if interact_pressed {
                        chest_to_open = Some(i);
                    }
                }
                break;
            }
        }

        if let Some(idx) = chest_to_open {
            let c = &mut self.chests[idx];
            c.opening = true;
            c.open_anim_s = 0.0;
            c.loot_waves_spawned = 0;
            c.victory_timer_s = 0.0;
            self.chests_opened += 1;
            events.chest_opened = true;
            self.screen_shake = self.screen_shake.max(0.18);
        }
    }

    fn tick_chests(&mut self, dt: f32, _events: &mut DungeonsStepEvents) {
        let mut trigger_victory = false;
        for idx in 0..self.chests.len() {
            let active = self.chests[idx].opening
                || (self.chests[idx].opened && self.chests[idx].open_anim_s < 1.25);
            if !active {
                continue;
            }
            self.chests[idx].open_anim_s += dt;
            let anim_s = self.chests[idx].open_anim_s;
            let waves = self.chests[idx].loot_waves_spawned;
            let pos = self.chests[idx].pos;
            let kind = self.chests[idx].kind;
            let yaw_rad = self.chests[idx].yaw_deg.to_radians();
            let front = Vec3::new(-yaw_rad.sin(), 0.0, yaw_rad.cos()).normalize_or(Vec3::NEG_Z);
            let side = Vec3::new(front.z, 0.0, -front.x);

            let (emeralds, arrows, gear_rarity_floor) = match kind {
                DungeonsChestKind::Wooden => (24u32, 12u32, ItemRarity::Common),
                DungeonsChestKind::FancyGold => (48u32, 16u32, ItemRarity::Rare),
                DungeonsChestKind::ObsidianBoss => (120u32, 24u32, ItemRarity::Unique),
            };

            // Wave 1 (0.24s): Emeralds spraying high out of the opening chest mouth
            if waves == 0 && anim_s >= 0.24 {
                self.chests[idx].loot_waves_spawned = 1;
                self.screen_shake = self.screen_shake.max(0.16);
                let chunk = (emeralds / 5).max(3);
                for i in 0..3 {
                    let spread = (i as f32 - 1.0) * 1.15 + (self.next_rand_f32() - 0.5) * 0.45;
                    let fwd = 1.65 + self.next_rand_f32() * 0.85;
                    let horiz = front * fwd + side * spread;
                    let vy = 6.6 + self.next_rand_f32() * 1.0;
                    self.spawn_loot_drop_with_delay(
                        pos + Vec3::Y * 0.88,
                        Vec3::new(horiz.x, vy, horiz.z),
                        DungeonsLootKind::Emeralds(chunk),
                        ItemRarity::Rare,
                        0.58,
                    );
                }
            }

            // Wave 2 (0.36s): Arrows + second arc of Emeralds spraying opposite side
            if self.chests[idx].loot_waves_spawned == 1 && anim_s >= 0.36 {
                self.chests[idx].loot_waves_spawned = 2;
                let rem_em = (emeralds / 5).max(3);
                for sign in [-1.0_f32, 1.0_f32] {
                    let horiz = front * (1.2 + self.next_rand_f32() * 0.6)
                        + side * (sign * (1.45 + self.next_rand_f32() * 0.55));
                    let vy = 6.8 + self.next_rand_f32() * 1.0;
                    self.spawn_loot_drop_with_delay(
                        pos + Vec3::Y * 0.88,
                        Vec3::new(horiz.x, vy, horiz.z),
                        DungeonsLootKind::Emeralds(rem_em),
                        ItemRarity::Rare,
                        0.58,
                    );
                }
                let arrow_horiz = front * 1.5 - side * (0.9 + self.next_rand_f32() * 0.6);
                let arrow_vy = 6.9 + self.next_rand_f32() * 0.9;
                self.spawn_loot_drop_with_delay(
                    pos + Vec3::Y * 0.88,
                    Vec3::new(arrow_horiz.x, arrow_vy, arrow_horiz.z),
                    DungeonsLootKind::Arrows(arrows),
                    ItemRarity::Common,
                    0.58,
                );
            }

            // Wave 3 (0.48s): Glowing Rare/Unique Gear relic shooting high out of the open mouth
            if self.chests[idx].loot_waves_spawned == 2 && anim_s >= 0.48 {
                self.chests[idx].loot_waves_spawned = 3;
                self.chests[idx].opened = true;
                self.chests[idx].opening = false;
                let gear = self.roll_gear_drop(gear_rarity_floor);
                let gear_rarity = gear.rarity;
                let horiz = front * 1.75 + side * ((self.next_rand_f32() - 0.5) * 0.7);
                self.spawn_loot_drop_with_delay(
                    pos + Vec3::Y * 0.92,
                    Vec3::new(horiz.x, 8.2, horiz.z),
                    DungeonsLootKind::GearItem(Box::new(gear)),
                    gear_rarity,
                    0.65,
                );
                self.push_floating_number(
                    pos + Vec3::Y * 1.9,
                    if kind == DungeonsChestKind::ObsidianBoss {
                        "UNIQUE VICTORY RELIC!".into()
                    } else {
                        "TREASURE UNLOCKED!".into()
                    },
                    FloatingNumberKind::Crit,
                );
            }

            // Delay Obsidian Boss Victory until the full lid swing & unique loot fountain erupt
            if kind == DungeonsChestKind::ObsidianBoss && self.chests[idx].loot_waves_spawned >= 3 {
                self.chests[idx].victory_timer_s += dt;
                if anim_s >= 1.15 && self.phase == DungeonsPhase::Playing {
                    trigger_victory = true;
                }
            }
        }

        if trigger_victory {
            self.phase = DungeonsPhase::Victory;
        }
    }

    fn perform_melee_attack(&mut self, aim: Option<Vec3>, events: &mut DungeonsStepEvents) {
        if let Some(target) = aim {
            let to = Vec3::new(target.x - self.player_pos.x, 0.0, target.z - self.player_pos.z);
            if to.length_squared() > 1e-4 {
                self.player_yaw_deg = (-to.x).atan2(to.z).to_degrees();
            }
        }
        self.combo_step = (self.combo_step % 3) + 1;
        self.combo_reset_timer = 1.05;
        let atk_speed = self.effective_attack_speed();
        let base_cd = if self.combo_step == 3 { 0.44 } else { 0.30 };
        self.melee_cooldown = base_cd / atk_speed;
        let anim = match self.combo_step {
            1 => HeroAnimState::MeleeCombo1,
            2 => HeroAnimState::MeleeCombo2,
            _ => HeroAnimState::MeleeCombo3Spin,
        };
        let anim_dur = if self.combo_step == 3 { 0.34 } else { 0.25 } / atk_speed.sqrt().max(1.0);
        self.start_hero_anim(anim, anim_dur);
        events.melee_swing = self.combo_step;

        let swirling_tier = self.equipped_melee.enchantment_tier(EnchantmentKind::Swirling);
        let is_spin = self.combo_step == 3;
        let swirling_active = is_spin && swirling_tier > 0;
        let radius = if swirling_active {
            4.2
        } else if is_spin {
            3.35
        } else {
            2.95
        };
        let arc_deg = if swirling_active || is_spin { 360.0 } else { 135.0 };

        self.slash_arcs.push(DungeonsSlashArc {
            center: self.player_pos + Vec3::Y * 1.0,
            yaw_deg: self.player_yaw_deg,
            combo_step: self.combo_step,
            radius,
            arc_deg,
            elapsed_s: 0.0,
            duration_s: 0.22,
            swirling: swirling_active,
        });

        let yr = self.player_yaw_deg.to_radians();
        let forward = Vec3::new(-yr.sin(), 0.0, yr.cos()).normalize_or(Vec3::Z);
        let lunge_speed = if self.combo_step == 3 { 5.2 } else { 3.2 };
        self.hero_lunge_vel = forward * lunge_speed;
        let combo_mult = match self.combo_step {
            1 => 1.0,
            2 => 1.15,
            _ => 1.48 + 0.15 * f32::from(swirling_tier),
        };
        let base_dmg = self.effective_melee_damage() * combo_mult;

        let crit_tier = self.equipped_melee.enchantment_tier(EnchantmentKind::CriticalHit);
        let crit_chance = 0.10 + if crit_tier > 0 { 0.04 + 0.08 * f32::from(crit_tier) } else { 0.0 };

        let mut hit_ids: Vec<(usize, Vec3)> = Vec::new();
        for (i, enemy) in self.enemies.iter().enumerate() {
            if !enemy.alive {
                continue;
            }
            let to = Vec3::new(enemy.pos.x - self.player_pos.x, 0.0, enemy.pos.z - self.player_pos.z);
            let dist = to.length();
            if dist > radius + enemy.kind.radius() {
                continue;
            }
            if arc_deg < 359.0 && dist > 0.3 {
                let cos_ang = forward.dot(to / dist);
                if cos_ang < (arc_deg * 0.5).to_radians().cos() {
                    continue;
                }
            }
            let kb_dir = if dist > 0.05 { to / dist } else { forward };
            hit_ids.push((i, kb_dir));
        }

        for (idx, kb_dir) in hit_ids {
            let is_crit = self.next_rand_f32() < crit_chance;
            let dmg = if is_crit { base_dmg * 2.2 } else { base_dmg };
            let kb = if is_spin { 5.2 } else { 3.0 };
            self.damage_enemy(idx, dmg, is_crit, kb_dir * kb, events);
        }
    }

    fn perform_ranged_attack(&mut self, aim: Option<Vec3>, events: &mut DungeonsStepEvents) {
        let mut dir = if let Some(target) = aim {
            Vec3::new(target.x - self.player_pos.x, 0.0, target.z - self.player_pos.z)
        } else {
            let yr = self.player_yaw_deg.to_radians();
            Vec3::new(-yr.sin(), 0.0, yr.cos())
        };
        if dir.length_squared() < 1e-4 {
            dir = Vec3::Z;
        }
        dir = dir.normalize();
        self.player_yaw_deg = (-dir.x).atan2(dir.z).to_degrees();
        self.arrows = self.arrows.saturating_sub(1);
        self.ranged_cooldown = 0.36 / self.effective_attack_speed();
        self.start_hero_anim(HeroAnimState::BowShoot, 0.24);
        events.bow_fired = true;

        let crit_tier = self.equipped_ranged.enchantment_tier(EnchantmentKind::CriticalHit);
        let crit_chance = 0.12 + 0.08 * f32::from(crit_tier);
        let is_crit = self.next_rand_f32() < crit_chance;
        let dmg = self.effective_ranged_damage() * if is_crit { 2.0 } else { 1.0 };
        let id = self.alloc_id();
        self.projectiles.push(DungeonsProjectile {
            id,
            from_player: true,
            pos: self.player_pos + Vec3::Y * 1.15 + dir * 0.6,
            vel: dir * 24.0,
            damage: dmg,
            radius: 0.42,
            life_s: 1.6,
            is_crit,
            piercing: self.equipped_ranged.rarity == ItemRarity::Unique,
        });
    }

    fn trigger_artifact(
        &mut self,
        kind: ArtifactKind,
        aim_world_pos: Option<Vec3>,
        events: &mut DungeonsStepEvents,
    ) {
        match kind {
            ArtifactKind::DeathCapMushroom => {
                self.death_cap_timer = 7.0;
                self.push_floating_number(
                    self.player_pos + Vec3::Y * 2.2,
                    "FRENZY!".into(),
                    FloatingNumberKind::Status,
                );
            }
            ArtifactKind::LightningRod => {
                let target = aim_world_pos.unwrap_or_else(|| {
                    // Auto-target nearest living enemy within 16 blocks if no cursor aim
                    self.enemies
                        .iter()
                        .filter(|e| e.alive)
                        .min_by(|a, b| {
                            a.pos
                                .distance_squared(self.player_pos)
                                .total_cmp(&b.pos.distance_squared(self.player_pos))
                        })
                        .filter(|e| e.pos.distance(self.player_pos) <= 18.0)
                        .map(|e| e.pos)
                        .unwrap_or_else(|| {
                            let yr = self.player_yaw_deg.to_radians();
                            self.player_pos + Vec3::new(-yr.sin(), 0.0, yr.cos()) * 6.0
                        })
                });
                let dmg = 72.0 + (self.power_level() as f32) * 1.8;
                let id = self.alloc_id();
                self.telegraphs.push(DungeonsTelegraph {
                    id,
                    kind: DungeonsTelegraphKind::LightningBolt,
                    center: target,
                    radius: 3.4,
                    elapsed_s: 0.0,
                    duration_s: 0.45,
                    triggered: true,
                    damage: dmg,
                    from_player: true,
                });
                self.screen_shake = self.screen_shake.max(0.42);
                let hits: Vec<usize> = self
                    .enemies
                    .iter()
                    .enumerate()
                    .filter(|(_, e)| e.alive && e.pos.distance(target) <= 3.4 + e.kind.radius())
                    .map(|(i, _)| i)
                    .collect();
                for idx in hits {
                    self.damage_enemy(idx, dmg, true, Vec3::ZERO, events);
                }
            }
            ArtifactKind::ShockPowder => {
                let id = self.alloc_id();
                self.telegraphs.push(DungeonsTelegraph {
                    id,
                    kind: DungeonsTelegraphKind::ShockwaveRing,
                    center: self.player_pos,
                    radius: 6.2,
                    elapsed_s: 0.0,
                    duration_s: 0.55,
                    triggered: true,
                    damage: 12.0,
                    from_player: true,
                });
                let mut stunned = Vec::new();
                for (i, enemy) in self.enemies.iter_mut().enumerate() {
                    if enemy.alive && enemy.pos.distance(self.player_pos) <= 6.2 + enemy.kind.radius() {
                        enemy.stun_timer = enemy.stun_timer.max(3.2);
                        enemy.fuse_timer = 0.0;
                        stunned.push((i, enemy.pos));
                    }
                }
                for (idx, pos) in stunned {
                    self.push_floating_number(
                        pos + Vec3::Y * 2.1,
                        "STUNNED!".into(),
                        FloatingNumberKind::Status,
                    );
                    self.damage_enemy(idx, 12.0, false, Vec3::ZERO, events);
                }
            }
            ArtifactKind::Harvester => {
                let dmg = 95.0 + (self.power_level() as f32) * 2.0;
                let id = self.alloc_id();
                self.telegraphs.push(DungeonsTelegraph {
                    id,
                    kind: DungeonsTelegraphKind::HarvesterBlast,
                    center: self.player_pos,
                    radius: 6.5,
                    elapsed_s: 0.0,
                    duration_s: 0.50,
                    triggered: true,
                    damage: dmg,
                    from_player: true,
                });
                self.screen_shake = self.screen_shake.max(0.5);
                let hits: Vec<(usize, Vec3)> = self
                    .enemies
                    .iter()
                    .enumerate()
                    .filter(|(_, e)| e.alive && e.pos.distance(self.player_pos) <= 6.5 + e.kind.radius())
                    .map(|(i, e)| (i, (e.pos - self.player_pos).normalize_or(Vec3::Z)))
                    .collect();
                for (idx, dir) in hits {
                    self.damage_enemy(idx, dmg, true, dir * 6.0, events);
                }
            }
            ArtifactKind::BootsOfSwiftness => {
                self.swift_boots_timer = 3.5;
                self.push_floating_number(
                    self.player_pos + Vec3::Y * 2.1,
                    "SWIFT!".into(),
                    FloatingNumberKind::Status,
                );
            }
            ArtifactKind::IronHideAmulet => {
                self.iron_hide_timer = 7.0;
                self.push_floating_number(
                    self.player_pos + Vec3::Y * 2.1,
                    "IRON HIDE!".into(),
                    FloatingNumberKind::Status,
                );
            }
        }
    }

    fn damage_enemy(
        &mut self,
        idx: usize,
        dmg: f32,
        is_crit: bool,
        knockback: Vec3,
        events: &mut DungeonsStepEvents,
    ) {
        let Some(enemy) = self.enemies.get_mut(idx) else {
            return;
        };
        if !enemy.alive {
            return;
        }
        let dmg = dmg.max(1.0);
        enemy.hp = (enemy.hp - dmg).max(0.0);
        enemy.hurt_flash = 1.0;
        enemy.hit_flash_timer = 0.22;
        let kb_resist = if enemy.kind.is_boss() { 0.1 } else { 1.0 };
        enemy.vel += knockback * kb_resist;
        let enemy_id = enemy.id;
        let enemy_enchanted = enemy.enchanted;
        let pos = enemy.pos;
        let kind = enemy.kind;
        let killed = enemy.hp <= 0.0;
        if killed {
            enemy.alive = false;
        }
        self.active_target_enemy_id = if killed { None } else { Some(enemy_id) };

        // Emit 1-2 juicy torso impact spark bursts
        let spark_count = if is_crit { 2 } else { 1 };
        let spark_rgb = if is_crit {
            [1.0, 0.84, 0.22]
        } else if enemy_enchanted {
            [0.78, 0.45, 1.0]
        } else {
            [0.98, 0.94, 0.84]
        };
        let base_dir = if knockback.length_squared() > 1e-4 {
            knockback.normalize()
        } else {
            (pos - self.player_pos).normalize_or(Vec3::Z)
        };
        for _ in 0..spark_count {
            let sid = self.alloc_id();
            let jitter = Vec3::new(
                (self.next_rand_f32() - 0.5) * 1.4,
                0.45 + self.next_rand_f32() * 0.75,
                (self.next_rand_f32() - 0.5) * 1.4,
            );
            let dir = (base_dir * 2.2 + jitter).normalize_or(Vec3::Y) * if is_crit { 4.2 } else { 3.0 };
            if self.impact_sparks.len() >= 32 {
                self.impact_sparks.remove(0);
            }
            self.impact_sparks.push(DungeonsImpactSpark {
                id: sid,
                pos: pos + Vec3::Y * 1.1,
                dir,
                rgb: spark_rgb,
                elapsed_s: 0.0,
                duration_s: if is_crit { 0.36 } else { 0.26 },
                is_crit,
            });
        }
        events.enemy_hit = true;
        if is_crit {
            events.crit_hit = true;
        }
        self.push_floating_number(
            pos + Vec3::Y * (kind.height() + 0.25),
            if is_crit {
                format!("{:.0}!", dmg)
            } else {
                format!("{:.0}", dmg)
            },
            if is_crit {
                FloatingNumberKind::Crit
            } else {
                FloatingNumberKind::Damage
            },
        );

        if killed {
            events.enemy_killed = true;
            self.enemies_slain += 1;

            // Leeching enchantment heal on kill
            let leech_tier = self.equipped_melee.enchantment_tier(EnchantmentKind::Leeching);
            if leech_tier > 0 {
                let frac = match leech_tier {
                    1 => 0.06,
                    2 => 0.10,
                    _ => 0.15,
                };
                let heal = (self.max_hp * frac).round();
                self.hp = (self.hp + heal).min(self.max_hp);
                self.push_floating_number(
                    self.player_pos + Vec3::Y * 2.0,
                    format!("+{:.0}", heal),
                    FloatingNumberKind::Heal,
                );
            }

            // XP & Level-Up
            let xp_gain = match kind {
                DungeonsEnemyKind::BossRedstoneGolem => 240,
                DungeonsEnemyKind::EnchantedVindicator => 65,
                DungeonsEnemyKind::Vindicator | DungeonsEnemyKind::Creeper => 32,
                _ => 22,
            };
            self.grant_xp(xp_gain, events);

            // Spawn Loot & Soul Orbs
            self.spawn_enemy_drops(pos, kind);

            if kind.is_boss() {
                self.boss_defeated = true;
                self.bosses_defeated += 1;
                events.boss_defeated = true;
                // Re-open Boss Arena Gate on victory
                if let Some(gate) = self.gates.iter_mut().find(|g| g.id == 2 && !g.open) {
                    gate.open = true;
                    for &cell in &gate.blocks {
                        events.block_edits.push((cell, "minecraft:air".to_string()));
                    }
                    events.gate_opened = true;
                }
                self.push_floating_number(
                    pos + Vec3::Y * 3.4,
                    "REDSTONE GOLEM VANQUISHED!".into(),
                    FloatingNumberKind::Crit,
                );
            }
        }
    }

    fn grant_xp(&mut self, amount: u32, events: &mut DungeonsStepEvents) {
        self.xp += amount;
        while self.xp >= self.xp_to_next {
            self.xp -= self.xp_to_next;
            self.level += 1;
            self.xp_to_next = (self.xp_to_next as f32 * 1.25).round() as u32;
            self.enchantment_points += 1;
            self.max_hp = self.effective_max_hp();
            self.hp = self.max_hp;
            events.level_up = true;
            self.push_floating_number(
                self.player_pos + Vec3::Y * 2.5,
                format!("LEVEL {}!", self.level),
                FloatingNumberKind::Crit,
            );
        }
    }

    fn spawn_enemy_drops(&mut self, pos: Vec3, kind: DungeonsEnemyKind) {
        let drop_mult = self.config.drop_rate_mult.clamp(0.25, 4.0);
        // Soul Orb
        let souls = if kind.is_boss() { 45 } else if kind.is_enchanted() { 18 } else { 10 };
        let sx = (self.next_rand_f32() - 0.5) * 3.0;
        let sz = (self.next_rand_f32() - 0.5) * 3.0;
        self.spawn_loot_drop(
            pos + Vec3::Y * 0.8,
            Vec3::new(sx, 4.2, sz),
            DungeonsLootKind::SoulOrb(souls),
            ItemRarity::Common,
        );
        // Emeralds
        let em = if kind.is_boss() { 80 } else if kind.is_enchanted() { 20 } else { 8 };
        let ex = (self.next_rand_f32() - 0.5) * 3.5;
        let ez = (self.next_rand_f32() - 0.5) * 3.5;
        self.spawn_loot_drop(
            pos + Vec3::Y * 0.8,
            Vec3::new(ex, 4.6, ez),
            DungeonsLootKind::Emeralds(em),
            ItemRarity::Rare,
        );
        // Food / Arrows chance
        if self.next_rand_f32() < 0.30 * drop_mult {
            self.spawn_loot_drop(
                pos + Vec3::Y * 0.8,
                Vec3::new(1.4, 4.4, -1.2),
                DungeonsLootKind::FoodBread(28.0),
                ItemRarity::Common,
            );
        }
        if self.next_rand_f32() < 0.35 * drop_mult {
            self.spawn_loot_drop(
                pos + Vec3::Y * 0.8,
                Vec3::new(-1.4, 4.4, 1.2),
                DungeonsLootKind::Arrows(8),
                ItemRarity::Common,
            );
        }
        // Gear drop
        let gear_chance = if kind.is_boss() {
            1.0
        } else if kind.is_enchanted() {
            0.85
        } else {
            0.28 * drop_mult
        };
        if self.next_rand_f32() < gear_chance {
            let min_rarity = if kind.is_boss() {
                ItemRarity::Unique
            } else if kind.is_enchanted() {
                ItemRarity::Rare
            } else {
                ItemRarity::Common
            };
            let item = self.roll_gear_drop(min_rarity);
            let r = item.rarity;
            self.spawn_loot_drop(
                pos + Vec3::Y * 0.9,
                Vec3::new(0.4, 5.4, -0.8),
                DungeonsLootKind::GearItem(Box::new(item)),
                r,
            );
        }
    }

    fn roll_gear_drop(&mut self, min_rarity: ItemRarity) -> DungeonsItem {
        let id = self.alloc_id();
        let roll = self.next_rand_f32();
        let rarity = match min_rarity {
            ItemRarity::Unique => ItemRarity::Unique,
            ItemRarity::Rare => {
                if roll > 0.62 {
                    ItemRarity::Unique
                } else {
                    ItemRarity::Rare
                }
            }
            ItemRarity::Common => {
                if roll > 0.82 {
                    ItemRarity::Unique
                } else if roll > 0.42 {
                    ItemRarity::Rare
                } else {
                    ItemRarity::Common
                }
            }
        };
        let power = self.power_level()
            + self.config.difficulty.power_bonus()
            + match rarity {
                ItemRarity::Common => 2,
                ItemRarity::Rare => 6,
                ItemRarity::Unique => 12,
            };
        let slot_pick = (self.next_rand_f32() * 4.0) as u32;
        match slot_pick {
            0 => {
                let (name, mult, bonus) = match rarity {
                    ItemRarity::Unique => ("Whirlwind Axe", 1.85, "Shockwave on combo finisher"),
                    ItemRarity::Rare => ("Runed Katana", 1.55, "Swift precision strikes"),
                    ItemRarity::Common => ("Iron Broadsword", 1.30, "Reliable dungeon steel"),
                };
                DungeonsItem {
                    id,
                    name: name.into(),
                    slot: GearSlot::Melee,
                    rarity,
                    power,
                    base_stat: (power as f32 * mult).round(),
                    bonus_desc: bonus.into(),
                    artifact_kind: None,
                    enchantments: vec![
                        (EnchantmentKind::Sharpness, 0),
                        (EnchantmentKind::CriticalHit, 0),
                        (EnchantmentKind::Swirling, 0),
                    ],
                    salvage_emeralds: power + 8,
                    price_emeralds: power * 3,
                }
            }
            1 => {
                let (name, mult, bonus) = match rarity {
                    ItemRarity::Unique => ("Wither Armor", 4.2, "Life steal & dark aura"),
                    ItemRarity::Rare => ("Grim Plate", 3.4, "+30% Souls Gathered"),
                    ItemRarity::Common => ("Scale Mail", 2.8, "Sturdy reinforced leather"),
                };
                DungeonsItem {
                    id,
                    name: name.into(),
                    slot: GearSlot::Armor,
                    rarity,
                    power,
                    base_stat: (power as f32 * mult).round(),
                    bonus_desc: bonus.into(),
                    artifact_kind: None,
                    enchantments: vec![
                        (EnchantmentKind::Protection, 0),
                        (EnchantmentKind::Swiftfooted, 0),
                    ],
                    salvage_emeralds: power + 6,
                    price_emeralds: power * 3,
                }
            }
            2 => {
                let (name, mult, bonus) = match rarity {
                    ItemRarity::Unique => ("Harp Crossbow", 1.65, "Piercing rapid bolts"),
                    ItemRarity::Rare => ("Power Bow", 1.45, "Heavy draw impact"),
                    ItemRarity::Common => ("Hunting Bow", 1.20, "Agile woodland bow"),
                };
                DungeonsItem {
                    id,
                    name: name.into(),
                    slot: GearSlot::Ranged,
                    rarity,
                    power,
                    base_stat: (power as f32 * mult).round(),
                    bonus_desc: bonus.into(),
                    artifact_kind: None,
                    enchantments: vec![
                        (EnchantmentKind::CriticalHit, 0),
                        (EnchantmentKind::Sharpness, 0),
                    ],
                    salvage_emeralds: power + 6,
                    price_emeralds: power * 3,
                }
            }
            _ => {
                let idx = ((self.next_rand_f32() * ArtifactKind::ALL.len() as f32) as usize)
                    .min(ArtifactKind::ALL.len() - 1);
                make_artifact_item(id, ArtifactKind::ALL[idx], power, rarity)
            }
        }
    }

    fn spawn_loot_drop(
        &mut self,
        pos: Vec3,
        vel: Vec3,
        kind: DungeonsLootKind,
        rarity: ItemRarity,
    ) {
        self.spawn_loot_drop_with_delay(pos, vel, kind, rarity, 0.12);
    }

    fn spawn_loot_drop_with_delay(
        &mut self,
        pos: Vec3,
        vel: Vec3,
        kind: DungeonsLootKind,
        rarity: ItemRarity,
        pickup_delay_s: f32,
    ) {
        let id = self.alloc_id();
        self.loot_drops.push(DungeonsLootDrop {
            id,
            kind,
            pos,
            vel,
            age_s: 0.0,
            pickup_delay_s,
            collected: false,
            rarity,
        });
    }

    fn tick_enemies(
        &mut self,
        dt: f32,
        is_solid: &impl Fn(IVec3) -> bool,
        events: &mut DungeonsStepEvents,
    ) {
        let player_pos = self.player_pos;
        let dmg_scale =
            self.config.difficulty.dmg_mult() * self.config.enemy_dmg_scale.clamp(0.25, 4.0);
        let mut new_telegraphs: Vec<DungeonsTelegraph> = Vec::new();
        let mut new_projectiles: Vec<DungeonsProjectile> = Vec::new();
        let mut new_minions: Vec<(DungeonsEnemyKind, Vec3, u8)> = Vec::new();
        let mut player_hits: Vec<f32> = Vec::new();

        for idx in 0..self.enemies.len() {
            if !self.enemies[idx].alive {
                continue;
            }
            let kind = self.enemies[idx].kind;
            let radius = kind.radius();
            let height_blocks = if kind.is_boss() { 2 } else { 1 };

            {
                let enemy = &mut self.enemies[idx];
                enemy.hurt_flash = (enemy.hurt_flash - dt * 3.0).max(0.0);
                enemy.hit_flash_timer = (enemy.hit_flash_timer - dt).max(0.0);
                enemy.attack_anim_timer = (enemy.attack_anim_timer - dt).max(0.0);
                enemy.attack_cooldown = (enemy.attack_cooldown - dt).max(0.0);
            }

            // Apply knockback decay gated through bulletproof sub-stepped collision
            let kb_vel = self.enemies[idx].vel;
            if kb_vel.length_squared() > 0.01 {
                let kb_delta = Vec3::new(kb_vel.x * dt, 0.0, kb_vel.z * dt);
                let cur_pos = self.enemies[idx].pos;
                let next_pos =
                    self.move_enemy_with_collision(cur_pos, kb_delta, radius, height_blocks, is_solid);
                self.enemies[idx].pos = next_pos;
                if next_pos.distance(cur_pos) < kb_delta.length() * 0.20 {
                    self.enemies[idx].vel *= 0.25;
                }
                self.enemies[idx].vel *= (1.0 - dt * 7.5).clamp(0.0, 1.0);
            }

            if self.enemies[idx].stun_timer > 0.0 {
                self.enemies[idx].stun_timer = (self.enemies[idx].stun_timer - dt).max(0.0);
                continue;
            }

            let cur_pos = self.enemies[idx].pos;
            let to_player = Vec3::new(player_pos.x - cur_pos.x, 0.0, player_pos.z - cur_pos.z);
            let dist = to_player.length();
            let aggro_range = if kind.is_boss() { 26.0 } else { 15.5 };
            if dist > aggro_range {
                continue;
            }

            let dir = if dist > 0.05 { to_player / dist } else { Vec3::Z };
            self.enemies[idx].yaw_deg = (-dir.x).atan2(dir.z).to_degrees();

            let mut move_delta = Vec3::ZERO;
            match kind {
                DungeonsEnemyKind::Creeper => {
                    let enemy = &mut self.enemies[idx];
                    if enemy.fuse_timer > 0.0 {
                        enemy.fuse_timer = (enemy.fuse_timer - dt).max(0.0);
                        if enemy.fuse_timer <= 0.0 {
                            enemy.alive = false;
                            events.creeper_exploded = true;
                            if dist <= 4.3 {
                                player_hits.push(34.0 * dmg_scale);
                            }
                        }
                    } else if dist <= 2.65 {
                        enemy.fuse_timer = 1.05;
                        new_telegraphs.push(DungeonsTelegraph {
                            id: 0,
                            kind: DungeonsTelegraphKind::CreeperFuse,
                            center: enemy.pos,
                            radius: 4.0,
                            elapsed_s: 0.0,
                            duration_s: 1.05,
                            triggered: false,
                            damage: 34.0 * dmg_scale,
                            from_player: false,
                        });
                    } else {
                        move_delta = dir * 3.8 * dt;
                    }
                }
                DungeonsEnemyKind::Skeleton | DungeonsEnemyKind::Pillager => {
                    let ideal = 8.5;
                    let move_speed = 3.1;
                    if dist < ideal - 1.5 {
                        move_delta = -dir * move_speed * dt;
                    } else if dist > ideal + 2.0 {
                        move_delta = dir * move_speed * dt;
                    }
                    let enemy = &mut self.enemies[idx];
                    if enemy.attack_cooldown <= 0.0 {
                        enemy.attack_cooldown = if kind == DungeonsEnemyKind::Pillager {
                            1.65
                        } else {
                            1.95
                        };
                        enemy.attack_anim_timer = 0.32;
                        new_projectiles.push(DungeonsProjectile {
                            id: 0,
                            from_player: false,
                            pos: enemy.pos + Vec3::Y * 1.2 + dir * 0.5,
                            vel: dir * 14.5,
                            damage: 13.0 * dmg_scale,
                            radius: 0.36,
                            life_s: 2.2,
                            is_crit: false,
                            piercing: false,
                        });
                    }
                }
                DungeonsEnemyKind::BossRedstoneGolem => {
                    let enemy = &mut self.enemies[idx];
                    let hp_frac = enemy.hp / enemy.max_hp.max(1.0);
                    enemy.boss_phase = if hp_frac < 0.45 { 2 } else { 1 };
                    let speed = if enemy.boss_phase == 2 { 3.7 } else { 2.8 };
                    if dist > 2.6 {
                        move_delta = dir * speed * dt;
                    } else if enemy.attack_cooldown <= 0.0 {
                        enemy.attack_cooldown = 1.45;
                        enemy.attack_anim_timer = 0.32;
                        player_hits.push(24.0 * dmg_scale);
                    }
                    enemy.boss_ability_timer = (enemy.boss_ability_timer - dt).max(0.0);
                    if enemy.boss_ability_timer <= 0.0 {
                        enemy.boss_ability_timer = if enemy.boss_phase == 2 { 3.4 } else { 4.4 };
                        enemy.attack_anim_timer = 0.32;
                        if enemy.boss_phase == 2 && dist > 4.5 {
                            // Ember Ring + summon 1 Zombie minion
                            new_telegraphs.push(DungeonsTelegraph {
                                id: 0,
                                kind: DungeonsTelegraphKind::BossEmberRing,
                                center: player_pos,
                                radius: 4.4,
                                elapsed_s: 0.0,
                                duration_s: 1.15,
                                triggered: false,
                                damage: 28.0 * dmg_scale,
                                from_player: false,
                            });
                            new_minions.push((
                                DungeonsEnemyKind::Zombie,
                                enemy.pos + Vec3::new(3.0, 0.0, -2.0),
                                4,
                            ));
                        } else {
                            // Seismic Slam around the Golem
                            new_telegraphs.push(DungeonsTelegraph {
                                id: 0,
                                kind: DungeonsTelegraphKind::BossSeismicSlam,
                                center: enemy.pos,
                                radius: 5.4,
                                elapsed_s: 0.0,
                                duration_s: 1.05,
                                triggered: false,
                                damage: 32.0 * dmg_scale,
                                from_player: false,
                            });
                        }
                    }
                }
                DungeonsEnemyKind::Zombie
                | DungeonsEnemyKind::Vindicator
                | DungeonsEnemyKind::EnchantedVindicator => {
                    let speed = match kind {
                        DungeonsEnemyKind::EnchantedVindicator => 4.9,
                        DungeonsEnemyKind::Vindicator => 4.2,
                        _ => 3.3,
                    };
                    if dist > 1.75 {
                        move_delta = dir * speed * dt;
                    } else {
                        let enemy = &mut self.enemies[idx];
                        if enemy.attack_cooldown <= 0.0 {
                            enemy.attack_cooldown = if enemy.enchanted { 0.95 } else { 1.25 };
                            enemy.attack_anim_timer = 0.32;
                            let base = match kind {
                                DungeonsEnemyKind::EnchantedVindicator => 20.0,
                                DungeonsEnemyKind::Vindicator => 15.0,
                                _ => 11.0,
                            };
                            player_hits.push(base * dmg_scale);
                        }
                    }
                }
            }

            if move_delta.length_squared() > 1e-8 && self.enemies[idx].alive {
                let next_pos =
                    self.move_enemy_with_collision(cur_pos, move_delta, radius, height_blocks, is_solid);
                self.enemies[idx].pos = next_pos;
            }
        }

        // Gentle enemy-to-enemy soft separation (also gated through move_enemy_with_collision
        // so mobs fan out organically without ever shoving each other into walls or chests!)
        let count = self.enemies.len();
        let mut sep_deltas = vec![Vec3::ZERO; count];
        for i in 0..count {
            if !self.enemies[i].alive {
                continue;
            }
            let pi = self.enemies[i].pos;
            let ri = self.enemies[i].kind.radius();
            for j in (i + 1)..count {
                if !self.enemies[j].alive {
                    continue;
                }
                let pj = self.enemies[j].pos;
                let rj = self.enemies[j].kind.radius();
                let diff = Vec3::new(pi.x - pj.x, 0.0, pi.z - pj.z);
                let dist = diff.length();
                let min_sep = (ri + rj) * 0.92;
                if dist < min_sep {
                    let push_dir = if dist > 1e-4 {
                        diff / dist
                    } else {
                        let ang = ((i * 37 + j * 17) as f32) * 0.7;
                        Vec3::new(ang.cos(), 0.0, ang.sin())
                    };
                    let overlap = (min_sep - dist).min(0.6);
                    let push = push_dir * (overlap * 2.4 * dt);
                    sep_deltas[i] += push;
                    sep_deltas[j] -= push;
                }
            }
        }
        for (idx, delta) in sep_deltas.into_iter().enumerate() {
            if delta.length_squared() > 1e-6 && self.enemies[idx].alive {
                let cur_pos = self.enemies[idx].pos;
                let kind = self.enemies[idx].kind;
                let radius = kind.radius();
                let height_blocks = if kind.is_boss() { 2 } else { 1 };
                let clamped = delta.clamp_length_max(0.20);
                let next_pos =
                    self.move_enemy_with_collision(cur_pos, clamped, radius, height_blocks, is_solid);
                self.enemies[idx].pos = next_pos;
            }
        }

        for mut tg in new_telegraphs {
            tg.id = self.alloc_id();
            self.telegraphs.push(tg);
        }
        for mut pr in new_projectiles {
            pr.id = self.alloc_id();
            self.projectiles.push(pr);
        }
        // Cap summoned boss minions so arena stays fun & readable (and never spawn inside walls!)
        let alive_minions = self
            .enemies
            .iter()
            .filter(|e| e.alive && e.zone == 4 && !e.kind.is_boss())
            .count();
        if alive_minions < 3 {
            let ox = self.origin.x as f32;
            let oz = self.origin.z as f32;
            for (kind, pos, zone) in new_minions {
                let clamped = Vec3::new(
                    pos.x.clamp(ox - 14.0, ox + 14.0),
                    pos.y,
                    pos.z.clamp(oz + 77.0, oz + 96.0),
                );
                let spawn_pos = if !self.collides_volume_at(clamped, kind.radius(), 1, is_solid) {
                    clamped
                } else {
                    Vec3::new(ox + 0.5, pos.y, oz + 88.0)
                };
                self.spawn_enemy(kind, spawn_pos, zone);
            }
        }
        for dmg in player_hits {
            self.damage_player(dmg, events);
        }
    }

    fn damage_player(&mut self, raw_dmg: f32, events: &mut DungeonsStepEvents) {
        if self.invuln_timer > 0.0 || self.phase != DungeonsPhase::Playing {
            return;
        }
        let prot_tier = self.equipped_armor.enchantment_tier(EnchantmentKind::Protection);
        let prot_mult = match prot_tier {
            1 => 0.90,
            2 => 0.82,
            3 => 0.74,
            _ => 1.0,
        };
        let iron_mult = if self.iron_hide_timer > 0.0 { 0.50 } else { 1.0 };
        let dmg = (raw_dmg * prot_mult * iron_mult).max(1.0);
        self.hp = (self.hp - dmg).max(0.0);
        self.hurt_flash = 1.0;
        self.screen_shake = self.screen_shake.max(0.32);
        self.invuln_timer = 0.25;
        self.start_hero_anim(HeroAnimState::Hurt, 0.20);
        events.player_hurt = true;
        self.push_floating_number(
            self.player_pos + Vec3::Y * 2.1,
            format!("-{:.0}", dmg),
            FloatingNumberKind::Damage,
        );
        if self.hp <= 0.0 {
            self.phase = DungeonsPhase::Defeat;
            events.player_died = true;
        }
    }

    fn tick_telegraphs(&mut self, dt: f32, events: &mut DungeonsStepEvents) {
        let mut pending_player_dmg = Vec::new();
        for tg in &mut self.telegraphs {
            tg.elapsed_s += dt;
            if !tg.triggered && tg.elapsed_s >= tg.duration_s {
                tg.triggered = true;
                if !tg.from_player {
                    let dist = Vec3::new(
                        self.player_pos.x - tg.center.x,
                        0.0,
                        self.player_pos.z - tg.center.z,
                    )
                    .length();
                    if matches!(
                        tg.kind,
                        DungeonsTelegraphKind::BossSeismicSlam | DungeonsTelegraphKind::BossEmberRing
                    ) {
                        events.boss_slam = true;
                        self.screen_shake = self.screen_shake.max(0.55);
                    }
                    if dist <= tg.radius {
                        pending_player_dmg.push(tg.damage);
                    }
                }
            }
        }
        for dmg in pending_player_dmg {
            self.damage_player(dmg, events);
        }
        self.telegraphs.retain(|t| t.elapsed_s < t.duration_s + 0.18);
    }

    fn tick_projectiles(
        &mut self,
        dt: f32,
        is_solid: &impl Fn(IVec3) -> bool,
        events: &mut DungeonsStepEvents,
    ) {
        let mut hits: Vec<(usize, f32, bool, Vec3)> = Vec::new();
        let mut player_hits: Vec<f32> = Vec::new();

        for proj in &mut self.projectiles {
            proj.life_s -= dt;
            if proj.life_s <= 0.0 {
                continue;
            }
            proj.pos += proj.vel * dt;
            let cell = IVec3::new(
                proj.pos.x.floor() as i32,
                proj.pos.y.floor() as i32,
                proj.pos.z.floor() as i32,
            );
            if is_solid(cell) {
                proj.life_s = 0.0;
                continue;
            }
            if proj.from_player {
                for (i, enemy) in self.enemies.iter().enumerate() {
                    if !enemy.alive {
                        continue;
                    }
                    let flat_dist = Vec3::new(
                        enemy.pos.x - proj.pos.x,
                        0.0,
                        enemy.pos.z - proj.pos.z,
                    )
                    .length();
                    if flat_dist <= enemy.kind.radius() + proj.radius {
                        hits.push((
                            i,
                            proj.damage,
                            proj.is_crit,
                            proj.vel.normalize_or(Vec3::Z) * 2.2,
                        ));
                        if !proj.piercing {
                            proj.life_s = 0.0;
                            break;
                        }
                    }
                }
            } else {
                let flat_dist = Vec3::new(
                    self.player_pos.x - proj.pos.x,
                    0.0,
                    self.player_pos.z - proj.pos.z,
                )
                .length();
                if flat_dist <= 0.55 + proj.radius {
                    player_hits.push(proj.damage);
                    proj.life_s = 0.0;
                }
            }
        }

        self.projectiles.retain(|p| p.life_s > 0.0);
        for (idx, dmg, is_crit, kb) in hits {
            self.damage_enemy(idx, dmg, is_crit, kb, events);
        }
        for dmg in player_hits {
            self.damage_player(dmg, events);
        }
    }

    fn tick_slash_arcs(&mut self, dt: f32) {
        for arc in &mut self.slash_arcs {
            arc.elapsed_s += dt;
        }
        self.slash_arcs.retain(|a| a.elapsed_s < a.duration_s);
    }

    fn tick_click_markers(&mut self, dt: f32) {
        for m in &mut self.click_markers {
            m.elapsed_s += dt;
        }
        self.click_markers.retain(|m| m.elapsed_s < m.duration_s);
    }

    fn tick_impact_sparks(&mut self, dt: f32) {
        for s in &mut self.impact_sparks {
            s.elapsed_s += dt;
            s.pos += s.dir * dt;
            s.dir.y -= 7.5 * dt;
        }
        self.impact_sparks.retain(|s| s.elapsed_s < s.duration_s);
    }

    fn tick_loot_drops(&mut self, dt: f32, events: &mut DungeonsStepEvents) {
        let floor_y = self.origin.y as f32 + 0.25;
        let player_pos = self.player_pos;
        let mut collected_items: Vec<(Vec3, DungeonsLootKind)> = Vec::new();

        for drop in &mut self.loot_drops {
            if drop.collected {
                continue;
            }
            drop.age_s += dt;
            // Realistic parabolic gravity & bouncy cobblestone landing
            drop.vel.y -= 14.5 * dt;
            drop.pos += drop.vel * dt;
            if drop.pos.y < floor_y {
                drop.pos.y = floor_y;
                drop.vel.y = if drop.vel.y.abs() > 1.2 {
                    -drop.vel.y * 0.32
                } else {
                    0.0
                };
                drop.vel.x *= 0.72;
                drop.vel.z *= 0.72;
            }

            // Do NOT magnetize or auto-collect until pickup_delay_s elapses so chest fountains visibly arc & bounce!
            if drop.age_s >= drop.pickup_delay_s {
                let to_hero = Vec3::new(player_pos.x - drop.pos.x, 0.0, player_pos.z - drop.pos.z);
                let dist = to_hero.length();
                if dist <= 3.8 && dist > 0.05 {
                    drop.pos += (to_hero / dist) * (9.5 * dt);
                }
                if dist <= 1.25 {
                    drop.collected = true;
                    collected_items.push((drop.pos, drop.kind.clone()));
                }
            }
        }

        self.loot_drops.retain(|d| !d.collected && d.age_s < 120.0);
        for (pos, kind) in collected_items {
            events.loot_picked = true;
            match kind {
                DungeonsLootKind::Emeralds(n) => {
                    self.emeralds += n;
                    self.emeralds_earned += n;
                    self.push_floating_number(
                        pos + Vec3::Y * 1.4,
                        format!("+{} Emeralds", n),
                        FloatingNumberKind::Emerald,
                    );
                }
                DungeonsLootKind::Arrows(n) => {
                    self.arrows += n;
                    self.push_floating_number(
                        pos + Vec3::Y * 1.4,
                        format!("+{} Arrows", n),
                        FloatingNumberKind::Damage,
                    );
                }
                DungeonsLootKind::FoodBread(heal) => {
                    self.hp = (self.hp + heal).min(self.max_hp);
                    self.push_floating_number(
                        pos + Vec3::Y * 1.4,
                        format!("+{:.0} HP", heal),
                        FloatingNumberKind::Heal,
                    );
                }
                DungeonsLootKind::SoulOrb(s) => {
                    self.souls = (self.souls + s).min(self.max_souls);
                    self.push_floating_number(
                        pos + Vec3::Y * 1.4,
                        format!("+{} SOULS", s),
                        FloatingNumberKind::Soul,
                    );
                }
                DungeonsLootKind::GearItem(item) => {
                    let label = format!("+ {}", item.name);
                    let fkind = match item.rarity {
                        ItemRarity::Unique => FloatingNumberKind::Crit,
                        ItemRarity::Rare => FloatingNumberKind::Emerald,
                        ItemRarity::Common => FloatingNumberKind::Damage,
                    };
                    self.backpack.push(*item);
                    self.loot_found += 1;
                    self.push_floating_number(pos + Vec3::Y * 1.8, label, fkind);
                }
            }
        }
    }

    fn tick_floating_numbers(&mut self, dt: f32) {
        for n in &mut self.floating_numbers {
            n.age_s += dt;
            n.world_pos.y += dt * 1.15;
        }
        self.floating_numbers.retain(|n| n.age_s < n.duration_s);
    }

    fn push_floating_number(&mut self, world_pos: Vec3, text: String, kind: FloatingNumberKind) {
        self.floating_numbers.push(DungeonsFloatingNumber {
            world_pos,
            text,
            kind,
            age_s: 0.0,
            duration_s: 1.05,
        });
    }
}

fn lerp_angle_deg(current: f32, target: f32, factor: f32) -> f32 {
    let mut diff = (target - current).rem_euclid(360.0);
    if diff > 180.0 {
        diff -= 360.0;
    }
    current + diff * factor.clamp(0.0, 1.0)
}

fn mode_camera_look_at(
    position: Vec3,
    target: Vec3,
    fov_deg: f32,
) -> crate::controller_modes::ModeCameraOverride {
    let dir = (target - position).normalize_or(Vec3::NEG_Z);
    let horiz = (dir.x * dir.x + dir.z * dir.z).sqrt().max(1e-6);
    // Minecraft yaw: +Z is 0 deg, -X is +90 deg, -Z is +/-180 deg, +X is -90 deg.
    let yaw_deg = (-dir.x).atan2(dir.z).to_degrees();
    // Minecraft pitch: positive tilts downward.
    let pitch_deg = (-dir.y).atan2(horiz).to_degrees();
    crate::controller_modes::ModeCameraOverride {
        position,
        target,
        yaw_deg,
        pitch_deg,
        fov_deg: fov_deg.clamp(22.0, 68.0),
        hide_first_person_hand: true,
    }
}

fn starter_melee(id: u32) -> DungeonsItem {
    DungeonsItem {
        id,
        name: "Hero's Sword".into(),
        slot: GearSlot::Melee,
        rarity: ItemRarity::Common,
        power: 16,
        base_stat: 24.0,
        bonus_desc: "Balanced 3-hit combo blade".into(),
        artifact_kind: None,
        enchantments: vec![
            (EnchantmentKind::Sharpness, 1),
            (EnchantmentKind::CriticalHit, 0),
            (EnchantmentKind::Leeching, 0),
        ],
        salvage_emeralds: 12,
        price_emeralds: 35,
    }
}

fn starter_armor(id: u32) -> DungeonsItem {
    DungeonsItem {
        id,
        name: "Wolf Armor".into(),
        slot: GearSlot::Armor,
        rarity: ItemRarity::Rare,
        power: 17,
        base_stat: 45.0,
        bonus_desc: "Woodland ranger mantle".into(),
        artifact_kind: None,
        enchantments: vec![
            (EnchantmentKind::Protection, 0),
            (EnchantmentKind::Swiftfooted, 0),
        ],
        salvage_emeralds: 16,
        price_emeralds: 45,
    }
}

fn starter_ranged(id: u32) -> DungeonsItem {
    DungeonsItem {
        id,
        name: "Shortbow".into(),
        slot: GearSlot::Ranged,
        rarity: ItemRarity::Common,
        power: 15,
        base_stat: 20.0,
        bonus_desc: "Quick draw woodland bow".into(),
        artifact_kind: None,
        enchantments: vec![
            (EnchantmentKind::CriticalHit, 0),
            (EnchantmentKind::Sharpness, 0),
        ],
        salvage_emeralds: 10,
        price_emeralds: 30,
    }
}

fn make_artifact_item(
    id: u32,
    kind: ArtifactKind,
    power: u32,
    rarity: ItemRarity,
) -> DungeonsItem {
    DungeonsItem {
        id,
        name: kind.label().to_string(),
        slot: GearSlot::Artifact,
        rarity,
        power,
        base_stat: (power as f32 * 2.5).round(),
        bonus_desc: kind.description().to_string(),
        artifact_kind: Some(kind),
        enchantments: Vec::new(),
        salvage_emeralds: power + 10,
        price_emeralds: power * 2 + 15,
    }
}

// ── Hand-Crafted 4-Zone Creeper Woods → Ember Citadel World Builder ──────────

/// Builds the complete **Minecraft Dungeons — Creeper Woods → Ember Citadel** world
/// (isolated Zone 0 Dark Forest Hero Glade + 4-zone ~36 wide × 106 long dungeon course)
/// anchored with walking floor at `y = origin.y`.
pub fn build_dungeons_world_blocks(origin: IVec3) -> Vec<(IVec3, String)> {
    let mut map: BTreeMap<(i32, i32, i32), &'static str> = BTreeMap::new();
    let mut set = |dx: i32, dy: i32, dz: i32, block: &'static str| {
        map.insert((origin.x + dx, origin.y + dy, origin.z + dz), block);
    };

    // Helper: deterministic hash for mossy / weathered variation
    let hash2 = |x: i32, z: i32| -> i32 {
        (x.wrapping_mul(374_761_393).wrapping_add(z.wrapping_mul(668_265_263)))
            .rem_euclid(100)
    };

    // ── Zone 0: Isolated Dark Forest Hero Glade (x = -46..=-22, z = -10..=16) ─
    // Far west of Hero's Camp wall so Hero's Camp & NPCs are completely out of sight!
    for dz in -10..=16 {
        for dx in -46..=-22 {
            let h = hash2(dx, dz);
            set(dx, -3, dz, "minecraft:bedrock");
            set(
                dx,
                -2,
                dz,
                if h < 50 {
                    "minecraft:dirt"
                } else {
                    "minecraft:stone"
                },
            );

            let r2 = (dx + 34) * (dx + 34) + (dz - 5) * (dz - 5);
            let floor = if r2 <= 10 {
                // Mossy cobblestone clearing around (-34, 5) for Hero & campfire
                if h < 64 {
                    "minecraft:mossy_cobblestone"
                } else {
                    "minecraft:cobblestone"
                }
            } else if r2 <= 28 {
                if h < 30 {
                    "minecraft:mossy_cobblestone"
                } else if h < 56 {
                    "minecraft:moss_block"
                } else if h < 80 {
                    "minecraft:coarse_dirt"
                } else {
                    "minecraft:podzol"
                }
            } else if h < 44 {
                "minecraft:podzol"
            } else if h < 74 {
                "minecraft:coarse_dirt"
            } else {
                "minecraft:moss_block"
            };
            set(dx, -1, dz, floor);
        }
    }

    // Dense surrounding perimeter ring of tall spruce & dark oak trees (r = 6..12 around (-34, 5)),
    // keeping camera sightline around (-36.3, 2.9, 9.9) -> (-33.85, 1.05, 5.2) unobstructed!
    let glade_trees: [(i32, i32, bool); 27] = [
        // North / behind clearing
        (-43, -7, false),
        (-39, -8, true),
        (-35, -7, true),
        (-31, -8, false),
        (-27, -7, true),
        (-24, -5, false),
        (-41, -3, true),
        (-34, -3, false),
        (-29, -3, true),
        (-25, -1, true),
        // East wall (dense dark forest curtain hiding Hero's Camp completely)
        (-27, 2, false),
        (-24, 3, true),
        (-27, 6, true),
        (-24, 7, false),
        (-27, 10, false),
        (-24, 11, true),
        (-26, 14, true),
        // West wall
        (-44, -2, true),
        (-42, 2, false),
        (-45, 5, true),
        (-42, 6, true),
        (-44, 10, false),
        (-41, 11, true),
        (-43, 14, false),
        // South curtain well behind camera
        (-38, 14, true),
        (-34, 14, false),
        (-30, 13, true),
    ];
    for (tx, tz, is_spruce) in glade_trees {
        let h = hash2(tx, tz);
        let log = if is_spruce {
            "minecraft:spruce_log"
        } else {
            "minecraft:dark_oak_log"
        };
        let leaves = if is_spruce {
            "minecraft:spruce_leaves[persistent=true]"
        } else {
            "minecraft:dark_oak_leaves[persistent=true]"
        };
        let trunk_h = if is_spruce { 6 + (h % 2) } else { 5 + (h % 2) };
        for dy in 0..=trunk_h {
            set(tx, dy, tz, log);
        }
        if is_spruce {
            // Tiered dark spruce pine silhouette
            for dy in 2..=trunk_h {
                let rad: i32 = if dy >= trunk_h {
                    1
                } else if dy == 2 || dy == 4 {
                    2
                } else {
                    1
                };
                for lx in -rad..=rad {
                    for lz in -rad..=rad {
                        if lx == 0 && lz == 0 && dy < trunk_h {
                            continue;
                        }
                        if rad == 2 && lx.abs() == 2 && lz.abs() == 2 {
                            continue;
                        }
                        let wx = tx + lx;
                        let wz = tz + lz;
                        if (-46..=-22).contains(&wx) && (-10..=16).contains(&wz) {
                            set(wx, dy, wz, leaves);
                        }
                    }
                }
            }
            set(tx, trunk_h + 1, tz, leaves);
        } else {
            // Broad gnarled dark oak canopy
            for dy in (trunk_h - 2)..=trunk_h {
                let rad: i32 = if dy == trunk_h { 1 } else { 2 };
                for lx in -rad..=rad {
                    for lz in -rad..=rad {
                        if lx == 0 && lz == 0 && dy < trunk_h {
                            continue;
                        }
                        if rad == 2 && lx.abs() == 2 && lz.abs() == 2 && dy == trunk_h - 1 {
                            continue;
                        }
                        let wx = tx + lx;
                        let wz = tz + lz;
                        if (-46..=-22).contains(&wx) && (-10..=16).contains(&wz) {
                            set(wx, dy, wz, leaves);
                        }
                    }
                }
            }
            set(tx, trunk_h + 1, tz, leaves);
        }
    }

    // Cozy Pitched Canvas Adventurer's Tent behind the glade clearing (x = -38..=-36, z = 0..=2)
    for dz in 0..=2 {
        set(-38, 0, dz, "minecraft:orange_terracotta");
        set(-38, 1, dz, "minecraft:white_wool");
        set(-36, 0, dz, "minecraft:orange_terracotta");
        set(-36, 1, dz, "minecraft:white_wool");
        let ridge = if dz % 2 == 0 {
            "minecraft:orange_terracotta"
        } else {
            "minecraft:white_wool"
        };
        set(-37, 2, dz, ridge);
    }
    set(-37, 0, 0, "minecraft:white_wool");
    set(-37, 1, 0, "minecraft:orange_terracotta");
    set(-37, 0, -1, "minecraft:oak_fence");
    set(-37, 1, -1, "minecraft:oak_fence");
    set(-37, 2, -1, "minecraft:oak_fence");
    set(-37, 2, 3, "minecraft:oak_fence");
    set(-37, 0, 1, "minecraft:lantern");
    set(-37, 1, 2, "minecraft:lantern[hanging=true]");

    // Crackling campfire cleanly to the LEFT of the Hero spot (-33.5, 0.0, 5.2) + log benches
    set(-36, 0, 5, "minecraft:campfire");
    set(-36, 0, 3, "minecraft:spruce_stairs[facing=south]");
    set(-38, 0, 5, "minecraft:spruce_stairs[facing=east]");

    // Wooden supply barrels, mossy stone boulders, hanging lanterns on oak fences, and ferns
    set(-39, 0, 1, "minecraft:barrel");
    set(-39, 0, 2, "minecraft:barrel");
    set(-39, 1, 1, "minecraft:lantern");
    set(-31, 0, 2, "minecraft:barrel");

    // Warm lanterns hanging on oak fences framing the glade
    for (fx, fz, hx) in [(-39, 4, -38), (-30, 3, -31)] {
        for dy in 0..=3 {
            set(fx, dy, fz, "minecraft:oak_fence");
        }
        set(hx, 3, fz, "minecraft:oak_fence");
        set(hx, 2, fz, "minecraft:lantern[hanging=true]");
    }
    set(-33, 0, 0, "minecraft:oak_fence");
    set(-33, 1, 0, "minecraft:oak_fence");
    set(-33, 2, 0, "minecraft:lantern");

    // Mossy stone boulders flanking the clearing
    for &(bx, by, bz) in &[
        (-30, 0, 6),
        (-29, 0, 6),
        (-29, 1, 6),
        (-30, 0, 7),
        (-40, 0, 7),
        (-40, 1, 7),
        (-41, 0, 7),
        (-40, 0, 8),
        (-32, 0, -1),
        (-32, 1, -1),
        (-31, 0, -1),
    ] {
        set(bx, by, bz, "minecraft:mossy_cobblestone");
    }

    // Dark forest ferns around clearing edges (leaving Hero spot (-34..=-33, 5..=6) completely open!)
    for &(fx, fz) in &[
        (-32, 3),
        (-31, 4),
        (-35, 2),
        (-39, 6),
        (-37, 7),
        (-32, 7),
        (-30, 4),
        (-35, 7),
        (-34, 1),
        (-40, 3),
        (-29, 2),
        (-31, 0),
    ] {
        set(fx, 0, fz, "minecraft:fern");
    }

    // ── Base Terrain Foundation across all 4 dungeon zones (x = -18..=18, z = -2..=104) ──
    for dz in -2..=104 {
        for dx in -18..=18 {
            set(dx, -3, dz, "minecraft:bedrock");
            set(dx, -2, dz, "minecraft:deepslate");

            let h = hash2(dx, dz);
            let floor = if dz < 18 {
                // Zone 1: Hero's Camp plaza & stream
                if (15..=17).contains(&dz) && dx.abs() > 3 {
                    "minecraft:water"
                } else if (15..=17).contains(&dz) && dx.abs() <= 3 {
                    "minecraft:oak_planks"
                } else if dx.abs() <= 8 && (2..=14).contains(&dz) {
                    if h < 28 {
                        "minecraft:cobblestone"
                    } else if h < 52 {
                        "minecraft:mossy_cobblestone"
                    } else {
                        "minecraft:stone_bricks"
                    }
                } else {
                    "minecraft:grass_block"
                }
            } else if dz < 44 {
                // Zone 2: Creeper Woods Trail (winding mossy cobblestone path + alcove at x=-10, z=30)
                let path_center = ((dz - 18) as f32 * 0.25).sin() * 2.5;
                let on_path = (dx as f32 - path_center).abs() <= 3.6;
                let in_alcove = (-13..=-4).contains(&dx) && (27..=33).contains(&dz);
                if on_path || in_alcove {
                    if h < 45 {
                        "minecraft:mossy_cobblestone"
                    } else if h < 75 {
                        "minecraft:cobblestone"
                    } else {
                        "minecraft:coarse_dirt"
                    }
                } else {
                    "minecraft:grass_block"
                }
            } else if dz < 72 {
                // Zone 3: Enchanted Ruins Clearing
                let in_clearing = dx.abs() <= 11 && (46..=70).contains(&dz);
                if in_clearing {
                    if h < 34 {
                        "minecraft:mossy_stone_bricks"
                    } else if h < 66 {
                        "minecraft:stone_bricks"
                    } else if h < 82 {
                        "minecraft:cracked_stone_bricks"
                    } else {
                        "minecraft:grass_block"
                    }
                } else {
                    "minecraft:podzol"
                }
            } else {
                // Zone 4: Ember Citadel Boss Arena (blackstone / deepslate / redstone inlay)
                let r2 = dx * dx + (dz - 88) * (dz - 88);
                if r2 <= 144 {
                    if (110..=130).contains(&r2) || (dx == 0 && (76..=98).contains(&dz)) || (dz == 88 && dx.abs() <= 10) {
                        "minecraft:redstone_block"
                    } else if h < 45 {
                        "minecraft:polished_blackstone_bricks"
                    } else {
                        "minecraft:deepslate_tiles"
                    }
                } else if dx.abs() <= 4 && dz <= 78 {
                    "minecraft:polished_blackstone"
                } else {
                    "minecraft:blackstone"
                }
            };
            set(dx, -1, dz, floor);
        }
    }

    // ── Zone 1: Hero's Camp (z = 0..18) ──────────────────────────────────────
    // Central warm campfire + log benches
    set(0, 0, 7, "minecraft:campfire");
    set(-2, 0, 7, "minecraft:oak_stairs[facing=east]");
    set(2, 0, 7, "minecraft:oak_stairs[facing=west]");
    set(0, 0, 5, "minecraft:oak_stairs[facing=south]");

    // Cozy Pitched Canvas Adventurer's Tent behind campfire (x = -4..=-2, z = 2..=5)
    for dz in 2..=5 {
        // Sloped canvas side walls (warm orange terracotta base + white wool upper slope)
        set(-4, 0, dz, "minecraft:orange_terracotta");
        set(-4, 1, dz, "minecraft:white_wool");
        set(-2, 0, dz, "minecraft:orange_terracotta");
        set(-2, 1, dz, "minecraft:white_wool");
        // Pitched canvas ridge cap
        let ridge_blk = if dz % 2 == 0 {
            "minecraft:orange_terracotta"
        } else {
            "minecraft:white_wool"
        };
        set(-3, 2, dz, ridge_blk);
    }
    // Tent back canvas wall + oak fence ridge poles
    set(-3, 0, 2, "minecraft:white_wool");
    set(-3, 1, 2, "minecraft:orange_terracotta");
    set(-3, 0, 1, "minecraft:oak_fence");
    set(-3, 1, 1, "minecraft:oak_fence");
    set(-3, 2, 1, "minecraft:oak_fence");
    set(-3, 2, 6, "minecraft:oak_fence");
    // Warm glowing interior lanterns spilling orange light toward the campfire
    set(-3, 0, 3, "minecraft:lantern");
    set(-3, 1, 4, "minecraft:lantern[hanging=true]");
    // Supply barrels beside the tent
    set(-5, 0, 3, "minecraft:barrel");
    set(-5, 0, 4, "minecraft:barrel");
    set(-5, 1, 3, "minecraft:lantern");

    // Blacksmith Forge Stall (west side x = -11..-6, z = 4..10)
    for dz in 4..=10 {
        for dx in -11..=-7 {
            set(dx, 3, dz, "minecraft:spruce_slab[type=bottom]");
        }
    }
    for (px, pz) in [(-11, 4), (-7, 4), (-11, 10), (-7, 10)] {
        for dy in 0..=2 {
            set(px, dy, pz, "minecraft:oak_log");
        }
    }
    set(-9, 0, 7, "minecraft:anvil");
    set(-10, 0, 6, "minecraft:blast_furnace");
    set(-10, 0, 8, "minecraft:lava");
    set(-11, 0, 8, "minecraft:stone_bricks");
    set(-9, 0, 8, "minecraft:stone_bricks");
    set(-10, 0, 9, "minecraft:stone_bricks");
    set(-7, 2, 7, "minecraft:lantern[hanging=true]");

    // Village Merchant Stall with red/white striped wool awning (east side x = 7..11, z = 4..10)
    for dz in 4..=10 {
        for dx in 7..=11 {
            let wool = if (dx + dz) % 2 == 0 {
                "minecraft:red_wool"
            } else {
                "minecraft:white_wool"
            };
            set(dx, 3, dz, wool);
        }
    }
    for (px, pz) in [(7, 4), (11, 4), (7, 10), (11, 10)] {
        for dy in 0..=2 {
            set(px, dy, pz, "minecraft:oak_fence");
        }
    }
    set(9, 0, 5, "minecraft:barrel");
    set(9, 0, 9, "minecraft:emerald_block");
    set(7, 2, 7, "minecraft:lantern[hanging=true]");

    // Camp Elder Lectern & glowing lanterns near wooden bridge
    set(2, 0, 12, "minecraft:lectern");
    for x in [-4, 4] {
        set(x, 0, 14, "minecraft:stone_brick_wall");
        set(x, 1, 14, "minecraft:oak_fence");
        set(x, 2, 14, "minecraft:lantern");
        // Wooden bridge railings
        for dz in 15..=17 {
            set(x, 0, dz, "minecraft:oak_fence");
        }
    }

    // Perimeter stone wall behind Camp (z = -1)
    for dx in -16..=16 {
        set(dx, 0, -1, "minecraft:stone_bricks");
        set(dx, 1, -1, "minecraft:mossy_stone_bricks");
    }

    // ── Zone 2: Creeper Woods Trail (z = 18..44) ─────────────────────────────
    // Forest border trees (tall spruce & oak flanking the trail)
    let tree_spots: [(i32, i32); 16] = [
        (-13, 3), (13, 3), (-14, 12), (14, 12),
        (-12, 21), (11, 20), (-14, 26), (12, 26),
        (10, 32), (-14, 36), (11, 37), (-11, 40),
        (13, 47), (-14, 49), (-15, 62), (14, 65),
    ];
    for (tx, tz) in tree_spots {
        let spruce = (tx + tz).abs() % 2 == 0;
        let log = if spruce { "minecraft:spruce_log" } else { "minecraft:oak_log" };
        let leaves = if spruce {
            "minecraft:spruce_leaves[persistent=true]"
        } else {
            "minecraft:oak_leaves[persistent=true]"
        };
        for dy in 0..=5 {
            set(tx, dy, tz, log);
        }
        for dy in 3..=5 {
            let rad: i32 = if dy == 5 { 1 } else { 2 };
            for lx in -rad..=rad {
                for lz in -rad..=rad {
                    if lx == 0 && lz == 0 && dy < 5 {
                        continue;
                    }
                    if lx.abs() == 2 && lz.abs() == 2 {
                        continue;
                    }
                    set(tx + lx, dy, tz + lz, leaves);
                }
            }
        }
        set(tx, 6, tz, leaves);
    }

    // Raised stone ledges & warm trail lanterns
    for dz in 22..=28 {
        set(8, 0, dz, "minecraft:mossy_cobblestone");
        set(9, 0, dz, "minecraft:cobblestone");
        set(9, 1, dz, "minecraft:mossy_stone_bricks");
    }
    for (lx, lz) in [(-5, 22), (6, 28), (-5, 35), (6, 39)] {
        set(lx, 0, lz, "minecraft:spruce_fence");
        set(lx, 1, lz, "minecraft:spruce_fence");
        set(lx, 2, lz, "minecraft:lantern");
    }

    // Hidden Wooden Chest Alcove (west side x = -10, z = 30) — crisp pedestal only (3D hinged chest rendered live)
    set(-10, -1, 30, "minecraft:polished_andesite");
    set(-11, 0, 30, "minecraft:mossy_stone_bricks");
    set(-11, 1, 30, "minecraft:lantern");

    // Ambush Gate #1 Wall & Iron Bars at z = 42
    for dx in -17_i32..=17 {
        if dx.abs() > 3 {
            for dy in 0..=4 {
                set(
                    dx,
                    dy,
                    42,
                    if (dx + dy) % 3 == 0 {
                        "minecraft:mossy_stone_bricks"
                    } else {
                        "minecraft:stone_bricks"
                    },
                );
            }
        } else {
            // Archway lintel above gate + sealed iron bars (opened when Zone 2 cleared)
            set(dx, 4, 42, "minecraft:chiseled_stone_bricks");
            for dy in 0..=3 {
                set(dx, dy, 42, "minecraft:iron_bars");
            }
        }
    }
    for px in [-4, 4] {
        for dy in 0..=5 {
            set(px, dy, 42, "minecraft:polished_deepslate");
        }
        set(px, 6, 42, "minecraft:soul_lantern");
    }

    // ── Zone 3: Enchanted Ruins Clearing (z = 44..72) ────────────────────────
    // Ruined stone pillars & glowing Crying Obsidian monoliths
    let monoliths = [(-8, 49), (8, 49), (-9, 63), (8, 66)];
    for (mx, mz) in monoliths {
        for dy in 0..=4 {
            let blk = if dy == 2 || dy == 3 {
                "minecraft:crying_obsidian"
            } else {
                "minecraft:polished_blackstone_bricks"
            };
            set(mx, dy, mz, blk);
        }
        set(mx, 5, mz, "minecraft:amethyst_block");
    }
    // Ruined mossy walls flanking the clearing
    for dz in 48..=68 {
        if dz % 5 != 0 {
            set(-12, 0, dz, "minecraft:mossy_stone_bricks");
            set(-12, 1, dz, "minecraft:cracked_stone_bricks");
            set(12, 0, dz, "minecraft:mossy_stone_bricks");
            set(12, 1, dz, "minecraft:stone_bricks");
        }
    }
    // Fancy Gold Chest on raised stone pedestal (x = 9, z = 58) — gilded blackstone pedestal (3D hinged chest rendered live)
    for px in 8..=10 {
        for pz in 57..=59 {
            set(px, 0, pz, "minecraft:chiseled_stone_bricks");
        }
    }
    set(9, 0, 58, "minecraft:gilded_blackstone");
    set(8, 1, 57, "minecraft:lantern");
    set(10, 1, 59, "minecraft:lantern");
    // Supply barrels
    set(-7, 0, 55, "minecraft:barrel");
    set(-7, 0, 56, "minecraft:barrel");
    set(-6, 0, 56, "minecraft:barrel");

    // ── Zone 4: Ember Citadel Boss Arena (z = 72..102) ───────────────────────
    // Grand Blackstone Entrance Arch & Boss Gate at z = 74 (starts open, seals on entry!)
    for dx in -17_i32..=17 {
        if dx.abs() > 3 {
            for dy in 0..=5 {
                set(dx, dy, 74, "minecraft:polished_blackstone_bricks");
            }
        } else {
            set(dx, 4, 74, "minecraft:gilded_blackstone");
            set(dx, 5, 74, "minecraft:polished_blackstone_bricks");
        }
    }
    for px in [-4, 4] {
        for dy in 0..=6 {
            set(px, dy, 74, "minecraft:gilded_blackstone");
        }
        set(px, 7, 74, "minecraft:magma_block");
    }

    // Perimeter Arena Battlements + 4 Lava Braziers
    for dz in 75..=103 {
        for dx in [-16, 16] {
            for dy in 0..=3 {
                set(dx, dy, dz, "minecraft:polished_blackstone_bricks");
            }
        }
    }
    for dx in -16..=16 {
        for dy in 0..=4 {
            set(dx, dy, 103, "minecraft:polished_blackstone_bricks");
        }
    }
    for (bx, bz) in [(-10, 80), (10, 80), (-10, 96), (10, 96)] {
        for ox in -1..=1 {
            for oz in -1..=1 {
                if ox == 0 && oz == 0 {
                    set(bx, 0, bz, "minecraft:lava");
                } else {
                    set(bx + ox, 0, bz + oz, "minecraft:gilded_blackstone");
                }
            }
        }
    }

    // Boss Throne Dais & Obsidian Victory Chest pedestal + Glowing Return Portal (z = 98..102)
    for dx in -3..=3 {
        for dz in 98..=101 {
            set(dx, 0, dz, "minecraft:polished_blackstone");
        }
    }
    set(0, 0, 99, "minecraft:crying_obsidian");
    // Glowing Obsidian/Amethyst Return Portal Frame at z = 101
    for dx in -2..=2 {
        set(dx, 1, 101, "minecraft:obsidian");
        set(dx, 5, 101, "minecraft:obsidian");
    }
    for dy in 2..=4 {
        set(-2, dy, 101, "minecraft:obsidian");
        set(2, dy, 101, "minecraft:obsidian");
        for dx in -1..=1 {
            set(dx, dy, 101, "minecraft:purple_stained_glass");
        }
    }

    map.into_iter()
        .map(|((x, y, z), blk)| (IVec3::new(x, y, z), blk.to_string()))
        .collect()
}

// ── Authentic Minecraft Dungeons Pixel-Vector Icon & Widget Painters ─────────

fn paint_shadowed_text(
    painter: &egui::Painter,
    pos: Pos2,
    align: Align2,
    text: impl Into<String>,
    font: FontId,
    color: Color32,
) {
    let text = text.into();
    painter.text(
        pos + egui::vec2(1.5, 1.5),
        align,
        &text,
        font.clone(),
        Color32::from_rgba_unmultiplied(0, 0, 0, 220),
    );
    painter.text(pos, align, text, font, color);
}

fn paint_keycap(painter: &egui::Painter, center: Pos2, width: f32, height: f32, label: &str) {
    let r = Rect::from_center_size(center, egui::vec2(width, height));
    painter.rect_filled(r, CornerRadius::same(2), Color32::from_rgb(20, 19, 26));
    painter.rect_stroke(
        r,
        CornerRadius::same(2),
        Stroke::new(1.1, Color32::from_rgb(132, 128, 146)),
        StrokeKind::Inside,
    );
    painter.text(
        r.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::monospace((height * 0.62).clamp(8.0, 11.5)),
        Color32::from_rgb(236, 234, 242),
    );
}

fn paint_emerald_icon(painter: &egui::Painter, center: Pos2, size: f32) {
    let rx = size * 0.36;
    let ry = size * 0.48;
    let outer = vec![
        Pos2::new(center.x, center.y - ry),
        Pos2::new(center.x + rx, center.y - ry * 0.38),
        Pos2::new(center.x + rx, center.y + ry * 0.38),
        Pos2::new(center.x, center.y + ry),
        Pos2::new(center.x - rx, center.y + ry * 0.38),
        Pos2::new(center.x - rx, center.y - ry * 0.38),
    ];
    painter.add(Shape::convex_polygon(
        outer,
        Color32::from_rgb(24, 178, 72),
        Stroke::new((size * 0.08).max(1.2), Color32::from_rgb(8, 52, 22)),
    ));
    let inner = vec![
        Pos2::new(center.x, center.y - ry * 0.62),
        Pos2::new(center.x + rx * 0.56, center.y - ry * 0.22),
        Pos2::new(center.x + rx * 0.56, center.y + ry * 0.22),
        Pos2::new(center.x, center.y + ry * 0.62),
        Pos2::new(center.x - rx * 0.56, center.y + ry * 0.22),
        Pos2::new(center.x - rx * 0.56, center.y - ry * 0.22),
    ];
    painter.add(Shape::convex_polygon(
        inner,
        Color32::from_rgb(82, 242, 126),
        Stroke::NONE,
    ));
    // Crisp top-left mint specular facet
    let glint = Rect::from_center_size(
        Pos2::new(center.x - rx * 0.22, center.y - ry * 0.28),
        egui::vec2(size * 0.14, size * 0.20),
    );
    painter.rect_filled(glint, CornerRadius::ZERO, Color32::from_rgb(212, 255, 224));
}

fn paint_ench_swirl_icon(painter: &egui::Painter, center: Pos2, size: f32) {
    let r = size * 0.46;
    let hex: Vec<Pos2> = (0..6)
        .map(|i| {
            let a = (i as f32) * std::f32::consts::FRAC_PI_3 - std::f32::consts::FRAC_PI_2;
            Pos2::new(center.x + a.cos() * r, center.y + a.sin() * r)
        })
        .collect();
    painter.add(Shape::convex_polygon(
        hex,
        Color32::from_rgb(82, 34, 152),
        Stroke::new((size * 0.09).max(1.3), Color32::from_rgb(198, 114, 255)),
    ));
    // Inner geometric enchantment spiral stroke
    let s = r * 0.54;
    let swirl = vec![
        Pos2::new(center.x - s * 0.25, center.y),
        Pos2::new(center.x + s * 0.25, center.y),
        Pos2::new(center.x + s * 0.25, center.y - s * 0.45),
        Pos2::new(center.x - s * 0.55, center.y - s * 0.45),
        Pos2::new(center.x - s * 0.55, center.y + s * 0.55),
        Pos2::new(center.x + s * 0.65, center.y + s * 0.55),
        Pos2::new(center.x + s * 0.65, center.y - s * 0.72),
    ];
    painter.add(Shape::line(
        swirl,
        Stroke::new((size * 0.08).max(1.2), Color32::from_rgb(232, 192, 255)),
    ));
}

fn paint_power_diamond_icon(painter: &egui::Painter, center: Pos2, size: f32) {
    let r = size * 0.48;
    let hex = vec![
        Pos2::new(center.x, center.y - r),
        Pos2::new(center.x + r * 0.86, center.y - r * 0.42),
        Pos2::new(center.x + r * 0.86, center.y + r * 0.42),
        Pos2::new(center.x, center.y + r),
        Pos2::new(center.x - r * 0.86, center.y + r * 0.42),
        Pos2::new(center.x - r * 0.86, center.y - r * 0.42),
    ];
    painter.add(Shape::convex_polygon(
        hex,
        Color32::from_rgb(28, 24, 34),
        Stroke::new((size * 0.09).max(1.3), Color32::from_rgb(226, 206, 174)),
    ));
    // Double downward gold-ivory chevron + center diamond pip
    let c = Color32::from_rgb(245, 220, 168);
    let sw = (size * 0.10).max(1.5);
    painter.add(Shape::line(
        vec![
            Pos2::new(center.x - r * 0.48, center.y - r * 0.05),
            Pos2::new(center.x, center.y + r * 0.36),
            Pos2::new(center.x + r * 0.48, center.y - r * 0.05),
        ],
        Stroke::new(sw, c),
    ));
    let pip = vec![
        Pos2::new(center.x, center.y - r * 0.48),
        Pos2::new(center.x + r * 0.22, center.y - r * 0.22),
        Pos2::new(center.x, center.y + r * 0.02),
        Pos2::new(center.x - r * 0.22, center.y - r * 0.22),
    ];
    painter.add(Shape::convex_polygon(pip, DUNGEONS_GOLD, Stroke::NONE));
}

fn paint_level_hex_icon(painter: &egui::Painter, center: Pos2, size: f32) {
    let r = size * 0.48;
    let hex = vec![
        Pos2::new(center.x, center.y - r),
        Pos2::new(center.x + r * 0.88, center.y - r * 0.44),
        Pos2::new(center.x + r * 0.88, center.y + r * 0.44),
        Pos2::new(center.x, center.y + r),
        Pos2::new(center.x - r * 0.88, center.y + r * 0.44),
        Pos2::new(center.x - r * 0.88, center.y - r * 0.44),
    ];
    painter.add(Shape::convex_polygon(
        hex,
        Color32::from_rgb(42, 22, 68),
        Stroke::new((size * 0.09).max(1.4), Color32::from_rgb(186, 108, 255)),
    ));
    painter.text(
        center,
        Align2::CENTER_CENTER,
        "LV",
        FontId::monospace((size * 0.36).clamp(8.0, 14.0)),
        Color32::WHITE,
    );
}

fn paint_chest_icon(painter: &egui::Painter, center: Pos2, size: f32) {
    let w = size * 0.72;
    let h = size * 0.66;
    let box_rect = Rect::from_center_size(center, egui::vec2(w, h));
    painter.rect_filled(box_rect, CornerRadius::same(1), Color32::from_rgb(168, 108, 44));
    let lid_rect = Rect::from_min_max(
        box_rect.min,
        Pos2::new(box_rect.max.x, box_rect.min.y + h * 0.38),
    );
    painter.rect_filled(lid_rect, CornerRadius::same(1), Color32::from_rgb(198, 134, 58));
    // Dark wooden chest seam
    let seam_y = box_rect.min.y + h * 0.38;
    painter.line_segment(
        [Pos2::new(box_rect.min.x, seam_y), Pos2::new(box_rect.max.x, seam_y)],
        Stroke::new(2.0, Color32::from_rgb(56, 32, 14)),
    );
    painter.rect_stroke(
        box_rect,
        CornerRadius::same(1),
        Stroke::new(1.8, Color32::from_rgb(42, 24, 10)),
        StrokeKind::Inside,
    );
    // Silver iron clasp latch
    let latch = Rect::from_center_size(
        Pos2::new(center.x, seam_y + h * 0.04),
        egui::vec2(w * 0.22, h * 0.28),
    );
    painter.rect_filled(latch, CornerRadius::ZERO, Color32::from_rgb(218, 224, 232));
    painter.rect_stroke(
        latch,
        CornerRadius::ZERO,
        Stroke::new(1.0, Color32::from_rgb(52, 54, 62)),
        StrokeKind::Inside,
    );
}

fn paint_potion_icon(painter: &egui::Painter, center: Pos2, size: f32, fill_frac: f32) {
    let s = size;
    // Cork stopper
    let cork = Rect::from_center_size(
        Pos2::new(center.x, center.y - s * 0.32),
        egui::vec2(s * 0.22, s * 0.14),
    );
    painter.rect_filled(cork, CornerRadius::ZERO, Color32::from_rgb(164, 114, 68));
    // Glass bottle neck
    let neck = Rect::from_center_size(
        Pos2::new(center.x, center.y - s * 0.20),
        egui::vec2(s * 0.28, s * 0.12),
    );
    painter.rect_filled(neck, CornerRadius::ZERO, Color32::from_rgb(168, 212, 235));
    // Rounded-square glass flask body
    let body = Rect::from_center_size(
        Pos2::new(center.x, center.y + s * 0.08),
        egui::vec2(s * 0.56, s * 0.52),
    );
    painter.rect_filled(body, CornerRadius::same(4), Color32::from_rgb(66, 98, 122));
    // Crimson healing liquid inside flask
    let liq_h = (body.height() - 6.0) * fill_frac.clamp(0.0, 1.0);
    if liq_h > 1.0 {
        let liq = Rect::from_min_max(
            Pos2::new(body.min.x + 3.0, body.max.y - 3.0 - liq_h),
            Pos2::new(body.max.x - 3.0, body.max.y - 3.0),
        );
        painter.rect_filled(liq, CornerRadius::same(2), Color32::from_rgb(232, 34, 54));
        // Liquid bright top crest
        painter.line_segment(
            [Pos2::new(liq.min.x + 1.0, liq.min.y + 1.0), Pos2::new(liq.max.x - 1.0, liq.min.y + 1.0)],
            Stroke::new(1.5, Color32::from_rgb(255, 132, 146)),
        );
    }
    painter.rect_stroke(
        body,
        CornerRadius::same(4),
        Stroke::new(1.8, Color32::from_rgb(194, 228, 246)),
        StrokeKind::Inside,
    );
    // Specular glass streak
    painter.line_segment(
        [
            Pos2::new(body.min.x + 5.0, body.min.y + 5.0),
            Pos2::new(body.min.x + 5.0, body.max.y - 8.0),
        ],
        Stroke::new(1.8, Color32::from_rgba_unmultiplied(255, 255, 255, 185)),
    );
}

fn paint_map_icon(painter: &egui::Painter, center: Pos2, size: f32) {
    let r = Rect::from_center_size(center, egui::vec2(size * 0.66, size * 0.62));
    painter.rect_filled(r, CornerRadius::same(1), Color32::from_rgb(218, 198, 152));
    // Mini green & brown map patches
    painter.rect_filled(
        Rect::from_min_size(r.min + egui::vec2(4.0, 4.0), egui::vec2(r.width() * 0.36, r.height() * 0.32)),
        CornerRadius::ZERO,
        Color32::from_rgb(112, 156, 86),
    );
    painter.rect_filled(
        Rect::from_min_size(
            Pos2::new(r.center().x, r.center().y),
            egui::vec2(r.width() * 0.32, r.height() * 0.28),
        ),
        CornerRadius::ZERO,
        Color32::from_rgb(162, 132, 92),
    );
    // Tiny dark trail + red X mark
    painter.line_segment(
        [r.min + egui::vec2(5.0, r.height() * 0.72), r.max - egui::vec2(6.0, r.height() * 0.66)],
        Stroke::new(1.3, Color32::from_rgb(92, 68, 42)),
    );
    painter.rect_stroke(
        r,
        CornerRadius::same(1),
        Stroke::new(1.8, Color32::from_rgb(94, 68, 38)),
        StrokeKind::Inside,
    );
}

fn paint_roll_chevrons_icon(painter: &egui::Painter, center: Pos2, size: f32, ready_frac: f32) {
    let ready = ready_frac >= 0.99;
    let col = if ready {
        Color32::from_rgb(68, 188, 255)
    } else {
        Color32::from_rgb(76, 102, 124)
    };
    let hi = if ready {
        Color32::from_rgb(164, 232, 255)
    } else {
        Color32::from_rgb(114, 136, 158)
    };
    let w = size * 0.24;
    let h = size * 0.30;
    for offset in [-size * 0.16, size * 0.12] {
        let cx = center.x + offset;
        let pts = vec![
            Pos2::new(cx - w * 0.6, center.y - h),
            Pos2::new(cx + w * 0.3, center.y - h),
            Pos2::new(cx + w, center.y),
            Pos2::new(cx + w * 0.3, center.y + h),
            Pos2::new(cx - w * 0.6, center.y + h),
            Pos2::new(cx + w * 0.1, center.y),
        ];
        // Split chevron into 2 convex quads so fill is 100% artifact-free
        let upper = vec![pts[0], pts[1], pts[2], pts[5]];
        let lower = vec![pts[5], pts[2], pts[3], pts[4]];
        painter.add(Shape::convex_polygon(upper, hi, Stroke::NONE));
        painter.add(Shape::convex_polygon(lower, col, Stroke::NONE));
        painter.add(Shape::closed_line(pts, Stroke::new(1.2, Color32::from_rgb(14, 34, 54))));
    }
}

fn paint_quiver_icon(painter: &egui::Painter, center: Pos2, size: f32) {
    let r = size * 0.48;
    // Octagonal dark iron shield
    let shield = vec![
        Pos2::new(center.x - r * 0.62, center.y - r * 0.92),
        Pos2::new(center.x + r * 0.62, center.y - r * 0.92),
        Pos2::new(center.x + r * 0.96, center.y - r * 0.42),
        Pos2::new(center.x + r * 0.88, center.y + r * 0.44),
        Pos2::new(center.x, center.y + r * 0.96),
        Pos2::new(center.x - r * 0.88, center.y + r * 0.44),
        Pos2::new(center.x - r * 0.96, center.y - r * 0.42),
    ];
    painter.add(Shape::convex_polygon(
        shield,
        Color32::from_rgb(30, 29, 38),
        Stroke::new(1.8, Color32::from_rgb(112, 110, 128)),
    ));
    // 3 vertical Minecraft arrows inside the quiver shield
    for (dx, dy) in [(-r * 0.34, 0.10), (0.0, -0.06), (r * 0.34, 0.10)] {
        let ax = center.x + dx;
        let top_y = center.y - r * 0.56 + r * dy;
        let bot_y = center.y + r * 0.52 + r * dy * 0.5;
        // Shaft
        painter.line_segment(
            [Pos2::new(ax, top_y + 4.0), Pos2::new(ax, bot_y)],
            Stroke::new(2.0, Color32::from_rgb(168, 122, 68)),
        );
        // Steel arrowhead
        painter.add(Shape::convex_polygon(
            vec![
                Pos2::new(ax, top_y - 2.0),
                Pos2::new(ax + 3.8, top_y + 5.5),
                Pos2::new(ax - 3.8, top_y + 5.5),
            ],
            Color32::from_rgb(218, 224, 234),
            Stroke::NONE,
        ));
        // White fletching
        painter.line_segment(
            [Pos2::new(ax - 3.0, bot_y + 1.0), Pos2::new(ax + 3.0, bot_y - 2.0)],
            Stroke::new(1.5, Color32::from_rgb(236, 238, 244)),
        );
    }
}

fn paint_artifact_icon(painter: &egui::Painter, center: Pos2, size: f32, kind: ArtifactKind) {
    let s = size;
    match kind {
        ArtifactKind::DeathCapMushroom => {
            // Cream stem
            painter.rect_filled(
                Rect::from_center_size(
                    Pos2::new(center.x, center.y + s * 0.22),
                    egui::vec2(s * 0.24, s * 0.32),
                ),
                CornerRadius::same(1),
                Color32::from_rgb(228, 212, 188),
            );
            // Iconic purple blocky cap
            let cap = Rect::from_center_size(
                Pos2::new(center.x, center.y - s * 0.08),
                egui::vec2(s * 0.64, s * 0.38),
            );
            painter.rect_filled(cap, CornerRadius::same(3), Color32::from_rgb(154, 48, 228));
            painter.rect_stroke(
                cap,
                CornerRadius::same(3),
                Stroke::new(1.5, Color32::from_rgb(76, 18, 124)),
                StrokeKind::Inside,
            );
            // Lavender spots
            for (sx, sy) in [(-0.16, -0.12), (0.14, -0.14), (0.02, -0.02)] {
                painter.rect_filled(
                    Rect::from_center_size(
                        Pos2::new(center.x + s * sx, center.y + s * sy),
                        egui::vec2(s * 0.11, s * 0.10),
                    ),
                    CornerRadius::ZERO,
                    Color32::from_rgb(236, 186, 255),
                );
            }
        }
        ArtifactKind::LightningRod => {
            // Dark iron staff core + jagged electric cyan bolt
            painter.line_segment(
                [
                    Pos2::new(center.x - s * 0.24, center.y + s * 0.30),
                    Pos2::new(center.x + s * 0.24, center.y - s * 0.30),
                ],
                Stroke::new(3.0, Color32::from_rgb(108, 118, 138)),
            );
            let bolt = vec![
                Pos2::new(center.x + s * 0.08, center.y - s * 0.36),
                Pos2::new(center.x - s * 0.18, center.y + s * 0.02),
                Pos2::new(center.x + s * 0.04, center.y + s * 0.02),
                Pos2::new(center.x - s * 0.10, center.y + s * 0.36),
            ];
            painter.add(Shape::line(bolt.clone(), Stroke::new(4.2, Color32::from_rgb(28, 168, 224))));
            painter.add(Shape::line(bolt, Stroke::new(2.0, Color32::from_rgb(196, 250, 255))));
        }
        ArtifactKind::ShockPowder => {
            // Leather pouch with glowing golden stun stars
            let pouch = Rect::from_center_size(
                Pos2::new(center.x, center.y + s * 0.08),
                egui::vec2(s * 0.48, s * 0.46),
            );
            painter.rect_filled(pouch, CornerRadius::same(4), Color32::from_rgb(138, 86, 114));
            painter.rect_stroke(
                pouch,
                CornerRadius::same(4),
                Stroke::new(1.5, Color32::from_rgb(64, 34, 52)),
                StrokeKind::Inside,
            );
            let tie = Rect::from_center_size(
                Pos2::new(center.x, center.y - s * 0.18),
                egui::vec2(s * 0.30, s * 0.12),
            );
            painter.rect_filled(tie, CornerRadius::same(1), DUNGEONS_GOLD);
            // Sparkle flash inside pouch
            painter.add(Shape::line(
                vec![
                    Pos2::new(center.x + s * 0.04, center.y - s * 0.06),
                    Pos2::new(center.x - s * 0.08, center.y + s * 0.09),
                    Pos2::new(center.x + s * 0.06, center.y + s * 0.09),
                    Pos2::new(center.x - s * 0.04, center.y + s * 0.22),
                ],
                Stroke::new(2.2, Color32::from_rgb(255, 232, 82)),
            ));
        }
        ArtifactKind::Harvester => {
            // Obsidian soul cube glowing cyan & violet
            let outer = Rect::from_center_size(center, egui::vec2(s * 0.54, s * 0.54));
            painter.rect_filled(outer, CornerRadius::same(2), Color32::from_rgb(38, 24, 62));
            painter.rect_stroke(
                outer,
                CornerRadius::same(2),
                Stroke::new(2.0, Color32::from_rgb(168, 92, 255)),
                StrokeKind::Inside,
            );
            let core = Rect::from_center_size(center, egui::vec2(s * 0.26, s * 0.26));
            painter.rect_filled(core, CornerRadius::same(2), DUNGEONS_SOUL_CYAN);
            painter.circle_filled(center, s * 0.08, Color32::WHITE);
        }
        ArtifactKind::BootsOfSwiftness => {
            // Twin emerald-teal winged boots
            for dx in [-s * 0.16, s * 0.16] {
                let boot = Rect::from_center_size(
                    Pos2::new(center.x + dx, center.y + s * 0.04),
                    egui::vec2(s * 0.24, s * 0.44),
                );
                painter.rect_filled(boot, CornerRadius::same(2), Color32::from_rgb(48, 198, 122));
                painter.rect_stroke(
                    boot,
                    CornerRadius::same(2),
                    Stroke::new(1.4, Color32::from_rgb(18, 72, 46)),
                    StrokeKind::Inside,
                );
                // Wing accent
                painter.line_segment(
                    [
                        Pos2::new(center.x + dx - s * 0.12, center.y - s * 0.08),
                        Pos2::new(center.x + dx + s * 0.16, center.y - s * 0.18),
                    ],
                    Stroke::new(2.0, Color32::from_rgb(232, 248, 255)),
                );
            }
        }
        ArtifactKind::IronHideAmulet => {
            // Hexagonal iron shield-amulet with glowing cyan core
            let r = s * 0.34;
            let pts = vec![
                Pos2::new(center.x, center.y - r),
                Pos2::new(center.x + r * 0.85, center.y - r * 0.35),
                Pos2::new(center.x + r * 0.65, center.y + r * 0.55),
                Pos2::new(center.x, center.y + r),
                Pos2::new(center.x - r * 0.65, center.y + r * 0.55),
                Pos2::new(center.x - r * 0.85, center.y - r * 0.35),
            ];
            painter.add(Shape::convex_polygon(
                pts,
                Color32::from_rgb(154, 172, 198),
                Stroke::new(1.8, Color32::from_rgb(56, 66, 84)),
            ));
            painter.circle_filled(center, s * 0.11, DUNGEONS_SOUL_CYAN);
        }
    }
}

fn paint_gear_icon(
    painter: &egui::Painter,
    center: Pos2,
    size: f32,
    slot: GearSlot,
    rarity: ItemRarity,
    item_name: &str,
    artifact_kind: Option<ArtifactKind>,
) {
    let s = size;
    let lower = item_name.to_ascii_lowercase();
    match slot {
        GearSlot::Artifact => {
            paint_artifact_icon(
                painter,
                center,
                size,
                artifact_kind.unwrap_or(ArtifactKind::Harvester),
            );
        }
        GearSlot::Melee => {
            let blade_col = if lower.contains("diamond") {
                Color32::from_rgb(76, 232, 242)
            } else if lower.contains("emerald") {
                Color32::from_rgb(66, 224, 118)
            } else if lower.contains("whirlwind") || lower.contains("axe") || rarity == ItemRarity::Unique {
                Color32::from_rgb(252, 168, 56)
            } else if rarity == ItemRarity::Rare {
                Color32::from_rgb(138, 214, 182)
            } else {
                Color32::from_rgb(206, 214, 228)
            };
            let blade_hi = Color32::from_rgba_unmultiplied(255, 255, 255, 165);
            if lower.contains("axe") {
                // Diagonal double-bit battle axe
                painter.line_segment(
                    [
                        Pos2::new(center.x - s * 0.30, center.y + s * 0.30),
                        Pos2::new(center.x + s * 0.28, center.y - s * 0.28),
                    ],
                    Stroke::new((s * 0.09).max(2.6), Color32::from_rgb(136, 92, 52)),
                );
                let head = vec![
                    Pos2::new(center.x - s * 0.04, center.y - s * 0.34),
                    Pos2::new(center.x + s * 0.34, center.y - s * 0.24),
                    Pos2::new(center.x + s * 0.32, center.y + s * 0.14),
                    Pos2::new(center.x - s * 0.06, center.y + s * 0.04),
                ];
                painter.add(Shape::convex_polygon(
                    head,
                    blade_col,
                    Stroke::new(1.5, Color32::from_rgb(44, 28, 18)),
                ));
            } else {
                // Iconic diagonal blocky Minecraft sword / claymore
                let tip = Pos2::new(center.x + s * 0.32, center.y - s * 0.32);
                let base = Pos2::new(center.x - s * 0.12, center.y + s * 0.12);
                painter.line_segment(
                    [base, tip],
                    Stroke::new((s * 0.16).max(4.5), Color32::from_rgb(26, 28, 36)),
                );
                painter.line_segment([base, tip], Stroke::new((s * 0.11).max(3.2), blade_col));
                painter.line_segment(
                    [base + egui::vec2(1.0, -1.0), tip + egui::vec2(-1.0, 1.0)],
                    Stroke::new(1.4, blade_hi),
                );
                // Crossguard
                painter.line_segment(
                    [
                        Pos2::new(center.x - s * 0.24, center.y + s * 0.0),
                        Pos2::new(center.x + s * 0.0, center.y + s * 0.24),
                    ],
                    Stroke::new((s * 0.10).max(2.8), DUNGEONS_GOLD),
                );
                // Grip & pommel
                painter.line_segment(
                    [
                        Pos2::new(center.x - s * 0.12, center.y + s * 0.12),
                        Pos2::new(center.x - s * 0.30, center.y + s * 0.30),
                    ],
                    Stroke::new((s * 0.09).max(2.6), Color32::from_rgb(112, 74, 42)),
                );
                painter.circle_filled(
                    Pos2::new(center.x - s * 0.31, center.y + s * 0.31),
                    (s * 0.06).max(2.2),
                    DUNGEONS_GOLD,
                );
            }
        }
        GearSlot::Ranged => {
            let wood = if lower.contains("phantom") {
                Color32::from_rgb(138, 112, 232)
            } else if rarity == ItemRarity::Unique {
                Color32::from_rgb(232, 134, 44)
            } else {
                Color32::from_rgb(164, 114, 62)
            };
            let accent = if lower.contains("phantom") {
                DUNGEONS_SOUL_CYAN
            } else {
                Color32::from_rgb(234, 236, 244)
            };
            // Curved bow limbs
            let bow = vec![
                Pos2::new(center.x - s * 0.26, center.y - s * 0.28),
                Pos2::new(center.x + s * 0.06, center.y - s * 0.24),
                Pos2::new(center.x + s * 0.24, center.y - s * 0.04),
                Pos2::new(center.x + s * 0.26, center.y + s * 0.26),
            ];
            painter.add(Shape::line(bow, Stroke::new((s * 0.09).max(2.8), wood)));
            // Bowstring
            painter.line_segment(
                [
                    Pos2::new(center.x - s * 0.25, center.y - s * 0.26),
                    Pos2::new(center.x + s * 0.25, center.y + s * 0.25),
                ],
                Stroke::new(1.3, Color32::from_rgb(218, 222, 230)),
            );
            // Notched arrow pointing up-right
            painter.line_segment(
                [
                    Pos2::new(center.x - s * 0.24, center.y + s * 0.24),
                    Pos2::new(center.x + s * 0.30, center.y - s * 0.30),
                ],
                Stroke::new(2.0, accent),
            );
            painter.add(Shape::convex_polygon(
                vec![
                    Pos2::new(center.x + s * 0.34, center.y - s * 0.34),
                    Pos2::new(center.x + s * 0.16, center.y - s * 0.28),
                    Pos2::new(center.x + s * 0.28, center.y - s * 0.16),
                ],
                accent,
                Stroke::NONE,
            ));
        }
        GearSlot::Armor => {
            let (plate, trim) = if lower.contains("renegade") {
                (Color32::from_rgb(174, 52, 58), DUNGEONS_GOLD)
            } else if lower.contains("wither") || lower.contains("grim") {
                (Color32::from_rgb(86, 62, 118), Color32::from_rgb(198, 128, 255))
            } else if lower.contains("scale") {
                (Color32::from_rgb(76, 156, 118), Color32::from_rgb(218, 202, 126))
            } else {
                (Color32::from_rgb(138, 146, 166), Color32::from_rgb(216, 186, 124))
            };
            // Shoulders / pauldrons
            let shoulders = Rect::from_center_size(
                Pos2::new(center.x, center.y - s * 0.14),
                egui::vec2(s * 0.68, s * 0.24),
            );
            painter.rect_filled(shoulders, CornerRadius::same(2), plate);
            // Torso cuirass
            let torso = Rect::from_center_size(
                Pos2::new(center.x, center.y + s * 0.08),
                egui::vec2(s * 0.44, s * 0.50),
            );
            painter.rect_filled(torso, CornerRadius::same(2), plate);
            // Collar notch
            painter.rect_filled(
                Rect::from_center_size(
                    Pos2::new(center.x, center.y - s * 0.22),
                    egui::vec2(s * 0.18, s * 0.12),
                ),
                CornerRadius::ZERO,
                Color32::from_rgb(24, 22, 32),
            );
            // Belt & gold buckle
            let belt = Rect::from_center_size(
                Pos2::new(center.x, center.y + s * 0.20),
                egui::vec2(s * 0.44, s * 0.10),
            );
            painter.rect_filled(belt, CornerRadius::ZERO, Color32::from_rgb(56, 36, 22));
            painter.rect_filled(
                Rect::from_center_size(belt.center(), egui::vec2(s * 0.13, s * 0.11)),
                CornerRadius::ZERO,
                trim,
            );
            painter.rect_stroke(
                torso,
                CornerRadius::same(2),
                Stroke::new(1.5, Color32::from_rgb(24, 22, 32)),
                StrokeKind::Inside,
            );
            painter.rect_stroke(
                shoulders,
                CornerRadius::same(2),
                Stroke::new(1.4, trim),
                StrokeKind::Inside,
            );
        }
    }
}

fn paint_category_icon(
    painter: &egui::Painter,
    center: Pos2,
    size: f32,
    cat: DungeonsInventoryCategory,
    col: Color32,
) {
    let s = size;
    match cat {
        DungeonsInventoryCategory::All => {
            // 3x3 crisp inventory grid icon (matches Image 4 top-left tab!)
            let step = s * 0.26;
            let cell = s * 0.17;
            for gx in -1..=1 {
                for gy in -1..=1 {
                    let r = Rect::from_center_size(
                        Pos2::new(center.x + gx as f32 * step, center.y + gy as f32 * step),
                        egui::vec2(cell, cell),
                    );
                    painter.rect_filled(r, CornerRadius::ZERO, col);
                }
            }
        }
        DungeonsInventoryCategory::Melee => {
            painter.line_segment(
                [
                    Pos2::new(center.x - s * 0.30, center.y + s * 0.30),
                    Pos2::new(center.x + s * 0.32, center.y - s * 0.32),
                ],
                Stroke::new(2.6, col),
            );
            painter.line_segment(
                [
                    Pos2::new(center.x - s * 0.22, center.y + s * 0.04),
                    Pos2::new(center.x - s * 0.04, center.y + s * 0.22),
                ],
                Stroke::new(2.2, col),
            );
        }
        DungeonsInventoryCategory::Ranged => {
            painter.add(Shape::line(
                vec![
                    Pos2::new(center.x - s * 0.24, center.y - s * 0.28),
                    Pos2::new(center.x + s * 0.20, center.y - s * 0.08),
                    Pos2::new(center.x + s * 0.24, center.y + s * 0.28),
                ],
                Stroke::new(2.2, col),
            ));
            painter.line_segment(
                [
                    Pos2::new(center.x - s * 0.24, center.y + s * 0.24),
                    Pos2::new(center.x + s * 0.28, center.y - s * 0.28),
                ],
                Stroke::new(1.8, col),
            );
        }
        DungeonsInventoryCategory::Armor => {
            // Helmet / Chestplate silhouette (matches Image 4 Armor tab!)
            let helm = Rect::from_center_size(center, egui::vec2(s * 0.62, s * 0.60));
            painter.rect_filled(helm, CornerRadius::same(2), col);
            painter.rect_filled(
                Rect::from_center_size(
                    Pos2::new(center.x, center.y + s * 0.06),
                    egui::vec2(s * 0.36, s * 0.14),
                ),
                CornerRadius::ZERO,
                Color32::from_rgb(24, 20, 30),
            );
        }
        DungeonsInventoryCategory::Artifacts => {
            // Potion/flask icon (matches Image 4 Artifacts tab!)
            let body = Rect::from_center_size(
                Pos2::new(center.x, center.y + s * 0.08),
                egui::vec2(s * 0.48, s * 0.44),
            );
            painter.rect_filled(body, CornerRadius::same(3), col);
            painter.rect_filled(
                Rect::from_center_size(
                    Pos2::new(center.x, center.y - s * 0.22),
                    egui::vec2(s * 0.22, s * 0.16),
                ),
                CornerRadius::ZERO,
                col,
            );
        }
    }
}

fn paint_enchantment_rune_icon(
    painter: &egui::Painter,
    center: Pos2,
    size: f32,
    kind: EnchantmentKind,
    active: bool,
) {
    let s = size;
    let main_col = if active {
        Color32::from_rgb(245, 224, 255)
    } else {
        Color32::from_rgb(174, 170, 194)
    };
    let accent = if active {
        DUNGEONS_GOLD
    } else {
        Color32::from_rgb(138, 124, 168)
    };
    match kind {
        EnchantmentKind::Sharpness => {
            painter.line_segment(
                [
                    Pos2::new(center.x - s * 0.28, center.y + s * 0.28),
                    Pos2::new(center.x + s * 0.30, center.y - s * 0.30),
                ],
                Stroke::new(3.0, main_col),
            );
            painter.line_segment(
                [
                    Pos2::new(center.x - s * 0.06, center.y - s * 0.26),
                    Pos2::new(center.x + s * 0.26, center.y + s * 0.06),
                ],
                Stroke::new(1.8, accent),
            );
        }
        EnchantmentKind::CriticalHit => {
            // Bold 4-point crit starburst
            for (dx, dy) in [(0.0, -0.34), (0.34, 0.0), (0.0, 0.34), (-0.34, 0.0)] {
                painter.line_segment(
                    [center, Pos2::new(center.x + s * dx, center.y + s * dy)],
                    Stroke::new(2.6, accent),
                );
            }
            painter.circle_filled(center, s * 0.11, main_col);
        }
        EnchantmentKind::Leeching => {
            let pts = vec![
                Pos2::new(center.x, center.y + s * 0.30),
                Pos2::new(center.x - s * 0.28, center.y - s * 0.02),
                Pos2::new(center.x - s * 0.15, center.y - s * 0.24),
                Pos2::new(center.x, center.y - s * 0.10),
                Pos2::new(center.x + s * 0.15, center.y - s * 0.24),
                Pos2::new(center.x + s * 0.28, center.y - s * 0.02),
            ];
            painter.add(Shape::convex_polygon(
                pts,
                if active { DUNGEONS_HEART_RED } else { Color32::from_rgb(168, 76, 92) },
                Stroke::new(1.2, main_col),
            ));
        }
        EnchantmentKind::Swirling => {
            painter.circle_stroke(center, s * 0.24, Stroke::new(2.2, accent));
            painter.line_segment(
                [
                    Pos2::new(center.x - s * 0.30, center.y),
                    Pos2::new(center.x + s * 0.30, center.y),
                ],
                Stroke::new(2.0, main_col),
            );
        }
        EnchantmentKind::Protection => {
            let r = s * 0.30;
            let shield = vec![
                Pos2::new(center.x - r * 0.8, center.y - r * 0.8),
                Pos2::new(center.x + r * 0.8, center.y - r * 0.8),
                Pos2::new(center.x + r * 0.7, center.y + r * 0.2),
                Pos2::new(center.x, center.y + r),
                Pos2::new(center.x - r * 0.7, center.y + r * 0.2),
            ];
            painter.add(Shape::convex_polygon(
                shield,
                Color32::from_rgb(82, 118, 172),
                Stroke::new(1.6, main_col),
            ));
        }
        EnchantmentKind::Swiftfooted => {
            for ox in [-s * 0.12, s * 0.10] {
                painter.add(Shape::line(
                    vec![
                        Pos2::new(center.x + ox - s * 0.10, center.y - s * 0.20),
                        Pos2::new(center.x + ox + s * 0.12, center.y),
                        Pos2::new(center.x + ox - s * 0.10, center.y + s * 0.20),
                    ],
                    Stroke::new(2.4, if active { DUNGEONS_SOUL_CYAN } else { main_col }),
                ));
            }
        }
    }
}

fn paint_beveled_stone_slot(
    painter: &egui::Painter,
    rect: Rect,
    rarity_tint: Option<Color32>,
    selected: bool,
) {
    // Deep recessed obsidian-charcoal backing
    painter.rect_filled(rect, CornerRadius::same(2), Color32::from_rgb(24, 22, 31));
    // Optional rarity inner glow gradient (matches Image 4 green Rare & orange Unique tiles!)
    if let Some(tint) = rarity_tint {
        let [r, g, b, _] = tint.to_array();
        let inner = rect.shrink(2.0);
        painter.rect_filled(
            inner,
            CornerRadius::same(1),
            Color32::from_rgba_unmultiplied(r, g, b, 34),
        );
        let lower_half = Rect::from_min_max(
            Pos2::new(inner.min.x, inner.center().y - inner.height() * 0.1),
            inner.max,
        );
        painter.rect_filled(
            lower_half,
            CornerRadius::same(1),
            Color32::from_rgba_unmultiplied(r, g, b, 52),
        );
    }
    // Inner top-left dark bevel shadow + bottom-right stone edge
    let inner = rect.shrink(2.0);
    painter.line_segment(
        [inner.left_top(), inner.right_top()],
        Stroke::new(1.2, Color32::from_rgba_unmultiplied(0, 0, 0, 150)),
    );
    painter.line_segment(
        [inner.left_top(), inner.left_bottom()],
        Stroke::new(1.2, Color32::from_rgba_unmultiplied(0, 0, 0, 150)),
    );
    // Stone frame or bright white selected frame
    if selected {
        painter.rect_stroke(
            rect,
            CornerRadius::same(2),
            Stroke::new(2.6, Color32::WHITE),
            StrokeKind::Inside,
        );
    } else {
        let border = rarity_tint.map_or(Color32::from_rgb(78, 74, 92), |c| {
            let [r, g, b, _] = c.to_array();
            Color32::from_rgba_unmultiplied(r, g, b, 210)
        });
        painter.rect_stroke(
            rect,
            CornerRadius::same(2),
            Stroke::new(1.6, border),
            StrokeKind::Inside,
        );
    }
    // Outer crisp black hairline
    painter.rect_stroke(
        rect.expand(0.5),
        CornerRadius::same(2),
        Stroke::new(1.0, Color32::from_rgb(10, 9, 14)),
        StrokeKind::Outside,
    );
}

fn paint_minecraft_green_button(
    ui: &mut Ui,
    size: egui::Vec2,
    label: &str,
    key_badge: Option<&str>,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let painter = ui.painter();
    let face = if response.is_pointer_button_down_on() {
        Color32::from_rgb(40, 145, 59)
    } else if response.hovered() {
        Color32::from_rgb(66, 202, 90)
    } else {
        Color32::from_rgb(52, 180, 75)
    };
    let top_hi = Color32::from_rgb(98, 232, 120);
    let bot_edge = Color32::from_rgb(27, 102, 41);

    painter.rect_filled(rect, CornerRadius::same(2), face);
    // Top chunky emerald bevel highlight
    painter.rect_filled(
        Rect::from_min_max(rect.min, Pos2::new(rect.max.x, rect.min.y + 3.5)),
        CornerRadius::ZERO,
        top_hi,
    );
    // Bottom chunky emerald shadow ledge
    painter.rect_filled(
        Rect::from_min_max(Pos2::new(rect.min.x, rect.max.y - 4.5), rect.max),
        CornerRadius::ZERO,
        bot_edge,
    );
    painter.rect_stroke(
        rect,
        CornerRadius::same(2),
        Stroke::new(1.6, Color32::from_rgb(14, 34, 18)),
        StrokeKind::Inside,
    );

    let text_x = if key_badge.is_some() {
        rect.center().x - 16.0
    } else {
        rect.center().x
    };
    paint_shadowed_text(
        painter,
        Pos2::new(text_x, rect.center().y - 1.0),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional((size.y * 0.34).clamp(12.0, 18.0)),
        Color32::WHITE,
    );
    if let Some(badge) = key_badge {
        let bw = (badge.len() as f32 * 7.2 + 10.0).max(22.0);
        paint_keycap(
            painter,
            Pos2::new(rect.max.x - bw * 0.5 - 12.0, rect.center().y - 1.0),
            bw,
            20.0,
            badge,
        );
    }
    response
}

fn paint_stone_button(
    ui: &mut Ui,
    size: egui::Vec2,
    label: &str,
    key_badge: Option<&str>,
    bright_border: bool,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let painter = ui.painter();
    let fill = if response.is_pointer_button_down_on() {
        Color32::from_rgb(20, 18, 28)
    } else if response.hovered() {
        Color32::from_rgb(44, 40, 58)
    } else {
        Color32::from_rgba_unmultiplied(24, 22, 32, 232)
    };
    let border = if bright_border || response.hovered() {
        Color32::from_rgb(236, 234, 244)
    } else {
        Color32::from_rgb(92, 88, 108)
    };

    painter.rect_filled(rect, CornerRadius::same(2), fill);
    painter.rect_stroke(
        rect,
        CornerRadius::same(2),
        Stroke::new(if bright_border { 2.0 } else { 1.4 }, border),
        StrokeKind::Inside,
    );
    let text_x = if let Some(badge) = key_badge {
        let bw = (badge.len() as f32 * 6.5 + 8.0).max(20.0);
        paint_keycap(
            painter,
            Pos2::new(rect.max.x - bw * 0.5 - 7.0, rect.center().y),
            bw,
            (size.y * 0.62).clamp(16.0, 21.0),
            badge,
        );
        rect.center().x - bw * 0.42
    } else {
        rect.center().x
    };
    paint_shadowed_text(
        painter,
        Pos2::new(text_x, rect.center().y),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional((size.y * 0.42).clamp(10.5, 14.5)),
        Color32::WHITE,
    );
    response
}

fn paint_hero_face_badge(painter: &egui::Painter, rect: Rect, skin_id: &str) {
    // Distinct authentic 8x8 blocky Minecraft portrait palettes per hero skin
    let (hair, skin, eye, accent) = match skin_id.to_ascii_lowercase().as_str() {
        "steve" => (
            Color32::from_rgb(66, 44, 26),
            Color32::from_rgb(198, 148, 114),
            Color32::from_rgb(74, 58, 152),
            Color32::from_rgb(44, 158, 174),
        ),
        "alex" => (
            Color32::from_rgb(212, 116, 48),
            Color32::from_rgb(234, 190, 156),
            Color32::from_rgb(66, 134, 62),
            Color32::from_rgb(92, 162, 64),
        ),
        "ari" => (
            Color32::from_rgb(186, 68, 42),
            Color32::from_rgb(214, 166, 128),
            Color32::from_rgb(56, 112, 162),
            Color32::from_rgb(232, 152, 46),
        ),
        "noor" => (
            Color32::from_rgb(34, 26, 28),
            Color32::from_rgb(142, 92, 62),
            Color32::from_rgb(44, 34, 40),
            Color32::from_rgb(174, 58, 72),
        ),
        "sunny" => (
            Color32::from_rgb(52, 34, 24),
            Color32::from_rgb(226, 178, 142),
            Color32::from_rgb(68, 96, 56),
            Color32::from_rgb(76, 164, 92),
        ),
        "zuri" => (
            Color32::from_rgb(28, 22, 24),
            Color32::from_rgb(112, 68, 44),
            Color32::from_rgb(38, 28, 32),
            Color32::from_rgb(188, 74, 64),
        ),
        "makena" => (
            Color32::from_rgb(42, 28, 26),
            Color32::from_rgb(122, 76, 48),
            Color32::from_rgb(52, 42, 58),
            Color32::from_rgb(236, 184, 58),
        ),
        "efe" => (
            Color32::from_rgb(122, 56, 168),
            Color32::from_rgb(166, 114, 82),
            Color32::from_rgb(154, 72, 228),
            Color32::from_rgb(224, 176, 54),
        ),
        _ => (
            // Default: Kai (warm tan skin, golden-brown hair, crimson headband/collar)
            Color32::from_rgb(164, 108, 52),
            Color32::from_rgb(226, 182, 144),
            Color32::from_rgb(52, 118, 92),
            Color32::from_rgb(206, 56, 62),
        ),
    };

    painter.rect_filled(rect, CornerRadius::same(2), skin);
    let u = rect.width() / 8.0;
    let v = rect.height() / 8.0;
    // Hair top + bangs
    painter.rect_filled(
        Rect::from_min_size(rect.min, egui::vec2(rect.width(), v * 2.4)),
        CornerRadius::ZERO,
        hair,
    );
    painter.rect_filled(
        Rect::from_min_size(rect.min, egui::vec2(u * 1.2, v * 4.0)),
        CornerRadius::ZERO,
        hair,
    );
    painter.rect_filled(
        Rect::from_min_size(Pos2::new(rect.max.x - u * 1.2, rect.min.y), egui::vec2(u * 1.2, v * 4.0)),
        CornerRadius::ZERO,
        hair,
    );
    // Headband / helmet trim accent line
    painter.rect_filled(
        Rect::from_min_size(Pos2::new(rect.min.x, rect.min.y + v * 1.8), egui::vec2(rect.width(), v * 0.75)),
        CornerRadius::ZERO,
        accent,
    );
    // Eyes (white + colored iris)
    for (ex, iris_dx) in [(1.5, 1.0), (5.0, 0.0)] {
        painter.rect_filled(
            Rect::from_min_size(Pos2::new(rect.min.x + u * ex, rect.min.y + v * 4.0), egui::vec2(u * 1.6, v * 1.1)),
            CornerRadius::ZERO,
            Color32::WHITE,
        );
        painter.rect_filled(
            Rect::from_min_size(
                Pos2::new(rect.min.x + u * (ex + iris_dx * 0.7), rect.min.y + v * 4.0),
                egui::vec2(u * 0.9, v * 1.1),
            ),
            CornerRadius::ZERO,
            eye,
        );
    }
    // Mouth / chin shadow
    painter.rect_filled(
        Rect::from_min_size(Pos2::new(rect.min.x + u * 2.8, rect.min.y + v * 6.0), egui::vec2(u * 2.4, v * 0.9)),
        CornerRadius::ZERO,
        Color32::from_rgba_unmultiplied(92, 52, 38, 170),
    );
    painter.rect_stroke(
        rect,
        CornerRadius::same(2),
        Stroke::new(1.5, Color32::from_rgb(18, 16, 24)),
        StrokeKind::Inside,
    );
}

fn paint_shield_heart(
    painter: &egui::Painter,
    center: Pos2,
    radius: f32,
    fill_frac: f32,
    hp_text: &str,
    time_s: f32,
) {
    // Authentic Minecraft Dungeons chunky hexagonal beveled shield-heart (Image 1!)
    let heart_poly = |r: f32| -> Vec<Pos2> {
        vec![
            Pos2::new(center.x, center.y + r * 0.96),
            Pos2::new(center.x - r * 0.96, center.y + r * 0.06),
            Pos2::new(center.x - r * 0.96, center.y - r * 0.42),
            Pos2::new(center.x - r * 0.48, center.y - r * 0.88),
            Pos2::new(center.x, center.y - r * 0.46),
            Pos2::new(center.x + r * 0.48, center.y - r * 0.88),
            Pos2::new(center.x + r * 0.96, center.y - r * 0.42),
            Pos2::new(center.x + r * 0.96, center.y + r * 0.06),
        ]
    };
    let draw_heart_filled = |p: &egui::Painter, r: f32, fill: Color32| {
        // Decompose concave top-notch heart into 2 crisp convex lobes so fill never spans the notch!
        let left_lobe = vec![
            Pos2::new(center.x, center.y + r * 0.96),
            Pos2::new(center.x - r * 0.96, center.y + r * 0.06),
            Pos2::new(center.x - r * 0.96, center.y - r * 0.42),
            Pos2::new(center.x - r * 0.48, center.y - r * 0.88),
            Pos2::new(center.x, center.y - r * 0.46),
        ];
        let right_lobe = vec![
            Pos2::new(center.x, center.y + r * 0.96),
            Pos2::new(center.x, center.y - r * 0.46),
            Pos2::new(center.x + r * 0.48, center.y - r * 0.88),
            Pos2::new(center.x + r * 0.96, center.y - r * 0.42),
            Pos2::new(center.x + r * 0.96, center.y + r * 0.06),
        ];
        p.add(Shape::convex_polygon(left_lobe, fill, Stroke::NONE));
        p.add(Shape::convex_polygon(right_lobe, fill, Stroke::NONE));
    };

    // Outer obsidian shadow + metallic iron shield bezel
    draw_heart_filled(painter, radius + 4.0, Color32::from_rgb(16, 15, 22));
    draw_heart_filled(painter, radius + 1.5, Color32::from_rgb(66, 64, 80));
    painter.add(Shape::closed_line(
        heart_poly(radius + 1.5),
        Stroke::new(1.5, Color32::from_rgb(108, 105, 128)),
    ));

    // Deep crimson heart cavity
    let inner_r = radius - 4.0;
    draw_heart_filled(painter, inner_r, DUNGEONS_HEART_DARK);

    // Animated wavy liquid-red HP fill clipped strictly to liquid level inside the heart
    let frac = fill_frac.clamp(0.0, 1.0);
    if frac > 0.01 {
        let top_y = center.y - inner_r * 0.88;
        let bot_y = center.y + inner_r * 0.96;
        let wave = (time_s * 4.2).sin() * 1.8 * (1.0 - frac).min(0.6);
        let fill_top = (bot_y - (bot_y - top_y) * frac + wave).clamp(top_y, bot_y);
        let clip = Rect::from_min_max(
            Pos2::new(center.x - inner_r - 2.0, fill_top),
            Pos2::new(center.x + inner_r + 2.0, bot_y + 2.0),
        );
        let clipped = painter.with_clip_rect(clip);
        draw_heart_filled(&clipped, inner_r, Color32::from_rgb(218, 30, 48));
        // Subtle brighter upper liquid sheen
        let sheen_clip = Rect::from_min_max(
            Pos2::new(center.x - inner_r, fill_top),
            Pos2::new(center.x + inner_r, (fill_top + 6.0).min(bot_y)),
        );
        let sheen = painter.with_clip_rect(sheen_clip);
        draw_heart_filled(&sheen, inner_r, Color32::from_rgb(248, 72, 86));
    }

    // Inner dark contour around heart cavity
    painter.add(Shape::closed_line(
        heart_poly(inner_r),
        Stroke::new(1.6, Color32::from_rgb(26, 12, 18)),
    ));

    // Huge crisp white HP integer centered inside the heart (matches Image 1 `264`!)
    paint_shadowed_text(
        painter,
        Pos2::new(center.x, center.y - 1.0),
        Align2::CENTER_CENTER,
        hp_text,
        FontId::proportional((radius * 0.62).clamp(16.0, 26.0)),
        Color32::WHITE,
    );
}

// ── Authentic Minecraft Dungeons UI Overlays (`egui 0.38`) ───────────────────

/// Draws the authentic **Minecraft Dungeons** Dark Forest Glade Title Menu overlay:
/// leaves the center wide open over the live 3D Hero beside the crackling campfire & tent,
/// with active Hero nameplate + 1-line lore + `SWITCH HERO [H]`, floating LV/PWR/Emerald badges
/// right beside the Hero, bottom-left stacked difficulty + green `PLAY MISSION` CTA, and
/// bottom-right utility buttons.
pub fn draw_dungeons_title_overlay(
    ui: &mut Ui,
    rect: Rect,
    engine: &DungeonsEngine,
) -> Option<DungeonsUiAction> {
    let mut action = None;
    let painter = ui.painter_at(rect);
    let (_, hero_name, hero_title) = engine.active_hero_info();
    let hero_desc = engine.active_hero_description();

    // Subtle edge-only vignette bands (keep center 100% open for the live 3D Dark Forest Glade!)
    let top_h = (rect.height() * 0.14).clamp(48.0, 96.0);
    painter.rect_filled(
        Rect::from_min_size(rect.min, egui::vec2(rect.width(), top_h)),
        CornerRadius::ZERO,
        Color32::from_rgba_unmultiplied(6, 7, 14, 115),
    );
    let bot_h = (rect.height() * 0.18).clamp(72.0, 132.0);
    painter.rect_filled(
        Rect::from_min_size(Pos2::new(rect.min.x, rect.max.y - bot_h), egui::vec2(rect.width(), bot_h)),
        CornerRadius::ZERO,
        Color32::from_rgba_unmultiplied(6, 7, 14, 130),
    );

    // ── Top-Left Stylized MINECRAFT DUNGEONS Emblem ──────────────────────────
    let logo_pos = rect.min + egui::vec2(24.0, 16.0);
    let mc_pill = Rect::from_min_size(logo_pos, egui::vec2(96.0, 18.0));
    painter.rect_filled(mc_pill, CornerRadius::same(2), Color32::from_rgba_unmultiplied(28, 26, 36, 215));
    painter.rect_stroke(
        mc_pill,
        CornerRadius::same(2),
        Stroke::new(1.2, Color32::from_rgb(206, 210, 224)),
        StrokeKind::Inside,
    );
    painter.text(
        mc_pill.center(),
        Align2::CENTER_CENTER,
        "MINECRAFT",
        FontId::monospace(10.5),
        Color32::WHITE,
    );
    paint_shadowed_text(
        &painter,
        logo_pos + egui::vec2(0.0, 20.0),
        Align2::LEFT_TOP,
        "DUNGEONS",
        FontId::proportional(28.0),
        DUNGEONS_GOLD,
    );
    paint_shadowed_text(
        &painter,
        logo_pos + egui::vec2(1.0, 50.0),
        Align2::LEFT_TOP,
        "CREEPER WOODS -> EMBER CITADEL",
        FontId::monospace(10.0),
        DUNGEONS_EMERALD,
    );

    // ── Top-Right Compact Dark Forest Glade Banner ───────────────────────────
    let top_pill_w = 312.0_f32.min(rect.width() * 0.44);
    let top_pill = Rect::from_min_size(
        Pos2::new(rect.max.x - top_pill_w - 22.0, rect.min.y + 18.0),
        egui::vec2(top_pill_w, 28.0),
    );
    painter.rect_filled(top_pill, CornerRadius::same(2), Color32::from_rgba_unmultiplied(14, 14, 22, 192));
    painter.rect_stroke(
        top_pill,
        CornerRadius::same(2),
        Stroke::new(1.0, Color32::from_rgba_unmultiplied(110, 108, 128, 130)),
        StrokeKind::Inside,
    );
    painter.text(
        top_pill.center(),
        Align2::CENTER_CENTER,
        "DARK FOREST GLADE  |  [H] SWITCH HERO  |  [I] GEAR",
        FontId::monospace(9.5),
        Color32::from_rgb(224, 222, 236),
    );

    // ── Right of Center Hero: Vertical Stack of LV / PWR / EMERALDS Badges ──
    let cx = rect.center().x;
    let cy = rect.center().y;
    let badge_x = (cx + 122.0).min(rect.max.x - 110.0);
    let badge_y0 = (cy - 48.0).clamp(rect.min.y + 92.0, rect.max.y - 215.0);
    let row_step = 34.0;
    // LV badge
    paint_level_hex_icon(&painter, Pos2::new(badge_x, badge_y0), 26.0);
    paint_shadowed_text(
        &painter,
        Pos2::new(badge_x + 20.0, badge_y0),
        Align2::LEFT_CENTER,
        format!("{}", engine.level),
        FontId::proportional(20.0),
        Color32::WHITE,
    );
    // Power badge
    paint_power_diamond_icon(&painter, Pos2::new(badge_x, badge_y0 + row_step), 26.0);
    paint_shadowed_text(
        &painter,
        Pos2::new(badge_x + 20.0, badge_y0 + row_step),
        Align2::LEFT_CENTER,
        format!("{}", engine.power_level()),
        FontId::proportional(20.0),
        Color32::WHITE,
    );
    // Emeralds badge
    paint_emerald_icon(&painter, Pos2::new(badge_x, badge_y0 + row_step * 2.0), 26.0);
    paint_shadowed_text(
        &painter,
        Pos2::new(badge_x + 20.0, badge_y0 + row_step * 2.0),
        Align2::LEFT_CENTER,
        format!("{}", engine.emeralds),
        FontId::proportional(20.0),
        Color32::WHITE,
    );

    // ── Below Center Hero: Nameplate + 1-Line Lore + White-Bordered SWITCH HERO [H] ──
    let plate_w = (rect.width() * 0.28).clamp(240.0, 336.0);
    let plate_h = 112.0;
    let plate_cy = (cy + rect.height() * 0.23).clamp(rect.min.y + 185.0, rect.max.y - 120.0);
    let plate_rect = Rect::from_center_size(Pos2::new(cx, plate_cy), egui::vec2(plate_w, plate_h));
    egui::Area::new(ui.scope_id().with("dungeons_title_hero_plate"))
        .order(egui::Order::Foreground)
        .fixed_pos(plate_rect.min)
        .show(ui.ctx(), |ui| {
            egui::Frame::NONE
                .fill(Color32::from_rgba_unmultiplied(15, 14, 22, 214))
                .stroke(Stroke::new(1.2, Color32::from_rgb(76, 70, 96)))
                .corner_radius(CornerRadius::same(3))
                .inner_margin(egui::Margin::symmetric(14, 8))
                .show(ui, |ui| {
                    let inner_w = plate_w - 28.0;
                    ui.set_min_width(inner_w);
                    ui.set_max_width(inner_w);
                    ui.vertical_centered(|ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(hero_name.to_uppercase())
                                    .size(15.5)
                                    .strong()
                                    .color(DUNGEONS_GOLD),
                            );
                            ui.label(
                                RichText::new(format!("  |  {hero_title}"))
                                    .size(11.0)
                                    .strong()
                                    .color(DUNGEONS_EMERALD),
                            );
                        });
                        ui.add_space(2.0);
                        ui.add(
                            egui::Label::new(
                                RichText::new(hero_desc)
                                    .size(10.5)
                                    .color(Color32::from_rgb(220, 218, 232)),
                            )
                            .wrap(),
                        );
                        ui.add_space(6.0);
                        if paint_stone_button(
                            ui,
                            egui::vec2((inner_w * 0.72).clamp(176.0, 210.0), 30.0),
                            "SWITCH HERO",
                            Some("H"),
                            true,
                        )
                        .clicked()
                        {
                            action = Some(DungeonsUiAction::OpenHeroSelect);
                        }
                    });
                });
        });

    // ── Bottom-Left Signature Stacked Green Difficulty + PLAY MISSION CTA ────
    let cta_pos = Pos2::new(rect.min.x + 28.0, (rect.max.y - 122.0).max(rect.min.y + 100.0));
    egui::Area::new(ui.scope_id().with("dungeons_title_play_cta"))
        .order(egui::Order::Foreground)
        .fixed_pos(cta_pos)
        .show(ui.ctx(), |ui| {
            ui.spacing_mut().item_spacing = egui::vec2(0.0, 0.0);
            ui.vertical(|ui| {
                // Top dark-green difficulty selector bar (#256E33)
                let (bar_rect, _) = ui.allocate_exact_size(egui::vec2(236.0, 34.0), Sense::hover());
                let p = ui.painter();
                p.rect_filled(bar_rect, CornerRadius::same(2), Color32::from_rgb(37, 110, 51));
                p.rect_filled(
                    Rect::from_min_max(bar_rect.min, Pos2::new(bar_rect.max.x, bar_rect.min.y + 2.5)),
                    CornerRadius::ZERO,
                    Color32::from_rgb(64, 152, 78),
                );
                p.rect_stroke(
                    bar_rect,
                    CornerRadius::same(2),
                    Stroke::new(1.4, Color32::from_rgb(14, 38, 18)),
                    StrokeKind::Inside,
                );
                let prev_rect = Rect::from_min_size(
                    bar_rect.min + egui::vec2(6.0, 5.0),
                    egui::vec2(26.0, 24.0),
                );
                let next_rect = Rect::from_min_size(
                    Pos2::new(bar_rect.max.x - 32.0, bar_rect.min.y + 5.0),
                    egui::vec2(26.0, 24.0),
                );
                let prev_resp = ui.interact(
                    prev_rect,
                    ui.scope_id().with("diff_prev"),
                    Sense::click(),
                );
                let next_resp = ui.interact(
                    next_rect,
                    ui.scope_id().with("diff_next"),
                    Sense::click(),
                );
                for (r, resp, lbl) in [(prev_rect, &prev_resp, "<"), (next_rect, &next_resp, ">")] {
                    p.rect_filled(
                        r,
                        CornerRadius::same(2),
                        if resp.hovered() {
                            Color32::from_rgb(46, 52, 54)
                        } else {
                            Color32::from_rgb(24, 30, 28)
                        },
                    );
                    p.rect_stroke(
                        r,
                        CornerRadius::same(2),
                        Stroke::new(1.1, Color32::from_rgb(138, 170, 146)),
                        StrokeKind::Inside,
                    );
                    p.text(r.center(), Align2::CENTER_CENTER, lbl, FontId::monospace(12.0), Color32::WHITE);
                }
                if prev_resp.clicked() {
                    action = Some(DungeonsUiAction::CycleDifficulty(-1));
                }
                if next_resp.clicked() {
                    action = Some(DungeonsUiAction::CycleDifficulty(1));
                }
                paint_shadowed_text(
                    p,
                    bar_rect.center(),
                    Align2::CENTER_CENTER,
                    engine.config.difficulty.label().to_uppercase(),
                    FontId::monospace(11.5),
                    Color32::WHITE,
                );

                // Chunky 3D beveled Minecraft Emerald PLAY MISSION CTA
                if paint_minecraft_green_button(
                    ui,
                    egui::vec2(236.0, 54.0),
                    "PLAY MISSION",
                    Some("ENT"),
                )
                .clicked()
                {
                    action = Some(DungeonsUiAction::StartRun);
                }
            });
        });

    // ── Bottom-Right Utility Strip ───────────────────────────────────────────
    let util_w = 468.0_f32.min((rect.width() - 296.0).max(240.0));
    let util_pos = Pos2::new(rect.max.x - util_w - 22.0, rect.max.y - 52.0);
    egui::Area::new(ui.scope_id().with("dungeons_title_utils"))
        .order(egui::Order::Foreground)
        .fixed_pos(util_pos)
        .show(ui.ctx(), |ui| {
            ui.set_min_width(util_w);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if paint_stone_button(ui, egui::vec2(92.0, 32.0), "Exit", Some("Esc"), false).clicked() {
                    action = Some(DungeonsUiAction::BackToEditor);
                }
                if paint_stone_button(ui, egui::vec2(104.0, 32.0), "UI Designer", None, false).clicked() {
                    action = Some(DungeonsUiAction::OpenUiDesigner);
                }
                if paint_stone_button(ui, egui::vec2(106.0, 32.0), "Controls", Some("?"), false).clicked() {
                    action = Some(DungeonsUiAction::ToggleControls);
                }
                if paint_stone_button(ui, egui::vec2(138.0, 32.0), "Camp & Gear", Some("I"), false)
                    .clicked()
                {
                    action = Some(DungeonsUiAction::OpenInventory);
                }
            });
        });

    action
}

/// Draws the Live 3D **Minecraft Dungeons** Hero Selector overlay over the open Dark Forest
/// Campfire Glade (ZERO 2D center card or opaque center backdrop):
/// - Subtle edge-only screen vignette keeping the animated 3D Hero & campfire unobstructed
/// - Top-center `SELECT YOUR HERO` title + control hint subtitle
/// - Left `Statistics of <Hero>` translucent obsidian card (235px)
/// - Right Hero Bio, Showcase Pose pill & LV/PWR/Emeralds translucent obsidian card (275px)
/// - Flanking circular `<` and `>` cyclers beside the live 3D Hero
/// - Bottom-center 9-Hero portrait strip + chunky beveled green `SELECT HERO [ENT]` CTA + `Back [Esc]`
pub fn draw_dungeons_hero_select_overlay(
    ui: &mut Ui,
    rect: Rect,
    engine: &DungeonsEngine,
    _hero_preview_tex: Option<TextureId>,
) -> Option<DungeonsUiAction> {
    let mut action = None;
    let painter = ui.painter_at(rect);
    let active_idx = engine.active_hero_index();
    let (_, hero_name, hero_title) = engine.active_hero_info();
    let hero_desc = engine.active_hero_description();
    let hero_action_label = engine.active_hero_action_label();
    let cx = rect.center().x;

    // Subtle edge-only border vignettes (NEVER cover the center live 3D Dark Forest Glade!)
    let top_h = (rect.height() * 0.12).clamp(52.0, 86.0);
    painter.rect_filled(
        Rect::from_min_size(rect.min, egui::vec2(rect.width(), top_h)),
        CornerRadius::ZERO,
        Color32::from_rgba_unmultiplied(6, 7, 14, 128),
    );
    let bot_h = (rect.height() * 0.21).clamp(112.0, 154.0);
    painter.rect_filled(
        Rect::from_min_size(Pos2::new(rect.min.x, rect.max.y - bot_h), egui::vec2(rect.width(), bot_h)),
        CornerRadius::ZERO,
        Color32::from_rgba_unmultiplied(6, 7, 14, 142),
    );
    let side_w = (rect.width() * 0.06).clamp(24.0, 72.0);
    let mid_h = (rect.height() - top_h - bot_h).max(0.0);
    painter.rect_filled(
        Rect::from_min_size(Pos2::new(rect.min.x, rect.min.y + top_h), egui::vec2(side_w, mid_h)),
        CornerRadius::ZERO,
        Color32::from_rgba_unmultiplied(6, 7, 14, 72),
    );
    painter.rect_filled(
        Rect::from_min_size(
            Pos2::new(rect.max.x - side_w, rect.min.y + top_h),
            egui::vec2(side_w, mid_h),
        ),
        CornerRadius::ZERO,
        Color32::from_rgba_unmultiplied(6, 7, 14, 72),
    );

    // ── Top-Center Minimal Title ─────────────────────────────────────────────
    paint_shadowed_text(
        &painter,
        Pos2::new(cx, rect.min.y + 16.0),
        Align2::CENTER_TOP,
        "SELECT YOUR HERO",
        FontId::proportional(22.0),
        DUNGEONS_GOLD,
    );
    paint_shadowed_text(
        &painter,
        Pos2::new(cx, rect.min.y + 44.0),
        Align2::CENTER_TOP,
        "SCROLL WHEEL  |  < >  |  CLICK BELOW",
        FontId::monospace(10.5),
        Color32::from_rgb(218, 214, 232),
    );

    // ── Left Panel: Translucent Obsidian Statistics Card (235px wide) ────────
    let stats_w = 235.0;
    let side_top = (rect.min.y + 78.0).min(rect.center().y - 120.0).max(rect.min.y + 64.0);
    let stats_pos = Pos2::new(rect.min.x + 22.0, side_top);
    egui::Area::new(ui.scope_id().with("dungeons_hero_stats_card"))
        .order(egui::Order::Foreground)
        .fixed_pos(stats_pos)
        .show(ui.ctx(), |ui| {
            egui::Frame::NONE
                .fill(Color32::from_rgba_unmultiplied(14, 14, 22, 206))
                .stroke(Stroke::new(1.4, Color32::from_rgb(84, 78, 106)))
                .corner_radius(CornerRadius::same(3))
                .inner_margin(egui::Margin::same(14))
                .show(ui, |ui| {
                    ui.set_min_width(stats_w - 28.0);
                    ui.set_max_width(stats_w - 28.0);
                    ui.label(
                        RichText::new(format!("Statistics of {hero_name}"))
                            .size(14.5)
                            .strong()
                            .color(Color32::WHITE),
                    );
                    ui.add_space(5.0);
                    ui.separator();
                    ui.add_space(5.0);
                    let rows: [(&str, String, Color32); 9] = [
                        ("Class", hero_title.to_string(), DUNGEONS_EMERALD),
                        ("Power Level", format!("{}", engine.power_level()), DUNGEONS_GOLD),
                        ("Hero Level", format!("{}", engine.level), DUNGEONS_XP_PURPLE),
                        ("Enemies Slain", format!("{}", engine.enemies_slain), Color32::WHITE),
                        ("Bosses Defeated", format!("{}", engine.bosses_defeated), DUNGEONS_UNIQUE),
                        ("Chests Opened", format!("{}", engine.chests_opened), DUNGEONS_GOLD),
                        ("Emeralds Earned", format!("{}", engine.emeralds_earned), DUNGEONS_EMERALD),
                        ("Enchantment Pts", format!("{}", engine.enchantment_points), DUNGEONS_XP_PURPLE),
                        ("Difficulty", engine.config.difficulty.label().into(), Color32::WHITE),
                    ];
                    for (k, v, col) in rows {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(k).size(11.0).color(DUNGEONS_TEXT_DIM));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                ui.label(RichText::new(v).size(11.0).strong().color(col));
                            });
                        });
                    }
                });
        });

    // ── Right Panel: Hero Bio, Showcase Pose Pill & LV/PWR/Emeralds (275px) ──
    let bio_w = 275.0;
    let bio_pos = Pos2::new((rect.max.x - bio_w - 22.0).max(rect.min.x + stats_w + 140.0), side_top);
    egui::Area::new(ui.scope_id().with("dungeons_hero_bio_card"))
        .order(egui::Order::Foreground)
        .fixed_pos(bio_pos)
        .show(ui.ctx(), |ui| {
            egui::Frame::NONE
                .fill(Color32::from_rgba_unmultiplied(14, 14, 22, 206))
                .stroke(Stroke::new(1.4, Color32::from_rgb(122, 98, 62)))
                .corner_radius(CornerRadius::same(3))
                .inner_margin(egui::Margin::same(14))
                .show(ui, |ui| {
                    let inner_w = bio_w - 28.0;
                    ui.set_min_width(inner_w);
                    ui.set_max_width(inner_w);

                    ui.label(
                        RichText::new(hero_name.to_uppercase())
                            .size(22.0)
                            .strong()
                            .color(DUNGEONS_GOLD),
                    );
                    ui.label(
                        RichText::new(hero_title)
                            .size(12.0)
                            .strong()
                            .color(DUNGEONS_EMERALD),
                    );
                    ui.add_space(6.0);
                    ui.separator();
                    ui.add_space(6.0);

                    // Hero Lore Description
                    ui.add(
                        egui::Label::new(
                            RichText::new(hero_desc)
                                .size(12.0)
                                .color(Color32::from_rgb(232, 228, 240)),
                        )
                        .wrap(),
                    );
                    ui.add_space(10.0);

                    // Live Pose Badge (purple/gold pill)
                    egui::Frame::NONE
                        .fill(Color32::from_rgba_unmultiplied(58, 28, 102, 225))
                        .stroke(Stroke::new(1.2, DUNGEONS_GOLD))
                        .corner_radius(CornerRadius::same(12))
                        .inner_margin(egui::Margin::symmetric(10, 4))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(format!("Showcase: {hero_action_label}"))
                                    .size(10.5)
                                    .strong()
                                    .color(Color32::from_rgb(248, 226, 152)),
                            );
                        });
                    ui.add_space(12.0);

                    // Crisp Painted LV / PWR / Emeralds Row
                    let (row_rect, _) =
                        ui.allocate_exact_size(egui::vec2(inner_w, 32.0), Sense::hover());
                    let rp = ui.painter();
                    rp.rect_filled(
                        row_rect,
                        CornerRadius::same(2),
                        Color32::from_rgba_unmultiplied(24, 21, 34, 220),
                    );
                    rp.rect_stroke(
                        row_rect,
                        CornerRadius::same(2),
                        Stroke::new(1.0, Color32::from_rgb(68, 64, 86)),
                        StrokeKind::Inside,
                    );
                    let rcy = row_rect.center().y;
                    let col_w = inner_w / 3.0;
                    // LV
                    let x0 = row_rect.min.x + 16.0;
                    paint_level_hex_icon(rp, Pos2::new(x0, rcy), 20.0);
                    paint_shadowed_text(
                        rp,
                        Pos2::new(x0 + 14.0, rcy),
                        Align2::LEFT_CENTER,
                        format!("{}", engine.level),
                        FontId::proportional(15.0),
                        Color32::WHITE,
                    );
                    // PWR
                    let x1 = row_rect.min.x + col_w + 14.0;
                    paint_power_diamond_icon(rp, Pos2::new(x1, rcy), 20.0);
                    paint_shadowed_text(
                        rp,
                        Pos2::new(x1 + 14.0, rcy),
                        Align2::LEFT_CENTER,
                        format!("{}", engine.power_level()),
                        FontId::proportional(15.0),
                        DUNGEONS_GOLD,
                    );
                    // Emeralds
                    let x2 = row_rect.min.x + col_w * 2.0 + 12.0;
                    paint_emerald_icon(rp, Pos2::new(x2, rcy), 20.0);
                    paint_shadowed_text(
                        rp,
                        Pos2::new(x2 + 14.0, rcy),
                        Align2::LEFT_CENTER,
                        format!("{}", engine.emeralds),
                        FontId::proportional(15.0),
                        DUNGEONS_EMERALD,
                    );
                });
        });

    // ── Flanking Circular < and > Buttons beside Live 3D Hero ────────────────
    let stage_cy = (rect.center().y - 24.0).clamp(rect.min.y + 150.0, rect.max.y - 190.0);
    let left_clear_min = rect.min.x + 22.0 + stats_w + 34.0;
    let right_clear_max = bio_pos.x - 34.0;
    let desired_offset = ((rect.width() - stats_w - bio_w - 100.0) * 0.28).clamp(112.0, 196.0);
    let left_arrow_x = (cx - desired_offset).max(left_clear_min).min(cx - 80.0);
    let right_arrow_x = (cx + desired_offset).min(right_clear_max).max(cx + 80.0);
    for (dir, label, salt, btn_x) in [
        (-1i32, "<", "hero_prev", left_arrow_x),
        (1i32, ">", "hero_next", right_arrow_x),
    ] {
        let btn_center = Pos2::new(btn_x, stage_cy);
        let btn_rect = Rect::from_center_size(btn_center, egui::vec2(46.0, 46.0));
        egui::Area::new(ui.scope_id().with(salt))
            .order(egui::Order::Foreground)
            .fixed_pos(btn_rect.min)
            .show(ui.ctx(), |ui| {
                let (r, resp) = ui.allocate_exact_size(egui::vec2(46.0, 46.0), Sense::click());
                let p = ui.painter();
                p.circle_filled(
                    r.center(),
                    21.0,
                    if resp.hovered() {
                        Color32::from_rgb(52, 46, 72)
                    } else {
                        Color32::from_rgba_unmultiplied(16, 15, 24, 216)
                    },
                );
                p.circle_stroke(
                    r.center(),
                    21.0,
                    Stroke::new(2.0, if resp.hovered() { DUNGEONS_GOLD } else { Color32::WHITE }),
                );
                p.text(
                    r.center(),
                    Align2::CENTER_CENTER,
                    label,
                    FontId::monospace(20.0),
                    Color32::WHITE,
                );
                if resp.clicked() {
                    action = Some(DungeonsUiAction::CycleHero(dir));
                }
            });
    }

    // ── Bottom-Center 9-Hero Quick-Select Portrait Strip ─────────────────────
    let tile_w = ((rect.width() - 220.0) / 9.0).clamp(52.0, 74.0);
    let tile_h = 62.0;
    let strip_w = tile_w * 9.0 + 8.0 * 6.0;
    let strip_y = (rect.max.y - tile_h - 62.0).max(rect.min.y + 180.0);
    let strip_pos = Pos2::new((cx - strip_w * 0.5).max(rect.min.x + 116.0), strip_y);
    egui::Area::new(ui.scope_id().with("dungeons_hero_quick_strip"))
        .order(egui::Order::Foreground)
        .fixed_pos(strip_pos)
        .show(ui.ctx(), |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                for (idx, &(sid, sname, _)) in DUNGEONS_HERO_SKINS.iter().enumerate() {
                    let is_sel = idx == active_idx;
                    let (t_rect, resp) =
                        ui.allocate_exact_size(egui::vec2(tile_w, tile_h), Sense::click());
                    let p = ui.painter();
                    paint_beveled_stone_slot(
                        p,
                        t_rect,
                        if is_sel { Some(DUNGEONS_EMERALD) } else { None },
                        is_sel,
                    );
                    if is_sel {
                        p.rect_stroke(
                            t_rect.expand(1.5),
                            CornerRadius::same(3),
                            Stroke::new(2.0, DUNGEONS_EMERALD),
                            StrokeKind::Outside,
                        );
                    }
                    let face_sz = (tile_w * 0.54).clamp(26.0, 34.0);
                    let f_rect = Rect::from_center_size(
                        Pos2::new(t_rect.center().x, t_rect.min.y + face_sz * 0.5 + 6.0),
                        egui::vec2(face_sz, face_sz),
                    );
                    paint_hero_face_badge(p, f_rect, sid);
                    p.text(
                        Pos2::new(t_rect.center().x, t_rect.max.y - 10.0),
                        Align2::CENTER_CENTER,
                        sname,
                        FontId::monospace(9.5),
                        if is_sel { Color32::WHITE } else { DUNGEONS_COMMON },
                    );
                    if resp.clicked() {
                        action = Some(DungeonsUiAction::SelectHeroSkin(idx));
                    }
                }
            });
        });

    // ── Bottom-Center Chunky Beveled Minecraft Green SELECT HERO [ENT] CTA ──
    let cta_w = 216.0;
    let cta_h = 40.0;
    let select_pos = Pos2::new(cx - cta_w * 0.5, (rect.max.y - cta_h - 14.0).max(strip_y + tile_h + 6.0));
    egui::Area::new(ui.scope_id().with("dungeons_hero_select_cta"))
        .order(egui::Order::Foreground)
        .fixed_pos(select_pos)
        .show(ui.ctx(), |ui| {
            if paint_minecraft_green_button(ui, egui::vec2(cta_w, cta_h), "SELECT HERO", Some("ENT"))
                .clicked()
            {
                action = Some(DungeonsUiAction::CloseModal);
            }
        });

    // ── Bottom-Left Back [Esc] Button ────────────────────────────────────────
    let back_pos = Pos2::new(rect.min.x + 24.0, rect.max.y - 46.0);
    egui::Area::new(ui.scope_id().with("dungeons_hero_select_back"))
        .order(egui::Order::Foreground)
        .fixed_pos(back_pos)
        .show(ui.ctx(), |ui| {
            if paint_stone_button(ui, egui::vec2(88.0, 32.0), "Back", Some("Esc"), false).clicked() {
                action = Some(DungeonsUiAction::CloseModal);
            }
        });

    action
}

/// Draws the authentic *Minecraft Dungeons* gameplay HUD (Matches Image 1 + Image 5!):
/// - Bottom-center obsidian beveled action bar (`[I]` Chest, 3 Artifact slots `[1][2][3]` + cyan Souls bar,
///   massive overlapping beveled **Shield-Heart** with wavy liquid-red fill + huge white HP integer +
///   `LV` & purple XP bar underneath, Healing Potion `[E]`, clickable Map `[M]`, glowing sky-blue
///   Dodge Roll `>>`, octagonal Quiver `[RMB]` with arrow count, and Emerald crystal counter)
/// - Semi-transparent floating architectural **Minimap** respecting `minimap_corner` & `minimap_opacity`
/// - Top-right compact **Hero Plate** (`Avatar + Hero Name + GEAR [I]`)
/// - Top-center **Boss Health Bar** & bottom-above-bar interaction prompt
pub fn draw_dungeons_hud_overlay(
    ui: &mut Ui,
    rect: Rect,
    engine: &DungeonsEngine,
) -> Option<DungeonsUiAction> {
    let mut action = None;
    let painter = ui.painter_at(rect);

    // Damage vignette flash
    if engine.hurt_flash > 0.01 {
        let alpha = (engine.hurt_flash * 105.0).clamp(0.0, 120.0) as u8;
        painter.rect_filled(
            rect,
            CornerRadius::ZERO,
            Color32::from_rgba_unmultiplied(220, 26, 40, alpha),
        );
    }

    // ── Top-Center Boss Health Bar (when Redstone Golem active) ──────────────
    if let Some(boss) = engine.active_boss() {
        let bw = (rect.width() * 0.42).clamp(240.0, 460.0);
        let boss_rect = Rect::from_center_size(
            Pos2::new(rect.center().x, rect.min.y + 32.0),
            egui::vec2(bw, 36.0),
        );
        painter.rect_filled(boss_rect, CornerRadius::same(3), DUNGEONS_BG);
        painter.rect_stroke(
            boss_rect,
            CornerRadius::same(3),
            Stroke::new(1.8, DUNGEONS_UNIQUE),
            StrokeKind::Inside,
        );
        paint_shadowed_text(
            &painter,
            Pos2::new(boss_rect.center().x, boss_rect.min.y + 4.0),
            Align2::CENTER_TOP,
            format!(
                "BOSS: {}  PHASE {}  ({:.0}/{:.0})",
                boss.name.to_uppercase(),
                boss.boss_phase,
                boss.hp,
                boss.max_hp
            ),
            FontId::monospace(10.5),
            DUNGEONS_GOLD,
        );
        let fill_bg = Rect::from_min_max(
            Pos2::new(boss_rect.min.x + 8.0, boss_rect.min.y + 20.0),
            Pos2::new(boss_rect.max.x - 8.0, boss_rect.max.y - 6.0),
        );
        painter.rect_filled(fill_bg, CornerRadius::same(2), Color32::from_rgb(48, 16, 24));
        let frac = (boss.hp / boss.max_hp.max(1.0)).clamp(0.0, 1.0);
        painter.rect_filled(
            Rect::from_min_size(fill_bg.min, egui::vec2(fill_bg.width() * frac, fill_bg.height())),
            CornerRadius::same(2),
            Color32::from_rgb(232, 46, 62),
        );
    }

    // ── Top-Right Compact Hero Plate (Matches Image 1 top-right!) ────────────
    let (hero_id, hero_name, _) = engine.active_hero_info();
    let plate_w = 278.0_f32.min(rect.width() * 0.45);
    let plate_pos = Pos2::new(rect.max.x - plate_w - 14.0, rect.min.y + 14.0);
    egui::Area::new(ui.scope_id().with("dungeons_hud_hero_plate"))
        .order(egui::Order::Foreground)
        .fixed_pos(plate_pos)
        .show(ui.ctx(), |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                // Hero avatar + name pill
                let (av_rect, _) = ui.allocate_exact_size(egui::vec2(118.0, 32.0), Sense::hover());
                let p = ui.painter();
                p.rect_filled(
                    av_rect,
                    CornerRadius::same(2),
                    Color32::from_rgba_unmultiplied(16, 15, 22, 205),
                );
                p.rect_stroke(
                    av_rect,
                    CornerRadius::same(2),
                    Stroke::new(1.2, Color32::from_rgb(66, 64, 82)),
                    StrokeKind::Inside,
                );
                paint_hero_face_badge(
                    p,
                    Rect::from_min_size(av_rect.min + egui::vec2(3.0, 3.0), egui::vec2(26.0, 26.0)),
                    hero_id,
                );
                paint_shadowed_text(
                    p,
                    Pos2::new(av_rect.min.x + 36.0, av_rect.center().y),
                    Align2::LEFT_CENTER,
                    hero_name,
                    FontId::proportional(13.0),
                    Color32::WHITE,
                );

                // Crisp white-bordered GEAR [I] button
                if paint_stone_button(ui, egui::vec2(82.0, 32.0), "GEAR", Some("I"), true).clicked()
                {
                    action = Some(DungeonsUiAction::OpenInventory);
                }
                // Compact MAP corner indicator button
                let map_lbl = format!("M:{}", engine.minimap_corner.short_label());
                if paint_stone_button(ui, egui::vec2(44.0, 32.0), &map_lbl, None, false).clicked() {
                    action = Some(DungeonsUiAction::CycleMinimapCorner);
                }
                // Controls button
                if paint_stone_button(ui, egui::vec2(24.0, 32.0), "?", None, false).clicked() {
                    action = Some(DungeonsUiAction::ToggleControls);
                }
            });
        });

    // ── Semi-Transparent Architectural Minimap (Default: Bottom-Left, Image 1!) ─
    if engine.show_minimap && engine.minimap_corner != DungeonsMinimapCorner::Hidden {
        let map_size = egui::vec2(154.0, 148.0);
        let map_min = match engine.minimap_corner {
            DungeonsMinimapCorner::BottomLeft => {
                Pos2::new(rect.min.x + 18.0, rect.max.y - map_size.y - 20.0)
            }
            DungeonsMinimapCorner::TopRight => {
                Pos2::new(rect.max.x - map_size.x - 16.0, rect.min.y + 56.0)
            }
            DungeonsMinimapCorner::TopLeft => Pos2::new(rect.min.x + 18.0, rect.min.y + 18.0),
            DungeonsMinimapCorner::BottomRight => Pos2::new(
                rect.max.x - map_size.x - 16.0,
                rect.max.y - map_size.y - 20.0,
            ),
            DungeonsMinimapCorner::Hidden => rect.min,
        };
        let map_rect = Rect::from_min_size(map_min, map_size);
        draw_dungeons_minimap(&painter, map_rect, engine);
    }

    // ── Context Interaction Prompt Banner ([F] Talk / Open Chest) ────────────
    let s = (engine.hud_scale.clamp(0.75, 1.35))
        .min((rect.width() - 32.0) / 680.0)
        .clamp(0.68, 1.25);
    if let Some(prompt) = &engine.nearby_prompt {
        let p_rect = Rect::from_center_size(
            Pos2::new(rect.center().x, rect.max.y - 108.0 * s - 14.0),
            egui::vec2(310.0, 30.0),
        );
        painter.rect_filled(p_rect, CornerRadius::same(3), Color32::from_rgba_unmultiplied(16, 15, 22, 232));
        painter.rect_stroke(
            p_rect,
            CornerRadius::same(3),
            Stroke::new(1.6, DUNGEONS_GOLD),
            StrokeKind::Inside,
        );
        paint_shadowed_text(
            &painter,
            p_rect.center(),
            Align2::CENTER_CENTER,
            prompt,
            FontId::proportional(12.5),
            Color32::WHITE,
        );
    }

    // ── Bottom-Center Authentic Obsidian Beveled Action Bar (Image 1!) ───────
    let bar_w = 590.0 * s;
    let bar_h = 66.0 * s;
    let bar_rect = Rect::from_center_size(
        Pos2::new(rect.center().x, rect.max.y - bar_h * 0.5 - 14.0),
        egui::vec2(bar_w, bar_h),
    );
    let cx = bar_rect.center().x;
    let cy = bar_rect.center().y;

    // Chamfered obsidian bar chassis with outer black shadow & inner #353440 stone bevel
    let cham = 12.0 * s;
    let bar_poly = vec![
        Pos2::new(bar_rect.min.x + cham, bar_rect.min.y),
        Pos2::new(bar_rect.max.x - cham, bar_rect.min.y),
        Pos2::new(bar_rect.max.x, bar_rect.min.y + cham),
        Pos2::new(bar_rect.max.x, bar_rect.max.y),
        Pos2::new(bar_rect.min.x, bar_rect.max.y),
        Pos2::new(bar_rect.min.x, bar_rect.min.y + cham),
    ];
    painter.add(Shape::convex_polygon(
        bar_poly.clone(),
        Color32::from_rgba_unmultiplied(22, 21, 29, 244),
        Stroke::new(2.0, Color32::from_rgb(10, 9, 14)),
    ));
    painter.add(Shape::closed_line(
        bar_poly,
        Stroke::new(1.4, Color32::from_rgb(58, 56, 72)),
    ));

    // Far-Left: Enchantment Swirl + Count
    let ench_x = bar_rect.min.x + 24.0 * s;
    paint_ench_swirl_icon(&painter, Pos2::new(ench_x, cy - 2.0 * s), 20.0 * s);
    paint_shadowed_text(
        &painter,
        Pos2::new(ench_x + 14.0 * s, cy - 2.0 * s),
        Align2::LEFT_CENTER,
        format!("{}", engine.enchantment_points),
        FontId::proportional(14.5 * s),
        Color32::WHITE,
    );

    // Square Beveled Inventory Chest [I] clickable button
    let slot_sz = 46.0 * s;
    let chest_rect = Rect::from_center_size(
        Pos2::new(cx - 216.0 * s, cy - 3.0 * s),
        egui::vec2(slot_sz, slot_sz),
    );
    paint_beveled_stone_slot(&painter, chest_rect, Some(Color32::from_rgb(148, 108, 62)), false);
    paint_chest_icon(&painter, chest_rect.center(), slot_sz * 0.78);
    paint_keycap(
        &painter,
        Pos2::new(chest_rect.max.x - 4.0 * s, chest_rect.max.y - 4.0 * s),
        14.0 * s,
        14.0 * s,
        "I",
    );
    // Interactive area for clickable Chest button
    egui::Area::new(ui.scope_id().with("dungeons_hud_chest_btn"))
        .order(egui::Order::Foreground)
        .fixed_pos(chest_rect.min)
        .show(ui.ctx(), |ui| {
            let (_, resp) = ui.allocate_exact_size(chest_rect.size(), Sense::click());
            if resp.clicked() {
                action = Some(DungeonsUiAction::OpenInventory);
            }
            resp.on_hover_text("Inventory & Gear [I]");
        });

    // Left of Heart: 3 Square Beveled Artifact Slots [1], [2], [3]
    let art_step = 51.0 * s;
    let art_first_x = cx - 160.0 * s;
    for i in 0..3 {
        let sx = art_first_x + (i as f32) * art_step;
        let s_rect = Rect::from_center_size(Pos2::new(sx, cy - 5.0 * s), egui::vec2(slot_sz, slot_sz));
        let item = engine.equipped_artifacts[i].as_ref();
        let art_kind = item.and_then(|it| it.artifact_kind);
        let rarity_col = item.map(|it| it.rarity.color());
        paint_beveled_stone_slot(&painter, s_rect, rarity_col, false);
        if let Some(kind) = art_kind {
            paint_artifact_icon(&painter, s_rect.center(), slot_sz * 0.80, kind);
            let cd = engine.artifact_cooldowns[i];
            if cd > 0.05 {
                let frac = (cd / kind.cooldown_s().max(0.1)).clamp(0.0, 1.0);
                let ov = Rect::from_min_max(
                    Pos2::new(s_rect.min.x + 2.0, s_rect.max.y - (s_rect.height() - 4.0) * frac),
                    s_rect.max - egui::vec2(2.0, 2.0),
                );
                painter.rect_filled(
                    ov,
                    CornerRadius::same(1),
                    Color32::from_rgba_unmultiplied(8, 8, 16, 195),
                );
                paint_shadowed_text(
                    &painter,
                    s_rect.center(),
                    Align2::CENTER_CENTER,
                    format!("{:.0}", cd.ceil()),
                    FontId::monospace(14.0 * s),
                    Color32::WHITE,
                );
            }
        }
        paint_keycap(
            &painter,
            Pos2::new(s_rect.max.x - 4.0 * s, s_rect.max.y - 4.0 * s),
            14.0 * s,
            14.0 * s,
            &format!("{}", i + 1),
        );
    }

    // Glowing Electric-Cyan Souls Bar directly beneath the 3 Artifact slots
    let soul_w = art_step * 2.0 + slot_sz;
    let soul_rect = Rect::from_min_size(
        Pos2::new(art_first_x - slot_sz * 0.5, bar_rect.max.y - 10.5 * s),
        egui::vec2(soul_w, 6.0 * s),
    );
    painter.rect_filled(soul_rect, CornerRadius::same(1), Color32::from_rgb(16, 24, 38));
    let soul_frac = (engine.souls as f32 / engine.max_souls.max(1) as f32).clamp(0.0, 1.0);
    if soul_frac > 0.005 {
        painter.rect_filled(
            Rect::from_min_size(
                soul_rect.min,
                egui::vec2(soul_rect.width() * soul_frac, soul_rect.height()),
            ),
            CornerRadius::same(1),
            DUNGEONS_SOUL_CYAN,
        );
    }
    painter.text(
        Pos2::new(soul_rect.min.x - 4.0 * s, soul_rect.center().y),
        Align2::RIGHT_CENTER,
        format!("{}", engine.souls),
        FontId::monospace(8.5 * s),
        DUNGEONS_SOUL_CYAN,
    );

    // Right of Heart: Healing Potion [E]
    let pot_rect = Rect::from_center_size(
        Pos2::new(cx + 66.0 * s, cy - 5.0 * s),
        egui::vec2(slot_sz, slot_sz),
    );
    let pot_cd = engine.potion_cooldown;
    let pot_ready_frac = if pot_cd <= 0.05 {
        1.0
    } else {
        (1.0 - pot_cd / engine.config.potion_cooldown_s.max(1.0)).clamp(0.0, 1.0)
    };
    paint_beveled_stone_slot(&painter, pot_rect, Some(DUNGEONS_HEART_RED), false);
    paint_potion_icon(&painter, pot_rect.center(), slot_sz * 0.80, pot_ready_frac);
    if pot_cd > 0.05 {
        let frac = 1.0 - pot_ready_frac;
        let ov = Rect::from_min_max(
            Pos2::new(pot_rect.min.x + 2.0, pot_rect.max.y - (pot_rect.height() - 4.0) * frac),
            pot_rect.max - egui::vec2(2.0, 2.0),
        );
        painter.rect_filled(ov, CornerRadius::same(1), Color32::from_rgba_unmultiplied(8, 8, 16, 185));
        paint_shadowed_text(
            &painter,
            pot_rect.center(),
            Align2::CENTER_CENTER,
            format!("{:.0}", pot_cd.ceil()),
            FontId::monospace(13.5 * s),
            Color32::WHITE,
        );
    }
    paint_keycap(
        &painter,
        Pos2::new(pot_rect.max.x - 4.0 * s, pot_rect.max.y - 4.0 * s),
        14.0 * s,
        14.0 * s,
        "E",
    );

    // Clickable Map [M] slot -> cycles minimap corner
    let map_slot_sz = 42.0 * s;
    let map_slot = Rect::from_center_size(
        Pos2::new(cx + 116.0 * s, cy - 5.0 * s),
        egui::vec2(map_slot_sz, map_slot_sz),
    );
    paint_beveled_stone_slot(&painter, map_slot, None, false);
    paint_map_icon(&painter, map_slot.center(), map_slot_sz * 0.78);
    paint_keycap(
        &painter,
        Pos2::new(map_slot.max.x - 4.0 * s, map_slot.max.y - 4.0 * s),
        14.0 * s,
        14.0 * s,
        "M",
    );
    egui::Area::new(ui.scope_id().with("dungeons_hud_map_btn"))
        .order(egui::Order::Foreground)
        .fixed_pos(map_slot.min)
        .show(ui.ctx(), |ui| {
            let (_, resp) = ui.allocate_exact_size(map_slot.size(), Sense::click());
            if resp.clicked() {
                action = Some(DungeonsUiAction::CycleMinimapCorner);
            }
            resp.on_hover_text(format!("Minimap Corner: {} (Click to cycle)", engine.minimap_corner.label()));
        });

    // Dodge Roll [SPC] glowing sky-blue double-chevron >>
    let roll_center = Pos2::new(cx + 162.0 * s, cy - 5.0 * s);
    let roll_ready = if engine.roll_cooldown <= 0.05 {
        1.0
    } else {
        (1.0 - engine.roll_cooldown / engine.config.roll_cooldown_s.max(0.5)).clamp(0.0, 1.0)
    };
    paint_roll_chevrons_icon(&painter, roll_center, 36.0 * s, roll_ready);
    paint_keycap(
        &painter,
        Pos2::new(roll_center.x + 12.0 * s, roll_center.y + 16.0 * s),
        22.0 * s,
        13.0 * s,
        "SPC",
    );

    // Quiver / Arrows [RMB] octagonal dark iron shield + count pinned upper-left (Image 1!)
    let quiver_center = Pos2::new(cx + 214.0 * s, cy - 3.0 * s);
    paint_quiver_icon(&painter, quiver_center, 46.0 * s);
    paint_shadowed_text(
        &painter,
        Pos2::new(quiver_center.x - 19.0 * s, quiver_center.y - 19.0 * s),
        Align2::CENTER_CENTER,
        format!("{}", engine.arrows),
        FontId::proportional(13.5 * s),
        Color32::WHITE,
    );
    paint_keycap(
        &painter,
        Pos2::new(quiver_center.x + 16.0 * s, quiver_center.y + 16.0 * s),
        20.0 * s,
        13.0 * s,
        "RMB",
    );

    // Far-Right: Glowing faceted Emerald crystal + bold white count
    let em_x = bar_rect.max.x - 42.0 * s;
    paint_emerald_icon(&painter, Pos2::new(em_x - 16.0 * s, cy - 2.0 * s), 22.0 * s);
    paint_shadowed_text(
        &painter,
        Pos2::new(em_x, cy - 2.0 * s),
        Align2::LEFT_CENTER,
        format!("{}", engine.emeralds),
        FontId::proportional(15.0 * s),
        Color32::WHITE,
    );

    // DEAD CENTER (drawn LAST so it proudly overlaps top & bottom of bar!): Massive Shield-Heart!
    let hp_frac = (engine.hp / engine.max_hp.max(1.0)).clamp(0.0, 1.0);
    let hp_str = format!("{:.0}", engine.hp.ceil());
    paint_shield_heart(
        &painter,
        Pos2::new(cx, cy - 12.0 * s),
        37.0 * s,
        hp_frac,
        &hp_str,
        engine.elapsed_s,
    );

    // Directly below Heart tip: LV {level} + sleek horizontal purple XP bar (Image 1!)
    let xp_y = bar_rect.max.y - 8.5 * s;
    paint_shadowed_text(
        &painter,
        Pos2::new(cx - 2.0 * s, xp_y),
        Align2::RIGHT_CENTER,
        format!("LV {}", engine.level),
        FontId::monospace(10.5 * s),
        Color32::WHITE,
    );
    let xp_bar = Rect::from_min_size(
        Pos2::new(cx + 6.0 * s, xp_y - 3.0 * s),
        egui::vec2(68.0 * s, 5.5 * s),
    );
    painter.rect_filled(xp_bar, CornerRadius::same(1), Color32::from_rgb(38, 22, 54));
    let xp_frac = (engine.xp as f32 / engine.xp_to_next.max(1) as f32).clamp(0.0, 1.0);
    if xp_frac > 0.005 {
        painter.rect_filled(
            Rect::from_min_size(xp_bar.min, egui::vec2(xp_bar.width() * xp_frac, xp_bar.height())),
            CornerRadius::same(1),
            DUNGEONS_XP_PURPLE,
        );
    }

    action
}

fn draw_dungeons_minimap(painter: &egui::Painter, map_rect: Rect, engine: &DungeonsEngine) {
    let op = engine.minimap_opacity.clamp(0.25, 1.0);
    let alpha = |a: u8| -> u8 { ((a as f32) * op).round().clamp(0.0, 255.0) as u8 };

    // Bold blocky white zone title above map (exact Image 1 `CAMP` feel!),
    // aligned cleanly inward from the active screen edge so subtitles never clip!
    let (title_x, align) = match engine.minimap_corner {
        DungeonsMinimapCorner::BottomLeft | DungeonsMinimapCorner::TopLeft => {
            (map_rect.min.x, Align2::LEFT_CENTER)
        }
        DungeonsMinimapCorner::TopRight | DungeonsMinimapCorner::BottomRight => {
            (map_rect.max.x, Align2::RIGHT_CENTER)
        }
        DungeonsMinimapCorner::Hidden => (map_rect.center().x, Align2::CENTER_CENTER),
    };
    paint_shadowed_text(
        painter,
        Pos2::new(title_x, map_rect.min.y - 24.0),
        align,
        engine.active_zone_short_title(),
        FontId::proportional(20.0),
        Color32::WHITE,
    );
    paint_shadowed_text(
        painter,
        Pos2::new(title_x, map_rect.min.y - 7.0),
        align,
        engine.current_objective(),
        FontId::monospace(8.5),
        Color32::from_rgba_unmultiplied(232, 226, 200, alpha(230)),
    );

    // Semi-transparent architectural voxel-block room & trail silhouette (NO clunky solid box!)
    let ox = engine.origin.x as f32;
    let oz = engine.origin.z as f32;
    let to_map = |wx: f32, wz: f32| -> Pos2 {
        let nx = ((wx - ox) / 38.0 + 0.5).clamp(0.05, 0.95);
        let nz = ((wz - oz) / 106.0).clamp(0.05, 0.95);
        Pos2::new(
            map_rect.min.x + nx * map_rect.width(),
            map_rect.max.y - nz * map_rect.height(),
        )
    };

    let arch_fill = Color32::from_rgba_unmultiplied(214, 210, 204, alpha(118));
    let arch_rim = Color32::from_rgba_unmultiplied(92, 88, 96, alpha(135));

    // Camp courtyard pad (z = 1..15)
    let camp_pad = Rect::from_two_pos(to_map(ox - 12.0, oz + 15.0), to_map(ox + 12.0, oz + 1.0));
    painter.rect_filled(camp_pad, CornerRadius::same(2), arch_fill);
    painter.rect_stroke(camp_pad, CornerRadius::same(2), Stroke::new(1.0, arch_rim), StrokeKind::Inside);

    // Bridge + Creeper Woods Trail + Hidden West Alcove
    let woods_spine = Rect::from_two_pos(to_map(ox - 5.0, oz + 43.0), to_map(ox + 5.0, oz + 15.0));
    painter.rect_filled(woods_spine, CornerRadius::same(1), arch_fill);
    let alcove = Rect::from_two_pos(to_map(ox - 13.0, oz + 34.0), to_map(ox - 4.0, oz + 27.0));
    painter.rect_filled(alcove, CornerRadius::same(1), arch_fill);

    // Enchanted Ruins Clearing (z = 44..72)
    let ruins_pad = Rect::from_two_pos(to_map(ox - 12.0, oz + 72.0), to_map(ox + 12.0, oz + 44.0));
    painter.rect_filled(
        ruins_pad,
        CornerRadius::same(2),
        Color32::from_rgba_unmultiplied(186, 176, 214, alpha(112)),
    );

    // Ember Citadel Boss Arena (z = 74..102)
    let boss_center = to_map(ox, oz + 88.0);
    painter.circle_filled(
        boss_center,
        24.0,
        Color32::from_rgba_unmultiplied(178, 78, 72, alpha(118)),
    );

    // Colored Camp NPC Landmark Squares (exact Image 1 blue Blacksmith, green Trader, gold Elder!)
    for npc in &engine.npcs {
        let p = to_map(npc.pos.x, npc.pos.z);
        let (fill, tag) = match npc.kind {
            DungeonsNpcKind::CampBlacksmith => (Color32::from_rgb(56, 134, 214), "B"),
            DungeonsNpcKind::VillageMerchant => (Color32::from_rgb(40, 196, 88), "T"),
            DungeonsNpcKind::CampElder => (Color32::from_rgb(236, 172, 44), "M"),
        };
        let r = Rect::from_center_size(p, egui::vec2(13.0, 13.0));
        painter.rect_filled(r, CornerRadius::same(1), fill);
        painter.rect_stroke(r, CornerRadius::same(1), Stroke::new(1.0, Color32::from_rgb(22, 20, 28)), StrokeKind::Inside);
        painter.text(r.center(), Align2::CENTER_CENTER, tag, FontId::monospace(8.5), Color32::WHITE);
    }

    // Unopened Treasure Chests (golden square pins)
    for chest in &engine.chests {
        if !chest.opened {
            let p = to_map(chest.pos.x, chest.pos.z);
            let r = Rect::from_center_size(p, egui::vec2(7.0, 7.0));
            painter.rect_filled(r, CornerRadius::ZERO, DUNGEONS_GOLD);
            painter.rect_stroke(r, CornerRadius::ZERO, Stroke::new(1.0, Color32::from_rgb(42, 26, 8)), StrokeKind::Inside);
        }
    }

    // Living Enemies (red dots, violet for Enchanted, pulsing fiery diamond for Boss!)
    for enemy in &engine.enemies {
        if !enemy.alive {
            continue;
        }
        let p = to_map(enemy.pos.x, enemy.pos.z);
        if enemy.kind.is_boss() {
            let pulse = 5.2 + (engine.elapsed_s * 5.0).sin() * 1.1;
            let dia = vec![
                Pos2::new(p.x, p.y - pulse),
                Pos2::new(p.x + pulse, p.y),
                Pos2::new(p.x, p.y + pulse),
                Pos2::new(p.x - pulse, p.y),
            ];
            painter.add(Shape::convex_polygon(
                dia,
                DUNGEONS_UNIQUE,
                Stroke::new(1.2, Color32::WHITE),
            ));
        } else if enemy.enchanted {
            painter.circle_filled(p, 3.4, DUNGEONS_XP_PURPLE);
            painter.circle_stroke(p, 3.8, Stroke::new(1.0, Color32::WHITE));
        } else {
            painter.circle_filled(p, 2.5, DUNGEONS_HEART_RED);
        }
    }

    // Hero Mini Face Badge Pin (matches Image 1 minimap avatar pin!)
    let (hero_id, _, _) = engine.active_hero_info();
    let hp = to_map(engine.player_pos.x, engine.player_pos.z);
    let pin = Rect::from_center_size(hp, egui::vec2(14.0, 14.0));
    paint_hero_face_badge(painter, pin, hero_id);
    painter.rect_stroke(
        pin.expand(1.0),
        CornerRadius::same(2),
        Stroke::new(1.2, Color32::WHITE),
        StrokeKind::Outside,
    );
}

fn project_world_point(view_proj: Mat4, rect: Rect, world: Vec3) -> Option<Pos2> {
    let clip = view_proj * world.extend(1.0);
    if clip.w <= 1e-4 {
        return None;
    }
    let ndc = clip.truncate() / clip.w;
    if ndc.z < -1.0 || ndc.z > 1.05 {
        return None;
    }
    let x = rect.left() + (ndc.x * 0.5 + 0.5) * rect.width();
    let y = rect.top() + (0.5 - ndc.y * 0.5) * rect.height();
    let p = Pos2::new(x, y);
    rect.contains(p).then_some(p)
}

/// Projects Camp NPC upright titles (`BLACKSMITH`, `WANDERING TRADER`, `MISSION SELECT`) and
/// minimal floating enemy HP bars (within 22 blocks & in front of camera) cleanly in 2D screen space!
pub fn draw_dungeons_world_labels(
    ui: &mut Ui,
    rect: Rect,
    engine: &DungeonsEngine,
    view_proj: Mat4,
) {
    let painter = ui.painter_at(rect);

    // 1. Camp NPC crisp upright uppercase labels (matches Image 1!)
    for npc in &engine.npcs {
        if npc.pos.distance(engine.player_pos) > 32.0 {
            continue;
        }
        let label = match npc.kind {
            DungeonsNpcKind::CampBlacksmith => "BLACKSMITH",
            DungeonsNpcKind::VillageMerchant => "WANDERING TRADER",
            DungeonsNpcKind::CampElder => "MISSION SELECT",
        };
        if let Some(screen) = project_world_point(view_proj, rect, npc.pos + Vec3::Y * 2.55) {
            paint_shadowed_text(
                &painter,
                screen,
                Align2::CENTER_CENTER,
                label,
                FontId::proportional(13.0),
                Color32::WHITE,
            );
        }
    }

    // 2. Living non-boss enemy minimal floating HP bars (within 22 blocks & in front of camera)
    for enemy in &engine.enemies {
        if !enemy.alive || enemy.kind.is_boss() {
            continue;
        }
        if enemy.pos.distance(engine.player_pos) > 22.0 {
            continue;
        }
        let anchor = enemy.pos + Vec3::Y * (enemy.kind.height() + 0.48);
        let Some(screen) = project_world_point(view_proj, rect, anchor) else {
            continue;
        };
        let bar_w = if enemy.enchanted { 54.0 } else { 44.0 };
        let bar_h = 6.0;
        let bar_rect = Rect::from_center_size(screen, egui::vec2(bar_w, bar_h));
        let border_col = if enemy.enchanted {
            Color32::from_rgb(186, 104, 255)
        } else if engine.active_target_enemy_id == Some(enemy.id) {
            DUNGEONS_GOLD
        } else {
            Color32::from_rgb(16, 14, 20)
        };
        painter.rect_filled(bar_rect.expand(1.5), CornerRadius::same(1), Color32::from_rgba_unmultiplied(10, 9, 14, 220));
        painter.rect_filled(bar_rect, CornerRadius::same(1), Color32::from_rgb(62, 16, 24));
        let frac = (enemy.hp / enemy.max_hp.max(1.0)).clamp(0.0, 1.0);
        let fill_col = if enemy.hit_flash_timer > 0.05 {
            Color32::from_rgb(255, 226, 226)
        } else {
            Color32::from_rgb(232, 42, 58)
        };
        painter.rect_filled(
            Rect::from_min_size(bar_rect.min, egui::vec2(bar_rect.width() * frac, bar_rect.height())),
            CornerRadius::same(1),
            fill_col,
        );
        painter.rect_stroke(
            bar_rect.expand(1.0),
            CornerRadius::same(1),
            Stroke::new(1.2, border_col),
            StrokeKind::Outside,
        );
        if enemy.enchanted {
            paint_shadowed_text(
                &painter,
                Pos2::new(screen.x, bar_rect.min.y - 8.0),
                Align2::CENTER_CENTER,
                "ENCHANTED",
                FontId::monospace(8.5),
                Color32::from_rgb(212, 148, 255),
            );
        } else if enemy.stun_timer > 0.05 {
            paint_shadowed_text(
                &painter,
                Pos2::new(screen.x, bar_rect.min.y - 8.0),
                Align2::CENTER_CENTER,
                "STUNNED",
                FontId::monospace(8.5),
                DUNGEONS_GOLD,
            );
        }
    }
}

/// Projects and renders all active world-space floating damage, crit, heal, and soul popups.
pub fn draw_dungeons_floating_numbers(
    painter: &egui::Painter,
    viewport_rect: Rect,
    engine: &DungeonsEngine,
    project_world: impl Fn(Vec3) -> Option<Pos2>,
) {
    for num in &engine.floating_numbers {
        if let Some(screen) = project_world(num.world_pos)
            && viewport_rect.contains(screen)
        {
            let size = match num.kind {
                FloatingNumberKind::Crit => 16.5,
                FloatingNumberKind::Status => 13.5,
                _ => 12.5,
            };
            painter.text(
                screen + egui::vec2(1.0, 1.0),
                Align2::CENTER_CENTER,
                &num.text,
                FontId::monospace(size),
                Color32::from_rgba_unmultiplied(0, 0, 0, 200),
            );
            painter.text(
                screen,
                Align2::CENTER_CENTER,
                &num.text,
                FontId::monospace(size),
                num.kind.color(),
            );
        }
    }
}

/// Draws the authentic 3-column **Minecraft Dungeons Inventory & Enchantments Screen** (Matches Image 3 & Image 4!):
/// - Top currency bar + Category Filter Tabs (`ALL`, `MELEE`, `RANGED`, `ARMOR`, `ARTIFACTS`) + `[X]` close
/// - Left Column: Arched Equipped Gear (`Melee` / elevated `Armor` / `Ranged`), rotatable 3D GPU Hero Preview
///   flanked by hexagonal `LEVEL` & diamond `POWER` badges, and 3 Equipped Artifact slots `[1][2][3]`
/// - Center Column: Scrollable 3-column rarity-tinted visual item grid with yellow upgrade markers & double-click equip
/// - Right Column: Selected Item Inspector with comparison arrows, `EQUIP` / `SALVAGE`, and 3 rotated 45 deg
///   **Diamond Enchantment Sockets** with `I / II / III` tier pips & rich tooltips!
pub fn draw_dungeons_inventory_overlay(
    ui: &mut Ui,
    rect: Rect,
    engine: &DungeonsEngine,
    hero_preview_tex: Option<TextureId>,
) -> Option<DungeonsUiAction> {
    let mut action = None;
    let painter = ui.painter_at(rect);
    painter.rect_filled(
        rect,
        CornerRadius::ZERO,
        Color32::from_rgba_unmultiplied(8, 6, 12, 214),
    );

    let modal_w = (rect.width() * 0.92).clamp(640.0, 1180.0).min(rect.width() - 12.0);
    let modal_h = (rect.height() * 0.92).clamp(430.0, 680.0).min(rect.height() - 12.0);
    let modal_rect = Rect::from_center_size(rect.center(), egui::vec2(modal_w, modal_h));
    let area_id = ui.scope_id().with("dungeons_inventory_modal");

    // Helper: equipped item power for comparison against backpack gear
    let equipped_power_for = |slot: GearSlot| -> u32 {
        match slot {
            GearSlot::Melee => engine.equipped_melee.power,
            GearSlot::Armor => engine.equipped_armor.power,
            GearSlot::Ranged => engine.equipped_ranged.power,
            GearSlot::Artifact => engine
                .equipped_artifacts
                .iter()
                .flatten()
                .map(|a| a.power)
                .min()
                .unwrap_or(0),
        }
    };

    egui::Area::new(area_id)
        .order(egui::Order::Foreground)
        .fixed_pos(modal_rect.min)
        .show(ui.ctx(), |ui| {
            let panel_frame = egui::Frame::NONE
                .fill(Color32::from_rgb(22, 18, 26))
                .stroke(Stroke::new(2.0, Color32::from_rgb(82, 68, 86)))
                .corner_radius(CornerRadius::same(4))
                .inner_margin(egui::Margin::same(14));

            panel_frame.show(ui, |ui| {
                let inner_w = modal_w - 28.0;
                let inner_h = modal_h - 28.0;
                ui.set_min_size(egui::vec2(inner_w, inner_h));
                ui.set_max_size(egui::vec2(inner_w, inner_h));

                // Subtle warm dark-crimson atmospheric top glow + corner bracket ornaments (Image 4!)
                let p_bg = ui.painter();
                let bg_rect = Rect::from_min_size(ui.min_rect().min, egui::vec2(inner_w, inner_h));
                p_bg.rect_filled(
                    Rect::from_min_size(bg_rect.min, egui::vec2(inner_w, inner_h * 0.36)),
                    CornerRadius::ZERO,
                    Color32::from_rgba_unmultiplied(88, 24, 34, 48),
                );
                // Ornate gold-stone L-brackets at 4 corners
                let brk = Stroke::new(2.0, Color32::from_rgb(132, 108, 102));
                let blen = 14.0;
                for (cx, cy, sx, sy) in [
                    (bg_rect.min.x, bg_rect.min.y, 1.0, 1.0),
                    (bg_rect.max.x, bg_rect.min.y, -1.0, 1.0),
                    (bg_rect.min.x, bg_rect.max.y, 1.0, -1.0),
                    (bg_rect.max.x, bg_rect.max.y, -1.0, -1.0),
                ] {
                    let c = Pos2::new(cx, cy);
                    p_bg.line_segment([c, Pos2::new(cx + sx * blen, cy)], brk);
                    p_bg.line_segment([c, Pos2::new(cx, cy + sy * blen)], brk);
                }

                // ── TOP HEADER BAR: Currency Strip | Category Filter Tabs | [X] Close ──
                let header_h = 46.0;
                ui.allocate_ui_with_layout(
                    egui::vec2(inner_w, header_h),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        // Left currency strip with custom painted icons
                        let (curr_rect, _) =
                            ui.allocate_exact_size(egui::vec2(256.0, 36.0), Sense::hover());
                        let p = ui.painter();
                        let cy = curr_rect.center().y;
                        let mut x = curr_rect.min.x + 12.0;

                        paint_emerald_icon(p, Pos2::new(x, cy), 22.0);
                        paint_shadowed_text(
                            p,
                            Pos2::new(x + 15.0, cy),
                            Align2::LEFT_CENTER,
                            format!("{}", engine.emeralds),
                            FontId::proportional(15.0),
                            Color32::WHITE,
                        );
                        x += 66.0;

                        paint_power_diamond_icon(p, Pos2::new(x, cy), 20.0);
                        paint_shadowed_text(
                            p,
                            Pos2::new(x + 14.0, cy),
                            Align2::LEFT_CENTER,
                            format!("{}", engine.power_level()),
                            FontId::proportional(14.5),
                            DUNGEONS_GOLD,
                        );
                        x += 58.0;

                        paint_ench_swirl_icon(p, Pos2::new(x, cy), 20.0);
                        paint_shadowed_text(
                            p,
                            Pos2::new(x + 14.0, cy),
                            Align2::LEFT_CENTER,
                            format!("{}", engine.enchantment_points),
                            FontId::proportional(14.5),
                            Color32::from_rgb(214, 152, 255),
                        );
                        x += 54.0;

                        paint_quiver_icon(p, Pos2::new(x, cy), 20.0);
                        paint_shadowed_text(
                            p,
                            Pos2::new(x + 14.0, cy),
                            Align2::LEFT_CENTER,
                            format!("{}", engine.arrows),
                            FontId::proportional(14.0),
                            DUNGEONS_COMMON,
                        );

                        // Center Category Filter Tabs (ALL | MELEE | RANGED | ARMOR | ARTIFACTS)
                        let tab_w = ((inner_w - 332.0) / 5.0).clamp(58.0, 96.0);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            for cat in DungeonsInventoryCategory::ALL {
                                let is_active = engine.inventory_category == cat;
                                let has_items = engine.backpack.iter().any(|it| cat.matches(it.slot));
                                let (t_rect, resp) =
                                    ui.allocate_exact_size(egui::vec2(tab_w, 38.0), Sense::click());
                                let tp = ui.painter();
                                let col = if is_active {
                                    Color32::WHITE
                                } else if resp.hovered() {
                                    Color32::from_rgb(218, 212, 230)
                                } else {
                                    Color32::from_rgb(138, 132, 152)
                                };
                                paint_category_icon(
                                    tp,
                                    Pos2::new(t_rect.center().x, t_rect.min.y + 13.0),
                                    16.0,
                                    cat,
                                    col,
                                );
                                tp.text(
                                    Pos2::new(t_rect.center().x, t_rect.max.y - 10.0),
                                    Align2::CENTER_CENTER,
                                    cat.label(),
                                    FontId::monospace(8.5),
                                    col,
                                );
                                if has_items && cat != DungeonsInventoryCategory::All {
                                    tp.circle_filled(
                                        Pos2::new(t_rect.center().x + 13.0, t_rect.min.y + 7.0),
                                        2.6,
                                        DUNGEONS_GOLD,
                                    );
                                }
                                if is_active {
                                    tp.rect_filled(
                                        Rect::from_min_max(
                                            Pos2::new(t_rect.min.x + 6.0, t_rect.max.y - 3.0),
                                            Pos2::new(t_rect.max.x - 6.0, t_rect.max.y),
                                        ),
                                        CornerRadius::ZERO,
                                        DUNGEONS_GOLD,
                                    );
                                }
                                if resp.clicked() {
                                    action = Some(DungeonsUiAction::SelectInventoryCategory(cat));
                                }
                            }
                        });

                        // Right [X] Close Button
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if paint_stone_button(ui, egui::vec2(36.0, 34.0), "X", None, false)
                                .clicked()
                            {
                                action = Some(DungeonsUiAction::CloseModal);
                            }
                        });
                    },
                );

                // Subtle divider
                let div_y = ui.cursor().min.y + 2.0;
                ui.painter().line_segment(
                    [Pos2::new(bg_rect.min.x, div_y), Pos2::new(bg_rect.max.x, div_y)],
                    Stroke::new(1.0, Color32::from_rgba_unmultiplied(128, 108, 128, 110)),
                );
                ui.add_space(8.0);

                // ── 3-COLUMN AUTHENTIC MINECRAFT DUNGEONS BODY (30% | 36% | 34%) ──
                let body_h = (inner_h - header_h - 14.0).max(320.0);
                let col_gap = 12.0;
                let left_w = ((inner_w - col_gap * 2.0) * 0.30).max(195.0);
                let mid_w = ((inner_w - col_gap * 2.0) * 0.36).max(220.0);
                let right_w = (inner_w - col_gap * 2.0 - left_w - mid_w).max(200.0);

                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = col_gap;

                    // ═══ COLUMN 1 (LEFT 30%): HERO PAPER-DOLL STAGE (IMAGE 4!) ═══
                    ui.allocate_ui_with_layout(
                        egui::vec2(left_w, body_h),
                        egui::Layout::top_down(egui::Align::Center),
                        |ui| {
                            // 1A. Top Arch of 3 Equipped Gear Slots (Melee | elevated Armor | Ranged)
                            let arch_h = 84.0;
                            let slot_sz = (left_w * 0.23).clamp(52.0, 64.0);
                            let (arch_rect, _) =
                                ui.allocate_exact_size(egui::vec2(left_w, arch_h), Sense::hover());
                            let arch_slots = [
                                (
                                    DungeonsSelectedSlot::EquippedMelee,
                                    &engine.equipped_melee,
                                    Pos2::new(arch_rect.center().x - slot_sz * 1.24, arch_rect.min.y + slot_sz * 0.5 + 16.0),
                                    "MEL",
                                ),
                                (
                                    DungeonsSelectedSlot::EquippedArmor,
                                    &engine.equipped_armor,
                                    Pos2::new(arch_rect.center().x, arch_rect.min.y + slot_sz * 0.5 + 2.0),
                                    "ARM",
                                ),
                                (
                                    DungeonsSelectedSlot::EquippedRanged,
                                    &engine.equipped_ranged,
                                    Pos2::new(arch_rect.center().x + slot_sz * 1.24, arch_rect.min.y + slot_sz * 0.5 + 16.0),
                                    "BOW",
                                ),
                            ];
                            for (sel_kind, item, center, salt) in arch_slots {
                                let sr = Rect::from_center_size(center, egui::vec2(slot_sz, slot_sz));
                                let resp = ui.interact(
                                    sr,
                                    ui.scope_id().with(("inv_arch", salt)),
                                    Sense::click(),
                                );
                                let is_sel = engine.selected_slot == sel_kind;
                                let p = ui.painter();
                                paint_beveled_stone_slot(p, sr, Some(item.rarity.color()), is_sel);
                                paint_gear_icon(
                                    p,
                                    sr.center(),
                                    slot_sz * 0.78,
                                    item.slot,
                                    item.rarity,
                                    &item.name,
                                    item.artifact_kind,
                                );
                                // Mini power pill bottom-right
                                let pwr_r = Rect::from_min_max(
                                    Pos2::new(sr.max.x - 24.0, sr.max.y - 14.0),
                                    sr.max - egui::vec2(2.0, 2.0),
                                );
                                p.rect_filled(pwr_r, CornerRadius::same(1), Color32::from_rgba_unmultiplied(12, 11, 18, 220));
                                p.text(
                                    pwr_r.center(),
                                    Align2::CENTER_CENTER,
                                    format!("{}", item.power),
                                    FontId::monospace(9.5),
                                    Color32::WHITE,
                                );
                                if resp.clicked() {
                                    action = Some(DungeonsUiAction::SelectInventorySlot(sel_kind));
                                }
                                resp.on_hover_text(format!("{} (PWR {})", item.name, item.power));
                            }

                            ui.add_space(6.0);

                            // 1B. Interactive 3D Hero Preview flanked by LEVEL hex (left) & POWER diamond (right)
                            let stage_h = (body_h - arch_h - 86.0).clamp(150.0, 240.0);
                            let (stage_rect, _) =
                                ui.allocate_exact_size(egui::vec2(left_w, stage_h), Sense::hover());
                            let preview_w = (left_w * 0.56).clamp(112.0, 200.0);
                            let preview_h = (stage_h - 6.0).clamp(140.0, 214.0);
                            let preview_rect = Rect::from_center_size(
                                stage_rect.center(),
                                egui::vec2(preview_w, preview_h),
                            );
                            let drag_resp = ui.interact(
                                preview_rect,
                                ui.scope_id().with("inv_hero_preview_drag"),
                                Sense::drag(),
                            );
                            if drag_resp.dragged() {
                                let mrad = (drag_resp.drag_delta().x * 12.0).round() as i32;
                                if mrad != 0 {
                                    action = Some(DungeonsUiAction::RotateHeroPreview(mrad));
                                }
                            }
                            let p = ui.painter();
                            // Subtle obsidian spotlight pedestal under Hero
                            p.circle_filled(
                                Pos2::new(preview_rect.center().x, preview_rect.max.y - 16.0),
                                preview_w * 0.36,
                                Color32::from_rgba_unmultiplied(112, 74, 152, 34),
                            );
                            if let Some(tex) = hero_preview_tex {
                                let side = preview_w.min(preview_h - 14.0);
                                let img_r = Rect::from_center_size(
                                    Pos2::new(preview_rect.center().x, preview_rect.center().y - 4.0),
                                    egui::vec2(side, side),
                                );
                                p.image(
                                    tex,
                                    img_r,
                                    Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                                    Color32::WHITE,
                                );
                            } else {
                                let (hero_id, hero_name, _) = engine.active_hero_info();
                                let face_sz = (preview_w * 0.52).clamp(52.0, 82.0);
                                let f_rect = Rect::from_center_size(
                                    Pos2::new(preview_rect.center().x, preview_rect.center().y - 12.0),
                                    egui::vec2(face_sz, face_sz),
                                );
                                paint_hero_face_badge(p, f_rect, hero_id);
                                paint_shadowed_text(
                                    p,
                                    Pos2::new(preview_rect.center().x, f_rect.max.y + 14.0),
                                    Align2::CENTER_CENTER,
                                    hero_name.to_uppercase(),
                                    FontId::proportional(13.5),
                                    Color32::WHITE,
                                );
                            }
                            p.text(
                                Pos2::new(preview_rect.center().x, preview_rect.max.y - 6.0),
                                Align2::CENTER_CENTER,
                                "< DRAG TO ROTATE >",
                                FontId::monospace(8.0),
                                DUNGEONS_TEXT_DIM,
                            );

                            // Flanked LEFT: Dark Hexagonal LEVEL Badge (Image 4!)
                            let lv_center = Pos2::new(
                                (stage_rect.min.x + 28.0).min(preview_rect.min.x - 14.0),
                                stage_rect.center().y - 8.0,
                            );
                            let hex_r = 28.0;
                            let hex_pts: Vec<Pos2> = (0..6)
                                .map(|i| {
                                    let a = (i as f32) * std::f32::consts::FRAC_PI_3 - std::f32::consts::FRAC_PI_2;
                                    Pos2::new(lv_center.x + a.cos() * hex_r, lv_center.y + a.sin() * hex_r)
                                })
                                .collect();
                            p.add(Shape::convex_polygon(
                                hex_pts,
                                Color32::from_rgb(24, 20, 32),
                                Stroke::new(1.8, Color32::from_rgb(98, 86, 118)),
                            ));
                            paint_ench_swirl_icon(p, Pos2::new(lv_center.x, lv_center.y - 26.0), 15.0);
                            p.text(
                                Pos2::new(lv_center.x, lv_center.y - 9.0),
                                Align2::CENTER_CENTER,
                                "LEVEL",
                                FontId::monospace(7.5),
                                DUNGEONS_TEXT_DIM,
                            );
                            paint_shadowed_text(
                                p,
                                Pos2::new(lv_center.x, lv_center.y + 8.0),
                                Align2::CENTER_CENTER,
                                format!("{}", engine.level),
                                FontId::proportional(18.0),
                                Color32::WHITE,
                            );

                            // Flanked RIGHT: Dark Diamond POWER Badge (Image 4!)
                            let pw_center = Pos2::new(
                                (stage_rect.max.x - 28.0).max(preview_rect.max.x + 14.0),
                                stage_rect.center().y - 8.0,
                            );
                            paint_power_diamond_icon(p, Pos2::new(pw_center.x, pw_center.y - 20.0), 22.0);
                            p.text(
                                Pos2::new(pw_center.x, pw_center.y + 2.0),
                                Align2::CENTER_CENTER,
                                "POWER",
                                FontId::monospace(7.5),
                                DUNGEONS_TEXT_DIM,
                            );
                            paint_shadowed_text(
                                p,
                                Pos2::new(pw_center.x, pw_center.y + 18.0),
                                Align2::CENTER_CENTER,
                                format!("{}", engine.power_level()),
                                FontId::proportional(19.0),
                                Color32::WHITE,
                            );

                            ui.add_space(6.0);

                            // 1C. Bottom Row of 3 Equipped Artifact Slots [1] [2] [3]
                            let art_sz = (left_w * 0.24).clamp(50.0, 62.0);
                            ui.horizontal(|ui| {
                                let pad = ((left_w - (art_sz * 3.0 + 16.0)) * 0.5).max(0.0);
                                ui.add_space(pad);
                                ui.spacing_mut().item_spacing.x = 8.0;
                                for i in 0..3 {
                                    let (ar, resp) = ui.allocate_exact_size(
                                        egui::vec2(art_sz, art_sz),
                                        Sense::click(),
                                    );
                                    let is_sel =
                                        engine.selected_slot == DungeonsSelectedSlot::EquippedArtifact(i);
                                    let p = ui.painter();
                                    let art_item = engine.equipped_artifacts[i].as_ref();
                                    paint_beveled_stone_slot(
                                        p,
                                        ar,
                                        art_item.map(|it| it.rarity.color()),
                                        is_sel,
                                    );
                                    if let Some(it) = art_item {
                                        paint_gear_icon(
                                            p,
                                            ar.center(),
                                            art_sz * 0.78,
                                            it.slot,
                                            it.rarity,
                                            &it.name,
                                            it.artifact_kind,
                                        );
                                        let pr = Rect::from_min_max(
                                            Pos2::new(ar.max.x - 22.0, ar.max.y - 14.0),
                                            ar.max - egui::vec2(2.0, 2.0),
                                        );
                                        p.rect_filled(pr, CornerRadius::same(1), Color32::from_rgba_unmultiplied(12, 11, 18, 220));
                                        p.text(
                                            pr.center(),
                                            Align2::CENTER_CENTER,
                                            format!("{}", it.power),
                                            FontId::monospace(9.0),
                                            Color32::WHITE,
                                        );
                                    } else {
                                        p.text(
                                            ar.center(),
                                            Align2::CENTER_CENTER,
                                            "EMPTY",
                                            FontId::monospace(8.5),
                                            DUNGEONS_TEXT_DIM,
                                        );
                                    }
                                    paint_keycap(
                                        p,
                                        ar.min + egui::vec2(9.0, 9.0),
                                        13.0,
                                        13.0,
                                        &format!("{}", i + 1),
                                    );
                                    if resp.clicked() {
                                        action = Some(DungeonsUiAction::SelectInventorySlot(
                                            DungeonsSelectedSlot::EquippedArtifact(i),
                                        ));
                                    }
                                }
                            });
                        },
                    );

                    // ═══ COLUMN 2 (CENTER 36%): SCROLLABLE 3-COLUMN ITEM GRID (IMAGE 4!) ═══
                    ui.allocate_ui_with_layout(
                        egui::vec2(mid_w, body_h),
                        egui::Layout::top_down(egui::Align::LEFT),
                        |ui| {
                            let filtered: Vec<(usize, &DungeonsItem)> = engine
                                .backpack
                                .iter()
                                .enumerate()
                                .filter(|(_, it)| engine.inventory_category.matches(it.slot))
                                .collect();
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(engine.inventory_category.heading())
                                        .size(13.0)
                                        .strong()
                                        .color(Color32::WHITE),
                                );
                                ui.label(
                                    RichText::new(format!("({} items)", filtered.len()))
                                        .size(10.5)
                                        .color(DUNGEONS_TEXT_DIM),
                                );
                            });
                            ui.add_space(4.0);

                            let tile_gap = 7.0;
                            let tile_sz = ((mid_w - tile_gap * 2.0 - 14.0) / 3.0).clamp(62.0, 96.0);
                            egui::ScrollArea::vertical()
                                .id_salt(ui.scope_id().with("dungeons_inv_grid_scroll"))
                                .max_height(body_h - 26.0)
                                .show(ui, |ui| {
                                    if filtered.is_empty() {
                                        ui.add_space(24.0);
                                        ui.label(
                                            RichText::new(
                                                "No gear in this category yet. Defeat mobs or open dungeon chests!",
                                            )
                                            .size(11.5)
                                            .color(DUNGEONS_TEXT_DIM),
                                        );
                                    } else {
                                        for row in filtered.chunks(3) {
                                            ui.horizontal(|ui| {
                                                ui.spacing_mut().item_spacing.x = tile_gap;
                                                for &(orig_idx, item) in row {
                                                    let (t_rect, resp) = ui.allocate_exact_size(
                                                        egui::vec2(tile_sz, tile_sz),
                                                        Sense::click(),
                                                    );
                                                    let is_sel = engine.selected_slot
                                                        == DungeonsSelectedSlot::Backpack(orig_idx);
                                                    let p = ui.painter();
                                                    let tint = match item.rarity {
                                                        ItemRarity::Common => None,
                                                        ItemRarity::Rare => Some(DUNGEONS_RARE),
                                                        ItemRarity::Unique => Some(DUNGEONS_UNIQUE),
                                                    };
                                                    paint_beveled_stone_slot(p, t_rect, tint, is_sel);
                                                    paint_gear_icon(
                                                        p,
                                                        t_rect.center(),
                                                        tile_sz * 0.74,
                                                        item.slot,
                                                        item.rarity,
                                                        &item.name,
                                                        item.artifact_kind,
                                                    );

                                                    // Signature yellow top-right corner triangle (Image 4!)
                                                    let eq_pwr = equipped_power_for(item.slot);
                                                    if item.power > eq_pwr || item.rarity != ItemRarity::Common {
                                                        let tri = vec![
                                                            Pos2::new(t_rect.max.x - 14.0, t_rect.min.y + 2.0),
                                                            Pos2::new(t_rect.max.x - 2.0, t_rect.min.y + 2.0),
                                                            Pos2::new(t_rect.max.x - 2.0, t_rect.min.y + 14.0),
                                                        ];
                                                        p.add(Shape::convex_polygon(
                                                            tri,
                                                            DUNGEONS_GOLD,
                                                            Stroke::NONE,
                                                        ));
                                                    }

                                                    // Bottom-right power pill + comparison arrow
                                                    let pwr_r = Rect::from_min_max(
                                                        Pos2::new(t_rect.max.x - 32.0, t_rect.max.y - 16.0),
                                                        t_rect.max - egui::vec2(2.0, 2.0),
                                                    );
                                                    p.rect_filled(
                                                        pwr_r,
                                                        CornerRadius::same(1),
                                                        Color32::from_rgba_unmultiplied(12, 11, 18, 224),
                                                    );
                                                    if item.power != eq_pwr {
                                                        let up = item.power > eq_pwr;
                                                        let ax = pwr_r.min.x + 6.0;
                                                        let ay = pwr_r.center().y;
                                                        let tri = if up {
                                                            vec![
                                                                Pos2::new(ax, ay - 3.5),
                                                                Pos2::new(ax + 3.5, ay + 2.5),
                                                                Pos2::new(ax - 3.5, ay + 2.5),
                                                            ]
                                                        } else {
                                                            vec![
                                                                Pos2::new(ax, ay + 3.5),
                                                                Pos2::new(ax + 3.5, ay - 2.5),
                                                                Pos2::new(ax - 3.5, ay - 2.5),
                                                            ]
                                                        };
                                                        p.add(Shape::convex_polygon(
                                                            tri,
                                                            if up { DUNGEONS_EMERALD } else { DUNGEONS_HEART_RED },
                                                            Stroke::NONE,
                                                        ));
                                                    }
                                                    p.text(
                                                        Pos2::new(pwr_r.max.x - 3.0, pwr_r.center().y),
                                                        Align2::RIGHT_CENTER,
                                                        format!("{}", item.power),
                                                        FontId::monospace(10.0),
                                                        Color32::WHITE,
                                                    );

                                                    if resp.double_clicked() {
                                                        action = Some(DungeonsUiAction::EquipItem(orig_idx));
                                                    } else if resp.clicked() {
                                                        action = Some(DungeonsUiAction::SelectInventorySlot(
                                                            DungeonsSelectedSlot::Backpack(orig_idx),
                                                        ));
                                                    }
                                                    resp.on_hover_text(format!(
                                                        "{} [{}] PWR {}\nClick to inspect | Double-click to equip",
                                                        item.name,
                                                        item.rarity.label(),
                                                        item.power
                                                    ));
                                                }
                                            });
                                            ui.add_space(tile_gap);
                                        }
                                    }
                                });
                        },
                    );

                    // ═══ COLUMN 3 (RIGHT 34%): ITEM INSPECTOR + SALVAGE + 3 DIAMOND ENCHANTMENTS (IMAGE 4!) ═══
                    ui.allocate_ui_with_layout(
                        egui::vec2(right_w, body_h),
                        egui::Layout::top_down(egui::Align::LEFT),
                        |ui| {
                            // Resolve selected item from `engine.selected_slot` (equipped OR backpack!)
                            let (sel_item, is_equipped, ench_target_idx, bp_idx_opt): (
                                &DungeonsItem,
                                bool,
                                Option<usize>,
                                Option<usize>,
                            ) = match engine.selected_slot {
                                DungeonsSelectedSlot::EquippedMelee => {
                                    (&engine.equipped_melee, true, Some(usize::MAX), None)
                                }
                                DungeonsSelectedSlot::EquippedArmor => {
                                    (&engine.equipped_armor, true, Some(usize::MAX - 1), None)
                                }
                                DungeonsSelectedSlot::EquippedRanged => {
                                    (&engine.equipped_ranged, true, Some(usize::MAX - 2), None)
                                }
                                DungeonsSelectedSlot::EquippedArtifact(i) => {
                                    if let Some(it) = engine.equipped_artifacts.get(i).and_then(|o| o.as_ref()) {
                                        (it, true, None, None)
                                    } else {
                                        (&engine.equipped_melee, true, Some(usize::MAX), None)
                                    }
                                }
                                DungeonsSelectedSlot::Backpack(i) => {
                                    if let Some(it) = engine.backpack.get(i) {
                                        let ench_id = if it.slot == GearSlot::Artifact {
                                            None
                                        } else {
                                            Some(i)
                                        };
                                        (it, false, ench_id, Some(i))
                                    } else {
                                        (&engine.equipped_melee, true, Some(usize::MAX), None)
                                    }
                                }
                            };

                            // 3A. Top Inspector Header (Power Comparison + Rarity Pill + HUGE Name + Large Item Icon)
                            let (hdr_rect, _) =
                                ui.allocate_exact_size(egui::vec2(right_w, 98.0), Sense::hover());
                            let p = ui.painter();
                            let rcol = sel_item.rarity.color();

                            // Large painted item icon on right side (68x68)
                            let icon_box = Rect::from_min_size(
                                Pos2::new(hdr_rect.max.x - 74.0, hdr_rect.min.y + 10.0),
                                egui::vec2(72.0, 72.0),
                            );
                            paint_beveled_stone_slot(
                                p,
                                icon_box,
                                Some(rcol),
                                false,
                            );
                            paint_gear_icon(
                                p,
                                icon_box.center(),
                                58.0,
                                sel_item.slot,
                                sel_item.rarity,
                                &sel_item.name,
                                sel_item.artifact_kind,
                            );

                            // Comparison arrow / EQUIPPED tag
                            let eq_pwr = equipped_power_for(sel_item.slot);
                            if is_equipped {
                                let tag_r = Rect::from_min_size(hdr_rect.min, egui::vec2(78.0, 17.0));
                                p.rect_filled(tag_r, CornerRadius::same(2), Color32::from_rgb(48, 42, 66));
                                p.rect_stroke(tag_r, CornerRadius::same(2), Stroke::new(1.0, DUNGEONS_GOLD), StrokeKind::Inside);
                                p.text(tag_r.center(), Align2::CENTER_CENTER, "EQUIPPED", FontId::monospace(9.5), DUNGEONS_GOLD);
                            } else {
                                let delta = sel_item.power as i32 - eq_pwr as i32;
                                let (arrow_col, lbl) = if delta > 0 {
                                    (DUNGEONS_EMERALD, format!("+{delta} PWR UPGRADE"))
                                } else if delta < 0 {
                                    (DUNGEONS_HEART_RED, format!("{delta} PWR LOWER"))
                                } else {
                                    (DUNGEONS_COMMON, "EQUAL POWER".into())
                                };
                                let ax = hdr_rect.min.x + 6.0;
                                let ay = hdr_rect.min.y + 8.0;
                                let tri = if delta >= 0 {
                                    vec![
                                        Pos2::new(ax, ay - 5.0),
                                        Pos2::new(ax + 5.0, ay + 4.0),
                                        Pos2::new(ax - 5.0, ay + 4.0),
                                    ]
                                } else {
                                    vec![
                                        Pos2::new(ax, ay + 5.0),
                                        Pos2::new(ax + 5.0, ay - 4.0),
                                        Pos2::new(ax - 5.0, ay - 4.0),
                                    ]
                                };
                                p.add(Shape::convex_polygon(tri, arrow_col, Stroke::NONE));
                                p.text(
                                    Pos2::new(ax + 10.0, ay),
                                    Align2::LEFT_CENTER,
                                    lbl,
                                    FontId::monospace(9.5),
                                    arrow_col,
                                );
                            }

                            // Big Power integer + Rarity Pill
                            paint_shadowed_text(
                                p,
                                Pos2::new(hdr_rect.min.x, hdr_rect.min.y + 32.0),
                                Align2::LEFT_CENTER,
                                format!("{}", sel_item.power),
                                FontId::proportional(24.0),
                                Color32::WHITE,
                            );
                            let rar_pill = Rect::from_min_size(
                                Pos2::new(hdr_rect.min.x + 42.0, hdr_rect.min.y + 23.0),
                                egui::vec2(66.0, 18.0),
                            );
                            p.rect_filled(rar_pill, CornerRadius::same(2), rcol);
                            p.text(
                                rar_pill.center(),
                                Align2::CENTER_CENTER,
                                sel_item.rarity.label(),
                                FontId::monospace(9.5),
                                Color32::from_rgb(18, 16, 22),
                            );

                            // HUGE Bold Uppercase ITEM NAME
                            paint_shadowed_text(
                                p,
                                Pos2::new(hdr_rect.min.x, hdr_rect.min.y + 56.0),
                                Align2::LEFT_TOP,
                                sel_item.name.to_uppercase(),
                                FontId::proportional(17.5),
                                Color32::WHITE,
                            );
                            p.text(
                                Pos2::new(hdr_rect.min.x, hdr_rect.min.y + 80.0),
                                Align2::LEFT_TOP,
                                format!("{} SLOT", sel_item.slot.label().to_uppercase()),
                                FontId::monospace(9.5),
                                DUNGEONS_TEXT_DIM,
                            );

                            ui.add_space(6.0);

                            // 3B. Stat Rows with Painted Icons + Passive Description
                            let role_text = match sel_item.slot {
                                GearSlot::Melee => "3-Hit Cleave Combo & Knockback",
                                GearSlot::Armor => "Reinforced Armor & Max Health",
                                GearSlot::Ranged => "Precision Charged Arrow Volley",
                                GearSlot::Artifact => "Active Hotbar Artifact Ability",
                            };
                            for (is_primary, line) in [(true, sel_item.stat_label()), (false, role_text.to_string())] {
                                let (r, _) = ui.allocate_exact_size(egui::vec2(right_w, 20.0), Sense::hover());
                                let sp = ui.painter();
                                let c = Pos2::new(r.min.x + 9.0, r.center().y);
                                let dia = vec![
                                    Pos2::new(c.x, c.y - 6.0),
                                    Pos2::new(c.x + 6.0, c.y),
                                    Pos2::new(c.x, c.y + 6.0),
                                    Pos2::new(c.x - 6.0, c.y),
                                ];
                                sp.add(Shape::convex_polygon(
                                    dia,
                                    if is_primary { rcol } else { DUNGEONS_XP_PURPLE },
                                    Stroke::new(1.0, Color32::WHITE),
                                ));
                                sp.text(
                                    Pos2::new(r.min.x + 22.0, r.center().y),
                                    Align2::LEFT_CENTER,
                                    line,
                                    FontId::proportional(if is_primary { 13.0 } else { 11.5 }),
                                    if is_primary { Color32::WHITE } else { DUNGEONS_COMMON },
                                );
                            }
                            ui.add_space(4.0);
                            ui.label(
                                RichText::new(&sel_item.bonus_desc)
                                    .size(11.0)
                                    .color(DUNGEONS_TEXT_DIM),
                            );

                            ui.add_space(10.0);

                            // 3C. EQUIP & SALVAGE Action Row (Matches Image 4 right-side SALVAGE button!)
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 8.0;
                                if let Some(bp_idx) = bp_idx_opt {
                                    let eq_w = (right_w * 0.44).clamp(90.0, 140.0);
                                    if paint_minecraft_green_button(
                                        ui,
                                        egui::vec2(eq_w, 34.0),
                                        "EQUIP",
                                        None,
                                    )
                                    .clicked()
                                    {
                                        action = Some(DungeonsUiAction::EquipItem(bp_idx));
                                    }
                                    let salv_w = (right_w - eq_w - 8.0).clamp(112.0, 172.0);
                                    let salv_lbl = format!("SALVAGE (+{} Em)", sel_item.salvage_emeralds);
                                    if paint_stone_button(
                                        ui,
                                        egui::vec2(salv_w, 34.0),
                                        &salv_lbl,
                                        None,
                                        true,
                                    )
                                    .clicked()
                                    {
                                        action = Some(DungeonsUiAction::SalvageItem(bp_idx));
                                    }
                                } else {
                                    let (eq_bar, _) =
                                        ui.allocate_exact_size(egui::vec2(right_w, 30.0), Sense::hover());
                                    let ep = ui.painter();
                                    ep.rect_filled(eq_bar, CornerRadius::same(2), Color32::from_rgb(32, 28, 44));
                                    ep.rect_stroke(eq_bar, CornerRadius::same(2), Stroke::new(1.2, DUNGEONS_GOLD), StrokeKind::Inside);
                                    ep.text(
                                        eq_bar.center(),
                                        Align2::CENTER_CENTER,
                                        "CURRENTLY EQUIPPED  |  FORGE AT BLACKSMITH",
                                        FontId::monospace(9.5),
                                        DUNGEONS_GOLD,
                                    );
                                }
                            });

                            ui.add_space(14.0);

                            // 3D. Bottom `Enchantments` Section — 3 ROTATED 45 deg DIAMOND SOCKETS (Image 4!)
                            ui.vertical_centered(|ui| {
                                ui.label(
                                    RichText::new("Enchantments")
                                        .size(14.5)
                                        .strong()
                                        .color(Color32::WHITE),
                                );
                                ui.label(
                                    RichText::new(if sel_item.slot == GearSlot::Artifact {
                                        "Artifacts scale with Hero Power Level".into()
                                    } else {
                                        format!("Available Enchantment Points: {}", engine.enchantment_points)
                                    })
                                    .size(10.0)
                                    .color(Color32::from_rgb(198, 134, 255)),
                                );
                            });
                            ui.add_space(8.0);

                            let sock_area_h = 116.0;
                            let (sock_rect, _) = ui.allocate_exact_size(
                                egui::vec2(right_w, sock_area_h),
                                Sense::hover(),
                            );
                            let dia_r = (right_w * 0.11).clamp(22.0, 30.0);
                            let spacing = (right_w / 3.0).clamp(68.0, 112.0);
                            let base_cx = sock_rect.center().x;
                            let dia_cy = sock_rect.min.y + dia_r + 12.0;

                            for slot_i in 0..3 {
                                let dcx = base_cx + ((slot_i as f32) - 1.0) * spacing;
                                let center = Pos2::new(dcx, dia_cy);
                                let hit_rect = Rect::from_center_size(
                                    center,
                                    egui::vec2(dia_r * 2.1, dia_r * 2.1),
                                );
                                let resp = ui.interact(
                                    hit_rect,
                                    ui.scope_id().with(("inv_ench_diamond", slot_i)),
                                    Sense::click(),
                                );
                                let dp = ui.painter();

                                let make_diamond = |c: Pos2, r: f32| -> Vec<Pos2> {
                                    vec![
                                        Pos2::new(c.x, c.y - r),
                                        Pos2::new(c.x + r, c.y),
                                        Pos2::new(c.x, c.y + r),
                                        Pos2::new(c.x - r, c.y),
                                    ]
                                };

                                if let Some(&(ekind, tier)) = sel_item.enchantments.get(slot_i) {
                                    let can_upgrade =
                                        ench_target_idx.is_some() && engine.enchantment_points > 0 && tier < 3;
                                    let fill = if tier > 0 {
                                        Color32::from_rgb(66, 26, 114)
                                    } else if resp.hovered() && can_upgrade {
                                        Color32::from_rgb(56, 36, 86)
                                    } else {
                                        Color32::from_rgb(34, 30, 44)
                                    };
                                    let rim = if resp.hovered() && can_upgrade {
                                        DUNGEONS_GOLD
                                    } else if tier > 0 {
                                        Color32::from_rgb(198, 114, 255)
                                    } else if can_upgrade {
                                        Color32::from_rgb(142, 92, 206)
                                    } else {
                                        Color32::from_rgb(94, 88, 112)
                                    };

                                    // Outer dark beveled diamond + glowing inner diamond
                                    dp.add(Shape::convex_polygon(
                                        make_diamond(center, dia_r + 3.0),
                                        Color32::from_rgb(14, 12, 20),
                                        Stroke::new(1.2, Color32::from_rgb(56, 52, 68)),
                                    ));
                                    dp.add(Shape::convex_polygon(
                                        make_diamond(center, dia_r),
                                        fill,
                                        Stroke::new(2.2, rim),
                                    ));
                                    dp.add(Shape::closed_line(
                                        make_diamond(center, dia_r * 0.78),
                                        Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 45)),
                                    ));

                                    paint_enchantment_rune_icon(dp, center, dia_r * 1.15, ekind, tier > 0);

                                    // 3 Mini Rotated Diamond Tier Pips (I / II / III) underneath
                                    let pip_y = center.y + dia_r + 12.0;
                                    for p_i in 0..3u8 {
                                        let pc = Pos2::new(dcx + ((p_i as f32) - 1.0) * 11.0, pip_y);
                                        let filled = p_i < tier;
                                        dp.add(Shape::convex_polygon(
                                            make_diamond(pc, 4.0),
                                            if filled {
                                                Color32::from_rgb(206, 124, 255)
                                            } else {
                                                Color32::from_rgb(32, 28, 42)
                                            },
                                            Stroke::new(
                                                1.1,
                                                if filled { DUNGEONS_GOLD } else { Color32::from_rgb(98, 92, 118) },
                                            ),
                                        ));
                                    }

                                    // Enchantment name below pips
                                    dp.text(
                                        Pos2::new(dcx, pip_y + 14.0),
                                        Align2::CENTER_CENTER,
                                        ekind.label(),
                                        FontId::monospace(9.5),
                                        if tier > 0 {
                                            Color32::from_rgb(228, 178, 255)
                                        } else {
                                            Color32::from_rgb(184, 174, 206)
                                        },
                                    );

                                    if resp.clicked() && can_upgrade && let Some(item_id) = ench_target_idx {
                                        action = Some(DungeonsUiAction::EnchantItem(item_id, slot_i));
                                    }
                                    let tip_hint = if tier >= 3 {
                                        "MAX TIER (III)"
                                    } else if can_upgrade {
                                        "Click to upgrade (+1 Tier, costs 1 Enchantment Point)"
                                    } else {
                                        "Level up to earn Enchantment Points"
                                    };
                                    resp.on_hover_text(format!(
                                        "{} (Tier {}/3)\n{}\n{}",
                                        ekind.label(),
                                        tier,
                                        ekind.description(),
                                        tip_hint
                                    ));
                                } else {
                                    // Recessed Empty Diamond Socket (matches Image 4 right-most locked diamond!)
                                    dp.add(Shape::convex_polygon(
                                        make_diamond(center, dia_r + 2.0),
                                        Color32::from_rgb(16, 14, 22),
                                        Stroke::new(1.2, Color32::from_rgb(52, 48, 62)),
                                    ));
                                    dp.add(Shape::convex_polygon(
                                        make_diamond(center, dia_r * 0.86),
                                        Color32::from_rgb(32, 30, 40),
                                        Stroke::new(1.6, Color32::from_rgb(84, 80, 98)),
                                    ));
                                    dp.add(Shape::convex_polygon(
                                        make_diamond(center, dia_r * 0.42),
                                        Color32::from_rgb(20, 18, 26),
                                        Stroke::new(1.0, Color32::from_rgb(66, 62, 78)),
                                    ));
                                    dp.text(
                                        Pos2::new(dcx, center.y + dia_r + 18.0),
                                        Align2::CENTER_CENTER,
                                        "Empty Slot",
                                        FontId::monospace(9.0),
                                        Color32::from_rgb(132, 112, 162),
                                    );
                                }
                            }
                        },
                    );
                });
            });
        });

    action
}

/// Draws the Camp Vendor modal (Blacksmith Forge Upgrades, Village Merchant Shop, or Camp Elder Briefing).
pub fn draw_dungeons_camp_shop_overlay(
    ui: &mut Ui,
    rect: Rect,
    engine: &DungeonsEngine,
    vendor: DungeonsVendorKind,
) -> Option<DungeonsUiAction> {
    let mut action = None;
    let painter = ui.painter_at(rect);
    painter.rect_filled(
        rect,
        CornerRadius::ZERO,
        Color32::from_rgba_unmultiplied(8, 7, 14, 192),
    );

    let modal_w = (rect.width() - 64.0).clamp(440.0, 640.0);
    let modal_h = 390.0;
    let modal_rect = Rect::from_center_size(rect.center(), egui::vec2(modal_w, modal_h));
    let area_id = ui.scope_id().with("dungeons_camp_shop_modal");

    egui::Area::new(area_id)
        .order(egui::Order::Foreground)
        .fixed_pos(modal_rect.min)
        .show(ui.ctx(), |ui| {
            egui::Frame::NONE
                .fill(DUNGEONS_PANEL)
                .stroke(Stroke::new(2.0, DUNGEONS_EMERALD))
                .corner_radius(CornerRadius::same(4))
                .inner_margin(egui::Margin::same(18))
                .show(ui, |ui| {
                    ui.set_min_size(egui::vec2(modal_w - 36.0, modal_h - 36.0));
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(vendor.title())
                                .size(15.0)
                                .strong()
                                .color(DUNGEONS_GOLD),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if paint_stone_button(ui, egui::vec2(72.0, 26.0), "Close", Some("X"), false)
                                .clicked()
                            {
                                action = Some(DungeonsUiAction::CloseModal);
                            }
                            ui.add_space(6.0);
                            ui.label(
                                RichText::new(format!("{} Emeralds", engine.emeralds))
                                    .size(12.5)
                                    .strong()
                                    .color(DUNGEONS_EMERALD),
                            );
                        });
                    });
                    ui.label(RichText::new(vendor.subtitle()).size(11.5).color(DUNGEONS_TEXT_DIM));
                    ui.add_space(8.0);
                    ui.separator();
                    ui.add_space(8.0);

                    match vendor {
                        DungeonsVendorKind::Blacksmith => {
                            for (slot, item) in [
                                (GearSlot::Melee, &engine.equipped_melee),
                                (GearSlot::Armor, &engine.equipped_armor),
                                (GearSlot::Ranged, &engine.equipped_ranged),
                            ] {
                                egui::Frame::NONE
                                    .fill(DUNGEONS_CARD)
                                    .stroke(Stroke::new(1.3, item.rarity.color()))
                                    .corner_radius(CornerRadius::same(3))
                                    .inner_margin(egui::Margin::same(10))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            let (icon_r, _) =
                                                ui.allocate_exact_size(egui::vec2(38.0, 38.0), Sense::hover());
                                            paint_beveled_stone_slot(ui.painter(), icon_r, Some(item.rarity.color()), false);
                                            paint_gear_icon(
                                                ui.painter(),
                                                icon_r.center(),
                                                30.0,
                                                item.slot,
                                                item.rarity,
                                                &item.name,
                                                item.artifact_kind,
                                            );
                                            ui.vertical(|ui| {
                                                ui.label(
                                                    RichText::new(format!(
                                                        "{}: {} (PWR {})",
                                                        slot.label(),
                                                        item.name,
                                                        item.power
                                                    ))
                                                    .size(12.5)
                                                    .strong()
                                                    .color(item.rarity.color()),
                                                );
                                                ui.label(
                                                    RichText::new(format!(
                                                        "Current: {}  ->  Forge: +6 Power & +16% Stat",
                                                        item.stat_label()
                                                    ))
                                                    .size(10.5)
                                                    .color(DUNGEONS_TEXT_DIM),
                                                );
                                            });
                                            ui.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |ui| {
                                                    if ui
                                                        .add_enabled(
                                                            engine.emeralds >= 30,
                                                            egui::Button::new(
                                                                RichText::new("FORGE (30 Em)")
                                                                    .size(11.5)
                                                                    .strong()
                                                                    .color(Color32::from_rgb(16, 22, 16)),
                                                            )
                                                            .fill(DUNGEONS_GOLD),
                                                        )
                                                        .clicked()
                                                    {
                                                        action = Some(DungeonsUiAction::UpgradeEquippedGear(slot));
                                                    }
                                                },
                                            );
                                        });
                                    });
                                ui.add_space(6.0);
                            }
                        }
                        DungeonsVendorKind::VillageMerchant => {
                            egui::ScrollArea::vertical().max_height(240.0).show(ui, |ui| {
                                if engine.shop_stock.is_empty() {
                                    ui.label(
                                        RichText::new("Sold out! Come back on your next dungeon run.")
                                            .color(DUNGEONS_TEXT_DIM),
                                    );
                                }
                                for (idx, item) in engine.shop_stock.iter().enumerate() {
                                    egui::Frame::NONE
                                        .fill(DUNGEONS_CARD)
                                        .stroke(Stroke::new(1.3, item.rarity.color()))
                                        .corner_radius(CornerRadius::same(3))
                                        .inner_margin(egui::Margin::same(8))
                                        .show(ui, |ui| {
                                            ui.horizontal(|ui| {
                                                let (icon_r, _) = ui.allocate_exact_size(
                                                    egui::vec2(38.0, 38.0),
                                                    Sense::hover(),
                                                );
                                                paint_beveled_stone_slot(
                                                    ui.painter(),
                                                    icon_r,
                                                    Some(item.rarity.color()),
                                                    false,
                                                );
                                                paint_gear_icon(
                                                    ui.painter(),
                                                    icon_r.center(),
                                                    30.0,
                                                    item.slot,
                                                    item.rarity,
                                                    &item.name,
                                                    item.artifact_kind,
                                                );
                                                ui.vertical(|ui| {
                                                    ui.label(
                                                        RichText::new(format!(
                                                            "{}  [{} | PWR {}]",
                                                            item.name,
                                                            item.rarity.label(),
                                                            item.power
                                                        ))
                                                        .size(12.0)
                                                        .strong()
                                                        .color(item.rarity.color()),
                                                    );
                                                    ui.label(
                                                        RichText::new(format!(
                                                            "{} - {}",
                                                            item.stat_label(),
                                                            item.bonus_desc
                                                        ))
                                                        .size(10.5)
                                                        .color(DUNGEONS_TEXT_DIM),
                                                    );
                                                });
                                                ui.with_layout(
                                                    egui::Layout::right_to_left(egui::Align::Center),
                                                    |ui| {
                                                        if ui
                                                            .add_enabled(
                                                                engine.emeralds >= item.price_emeralds,
                                                                egui::Button::new(
                                                                    RichText::new(format!(
                                                                        "BUY ({} Em)",
                                                                        item.price_emeralds
                                                                    ))
                                                                    .size(11.0)
                                                                    .strong()
                                                                    .color(Color32::from_rgb(16, 24, 16)),
                                                                )
                                                                .fill(DUNGEONS_EMERALD),
                                                            )
                                                            .clicked()
                                                        {
                                                            action = Some(DungeonsUiAction::BuyShopItem(idx));
                                                        }
                                                    },
                                                );
                                            });
                                        });
                                    ui.add_space(5.0);
                                }
                            });
                        }
                        DungeonsVendorKind::CampElder => {
                            ui.label(
                                RichText::new("MISSION OBJECTIVES")
                                    .size(12.0)
                                    .strong()
                                    .color(DUNGEONS_GOLD),
                            );
                            ui.add_space(6.0);
                            for line in [
                                "1. Cross the Oak Bridge into Creeper Woods and defeat the ambush pack to unlock the Iron Gate.",
                                "2. Raid the Enchanted Ruins Clearing, watch for the Enchanted Vindicator, and claim the Gold Chest.",
                                "3. Enter the Ember Citadel Arena and vanquish the Redstone Golem - dodge red seismic telegraphs!",
                                "4. Open the Obsidian Victory Chest to claim Unique loot and finish the mission.",
                            ] {
                                ui.label(RichText::new(line).size(12.0).color(Color32::WHITE));
                                ui.add_space(4.0);
                            }
                            ui.add_space(12.0);
                            if paint_minecraft_green_button(
                                ui,
                                egui::vec2(210.0, 38.0),
                                "INTO THE WOODS!",
                                None,
                            )
                            .clicked()
                            {
                                action = Some(DungeonsUiAction::CloseModal);
                            }
                        }
                    }
                });
        });

    action
}

/// Draws the Controls help modal when [`DungeonsPhase::ControlsModal`] is active.
pub fn draw_dungeons_controls_overlay(
    ui: &mut Ui,
    rect: Rect,
    _engine: &DungeonsEngine,
) -> Option<DungeonsUiAction> {
    let mut action = None;
    let painter = ui.painter_at(rect);
    painter.rect_filled(
        rect,
        CornerRadius::ZERO,
        Color32::from_rgba_unmultiplied(8, 7, 14, 190),
    );
    let card_w = 450.0;
    let card_h = 340.0;
    let card_rect = Rect::from_center_size(rect.center(), egui::vec2(card_w, card_h));

    egui::Area::new(ui.scope_id().with("dungeons_controls_modal"))
        .order(egui::Order::Foreground)
        .fixed_pos(card_rect.min)
        .show(ui.ctx(), |ui| {
            egui::Frame::NONE
                .fill(DUNGEONS_PANEL)
                .stroke(Stroke::new(2.0, DUNGEONS_GOLD))
                .corner_radius(CornerRadius::same(4))
                .inner_margin(egui::Margin::same(18))
                .show(ui, |ui| {
                    ui.set_min_size(egui::vec2(card_w - 36.0, card_h - 36.0));
                    ui.vertical_centered(|ui| {
                        ui.label(
                            RichText::new("DUNGEONS CONTROLS")
                                .size(17.0)
                                .strong()
                                .color(DUNGEONS_GOLD),
                        );
                        ui.add_space(10.0);
                    });
                    for (k, desc) in [
                        ("LMB / WASD", "Click-to-Move / Isometric Walk & 3-Hit Melee Combo"),
                        ("RMB", "Fire Ranged Bow toward Cursor"),
                        ("Space", "Dodge Roll with invulnerability frames"),
                        ("1 / 2 / 3", "Activate Equipped Artifacts (Mushroom, Lightning, Shock)"),
                        ("E", "Drink Healing Potion"),
                        ("F", "Talk to Camp NPCs or Open Treasure Chests"),
                        ("I", "Open / Close Hero Gear & Enchantment Inventory"),
                        ("M", "Cycle Architectural Minimap Corner / Hide"),
                        ("H", "Switch Hero Skin (Campfire Menu)"),
                        ("Scroll", "Zoom Isometric Camera"),
                    ] {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(format!("{k:<12}"))
                                    .font(FontId::monospace(11.5))
                                    .strong()
                                    .color(DUNGEONS_EMERALD),
                            );
                            ui.label(RichText::new(desc).size(11.5).color(Color32::WHITE));
                        });
                    }
                    ui.add_space(14.0);
                    ui.vertical_centered(|ui| {
                        if paint_minecraft_green_button(ui, egui::vec2(170.0, 34.0), "RESUME", None)
                            .clicked()
                        {
                            action = Some(DungeonsUiAction::CloseModal);
                        }
                    });
                });
        });

    action
}

/// Draws the Victory or Defeat mission summary overlay (`PLAY AGAIN` / `RETURN TO CAMP` / `BACK TO EDITOR`).
pub fn draw_dungeons_end_overlay(
    ui: &mut Ui,
    rect: Rect,
    engine: &DungeonsEngine,
) -> Option<DungeonsUiAction> {
    let mut action = None;
    let is_victory = engine.phase == DungeonsPhase::Victory;
    let accent = if is_victory { DUNGEONS_GOLD } else { DUNGEONS_HEART_RED };
    let painter = ui.painter_at(rect);
    painter.rect_filled(
        rect,
        CornerRadius::ZERO,
        Color32::from_rgba_unmultiplied(8, 7, 14, 196),
    );

    let card_w = 440.0;
    let card_h = 330.0;
    let card_rect = Rect::from_center_size(rect.center(), egui::vec2(card_w, card_h));

    egui::Area::new(ui.scope_id().with("dungeons_end_overlay"))
        .order(egui::Order::Foreground)
        .fixed_pos(card_rect.min)
        .show(ui.ctx(), |ui| {
            egui::Frame::NONE
                .fill(DUNGEONS_PANEL)
                .stroke(Stroke::new(2.0, accent))
                .corner_radius(CornerRadius::same(4))
                .inner_margin(egui::Margin::same(20))
                .show(ui, |ui| {
                    ui.set_min_size(egui::vec2(card_w - 40.0, card_h - 40.0));
                    ui.vertical_centered(|ui| {
                        ui.label(
                            RichText::new(if is_victory {
                                "VICTORY - MISSION COMPLETE!"
                            } else {
                                "DEFEATED IN THE DUNGEON"
                            })
                            .size(21.0)
                            .strong()
                            .color(accent),
                        );
                        ui.add_space(10.0);
                        ui.label(
                            RichText::new(format!(
                                "Enemies Slain: {}   |   Bosses Defeated: {}",
                                engine.enemies_slain, engine.bosses_defeated
                            ))
                            .size(13.0)
                            .color(Color32::WHITE),
                        );
                        ui.label(
                            RichText::new(format!(
                                "Emeralds Earned: {}   |   Loot Found: {}   |   Chests: {}",
                                engine.emeralds_earned, engine.loot_found, engine.chests_opened
                            ))
                            .size(12.5)
                            .color(DUNGEONS_EMERALD),
                        );
                        ui.label(
                            RichText::new(format!(
                                "Hero Level {}  |  Power Level {}",
                                engine.level,
                                engine.power_level()
                            ))
                            .size(11.5)
                            .color(DUNGEONS_XP_PURPLE),
                        );

                        ui.add_space(18.0);
                        if paint_minecraft_green_button(
                            ui,
                            egui::vec2(240.0, 38.0),
                            "PLAY AGAIN",
                            Some("R"),
                        )
                        .clicked()
                        {
                            action = Some(DungeonsUiAction::ResetRun);
                        }
                        ui.add_space(8.0);
                        if paint_stone_button(
                            ui,
                            egui::vec2(240.0, 32.0),
                            "CAMP & GEAR",
                            Some("I"),
                            true,
                        )
                        .clicked()
                        {
                            action = Some(DungeonsUiAction::OpenInventory);
                        }
                        ui.add_space(8.0);
                        if paint_stone_button(
                            ui,
                            egui::vec2(240.0, 30.0),
                            "BACK TO EDITOR",
                            Some("Esc"),
                            false,
                        )
                        .clicked()
                        {
                            action = Some(DungeonsUiAction::BackToEditor);
                        }
                    });
                });
        });

    action
}

/// Blender-clean `studio_ui_kit` inspector panel for authoring [`DungeonsConfig`] in the Studio Editor.
pub fn draw_dungeons_config_panel(ui: &mut Ui, config: &mut DungeonsConfig) -> bool {
    let mut changed = false;
    let diff_badge = config.difficulty.label();

    collapsible_section(
        ui,
        "dungeons_arpg_rules",
        "Minecraft Dungeons ARPG Rules",
        Some((diff_badge, PillTone::Info)),
        true,
        |ui| {
            property_row(
                ui,
                "Difficulty",
                Some("Scales enemy HP, damage, and loot Power Level bonus"),
                |ui, w| {
                    egui::ComboBox::from_id_salt("dungeons_difficulty_combo")
                        .selected_text(config.difficulty.label())
                        .width(w)
                        .show_ui(ui, |ui| {
                            for tier in DungeonsDifficulty::ALL {
                                if ui
                                    .selectable_value(&mut config.difficulty, tier, tier.label())
                                    .changed()
                                {
                                    changed = true;
                                }
                            }
                        });
                },
            );
            property_row(
                ui,
                "Hero Skin",
                Some("Default playable hero skin (e.g. kai, steve, alex)"),
                |ui, w| {
                    changed |= ui
                        .add(egui::TextEdit::singleline(&mut config.hero_skin).desired_width(w))
                        .changed();
                },
            );

            ui.add_space(4.0);
            collapsible_section(
                ui,
                "dungeons_hero_tuning",
                "Hero Movement, Roll & Potion",
                None,
                true,
                |ui| {
                    changed |= property_slider(
                        ui,
                        "Move Speed",
                        &mut config.move_speed,
                        4.0..=14.0,
                        " b/s",
                        Some("Hero isometric walking speed in blocks/sec"),
                    )
                    .changed();
                    changed |= property_slider(
                        ui,
                        "Roll Speed",
                        &mut config.roll_speed,
                        8.0..=24.0,
                        " b/s",
                        Some("Burst velocity during Dodge Roll"),
                    )
                    .changed();
                    changed |= property_slider(
                        ui,
                        "Roll Cooldown",
                        &mut config.roll_cooldown_s,
                        0.6..=6.0,
                        " s",
                        Some("Cooldown between Dodge Rolls"),
                    )
                    .changed();
                    changed |= property_slider(
                        ui,
                        "Potion Heal",
                        &mut config.potion_heal_frac,
                        0.25..=1.0,
                        "x",
                        Some("Fraction of Max HP restored by Healing Potion [E]"),
                    )
                    .changed();
                    changed |= property_slider(
                        ui,
                        "Potion CD",
                        &mut config.potion_cooldown_s,
                        5.0..=45.0,
                        " s",
                        Some("Healing Potion recharge time in seconds"),
                    )
                    .changed();
                },
            );

            ui.add_space(4.0);
            collapsible_section(
                ui,
                "dungeons_combat_scaling",
                "Enemies & Loot Scaling",
                None,
                false,
                |ui| {
                    changed |= property_slider(
                        ui,
                        "Enemy HP",
                        &mut config.enemy_hp_scale,
                        0.4..=3.0,
                        "x",
                        Some("Global enemy health multiplier"),
                    )
                    .changed();
                    changed |= property_slider(
                        ui,
                        "Enemy DMG",
                        &mut config.enemy_dmg_scale,
                        0.4..=3.0,
                        "x",
                        Some("Global enemy damage multiplier"),
                    )
                    .changed();
                    changed |= property_slider(
                        ui,
                        "Drop Rate",
                        &mut config.drop_rate_mult,
                        0.5..=3.0,
                        "x",
                        Some("Multiplier on gear, bread, and arrow drops"),
                    )
                    .changed();
                },
            );
        },
    );

    changed
}

// ── Comprehensive Unit Tests ─────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    fn flat_floor(c: IVec3) -> bool {
        c.y <= 63
    }

    #[test]
    fn dungeons_world_builder_generates_all_four_zones_and_landmarks() {
        let origin = IVec3::new(0, 64, 0);
        let blocks = build_dungeons_world_blocks(origin);
        assert!(
            blocks.len() > 8000,
            "Creeper Woods → Ember Citadel must be richly built, got {}",
            blocks.len()
        );
        // Zone 0 Isolated Dark Forest Hero Glade (x = -46..=-22, z = -10..=16)
        assert!(blocks.iter().any(|(p, b)| *p == IVec3::new(-36, 64, 5) && b == "minecraft:campfire"));
        assert!(blocks.iter().any(|(p, b)| {
            (-38..=-36).contains(&p.x) && (0..=2).contains(&p.z) && b == "minecraft:orange_terracotta"
        }));
        assert!(blocks.iter().any(|(p, b)| {
            (-38..=-36).contains(&p.x) && (0..=2).contains(&p.z) && b == "minecraft:white_wool"
        }));
        assert!(blocks.iter().any(|(p, b)| p.x <= -22 && b == "minecraft:dark_oak_log"));
        assert!(blocks.iter().any(|(p, b)| p.x <= -22 && b == "minecraft:spruce_log"));
        assert!(blocks.iter().any(|(p, b)| p.x <= -22 && b == "minecraft:podzol"));
        assert!(blocks.iter().any(|(p, b)| p.x <= -22 && b == "minecraft:moss_block"));
        assert!(blocks.iter().any(|(p, b)| p.x <= -22 && b == "minecraft:fern"));
        // Hero standing spot in Zone 0 glade (-34, 64, 5) is unobstructed open air above mossy stone
        assert!(!blocks.iter().any(|(p, _)| *p == IVec3::new(-34, 64, 5)));
        assert!(blocks.iter().any(|(p, b)| {
            *p == IVec3::new(-34, 63, 5)
                && (b == "minecraft:mossy_cobblestone" || b == "minecraft:cobblestone")
        }));
        // Zone 1 Camp landmarks + Campfire Adventurer's Tent
        assert!(blocks.iter().any(|(p, b)| *p == IVec3::new(0, 64, 7) && b == "minecraft:campfire"));
        assert!(blocks.iter().any(|(_, b)| b == "minecraft:anvil"));
        assert!(blocks.iter().any(|(_, b)| b == "minecraft:lectern"));
        assert!(blocks.iter().any(|(p, b)| {
            (-4..=-2).contains(&p.x) && (2..=5).contains(&p.z) && b == "minecraft:orange_terracotta"
        }));
        assert!(blocks.iter().any(|(p, b)| {
            (-4..=-2).contains(&p.x) && (2..=5).contains(&p.z) && b == "minecraft:white_wool"
        }));
        assert!(blocks.iter().any(|(p, b)| p.x == -5 && (3..=4).contains(&p.z) && b == "minecraft:barrel"));
        // Zero static vanilla chest overlap blocks — crisp pedestals underneath all 3 dynamic 3D chests!
        assert!(!blocks.iter().any(|(_, b)| b == "minecraft:chest"));
        assert!(!blocks.iter().any(|(_, b)| b == "minecraft:ender_chest"));
        assert!(!blocks.iter().any(|(p, _)| *p == IVec3::new(-10, 64, 30)));
        assert!(!blocks.iter().any(|(p, _)| *p == IVec3::new(9, 65, 58)));
        assert!(!blocks.iter().any(|(p, _)| *p == IVec3::new(0, 65, 99)));
        // Zone 2 Ambush Gate + Wooden Chest pedestal
        assert!(blocks.iter().any(|(_, b)| b == "minecraft:iron_bars"));
        assert!(blocks.iter().any(|(p, b)| *p == IVec3::new(-10, 63, 30) && b == "minecraft:polished_andesite"));
        // Zone 3 Enchanted Ruins + Fancy Gold Chest pedestal
        assert!(blocks.iter().any(|(p, b)| *p == IVec3::new(9, 64, 58) && b == "minecraft:gilded_blackstone"));
        // Zone 4 Ember Citadel + Redstone + Obsidian Boss Chest pedestal + Return Portal
        assert!(blocks.iter().any(|(_, b)| b == "minecraft:redstone_block"));
        assert!(blocks.iter().any(|(p, b)| *p == IVec3::new(0, 64, 99) && b == "minecraft:crying_obsidian"));
        assert!(blocks.iter().any(|(_, b)| b == "minecraft:purple_stained_glass"));
    }

    #[test]
    fn dungeons_click_to_move_collision_and_step_up() {
        let origin = IVec3::new(0, 64, 0);
        let mut eng = DungeonsEngine::new(origin);
        eng.start_run();

        let start = eng.player_pos;
        let target = start + Vec3::new(3.0, 0.0, 4.0);
        for i in 0..45 {
            eng.tick(
                0.033,
                DungeonsInput {
                    click_move_target: if i == 0 { Some(target) } else { None },
                    ..Default::default()
                },
                flat_floor,
            );
        }
        assert!(
            eng.player_pos.distance(target) < 0.75,
            "hero should walk to click_move_target: pos={:?}, target={:?}",
            eng.player_pos,
            target
        );

        // Tall 2-block wall blocks horizontal progress
        let before_wall = eng.player_pos;
        let wall_x = before_wall.x.floor() as i32 + 1;
        let wall_solid = |c: IVec3| c.y <= 63 || (c.x == wall_x && (64..=66).contains(&c.y));
        for _ in 0..20 {
            eng.tick(
                0.033,
                DungeonsInput {
                    move_wasd: GlamVec2::new(1.0, 0.0),
                    ..Default::default()
                },
                wall_solid,
            );
        }
        assert!(
            eng.player_pos.x < wall_x as f32 + 0.1,
            "tall wall should block hero: x={}, wall_x={wall_x}",
            eng.player_pos.x
        );
    }

    #[test]
    fn dungeons_three_hit_melee_combo_ranged_arrows_and_dodge_roll_iframes() {
        let origin = IVec3::new(0, 64, 0);
        let mut eng = DungeonsEngine::new(origin);
        eng.start_run();

        // Position hero right next to first Zombie
        let zpos = eng.enemies[0].pos;
        eng.player_pos = zpos - Vec3::new(0.0, 0.0, 1.5);
        let initial_hp = eng.enemies[0].hp;

        // 3-hit melee combo
        let mut swings = Vec::new();
        for _ in 0..3 {
            eng.melee_cooldown = 0.0;
            let ev = eng.tick(
                0.016,
                DungeonsInput {
                    melee_pressed: true,
                    aim_world_pos: Some(zpos),
                    ..Default::default()
                },
                flat_floor,
            );
            swings.push(ev.melee_swing);
            assert!(ev.enemy_hit || !eng.enemies[0].alive);
        }
        assert_eq!(swings, vec![1, 2, 3]);
        assert!(eng.enemies[0].hp < initial_hp);

        // Ranged bow shot spawns arrow that hits enemy #1
        let e1_pos = eng.enemies[1].pos;
        let e1_hp = eng.enemies[1].hp;
        eng.player_pos = e1_pos - Vec3::new(0.0, 0.0, 6.0);
        let arrows_before = eng.arrows;
        let ev_bow = eng.tick(
            0.016,
            DungeonsInput {
                ranged_pressed: true,
                aim_world_pos: Some(e1_pos),
                ..Default::default()
            },
            flat_floor,
        );
        assert!(ev_bow.bow_fired);
        assert_eq!(eng.arrows, arrows_before - 1);
        for _ in 0..25 {
            eng.tick(0.02, DungeonsInput::default(), flat_floor);
        }
        assert!(eng.enemies[1].hp < e1_hp, "arrow should hit target enemy");

        // Dodge Roll grants i-frames against incoming damage
        let hp_before_roll = eng.hp;
        let ev_roll = eng.tick(
            0.016,
            DungeonsInput {
                move_wasd: GlamVec2::new(0.0, 1.0),
                roll_pressed: true,
                ..Default::default()
            },
            flat_floor,
        );
        assert!(ev_roll.roll_dashed);
        assert!(eng.invuln_timer > 0.2);
        let mut dummy = DungeonsStepEvents::default();
        eng.damage_player(50.0, &mut dummy);
        assert!(!dummy.player_hurt);
        assert_eq!(eng.hp, hp_before_roll);
    }

    #[test]
    fn dungeons_artifacts_deathcap_lightning_rod_and_shock_powder() {
        let origin = IVec3::new(0, 64, 0);
        let mut eng = DungeonsEngine::new(origin);
        eng.start_run();
        eng.souls = 60;

        // [1] Death Cap Mushroom
        let ev1 = eng.tick(
            0.016,
            DungeonsInput {
                artifact_pressed: [true, false, false],
                ..Default::default()
            },
            flat_floor,
        );
        assert_eq!(ev1.artifact_used, Some(ArtifactKind::DeathCapMushroom));
        assert!(eng.death_cap_timer > 6.0);
        assert!(eng.effective_attack_speed() > 1.5);

        // [2] Lightning Rod strikes target enemy & spends 15 Souls
        let target_pos = eng.enemies[0].pos;
        let hp_before = eng.enemies[0].hp;
        let ev2 = eng.tick(
            0.016,
            DungeonsInput {
                artifact_pressed: [false, true, false],
                aim_world_pos: Some(target_pos),
                ..Default::default()
            },
            flat_floor,
        );
        assert_eq!(ev2.artifact_used, Some(ArtifactKind::LightningRod));
        assert_eq!(eng.souls, 45);
        assert!(eng.enemies[0].hp < hp_before);

        // [3] Shock Powder stuns nearby enemies
        let e2_pos = eng.enemies[2].pos;
        eng.player_pos = e2_pos - Vec3::new(2.0, 0.0, 0.0);
        let ev3 = eng.tick(
            0.016,
            DungeonsInput {
                artifact_pressed: [false, false, true],
                ..Default::default()
            },
            flat_floor,
        );
        assert_eq!(ev3.artifact_used, Some(ArtifactKind::ShockPowder));
        assert!(eng.enemies[2].stun_timer > 2.5);
    }

    #[test]
    fn dungeons_creeper_explosion_ambush_gate_boss_victory_and_loot_economy() {
        let origin = IVec3::new(0, 64, 0);
        let mut eng = DungeonsEngine::new(origin);
        eng.start_run();

        // Trigger Creeper fuse telegraph and let it detonate
        let creeper_idx = eng
            .enemies
            .iter()
            .position(|e| e.kind == DungeonsEnemyKind::Creeper)
            .expect("Creeper present");
        let cpos = eng.enemies[creeper_idx].pos;
        eng.player_pos = cpos - Vec3::new(0.0, 0.0, 1.8);
        let mut exploded = false;
        for _ in 0..45 {
            let ev = eng.tick(0.03, DungeonsInput::default(), flat_floor);
            if ev.creeper_exploded {
                exploded = true;
                break;
            }
        }
        assert!(exploded, "Creeper must arm fuse telegraph and explode");
        assert!(!eng.enemies[creeper_idx].alive);

        // Defeat remaining Zone 2 enemies -> Ambush Gate #1 opens with air block_edits!
        for enemy in &mut eng.enemies {
            if enemy.zone == 2 {
                enemy.alive = false;
                enemy.hp = 0.0;
            }
        }
        let ev_gate = eng.tick(0.016, DungeonsInput::default(), flat_floor);
        assert!(ev_gate.gate_opened);
        assert!(eng.ambush1_cleared);
        assert!(
            ev_gate
                .block_edits
                .iter()
                .any(|(c, b)| c.z == 42 && b == "minecraft:air")
        );

        // Enter Boss Arena (seals Boss Gate) then defeat Redstone Golem -> re-opens gate
        eng.player_pos = Vec3::new(0.5, 64.0, 78.0);
        let ev_enter = eng.tick(0.016, DungeonsInput::default(), flat_floor);
        assert!(eng.boss_engaged);
        assert!(
            ev_enter
                .block_edits
                .iter()
                .any(|(c, b)| c.z == 74 && b == "minecraft:iron_bars")
        );

        let boss_idx = eng
            .enemies
            .iter()
            .position(|e| e.kind == DungeonsEnemyKind::BossRedstoneGolem)
            .expect("Boss present");
        let mut boss_ev = DungeonsStepEvents::default();
        eng.damage_enemy(boss_idx, 9999.0, true, Vec3::ZERO, &mut boss_ev);
        assert!(boss_ev.boss_defeated);
        assert!(eng.boss_defeated);
        assert!(boss_ev.gate_opened);

        // Open Obsidian Victory Chest -> animated lid & loot fountain -> delayed Victory phase!
        eng.player_pos = Vec3::new(0.5, 64.0, 98.5);
        let ev_win = eng.tick(
            0.016,
            DungeonsInput {
                interact_pressed: true,
                ..Default::default()
            },
            flat_floor,
        );
        assert!(ev_win.chest_opened);
        assert_eq!(
            eng.phase,
            DungeonsPhase::Playing,
            "Victory should wait while Obsidian chest lid swings & unique loot fountain erupts"
        );
        for _ in 0..42 {
            eng.tick(0.03, DungeonsInput::default(), flat_floor);
        }
        assert_eq!(eng.phase, DungeonsPhase::Victory);

        // Gear Equip, Enchant, Salvage, Blacksmith Forge & Merchant Buy
        eng.emeralds = 200;
        eng.enchantment_points = 3;
        assert!(eng.enchant_backpack_item(0, 0));
        assert!(eng.equip_backpack_item(0));
        assert!(eng.upgrade_equipped_gear(GearSlot::Melee));
        assert!(eng.buy_shop_item(0));
        let salvaged = eng.salvage_backpack_item(0);
        assert!(salvaged > 0);
    }

    #[test]
    fn dungeons_headless_egui_renders_all_six_overlays_and_narrow_dock_config() {
        let ctx = egui::Context::default();
        studio_ui_kit::apply_studio_theme(&ctx);
        let vp = Rect::from_min_size(Pos2::ZERO, egui::vec2(1280.0, 720.0));
        let raw = egui::RawInput {
            screen_rect: Some(vp),
            ..Default::default()
        };

        let mut eng = DungeonsEngine::new(IVec3::new(0, 64, 0));
        eng.start_run();
        eng.boss_engaged = true;
        eng.nearby_prompt = Some("[F] Forge Upgrades — Blacksmith".into());
        eng.push_floating_number(
            eng.player_pos + Vec3::Y * 2.0,
            "84!".into(),
            FloatingNumberKind::Crit,
        );

        // 1. Title Overlay
        let mut out = ctx.run_ui(raw.clone(), |ui| {
            let _ = draw_dungeons_title_overlay(ui, vp, &eng);
        });
        out.textures_delta.clear();
        // 1b. Hero Select Overlay (with & without 3D GPU Hero Preview TextureId)
        let mut out = ctx.run_ui(raw.clone(), |ui| {
            let _ = draw_dungeons_hero_select_overlay(ui, vp, &eng, None);
            let _ = draw_dungeons_hero_select_overlay(ui, vp, &eng, Some(TextureId::Managed(9)));
        });
        out.textures_delta.clear();
        // 2. Gameplay HUD + Floating Numbers + World Labels across all minimap corners
        let cam = eng.camera_pose(-135.0, 40.0, 15.5, 36.0, 1.0);
        let view = Mat4::look_at_rh(cam.position, cam.target, Vec3::Y);
        let proj = Mat4::perspective_rh(cam.fov_deg.to_radians(), 1280.0 / 720.0, 0.1, 200.0);
        let view_proj = proj * view;
        for corner in [
            DungeonsMinimapCorner::BottomLeft,
            DungeonsMinimapCorner::TopRight,
            DungeonsMinimapCorner::TopLeft,
            DungeonsMinimapCorner::BottomRight,
            DungeonsMinimapCorner::Hidden,
        ] {
            eng.minimap_corner = corner;
            eng.show_minimap = corner != DungeonsMinimapCorner::Hidden;
            let mut out = ctx.run_ui(raw.clone(), |ui| {
                let _ = draw_dungeons_hud_overlay(ui, vp, &eng);
                draw_dungeons_world_labels(ui, vp, &eng, view_proj);
                draw_dungeons_floating_numbers(ui.painter(), vp, &eng, |_| Some(Pos2::new(640.0, 320.0)));
            });
            out.textures_delta.clear();
        }
        eng.minimap_corner = DungeonsMinimapCorner::BottomLeft;
        eng.show_minimap = true;
        // 3. Inventory Overlay (both with & without 3D GPU Hero Preview, plus every slot/category)
        for cat in DungeonsInventoryCategory::ALL {
            eng.inventory_category = cat;
            let mut out = ctx.run_ui(raw.clone(), |ui| {
                let _ = draw_dungeons_inventory_overlay(ui, vp, &eng, None);
                let _ = draw_dungeons_inventory_overlay(ui, vp, &eng, Some(TextureId::Managed(7)));
            });
            out.textures_delta.clear();
        }
        for sel in [
            DungeonsSelectedSlot::EquippedMelee,
            DungeonsSelectedSlot::EquippedArmor,
            DungeonsSelectedSlot::EquippedRanged,
            DungeonsSelectedSlot::EquippedArtifact(0),
            DungeonsSelectedSlot::Backpack(0),
        ] {
            eng.selected_slot = sel;
            let mut out = ctx.run_ui(raw.clone(), |ui| {
                let _ = draw_dungeons_inventory_overlay(ui, vp, &eng, Some(TextureId::Managed(7)));
            });
            out.textures_delta.clear();
        }
        // 4. Camp Shop Overlays (all 3 vendors)
        for vendor in [
            DungeonsVendorKind::Blacksmith,
            DungeonsVendorKind::VillageMerchant,
            DungeonsVendorKind::CampElder,
        ] {
            let mut out = ctx.run_ui(raw.clone(), |ui| {
                let _ = draw_dungeons_camp_shop_overlay(ui, vp, &eng, vendor);
            });
            out.textures_delta.clear();
        }
        // 5. Controls Modal
        let mut out = ctx.run_ui(raw.clone(), |ui| {
            let _ = draw_dungeons_controls_overlay(ui, vp, &eng);
        });
        out.textures_delta.clear();
        // 6. Victory & Defeat End Overlays
        eng.phase = DungeonsPhase::Victory;
        let mut out = ctx.run_ui(raw.clone(), |ui| {
            let _ = draw_dungeons_end_overlay(ui, vp, &eng);
        });
        out.textures_delta.clear();
        eng.phase = DungeonsPhase::Defeat;
        let mut out = ctx.run_ui(raw.clone(), |ui| {
            let _ = draw_dungeons_end_overlay(ui, vp, &eng);
        });
        out.textures_delta.clear();

        // 7. Config panel fits cleanly in a 280px narrow dock
        let narrow = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(280.0, 900.0))),
            ..Default::default()
        };
        let mut cfg = DungeonsConfig::default();
        let mut max_right = 0.0f32;
        let mut out = ctx.run_ui(narrow, |ui| {
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE.inner_margin(egui::Margin::same(8)))
                .show(ui, |ui| {
                    ui.set_max_width(264.0);
                    let _ = draw_dungeons_config_panel(ui, &mut cfg);
                    max_right = ui.min_rect().right();
                });
        });
        out.textures_delta.clear();
        assert!(
            max_right <= 284.0,
            "draw_dungeons_config_panel overflowed 280px dock: right={max_right}"
        );
    }

    #[test]
    fn dungeons_smooth_camera_zero_step_jumps_and_menu_glide() {
        let origin = IVec3::new(0, 64, 0);
        let mut eng = DungeonsEngine::new(origin);
        assert_eq!(eng.phase, DungeonsPhase::TitleMenu);
        assert!((eng.cam_gameplay_blend - 0.0).abs() < 1e-4);

        // Settle in TitleMenu inside isolated Zone 0 Dark Forest Glade, then start_run()
        let dt = 1.0 / 60.0;
        let mut time_s = 0.0;
        eng.step_camera_and_visuals(dt, 15.5, 2.2);
        let glade_cam = eng.camera_pose(-135.0, 40.0, 15.5, 36.0, time_s);
        assert!(
            glade_cam.target.x < -30.0,
            "TitleMenu camera must frame Zone 0 Dark Forest Glade: target={:?}",
            glade_cam.target
        );

        // start_run() snaps cleanly into Hero's Camp (cam_gameplay_blend == 1.0 -> zero tree sweep!)
        eng.start_run();
        assert_eq!(eng.phase, DungeonsPhase::Playing);
        assert!((eng.cam_gameplay_blend - 1.0).abs() < 1e-4);
        assert!((eng.player_pos - Vec3::new(0.5, 64.0, 6.5)).length() < 1e-3);
        let mut prev_cam = eng.camera_pose(-135.0, 40.0, 15.5, 36.0, time_s);
        assert!(
            prev_cam.target.x > -2.0 && prev_cam.target.x < 3.0,
            "Playing camera must snap cleanly to Hero's Camp: target={:?}",
            prev_cam.target
        );

        // Abruptly start moving, reverse 180 deg, then stop dead — verify ZERO lookahead step-jump!
        let mut max_move_jump = 0.0f32;
        for f in 0..90 {
            let wasd = if f < 30 {
                GlamVec2::new(0.0, 1.0)
            } else if f < 60 {
                GlamVec2::new(0.0, -1.0)
            } else {
                GlamVec2::ZERO
            };
            eng.tick(
                dt,
                DungeonsInput {
                    move_wasd: wasd,
                    ..Default::default()
                },
                flat_floor,
            );
            time_s += dt;
            eng.step_camera_and_visuals(dt, 15.5, 2.5);
            let cam = eng.camera_pose(-135.0, 40.0, 15.5, 36.0, time_s);
            let step = cam.position.distance(prev_cam.position);
            max_move_jump = max_move_jump.max(step);
            prev_cam = cam;
        }
        assert!(
            max_move_jump < 0.30,
            "Velocity start/reverse/stop caused camera jump: max_step={max_move_jump}"
        );

        // 1-block step-up glides smoothly via player_visual_y instead of jarring camera
        let y_before = eng.player_visual_y;
        eng.player_pos.y += 1.0;
        eng.step_camera_and_visuals(dt, 15.5, 2.5);
        let y_after_one_frame = eng.player_visual_y;
        assert!(
            y_after_one_frame > y_before && y_after_one_frame < y_before + 0.45,
            "player_visual_y must smoothly ease on 1-block step-up, got delta={}",
            y_after_one_frame - y_before
        );
    }

    #[test]
    fn dungeons_click_markers_impact_sparks_and_attack_anim_progress() {
        let origin = IVec3::new(0, 64, 0);
        let mut eng = DungeonsEngine::new(origin);
        eng.start_run();

        // Spawn 15 click markers -> capped at 12, drag ripple shorter than click ring
        for i in 0..15 {
            eng.spawn_click_marker(
                Vec3::new(i as f32, 64.0, 10.0),
                DungeonsClickMarkerKind::WalkGround,
                i % 2 == 0,
            );
        }
        assert_eq!(eng.click_markers.len(), 12);
        assert!(eng.click_markers.iter().any(|m| m.is_drag_ripple && (m.duration_s - 0.42).abs() < 1e-4));
        assert!(eng.click_markers.iter().any(|m| !m.is_drag_ripple && (m.duration_s - 0.72).abs() < 1e-4));

        // Age markers until drag ripples expire, then all expire cleanly
        for _ in 0..16 {
            eng.tick(0.03, DungeonsInput::default(), flat_floor);
        }
        assert!(eng.click_markers.iter().all(|m| !m.is_drag_ripple));
        for _ in 0..16 {
            eng.tick(0.03, DungeonsInput::default(), flat_floor);
        }
        assert!(eng.click_markers.is_empty(), "all click markers should expire cleanly");

        // Melee swing drives hero_anim_progress(), forward lunge, enemy hit_flash_timer & impact_sparks!
        let zpos = eng.enemies[0].pos;
        eng.player_pos = zpos - Vec3::new(0.0, 0.0, 1.5);
        eng.melee_cooldown = 0.0;
        let ev = eng.tick(
            0.016,
            DungeonsInput {
                melee_pressed: true,
                aim_world_pos: Some(zpos),
                ..Default::default()
            },
            flat_floor,
        );
        assert_eq!(ev.melee_swing, 1);
        assert!(eng.hero_lunge_vel.length() > 2.0);
        assert!(eng.enemies[0].hit_flash_timer > 0.15);
        assert!(!eng.impact_sparks.is_empty(), "hitting an enemy must spawn impact sparks");
        assert!(eng.hero_anim_duration > 0.1);
        let p0 = eng.hero_anim_progress();
        eng.tick(0.05, DungeonsInput::default(), flat_floor);
        let p1 = eng.hero_anim_progress();
        assert!(p1 > p0 && p1 <= 1.0, "hero_anim_progress must advance smoothly: {p0} -> {p1}");
    }

    #[test]
    fn dungeons_hero_selector_categories_slot_selection_and_minimap_corners() {
        let origin = IVec3::new(0, 64, 0);
        let mut eng = DungeonsEngine::new(origin);

        // Starter backpack has 4 varied items covering all 4 gear categories!
        assert_eq!(eng.backpack.len(), 4);
        for cat in DungeonsInventoryCategory::ALL {
            assert!(
                eng.backpack.iter().any(|it| cat.matches(it.slot)),
                "starter backpack should contain at least one item for {:?}",
                cat
            );
        }

        // Open HeroSelect from TitleMenu -> cycle all 9 heroes -> select specific skin -> CloseModal returns to TitleMenu
        assert!(eng.apply_ui_action(DungeonsUiAction::OpenHeroSelect));
        assert_eq!(eng.phase, DungeonsPhase::HeroSelect);
        assert_eq!(eng.active_hero_info().0, "kai");
        assert!(eng.apply_ui_action(DungeonsUiAction::CycleHero(1)));
        assert_eq!(eng.active_hero_info().0, "steve");
        assert!(eng.apply_ui_action(DungeonsUiAction::CycleHero(-2)));
        assert_eq!(eng.active_hero_info().0, "efe");
        assert!(eng.apply_ui_action(DungeonsUiAction::SelectHeroSkin(2)));
        assert_eq!(eng.active_hero_info().0, "alex");
        assert!(eng.apply_ui_action(DungeonsUiAction::CloseModal));
        assert_eq!(eng.phase, DungeonsPhase::TitleMenu);

        // Difficulty cycling wraps cleanly
        assert_eq!(eng.config.difficulty, DungeonsDifficulty::Default);
        assert!(eng.apply_ui_action(DungeonsUiAction::CycleDifficulty(1)));
        assert_eq!(eng.config.difficulty, DungeonsDifficulty::Adventure);
        assert!(eng.apply_ui_action(DungeonsUiAction::CycleDifficulty(1)));
        assert_eq!(eng.config.difficulty, DungeonsDifficulty::Apocalypse);
        assert!(eng.apply_ui_action(DungeonsUiAction::CycleDifficulty(1)));
        assert_eq!(eng.config.difficulty, DungeonsDifficulty::Default);

        // Category filter, slot selection, hero preview rotation & minimap corner cycling
        assert!(eng.apply_ui_action(DungeonsUiAction::SelectInventoryCategory(
            DungeonsInventoryCategory::Armor
        )));
        assert_eq!(eng.inventory_category, DungeonsInventoryCategory::Armor);
        assert!(eng.apply_ui_action(DungeonsUiAction::SelectInventorySlot(
            DungeonsSelectedSlot::EquippedRanged
        )));
        assert_eq!(eng.selected_slot, DungeonsSelectedSlot::EquippedRanged);

        let yaw0 = eng.hero_preview_yaw;
        assert!(eng.apply_ui_action(DungeonsUiAction::RotateHeroPreview(500)));
        assert!((eng.hero_preview_yaw - (yaw0 + 0.5)).abs() < 1e-4);

        assert_eq!(eng.minimap_corner, DungeonsMinimapCorner::BottomLeft);
        for expected in [
            DungeonsMinimapCorner::TopRight,
            DungeonsMinimapCorner::TopLeft,
            DungeonsMinimapCorner::BottomRight,
            DungeonsMinimapCorner::Hidden,
            DungeonsMinimapCorner::BottomLeft,
        ] {
            assert!(eng.apply_ui_action(DungeonsUiAction::CycleMinimapCorner));
            assert_eq!(eng.minimap_corner, expected);
            assert_eq!(eng.show_minimap, expected != DungeonsMinimapCorner::Hidden);
        }

        // OpenUiDesigner returns false so viewport handles workspace switch
        assert!(!eng.apply_ui_action(DungeonsUiAction::OpenUiDesigner));
    }

    #[test]
    fn dungeons_enemy_wall_gate_chest_collision_and_knockback_never_penetrate() {
        let origin = IVec3::new(0, 64, 0);
        let mut eng = DungeonsEngine::new(origin);
        eng.start_run();

        // 1. Place Zombie on west side of a 1-block thick solid stone wall at x = 2, Hero on east side at x = 5
        //    and also apply massive +X knockback straight toward the wall!
        for e in &mut eng.enemies {
            e.alive = false;
        }
        eng.enemies[0].alive = true;
        eng.enemies[0].pos = Vec3::new(0.5, 64.0, 26.5);
        eng.enemies[0].vel = Vec3::new(28.0, 0.0, 0.0);
        eng.player_pos = Vec3::new(5.5, 64.0, 26.5);

        let wall_solid = |c: IVec3| c.y <= 63 || (c.x == 2 && (64..=66).contains(&c.y));
        for _ in 0..45 {
            eng.tick(0.033, DungeonsInput::default(), wall_solid);
            assert!(
                eng.enemies[0].pos.x <= 2.0 - eng.enemies[0].kind.radius() + 0.05,
                "enemy penetrated solid wall at x=2: pos={:?}",
                eng.enemies[0].pos
            );
        }

        // 2. Closed Ambush Gate at z = 42 (gz = 42.5) must strictly keep Zone 2 mob on z < 42.5
        //    even when Hero stands across the gate at z = 46 and strong +Z knockback is applied!
        eng.gates[0].open = false;
        eng.enemies[0].pos = Vec3::new(0.5, 64.0, 40.0);
        eng.enemies[0].vel = Vec3::new(0.0, 0.0, 32.0);
        eng.player_pos = Vec3::new(0.5, 64.0, 46.0);
        for _ in 0..40 {
            eng.tick(0.033, DungeonsInput::default(), flat_floor);
            assert!(
                eng.enemies[0].pos.z < 42.0,
                "enemy crossed closed Ambush Gate at z=42: pos={:?}",
                eng.enemies[0].pos
            );
        }

        // 3. Solid treasure chest footprint blocks both Hero and enemies from clipping through
        let chest_pos = eng.chests[0].pos; // Wooden chest at (-9.5, 64.0, 30.5)
        eng.player_pos = chest_pos + Vec3::new(2.0, 0.0, 0.0);
        for _ in 0..30 {
            eng.tick(
                0.033,
                DungeonsInput {
                    move_wasd: GlamVec2::new(-1.0, 0.0),
                    ..Default::default()
                },
                flat_floor,
            );
            let dx = (eng.player_pos.x - chest_pos.x).abs();
            let dz = (eng.player_pos.z - chest_pos.z).abs();
            assert!(
                dx >= 0.72 || dz >= 0.72,
                "hero clipped inside wooden chest footprint: hero={:?}, chest={:?}",
                eng.player_pos,
                chest_pos
            );
        }

        // 4. Redstone Golem (radius 1.55, height_blocks 2) respects overhead/2-high walls
        let boss_idx = eng
            .enemies
            .iter()
            .position(|e| e.kind == DungeonsEnemyKind::BossRedstoneGolem)
            .expect("Boss present");
        eng.enemies[0].alive = false;
        eng.enemies[boss_idx].alive = true;
        eng.enemies[boss_idx].pos = Vec3::new(-4.0, 64.0, 88.0);
        eng.enemies[boss_idx].vel = Vec3::new(22.0, 0.0, 0.0);
        eng.player_pos = Vec3::new(5.0, 64.0, 88.0);
        // Lintel wall only solid at y = 66 (dy = 2) blocks tall Redstone Golem!
        let tall_lintel = |c: IVec3| c.y <= 63 || (c.x == 0 && c.y == 66);
        for _ in 0..30 {
            eng.tick(0.033, DungeonsInput::default(), tall_lintel);
            assert!(
                eng.enemies[boss_idx].pos.x < 0.0,
                "Redstone Golem clipped through dy=2 wall: pos={:?}",
                eng.enemies[boss_idx].pos
            );
        }
    }

    #[test]
    fn dungeons_animated_chest_lid_staggered_fountain_and_delayed_boss_victory() {
        let origin = IVec3::new(0, 64, 0);
        let mut eng = DungeonsEngine::new(origin);
        eng.start_run();

        // 1. Open Wooden Chest and verify rattle -> spring lid -> 3 staggered parabolic loot waves
        let chest_pos = eng.chests[0].pos;
        assert_eq!(eng.chests[0].lid_angle_rad(), 0.0);
        assert_eq!(eng.chests[0].rattle_offset(), Vec3::ZERO);

        eng.player_pos = chest_pos + Vec3::new(1.5, 0.0, 0.0);
        let ev0 = eng.tick(
            0.02,
            DungeonsInput {
                interact_pressed: true,
                ..Default::default()
            },
            flat_floor,
        );
        assert!(ev0.chest_opened);
        assert!(eng.chests[0].opening);
        assert!(!eng.chests[0].opened);
        // Rattle phase (0.0..0.16s): lid stays closed while chest trembles
        assert_eq!(eng.chests[0].lid_angle_rad(), 0.0);
        assert!(eng.chests[0].rattle_offset().length() > 0.0);
        assert!(eng.loot_drops.is_empty(), "loot must not erupt before lid pops open");

        // Advance to ~0.26s -> Wave 1 erupts & lid is swinging open
        for _ in 0..12 {
            eng.tick(0.02, DungeonsInput::default(), flat_floor);
        }
        let mid_lid = eng.chests[0].lid_angle_rad();
        assert!(
            mid_lid > 0.4 && mid_lid <= 1.92,
            "lid should swing open after 0.16s, got {mid_lid}"
        );
        assert_eq!(eng.chests[0].loot_waves_spawned, 1);
        assert!(eng.loot_drops.len() >= 3);
        assert!(
            eng.loot_drops.iter().all(|d| d.pickup_delay_s > 0.4 && !d.collected),
            "chest fountain drops must keep pickup_delay_s > 0.4 and stay airborne before pickup"
        );

        // Advance to ~0.38s -> Wave 2 erupts
        for _ in 0..6 {
            eng.tick(0.02, DungeonsInput::default(), flat_floor);
        }
        assert_eq!(eng.chests[0].loot_waves_spawned, 2);

        // Advance to ~0.60s -> Wave 3 (Gear relic) erupts, chest marked opened, lid settles at 1.75 rad!
        for _ in 0..11 {
            eng.tick(0.02, DungeonsInput::default(), flat_floor);
        }
        assert_eq!(eng.chests[0].loot_waves_spawned, 3);
        assert!(eng.chests[0].opened);
        assert!(!eng.chests[0].opening);
        assert!((eng.chests[0].lid_angle_rad() - 1.75).abs() < 1e-4);
        assert!(
            eng.loot_drops
                .iter()
                .any(|d| matches!(d.kind, DungeonsLootKind::GearItem(_)) && d.pickup_delay_s > 0.6),
            "Wave 3 must launch high gear relic with pickup_delay_s > 0.6"
        );

        // 2. Obsidian Boss Chest waits until open_anim_s >= 1.15s before triggering Victory
        eng.boss_defeated = true;
        let boss_chest_idx = eng
            .chests
            .iter()
            .position(|c| c.kind == DungeonsChestKind::ObsidianBoss)
            .expect("ObsidianBoss chest present");
        let boss_chest_pos = eng.chests[boss_chest_idx].pos;
        eng.player_pos = boss_chest_pos - Vec3::new(0.0, 0.0, 1.4);
        let ev_boss_open = eng.tick(
            0.02,
            DungeonsInput {
                interact_pressed: true,
                ..Default::default()
            },
            flat_floor,
        );
        assert!(ev_boss_open.chest_opened);
        // At ~0.80s (after all 3 loot waves, before 1.15s): still Playing!
        for _ in 0..39 {
            eng.tick(0.02, DungeonsInput::default(), flat_floor);
        }
        assert!(eng.chests[boss_chest_idx].opened);
        assert_eq!(eng.phase, DungeonsPhase::Playing);
        // After crossing 1.15s -> Victory!
        for _ in 0..22 {
            eng.tick(0.02, DungeonsInput::default(), flat_floor);
        }
        assert_eq!(eng.phase, DungeonsPhase::Victory);
    }

    #[test]
    fn dungeons_dark_forest_glade_camera_and_nine_hero_descriptions() {
        use std::collections::BTreeSet;

        let origin = IVec3::new(10, 64, 20);
        let mut eng = DungeonsEngine::new(origin);
        assert_eq!(eng.phase, DungeonsPhase::TitleMenu);
        assert_eq!(eng.hero_glade_pos(), origin.as_vec3() + DUNGEONS_GLADE_HERO_OFFSET);

        // TitleMenu & HeroSelect both use the isolated Dark Forest Glade camera framing
        let expected_target = eng.hero_glade_pos() + Vec3::new(-0.35, 1.05, 0.0);
        for phase in [DungeonsPhase::TitleMenu, DungeonsPhase::HeroSelect] {
            eng.phase = phase;
            eng.step_camera_and_visuals(1.0 / 60.0, 15.5, 2.2);
            assert!((eng.cam_gameplay_blend - 0.0).abs() < 1e-4);
            let cam = eng.camera_pose(-135.0, 40.0, 15.5, 36.0, 0.0);
            assert!(
                cam.target.distance(expected_target) < 1e-3,
                "Glade camera target mismatch in {:?}: got {:?}, expected {:?}",
                phase,
                cam.target,
                expected_target
            );
            assert!((cam.position.distance(cam.target) - 5.6).abs() < 0.05);
            assert!((cam.fov_deg - 38.0).abs() < 1e-3);
        }

        // All 9 heroes have distinct, non-empty descriptions and campfire showcase action labels,
        // and cycling/selecting triggers hero_switch_anim + hero_switch_dir which decays smoothly!
        let mut seen_descs = BTreeSet::new();
        let mut seen_actions = BTreeSet::new();
        assert_eq!(DUNGEONS_HERO_SKINS.len(), 9);
        assert_eq!(DUNGEONS_HERO_DESCRIPTIONS.len(), 9);
        assert_eq!(DUNGEONS_HERO_ACTIONS.len(), 9);

        for idx in 0..9 {
            assert!(eng.apply_ui_action(DungeonsUiAction::SelectHeroSkin(idx)));
            if idx > 0 {
                assert!((eng.hero_switch_anim - 1.0).abs() < 1e-4);
                assert!((eng.hero_switch_dir - 1.0).abs() < 1e-4);
            }
            let desc = eng.active_hero_description();
            let act = eng.active_hero_action_label();
            assert!(!desc.trim().is_empty(), "hero {idx} must have non-empty description");
            assert!(!act.trim().is_empty(), "hero {idx} must have non-empty action label");
            assert!(seen_descs.insert(desc), "duplicate hero description: {desc}");
            assert!(seen_actions.insert(act), "duplicate hero action label: {act}");
        }

        // Cycle backwards sets hero_switch_dir = -1.0 and decays smoothly to 0.0
        assert!(eng.apply_ui_action(DungeonsUiAction::CycleHero(-1)));
        assert!((eng.hero_switch_anim - 1.0).abs() < 1e-4);
        assert!((eng.hero_switch_dir + 1.0).abs() < 1e-4);
        eng.step_camera_and_visuals(0.05, 15.5, 2.2);
        assert!(eng.hero_switch_anim > 0.0 && eng.hero_switch_anim < 1.0);
        for _ in 0..20 {
            eng.step_camera_and_visuals(0.05, 15.5, 2.2);
        }
        assert_eq!(eng.hero_switch_anim, 0.0);
    }
}
