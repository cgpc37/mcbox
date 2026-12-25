//! Shared data model, weapon/upgrade catalog, configuration, input, events, and texture atlas
//! contract for **MCBOX Survivors — Overworld Horde**.

use egui::TextureId;
use glam::{IVec3, Vec2, Vec3};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Extension key used when persisting [`SurvivorsConfig`] inside `Sequence.extensions`.
pub const SURVIVORS_EXTENSION_KEY: &str = "survivors_config";

/// Half-extent (in blocks from arena origin) of the cave-free Overworld surface arena (`112 × 112`).
pub const SURVIVORS_ARENA_HALF_EXTENT: i32 = 56;

/// Playable hero skin choices `(skin_id, display_name, class_tagline)`.
pub const SURVIVORS_HERO_SKINS: [(&str, &str, &str); 6] = [
    ("steve", "Steve", "Overworld Champion — Balanced Sword & Mace"),
    ("alex", "Alex", "Forest Ranger — Agile Bow & Wind Charge"),
    ("kai", "Kai", "Vanguard Knight — High Armor & Giant Glove"),
    ("ari", "Ari", "Ember Mystic — Blaze Orbit & Abyss Chains"),
    ("noor", "Noor", "Shadow Striker — High Crit & Card Deck"),
    ("zuri", "Zuri", "Treasure Hunter — High Luck & Emerald Pickaxe"),
];

/// Difficulty tiers scaling enemy density, HP, and damage.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum SurvivorsDifficulty {
    #[default]
    Normal,
    Hardcore,
    Apocalypse,
}

impl SurvivorsDifficulty {
    pub const ALL: [Self; 3] = [Self::Normal, Self::Hardcore, Self::Apocalypse];

    pub fn label(self) -> &'static str {
        match self {
            Self::Normal => "Overworld",
            Self::Hardcore => "Hardcore",
            Self::Apocalypse => "Apocalypse",
        }
    }

    pub fn hp_mult(self) -> f32 {
        match self {
            Self::Normal => 1.0,
            Self::Hardcore => 1.4,
            Self::Apocalypse => 1.95,
        }
    }

    pub fn dmg_mult(self) -> f32 {
        match self {
            Self::Normal => 1.0,
            Self::Hardcore => 1.35,
            Self::Apocalypse => 1.8,
        }
    }

    pub fn spawn_mult(self) -> f32 {
        match self {
            Self::Normal => 1.0,
            Self::Hardcore => 1.25,
            Self::Apocalypse => 1.55,
        }
    }
}

fn default_hero_skin() -> String {
    "steve".to_string()
}
fn default_one() -> f32 {
    1.0
}

/// Authorable configuration for an MCBOX Survivors run.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SurvivorsConfig {
    pub difficulty: SurvivorsDifficulty,
    #[serde(default = "default_hero_skin")]
    pub hero_skin: String,
    #[serde(default = "default_one")]
    pub xp_gain_mult: f32,
    #[serde(default = "default_one")]
    pub spawn_rate_mult: f32,
}

impl Default for SurvivorsConfig {
    fn default() -> Self {
        Self {
            difficulty: SurvivorsDifficulty::Normal,
            hero_skin: default_hero_skin(),
            xp_gain_mult: 1.0,
            spawn_rate_mult: 1.0,
        }
    }
}

impl SurvivorsConfig {
    pub fn save_to_extensions(&self, ext: &mut BTreeMap<String, serde_json::Value>) {
        if let Ok(val) = serde_json::to_value(self) {
            ext.insert(SURVIVORS_EXTENSION_KEY.to_string(), val);
        }
    }

    pub fn load_from_extensions(ext: &BTreeMap<String, serde_json::Value>) -> Self {
        ext.get(SURVIVORS_EXTENSION_KEY)
            .and_then(|v| serde_json::from_value::<Self>(v.clone()).ok())
            .unwrap_or_default()
    }
}

/// Top-level gameplay screen/state machine.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum SurvivorsPhase {
    #[default]
    TitleMenu,
    Playing,
    LevelUpChoice,
    ChestReward,
    Paused,
    GameOver,
}

/// Upgrade card rarity tier — matches exact video color coding.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CardRarity {
    Common,
    Rare,
    Epic,
    Legendary,
    WeaponSwap,
}

impl CardRarity {
    pub fn label(self) -> &'static str {
        match self {
            Self::Common => "COMMON",
            Self::Rare => "RARE",
            Self::Epic => "EPIC",
            Self::Legendary => "LEGENDARY",
            Self::WeaponSwap => "NEW WEAPON",
        }
    }

    pub fn power_mult(self) -> f32 {
        match self {
            Self::Common => 1.0,
            Self::Rare => 1.35,
            Self::Epic => 1.75,
            Self::Legendary => 2.3,
            Self::WeaponSwap => 1.25,
        }
    }
}

/// All 10 playable auto-attacking / active weapons & companions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum SurvivorWeaponKind {
    Sword,
    Mace,
    WindCharge,
    GiantGlove,
    CardDeck,
    AbyssChains,
    Pickaxe,
    HunterBow,
    BlazeOrbit,
    CompanionFox,
}

impl SurvivorWeaponKind {
    pub const ALL: [Self; 10] = [
        Self::Sword,
        Self::Mace,
        Self::WindCharge,
        Self::GiantGlove,
        Self::CardDeck,
        Self::AbyssChains,
        Self::Pickaxe,
        Self::HunterBow,
        Self::BlazeOrbit,
        Self::CompanionFox,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Sword => "SWORD",
            Self::Mace => "MACE",
            Self::WindCharge => "WIND CHARGE",
            Self::GiantGlove => "GIANT GLOVE",
            Self::CardDeck => "CARD DECK",
            Self::AbyssChains => "ABYSS CHAINS",
            Self::Pickaxe => "PICKAXE",
            Self::HunterBow => "HUNTER BOW",
            Self::BlazeOrbit => "BLAZE ORBIT",
            Self::CompanionFox => "COMPANION FOX",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::Sword => "Wide sweeping crescent cleave cutting through nearby mobs.",
            Self::Mace => "Crushing radial shockwave slam. Massive bonus damage from height!",
            Self::WindCharge => "Updraft blast launching you skyward for devastating Mace Air-Slams.",
            Self::GiantGlove => "Colossal crimson gauntlet slap blasting hordes backward.",
            Self::CardDeck => "Fires a rapid piercing fan of enchanted razor cards.",
            Self::AbyssChains => "Spectral purple chains binding multiple mobs and dealing burst damage.",
            Self::Pickaxe => "Heavy armor-shattering strike that yields bonus Emeralds.",
            Self::HunterBow => "Auto-aimed piercing arrows sniping Skeletons, Creepers & Witches.",
            Self::BlazeOrbit => "Orbiting ring of fireballs scorching any mob that approaches.",
            Self::CompanionFox => "Loyal forest fox dashing at foes and fetching XP orbs for you.",
        }
    }

    /// Texture atlas key (vanilla runtime item key or custom Nano Banana 3 icon key).
    pub fn icon_key(self) -> &'static str {
        match self {
            Self::Sword => "item:minecraft:diamond_sword",
            Self::Mace => "item:minecraft:mace",
            Self::WindCharge => "item:minecraft:wind_charge",
            Self::GiantGlove => "survivors:icon_giant_glove",
            Self::CardDeck => "survivors:icon_card_deck",
            Self::AbyssChains => "survivors:icon_abyss_chains",
            Self::Pickaxe => "item:minecraft:iron_pickaxe",
            Self::HunterBow => "item:minecraft:bow",
            Self::BlazeOrbit => "item:minecraft:blaze_powder",
            Self::CompanionFox => "item:minecraft:sweet_berries",
        }
    }
}

/// Passive stat upgrade types.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum PassiveUpgradeKind {
    Sharpness,
    Haste,
    Swiftness,
    Size,
    CriticalChance,
    CriticalDamage,
    Defense,
    Protection,
    Vitality,
    Appetite,
    JumpBoost,
    XpMagnet,
    FortuneLuck,
}

impl PassiveUpgradeKind {
    pub const ALL: [Self; 13] = [
        Self::Sharpness,
        Self::Haste,
        Self::Swiftness,
        Self::Size,
        Self::CriticalChance,
        Self::CriticalDamage,
        Self::Defense,
        Self::Protection,
        Self::Vitality,
        Self::Appetite,
        Self::JumpBoost,
        Self::XpMagnet,
        Self::FortuneLuck,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Sharpness => "SHARPNESS",
            Self::Haste => "HASTE",
            Self::Swiftness => "SWIFTNESS",
            Self::Size => "SIZE",
            Self::CriticalChance => "CRITICAL",
            Self::CriticalDamage => "CRITICAL DAMAGE",
            Self::Defense => "DEFENSE",
            Self::Protection => "PROTECTION",
            Self::Vitality => "VITALITY",
            Self::Appetite => "APPETITE",
            Self::JumpBoost => "JUMP BOOST",
            Self::XpMagnet => "XP MAGNET",
            Self::FortuneLuck => "FORTUNE",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::Sharpness => "More damage with every weapon.",
            Self::Haste => "Faster attack speed and shorter weapon cooldowns.",
            Self::Swiftness => "Run faster to kite massive Overworld hordes.",
            Self::Size => "Bigger attacks, wider shockwaves and larger cleave reach.",
            Self::CriticalChance => "Higher chance of a critical hit with all your weapons.",
            Self::CriticalDamage => "Critical hits deal massively increased damage.",
            Self::Defense => "More armor; you take less damage from every blow.",
            Self::Protection => "Enchanted protection reducing incoming damage percentage.",
            Self::Vitality => "Increases max hearts and immediately restores health.",
            Self::Appetite => "Passive regeneration and stronger Golden Apple recovery.",
            Self::JumpBoost => "You jump higher and amplify Mace Air-Slam shockwaves.",
            Self::XpMagnet => "Pull XP orbs and emeralds from farther away (+XP bonus).",
            Self::FortuneLuck => "Higher chance of Rare, Epic & Legendary upgrades and loot.",
        }
    }

    pub fn icon_key(self) -> &'static str {
        match self {
            Self::Sharpness => "item:minecraft:enchanted_book",
            Self::Haste => "survivors:icon_attack_speed",
            Self::Swiftness => "item:minecraft:feather",
            Self::Size => "item:minecraft:enchanted_book",
            Self::CriticalChance | Self::CriticalDamage => "survivors:icon_crit_blade",
            Self::Defense => "survivors:icon_defense_shield",
            Self::Protection => "item:minecraft:enchanted_book",
            Self::Vitality => "item:minecraft:golden_apple",
            Self::Appetite => "item:minecraft:golden_carrot",
            Self::JumpBoost => "survivors:icon_jump_boost",
            Self::XpMagnet => "survivors:icon_magnet_xp",
            Self::FortuneLuck => "item:minecraft:emerald",
        }
    }
}

/// 4 classic Minecraft armor equipment slots.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum ArmorSlot {
    Helmet,
    Chestplate,
    Leggings,
    Boots,
}

impl ArmorSlot {
    pub const ALL: [Self; 4] = [Self::Helmet, Self::Chestplate, Self::Leggings, Self::Boots];

    pub fn label(self) -> &'static str {
        match self {
            Self::Helmet => "HELMET",
            Self::Chestplate => "CHESTPLATE",
            Self::Leggings => "LEGGINGS",
            Self::Boots => "BOOTS",
        }
    }
}

/// Progressive armor tier matching vanilla Minecraft tiers (`0 = None .. 5 = Netherite`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize)]
pub enum ArmorTier {
    #[default]
    None,
    Leather,
    Iron,
    Gold,
    Diamond,
    Netherite,
}

impl ArmorTier {
    pub fn next(self) -> Option<Self> {
        match self {
            Self::None => Some(Self::Leather),
            Self::Leather => Some(Self::Iron),
            Self::Iron => Some(Self::Gold),
            Self::Gold => Some(Self::Diamond),
            Self::Diamond => Some(Self::Netherite),
            Self::Netherite => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::None => "NONE",
            Self::Leather => "LEATHER",
            Self::Iron => "IRON",
            Self::Gold => "GOLDEN",
            Self::Diamond => "DIAMOND",
            Self::Netherite => "NETHERITE",
        }
    }

    pub fn armor_points(self, slot: ArmorSlot) -> f32 {
        let base = match slot {
            ArmorSlot::Helmet => 1.0,
            ArmorSlot::Chestplate => 2.5,
            ArmorSlot::Leggings => 2.0,
            ArmorSlot::Boots => 1.0,
        };
        let mult = match self {
            Self::None => 0.0,
            Self::Leather => 1.0,
            Self::Iron => 2.0,
            Self::Gold => 2.4,
            Self::Diamond => 3.2,
            Self::Netherite => 4.2,
        };
        base * mult
    }

    pub fn rgb(self) -> [u8; 3] {
        match self {
            Self::None => [90, 96, 108],
            Self::Leather => [162, 104, 62],
            Self::Iron => [216, 222, 232],
            Self::Gold => [248, 206, 68],
            Self::Diamond => [64, 226, 236],
            Self::Netherite => [94, 78, 96],
        }
    }

    pub fn icon_key(self, slot: ArmorSlot) -> &'static str {
        match (self, slot) {
            (Self::Diamond | Self::Netherite, ArmorSlot::Helmet) => "item:minecraft:diamond_helmet",
            (Self::Diamond | Self::Netherite, ArmorSlot::Chestplate) => "item:minecraft:diamond_chestplate",
            (Self::Netherite, ArmorSlot::Leggings) => "item:minecraft:netherite_leggings",
            (Self::Diamond, ArmorSlot::Leggings) => "item:minecraft:diamond_leggings",
            (Self::Diamond | Self::Netherite, ArmorSlot::Boots) => "item:minecraft:diamond_boots",
            (Self::Gold, ArmorSlot::Helmet) => "item:minecraft:golden_helmet",
            (_, ArmorSlot::Helmet) => "item:minecraft:iron_helmet",
            (_, ArmorSlot::Chestplate) => "item:minecraft:iron_chestplate",
            (_, ArmorSlot::Leggings) => "item:minecraft:iron_leggings",
            (_, ArmorSlot::Boots) => "item:minecraft:iron_boots",
        }
    }
}

/// Specific reward payload inside a Level-Up Card or Random Chest.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum UpgradePayload {
    Weapon(SurvivorWeaponKind),
    Passive(PassiveUpgradeKind),
    ArmorUpgrade { slot: ArmorSlot, new_tier: ArmorTier },
    TotemOfUndying,
    SupplyBundle { golden_apples: u32, wind_charges: u32, emeralds: u32 },
}

/// One stat comparison line rendered on an upgrade card (`DAMAGE   25.95 → 33.88`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CardStatDelta {
    pub label: String,
    pub before: String,
    pub after: String,
}

/// Single upgrade card shown in the 3-card Level-Up modal or Chest Loot reveal.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct UpgradeCard {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub rarity: CardRarity,
    pub next_level: u32,
    pub icon_key: String,
    pub stats: Vec<CardStatDelta>,
    pub payload: UpgradePayload,
}

/// Runtime state of an owned auto/active weapon.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OwnedWeapon {
    pub kind: SurvivorWeaponKind,
    pub level: u32,
    pub cooldown_remaining: f32,
    pub total_damage_dealt: f64,
}

/// Enemy mob archetypes mapped directly to real Minecraft 26.3 Horizon entities.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SurvivorEnemyKind {
    Zombie,
    ArmoredZombie,
    Spider,
    Skeleton,
    Creeper,
    Pillager,
    Witch,
    Enderman,
    RavagerChampion,
    WardenChampion,
}

impl SurvivorEnemyKind {
    pub fn mc_entity_kind(self) -> &'static str {
        match self {
            Self::Zombie | Self::ArmoredZombie => "zombie",
            Self::Spider => "spider",
            Self::Skeleton => "skeleton",
            Self::Creeper => "creeper",
            Self::Pillager => "pillager",
            Self::Witch => "witch",
            Self::Enderman => "enderman",
            Self::RavagerChampion => "ravager",
            Self::WardenChampion => "warden",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Zombie => "Zombie",
            Self::ArmoredZombie => "Armored Zombie",
            Self::Spider => "Spider",
            Self::Skeleton => "Skeleton",
            Self::Creeper => "Creeper",
            Self::Pillager => "Pillager",
            Self::Witch => "Witch",
            Self::Enderman => "Enderman",
            Self::RavagerChampion => "Ravager · Champion",
            Self::WardenChampion => "Warden · Champion",
        }
    }

    pub fn is_champion(self) -> bool {
        matches!(self, Self::RavagerChampion | Self::WardenChampion)
    }

    pub fn hurt_sound(self) -> &'static str {
        match self {
            Self::Zombie | Self::ArmoredZombie => "entity.zombie.hurt",
            Self::Spider => "entity.spider.hurt",
            Self::Skeleton => "entity.skeleton.hurt",
            Self::Creeper => "entity.creeper.hurt",
            Self::Pillager => "entity.pillager.hurt",
            Self::Witch => "entity.witch.hurt",
            Self::Enderman => "entity.enderman.hurt",
            Self::RavagerChampion => "entity.ravager.hurt",
            Self::WardenChampion => "entity.warden.hurt",
        }
    }

    pub fn death_sound(self) -> &'static str {
        match self {
            Self::Zombie | Self::ArmoredZombie => "entity.zombie.death",
            Self::Spider => "entity.spider.death",
            Self::Skeleton => "entity.skeleton.death",
            Self::Creeper => "entity.creeper.death",
            Self::Pillager => "entity.pillager.death",
            Self::Witch => "entity.witch.death",
            Self::Enderman => "entity.enderman.death",
            Self::RavagerChampion => "entity.ravager.death",
            Self::WardenChampion => "entity.warden.death",
        }
    }
}

/// Live enemy entity steered at 120 FPS in the Overworld arena.
#[derive(Clone, Debug)]
pub struct SurvivorEnemy {
    pub id: u32,
    pub kind: SurvivorEnemyKind,
    pub pos: Vec3,
    pub vel: Vec3,
    pub yaw_deg: f32,
    pub hp: f32,
    pub max_hp: f32,
    pub speed: f32,
    pub contact_damage: f32,
    pub xp_value: f32,
    pub radius: f32,
    pub attack_cooldown: f32,
    pub hit_flash: f32,
    /// Vertical knockback hop height above ground (blocks) when struck.
    pub knockback_y: f32,
    /// Vertical knockback launch velocity (blocks/s).
    pub knockback_vy: f32,
    /// Dynamic flinch tilt angle (degrees) decaying cleanly after impact.
    pub hurt_tilt_deg: f32,
    /// Brief impact squash/stretch factor (`1.0` normal, `<1.0` squashed on hit).
    pub squash: f32,
    /// True during the brief red death-topple animation before final despawn.
    pub dying: bool,
    pub death_timer: f32,
    pub root_timer: f32,
    pub fuse_timer: f32,
    pub alive: bool,
    pub horizon_entity_id: Option<u32>,
}

/// Magnetic pickup orb dropped on enemy death.
#[derive(Clone, Debug)]
pub struct SurvivorOrb {
    pub id: u32,
    pub pos: Vec3,
    pub vel: Vec3,
    pub kind: SurvivorOrbKind,
    pub value: f32,
    pub age: f32,
    pub magnetizing: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SurvivorOrbKind {
    XpSmall,
    XpLarge,
    Emerald,
    HeartHeal,
}

/// Random Overworld treasure chest that can be opened with `[E]` / `RMB`.
#[derive(Clone, Debug)]
pub struct SurvivorWorldChest {
    pub id: u32,
    pub cell: IVec3,
    pub pos: Vec3,
    pub rarity: CardRarity,
    pub opened: bool,
    pub open_anim: f32,
    pub spawn_age: f32,
}

/// Active projectile (arrow, playing card, enemy arrow, witch potion, wind charge).
#[derive(Clone, Debug)]
pub struct SurvivorProjectile {
    pub id: u32,
    pub kind: SurvivorProjectileKind,
    pub pos: Vec3,
    pub vel: Vec3,
    pub damage: f32,
    pub crit: bool,
    pub radius: f32,
    pub pierce_left: u32,
    pub from_player: bool,
    pub age: f32,
    pub max_age: f32,
    pub hit_ids: Vec<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SurvivorProjectileKind {
    PlayerArrow,
    RazorCard { color_idx: u8 },
    EnemyArrow,
    WitchPotion,
}

/// 3D visual combat effects rendered directly into Horizon's world overlay pass.
#[derive(Clone, Debug)]
pub struct SurvivorSlashVfx {
    pub pos: Vec3,
    pub yaw_deg: f32,
    pub radius: f32,
    pub arc_deg: f32,
    pub age: f32,
    pub duration: f32,
    pub color: [u8; 4],
}

#[derive(Clone, Debug)]
pub struct SurvivorShockwaveVfx {
    pub pos: Vec3,
    pub max_radius: f32,
    pub age: f32,
    pub duration: f32,
    pub color: [u8; 4],
    pub heavy: bool,
}

#[derive(Clone, Debug)]
pub struct SurvivorChainVfx {
    pub points: Vec<Vec3>,
    pub age: f32,
    pub duration: f32,
}

#[derive(Clone, Debug)]
pub struct SurvivorSparkVfx {
    pub pos: Vec3,
    pub vel: Vec3,
    pub color: [u8; 4],
    pub size: f32,
    pub age: f32,
    pub duration: f32,
}

/// Floating world-projected ballistic damage or pickup number.
#[derive(Clone, Debug)]
pub struct SurvivorFloatingNumber {
    pub pos: Vec3,
    /// Ballistic 3D launch velocity (outward spread + upward pop with gravity).
    pub vel: Vec3,
    pub text: String,
    pub color: [u8; 4],
    pub scale: f32,
    pub is_crit: bool,
    /// Visual damage tier: `0` = normal white, `1` = heavy amber, `2` = crit/air-slam crimson-gold.
    pub tier: u8,
    pub age: f32,
    pub duration: f32,
}

/// Companion Fox state running alongside the hero.
#[derive(Clone, Debug)]
pub struct SurvivorFoxState {
    pub active: bool,
    pub pos: Vec3,
    pub yaw_deg: f32,
    pub bite_cooldown: f32,
    pub horizon_entity_id: Option<u32>,
}

/// Overworld surface tile classification for the live top-down minimap.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OverworldTileKind {
    Grass,
    ForestTree,
    CherryGrove,
    Water,
    Sand,
    DirtPath,
    StoneShrine,
    Campfire,
}

/// Per-frame player input fed from Horizon's window/host into `SurvivorsEngine::tick`.
#[derive(Clone, Debug, Default)]
pub struct SurvivorsInput {
    /// Camera-aligned horizontal movement vector on XZ plane.
    pub move_wasd: Vec2,
    /// Free 3rd-person mouse-orbit delta in degrees `(delta_yaw_deg, delta_pitch_deg)`.
    pub cam_orbit_delta: Vec2,
    /// Optional click-to-move destination on ground plane.
    pub click_move_target: Option<Vec3>,
    /// Optional world-space mouse cursor aim point.
    pub aim_world_pos: Option<Vec3>,
    /// `Space`: Jump / Wind Charge high launch!
    pub jump_pressed: bool,
    /// `Q` or `Shift`: Ender Pearl blink dash!
    pub dash_pressed: bool,
    /// `E` or `RMB`: Open nearby treasure chest!
    pub interact_pressed: bool,
    /// `F`: Eat Golden Apple for heal + golden absorption hearts!
    pub heal_pressed: bool,
    /// `1` / `2` / `3`: Quick-pick Level-Up upgrade card!
    pub pick_card_idx: Option<usize>,
    /// `R`: Reroll Level-Up choices!
    pub reroll_pressed: bool,
    /// `X`: Skip Level-Up choices!
    pub skip_pressed: bool,
    /// `Escape` / `P`: Toggle pause!
    pub pause_pressed: bool,
    /// Scroll wheel zoom delta.
    pub zoom_delta: f32,
}

/// Real Horizon 3D combat hit impact emitted so `host.rs` triggers authentic Minecraft red mob
/// hurt-flash, sideways hurt-tilt, limb flinch, and red death-topple animation!
#[derive(Clone, Debug)]
pub struct SurvivorHitImpact {
    pub horizon_entity_id: u32,
    pub pos: Vec3,
    pub knockback: Vec3,
    pub lethal: bool,
    pub crit: bool,
}

/// Real Minecraft 26.3 sound events emitted during a tick (`host.rs` plays via `bridge.play_mc_sound`).
#[derive(Clone, Debug)]
pub struct SurvivorSoundEvent {
    pub sound_id: String,
    pub pos: Option<Vec3>,
    pub volume: f32,
    pub pitch: f32,
}

/// Side-effects emitted by `SurvivorsEngine::tick` for `host.rs` to apply in Horizon.
#[derive(Clone, Debug, Default)]
pub struct SurvivorsStepEvents {
    /// Real Minecraft 26.3 sounds to play this frame.
    pub sounds: Vec<SurvivorSoundEvent>,
    /// Live voxel block mutations (e.g. spawning/removing physical `minecraft:chest` blocks).
    pub block_edits: Vec<(IVec3, String)>,
    /// Real Horizon mob hurt-flash / death-topple hits to apply via `bridge.apply_combat_hit`.
    pub hit_impacts: Vec<SurvivorHitImpact>,
}

/// UI actions returned from `ui.rs` overlays back to `viewport.rs` / `SurvivorsEngine`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SurvivorsUiAction {
    None,
    StartRun,
    SelectHeroSkin(usize),
    CycleDifficulty,
    PickUpgradeCard(usize),
    RerollCards,
    SkipCards,
    DismissChestReward,
    TogglePause,
    RestartRun,
    ExitToTitle,
}

/// Runtime texture map passed to `ui.rs` containing native MC 26.3 sprites + Nano Banana 3 icons.
#[derive(Clone, Debug, Default)]
pub struct SurvivorsTextureAtlas {
    pub textures: BTreeMap<String, (TextureId, [u32; 2])>,
}

impl SurvivorsTextureAtlas {
    pub fn get(&self, key: &str) -> Option<TextureId> {
        self.textures.get(key).map(|(id, _)| *id)
    }
}

/// Complete deterministic runtime state of **MCBOX Survivors — Overworld Horde**.
///
/// Declared in `types.rs` so `sim.rs`, `ui.rs`, `studio-editor`, and `studio-engine`
/// share a single guaranteed schema with zero interface drift.
#[derive(Clone, Debug)]
pub struct SurvivorsEngine {
    pub origin: IVec3,
    pub config: SurvivorsConfig,
    pub phase: SurvivorsPhase,
    pub elapsed_s: f32,
    pub menu_time_s: f32,
    pub rng_state: u64,
    pub next_id: u32,

    // ── Player Spatial, Physics & Camera ────────────────────────────────────
    pub player_pos: Vec3,
    pub player_vel: Vec3,
    pub player_yaw_deg: f32,
    pub player_altitude: f32,
    pub player_vertical_vel: f32,
    pub player_peak_altitude: f32,
    pub player_on_ground: bool,
    pub player_walk_cycle: f32,
    pub player_swing_timer: f32,
    pub player_swing_weapon: SurvivorWeaponKind,
    /// Expressive sprint forward lean / airborne dive pitch (radians).
    pub player_lean_pitch: f32,
    /// Expressive lateral banking / turning roll (radians).
    pub player_bank_roll: f32,
    /// Takeoff stretch (`>1.0`) & Mace-slam landing squash (`<1.0`).
    pub player_squash_y: f32,
    /// Smooth normalized sprint intensity (`0.0..=1.0`).
    pub player_move_speed_norm: f32,
    /// Micro impact hitstop timer (seconds) on heavy crits & Mace air-slams.
    pub hitstop_timer: f32,
    pub aim_world_pos: Option<Vec3>,
    /// Live mouse-controlled 3rd-person orbit yaw (degrees, 360° free orbit).
    pub cam_yaw_deg: f32,
    /// Live mouse-controlled 3rd-person pitch (degrees, `16°..66°`, default ~30°).
    pub cam_pitch_deg: f32,
    pub cam_yaw_smooth: f32,
    pub cam_focus: Vec3,
    pub cam_distance_smooth: f32,
    pub cam_pitch_smooth: f32,
    pub camera_zoom: f32,
    pub screen_shake: f32,

    // ── Player Vitals, XP, Currency & Consumables ───────────────────────────
    pub hp: f32,
    pub max_hp: f32,
    pub absorption_hp: f32,
    pub hunger: f32,
    pub invuln_timer: f32,
    pub hurt_flash: f32,
    pub level: u32,
    pub xp: f32,
    pub xp_to_next: f32,
    pub kills: u32,
    pub champions_defeated: u32,
    pub emeralds: u32,
    pub totems: u32,
    pub totem_pop_timer: f32,
    pub golden_apples: u32,
    pub wind_charges: u32,
    pub wind_charge_cooldown: f32,
    pub ender_pearl_cooldown: f32,
    pub heal_cooldown: f32,
    pub rerolls_left: u32,
    pub skips_left: u32,

    // ── Computed Combat Stats (derived from passives + armor) ───────────────
    pub damage_mult: f32,
    pub attack_speed_mult: f32,
    pub move_speed: f32,
    pub area_mult: f32,
    pub crit_chance: f32,
    pub crit_damage_mult: f32,
    pub flat_armor: f32,
    pub damage_reduction_pct: f32,
    pub hp_regen_per_s: f32,
    pub jump_bonus: f32,
    pub pickup_radius: f32,
    pub xp_bonus_mult: f32,
    pub luck_bonus: f32,

    // ── Loadout & Progression ───────────────────────────────────────────────
    pub weapons: Vec<OwnedWeapon>,
    pub passives: BTreeMap<PassiveUpgradeKind, u32>,
    pub armor: [ArmorTier; 4], // Indexed by Helmet=0, Chestplate=1, Leggings=2, Boots=3
    pub active_hotbar_slot: usize,
    pub blaze_orbit_angle: f32,
    pub fox: SurvivorFoxState,

    // ── Draft & Chest Modals (with Reactive UI Animator) ────────────────────
    pub levelup_choices: Vec<UpgradeCard>,
    pub levelup_anim_t: f32,
    /// Index of card currently playing its celebratory `0.28s` selection burst before committing.
    pub levelup_selected_idx: Option<usize>,
    pub levelup_select_timer: f32,
    pub pending_levelups: u32,
    pub chest_reward_card: Option<UpgradeCard>,
    pub chest_reward_title: String,
    pub chest_reward_emeralds: u32,
    pub chest_anim_t: f32,
    /// Live reusable MCBOX reactive UI animator driving cards, buttons, banners & HUD pulses.
    pub ui_animator: crate::ui_anim::UiReactiveAnimator,

    // ── Wave Director & Champion Banners ────────────────────────────────────
    pub wave_number: u32,
    pub spawn_accumulator: f32,
    pub chest_spawn_timer: f32,
    pub next_champion_time_s: f32,
    pub champion_count_spawned: u32,
    pub announcement_title: String,
    pub announcement_subtitle: String,
    pub announcement_timer: f32,

    // ── World Entities, Pickups & 3D VFX ────────────────────────────────────
    pub enemies: Vec<SurvivorEnemy>,
    pub orbs: Vec<SurvivorOrb>,
    pub chests: Vec<SurvivorWorldChest>,
    pub projectiles: Vec<SurvivorProjectile>,
    pub slashes: Vec<SurvivorSlashVfx>,
    pub shockwaves: Vec<SurvivorShockwaveVfx>,
    pub chains: Vec<SurvivorChainVfx>,
    pub sparks: Vec<SurvivorSparkVfx>,
    pub floating_numbers: Vec<SurvivorFloatingNumber>,

    // ── Cached 64×64 Top-Down Minimap Grid ──────────────────────────────────
    pub minimap_grid: Vec<OverworldTileKind>,
    pub minimap_size: usize,
}

