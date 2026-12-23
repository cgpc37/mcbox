//! Searchable Entity & 3D Model Library (`85+` animatable actors, built-in 3D props,
//! dynamically loaded `.bbmodel` models, and real Minecraft 26.3 Horizon entities).
//!
//! Provides two `egui 0.38` views sharing one unified catalog & state:
//! - [`draw_entity_library_modal`]: floating searchable picker anchored to a 3D world point
//!   (opened from the 3D Viewport right-click context menu).
//! - [`draw_entity_library_panel`]: permanent dockable `Entity Library` tab in `Build`,
//!   `Animate`, and `Logic` workspaces.

use crate::ui::theme::{self, ButtonRole, PillTone};
use crate::ui::{BuiltinPropKind, StudioState, build_builtin_prop_model, rig_palette_for_skin};
use egui::{
    Align, Align2, Area, Color32, CornerRadius, CursorIcon, FontId, Frame, Id, Key, Layout, Margin,
    Order, Pos2, Rect, RichText, Sense, Shape, Stroke, StrokeKind, Vec2,
};
use glam::{Mat4, Quat, Vec3};
use std::collections::BTreeMap;
use std::f32::consts::TAU;
use std::time::Duration;
use studio_rigging::{CustomModel, EmbeddedTexture};

/// High-level filter categories for the Entity & 3D Model Library.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum EntityLibraryCategory {
    #[default]
    All,
    AnimatedActors,
    Models3D,
    HostileMobs,
    NpcsAndVillagers,
    PassiveAndAnimals,
    VehiclesAndObjects,
}

impl EntityLibraryCategory {
    /// All filter pills in UI display order.
    pub const ALL: [Self; 7] = [
        Self::All,
        Self::AnimatedActors,
        Self::Models3D,
        Self::HostileMobs,
        Self::NpcsAndVillagers,
        Self::PassiveAndAnimals,
        Self::VehiclesAndObjects,
    ];

    /// The 6 concrete content categories (excluding [`Self::All`]).
    pub const CONCRETE: [Self; 6] = [
        Self::AnimatedActors,
        Self::Models3D,
        Self::HostileMobs,
        Self::NpcsAndVillagers,
        Self::PassiveAndAnimals,
        Self::VehiclesAndObjects,
    ];

    /// Compact pill label shown in category filter bars.
    pub fn pill_label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::AnimatedActors => "Actors",
            Self::Models3D => "3D Models",
            Self::HostileMobs => "Hostile",
            Self::NpcsAndVillagers => "NPCs",
            Self::PassiveAndAnimals => "Passive",
            Self::VehiclesAndObjects => "Objects",
        }
    }

    /// Full descriptive title for tooltips & section headers.
    pub fn full_label(self) -> &'static str {
        match self {
            Self::All => "All Entities & Models",
            Self::AnimatedActors => "Animated Actors (Timeline / IK)",
            Self::Models3D => "3D Props & Custom Models",
            Self::HostileMobs => "Hostile Mobs (MC 26.3)",
            Self::NpcsAndVillagers => "NPCs & Villagers (MC 26.3)",
            Self::PassiveAndAnimals => "Passive & Animals (MC 26.3)",
            Self::VehiclesAndObjects => "Vehicles & Objects (MC 26.3)",
        }
    }

    /// Accent swatch color representing this category.
    pub fn accent_color(self) -> Color32 {
        match self {
            Self::All => theme::ACCENT_GREEN_BRIGHT,
            Self::AnimatedActors => theme::CYAN,
            Self::Models3D => theme::AMBER,
            Self::HostileMobs => theme::DANGER_RED,
            Self::NpcsAndVillagers => theme::ACCENT_GREEN_BRIGHT,
            Self::PassiveAndAnimals => Color32::from_rgb(138, 214, 126),
            Self::VehiclesAndObjects => Color32::from_rgb(156, 178, 224),
        }
    }
}

/// How an [`EntityLibraryEntry`] is spawned into the active Studio scene / Horizon world.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EntitySpawnKind {
    HorizonMob(&'static str),
    AnimatedActor(&'static str),
    BuiltinProp(BuiltinPropKind),
}

/// Static metadata for one catalog item in the Entity & 3D Model Library.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EntityLibraryEntry {
    pub id: &'static str,
    pub display_name: &'static str,
    pub category: EntityLibraryCategory,
    pub spawn_kind: EntitySpawnKind,
    pub accent_rgb: [u8; 3],
    pub summary: &'static str,
    pub tags: &'static str,
}

impl EntityLibraryEntry {
    /// Returns the ID without its namespace prefix (`minecraft:`, `actor:`, `prop:`).
    pub fn short_id(&self) -> &'static str {
        self.id
            .split_once(':')
            .map(|(_, rest)| rest)
            .unwrap_or(self.id)
    }

    /// Returns the accent color as an `egui::Color32`.
    pub fn accent_color(&self) -> Color32 {
        Color32::from_rgb(self.accent_rgb[0], self.accent_rgb[1], self.accent_rgb[2])
    }
}

/// Dynamic card for a loaded custom Blockbench `.bbmodel` in `StudioState.custom_models`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DynamicBbModelEntry {
    pub id: String,
    pub display_name: String,
    pub source_index: usize,
    pub cube_count: usize,
    pub has_texture: bool,
}

/// Complete built-in catalog of 85 animatable actors, 3D props, and real Minecraft 26.3 entities.
pub const ENTITY_LIBRARY: &[EntityLibraryEntry] = &[
    // =========================================================================
    // 1. Animated Actors (9 official Minecraft skins — Timeline / IK / Gizmos)
    // =========================================================================
    EntityLibraryEntry {
        id: "actor:steve",
        display_name: "Steve",
        category: EntityLibraryCategory::AnimatedActors,
        spawn_kind: EntitySpawnKind::AnimatedActor("steve"),
        accent_rgb: [56, 178, 198],
        summary: "Classic rigged hero actor (IK & Timeline)",
        tags: "actor rig hero player character protagonist timeline ik steve",
    },
    EntityLibraryEntry {
        id: "actor:alex",
        display_name: "Alex",
        category: EntityLibraryCategory::AnimatedActors,
        spawn_kind: EntitySpawnKind::AnimatedActor("alex"),
        accent_rgb: [114, 186, 86],
        summary: "Slim-arm rigged explorer actor (IK & Timeline)",
        tags: "actor rig hero player explorer character timeline ik alex",
    },
    EntityLibraryEntry {
        id: "actor:kai",
        display_name: "Kai",
        category: EntityLibraryCategory::AnimatedActors,
        spawn_kind: EntitySpawnKind::AnimatedActor("kai"),
        accent_rgb: [216, 174, 84],
        summary: "Crimson-cloak guardian actor (IK & Timeline)",
        tags: "actor rig guardian knight npc character timeline ik kai",
    },
    EntityLibraryEntry {
        id: "actor:ari",
        display_name: "Ari",
        category: EntityLibraryCategory::AnimatedActors,
        spawn_kind: EntitySpawnKind::AnimatedActor("ari"),
        accent_rgb: [222, 134, 62],
        summary: "Amber tunic adventurer actor (IK & Timeline)",
        tags: "actor rig adventurer npc character timeline ik ari",
    },
    EntityLibraryEntry {
        id: "actor:noor",
        display_name: "Noor",
        category: EntityLibraryCategory::AnimatedActors,
        spawn_kind: EntitySpawnKind::AnimatedActor("noor"),
        accent_rgb: [174, 68, 72],
        summary: "Deep-red jacket scout actor (IK & Timeline)",
        tags: "actor rig scout ranger character timeline ik noor",
    },
    EntityLibraryEntry {
        id: "actor:sunny",
        display_name: "Sunny",
        category: EntityLibraryCategory::AnimatedActors,
        spawn_kind: EntitySpawnKind::AnimatedActor("sunny"),
        accent_rgb: [84, 168, 114],
        summary: "Green overalls builder actor (IK & Timeline)",
        tags: "actor rig builder mechanic character timeline ik sunny",
    },
    EntityLibraryEntry {
        id: "actor:zuri",
        display_name: "Zuri",
        category: EntityLibraryCategory::AnimatedActors,
        spawn_kind: EntitySpawnKind::AnimatedActor("zuri"),
        accent_rgb: [198, 92, 64],
        summary: "Terracotta tunic traveler actor (IK & Timeline)",
        tags: "actor rig traveler fighter character timeline ik zuri",
    },
    EntityLibraryEntry {
        id: "actor:makena",
        display_name: "Makena",
        category: EntityLibraryCategory::AnimatedActors,
        spawn_kind: EntitySpawnKind::AnimatedActor("makena"),
        accent_rgb: [232, 196, 72],
        summary: "Golden sweater wanderer actor (IK & Timeline)",
        tags: "actor rig wanderer survivor character timeline ik makena",
    },
    EntityLibraryEntry {
        id: "actor:efe",
        display_name: "Efe",
        category: EntityLibraryCategory::AnimatedActors,
        spawn_kind: EntitySpawnKind::AnimatedActor("efe"),
        accent_rgb: [156, 98, 212],
        summary: "Violet-gold mystic actor (IK & Timeline)",
        tags: "actor rig mystic mage character timeline ik efe",
    },
    // =========================================================================
    // 2. Built-in 3D Models & Props (8 multi-cube Studio models)
    // =========================================================================
    EntityLibraryEntry {
        id: "prop:golden_relic",
        display_name: "Golden Relic",
        category: EntityLibraryCategory::Models3D,
        spawn_kind: EntitySpawnKind::BuiltinProp(BuiltinPropKind::GoldenRelic),
        accent_rgb: [248, 204, 64],
        summary: "Glowing artifact crystal on dark plinth",
        tags: "prop 3d model artifact treasure quest shrine gold relic",
    },
    EntityLibraryEntry {
        id: "prop:wooden_crate",
        display_name: "Wooden Crate",
        category: EntityLibraryCategory::Models3D,
        spawn_kind: EntitySpawnKind::BuiltinProp(BuiltinPropKind::WoodenCrate),
        accent_rgb: [176, 126, 74],
        summary: "Braced oak supply crate for staging",
        tags: "prop 3d model box cargo wood oak storage crate",
    },
    EntityLibraryEntry {
        id: "prop:pedestal",
        display_name: "Pedestal",
        category: EntityLibraryCategory::Models3D,
        spawn_kind: EntitySpawnKind::BuiltinProp(BuiltinPropKind::Pedestal),
        accent_rgb: [168, 174, 186],
        summary: "Stepped stone display column with gold cap",
        tags: "prop 3d model pillar altar statue stand shrine pedestal",
    },
    EntityLibraryEntry {
        id: "prop:scifi_crate",
        display_name: "Sci-Fi Crate",
        category: EntityLibraryCategory::Models3D,
        spawn_kind: EntitySpawnKind::BuiltinProp(BuiltinPropKind::SciFiCrate),
        accent_rgb: [66, 214, 236],
        summary: "Reinforced alloy container with cyan core",
        tags: "prop 3d model scifi cyber futuristic doom tech container crate",
    },
    EntityLibraryEntry {
        id: "prop:ammo_box",
        display_name: "Ammo Box",
        category: EntityLibraryCategory::Models3D,
        spawn_kind: EntitySpawnKind::BuiltinProp(BuiltinPropKind::AmmoBox),
        accent_rgb: [132, 166, 78],
        summary: "Tactical FPS munitions case with brass clasp",
        tags: "prop 3d model fps doom pickup shells bullets military ammo",
    },
    EntityLibraryEntry {
        id: "prop:medkit",
        display_name: "Medkit",
        category: EntityLibraryCategory::Models3D,
        spawn_kind: EntitySpawnKind::BuiltinProp(BuiltinPropKind::Medkit),
        accent_rgb: [236, 74, 78],
        summary: "First-aid health pack with red cross emblem",
        tags: "prop 3d model fps doom health heal pickup medical medkit",
    },
    EntityLibraryEntry {
        id: "prop:hazard_barrier",
        display_name: "Hazard Barrier",
        category: EntityLibraryCategory::Models3D,
        spawn_kind: EntitySpawnKind::BuiltinProp(BuiltinPropKind::HazardBarrier),
        accent_rgb: [245, 190, 48],
        summary: "Striped yellow/black barricade with beacon",
        tags: "prop 3d model roadblock obstacle subway surfer warning barrier",
    },
    EntityLibraryEntry {
        id: "prop:subway_sign",
        display_name: "Subway Sign",
        category: EntityLibraryCategory::Models3D,
        spawn_kind: EntitySpawnKind::BuiltinProp(BuiltinPropKind::SubwaySign),
        accent_rgb: [74, 142, 236],
        summary: "Illuminated transit station signpost",
        tags: "prop 3d model subway surfer metro city street sign",
    },
    // =========================================================================
    // 3. Hostile Mobs (32 real Minecraft 26.3 hostile mobs)
    // =========================================================================
    EntityLibraryEntry {
        id: "minecraft:warden",
        display_name: "Warden",
        category: EntityLibraryCategory::HostileMobs,
        spawn_kind: EntitySpawnKind::HorizonMob("minecraft:warden"),
        accent_rgb: [38, 178, 196],
        summary: "Deep Dark sculk juggernaut & sonic boss",
        tags: "boss deep dark sculk chaser doom surfer sonic hostile mob",
    },
    EntityLibraryEntry {
        id: "minecraft:zombie",
        display_name: "Zombie",
        category: EntityLibraryCategory::HostileMobs,
        spawn_kind: EntitySpawnKind::HorizonMob("minecraft:zombie"),
        accent_rgb: [96, 154, 82],
        summary: "Classic undead melee horde shambler",
        tags: "undead horde doom fps night melee hostile mob",
    },
    EntityLibraryEntry {
        id: "minecraft:skeleton",
        display_name: "Skeleton",
        category: EntityLibraryCategory::HostileMobs,
        spawn_kind: EntitySpawnKind::HorizonMob("minecraft:skeleton"),
        accent_rgb: [208, 212, 218],
        summary: "Ranged bow-wielding undead marksman",
        tags: "undead archer ranged bow doom fps bone hostile mob",
    },
    EntityLibraryEntry {
        id: "minecraft:creeper",
        display_name: "Creeper",
        category: EntityLibraryCategory::HostileMobs,
        spawn_kind: EntitySpawnKind::HorizonMob("minecraft:creeper"),
        accent_rgb: [82, 204, 74],
        summary: "Silent explosive ambush stalker",
        tags: "explosive tnt ambush green iconic doom hostile mob",
    },
    EntityLibraryEntry {
        id: "minecraft:spider",
        display_name: "Spider",
        category: EntityLibraryCategory::HostileMobs,
        spawn_kind: EntitySpawnKind::HorizonMob("minecraft:spider"),
        accent_rgb: [94, 76, 86],
        summary: "Wall-climbing nocturnal arachnid",
        tags: "arachnid climb leap cave night hostile mob",
    },
    EntityLibraryEntry {
        id: "minecraft:cave_spider",
        display_name: "Cave Spider",
        category: EntityLibraryCategory::HostileMobs,
        spawn_kind: EntitySpawnKind::HorizonMob("minecraft:cave_spider"),
        accent_rgb: [48, 114, 126],
        summary: "Venomous compact mineshaft arachnid",
        tags: "poison venom mineshaft arachnid small hostile mob",
    },
    EntityLibraryEntry {
        id: "minecraft:enderman",
        display_name: "Enderman",
        category: EntityLibraryCategory::HostileMobs,
        spawn_kind: EntitySpawnKind::HorizonMob("minecraft:enderman"),
        accent_rgb: [174, 78, 224],
        summary: "Tall teleporting End stalker",
        tags: "end teleport tall purple dark horror hostile mob",
    },
    EntityLibraryEntry {
        id: "minecraft:blaze",
        display_name: "Blaze",
        category: EntityLibraryCategory::HostileMobs,
        spawn_kind: EntitySpawnKind::HorizonMob("minecraft:blaze"),
        accent_rgb: [248, 174, 46],
        summary: "Hovering Nether fireball turret",
        tags: "nether fire fortress ranged doom imp hostile mob",
    },
    EntityLibraryEntry {
        id: "minecraft:witch",
        display_name: "Witch",
        category: EntityLibraryCategory::HostileMobs,
        spawn_kind: EntitySpawnKind::HorizonMob("minecraft:witch"),
        accent_rgb: [134, 78, 168],
        summary: "Splash-potion alchemist & swamp caster",
        tags: "potion magic caster swamp raid hostile mob",
    },
    EntityLibraryEntry {
        id: "minecraft:pillager",
        display_name: "Pillager",
        category: EntityLibraryCategory::HostileMobs,
        spawn_kind: EntitySpawnKind::HorizonMob("minecraft:pillager"),
        accent_rgb: [138, 146, 156],
        summary: "Crossbow-armed illager raider",
        tags: "illager raid crossbow outpost guard hostile mob",
    },
    EntityLibraryEntry {
        id: "minecraft:vindicator",
        display_name: "Vindicator",
        category: EntityLibraryCategory::HostileMobs,
        spawn_kind: EntitySpawnKind::HorizonMob("minecraft:vindicator"),
        accent_rgb: [112, 134, 152],
        summary: "Axe-charging mansion berserker",
        tags: "illager axe melee raid mansion johnny hostile mob",
    },
    EntityLibraryEntry {
        id: "minecraft:evoker",
        display_name: "Evoker",
        category: EntityLibraryCategory::HostileMobs,
        spawn_kind: EntitySpawnKind::HorizonMob("minecraft:evoker"),
        accent_rgb: [206, 172, 78],
        summary: "Spellcasting illager summoning fangs & vexes",
        tags: "illager magic summoner raid mansion totem hostile mob",
    },
    EntityLibraryEntry {
        id: "minecraft:ravager",
        display_name: "Ravager",
        category: EntityLibraryCategory::HostileMobs,
        spawn_kind: EntitySpawnKind::HorizonMob("minecraft:ravager"),
        accent_rgb: [118, 122, 132],
        summary: "Armored charging siege beast",
        tags: "illager raid beast tank charge boss hostile mob",
    },
    EntityLibraryEntry {
        id: "minecraft:wither_skeleton",
        display_name: "Wither Skeleton",
        category: EntityLibraryCategory::HostileMobs,
        spawn_kind: EntitySpawnKind::HorizonMob("minecraft:wither_skeleton"),
        accent_rgb: [72, 76, 84],
        summary: "Tall sword-wielding Nether fortress guard",
        tags: "nether fortress undead wither sword doom hostile mob",
    },
    EntityLibraryEntry {
        id: "minecraft:piglin",
        display_name: "Piglin",
        category: EntityLibraryCategory::HostileMobs,
        spawn_kind: EntitySpawnKind::HorizonMob("minecraft:piglin"),
        accent_rgb: [224, 156, 126],
        summary: "Gold-bartering Nether bastion warrior",
        tags: "nether bastion gold barter crossbow hostile mob",
    },
    EntityLibraryEntry {
        id: "minecraft:piglin_brute",
        display_name: "Piglin Brute",
        category: EntityLibraryCategory::HostileMobs,
        spawn_kind: EntitySpawnKind::HorizonMob("minecraft:piglin_brute"),
        accent_rgb: [212, 154, 62],
        summary: "Heavy golden-axe bastion enforcer",
        tags: "nether bastion brute axe elite doom hostile mob",
    },
    EntityLibraryEntry {
        id: "minecraft:hoglin",
        display_name: "Hoglin",
        category: EntityLibraryCategory::HostileMobs,
        spawn_kind: EntitySpawnKind::HorizonMob("minecraft:hoglin"),
        accent_rgb: [194, 112, 92],
        summary: "Charging tusked crimson forest boar",
        tags: "nether crimson boar beast charge hostile mob",
    },
    EntityLibraryEntry {
        id: "minecraft:zoglin",
        display_name: "Zoglin",
        category: EntityLibraryCategory::HostileMobs,
        spawn_kind: EntitySpawnKind::HorizonMob("minecraft:zoglin"),
        accent_rgb: [144, 114, 108],
        summary: "Zombified rampaging berserker boar",
        tags: "undead hoglin rampage berserk hostile mob",
    },
    EntityLibraryEntry {
        id: "minecraft:ghast",
        display_name: "Ghast",
        category: EntityLibraryCategory::HostileMobs,
        spawn_kind: EntitySpawnKind::HorizonMob("minecraft:ghast"),
        accent_rgb: [232, 236, 244],
        summary: "Giant floating Nether fireball spirit",
        tags: "nether flying fireball giant cacodemon doom hostile mob",
    },
    EntityLibraryEntry {
        id: "minecraft:magma_cube",
        display_name: "Magma Cube",
        category: EntityLibraryCategory::HostileMobs,
        spawn_kind: EntitySpawnKind::HorizonMob("minecraft:magma_cube"),
        accent_rgb: [236, 104, 38],
        summary: "Bouncing volcanic lava cube",
        tags: "nether lava fire bounce split hostile mob",
    },
    EntityLibraryEntry {
        id: "minecraft:slime",
        display_name: "Slime",
        category: EntityLibraryCategory::HostileMobs,
        spawn_kind: EntitySpawnKind::HorizonMob("minecraft:slime"),
        accent_rgb: [118, 214, 96],
        summary: "Translucent bouncing swamp cube",
        tags: "swamp bounce green split jelly hostile mob",
    },
    EntityLibraryEntry {
        id: "minecraft:phantom",
        display_name: "Phantom",
        category: EntityLibraryCategory::HostileMobs,
        spawn_kind: EntitySpawnKind::HorizonMob("minecraft:phantom"),
        accent_rgb: [76, 106, 178],
        summary: "Swooping night-sky winged predator",
        tags: "flying night sky undead swoop hostile mob",
    },
    EntityLibraryEntry {
        id: "minecraft:drowned",
        display_name: "Drowned",
        category: EntityLibraryCategory::HostileMobs,
        spawn_kind: EntitySpawnKind::HorizonMob("minecraft:drowned"),
        accent_rgb: [88, 198, 176],
        summary: "Aquatic trident-throwing undead",
        tags: "ocean water trident zombie undead hostile mob",
    },
    EntityLibraryEntry {
        id: "minecraft:husk",
        display_name: "Husk",
        category: EntityLibraryCategory::HostileMobs,
        spawn_kind: EntitySpawnKind::HorizonMob("minecraft:husk"),
        accent_rgb: [188, 166, 114],
        summary: "Sun-immune desert zombie variant",
        tags: "desert sand undead zombie daylight hostile mob",
    },
    EntityLibraryEntry {
        id: "minecraft:stray",
        display_name: "Stray",
        category: EntityLibraryCategory::HostileMobs,
        spawn_kind: EntitySpawnKind::HorizonMob("minecraft:stray"),
        accent_rgb: [126, 178, 198],
        summary: "Frost-arrow tundra skeleton archer",
        tags: "ice snow tundra skeleton archer slowness hostile mob",
    },
    EntityLibraryEntry {
        id: "minecraft:bogged",
        display_name: "Bogged",
        category: EntityLibraryCategory::HostileMobs,
        spawn_kind: EntitySpawnKind::HorizonMob("minecraft:bogged"),
        accent_rgb: [112, 146, 92],
        summary: "Mossy poison-arrow trial skeleton",
        tags: "swamp trial poison skeleton archer hostile mob",
    },
    EntityLibraryEntry {
        id: "minecraft:breeze",
        display_name: "Breeze",
        category: EntityLibraryCategory::HostileMobs,
        spawn_kind: EntitySpawnKind::HorizonMob("minecraft:breeze"),
        accent_rgb: [164, 152, 236],
        summary: "Acrobatic wind-charge trial elemental",
        tags: "trial chamber wind elemental jump ranged hostile mob",
    },
    EntityLibraryEntry {
        id: "minecraft:shulker",
        display_name: "Shulker",
        category: EntityLibraryCategory::HostileMobs,
        spawn_kind: EntitySpawnKind::HorizonMob("minecraft:shulker"),
        accent_rgb: [164, 116, 182],
        summary: "Armored levitation-bullet End turret",
        tags: "end city turret levitation shell hostile mob",
    },
    EntityLibraryEntry {
        id: "minecraft:guardian",
        display_name: "Guardian",
        category: EntityLibraryCategory::HostileMobs,
        spawn_kind: EntitySpawnKind::HorizonMob("minecraft:guardian"),
        accent_rgb: [82, 176, 166],
        summary: "Ocean monument laser-beam sentinel",
        tags: "ocean monument laser underwater beam hostile mob",
    },
    EntityLibraryEntry {
        id: "minecraft:elder_guardian",
        display_name: "Elder Guardian",
        category: EntityLibraryCategory::HostileMobs,
        spawn_kind: EntitySpawnKind::HorizonMob("minecraft:elder_guardian"),
        accent_rgb: [178, 188, 196],
        summary: "Giant monument mini-boss guardian",
        tags: "boss ocean monument laser underwater giant hostile mob",
    },
    EntityLibraryEntry {
        id: "minecraft:wither",
        display_name: "Wither",
        category: EntityLibraryCategory::HostileMobs,
        spawn_kind: EntitySpawnKind::HorizonMob("minecraft:wither"),
        accent_rgb: [64, 68, 78],
        summary: "Three-headed flying destructive boss",
        tags: "boss undead flying skull explosive doom cyberdemon hostile mob",
    },
    EntityLibraryEntry {
        id: "minecraft:ender_dragon",
        display_name: "Ender Dragon",
        category: EntityLibraryCategory::HostileMobs,
        spawn_kind: EntitySpawnKind::HorizonMob("minecraft:ender_dragon"),
        accent_rgb: [198, 72, 232],
        summary: "Colossal End dimension final boss",
        tags: "boss end dragon flying breath giant finale hostile mob",
    },
    // =========================================================================
    // 4. NPCs & Villagers (6 real Minecraft 26.3 allies & interactive NPCs)
    // =========================================================================
    EntityLibraryEntry {
        id: "minecraft:villager",
        display_name: "Villager",
        category: EntityLibraryCategory::NpcsAndVillagers,
        spawn_kind: EntitySpawnKind::HorizonMob("minecraft:villager"),
        accent_rgb: [178, 126, 86],
        summary: "Classic town merchant & dialogue NPC",
        tags: "npc town merchant shop quest talk dialogue villager",
    },
    EntityLibraryEntry {
        id: "minecraft:wandering_trader",
        display_name: "Wandering Trader",
        category: EntityLibraryCategory::NpcsAndVillagers,
        spawn_kind: EntitySpawnKind::HorizonMob("minecraft:wandering_trader"),
        accent_rgb: [64, 126, 214],
        summary: "Traveling blue-robed exotic vendor NPC",
        tags: "npc trader merchant travel quest talk dialogue",
    },
    EntityLibraryEntry {
        id: "minecraft:iron_golem",
        display_name: "Iron Golem",
        category: EntityLibraryCategory::NpcsAndVillagers,
        spawn_kind: EntitySpawnKind::HorizonMob("minecraft:iron_golem"),
        accent_rgb: [212, 216, 220],
        summary: "Heavy village protector & guardian ally",
        tags: "npc ally guardian tank protector iron golem",
    },
    EntityLibraryEntry {
        id: "minecraft:snow_golem",
        display_name: "Snow Golem",
        category: EntityLibraryCategory::NpcsAndVillagers,
        spawn_kind: EntitySpawnKind::HorizonMob("minecraft:snow_golem"),
        accent_rgb: [224, 240, 250],
        summary: "Snowball-throwing winter sentry",
        tags: "npc ally snowman winter turret pumpkin golem",
    },
    EntityLibraryEntry {
        id: "minecraft:allay",
        display_name: "Allay",
        category: EntityLibraryCategory::NpcsAndVillagers,
        spawn_kind: EntitySpawnKind::HorizonMob("minecraft:allay"),
        accent_rgb: [82, 224, 248],
        summary: "Glowing hovering fairy companion",
        tags: "npc ally companion fairy flying glow music allay",
    },
    EntityLibraryEntry {
        id: "minecraft:copper_golem",
        display_name: "Copper Golem",
        category: EntityLibraryCategory::NpcsAndVillagers,
        spawn_kind: EntitySpawnKind::HorizonMob("minecraft:copper_golem"),
        accent_rgb: [212, 124, 78],
        summary: "Clockwork copper helper & button presser",
        tags: "npc ally robot steampunk copper redstone golem",
    },
    // =========================================================================
    // 5. Passive & Animals (24 real Minecraft 26.3 animals & companions)
    // =========================================================================
    EntityLibraryEntry {
        id: "minecraft:wolf",
        display_name: "Wolf",
        category: EntityLibraryCategory::PassiveAndAnimals,
        spawn_kind: EntitySpawnKind::HorizonMob("minecraft:wolf"),
        accent_rgb: [198, 194, 186],
        summary: "Tameable pack hound & loyal companion",
        tags: "animal pet dog tame companion forest passive",
    },
    EntityLibraryEntry {
        id: "minecraft:cat",
        display_name: "Cat",
        category: EntityLibraryCategory::PassiveAndAnimals,
        spawn_kind: EntitySpawnKind::HorizonMob("minecraft:cat"),
        accent_rgb: [232, 174, 96],
        summary: "Agile village feline that deters creepers",
        tags: "animal pet feline kitten village tame passive",
    },
    EntityLibraryEntry {
        id: "minecraft:horse",
        display_name: "Horse",
        category: EntityLibraryCategory::PassiveAndAnimals,
        spawn_kind: EntitySpawnKind::HorizonMob("minecraft:horse"),
        accent_rgb: [164, 108, 64],
        summary: "Rideable plains steed for fast travel",
        tags: "animal mount ride steed plains passive",
    },
    EntityLibraryEntry {
        id: "minecraft:camel",
        display_name: "Camel",
        category: EntityLibraryCategory::PassiveAndAnimals,
        spawn_kind: EntitySpawnKind::HorizonMob("minecraft:camel"),
        accent_rgb: [222, 184, 114],
        summary: "Two-seat desert mount with dash leap",
        tags: "animal mount desert ride dash passive",
    },
    EntityLibraryEntry {
        id: "minecraft:fox",
        display_name: "Fox",
        category: EntityLibraryCategory::PassiveAndAnimals,
        spawn_kind: EntitySpawnKind::HorizonMob("minecraft:fox"),
        accent_rgb: [232, 118, 46],
        summary: "Pouncing taiga woodland critter",
        tags: "animal taiga forest orange cute passive",
    },
    EntityLibraryEntry {
        id: "minecraft:axolotl",
        display_name: "Axolotl",
        category: EntityLibraryCategory::PassiveAndAnimals,
        spawn_kind: EntitySpawnKind::HorizonMob("minecraft:axolotl"),
        accent_rgb: [242, 152, 198],
        summary: "Playful lush-cave aquatic salamander",
        tags: "animal aquatic cave pink cute water passive",
    },
    EntityLibraryEntry {
        id: "minecraft:bee",
        display_name: "Bee",
        category: EntityLibraryCategory::PassiveAndAnimals,
        spawn_kind: EntitySpawnKind::HorizonMob("minecraft:bee"),
        accent_rgb: [244, 204, 54],
        summary: "Buzzing honey pollinator",
        tags: "animal insect flying honey flower passive",
    },
    EntityLibraryEntry {
        id: "minecraft:parrot",
        display_name: "Parrot",
        category: EntityLibraryCategory::PassiveAndAnimals,
        spawn_kind: EntitySpawnKind::HorizonMob("minecraft:parrot"),
        accent_rgb: [228, 68, 74],
        summary: "Colorful shoulder-perching jungle bird",
        tags: "animal bird pet jungle flying music passive",
    },
    EntityLibraryEntry {
        id: "minecraft:panda",
        display_name: "Panda",
        category: EntityLibraryCategory::PassiveAndAnimals,
        spawn_kind: EntitySpawnKind::HorizonMob("minecraft:panda"),
        accent_rgb: [226, 228, 232],
        summary: "Bamboo-munching jungle bear",
        tags: "animal bear bamboo jungle cute passive",
    },
    EntityLibraryEntry {
        id: "minecraft:polar_bear",
        display_name: "Polar Bear",
        category: EntityLibraryCategory::PassiveAndAnimals,
        spawn_kind: EntitySpawnKind::HorizonMob("minecraft:polar_bear"),
        accent_rgb: [236, 244, 250],
        summary: "Arctic ice-biome guardian bear",
        tags: "animal bear ice snow arctic tundra passive",
    },
    EntityLibraryEntry {
        id: "minecraft:dolphin",
        display_name: "Dolphin",
        category: EntityLibraryCategory::PassiveAndAnimals,
        spawn_kind: EntitySpawnKind::HorizonMob("minecraft:dolphin"),
        accent_rgb: [132, 184, 214],
        summary: "Graceful ocean swimmer granting speed",
        tags: "animal ocean water swim sea passive",
    },
    EntityLibraryEntry {
        id: "minecraft:turtle",
        display_name: "Turtle",
        category: EntityLibraryCategory::PassiveAndAnimals,
        spawn_kind: EntitySpawnKind::HorizonMob("minecraft:turtle"),
        accent_rgb: [78, 168, 92],
        summary: "Shelled beach & reef sea turtle",
        tags: "animal ocean beach shell sea passive",
    },
    EntityLibraryEntry {
        id: "minecraft:cow",
        display_name: "Cow",
        category: EntityLibraryCategory::PassiveAndAnimals,
        spawn_kind: EntitySpawnKind::HorizonMob("minecraft:cow"),
        accent_rgb: [132, 98, 76],
        summary: "Classic meadow livestock & milk source",
        tags: "animal farm livestock plains meadow passive",
    },
    EntityLibraryEntry {
        id: "minecraft:mooshroom",
        display_name: "Mooshroom",
        category: EntityLibraryCategory::PassiveAndAnimals,
        spawn_kind: EntitySpawnKind::HorizonMob("minecraft:mooshroom"),
        accent_rgb: [198, 56, 56],
        summary: "Red mushroom-island cow variant",
        tags: "animal farm mushroom island red cow passive",
    },
    EntityLibraryEntry {
        id: "minecraft:pig",
        display_name: "Pig",
        category: EntityLibraryCategory::PassiveAndAnimals,
        spawn_kind: EntitySpawnKind::HorizonMob("minecraft:pig"),
        accent_rgb: [242, 166, 174],
        summary: "Pink barnyard pig & saddle mount",
        tags: "animal farm livestock pink saddle passive",
    },
    EntityLibraryEntry {
        id: "minecraft:sheep",
        display_name: "Sheep",
        category: EntityLibraryCategory::PassiveAndAnimals,
        spawn_kind: EntitySpawnKind::HorizonMob("minecraft:sheep"),
        accent_rgb: [232, 232, 224],
        summary: "Woolly grazing meadow sheep",
        tags: "animal farm livestock wool plains passive",
    },
    EntityLibraryEntry {
        id: "minecraft:chicken",
        display_name: "Chicken",
        category: EntityLibraryCategory::PassiveAndAnimals,
        spawn_kind: EntitySpawnKind::HorizonMob("minecraft:chicken"),
        accent_rgb: [242, 238, 226],
        summary: "Flapping farmyard egg-laying fowl",
        tags: "animal farm bird feather egg passive",
    },
    EntityLibraryEntry {
        id: "minecraft:rabbit",
        display_name: "Rabbit",
        category: EntityLibraryCategory::PassiveAndAnimals,
        spawn_kind: EntitySpawnKind::HorizonMob("minecraft:rabbit"),
        accent_rgb: [186, 152, 118],
        summary: "Hopping meadow & desert bunny",
        tags: "animal bunny hop cute meadow desert passive",
    },
    EntityLibraryEntry {
        id: "minecraft:goat",
        display_name: "Goat",
        category: EntityLibraryCategory::PassiveAndAnimals,
        spawn_kind: EntitySpawnKind::HorizonMob("minecraft:goat"),
        accent_rgb: [212, 206, 198],
        summary: "High-jumping alpine cliff ram",
        tags: "animal mountain cliff jump horn passive",
    },
    EntityLibraryEntry {
        id: "minecraft:frog",
        display_name: "Frog",
        category: EntityLibraryCategory::PassiveAndAnimals,
        spawn_kind: EntitySpawnKind::HorizonMob("minecraft:frog"),
        accent_rgb: [216, 146, 72],
        summary: "Swamp amphibian creating froglights",
        tags: "animal swamp amphibian jump cute passive",
    },
    EntityLibraryEntry {
        id: "minecraft:sniffer",
        display_name: "Sniffer",
        category: EntityLibraryCategory::PassiveAndAnimals,
        spawn_kind: EntitySpawnKind::HorizonMob("minecraft:sniffer"),
        accent_rgb: [192, 74, 62],
        summary: "Ancient mossy seed-foraging gentle giant",
        tags: "animal ancient dino moss flower giant passive",
    },
    EntityLibraryEntry {
        id: "minecraft:armadillo",
        display_name: "Armadillo",
        category: EntityLibraryCategory::PassiveAndAnimals,
        spawn_kind: EntitySpawnKind::HorizonMob("minecraft:armadillo"),
        accent_rgb: [186, 134, 118],
        summary: "Rolling armored savanna critter",
        tags: "animal savanna armor scute cute passive",
    },
    EntityLibraryEntry {
        id: "minecraft:llama",
        display_name: "Llama",
        category: EntityLibraryCategory::PassiveAndAnimals,
        spawn_kind: EntitySpawnKind::HorizonMob("minecraft:llama"),
        accent_rgb: [216, 186, 144],
        summary: "Caravan pack animal with chest saddle",
        tags: "animal caravan pack mountain trader passive",
    },
    EntityLibraryEntry {
        id: "minecraft:happy_ghast",
        display_name: "Happy Ghast",
        category: EntityLibraryCategory::PassiveAndAnimals,
        spawn_kind: EntitySpawnKind::HorizonMob("minecraft:happy_ghast"),
        accent_rgb: [152, 214, 236],
        summary: "Friendly multi-rider flying sky mount",
        tags: "animal mount flying sky friendly ride ghast passive",
    },
    // =========================================================================
    // 6. Vehicles & Objects (6 real Minecraft 26.3 world objects)
    // =========================================================================
    EntityLibraryEntry {
        id: "minecraft:armor_stand",
        display_name: "Armor Stand",
        category: EntityLibraryCategory::VehiclesAndObjects,
        spawn_kind: EntitySpawnKind::HorizonMob("minecraft:armor_stand"),
        accent_rgb: [188, 154, 108],
        summary: "Poseable wooden mannequin for armor & props",
        tags: "object mannequin display pose armor stand prop",
    },
    EntityLibraryEntry {
        id: "minecraft:minecart",
        display_name: "Minecart",
        category: EntityLibraryCategory::VehiclesAndObjects,
        spawn_kind: EntitySpawnKind::HorizonMob("minecraft:minecart"),
        accent_rgb: [148, 156, 168],
        summary: "Rail-riding iron transport cart",
        tags: "vehicle rail train track transport minecart",
    },
    EntityLibraryEntry {
        id: "minecraft:chest_minecart",
        display_name: "Chest Minecart",
        category: EntityLibraryCategory::VehiclesAndObjects,
        spawn_kind: EntitySpawnKind::HorizonMob("minecraft:chest_minecart"),
        accent_rgb: [192, 146, 82],
        summary: "Storage chest mounted in a rail cart",
        tags: "vehicle rail cargo loot storage chest minecart",
    },
    EntityLibraryEntry {
        id: "minecraft:tnt_minecart",
        display_name: "TNT Minecart",
        category: EntityLibraryCategory::VehiclesAndObjects,
        spawn_kind: EntitySpawnKind::HorizonMob("minecraft:tnt_minecart"),
        accent_rgb: [224, 72, 62],
        summary: "Explosive demolition cart for traps & FX",
        tags: "vehicle rail explosive trap bomb tnt minecart",
    },
    EntityLibraryEntry {
        id: "minecraft:oak_boat",
        display_name: "Oak Boat",
        category: EntityLibraryCategory::VehiclesAndObjects,
        spawn_kind: EntitySpawnKind::HorizonMob("minecraft:oak_boat"),
        accent_rgb: [174, 134, 82],
        summary: "Two-seat wooden watercraft & ice racer",
        tags: "vehicle water river sea ice oak boat",
    },
    EntityLibraryEntry {
        id: "minecraft:end_crystal",
        display_name: "End Crystal",
        category: EntityLibraryCategory::VehiclesAndObjects,
        spawn_kind: EntitySpawnKind::HorizonMob("minecraft:end_crystal"),
        accent_rgb: [226, 98, 242],
        summary: "Floating spinning crystal beacon & explosive",
        tags: "object end crystal magic beacon glow boss",
    },
];

/// Canonical 3/4 isometric orbit yaw (radians) for card thumbnails and reset view.
pub const DEFAULT_PREVIEW_YAW: f32 = 0.62;
/// Canonical 3/4 isometric orbit pitch (radians) for card thumbnails and reset view.
pub const DEFAULT_PREVIEW_PITCH: f32 = 0.34;

/// Persistent UI state for the Entity & 3D Model Library (stored on `StudioState.entity_library`).
#[derive(Clone, Debug)]
pub struct EntityLibraryState {
    pub search: String,
    pub category: EntityLibraryCategory,
    pub custom_name: String,
    pub spawn_no_ai: bool,
    pub attach_talk_trigger: bool,
    pub keep_picker_open: bool,
    pub recent_ids: Vec<String>,
    pub picker_open_at: Option<(Vec3, Pos2)>,
    /// Currently selected entity or `.bbmodel` ID shown in the interactive 3D turntable preview.
    pub preview_id: Option<String>,
    /// Turntable camera orbit yaw angle in radians.
    pub preview_yaw: f32,
    /// Turntable camera orbit pitch angle in radians.
    pub preview_pitch: f32,
    /// Gently auto-rotates the 3D preview when idle (not hovered/dragged).
    pub preview_auto_rotate: bool,
    focus_search_next_frame: bool,
    picker_opened_this_frame: bool,
}

impl Default for EntityLibraryState {
    fn default() -> Self {
        Self {
            search: String::new(),
            category: EntityLibraryCategory::All,
            custom_name: String::new(),
            spawn_no_ai: true,
            attach_talk_trigger: false,
            keep_picker_open: false,
            recent_ids: Vec::new(),
            picker_open_at: None,
            preview_id: None,
            preview_yaw: DEFAULT_PREVIEW_YAW,
            preview_pitch: DEFAULT_PREVIEW_PITCH,
            preview_auto_rotate: true,
            focus_search_next_frame: false,
            picker_opened_this_frame: false,
        }
    }
}

impl EntityLibraryState {
    /// Opens the floating Entity & 3D Model Library modal bound to `(world_pos, screen_pos)`.
    pub fn open_picker_at(&mut self, world_pos: Vec3, screen_pos: Pos2) {
        self.picker_open_at = Some((world_pos, screen_pos));
        self.focus_search_next_frame = true;
        self.picker_opened_this_frame = true;
    }

    /// Closes the floating Entity & 3D Model Library modal.
    pub fn close_picker(&mut self) {
        self.picker_open_at = None;
        self.focus_search_next_frame = false;
        self.picker_opened_this_frame = false;
    }

    /// Selects a catalog or custom `.bbmodel` ID into the live 3D turntable preview.
    pub fn select_preview(&mut self, id: impl Into<String>) {
        self.preview_id = Some(id.into());
    }

    /// Resets the interactive 3D preview camera back to the canonical 3/4 view.
    pub fn reset_preview_camera(&mut self) {
        self.preview_yaw = DEFAULT_PREVIEW_YAW;
        self.preview_pitch = DEFAULT_PREVIEW_PITCH;
        self.preview_auto_rotate = true;
    }

    /// Records a recently spawned catalog ID at the front of `recent_ids` (deduplicated, capped at 6).
    pub fn record_recent(&mut self, id: impl Into<String>) {
        let id = id.into();
        if id.is_empty() {
            return;
        }
        self.recent_ids.retain(|existing| existing != &id);
        self.recent_ids.insert(0, id);
        if self.recent_ids.len() > 6 {
            self.recent_ids.truncate(6);
        }
    }
}

/// Looks up a static [`EntityLibraryEntry`] by its canonical ID (e.g. `"minecraft:warden"`).
pub fn find_entry_by_id(id: &str) -> Option<&'static EntityLibraryEntry> {
    ENTITY_LIBRARY.iter().find(|e| e.id == id)
}

/// Counts static entries belonging to `category`.
pub fn count_in_category(category: EntityLibraryCategory) -> usize {
    match category {
        EntityLibraryCategory::All => ENTITY_LIBRARY.len(),
        cat => ENTITY_LIBRARY.iter().filter(|e| e.category == cat).count(),
    }
}

/// Ranked search across [`ENTITY_LIBRARY`] filtered by `category`.
///
/// Priority:
/// 0. Exact match on `display_name`, `short_id`, or full `id`
/// 1. Prefix match on `display_name` or `short_id`
/// 2. Word-start match inside `display_name` or `short_id`
/// 3. Substring match inside `display_name` or `short_id`
/// 4. Exact tag token match
/// 5. Substring match inside `tags` or `summary`
/// 6. Multi-token match where every whitespace-separated query token matches
pub fn search_entity_library(
    query: &str,
    category: EntityLibraryCategory,
) -> Vec<&'static EntityLibraryEntry> {
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return ENTITY_LIBRARY
            .iter()
            .filter(|e| category == EntityLibraryCategory::All || e.category == category)
            .collect();
    }

    let tokens: Vec<&str> = q.split_whitespace().collect();
    let mut scored: Vec<(u8, usize, &'static str, &'static EntityLibraryEntry)> = Vec::new();

    for entry in ENTITY_LIBRARY {
        if category != EntityLibraryCategory::All && entry.category != category {
            continue;
        }
        if let Some(rank) = entry_match_rank(entry, &q, &tokens) {
            scored.push((rank, entry.display_name.len(), entry.id, entry));
        }
    }

    scored.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.cmp(b.2)));
    scored.into_iter().map(|(_, _, _, e)| e).collect()
}

fn entry_match_rank(entry: &EntityLibraryEntry, q: &str, tokens: &[&str]) -> Option<u8> {
    let name = entry.display_name.to_ascii_lowercase();
    let short = entry.short_id().to_ascii_lowercase();
    let full = entry.id.to_ascii_lowercase();

    if name == q || short == q || full == q {
        return Some(0);
    }
    if name.starts_with(q) || short.starts_with(q) {
        return Some(1);
    }
    let word_start = name.split_whitespace().any(|w| w.starts_with(q))
        || short.split('_').any(|w| w.starts_with(q));
    if word_start {
        return Some(2);
    }
    if name.contains(q) || short.contains(q) || full.contains(q) {
        return Some(3);
    }

    let tags = entry.tags.to_ascii_lowercase();
    if tags.split_whitespace().any(|t| t == q) {
        return Some(4);
    }
    let summary = entry.summary.to_ascii_lowercase();
    if tags.contains(q) || summary.contains(q) {
        return Some(5);
    }

    if tokens.len() > 1 {
        let all_match = tokens.iter().all(|tok| {
            name.contains(tok)
                || short.contains(tok)
                || full.contains(tok)
                || tags.contains(tok)
                || summary.contains(tok)
        });
        if all_match {
            return Some(6);
        }
    }

    None
}

/// Collects deduplicated loaded custom `.bbmodel` entries from `StudioState.custom_models`
/// (excluding the 8 built-in prop names unless they carry an embedded/uploaded texture slot).
pub fn collect_custom_bbmodels(
    state: &StudioState,
    query: &str,
    category: EntityLibraryCategory,
) -> Vec<DynamicBbModelEntry> {
    if !matches!(
        category,
        EntityLibraryCategory::All | EntityLibraryCategory::Models3D
    ) {
        return Vec::new();
    }

    let q = query.trim().to_ascii_lowercase();
    let tokens: Vec<&str> = q.split_whitespace().collect();
    let mut seen_names: Vec<String> = Vec::new();
    let mut out = Vec::new();

    for (idx, placed) in state.custom_models.iter().enumerate() {
        let name = placed.model.name.trim();
        if name.is_empty() {
            continue;
        }
        let is_builtin_prop = BuiltinPropKind::ALL
            .iter()
            .any(|k| k.label().eq_ignore_ascii_case(name));
        if is_builtin_prop && placed.texture_slot.is_none() && placed.model.embedded_texture.is_none()
        {
            continue;
        }
        let key = name.to_ascii_lowercase();
        if seen_names.contains(&key) {
            continue;
        }
        seen_names.push(key.clone());

        let slug: String = key
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
            .collect();
        let id = format!("bbmodel:{slug}");

        if !q.is_empty() {
            let matches_all = tokens.iter().all(|tok| {
                key.contains(tok)
                    || id.contains(tok)
                    || "bbmodel custom model 3d blockbench".contains(tok)
            });
            if !matches_all {
                continue;
            }
        }

        out.push(DynamicBbModelEntry {
            id,
            display_name: name.to_string(),
            source_index: idx,
            cube_count: placed.model.cubes.len(),
            has_texture: placed.texture_slot.is_some() || placed.model.embedded_texture.is_some(),
        });
    }

    out
}

// =============================================================================
// Pure-Rust 3D Voxel Mini-Renderer (Zero Dependencies, Safe Rust)
// =============================================================================

/// Pixel-art face accents projected bilinearly onto cuboid faces in 3D space.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FaceDetail {
    None,
    HumanoidEyes {
        hair: Color32,
        eye: Color32,
        mouth: Option<Color32>,
    },
    SimpleEyes {
        eye: Color32,
        pupil: Option<Color32>,
        mouth: Option<Color32>,
    },
    CreeperFace,
    ZombieFace {
        eye: Color32,
        hair: Color32,
    },
    SkeletonFace {
        dark: Color32,
        glow: Option<Color32>,
    },
    EndermanEyes {
        glow: Color32,
    },
    VillagerFace {
        eye: Color32,
        brow: Color32,
    },
    WardenHead {
        glow: Color32,
    },
    WardenChest {
        core: Color32,
        rib: Color32,
    },
    SpiderEyes {
        eye: Color32,
    },
    GhastFace {
        happy: bool,
    },
    SlimeFace {
        dark: Color32,
    },
    MagmaFace,
    BlazeEyes,
    GuardianEye {
        sclera: Color32,
        iris: Color32,
    },
    SnowGolemFace,
    PigSnout {
        nostril: Color32,
    },
    PandaFace,
    BeeBody,
    TntBand,
    ChestLatch,
    HazardStripes,
}

/// A single 3D cuboid primitive for the built-in voxel preview renderer.
#[derive(Clone, Copy, Debug)]
pub struct PreviewBox {
    pub min: Vec3,
    pub max: Vec3,
    pub color: Color32,
    pub face_detail: FaceDetail,
    /// Optional local-to-model matrix for rotated cubes (e.g., `.bbmodel` bones, tilted wings/crystals).
    pub matrix: Option<Mat4>,
}

impl PreviewBox {
    #[inline]
    pub fn new(min: Vec3, max: Vec3, color: Color32) -> Self {
        Self {
            min,
            max,
            color,
            face_detail: FaceDetail::None,
            matrix: None,
        }
    }

    #[inline]
    pub fn with_face(min: Vec3, max: Vec3, color: Color32, face_detail: FaceDetail) -> Self {
        Self {
            min,
            max,
            color,
            face_detail,
            matrix: None,
        }
    }

    #[inline]
    pub fn from_center_size(center: Vec3, size: Vec3, color: Color32) -> Self {
        let half = size * 0.5;
        Self::new(center - half, center + half, color)
    }

    #[inline]
    pub fn rotated(
        center: Vec3,
        size: Vec3,
        rot_deg: Vec3,
        color: Color32,
        face_detail: FaceDetail,
    ) -> Self {
        let half = size * 0.5;
        let q = Quat::from_euler(
            glam::EulerRot::ZYX,
            rot_deg.z.to_radians(),
            rot_deg.y.to_radians(),
            rot_deg.x.to_radians(),
        );
        Self {
            min: -half,
            max: half,
            color,
            face_detail,
            matrix: Some(Mat4::from_rotation_translation(q, center)),
        }
    }

    /// Returns the 8 world/model-space corners in canonical cuboid order.
    pub fn corners(&self) -> [Vec3; 8] {
        let a = self.min;
        let b = self.max;
        let raw = [
            Vec3::new(a.x, a.y, a.z), // 0: back-bottom-left
            Vec3::new(b.x, a.y, a.z), // 1: back-bottom-right
            Vec3::new(b.x, b.y, a.z), // 2: back-top-right
            Vec3::new(a.x, b.y, a.z), // 3: back-top-left
            Vec3::new(a.x, a.y, b.z), // 4: front-bottom-left
            Vec3::new(b.x, a.y, b.z), // 5: front-bottom-right
            Vec3::new(b.x, b.y, b.z), // 6: front-top-right
            Vec3::new(a.x, b.y, b.z), // 7: front-top-left
        ];
        if let Some(mat) = self.matrix {
            raw.map(|p| mat.transform_point3(p))
        } else {
            raw
        }
    }
}

#[inline]
fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

#[inline]
fn rgb_f(c: [f32; 3]) -> Color32 {
    Color32::from_rgb(
        (c[0].clamp(0.0, 1.0) * 255.0).round() as u8,
        (c[1].clamp(0.0, 1.0) * 255.0).round() as u8,
        (c[2].clamp(0.0, 1.0) * 255.0).round() as u8,
    )
}

#[inline]
fn scale_rgb(c: Color32, f: f32) -> Color32 {
    let [r, g, b, a] = c.to_srgba_unmultiplied();
    Color32::from_rgba_unmultiplied(
        ((r as f32 * f).clamp(0.0, 255.0)) as u8,
        ((g as f32 * f).clamp(0.0, 255.0)) as u8,
        ((b as f32 * f).clamp(0.0, 255.0)) as u8,
        a,
    )
}

/// Samples a representative opaque RGB color from an embedded `.bbmodel` texture UV rect.
fn sample_embedded_texture_color(
    tex: &EmbeddedTexture,
    face_uvs: &[[f32; 4]; 6],
) -> Option<Color32> {
    if tex.width == 0 || tex.height == 0 || tex.rgba.len() < (tex.width * tex.height * 4) as usize {
        return None;
    }
    // Prefer +Z front face (index 4), then +Y top (index 2), then +X (index 0)
    for &face_idx in &[4usize, 2, 0, 5, 1, 3] {
        let [u0, v0, u1, v1] = face_uvs[face_idx];
        let u_lo = u0.min(u1).clamp(0.0, 1.0);
        let u_hi = u0.max(u1).clamp(0.0, 1.0);
        let v_lo = v0.min(v1).clamp(0.0, 1.0);
        let v_hi = v0.max(v1).clamp(0.0, 1.0);
        if (u_hi - u_lo) < 1e-4 || (v_hi - v_lo) < 1e-4 {
            continue;
        }
        let mut r_sum = 0u32;
        let mut g_sum = 0u32;
        let mut b_sum = 0u32;
        let mut count = 0u32;
        for sy in 0..3 {
            let v = v_lo + (v_hi - v_lo) * ((sy as f32 + 0.5) / 3.0);
            let py = ((v * tex.height as f32) as u32).min(tex.height - 1);
            for sx in 0..3 {
                let u = u_lo + (u_hi - u_lo) * ((sx as f32 + 0.5) / 3.0);
                let px = ((u * tex.width as f32) as u32).min(tex.width - 1);
                let off = ((py * tex.width + px) * 4) as usize;
                let a = tex.rgba[off + 3];
                if a >= 96 {
                    r_sum += tex.rgba[off] as u32;
                    g_sum += tex.rgba[off + 1] as u32;
                    b_sum += tex.rgba[off + 2] as u32;
                    count += 1;
                }
            }
        }
        if let (Some(r), Some(g), Some(b)) = (
            r_sum.checked_div(count),
            g_sum.checked_div(count),
            b_sum.checked_div(count),
        ) {
            return Some(Color32::from_rgb(r as u8, g as u8, b as u8));
        }
    }
    None
}

/// Computes the exact axis-aligned bounds `[min, max]` across all cuboids.
fn boxes_bounds(boxes: &[PreviewBox]) -> (Vec3, Vec3) {
    let mut bmin = Vec3::splat(f32::INFINITY);
    let mut bmax = Vec3::splat(f32::NEG_INFINITY);
    for b in boxes {
        for c in b.corners() {
            if c.is_finite() {
                bmin = bmin.min(c);
                bmax = bmax.max(c);
            }
        }
    }
    if !bmin.is_finite() || !bmax.is_finite() {
        return (Vec3::new(-0.4, 0.0, -0.4), Vec3::new(0.4, 0.8, 0.4));
    }
    (bmin, bmax)
}

/// Converts a real loaded Blockbench `.bbmodel` [`CustomModel`] into 3D preview boxes + dimensions.
pub fn preview_model_for_custom_model(model: &CustomModel) -> (Vec<PreviewBox>, [f32; 3]) {
    let posed = model.evaluate(Vec3::ZERO, Vec3::ZERO, &BTreeMap::new());
    let mut boxes = Vec::with_capacity(posed.len().max(model.cubes.len()));

    if !posed.is_empty() {
        for cube in &posed {
            let size = cube.size.abs().max(Vec3::splat(0.01));
            let color = model
                .embedded_texture
                .as_ref()
                .zip(cube.face_uvs.as_ref())
                .and_then(|(tex, uvs)| sample_embedded_texture_color(tex, uvs))
                .unwrap_or_else(|| rgb_f(cube.color));
            let half = size * 0.5;
            boxes.push(PreviewBox {
                min: -half,
                max: half,
                color,
                face_detail: FaceDetail::None,
                matrix: Some(cube.world_matrix),
            });
        }
    } else {
        for cube in &model.cubes {
            let size = cube.size.abs().max(Vec3::splat(0.01));
            let color = model
                .embedded_texture
                .as_ref()
                .zip(cube.face_uvs.as_ref())
                .and_then(|(tex, uvs)| sample_embedded_texture_color(tex, uvs))
                .unwrap_or_else(|| rgb_f(cube.color));
            boxes.push(PreviewBox::rotated(
                cube.center,
                size,
                cube.rotation_deg,
                color,
                FaceDetail::None,
            ));
        }
    }

    if boxes.is_empty() {
        boxes.push(PreviewBox::new(
            Vec3::new(-0.4, 0.0, -0.4),
            Vec3::new(0.4, 0.8, 0.4),
            theme::AMBER,
        ));
    }

    let (bmin, bmax) = boxes_bounds(&boxes);
    let ext = (bmax - bmin).max(Vec3::splat(0.1));
    (boxes, [ext.x, ext.y, ext.z])
}

/// Builds a classic Minecraft humanoid silhouette (actors, zombies, illagers, piglins).
#[allow(clippy::too_many_arguments)]
fn build_humanoid(
    skin: Color32,
    hair: Color32,
    shirt: Color32,
    pants: Color32,
    slim_arms: bool,
    outstretched_arms: bool,
    head_face: FaceDetail,
) -> Vec<PreviewBox> {
    let arm_w = if slim_arms { 0.1875 } else { 0.25 };
    let sleeve = scale_rgb(shirt, 0.94);
    let shoe = scale_rgb(pants, 0.65);

    let mut boxes = vec![
        // Legs (y: 0.0 .. 0.75)
        PreviewBox::new(Vec3::new(-0.24, 0.0, -0.12), Vec3::new(-0.01, 0.16, 0.12), shoe),
        PreviewBox::new(Vec3::new(0.01, 0.0, -0.12), Vec3::new(0.24, 0.16, 0.12), shoe),
        PreviewBox::new(Vec3::new(-0.24, 0.16, -0.12), Vec3::new(-0.01, 0.75, 0.12), pants),
        PreviewBox::new(Vec3::new(0.01, 0.16, -0.12), Vec3::new(0.24, 0.75, 0.12), pants),
        // Torso (y: 0.75 .. 1.48)
        PreviewBox::new(Vec3::new(-0.25, 0.75, -0.125), Vec3::new(0.25, 1.48, 0.125), shirt),
        // Head (y: 1.48 .. 1.98)
        PreviewBox::with_face(
            Vec3::new(-0.25, 1.48, -0.25),
            Vec3::new(0.25, 1.98, 0.25),
            skin,
            head_face,
        ),
        // Hair crown cap on top & back of head
        PreviewBox::new(Vec3::new(-0.26, 1.90, -0.26), Vec3::new(0.26, 2.00, 0.26), hair),
        PreviewBox::new(Vec3::new(-0.26, 1.56, -0.27), Vec3::new(0.26, 1.92, -0.18), hair),
    ];

    if outstretched_arms {
        // Classic Zombie arms raised forward along +Z
        boxes.push(PreviewBox::new(
            Vec3::new(-0.25 - arm_w, 1.24, -0.12),
            Vec3::new(-0.25, 1.48, 0.20),
            sleeve,
        ));
        boxes.push(PreviewBox::new(
            Vec3::new(-0.25 - arm_w, 1.24, 0.20),
            Vec3::new(-0.25, 1.48, 0.62),
            skin,
        ));
        boxes.push(PreviewBox::new(
            Vec3::new(0.25, 1.24, -0.12),
            Vec3::new(0.25 + arm_w, 1.48, 0.20),
            sleeve,
        ));
        boxes.push(PreviewBox::new(
            Vec3::new(0.25, 1.24, 0.20),
            Vec3::new(0.25 + arm_w, 1.48, 0.62),
            skin,
        ));
    } else {
        // Arms hanging at sides (upper sleeve + lower forearm skin)
        boxes.push(PreviewBox::new(
            Vec3::new(-0.25 - arm_w, 1.12, -0.12),
            Vec3::new(-0.25, 1.48, 0.12),
            sleeve,
        ));
        boxes.push(PreviewBox::new(
            Vec3::new(-0.25 - arm_w, 0.76, -0.12),
            Vec3::new(-0.25, 1.12, 0.12),
            skin,
        ));
        boxes.push(PreviewBox::new(
            Vec3::new(0.25, 1.12, -0.12),
            Vec3::new(0.25 + arm_w, 1.48, 0.12),
            sleeve,
        ));
        boxes.push(PreviewBox::new(
            Vec3::new(0.25, 0.76, -0.12),
            Vec3::new(0.25 + arm_w, 1.12, 0.12),
            skin,
        ));
    }

    boxes
}

/// Builds a classic Minecraft Villager / Illager silhouette with tall head, big nose, and robe.
fn build_villager_archetype(
    skin: Color32,
    robe: Color32,
    trim: Color32,
    eye: Color32,
    brow: Color32,
    crossed_arms: bool,
) -> Vec<PreviewBox> {
    let dark_robe = scale_rgb(robe, 0.78);
    let mut boxes = vec![
        // Lower robe / feet
        PreviewBox::new(Vec3::new(-0.24, 0.0, -0.14), Vec3::new(-0.02, 0.66, 0.14), dark_robe),
        PreviewBox::new(Vec3::new(0.02, 0.0, -0.14), Vec3::new(0.24, 0.66, 0.14), dark_robe),
        // Robe torso + belt trim
        PreviewBox::new(Vec3::new(-0.28, 0.44, -0.18), Vec3::new(0.28, 1.42, 0.18), robe),
        PreviewBox::new(Vec3::new(-0.29, 0.74, -0.19), Vec3::new(0.29, 0.86, 0.19), trim),
        // Tall Villager head
        PreviewBox::with_face(
            Vec3::new(-0.25, 1.42, -0.25),
            Vec3::new(0.25, 2.02, 0.25),
            skin,
            FaceDetail::VillagerFace { eye, brow },
        ),
        // Iconic protruding villager nose
        PreviewBox::new(
            Vec3::new(-0.07, 1.38, 0.24),
            Vec3::new(0.07, 1.62, 0.37),
            scale_rgb(skin, 0.92),
        ),
    ];

    if crossed_arms {
        // Folded sleeves across chest
        boxes.push(PreviewBox::new(
            Vec3::new(-0.42, 1.02, -0.14),
            Vec3::new(-0.26, 1.38, 0.22),
            robe,
        ));
        boxes.push(PreviewBox::new(
            Vec3::new(0.26, 1.02, -0.14),
            Vec3::new(0.42, 1.38, 0.22),
            robe,
        ));
        boxes.push(PreviewBox::new(
            Vec3::new(-0.28, 0.98, 0.14),
            Vec3::new(0.28, 1.18, 0.34),
            trim,
        ));
    } else {
        boxes.push(PreviewBox::new(
            Vec3::new(-0.44, 0.80, -0.12),
            Vec3::new(-0.28, 1.40, 0.14),
            robe,
        ));
        boxes.push(PreviewBox::new(
            Vec3::new(0.28, 0.80, -0.12),
            Vec3::new(0.44, 1.40, 0.14),
            robe,
        ));
    }
    boxes
}

/// Builds a classic Minecraft Skeleton / Stray / Bogged / Wither Skeleton silhouette.
fn build_skeleton_archetype(
    bone: Color32,
    cloak: Option<Color32>,
    height_scale: f32,
    eye_glow: Option<Color32>,
    weapon_sword: bool,
) -> Vec<PreviewBox> {
    let s = height_scale;
    let dark = rgb(24, 24, 28);
    let mut boxes = vec![
        // Thin bony legs
        PreviewBox::new(Vec3::new(-0.18, 0.0, -0.06), Vec3::new(-0.06, 0.74 * s, 0.06), bone),
        PreviewBox::new(Vec3::new(0.06, 0.0, -0.06), Vec3::new(0.18, 0.74 * s, 0.06), bone),
        // Spine & ribcage
        PreviewBox::new(Vec3::new(-0.07, 0.74 * s, -0.07), Vec3::new(0.07, 1.44 * s, 0.07), scale_rgb(bone, 0.85)),
        PreviewBox::new(Vec3::new(-0.22, 0.88 * s, -0.11), Vec3::new(0.22, 0.98 * s, 0.11), bone),
        PreviewBox::new(Vec3::new(-0.23, 1.06 * s, -0.11), Vec3::new(0.23, 1.16 * s, 0.11), bone),
        PreviewBox::new(Vec3::new(-0.24, 1.24 * s, -0.12), Vec3::new(0.24, 1.38 * s, 0.12), bone),
        // Thin bony arms
        PreviewBox::new(Vec3::new(-0.36, 0.86 * s, -0.06), Vec3::new(-0.24, 1.40 * s, 0.06), bone),
        PreviewBox::new(Vec3::new(0.24, 1.16 * s, -0.06), Vec3::new(0.36, 1.40 * s, 0.36), bone),
        // Skull
        PreviewBox::with_face(
            Vec3::new(-0.24, 1.44 * s, -0.24),
            Vec3::new(0.24, 1.92 * s, 0.24),
            bone,
            FaceDetail::SkeletonFace { dark, glow: eye_glow },
        ),
    ];

    if let Some(c) = cloak {
        boxes.push(PreviewBox::new(
            Vec3::new(-0.26, 0.78 * s, -0.14),
            Vec3::new(0.26, 1.42 * s, 0.14),
            c,
        ));
    }

    if weapon_sword {
        // Stone sword held upright
        boxes.push(PreviewBox::new(
            Vec3::new(0.26, 1.12 * s, 0.30),
            Vec3::new(0.35, 1.96 * s, 0.39),
            rgb(122, 126, 134),
        ));
        boxes.push(PreviewBox::new(
            Vec3::new(0.18, 1.22 * s, 0.27),
            Vec3::new(0.43, 1.30 * s, 0.42),
            rgb(88, 66, 46),
        ));
    } else {
        // Curved wooden bow held in front
        let wood = rgb(138, 96, 52);
        boxes.push(PreviewBox::new(
            Vec3::new(0.27, 1.00 * s, 0.38),
            Vec3::new(0.34, 1.56 * s, 0.45),
            wood,
        ));
        boxes.push(PreviewBox::new(
            Vec3::new(0.28, 1.02 * s, 0.28),
            Vec3::new(0.33, 1.54 * s, 0.31),
            rgb(212, 212, 216),
        ));
    }

    boxes
}

/// Builds a 4-legged quadruped body helper (animals like Cow, Pig, Sheep, Wolf, Bear, etc.).
#[allow(clippy::too_many_arguments)]
fn build_quadruped(
    body_size: Vec3,
    leg_h: f32,
    leg_w: f32,
    body_col: Color32,
    leg_col: Color32,
    head_size: Vec3,
    head_offset: Vec3,
    head_col: Color32,
    head_face: FaceDetail,
) -> Vec<PreviewBox> {
    let bx = body_size.x * 0.5;
    let bz = body_size.z * 0.5;
    let lx = (bx - leg_w * 0.6).max(leg_w * 0.6);
    let lz = (bz - leg_w * 0.65).max(leg_w * 0.6);
    let lw2 = leg_w * 0.5;

    let mut boxes = vec![
        // 4 legs
        PreviewBox::new(Vec3::new(-lx - lw2, 0.0, -lz - lw2), Vec3::new(-lx + lw2, leg_h, -lz + lw2), leg_col),
        PreviewBox::new(Vec3::new(lx - lw2, 0.0, -lz - lw2), Vec3::new(lx + lw2, leg_h, -lz + lw2), leg_col),
        PreviewBox::new(Vec3::new(-lx - lw2, 0.0, lz - lw2), Vec3::new(-lx + lw2, leg_h, lz + lw2), leg_col),
        PreviewBox::new(Vec3::new(lx - lw2, 0.0, lz - lw2), Vec3::new(lx + lw2, leg_h, lz + lw2), leg_col),
        // Body
        PreviewBox::new(
            Vec3::new(-bx, leg_h, -bz),
            Vec3::new(bx, leg_h + body_size.y, bz),
            body_col,
        ),
    ];

    let h_center = Vec3::new(head_offset.x, leg_h + head_offset.y, bz + head_offset.z);
    let hh = head_size * 0.5;
    boxes.push(PreviewBox::with_face(
        h_center - hh,
        h_center + hh,
        head_col,
        head_face,
    ));
    boxes
}

/// Builds a recognizable pure-Rust 3D voxel model and authentic Minecraft bounding box
/// `[width, height, depth]` (in blocks) for EVERY SINGLE entry in [`ENTITY_LIBRARY`].
pub fn preview_model_for_entry(entry: &EntityLibraryEntry) -> (Vec<PreviewBox>, [f32; 3]) {
    match entry.spawn_kind {
        // 1. All 9 Animated Actors (exact palette from studio-editor's rig_palette_for_skin)
        EntitySpawnKind::AnimatedActor(skin_id) => {
            let (_, pal) = rig_palette_for_skin(skin_id);
            let skin = rgb_f(pal.skin);
            let hair = rgb_f(pal.hair);
            let shirt = rgb_f(pal.shirt);
            let pants = rgb_f(pal.pants);
            let slim = matches!(skin_id, "alex" | "ari" | "noor" | "makena" | "efe");
            let eye_col = match skin_id {
                "steve" => rgb(64, 58, 148),
                "alex" => rgb(66, 128, 52),
                "efe" => rgb(138, 72, 198),
                "kai" => rgb(52, 82, 118),
                _ => rgb(48, 38, 32),
            };
            let mouth = match skin_id {
                "steve" => Some(rgb(96, 62, 42)),
                "zuri" | "sunny" => Some(scale_rgb(skin, 0.72)),
                _ => None,
            };
            let mut boxes = build_humanoid(
                skin,
                hair,
                shirt,
                pants,
                slim,
                false,
                FaceDetail::HumanoidEyes {
                    hair,
                    eye: eye_col,
                    mouth,
                },
            );
            // Distinct silhouette flair per actor
            match skin_id {
                "alex" => {
                    // Side ginger braid / ponytail
                    boxes.push(PreviewBox::new(
                        Vec3::new(-0.30, 1.34, -0.14),
                        Vec3::new(-0.20, 1.62, 0.04),
                        hair,
                    ));
                }
                "kai" => {
                    // Crimson shoulder cloak collar
                    boxes.push(PreviewBox::new(
                        Vec3::new(-0.30, 1.38, -0.16),
                        Vec3::new(0.30, 1.50, 0.16),
                        rgb(186, 46, 52),
                    ));
                }
                "sunny" => {
                    // Signature bionic silver left arm
                    boxes.push(PreviewBox::new(
                        Vec3::new(-0.50, 0.75, -0.13),
                        Vec3::new(-0.25, 1.15, 0.13),
                        rgb(166, 174, 184),
                    ));
                }
                "efe" => {
                    // Gold sash belt accent
                    boxes.push(PreviewBox::new(
                        Vec3::new(-0.27, 0.88, -0.14),
                        Vec3::new(0.27, 0.98, 0.14),
                        rgb(232, 194, 72),
                    ));
                }
                _ => {}
            }
            (boxes, [0.6, 1.8, 0.6])
        }

        // 2. All 8 Built-in 3D Models & Props (exact geometry from build_builtin_prop_model!)
        EntitySpawnKind::BuiltinProp(prop_kind) => {
            let model = build_builtin_prop_model(prop_kind);
            let (mut boxes, dims) = preview_model_for_custom_model(&model);
            if prop_kind == BuiltinPropKind::HazardBarrier {
                // Add crisp black hazard stripes onto the warning board box
                if let Some(board) = boxes.get_mut(4) {
                    board.face_detail = FaceDetail::HazardStripes;
                }
            }
            (boxes, dims)
        }

        // 3. All 68 Real Minecraft 26.3 Mobs, NPCs, Animals, Vehicles & Objects
        EntitySpawnKind::HorizonMob(mc_id) => preview_model_for_mc_id(mc_id),
    }
}

fn preview_model_for_mc_id(mc_id: &str) -> (Vec<PreviewBox>, [f32; 3]) {
    match mc_id {
        // --- HOSTILE MOBS (32) ---
        "minecraft:warden" => {
            let sculk_dark = rgb(16, 42, 54);
            let sculk_mid = rgb(24, 62, 76);
            let bone = rgb(176, 174, 152);
            let teal = rgb(44, 212, 224);
            let boxes = vec![
                // Heavy pillar legs
                PreviewBox::new(Vec3::new(-0.40, 0.0, -0.22), Vec3::new(-0.08, 0.92, 0.22), sculk_dark),
                PreviewBox::new(Vec3::new(0.08, 0.0, -0.22), Vec3::new(0.40, 0.92, 0.22), sculk_dark),
                // Broad juggernaut ribcage torso with glowing soul core
                PreviewBox::with_face(
                    Vec3::new(-0.56, 0.92, -0.34),
                    Vec3::new(0.56, 2.18, 0.34),
                    sculk_mid,
                    FaceDetail::WardenChest { core: teal, rib: bone },
                ),
                // Bone shoulder plates
                PreviewBox::new(Vec3::new(-0.62, 1.98, -0.36), Vec3::new(-0.34, 2.22, 0.36), bone),
                PreviewBox::new(Vec3::new(0.34, 1.98, -0.36), Vec3::new(0.62, 2.22, 0.36), bone),
                // Massive heavy arms
                PreviewBox::new(Vec3::new(-0.92, 0.68, -0.24), Vec3::new(-0.56, 2.10, 0.24), sculk_dark),
                PreviewBox::new(Vec3::new(0.56, 0.68, -0.24), Vec3::new(0.92, 2.10, 0.24), sculk_dark),
                PreviewBox::new(Vec3::new(-0.94, 0.66, -0.26), Vec3::new(-0.54, 0.96, 0.26), bone),
                PreviewBox::new(Vec3::new(0.54, 0.66, -0.26), Vec3::new(0.94, 0.96, 0.26), bone),
                // Wide horned acoustic head
                PreviewBox::with_face(
                    Vec3::new(-0.46, 2.18, -0.34),
                    Vec3::new(0.46, 2.86, 0.34),
                    sculk_dark,
                    FaceDetail::WardenHead { glow: teal },
                ),
                // Glowing teal acoustic sculk antlers/tendrils
                PreviewBox::new(Vec3::new(-0.78, 2.52, -0.06), Vec3::new(-0.46, 2.98, 0.08), teal),
                PreviewBox::new(Vec3::new(0.46, 2.52, -0.06), Vec3::new(0.78, 2.98, 0.08), teal),
                PreviewBox::new(Vec3::new(-0.88, 2.74, -0.05), Vec3::new(-0.74, 3.06, 0.07), teal),
                PreviewBox::new(Vec3::new(0.74, 2.74, -0.05), Vec3::new(0.88, 3.06, 0.07), teal),
            ];
            (boxes, [0.9, 2.9, 0.9])
        }
        "minecraft:zombie" => {
            let skin = rgb(98, 146, 74);
            let hair = rgb(62, 98, 48);
            let boxes = build_humanoid(
                skin,
                hair,
                rgb(46, 136, 148),
                rgb(54, 62, 128),
                false,
                true,
                FaceDetail::ZombieFace {
                    eye: rgb(22, 32, 20),
                    hair,
                },
            );
            (boxes, [0.6, 1.95, 0.6])
        }
        "minecraft:husk" => {
            let skin = rgb(164, 146, 102);
            let hair = rgb(118, 102, 68);
            let boxes = build_humanoid(
                skin,
                hair,
                rgb(186, 168, 124),
                rgb(122, 104, 72),
                false,
                true,
                FaceDetail::ZombieFace {
                    eye: rgb(32, 26, 18),
                    hair,
                },
            );
            (boxes, [0.6, 1.95, 0.6])
        }
        "minecraft:drowned" => {
            let skin = rgb(86, 158, 138);
            let hair = rgb(44, 96, 86);
            let cyan = rgb(104, 246, 232);
            let mut boxes = build_humanoid(
                skin,
                hair,
                rgb(64, 114, 104),
                rgb(48, 72, 74),
                false,
                true,
                FaceDetail::ZombieFace { eye: cyan, hair },
            );
            // Prismarine trident held in right hand
            boxes.push(PreviewBox::new(
                Vec3::new(0.32, 0.86, 0.48),
                Vec3::new(0.40, 2.08, 0.56),
                rgb(78, 182, 168),
            ));
            boxes.push(PreviewBox::new(
                Vec3::new(0.22, 1.98, 0.47),
                Vec3::new(0.50, 2.06, 0.57),
                rgb(78, 182, 168),
            ));
            boxes.push(PreviewBox::new(
                Vec3::new(0.22, 2.06, 0.48),
                Vec3::new(0.28, 2.26, 0.56),
                cyan,
            ));
            boxes.push(PreviewBox::new(
                Vec3::new(0.44, 2.06, 0.48),
                Vec3::new(0.50, 2.26, 0.56),
                cyan,
            ));
            (boxes, [0.6, 1.95, 0.6])
        }
        "minecraft:skeleton" => {
            (build_skeleton_archetype(rgb(208, 210, 214), None, 1.0, None, false), [0.6, 1.99, 0.6])
        }
        "minecraft:stray" => {
            let mut boxes = build_skeleton_archetype(
                rgb(176, 198, 208),
                Some(rgb(64, 92, 108)),
                1.0,
                Some(rgb(184, 244, 255)),
                false,
            );
            // Tattered icy hood cap
            boxes.push(PreviewBox::new(
                Vec3::new(-0.26, 1.84, -0.26),
                Vec3::new(0.26, 1.96, 0.26),
                rgb(78, 108, 124),
            ));
            (boxes, [0.6, 1.99, 0.6])
        }
        "minecraft:bogged" => {
            let mut boxes = build_skeleton_archetype(
                rgb(138, 152, 122),
                Some(rgb(84, 106, 62)),
                1.0,
                Some(rgb(168, 224, 104)),
                false,
            );
            // Red & brown swamp mushrooms sprouting on skull
            boxes.push(PreviewBox::new(Vec3::new(-0.14, 1.92, -0.06), Vec3::new(-0.06, 2.06, 0.02), rgb(214, 206, 184)));
            boxes.push(PreviewBox::new(Vec3::new(-0.22, 2.04, -0.14), Vec3::new(0.02, 2.16, 0.10), rgb(198, 52, 48)));
            boxes.push(PreviewBox::new(Vec3::new(0.08, 1.92, -0.12), Vec3::new(0.18, 2.04, -0.02), rgb(138, 96, 64)));
            (boxes, [0.6, 1.99, 0.6])
        }
        "minecraft:wither_skeleton" => {
            (build_skeleton_archetype(rgb(56, 58, 64), None, 1.22, None, true), [0.7, 2.4, 0.7])
        }
        "minecraft:creeper" => {
            let green = rgb(86, 178, 66);
            let dark_green = rgb(62, 134, 48);
            let foot = rgb(52, 114, 40);
            let boxes = vec![
                // 4 stubby creeper feet (front pair + back pair)
                PreviewBox::new(Vec3::new(-0.24, 0.0, 0.12), Vec3::new(-0.02, 0.38, 0.34), foot),
                PreviewBox::new(Vec3::new(0.02, 0.0, 0.12), Vec3::new(0.24, 0.38, 0.34), foot),
                PreviewBox::new(Vec3::new(-0.24, 0.0, -0.34), Vec3::new(-0.02, 0.38, -0.12), foot),
                PreviewBox::new(Vec3::new(0.02, 0.0, -0.34), Vec3::new(0.24, 0.38, -0.12), foot),
                // Tall slender torso
                PreviewBox::new(Vec3::new(-0.24, 0.38, -0.14), Vec3::new(0.24, 1.18, 0.14), green),
                PreviewBox::new(Vec3::new(-0.25, 0.56, -0.15), Vec3::new(0.25, 0.74, 0.15), dark_green),
                // Iconic square Creeper head with pixel-art Creeper face
                PreviewBox::with_face(
                    Vec3::new(-0.26, 1.18, -0.26),
                    Vec3::new(0.26, 1.70, 0.26),
                    green,
                    FaceDetail::CreeperFace,
                ),
            ];
            (boxes, [0.6, 1.7, 0.6])
        }
        "minecraft:spider" | "minecraft:cave_spider" => {
            let is_cave = mc_id == "minecraft:cave_spider";
            let sc = if is_cave { 0.65 } else { 1.0 };
            let body_col = if is_cave { rgb(34, 86, 98) } else { rgb(52, 46, 54) };
            let leg_col = if is_cave { rgb(26, 64, 74) } else { rgb(38, 34, 40) };
            let mut boxes = vec![
                // Thorax + larger abdomen
                PreviewBox::new(Vec3::new(-0.22, 0.22, -0.05) * sc, Vec3::new(0.22, 0.56, 0.34) * sc, body_col),
                PreviewBox::new(Vec3::new(-0.34, 0.20, -0.74) * sc, Vec3::new(0.34, 0.68, -0.04) * sc, scale_rgb(body_col, 0.9)),
                // Head with 6 glowing crimson eyes
                PreviewBox::with_face(
                    Vec3::new(-0.26, 0.20, 0.32) * sc,
                    Vec3::new(0.26, 0.62, 0.74) * sc,
                    body_col,
                    FaceDetail::SpiderEyes { eye: rgb(232, 38, 46) },
                ),
            ];
            // 8 splayed angled spider legs
            for (i, &z_off) in [-0.22f32, -0.04, 0.14, 0.30].iter().enumerate() {
                let yaw = (i as f32 - 1.5) * 18.0;
                boxes.push(PreviewBox::rotated(
                    Vec3::new(-0.56, 0.22, z_off) * sc,
                    Vec3::new(0.72, 0.10, 0.10) * sc,
                    Vec3::new(0.0, yaw, 26.0),
                    leg_col,
                    FaceDetail::None,
                ));
                boxes.push(PreviewBox::rotated(
                    Vec3::new(0.56, 0.22, z_off) * sc,
                    Vec3::new(0.72, 0.10, 0.10) * sc,
                    Vec3::new(0.0, -yaw, -26.0),
                    leg_col,
                    FaceDetail::None,
                ));
            }
            let dims = if is_cave { [0.7, 0.5, 0.7] } else { [1.4, 0.9, 1.4] };
            (boxes, dims)
        }
        "minecraft:enderman" => {
            let dark = rgb(24, 22, 30);
            let trim = rgb(36, 32, 44);
            let boxes = vec![
                // Extra-long slender legs
                PreviewBox::new(Vec3::new(-0.18, 0.0, -0.07), Vec3::new(-0.06, 1.64, 0.07), dark),
                PreviewBox::new(Vec3::new(0.06, 0.0, -0.07), Vec3::new(0.18, 1.64, 0.07), dark),
                // Compact dark torso
                PreviewBox::new(Vec3::new(-0.24, 1.64, -0.12), Vec3::new(0.24, 2.38, 0.12), trim),
                // Extra-long hanging thin arms
                PreviewBox::new(Vec3::new(-0.36, 0.86, -0.06), Vec3::new(-0.24, 2.34, 0.06), dark),
                PreviewBox::new(Vec3::new(0.24, 0.86, -0.06), Vec3::new(0.36, 2.34, 0.06), dark),
                // Obsidian head with glowing bright violet eyes
                PreviewBox::with_face(
                    Vec3::new(-0.25, 2.38, -0.25),
                    Vec3::new(0.25, 2.88, 0.25),
                    dark,
                    FaceDetail::EndermanEyes { glow: rgb(216, 98, 255) },
                ),
            ];
            (boxes, [0.6, 2.9, 0.6])
        }
        "minecraft:blaze" => {
            let gold = rgb(246, 186, 46);
            let amber = rgb(224, 122, 28);
            let smoke = rgb(62, 54, 52);
            let mut boxes = vec![
                // Central smoky core
                PreviewBox::new(Vec3::new(-0.14, 0.22, -0.14), Vec3::new(0.14, 1.24, 0.14), smoke),
                // Golden head with glowing eyes
                PreviewBox::with_face(
                    Vec3::new(-0.25, 1.26, -0.25),
                    Vec3::new(0.25, 1.76, 0.25),
                    gold,
                    FaceDetail::BlazeEyes,
                ),
            ];
            // 8 floating orbiting golden blaze rods (upper ring + lower ring)
            for &(x, y, z, c) in &[
                (0.42f32, 0.92f32, 0.34f32, gold),
                (-0.42, 0.98, 0.34, gold),
                (0.42, 0.86, -0.34, amber),
                (-0.42, 0.94, -0.34, amber),
                (0.28, 0.24, 0.28, amber),
                (-0.28, 0.32, 0.28, gold),
                (0.28, 0.28, -0.28, gold),
                (-0.28, 0.22, -0.28, amber),
            ] {
                boxes.push(PreviewBox::from_center_size(
                    Vec3::new(x, y, z),
                    Vec3::new(0.11, 0.56, 0.11),
                    c,
                ));
            }
            (boxes, [0.6, 1.8, 0.6])
        }
        "minecraft:witch" => {
            let mut boxes = build_villager_archetype(
                rgb(188, 152, 134),
                rgb(76, 42, 102),
                rgb(54, 122, 68),
                rgb(112, 56, 146),
                rgb(44, 34, 48),
                true,
            );
            // Green nose wart
            boxes.push(PreviewBox::new(Vec3::new(-0.04, 1.46, 0.36), Vec3::new(0.04, 1.52, 0.41), rgb(86, 144, 62)));
            // Tall tiered crooked black witch hat + emerald hatband
            let hat = rgb(36, 32, 42);
            boxes.push(PreviewBox::new(Vec3::new(-0.36, 1.98, -0.36), Vec3::new(0.36, 2.08, 0.36), hat));
            boxes.push(PreviewBox::new(Vec3::new(-0.26, 2.08, -0.26), Vec3::new(0.26, 2.18, 0.26), rgb(64, 148, 72)));
            boxes.push(PreviewBox::new(Vec3::new(-0.22, 2.18, -0.22), Vec3::new(0.22, 2.40, 0.22), hat));
            boxes.push(PreviewBox::new(Vec3::new(-0.14, 2.40, -0.18), Vec3::new(0.14, 2.58, 0.12), hat));
            boxes.push(PreviewBox::new(Vec3::new(-0.07, 2.58, -0.16), Vec3::new(0.07, 2.70, 0.02), hat));
            (boxes, [0.6, 1.95, 0.6])
        }
        "minecraft:pillager" => {
            let mut boxes = build_villager_archetype(
                rgb(148, 156, 158),
                rgb(94, 46, 48),
                rgb(66, 56, 52),
                rgb(46, 98, 78),
                rgb(44, 46, 50),
                false,
            );
            // Crossbow held in front
            boxes.push(PreviewBox::new(Vec3::new(-0.26, 1.06, 0.24), Vec3::new(0.26, 1.14, 0.32), rgb(118, 86, 54)));
            boxes.push(PreviewBox::new(Vec3::new(-0.05, 1.05, 0.14), Vec3::new(0.05, 1.15, 0.48), rgb(96, 68, 42)));
            boxes.push(PreviewBox::new(Vec3::new(-0.03, 1.14, 0.26), Vec3::new(0.03, 1.18, 0.54), rgb(176, 184, 192)));
            (boxes, [0.6, 1.95, 0.6])
        }
        "minecraft:vindicator" => {
            let mut boxes = build_villager_archetype(
                rgb(148, 156, 158),
                rgb(58, 74, 88),
                rgb(86, 108, 118),
                rgb(46, 122, 134),
                rgb(38, 40, 46),
                false,
            );
            // Iron battle axe in right hand
            boxes.push(PreviewBox::new(Vec3::new(0.32, 0.88, 0.14), Vec3::new(0.40, 1.56, 0.22), rgb(118, 84, 50)));
            boxes.push(PreviewBox::new(Vec3::new(0.30, 1.32, 0.20), Vec3::new(0.42, 1.58, 0.42), rgb(192, 200, 210)));
            (boxes, [0.6, 1.95, 0.6])
        }
        "minecraft:evoker" => {
            let mut boxes = build_villager_archetype(
                rgb(148, 156, 158),
                rgb(42, 42, 48),
                rgb(218, 178, 62),
                rgb(64, 154, 106),
                rgb(38, 40, 44),
                false,
            );
            // Raised spellcasting sleeves + gold trim
            boxes.push(PreviewBox::new(Vec3::new(-0.46, 1.32, 0.04), Vec3::new(-0.26, 1.76, 0.24), rgb(42, 42, 48)));
            boxes.push(PreviewBox::new(Vec3::new(0.26, 1.32, 0.04), Vec3::new(0.46, 1.76, 0.24), rgb(42, 42, 48)));
            boxes.push(PreviewBox::new(Vec3::new(-0.47, 1.68, 0.03), Vec3::new(-0.25, 1.78, 0.25), rgb(232, 194, 72)));
            boxes.push(PreviewBox::new(Vec3::new(0.25, 1.68, 0.03), Vec3::new(0.47, 1.78, 0.25), rgb(232, 194, 72)));
            (boxes, [0.6, 1.95, 0.6])
        }
        "minecraft:ravager" => {
            let hide = rgb(94, 96, 104);
            let armor = rgb(58, 60, 68);
            let horn = rgb(212, 204, 184);
            let boxes = vec![
                // Thick armored legs
                PreviewBox::new(Vec3::new(-0.78, 0.0, -0.72), Vec3::new(-0.34, 0.92, -0.28), hide),
                PreviewBox::new(Vec3::new(0.34, 0.0, -0.72), Vec3::new(0.78, 0.92, -0.28), hide),
                PreviewBox::new(Vec3::new(-0.78, 0.0, 0.26), Vec3::new(-0.34, 0.96, 0.72), hide),
                PreviewBox::new(Vec3::new(0.34, 0.0, 0.26), Vec3::new(0.78, 0.96, 0.72), hide),
                // Massive armored body & saddle plates
                PreviewBox::new(Vec3::new(-0.72, 0.86, -0.82), Vec3::new(0.72, 1.88, 0.72), hide),
                PreviewBox::new(Vec3::new(-0.76, 1.48, -0.44), Vec3::new(0.76, 1.96, 0.56), armor),
                // Heavy bull head + villager nose + curved ivory horns
                PreviewBox::with_face(
                    Vec3::new(-0.48, 0.92, 0.72),
                    Vec3::new(0.48, 1.84, 1.44),
                    hide,
                    FaceDetail::VillagerFace { eye: rgb(62, 168, 134), brow: rgb(36, 38, 44) },
                ),
                PreviewBox::new(Vec3::new(-0.12, 0.86, 1.42), Vec3::new(0.12, 1.24, 1.62), scale_rgb(hide, 0.88)),
                PreviewBox::rotated(Vec3::new(-0.58, 1.82, 1.18), Vec3::new(0.18, 0.58, 0.18), Vec3::new(28.0, 0.0, 22.0), horn, FaceDetail::None),
                PreviewBox::rotated(Vec3::new(0.58, 1.82, 1.18), Vec3::new(0.18, 0.58, 0.18), Vec3::new(28.0, 0.0, -22.0), horn, FaceDetail::None),
            ];
            (boxes, [1.95, 2.2, 1.95])
        }
        "minecraft:piglin" | "minecraft:piglin_brute" => {
            let is_brute = mc_id == "minecraft:piglin_brute";
            let skin = rgb(216, 152, 128);
            let shirt = if is_brute { rgb(56, 44, 42) } else { rgb(124, 78, 52) };
            let pants = rgb(72, 48, 38);
            let gold = rgb(242, 198, 58);
            let mut boxes = build_humanoid(
                skin,
                scale_rgb(skin, 0.86),
                shirt,
                pants,
                false,
                false,
                FaceDetail::SimpleEyes {
                    eye: rgb(236, 236, 240),
                    pupil: Some(rgb(28, 24, 24)),
                    mouth: None,
                },
            );
            // Pig snout + white tusks
            boxes.push(PreviewBox::with_face(
                Vec3::new(-0.14, 1.54, 0.24),
                Vec3::new(0.14, 1.72, 0.34),
                scale_rgb(skin, 1.06),
                FaceDetail::PigSnout { nostril: rgb(96, 52, 44) },
            ));
            boxes.push(PreviewBox::new(Vec3::new(-0.18, 1.54, 0.26), Vec3::new(-0.12, 1.66, 0.34), rgb(240, 236, 224)));
            boxes.push(PreviewBox::new(Vec3::new(0.12, 1.54, 0.26), Vec3::new(0.18, 1.66, 0.34), rgb(240, 236, 224)));
            // Floppy angled piglin ears
            boxes.push(PreviewBox::rotated(Vec3::new(-0.30, 1.72, 0.0), Vec3::new(0.08, 0.28, 0.22), Vec3::new(0.0, 0.0, 28.0), skin, FaceDetail::None));
            boxes.push(PreviewBox::rotated(Vec3::new(0.30, 1.72, 0.0), Vec3::new(0.08, 0.28, 0.22), Vec3::new(0.0, 0.0, -28.0), skin, FaceDetail::None));
            // Gold belt buckle / brute pauldron + golden axe
            boxes.push(PreviewBox::new(Vec3::new(-0.10, 0.80, 0.11), Vec3::new(0.10, 0.92, 0.16), gold));
            if is_brute {
                boxes.push(PreviewBox::new(Vec3::new(-0.54, 1.24, -0.15), Vec3::new(-0.24, 1.52, 0.15), gold));
                boxes.push(PreviewBox::new(Vec3::new(0.34, 0.82, 0.12), Vec3::new(0.42, 1.48, 0.20), rgb(118, 82, 48)));
                boxes.push(PreviewBox::new(Vec3::new(0.32, 1.24, 0.18), Vec3::new(0.44, 1.52, 0.40), gold));
            }
            (boxes, [0.6, 1.95, 0.6])
        }
        "minecraft:hoglin" | "minecraft:zoglin" => {
            let is_zog = mc_id == "minecraft:zoglin";
            let body = if is_zog { rgb(146, 122, 118) } else { rgb(184, 108, 86) };
            let patch = if is_zog { rgb(98, 134, 82) } else { rgb(146, 78, 60) };
            let mane = rgb(232, 224, 212);
            let mut boxes = build_quadruped(
                Vec3::new(0.92, 0.72, 1.22),
                0.44,
                0.24,
                body,
                scale_rgb(body, 0.78),
                Vec3::new(0.84, 0.56, 0.58),
                Vec3::new(0.0, 0.34, 0.24),
                body,
                FaceDetail::SimpleEyes { eye: rgb(242, 240, 234), pupil: Some(rgb(28, 22, 22)), mouth: None },
            );
            // Dorsal white-bristle mane & curved ivory tusks
            boxes.push(PreviewBox::new(Vec3::new(-0.10, 1.14, -0.44), Vec3::new(0.10, 1.38, 0.68), mane));
            boxes.push(PreviewBox::new(Vec3::new(-0.48, 0.72, -0.32), Vec3::new(0.48, 1.04, 0.28), patch));
            boxes.push(PreviewBox::new(Vec3::new(-0.50, 0.64, 0.96), Vec3::new(-0.36, 1.08, 1.12), rgb(240, 234, 216)));
            boxes.push(PreviewBox::new(Vec3::new(0.36, 0.64, 0.96), Vec3::new(0.50, 1.08, 1.12), rgb(240, 234, 216)));
            (boxes, [1.4, 1.4, 1.4])
        }
        "minecraft:ghast" | "minecraft:happy_ghast" => {
            let happy = mc_id == "minecraft:happy_ghast";
            let body = if happy { rgb(232, 242, 248) } else { rgb(236, 238, 242) };
            let tent = scale_rgb(body, 0.90);
            let mut boxes = vec![PreviewBox::with_face(
                Vec3::new(-0.90, 0.72, -0.90),
                Vec3::new(0.90, 2.52, 0.90),
                body,
                FaceDetail::GhastFace { happy },
            )];
            // 9 dangling tentacles under cube
            for ix in -1..=1 {
                for iz in -1..=1 {
                    let h = if (ix + iz) % 2 == 0 { 0.72 } else { 0.56 };
                    let cx = ix as f32 * 0.52;
                    let cz = iz as f32 * 0.52;
                    boxes.push(PreviewBox::new(
                        Vec3::new(cx - 0.10, 0.72 - h, cz - 0.10),
                        Vec3::new(cx + 0.10, 0.72, cz + 0.10),
                        tent,
                    ));
                }
            }
            if happy {
                // Friendly sky-mount aviator harness & blue goggles headband
                boxes.push(PreviewBox::new(Vec3::new(-0.94, 2.02, -0.94), Vec3::new(0.94, 2.26, 0.94), rgb(72, 152, 216)));
                boxes.push(PreviewBox::new(Vec3::new(-0.64, 2.50, -0.64), Vec3::new(0.64, 2.62, 0.64), rgb(186, 68, 62)));
            }
            (boxes, [4.0, 4.0, 4.0])
        }
        "minecraft:slime" => {
            let outer = Color32::from_rgba_unmultiplied(126, 216, 102, 215);
            let core = rgb(88, 168, 68);
            let boxes = vec![
                PreviewBox::new(Vec3::new(-0.40, 0.16, -0.40), Vec3::new(0.40, 0.96, 0.40), core),
                PreviewBox::with_face(
                    Vec3::new(-0.56, 0.0, -0.56),
                    Vec3::new(0.56, 1.12, 0.56),
                    outer,
                    FaceDetail::SlimeFace { dark: rgb(32, 68, 28) },
                ),
            ];
            (boxes, [2.04, 2.04, 2.04])
        }
        "minecraft:magma_cube" => {
            let crust = rgb(52, 24, 24);
            let lava = rgb(246, 128, 32);
            let boxes = vec![
                // Glowing magma core
                PreviewBox::new(Vec3::new(-0.38, 0.12, -0.38), Vec3::new(0.38, 0.98, 0.38), lava),
                // Stacked split charcoal slices
                PreviewBox::new(Vec3::new(-0.54, 0.0, -0.54), Vec3::new(0.54, 0.24, 0.54), crust),
                PreviewBox::new(Vec3::new(-0.54, 0.32, -0.54), Vec3::new(0.54, 0.54, 0.54), crust),
                PreviewBox::with_face(
                    Vec3::new(-0.54, 0.62, -0.54),
                    Vec3::new(0.54, 1.12, 0.54),
                    crust,
                    FaceDetail::MagmaFace,
                ),
            ];
            (boxes, [2.04, 2.04, 2.04])
        }
        "minecraft:phantom" => {
            let navy = rgb(62, 86, 148);
            let bone = rgb(192, 198, 206);
            let wing = rgb(48, 68, 122);
            let boxes = vec![
                // Central body + skeletal head with bright emerald eyes
                PreviewBox::new(Vec3::new(-0.22, 0.36, -0.36), Vec3::new(0.22, 0.54, 0.28), navy),
                PreviewBox::with_face(
                    Vec3::new(-0.24, 0.32, 0.28),
                    Vec3::new(0.24, 0.52, 0.58),
                    bone,
                    FaceDetail::SimpleEyes { eye: rgb(82, 248, 122), pupil: None, mouth: None },
                ),
                // Swept manta wings
                PreviewBox::rotated(Vec3::new(-0.62, 0.48, 0.02), Vec3::new(0.76, 0.08, 0.52), Vec3::new(0.0, 0.0, -14.0), wing, FaceDetail::None),
                PreviewBox::rotated(Vec3::new(0.62, 0.48, 0.02), Vec3::new(0.76, 0.08, 0.52), Vec3::new(0.0, 0.0, 14.0), wing, FaceDetail::None),
                // Segmented trailing tail
                PreviewBox::new(Vec3::new(-0.12, 0.38, -0.78), Vec3::new(0.12, 0.50, -0.36), wing),
                PreviewBox::new(Vec3::new(-0.07, 0.36, -1.14), Vec3::new(0.07, 0.46, -0.78), bone),
            ];
            (boxes, [0.9, 0.5, 0.9])
        }
        "minecraft:breeze" => {
            let lav = rgb(156, 144, 214);
            let wind = rgb(198, 224, 246);
            let brow = rgb(98, 86, 152);
            let boxes = vec![
                // Swirling wind-vortex rings underneath
                PreviewBox::new(Vec3::new(-0.22, 0.06, -0.22), Vec3::new(0.22, 0.24, 0.22), wind),
                PreviewBox::new(Vec3::new(-0.36, 0.32, -0.36), Vec3::new(0.36, 0.56, 0.36), scale_rgb(wind, 0.92)),
                PreviewBox::new(Vec3::new(-0.44, 0.66, -0.44), Vec3::new(0.44, 0.94, 0.44), wind),
                // Central floating rod
                PreviewBox::new(Vec3::new(-0.12, 0.24, -0.12), Vec3::new(0.12, 1.20, 0.12), brow),
                // Fierce lavender head + dramatic thick wind-brows
                PreviewBox::with_face(
                    Vec3::new(-0.26, 1.18, -0.26),
                    Vec3::new(0.26, 1.70, 0.26),
                    lav,
                    FaceDetail::VillagerFace { eye: rgb(252, 232, 134), brow },
                ),
                PreviewBox::new(Vec3::new(-0.34, 1.54, -0.28), Vec3::new(0.34, 1.66, 0.30), brow),
            ];
            (boxes, [0.6, 1.77, 0.6])
        }
        "minecraft:shulker" => {
            let shell = rgb(152, 102, 168);
            let inner = rgb(232, 222, 178);
            let boxes = vec![
                // Bottom armored half-shell
                PreviewBox::new(Vec3::new(-0.48, 0.0, -0.48), Vec3::new(0.48, 0.34, 0.48), scale_rgb(shell, 0.88)),
                // Inner peeking head
                PreviewBox::with_face(
                    Vec3::new(-0.24, 0.30, -0.24),
                    Vec3::new(0.24, 0.74, 0.24),
                    inner,
                    FaceDetail::SimpleEyes { eye: rgb(32, 26, 36), pupil: None, mouth: None },
                ),
                // Slightly raised rotated top lid
                PreviewBox::rotated(
                    Vec3::new(0.0, 0.84, 0.0),
                    Vec3::new(0.96, 0.42, 0.96),
                    Vec3::new(0.0, 22.0, 0.0),
                    shell,
                    FaceDetail::None,
                ),
            ];
            (boxes, [1.0, 1.0, 1.0])
        }
        "minecraft:guardian" | "minecraft:elder_guardian" => {
            let elder = mc_id == "minecraft:elder_guardian";
            let body = if elder { rgb(184, 188, 194) } else { rgb(78, 152, 146) };
            let spine = if elder { rgb(104, 108, 148) } else { rgb(224, 136, 74) };
            let iris = if elder { rgb(196, 78, 92) } else { rgb(226, 86, 56) };
            let mut boxes = vec![
                // Main prismarine cube with big central cyclops eye
                PreviewBox::with_face(
                    Vec3::new(-0.46, 0.24, -0.46),
                    Vec3::new(0.46, 1.16, 0.46),
                    body,
                    FaceDetail::GuardianEye { sclera: rgb(238, 236, 224), iris },
                ),
                // Segmented swishing tail fin
                PreviewBox::new(Vec3::new(-0.18, 0.52, -0.84), Vec3::new(0.18, 0.88, -0.46), scale_rgb(body, 0.9)),
                PreviewBox::new(Vec3::new(-0.12, 0.58, -1.16), Vec3::new(0.12, 0.82, -0.84), scale_rgb(body, 0.85)),
                PreviewBox::new(Vec3::new(-0.04, 0.44, -1.52), Vec3::new(0.04, 0.96, -1.14), spine),
            ];
            // 8 corner spikes
            for sx in [-1.0f32, 1.0] {
                for sy in [-1.0f32, 1.0] {
                    boxes.push(PreviewBox::from_center_size(
                        Vec3::new(sx * 0.54, 0.70 + sy * 0.48, 0.0),
                        Vec3::new(0.24, 0.14, 0.14),
                        spine,
                    ));
                    boxes.push(PreviewBox::from_center_size(
                        Vec3::new(0.0, 0.70 + sy * 0.48, sx * 0.54),
                        Vec3::new(0.14, 0.14, 0.24),
                        spine,
                    ));
                }
            }
            let dims = if elder { [2.0, 2.0, 2.0] } else { [0.85, 0.85, 0.85] };
            (boxes, dims)
        }
        "minecraft:wither" => {
            let dark = rgb(44, 46, 52);
            let rib = rgb(72, 76, 84);
            let eye = Some(rgb(208, 224, 242));
            let boxes = vec![
                // Curved floating skeletal spine + 3 rib bars
                PreviewBox::new(Vec3::new(-0.14, 0.30, -0.22), Vec3::new(0.14, 0.78, 0.02), dark),
                PreviewBox::new(Vec3::new(-0.16, 0.74, -0.14), Vec3::new(0.16, 1.88, 0.14), dark),
                PreviewBox::new(Vec3::new(-0.36, 1.00, -0.16), Vec3::new(0.36, 1.12, 0.16), rib),
                PreviewBox::new(Vec3::new(-0.42, 1.26, -0.16), Vec3::new(0.42, 1.38, 0.16), rib),
                PreviewBox::new(Vec3::new(-0.46, 1.52, -0.16), Vec3::new(0.46, 1.64, 0.16), rib),
                // Wide shoulder crossbar
                PreviewBox::new(Vec3::new(-0.92, 1.82, -0.16), Vec3::new(0.92, 2.04, 0.16), dark),
                // 3 Wither Skulls (center large + left/right)
                PreviewBox::with_face(
                    Vec3::new(-0.28, 2.04, -0.26),
                    Vec3::new(0.28, 2.58, 0.28),
                    dark,
                    FaceDetail::SkeletonFace { dark: rgb(18, 18, 22), glow: eye },
                ),
                PreviewBox::with_face(
                    Vec3::new(-0.96, 1.98, -0.22),
                    Vec3::new(-0.48, 2.44, 0.24),
                    dark,
                    FaceDetail::SkeletonFace { dark: rgb(18, 18, 22), glow: eye },
                ),
                PreviewBox::with_face(
                    Vec3::new(0.48, 1.98, -0.22),
                    Vec3::new(0.96, 2.44, 0.24),
                    dark,
                    FaceDetail::SkeletonFace { dark: rgb(18, 18, 22), glow: eye },
                ),
            ];
            (boxes, [0.9, 3.5, 0.9])
        }
        "minecraft:ender_dragon" => {
            let scale_dark = rgb(28, 26, 36);
            let wing_mem = rgb(44, 38, 54);
            let spine = rgb(146, 146, 158);
            let boxes = vec![
                // Dragon torso + dorsal ridge spines
                PreviewBox::new(Vec3::new(-0.44, 0.56, -0.82), Vec3::new(0.44, 1.24, 0.72), scale_dark),
                PreviewBox::new(Vec3::new(-0.08, 1.24, -0.62), Vec3::new(0.08, 1.44, 0.52), spine),
                // Articulated neck + horned dragon head + snout
                PreviewBox::new(Vec3::new(-0.22, 0.84, 0.70), Vec3::new(0.22, 1.22, 1.38), scale_dark),
                PreviewBox::with_face(
                    Vec3::new(-0.30, 0.82, 1.36),
                    Vec3::new(0.30, 1.32, 1.92),
                    scale_dark,
                    FaceDetail::EndermanEyes { glow: rgb(224, 88, 248) },
                ),
                PreviewBox::new(Vec3::new(-0.20, 0.84, 1.90), Vec3::new(0.20, 1.12, 2.34), scale_rgb(scale_dark, 1.15)),
                PreviewBox::new(Vec3::new(-0.24, 1.32, 1.48), Vec3::new(-0.14, 1.54, 1.66), spine),
                PreviewBox::new(Vec3::new(0.14, 1.32, 1.48), Vec3::new(0.24, 1.54, 1.66), spine),
                // Colossal outstretched wings (bone spar + dark membrane)
                PreviewBox::rotated(Vec3::new(-1.34, 1.18, 0.16), Vec3::new(1.88, 0.12, 0.20), Vec3::new(0.0, -10.0, -14.0), spine, FaceDetail::None),
                PreviewBox::rotated(Vec3::new(1.34, 1.18, 0.16), Vec3::new(1.88, 0.12, 0.20), Vec3::new(0.0, 10.0, 14.0), spine, FaceDetail::None),
                PreviewBox::rotated(Vec3::new(-1.32, 1.10, -0.26), Vec3::new(1.82, 0.06, 0.92), Vec3::new(0.0, -10.0, -14.0), wing_mem, FaceDetail::None),
                PreviewBox::rotated(Vec3::new(1.32, 1.10, -0.26), Vec3::new(1.82, 0.06, 0.92), Vec3::new(0.0, 10.0, 14.0), wing_mem, FaceDetail::None),
                // Hanging claws + long segmented tail
                PreviewBox::new(Vec3::new(-0.42, 0.10, 0.20), Vec3::new(-0.20, 0.58, 0.44), scale_dark),
                PreviewBox::new(Vec3::new(0.20, 0.10, 0.20), Vec3::new(0.42, 0.58, 0.44), scale_dark),
                PreviewBox::new(Vec3::new(-0.22, 0.74, -1.58), Vec3::new(0.22, 1.08, -0.82), scale_dark),
                PreviewBox::new(Vec3::new(-0.14, 0.78, -2.26), Vec3::new(0.14, 1.00, -1.58), scale_dark),
                PreviewBox::new(Vec3::new(-0.06, 1.02, -2.14), Vec3::new(0.06, 1.18, -0.92), spine),
            ];
            (boxes, [16.0, 8.0, 16.0])
        }

        // --- NPCS & VILLAGERS (6) ---
        "minecraft:villager" => (
            build_villager_archetype(
                rgb(198, 152, 122),
                rgb(138, 92, 58),
                rgb(94, 62, 40),
                rgb(64, 156, 74),
                rgb(86, 56, 38),
                true,
            ),
            [0.6, 1.95, 0.6],
        ),
        "minecraft:wandering_trader" => {
            let mut boxes = build_villager_archetype(
                rgb(198, 152, 122),
                rgb(46, 94, 168),
                rgb(232, 194, 72),
                rgb(64, 156, 74),
                rgb(86, 56, 38),
                true,
            );
            // Blue hood with golden trim over head
            boxes.push(PreviewBox::new(Vec3::new(-0.28, 1.88, -0.28), Vec3::new(0.28, 2.08, 0.28), rgb(46, 94, 168)));
            boxes.push(PreviewBox::new(Vec3::new(-0.29, 1.84, -0.29), Vec3::new(0.29, 1.92, 0.29), rgb(232, 194, 72)));
            (boxes, [0.6, 1.95, 0.6])
        }
        "minecraft:iron_golem" => {
            let iron = rgb(212, 206, 198);
            let iron_dark = rgb(166, 158, 148);
            let vine = rgb(78, 146, 62);
            let boxes = vec![
                // Thick iron pillar legs
                PreviewBox::new(Vec3::new(-0.42, 0.0, -0.18), Vec3::new(-0.08, 1.00, 0.18), iron_dark),
                PreviewBox::new(Vec3::new(0.08, 0.0, -0.18), Vec3::new(0.42, 1.00, 0.18), iron_dark),
                // Narrow waist + massive broad iron chest
                PreviewBox::new(Vec3::new(-0.36, 1.00, -0.22), Vec3::new(0.36, 1.34, 0.22), iron_dark),
                PreviewBox::new(Vec3::new(-0.62, 1.34, -0.34), Vec3::new(0.62, 2.24, 0.34), iron),
                // Green moss vine patch across shoulder
                PreviewBox::new(Vec3::new(-0.64, 1.66, -0.36), Vec3::new(-0.12, 2.26, 0.36), vine),
                // Huge long overhanging arms
                PreviewBox::new(Vec3::new(-0.94, 0.42, -0.20), Vec3::new(-0.62, 2.20, 0.20), iron),
                PreviewBox::new(Vec3::new(0.62, 0.42, -0.20), Vec3::new(0.94, 2.20, 0.20), iron),
                // Tall iron head + iron nose + glowing crimson-amber eyes
                PreviewBox::with_face(
                    Vec3::new(-0.28, 2.24, -0.26),
                    Vec3::new(0.28, 2.86, 0.26),
                    iron,
                    FaceDetail::VillagerFace { eye: rgb(224, 68, 56), brow: rgb(118, 112, 106) },
                ),
                PreviewBox::new(Vec3::new(-0.08, 2.18, 0.25), Vec3::new(0.08, 2.46, 0.38), iron_dark),
            ];
            (boxes, [1.4, 2.7, 1.4])
        }
        "minecraft:snow_golem" => {
            let snow = rgb(236, 246, 252);
            let stick = rgb(112, 78, 46);
            let pumpkin = rgb(228, 128, 36);
            let boxes = vec![
                // Lower snow body
                PreviewBox::new(Vec3::new(-0.38, 0.0, -0.38), Vec3::new(0.38, 0.72, 0.38), snow),
                // Upper snow chest
                PreviewBox::new(Vec3::new(-0.30, 0.72, -0.30), Vec3::new(0.30, 1.32, 0.30), snow),
                // Stick twig arms
                PreviewBox::rotated(Vec3::new(-0.56, 1.12, 0.0), Vec3::new(0.60, 0.08, 0.08), Vec3::new(0.0, 0.0, 22.0), stick, FaceDetail::None),
                PreviewBox::rotated(Vec3::new(0.56, 1.12, 0.0), Vec3::new(0.60, 0.08, 0.08), Vec3::new(0.0, 0.0, -22.0), stick, FaceDetail::None),
                // Carved orange pumpkin head + stem
                PreviewBox::with_face(
                    Vec3::new(-0.32, 1.32, -0.32),
                    Vec3::new(0.32, 1.94, 0.32),
                    pumpkin,
                    FaceDetail::SnowGolemFace,
                ),
                PreviewBox::new(Vec3::new(-0.06, 1.94, -0.06), Vec3::new(0.06, 2.06, 0.06), rgb(78, 116, 48)),
            ];
            (boxes, [0.7, 1.9, 0.7])
        }
        "minecraft:allay" => {
            let cyan = rgb(98, 224, 246);
            let wing = Color32::from_rgba_unmultiplied(178, 246, 255, 200);
            let boxes = vec![
                // Floating fairy body & arms
                PreviewBox::new(Vec3::new(-0.14, 0.24, -0.10), Vec3::new(0.14, 0.62, 0.10), scale_rgb(cyan, 0.88)),
                PreviewBox::new(Vec3::new(-0.26, 0.34, -0.07), Vec3::new(-0.14, 0.60, 0.14), cyan),
                PreviewBox::new(Vec3::new(0.14, 0.34, -0.07), Vec3::new(0.26, 0.60, 0.14), cyan),
                // Glowing cyan head with luminous white eyes
                PreviewBox::with_face(
                    Vec3::new(-0.22, 0.62, -0.22),
                    Vec3::new(0.22, 1.04, 0.22),
                    cyan,
                    FaceDetail::SimpleEyes { eye: rgb(246, 254, 255), pupil: None, mouth: None },
                ),
                // Fluttering angled translucent wings
                PreviewBox::rotated(Vec3::new(-0.34, 0.56, -0.22), Vec3::new(0.46, 0.34, 0.05), Vec3::new(0.0, 28.0, 12.0), wing, FaceDetail::None),
                PreviewBox::rotated(Vec3::new(0.34, 0.56, -0.22), Vec3::new(0.46, 0.34, 0.05), Vec3::new(0.0, -28.0, -12.0), wing, FaceDetail::None),
            ];
            (boxes, [0.35, 0.6, 0.35])
        }
        "minecraft:copper_golem" => {
            let copper = rgb(198, 114, 72);
            let patina = rgb(92, 168, 138);
            let boxes = vec![
                // Short chunky copper legs
                PreviewBox::new(Vec3::new(-0.22, 0.0, -0.12), Vec3::new(-0.04, 0.30, 0.12), scale_rgb(copper, 0.82)),
                PreviewBox::new(Vec3::new(0.04, 0.0, -0.12), Vec3::new(0.22, 0.30, 0.12), scale_rgb(copper, 0.82)),
                // Compact square copper body + oxidized chest accent
                PreviewBox::new(Vec3::new(-0.26, 0.30, -0.18), Vec3::new(0.26, 0.72, 0.18), copper),
                PreviewBox::new(Vec3::new(-0.16, 0.42, 0.16), Vec3::new(0.16, 0.62, 0.21), patina),
                // Chunky helper arms
                PreviewBox::new(Vec3::new(-0.40, 0.28, -0.10), Vec3::new(-0.26, 0.72, 0.12), copper),
                PreviewBox::new(Vec3::new(0.26, 0.28, -0.10), Vec3::new(0.40, 0.72, 0.12), copper),
                // Head + copper nose + lightning-rod antenna on top!
                PreviewBox::with_face(
                    Vec3::new(-0.24, 0.72, -0.22),
                    Vec3::new(0.24, 1.12, 0.22),
                    copper,
                    FaceDetail::SimpleEyes { eye: rgb(104, 238, 224), pupil: None, mouth: None },
                ),
                PreviewBox::new(Vec3::new(-0.07, 0.68, 0.20), Vec3::new(0.07, 0.86, 0.30), patina),
                PreviewBox::new(Vec3::new(-0.04, 1.12, -0.04), Vec3::new(0.04, 1.38, 0.04), copper),
                PreviewBox::new(Vec3::new(-0.09, 1.34, -0.09), Vec3::new(0.09, 1.48, 0.09), patina),
            ];
            (boxes, [0.5, 0.95, 0.5])
        }

        // --- PASSIVE & ANIMALS (24) ---
        "minecraft:wolf" => {
            let fur = rgb(206, 202, 194);
            let mane = rgb(166, 162, 156);
            let mut boxes = build_quadruped(
                Vec3::new(0.42, 0.40, 0.78),
                0.38,
                0.14,
                fur,
                scale_rgb(fur, 0.86),
                Vec3::new(0.42, 0.40, 0.40),
                Vec3::new(0.0, 0.24, 0.18),
                fur,
                FaceDetail::SimpleEyes { eye: rgb(32, 28, 26), pupil: None, mouth: None },
            );
            // Fluffy neck ruff, red collar, snout, pointed ears, bushy tail
            boxes.push(PreviewBox::new(Vec3::new(-0.26, 0.36, 0.12), Vec3::new(0.26, 0.84, 0.44), mane));
            boxes.push(PreviewBox::new(Vec3::new(-0.23, 0.42, 0.38), Vec3::new(0.23, 0.52, 0.48), rgb(214, 52, 52)));
            boxes.push(PreviewBox::new(Vec3::new(-0.12, 0.46, 0.74), Vec3::new(0.12, 0.64, 0.98), rgb(176, 170, 164)));
            boxes.push(PreviewBox::new(Vec3::new(-0.18, 0.82, 0.48), Vec3::new(-0.08, 0.96, 0.58), mane));
            boxes.push(PreviewBox::new(Vec3::new(0.08, 0.82, 0.48), Vec3::new(0.18, 0.96, 0.58), mane));
            boxes.push(PreviewBox::rotated(Vec3::new(0.0, 0.62, -0.58), Vec3::new(0.14, 0.14, 0.46), Vec3::new(28.0, 0.0, 0.0), mane, FaceDetail::None));
            (boxes, [0.6, 0.85, 0.85])
        }
        "minecraft:cat" => {
            let fur = rgb(228, 164, 86);
            let belly = rgb(244, 232, 212);
            let mut boxes = build_quadruped(
                Vec3::new(0.32, 0.30, 0.72),
                0.30,
                0.10,
                fur,
                belly,
                Vec3::new(0.34, 0.30, 0.32),
                Vec3::new(0.0, 0.22, 0.14),
                fur,
                FaceDetail::SimpleEyes { eye: rgb(82, 186, 78), pupil: Some(rgb(20, 26, 20)), mouth: Some(rgb(226, 134, 134)) },
            );
            boxes.push(PreviewBox::new(Vec3::new(-0.10, 0.40, 0.64), Vec3::new(0.10, 0.50, 0.74), belly));
            boxes.push(PreviewBox::new(Vec3::new(-0.15, 0.66, 0.42), Vec3::new(-0.06, 0.78, 0.50), fur));
            boxes.push(PreviewBox::new(Vec3::new(0.06, 0.66, 0.42), Vec3::new(0.15, 0.78, 0.50), fur));
            boxes.push(PreviewBox::rotated(Vec3::new(0.0, 0.62, -0.54), Vec3::new(0.08, 0.08, 0.50), Vec3::new(42.0, 0.0, 0.0), fur, FaceDetail::None));
            (boxes, [0.6, 0.7, 0.8])
        }
        "minecraft:horse" => {
            let coat = rgb(156, 98, 56);
            let mane = rgb(58, 38, 26);
            let boxes = vec![
                // Long legs with dark hooves
                PreviewBox::new(Vec3::new(-0.34, 0.0, -0.58), Vec3::new(-0.16, 0.78, -0.40), coat),
                PreviewBox::new(Vec3::new(0.16, 0.0, -0.58), Vec3::new(0.34, 0.78, -0.40), coat),
                PreviewBox::new(Vec3::new(-0.34, 0.0, 0.36), Vec3::new(-0.16, 0.78, 0.54), coat),
                PreviewBox::new(Vec3::new(0.16, 0.0, 0.36), Vec3::new(0.34, 0.78, 0.54), coat),
                // Body
                PreviewBox::new(Vec3::new(-0.38, 0.74, -0.64), Vec3::new(0.38, 1.32, 0.60), coat),
                // Upright neck + dark mane
                PreviewBox::rotated(Vec3::new(0.0, 1.48, 0.56), Vec3::new(0.28, 0.72, 0.32), Vec3::new(22.0, 0.0, 0.0), coat, FaceDetail::None),
                PreviewBox::rotated(Vec3::new(0.0, 1.54, 0.38), Vec3::new(0.12, 0.66, 0.14), Vec3::new(22.0, 0.0, 0.0), mane, FaceDetail::None),
                // Equine head + muzzle + ears
                PreviewBox::with_face(
                    Vec3::new(-0.18, 1.62, 0.56),
                    Vec3::new(0.18, 1.94, 1.06),
                    coat,
                    FaceDetail::SimpleEyes { eye: rgb(28, 22, 18), pupil: None, mouth: None },
                ),
                PreviewBox::new(Vec3::new(-0.16, 1.94, 0.62), Vec3::new(-0.07, 2.12, 0.72), coat),
                PreviewBox::new(Vec3::new(0.07, 1.94, 0.62), Vec3::new(0.16, 2.12, 0.72), coat),
                // Flowing dark tail
                PreviewBox::rotated(Vec3::new(0.0, 0.94, -0.74), Vec3::new(0.14, 0.64, 0.14), Vec3::new(-18.0, 0.0, 0.0), mane, FaceDetail::None),
            ];
            (boxes, [1.4, 1.6, 1.4])
        }
        "minecraft:camel" => {
            let sand = rgb(216, 178, 108);
            let hump = rgb(194, 152, 86);
            let boxes = vec![
                // Very tall slender desert legs
                PreviewBox::new(Vec3::new(-0.38, 0.0, -0.68), Vec3::new(-0.20, 1.08, -0.50), sand),
                PreviewBox::new(Vec3::new(0.20, 0.0, -0.68), Vec3::new(0.38, 1.08, -0.50), sand),
                PreviewBox::new(Vec3::new(-0.38, 0.0, 0.44), Vec3::new(-0.20, 1.08, 0.62), sand),
                PreviewBox::new(Vec3::new(0.20, 0.0, 0.44), Vec3::new(0.38, 1.08, 0.62), sand),
                // Long body + distinctive central hump
                PreviewBox::new(Vec3::new(-0.42, 1.04, -0.74), Vec3::new(0.42, 1.68, 0.70), sand),
                PreviewBox::new(Vec3::new(-0.28, 1.68, -0.34), Vec3::new(0.28, 2.02, 0.28), hump),
                // Sweeping U-shaped camel neck & head
                PreviewBox::new(Vec3::new(-0.16, 1.18, 0.70), Vec3::new(0.16, 1.54, 1.06), sand),
                PreviewBox::new(Vec3::new(-0.16, 1.38, 0.92), Vec3::new(0.16, 2.18, 1.18), sand),
                PreviewBox::with_face(
                    Vec3::new(-0.20, 1.98, 0.94),
                    Vec3::new(0.20, 2.34, 1.48),
                    sand,
                    FaceDetail::SimpleEyes { eye: rgb(42, 34, 24), pupil: None, mouth: None },
                ),
                PreviewBox::new(Vec3::new(-0.28, 2.24, 0.98), Vec3::new(-0.16, 2.38, 1.08), hump),
                PreviewBox::new(Vec3::new(0.16, 2.24, 0.98), Vec3::new(0.28, 2.38, 1.08), hump),
            ];
            (boxes, [1.7, 2.38, 1.7])
        }
        "minecraft:fox" => {
            let orange = rgb(228, 114, 42);
            let white = rgb(242, 238, 230);
            let dark = rgb(44, 34, 30);
            let mut boxes = build_quadruped(
                Vec3::new(0.38, 0.34, 0.68),
                0.28,
                0.10,
                orange,
                dark,
                Vec3::new(0.42, 0.34, 0.36),
                Vec3::new(0.0, 0.18, 0.16),
                orange,
                FaceDetail::SimpleEyes { eye: rgb(32, 26, 22), pupil: None, mouth: Some(white) },
            );
            // Pointed snout, black-tipped ears, huge white-tipped bushy tail
            boxes.push(PreviewBox::new(Vec3::new(-0.11, 0.32, 0.66), Vec3::new(0.11, 0.44, 0.88), white));
            boxes.push(PreviewBox::new(Vec3::new(-0.18, 0.64, 0.42), Vec3::new(-0.08, 0.78, 0.50), dark));
            boxes.push(PreviewBox::new(Vec3::new(0.08, 0.64, 0.42), Vec3::new(0.18, 0.78, 0.50), dark));
            boxes.push(PreviewBox::new(Vec3::new(-0.14, 0.28, -0.78), Vec3::new(0.14, 0.54, -0.34), orange));
            boxes.push(PreviewBox::new(Vec3::new(-0.14, 0.28, -0.96), Vec3::new(0.14, 0.54, -0.78), white));
            (boxes, [0.6, 0.7, 0.9])
        }
        "minecraft:axolotl" => {
            let pink = rgb(244, 162, 204);
            let gill = rgb(216, 68, 148);
            let boxes = vec![
                // Flat salamander body + 4 stubby feet + long finned tail
                PreviewBox::new(Vec3::new(-0.24, 0.12, -0.34), Vec3::new(0.24, 0.34, 0.30), pink),
                PreviewBox::new(Vec3::new(-0.38, 0.04, 0.10), Vec3::new(-0.22, 0.16, 0.24), pink),
                PreviewBox::new(Vec3::new(0.22, 0.04, 0.10), Vec3::new(0.38, 0.16, 0.24), pink),
                PreviewBox::new(Vec3::new(-0.38, 0.04, -0.24), Vec3::new(-0.22, 0.16, -0.10), pink),
                PreviewBox::new(Vec3::new(0.22, 0.04, -0.24), Vec3::new(0.38, 0.16, -0.10), pink),
                PreviewBox::new(Vec3::new(-0.05, 0.14, -0.88), Vec3::new(0.05, 0.36, -0.34), scale_rgb(pink, 0.92)),
                // Cute wide head + bright magenta frilly external gills
                PreviewBox::with_face(
                    Vec3::new(-0.28, 0.12, 0.30),
                    Vec3::new(0.28, 0.42, 0.66),
                    pink,
                    FaceDetail::SimpleEyes { eye: rgb(42, 32, 48), pupil: None, mouth: Some(gill) },
                ),
                PreviewBox::new(Vec3::new(-0.46, 0.18, 0.42), Vec3::new(-0.28, 0.44, 0.50), gill),
                PreviewBox::new(Vec3::new(0.28, 0.18, 0.42), Vec3::new(0.46, 0.44, 0.50), gill),
                PreviewBox::new(Vec3::new(-0.24, 0.42, 0.42), Vec3::new(0.24, 0.56, 0.50), gill),
            ];
            (boxes, [0.75, 0.42, 0.9])
        }
        "minecraft:bee" => {
            let gold = rgb(242, 198, 52);
            let brown = rgb(62, 42, 26);
            let wing = Color32::from_rgba_unmultiplied(226, 240, 250, 200);
            let boxes = vec![
                // Plump striped body with cute bee eyes & side stripes
                PreviewBox::with_face(
                    Vec3::new(-0.30, 0.24, -0.44),
                    Vec3::new(0.30, 0.78, 0.44),
                    gold,
                    FaceDetail::BeeBody,
                ),
                // Two cute dark antennae
                PreviewBox::new(Vec3::new(-0.14, 0.58, 0.44), Vec3::new(-0.08, 0.70, 0.58), brown),
                PreviewBox::new(Vec3::new(0.08, 0.58, 0.44), Vec3::new(0.14, 0.70, 0.58), brown),
                // Translucent fluttering wings on top
                PreviewBox::rotated(Vec3::new(-0.36, 0.84, 0.0), Vec3::new(0.50, 0.04, 0.34), Vec3::new(0.0, 0.0, -18.0), wing, FaceDetail::None),
                PreviewBox::rotated(Vec3::new(0.36, 0.84, 0.0), Vec3::new(0.50, 0.04, 0.34), Vec3::new(0.0, 0.0, 18.0), wing, FaceDetail::None),
            ];
            (boxes, [0.7, 0.6, 0.7])
        }
        "minecraft:parrot" => {
            let red = rgb(224, 52, 56);
            let blue = rgb(54, 108, 214);
            let yellow = rgb(242, 206, 56);
            let boxes = vec![
                // Little feet
                PreviewBox::new(Vec3::new(-0.10, 0.0, -0.05), Vec3::new(-0.04, 0.18, 0.08), rgb(138, 134, 128)),
                PreviewBox::new(Vec3::new(0.04, 0.0, -0.05), Vec3::new(0.10, 0.18, 0.08), rgb(138, 134, 128)),
                // Scarlet torso + colorful folded wings + tail
                PreviewBox::new(Vec3::new(-0.16, 0.18, -0.14), Vec3::new(0.16, 0.60, 0.14), red),
                PreviewBox::new(Vec3::new(-0.22, 0.24, -0.12), Vec3::new(-0.16, 0.54, 0.10), blue),
                PreviewBox::new(Vec3::new(0.16, 0.24, -0.12), Vec3::new(0.22, 0.54, 0.10), blue),
                PreviewBox::new(Vec3::new(-0.23, 0.44, -0.10), Vec3::new(-0.16, 0.54, 0.08), yellow),
                PreviewBox::new(Vec3::new(0.16, 0.44, -0.10), Vec3::new(0.23, 0.54, 0.08), yellow),
                PreviewBox::rotated(Vec3::new(0.0, 0.16, -0.22), Vec3::new(0.16, 0.32, 0.06), Vec3::new(-24.0, 0.0, 0.0), blue, FaceDetail::None),
                // Head + curved beak + red feather crest
                PreviewBox::with_face(
                    Vec3::new(-0.14, 0.60, -0.12),
                    Vec3::new(0.14, 0.86, 0.16),
                    red,
                    FaceDetail::SimpleEyes { eye: rgb(24, 24, 28), pupil: None, mouth: None },
                ),
                PreviewBox::new(Vec3::new(-0.06, 0.62, 0.16), Vec3::new(0.06, 0.76, 0.28), rgb(64, 62, 68)),
                PreviewBox::new(Vec3::new(-0.04, 0.86, -0.04), Vec3::new(0.04, 1.02, 0.14), red),
            ];
            (boxes, [0.5, 0.9, 0.5])
        }
        "minecraft:panda" => {
            let white = rgb(236, 236, 232);
            let black = rgb(36, 36, 40);
            let mut boxes = build_quadruped(
                Vec3::new(0.84, 0.64, 1.12),
                0.38,
                0.24,
                white,
                black,
                Vec3::new(0.68, 0.54, 0.52),
                Vec3::new(0.0, 0.32, 0.22),
                white,
                FaceDetail::PandaFace,
            );
            // Black shoulder band & round black ears
            boxes.push(PreviewBox::new(Vec3::new(-0.44, 0.36, 0.14), Vec3::new(0.44, 1.04, 0.52), black));
            boxes.push(PreviewBox::new(Vec3::new(-0.36, 0.96, 0.66), Vec3::new(-0.20, 1.12, 0.80), black));
            boxes.push(PreviewBox::new(Vec3::new(0.20, 0.96, 0.66), Vec3::new(0.36, 1.12, 0.80), black));
            (boxes, [1.3, 1.25, 1.3])
        }
        "minecraft:polar_bear" => {
            let white = rgb(238, 244, 248);
            let cream = rgb(216, 224, 232);
            let mut boxes = build_quadruped(
                Vec3::new(0.92, 0.72, 1.32),
                0.44,
                0.26,
                white,
                cream,
                Vec3::new(0.58, 0.50, 0.54),
                Vec3::new(0.0, 0.36, 0.24),
                white,
                FaceDetail::SimpleEyes { eye: rgb(32, 34, 38), pupil: None, mouth: Some(rgb(42, 44, 48)) },
            );
            boxes.push(PreviewBox::new(Vec3::new(-0.18, 0.60, 1.12), Vec3::new(0.18, 0.84, 1.32), cream));
            boxes.push(PreviewBox::new(Vec3::new(-0.28, 1.02, 0.74), Vec3::new(-0.16, 1.14, 0.84), white));
            boxes.push(PreviewBox::new(Vec3::new(0.16, 1.02, 0.74), Vec3::new(0.28, 1.14, 0.84), white));
            (boxes, [1.4, 1.4, 1.4])
        }
        "minecraft:dolphin" => {
            let blue = rgb(132, 168, 198);
            let belly = rgb(206, 224, 238);
            let boxes = vec![
                // Sleek fuselage + pale belly
                PreviewBox::new(Vec3::new(-0.26, 0.26, -0.56), Vec3::new(0.26, 0.66, 0.44), blue),
                PreviewBox::new(Vec3::new(-0.24, 0.24, -0.46), Vec3::new(0.24, 0.36, 0.42), belly),
                // Head + bottle snout
                PreviewBox::with_face(
                    Vec3::new(-0.24, 0.28, 0.44),
                    Vec3::new(0.24, 0.62, 0.78),
                    blue,
                    FaceDetail::SimpleEyes { eye: rgb(26, 30, 38), pupil: None, mouth: None },
                ),
                PreviewBox::new(Vec3::new(-0.10, 0.30, 0.78), Vec3::new(0.10, 0.44, 1.04), blue),
                // Dorsal fin, pectoral fins, tail + horizontal fluke
                PreviewBox::rotated(Vec3::new(0.0, 0.78, -0.08), Vec3::new(0.08, 0.34, 0.26), Vec3::new(-28.0, 0.0, 0.0), blue, FaceDetail::None),
                PreviewBox::rotated(Vec3::new(-0.42, 0.32, 0.14), Vec3::new(0.36, 0.06, 0.22), Vec3::new(0.0, 18.0, 22.0), blue, FaceDetail::None),
                PreviewBox::rotated(Vec3::new(0.42, 0.32, 0.14), Vec3::new(0.36, 0.06, 0.22), Vec3::new(0.0, -18.0, -22.0), blue, FaceDetail::None),
                PreviewBox::new(Vec3::new(-0.14, 0.34, -1.04), Vec3::new(0.14, 0.54, -0.56), blue),
                PreviewBox::new(Vec3::new(-0.44, 0.38, -1.30), Vec3::new(0.44, 0.46, -0.98), scale_rgb(blue, 0.9)),
            ];
            (boxes, [0.9, 0.6, 1.2])
        }
        "minecraft:turtle" => {
            let shell = rgb(62, 134, 76);
            let skin = rgb(104, 178, 98);
            let belly = rgb(214, 206, 152);
            let boxes = vec![
                // Domed turtle carapace + pale plastron
                PreviewBox::new(Vec3::new(-0.48, 0.10, -0.56), Vec3::new(0.48, 0.22, 0.56), belly),
                PreviewBox::new(Vec3::new(-0.52, 0.18, -0.60), Vec3::new(0.52, 0.46, 0.60), shell),
                PreviewBox::new(Vec3::new(-0.36, 0.44, -0.42), Vec3::new(0.36, 0.56, 0.42), scale_rgb(shell, 1.12)),
                // 4 wide flat sea flippers
                PreviewBox::new(Vec3::new(-0.92, 0.06, 0.14), Vec3::new(-0.48, 0.16, 0.40), skin),
                PreviewBox::new(Vec3::new(0.48, 0.06, 0.14), Vec3::new(0.92, 0.16, 0.40), skin),
                PreviewBox::new(Vec3::new(-0.78, 0.06, -0.52), Vec3::new(-0.44, 0.16, -0.26), skin),
                PreviewBox::new(Vec3::new(0.44, 0.06, -0.52), Vec3::new(0.78, 0.16, -0.26), skin),
                // Small protruding green head
                PreviewBox::with_face(
                    Vec3::new(-0.18, 0.12, 0.58),
                    Vec3::new(0.18, 0.40, 0.92),
                    skin,
                    FaceDetail::SimpleEyes { eye: rgb(28, 36, 26), pupil: None, mouth: None },
                ),
            ];
            (boxes, [1.2, 0.4, 1.2])
        }
        "minecraft:cow" | "minecraft:mooshroom" => {
            let moosh = mc_id == "minecraft:mooshroom";
            let body = if moosh { rgb(176, 42, 42) } else { rgb(98, 72, 54) };
            let spot = rgb(228, 224, 218);
            let mut boxes = build_quadruped(
                Vec3::new(0.70, 0.64, 1.12),
                0.56,
                0.20,
                body,
                scale_rgb(body, 0.84),
                Vec3::new(0.50, 0.50, 0.44),
                Vec3::new(0.0, 0.48, 0.18),
                body,
                FaceDetail::SimpleEyes { eye: rgb(28, 24, 24), pupil: None, mouth: Some(rgb(186, 152, 152)) },
            );
            // Iconic white patches + small horns
            boxes.push(PreviewBox::new(Vec3::new(-0.37, 0.80, -0.36), Vec3::new(0.37, 1.16, 0.14), spot));
            boxes.push(PreviewBox::new(Vec3::new(-0.31, 1.18, 0.64), Vec3::new(-0.23, 1.38, 0.74), rgb(186, 182, 174)));
            boxes.push(PreviewBox::new(Vec3::new(0.23, 1.18, 0.64), Vec3::new(0.31, 1.38, 0.74), rgb(186, 182, 174)));
            if moosh {
                // Red mushrooms sprouting on back
                for &z in &[-0.24f32, 0.24] {
                    boxes.push(PreviewBox::new(Vec3::new(-0.05, 1.20, z - 0.05), Vec3::new(0.05, 1.36, z + 0.05), spot));
                    boxes.push(PreviewBox::new(Vec3::new(-0.16, 1.34, z - 0.16), Vec3::new(0.16, 1.48, z + 0.16), rgb(212, 46, 46)));
                }
            }
            (boxes, [0.9, 1.4, 1.2])
        }
        "minecraft:pig" => {
            let pink = rgb(242, 168, 174);
            let mut boxes = build_quadruped(
                Vec3::new(0.66, 0.54, 1.00),
                0.36,
                0.20,
                pink,
                scale_rgb(pink, 0.88),
                Vec3::new(0.50, 0.50, 0.48),
                Vec3::new(0.0, 0.34, 0.20),
                pink,
                FaceDetail::SimpleEyes { eye: rgb(30, 26, 28), pupil: None, mouth: None },
            );
            // Iconic protruding pig snout with nostrils
            boxes.push(PreviewBox::with_face(
                Vec3::new(-0.15, 0.54, 0.92),
                Vec3::new(0.15, 0.74, 1.04),
                scale_rgb(pink, 1.05),
                FaceDetail::PigSnout { nostril: rgb(146, 82, 86) },
            ));
            (boxes, [0.9, 0.9, 1.1])
        }
        "minecraft:sheep" => {
            let wool = rgb(236, 234, 224);
            let face = rgb(218, 184, 158);
            let mut boxes = build_quadruped(
                Vec3::new(0.76, 0.66, 1.08),
                0.48,
                0.20,
                wool,
                face,
                Vec3::new(0.46, 0.44, 0.44),
                Vec3::new(0.0, 0.48, 0.18),
                face,
                FaceDetail::SimpleEyes { eye: rgb(30, 26, 24), pupil: None, mouth: Some(rgb(212, 152, 154)) },
            );
            // Fluffy wool forehead crown
            boxes.push(PreviewBox::new(Vec3::new(-0.26, 1.08, 0.48), Vec3::new(0.26, 1.24, 0.94), wool));
            (boxes, [0.9, 1.3, 1.1])
        }
        "minecraft:chicken" => {
            let white = rgb(242, 238, 228);
            let yellow = rgb(234, 192, 54);
            let red = rgb(212, 48, 48);
            let boxes = vec![
                // Yellow chicken legs & feet
                PreviewBox::new(Vec3::new(-0.12, 0.0, -0.04), Vec3::new(-0.06, 0.24, 0.10), yellow),
                PreviewBox::new(Vec3::new(0.06, 0.0, -0.04), Vec3::new(0.12, 0.24, 0.10), yellow),
                // Plump white body + flat side wings
                PreviewBox::new(Vec3::new(-0.22, 0.24, -0.28), Vec3::new(0.22, 0.58, 0.24), white),
                PreviewBox::new(Vec3::new(-0.28, 0.30, -0.22), Vec3::new(-0.22, 0.54, 0.18), scale_rgb(white, 0.92)),
                PreviewBox::new(Vec3::new(0.22, 0.30, -0.22), Vec3::new(0.28, 0.54, 0.18), scale_rgb(white, 0.92)),
                // Head + yellow beak + red chin wattle
                PreviewBox::with_face(
                    Vec3::new(-0.14, 0.50, 0.14),
                    Vec3::new(0.14, 0.86, 0.38),
                    white,
                    FaceDetail::SimpleEyes { eye: rgb(24, 24, 28), pupil: None, mouth: None },
                ),
                PreviewBox::new(Vec3::new(-0.10, 0.62, 0.38), Vec3::new(0.10, 0.72, 0.54), yellow),
                PreviewBox::new(Vec3::new(-0.06, 0.50, 0.38), Vec3::new(0.06, 0.62, 0.48), red),
            ];
            (boxes, [0.4, 0.7, 0.4])
        }
        "minecraft:rabbit" => {
            let fur = rgb(186, 152, 118);
            let tail = rgb(242, 238, 232);
            let boxes = vec![
                // Hind feet + compact body + fluffy tail
                PreviewBox::new(Vec3::new(-0.18, 0.0, -0.24), Vec3::new(-0.06, 0.10, 0.08), scale_rgb(fur, 0.85)),
                PreviewBox::new(Vec3::new(0.06, 0.0, -0.24), Vec3::new(0.18, 0.10, 0.08), scale_rgb(fur, 0.85)),
                PreviewBox::new(Vec3::new(-0.18, 0.10, -0.26), Vec3::new(0.18, 0.36, 0.18), fur),
                PreviewBox::new(Vec3::new(-0.08, 0.16, -0.38), Vec3::new(0.08, 0.30, -0.26), tail),
                // Head + pink nose + two tall upright bunny ears
                PreviewBox::with_face(
                    Vec3::new(-0.15, 0.28, 0.14),
                    Vec3::new(0.15, 0.54, 0.42),
                    fur,
                    FaceDetail::SimpleEyes { eye: rgb(32, 24, 20), pupil: None, mouth: Some(rgb(232, 146, 154)) },
                ),
                PreviewBox::new(Vec3::new(-0.13, 0.54, 0.18), Vec3::new(-0.04, 0.88, 0.26), fur),
                PreviewBox::new(Vec3::new(0.04, 0.54, 0.18), Vec3::new(0.13, 0.88, 0.26), fur),
            ];
            (boxes, [0.4, 0.5, 0.5])
        }
        "minecraft:goat" => {
            let coat = rgb(222, 216, 206);
            let horn = rgb(88, 76, 68);
            let mut boxes = build_quadruped(
                Vec3::new(0.56, 0.54, 0.98),
                0.48,
                0.16,
                coat,
                scale_rgb(coat, 0.84),
                Vec3::new(0.36, 0.46, 0.54),
                Vec3::new(0.0, 0.52, 0.20),
                coat,
                FaceDetail::SimpleEyes { eye: rgb(212, 178, 62), pupil: Some(rgb(28, 24, 20)), mouth: None },
            );
            // Twin curved dark horns + cute chin beard
            boxes.push(PreviewBox::rotated(Vec3::new(-0.11, 1.38, 0.62), Vec3::new(0.08, 0.38, 0.08), Vec3::new(-22.0, 0.0, 0.0), horn, FaceDetail::None));
            boxes.push(PreviewBox::rotated(Vec3::new(0.11, 1.38, 0.62), Vec3::new(0.08, 0.38, 0.08), Vec3::new(-22.0, 0.0, 0.0), horn, FaceDetail::None));
            boxes.push(PreviewBox::new(Vec3::new(-0.06, 0.62, 0.78), Vec3::new(0.06, 0.80, 0.88), scale_rgb(coat, 0.90)));
            (boxes, [0.9, 1.3, 1.1])
        }
        "minecraft:frog" => {
            let ochre = rgb(214, 144, 68);
            let belly = rgb(236, 214, 152);
            let boxes = vec![
                // Squat frog body + pale throat sac + folded legs
                PreviewBox::new(Vec3::new(-0.34, 0.10, -0.32), Vec3::new(0.34, 0.42, 0.34), ochre),
                PreviewBox::new(Vec3::new(-0.28, 0.08, 0.06), Vec3::new(0.28, 0.24, 0.36), belly),
                PreviewBox::new(Vec3::new(-0.48, 0.0, -0.26), Vec3::new(-0.32, 0.22, -0.02), scale_rgb(ochre, 0.86)),
                PreviewBox::new(Vec3::new(0.32, 0.0, -0.26), Vec3::new(0.48, 0.22, -0.02), scale_rgb(ochre, 0.86)),
                PreviewBox::new(Vec3::new(-0.42, 0.0, 0.14), Vec3::new(-0.28, 0.16, 0.34), scale_rgb(ochre, 0.9)),
                PreviewBox::new(Vec3::new(0.28, 0.0, 0.14), Vec3::new(0.42, 0.16, 0.34), scale_rgb(ochre, 0.9)),
                // Bulging top-mounted frog eyes
                PreviewBox::with_face(
                    Vec3::new(-0.28, 0.42, 0.06),
                    Vec3::new(-0.08, 0.58, 0.26),
                    ochre,
                    FaceDetail::SimpleEyes { eye: rgb(24, 24, 24), pupil: None, mouth: None },
                ),
                PreviewBox::with_face(
                    Vec3::new(0.08, 0.42, 0.06),
                    Vec3::new(0.28, 0.58, 0.26),
                    ochre,
                    FaceDetail::SimpleEyes { eye: rgb(24, 24, 24), pupil: None, mouth: None },
                ),
            ];
            (boxes, [0.5, 0.5, 0.5])
        }
        "minecraft:sniffer" => {
            let red = rgb(174, 58, 52);
            let moss = rgb(78, 148, 66);
            let beak = rgb(224, 184, 78);
            let mut boxes = vec![
                // 6 thick short sniffer legs
                PreviewBox::new(Vec3::new(-0.68, 0.0, -0.78), Vec3::new(-0.38, 0.42, -0.48), red),
                PreviewBox::new(Vec3::new(0.38, 0.0, -0.78), Vec3::new(0.68, 0.42, -0.48), red),
                PreviewBox::new(Vec3::new(-0.68, 0.0, -0.15), Vec3::new(-0.38, 0.42, 0.15), red),
                PreviewBox::new(Vec3::new(0.38, 0.0, -0.15), Vec3::new(0.68, 0.42, 0.15), red),
                PreviewBox::new(Vec3::new(-0.68, 0.0, 0.46), Vec3::new(-0.38, 0.42, 0.76), red),
                PreviewBox::new(Vec3::new(0.38, 0.0, 0.46), Vec3::new(0.68, 0.42, 0.76), red),
                // Huge shaggy crimson body + lush moss-green back blanket
                PreviewBox::new(Vec3::new(-0.78, 0.36, -0.88), Vec3::new(0.78, 1.38, 0.84), red),
                PreviewBox::new(Vec3::new(-0.82, 0.92, -0.92), Vec3::new(0.82, 1.48, 0.88), moss),
                // Big ancient head + broad yellow snout-beak + huge floppy ears
                PreviewBox::with_face(
                    Vec3::new(-0.46, 0.44, 0.82),
                    Vec3::new(0.46, 1.18, 1.38),
                    red,
                    FaceDetail::SimpleEyes { eye: rgb(32, 24, 24), pupil: None, mouth: None },
                ),
                PreviewBox::new(Vec3::new(-0.34, 0.48, 1.36), Vec3::new(0.34, 0.90, 1.66), beak),
                PreviewBox::new(Vec3::new(-0.56, 0.24, 0.86), Vec3::new(-0.44, 1.02, 1.24), scale_rgb(red, 0.84)),
                PreviewBox::new(Vec3::new(0.44, 0.24, 0.86), Vec3::new(0.56, 1.02, 1.24), scale_rgb(red, 0.84)),
            ];
            boxes.push(PreviewBox::new(Vec3::new(-0.48, 1.16, 0.84), Vec3::new(0.48, 1.30, 1.36), moss));
            (boxes, [1.9, 1.75, 1.9])
        }
        "minecraft:armadillo" => {
            let scute = rgb(184, 132, 118);
            let band = rgb(146, 98, 86);
            let mut boxes = build_quadruped(
                Vec3::new(0.48, 0.38, 0.68),
                0.20,
                0.12,
                scute,
                band,
                Vec3::new(0.28, 0.26, 0.34),
                Vec3::new(0.0, 0.14, 0.16),
                scute,
                FaceDetail::SimpleEyes { eye: rgb(32, 24, 24), pupil: None, mouth: None },
            );
            // Segmented shell ribs + tall ears
            boxes.push(PreviewBox::new(Vec3::new(-0.26, 0.24, -0.14), Vec3::new(0.26, 0.60, 0.04), band));
            boxes.push(PreviewBox::new(Vec3::new(-0.26, 0.24, 0.12), Vec3::new(0.26, 0.60, 0.24), band));
            boxes.push(PreviewBox::new(Vec3::new(-0.18, 0.48, 0.42), Vec3::new(-0.08, 0.66, 0.50), scute));
            boxes.push(PreviewBox::new(Vec3::new(0.08, 0.48, 0.42), Vec3::new(0.18, 0.66, 0.50), scute));
            (boxes, [0.7, 0.65, 0.7])
        }
        "minecraft:llama" => {
            let wool = rgb(218, 192, 152);
            let carpet = rgb(184, 58, 62);
            let trim = rgb(236, 196, 68);
            let boxes = vec![
                // 4 sturdy legs
                PreviewBox::new(Vec3::new(-0.34, 0.0, -0.48), Vec3::new(-0.16, 0.76, -0.30), scale_rgb(wool, 0.88)),
                PreviewBox::new(Vec3::new(0.16, 0.0, -0.48), Vec3::new(0.34, 0.76, -0.30), scale_rgb(wool, 0.88)),
                PreviewBox::new(Vec3::new(-0.34, 0.0, 0.26), Vec3::new(-0.16, 0.76, 0.44), scale_rgb(wool, 0.88)),
                PreviewBox::new(Vec3::new(0.16, 0.0, 0.26), Vec3::new(0.34, 0.76, 0.44), scale_rgb(wool, 0.88)),
                // Body + decorative trader carpet saddle
                PreviewBox::new(Vec3::new(-0.38, 0.72, -0.56), Vec3::new(0.38, 1.32, 0.52), wool),
                PreviewBox::new(Vec3::new(-0.41, 0.84, -0.32), Vec3::new(0.41, 1.36, 0.28), carpet),
                PreviewBox::new(Vec3::new(-0.42, 0.84, -0.33), Vec3::new(0.42, 0.94, 0.29), trim),
                // Tall vertical llama neck + snout + upright ears
                PreviewBox::with_face(
                    Vec3::new(-0.20, 1.18, 0.34),
                    Vec3::new(0.20, 2.02, 0.68),
                    wool,
                    FaceDetail::SimpleEyes { eye: rgb(36, 28, 24), pupil: None, mouth: None },
                ),
                PreviewBox::new(Vec3::new(-0.14, 1.62, 0.66), Vec3::new(0.14, 1.84, 0.90), scale_rgb(wool, 0.92)),
                PreviewBox::new(Vec3::new(-0.18, 2.02, 0.42), Vec3::new(-0.07, 2.24, 0.54), wool),
                PreviewBox::new(Vec3::new(0.07, 2.02, 0.42), Vec3::new(0.18, 2.24, 0.54), wool),
            ];
            (boxes, [0.9, 1.87, 1.2])
        }

        // --- VEHICLES & OBJECTS (6) ---
        "minecraft:armor_stand" => {
            let oak = rgb(186, 152, 102);
            let stone = rgb(146, 150, 156);
            let boxes = vec![
                // Smooth stone base plate
                PreviewBox::new(Vec3::new(-0.38, 0.0, -0.38), Vec3::new(0.38, 0.10, 0.38), stone),
                // Wooden stick legs & waist bar
                PreviewBox::new(Vec3::new(-0.16, 0.10, -0.05), Vec3::new(-0.06, 0.86, 0.05), oak),
                PreviewBox::new(Vec3::new(0.06, 0.10, -0.05), Vec3::new(0.16, 0.86, 0.05), oak),
                PreviewBox::new(Vec3::new(-0.22, 0.84, -0.07), Vec3::new(0.22, 0.96, 0.07), oak),
                // Twin wooden torso struts + shoulder crossbar + head peg
                PreviewBox::new(Vec3::new(-0.16, 0.96, -0.05), Vec3::new(-0.06, 1.44, 0.05), oak),
                PreviewBox::new(Vec3::new(0.06, 0.96, -0.05), Vec3::new(0.16, 1.44, 0.05), oak),
                PreviewBox::new(Vec3::new(-0.42, 1.42, -0.07), Vec3::new(0.42, 1.56, 0.07), oak),
                PreviewBox::new(Vec3::new(-0.07, 1.56, -0.07), Vec3::new(0.07, 1.92, 0.07), oak),
            ];
            (boxes, [0.5, 1.975, 0.5])
        }
        "minecraft:minecart" | "minecraft:chest_minecart" | "minecraft:tnt_minecart" => {
            let iron = rgb(138, 144, 154);
            let iron_dark = rgb(88, 92, 100);
            let mut boxes = vec![
                // Cart floor & 4 hollow rail walls
                PreviewBox::new(Vec3::new(-0.46, 0.06, -0.56), Vec3::new(0.46, 0.18, 0.56), iron_dark),
                PreviewBox::new(Vec3::new(-0.48, 0.16, -0.56), Vec3::new(-0.38, 0.64, 0.56), iron),
                PreviewBox::new(Vec3::new(0.38, 0.16, -0.56), Vec3::new(0.48, 0.64, 0.56), iron),
                PreviewBox::new(Vec3::new(-0.38, 0.16, -0.56), Vec3::new(0.38, 0.64, -0.46), iron),
                PreviewBox::new(Vec3::new(-0.38, 0.16, 0.46), Vec3::new(0.38, 0.64, 0.56), iron),
            ];
            match mc_id {
                "minecraft:chest_minecart" => {
                    boxes.push(PreviewBox::with_face(
                        Vec3::new(-0.34, 0.24, -0.34),
                        Vec3::new(0.34, 0.92, 0.34),
                        rgb(186, 134, 64),
                        FaceDetail::ChestLatch,
                    ));
                    (boxes, [0.98, 0.95, 0.98])
                }
                "minecraft:tnt_minecart" => {
                    boxes.push(PreviewBox::with_face(
                        Vec3::new(-0.34, 0.24, -0.34),
                        Vec3::new(0.34, 0.92, 0.34),
                        rgb(212, 54, 46),
                        FaceDetail::TntBand,
                    ));
                    (boxes, [0.98, 0.95, 0.98])
                }
                _ => (boxes, [0.98, 0.7, 0.98]),
            }
        }
        "minecraft:oak_boat" => {
            let oak = rgb(174, 132, 78);
            let dark = rgb(126, 92, 52);
            let boxes = vec![
                // Flat bottom hull + 4 gunwale walls
                PreviewBox::new(Vec3::new(-0.56, 0.0, -0.84), Vec3::new(0.56, 0.14, 0.84), dark),
                PreviewBox::new(Vec3::new(-0.62, 0.12, -0.84), Vec3::new(-0.48, 0.46, 0.84), oak),
                PreviewBox::new(Vec3::new(0.48, 0.12, -0.84), Vec3::new(0.62, 0.46, 0.84), oak),
                PreviewBox::new(Vec3::new(-0.48, 0.12, -0.88), Vec3::new(0.48, 0.46, -0.74), oak),
                PreviewBox::new(Vec3::new(-0.48, 0.12, 0.74), Vec3::new(0.48, 0.46, 0.88), oak),
                // Twin resting oak oars
                PreviewBox::rotated(Vec3::new(-0.82, 0.36, -0.10), Vec3::new(0.68, 0.08, 0.12), Vec3::new(0.0, -28.0, -18.0), dark, FaceDetail::None),
                PreviewBox::rotated(Vec3::new(0.82, 0.36, -0.10), Vec3::new(0.68, 0.08, 0.12), Vec3::new(0.0, 28.0, 18.0), dark, FaceDetail::None),
            ];
            (boxes, [1.375, 0.56, 1.375])
        }
        "minecraft:end_crystal" => {
            let bedrock = rgb(58, 58, 66);
            let core = rgb(232, 72, 246);
            let shell = Color32::from_rgba_unmultiplied(212, 168, 244, 150);
            let boxes = vec![
                // Heavy bedrock pedestal base
                PreviewBox::new(Vec3::new(-0.56, 0.0, -0.56), Vec3::new(0.56, 0.24, 0.56), bedrock),
                PreviewBox::new(Vec3::new(-0.42, 0.24, -0.42), Vec3::new(0.42, 0.36, 0.42), rgb(82, 82, 92)),
                // Floating glowing magenta crystal core
                PreviewBox::rotated(Vec3::new(0.0, 1.24, 0.0), Vec3::new(0.44, 0.44, 0.44), Vec3::new(35.0, 45.0, 20.0), core, FaceDetail::None),
                // Two nested tilted crystal shell frames
                PreviewBox::rotated(Vec3::new(0.0, 1.24, 0.0), Vec3::new(0.70, 0.70, 0.70), Vec3::new(22.0, 18.0, 38.0), shell, FaceDetail::None),
            ];
            (boxes, [1.2, 2.0, 1.2])
        }
        // Fallback safety (unreachable for all 85 catalog entries, tested in unit tests)
        _ => (
            vec![PreviewBox::new(
                Vec3::new(-0.4, 0.0, -0.4),
                Vec3::new(0.4, 0.8, 0.4),
                theme::ACCENT_BLUE,
            )],
            [0.8, 0.8, 0.8],
        ),
    }
}

/// Cardinal face indices for a cuboid (`0: +Z, 1: -Z, 2: +X, 3: -X, 4: +Y, 5: -Y`).
/// Each entry stores `(tl, tr, br, bl)` corner indices such that `(bl - tl) x (tr - tl)` points OUTWARD.
const CUBOID_FACES: [(usize, usize, usize, usize, u8); 6] = [
    (7, 6, 5, 4, 0), // +Z front
    (2, 3, 0, 1, 1), // -Z back
    (6, 2, 1, 5, 2), // +X right
    (3, 7, 4, 0, 3), // -X left
    (3, 2, 6, 7, 4), // +Y top
    (4, 5, 1, 0, 5), // -Y bottom
];

/// Minecraft directional shading factor (`Top = 1.0`, `Front/Right = 0.84`, `Left/Back = 0.68`, `Bottom = 0.52`).
fn shade_factor_for_normal(n: Vec3) -> f32 {
    if n.y > 0.90 {
        1.00
    } else if n.y < -0.90 {
        0.52
    } else if n.z > 0.90 || n.x > 0.90 {
        0.84
    } else if n.z < -0.90 || n.x < -0.90 {
        0.68
    } else {
        let light = Vec3::new(0.45, 0.82, 0.36).normalize();
        (0.76 + n.dot(light) * 0.24).clamp(0.52, 1.0)
    }
}

struct OrbitCamera {
    cam_x: Vec3,
    cam_y: Vec3,
    cam_z: Vec3,
    cam_pos: Vec3,
    cam_dist: f32,
    scale: f32,
    center_px: Pos2,
    model_center: Vec3,
}

impl OrbitCamera {
    fn new(rect: Rect, yaw: f32, pitch: f32, bmin: Vec3, bmax: Vec3, fill_ratio: f32, y_lift: f32) -> Self {
        let model_center = (bmin + bmax) * 0.5;
        let half = (bmax - bmin) * 0.5;
        let radius = half.length().max(0.28);

        let cp = pitch.cos();
        let cam_z = Vec3::new(yaw.sin() * cp, pitch.sin(), yaw.cos() * cp).normalize();
        let mut cam_x = Vec3::Y.cross(cam_z);
        if cam_x.length_squared() < 1e-6 {
            cam_x = Vec3::X;
        } else {
            cam_x = cam_x.normalize();
        }
        let cam_y = cam_z.cross(cam_x).normalize();

        let cam_dist = radius * 4.8;
        let fit_px = rect.width().min(rect.height()) * fill_ratio;
        let scale = fit_px / radius;
        let center_px = Pos2::new(rect.center().x, rect.center().y - rect.height() * y_lift);

        Self {
            cam_x,
            cam_y,
            cam_z,
            cam_pos: cam_z * cam_dist,
            cam_dist,
            scale,
            center_px,
            model_center,
        }
    }

    #[inline]
    fn project(&self, world_pt: Vec3) -> Pos2 {
        let p = world_pt - self.model_center;
        let vx = p.dot(self.cam_x);
        let vy = p.dot(self.cam_y);
        let vz = p.dot(self.cam_z);
        let denom = (self.cam_dist - vz).max(0.25);
        let persp = self.cam_dist / denom;
        Pos2::new(
            self.center_px.x + vx * self.scale * persp,
            self.center_px.y - vy * self.scale * persp,
        )
    }

    #[inline]
    fn depth(&self, world_pt: Vec3) -> f32 {
        (world_pt - self.model_center).dot(self.cam_z)
    }
}

/// Bilinearly maps a normalized `[u0..u1] x [v0..v1]` pixel-art quad onto a 3D face `(tl, tr, br, bl)`.
#[allow(clippy::too_many_arguments)]
fn paint_face_subquad(
    painter: &egui::Painter,
    cam: &OrbitCamera,
    quad: [Vec3; 4],
    u0: f32,
    v0: f32,
    u1: f32,
    v1: f32,
    color: Color32,
) {
    let [tl, tr, br, bl] = quad;
    let bilerp = |u: f32, v: f32| tl.lerp(tr, u).lerp(bl.lerp(br, u), v);
    let pts = vec![
        cam.project(bilerp(u0, v0)),
        cam.project(bilerp(u1, v0)),
        cam.project(bilerp(u1, v1)),
        cam.project(bilerp(u0, v1)),
    ];
    painter.add(Shape::convex_polygon(pts, color, Stroke::NONE));
}

/// Helper converting 8x8 Minecraft pixel coordinates `(x, y, w, h)` to normalized `[0..1]` UV quads.
#[allow(clippy::too_many_arguments)]
fn paint_px8(
    painter: &egui::Painter,
    cam: &OrbitCamera,
    quad: [Vec3; 4],
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    color: Color32,
) {
    paint_face_subquad(
        painter,
        cam,
        quad,
        x / 8.0,
        y / 8.0,
        (x + w) / 8.0,
        (y + h) / 8.0,
        color,
    );
}

/// Paints crisp perspective-correct pixel-art accents onto a cuboid face.
fn paint_face_detail(
    painter: &egui::Painter,
    cam: &OrbitCamera,
    quad: [Vec3; 4],
    face_id: u8,
    detail: FaceDetail,
    shade: f32,
) {
    let s = |c: Color32| scale_rgb(c, shade);
    let is_front = face_id == 0;
    let is_side_x = face_id == 2 || face_id == 3;
    let is_horiz_side = face_id <= 3;

    match detail {
        FaceDetail::None => {}
        FaceDetail::HumanoidEyes { hair, eye, mouth } if is_front => {
            paint_px8(painter, cam, quad, 0.0, 0.0, 8.0, 1.8, s(hair));
            paint_px8(painter, cam, quad, 0.0, 1.8, 1.0, 1.2, s(hair));
            paint_px8(painter, cam, quad, 7.0, 1.8, 1.0, 1.2, s(hair));
            // Left & right eyes (white sclera + colored iris)
            paint_px8(painter, cam, quad, 1.0, 4.0, 1.0, 1.0, s(rgb(238, 240, 244)));
            paint_px8(painter, cam, quad, 2.0, 4.0, 1.0, 1.0, s(eye));
            paint_px8(painter, cam, quad, 5.0, 4.0, 1.0, 1.0, s(eye));
            paint_px8(painter, cam, quad, 6.0, 4.0, 1.0, 1.0, s(rgb(238, 240, 244)));
            if let Some(m) = mouth {
                paint_px8(painter, cam, quad, 2.5, 6.0, 3.0, 1.0, s(m));
            }
        }
        FaceDetail::SimpleEyes { eye, pupil, mouth } if is_front => {
            paint_px8(painter, cam, quad, 1.2, 3.2, 1.6, 1.5, s(eye));
            paint_px8(painter, cam, quad, 5.2, 3.2, 1.6, 1.5, s(eye));
            if let Some(p) = pupil {
                paint_px8(painter, cam, quad, 1.6, 3.5, 0.8, 0.9, s(p));
                paint_px8(painter, cam, quad, 5.6, 3.5, 0.8, 0.9, s(p));
            }
            if let Some(m) = mouth {
                paint_px8(painter, cam, quad, 2.8, 5.6, 2.4, 1.0, s(m));
            }
        }
        FaceDetail::CreeperFace if is_front => {
            let dark = rgb(18, 24, 18);
            paint_px8(painter, cam, quad, 1.0, 2.0, 2.0, 2.0, dark);
            paint_px8(painter, cam, quad, 5.0, 2.0, 2.0, 2.0, dark);
            paint_px8(painter, cam, quad, 3.0, 4.0, 2.0, 1.0, dark);
            paint_px8(painter, cam, quad, 2.0, 5.0, 4.0, 2.0, dark);
            paint_px8(painter, cam, quad, 2.0, 7.0, 1.0, 1.0, dark);
            paint_px8(painter, cam, quad, 5.0, 7.0, 1.0, 1.0, dark);
        }
        FaceDetail::ZombieFace { eye, hair } if is_front => {
            paint_px8(painter, cam, quad, 0.0, 0.0, 8.0, 1.4, s(hair));
            paint_px8(painter, cam, quad, 1.2, 3.8, 1.8, 1.2, eye);
            paint_px8(painter, cam, quad, 5.0, 3.8, 1.8, 1.2, eye);
            paint_px8(painter, cam, quad, 2.8, 6.0, 2.4, 0.9, s(rgb(42, 68, 36)));
        }
        FaceDetail::SkeletonFace { dark, glow } if is_front => {
            paint_px8(painter, cam, quad, 1.0, 3.8, 2.0, 1.5, dark);
            paint_px8(painter, cam, quad, 5.0, 3.8, 2.0, 1.5, dark);
            if let Some(g) = glow {
                paint_px8(painter, cam, quad, 1.5, 4.2, 1.0, 0.7, g);
                paint_px8(painter, cam, quad, 5.5, 4.2, 1.0, 0.7, g);
            }
            paint_px8(painter, cam, quad, 3.2, 5.3, 1.6, 0.9, dark);
            paint_px8(painter, cam, quad, 1.5, 6.5, 5.0, 0.9, dark);
        }
        FaceDetail::EndermanEyes { glow } if is_front => {
            // Emissive bright violet eyes + luminous core
            let core = rgb(252, 212, 255);
            paint_px8(painter, cam, quad, 0.6, 4.0, 2.4, 1.1, glow);
            paint_px8(painter, cam, quad, 5.0, 4.0, 2.4, 1.1, glow);
            paint_px8(painter, cam, quad, 1.3, 4.15, 1.0, 0.8, core);
            paint_px8(painter, cam, quad, 5.7, 4.15, 1.0, 0.8, core);
        }
        FaceDetail::VillagerFace { eye, brow } if is_front => {
            paint_px8(painter, cam, quad, 1.0, 3.0, 6.0, 0.9, s(brow));
            paint_px8(painter, cam, quad, 1.4, 4.1, 1.6, 1.1, s(eye));
            paint_px8(painter, cam, quad, 5.0, 4.1, 1.6, 1.1, s(eye));
        }
        FaceDetail::WardenHead { glow } if is_front => {
            // Acoustic skull ridge + dark gaping mouth
            paint_px8(painter, cam, quad, 1.0, 1.2, 6.0, 1.0, glow);
            paint_px8(painter, cam, quad, 1.4, 3.6, 5.2, 3.0, rgb(10, 20, 26));
            paint_px8(painter, cam, quad, 2.0, 4.2, 1.0, 1.8, rgb(186, 184, 162));
            paint_px8(painter, cam, quad, 5.0, 4.2, 1.0, 1.8, rgb(186, 184, 162));
        }
        FaceDetail::WardenChest { core, rib } if is_front => {
            // Emissive teal soul heart behind bone ribs
            paint_px8(painter, cam, quad, 1.8, 1.8, 4.4, 4.2, core);
            paint_px8(painter, cam, quad, 1.2, 2.2, 5.6, 0.7, s(rib));
            paint_px8(painter, cam, quad, 1.2, 3.6, 5.6, 0.7, s(rib));
            paint_px8(painter, cam, quad, 1.2, 5.0, 5.6, 0.7, s(rib));
        }
        FaceDetail::SpiderEyes { eye } if is_front => {
            // 6 emissive crimson arachnid eyes
            for &(x, y, w, h) in &[
                (0.8f32, 2.6f32, 1.2f32, 1.1f32),
                (2.4, 2.6, 1.1, 1.1),
                (4.5, 2.6, 1.1, 1.1),
                (6.0, 2.6, 1.2, 1.1),
                (1.6, 4.4, 1.8, 1.5),
                (4.6, 4.4, 1.8, 1.5),
            ] {
                paint_px8(painter, cam, quad, x, y, w, h, eye);
            }
        }
        FaceDetail::GhastFace { happy } if is_front => {
            let dark = rgb(44, 46, 54);
            if happy {
                // Cheerful eyes + friendly smile + cyan lenses
                paint_px8(painter, cam, quad, 1.4, 3.4, 1.6, 1.0, dark);
                paint_px8(painter, cam, quad, 5.0, 3.4, 1.6, 1.0, dark);
                paint_px8(painter, cam, quad, 2.4, 5.4, 3.2, 0.9, rgb(168, 74, 86));
                paint_px8(painter, cam, quad, 1.2, 1.4, 2.2, 1.2, rgb(92, 212, 238));
                paint_px8(painter, cam, quad, 4.6, 1.4, 2.2, 1.2, rgb(92, 212, 238));
            } else {
                // Classic sad Ghast eyes + tears + crying O-mouth
                let tear = s(rgb(184, 190, 202));
                paint_px8(painter, cam, quad, 1.3, 3.0, 1.6, 1.3, dark);
                paint_px8(painter, cam, quad, 5.1, 3.0, 1.6, 1.3, dark);
                paint_px8(painter, cam, quad, 1.6, 4.3, 0.9, 1.8, tear);
                paint_px8(painter, cam, quad, 5.5, 4.3, 0.9, 1.8, tear);
                paint_px8(painter, cam, quad, 3.2, 5.0, 1.6, 1.8, rgb(118, 46, 52));
            }
        }
        FaceDetail::SlimeFace { dark } if is_front => {
            paint_px8(painter, cam, quad, 1.4, 2.6, 1.8, 1.8, s(dark));
            paint_px8(painter, cam, quad, 4.8, 2.8, 1.6, 1.6, s(dark));
            paint_px8(painter, cam, quad, 3.4, 5.2, 1.2, 1.2, s(dark));
        }
        FaceDetail::MagmaFace if is_front => {
            paint_px8(painter, cam, quad, 1.2, 3.2, 2.0, 1.4, rgb(255, 194, 48));
            paint_px8(painter, cam, quad, 4.8, 3.2, 2.0, 1.4, rgb(255, 194, 48));
            paint_px8(painter, cam, quad, 1.8, 3.5, 0.8, 0.8, rgb(255, 112, 28));
            paint_px8(painter, cam, quad, 5.4, 3.5, 0.8, 0.8, rgb(255, 112, 28));
        }
        FaceDetail::BlazeEyes if is_front => {
            paint_px8(painter, cam, quad, 1.2, 3.6, 2.0, 1.4, rgb(255, 244, 152));
            paint_px8(painter, cam, quad, 4.8, 3.6, 2.0, 1.4, rgb(255, 244, 152));
            paint_px8(painter, cam, quad, 1.8, 3.9, 0.8, 0.8, rgb(255, 255, 255));
            paint_px8(painter, cam, quad, 5.4, 3.9, 0.8, 0.8, rgb(255, 255, 255));
        }
        FaceDetail::GuardianEye { sclera, iris } if is_front => {
            paint_px8(painter, cam, quad, 2.0, 2.4, 4.0, 3.2, s(sclera));
            paint_px8(painter, cam, quad, 3.1, 3.1, 1.8, 1.8, iris);
            paint_px8(painter, cam, quad, 3.6, 3.6, 0.8, 0.8, rgb(32, 18, 22));
        }
        FaceDetail::SnowGolemFace if is_front => {
            let carved = rgb(44, 22, 10);
            paint_px8(painter, cam, quad, 1.4, 2.4, 1.6, 1.6, carved);
            paint_px8(painter, cam, quad, 5.0, 2.4, 1.6, 1.6, carved);
            paint_px8(painter, cam, quad, 1.6, 5.2, 4.8, 1.2, carved);
            paint_px8(painter, cam, quad, 2.8, 5.0, 0.9, 0.6, s(rgb(228, 128, 36)));
            paint_px8(painter, cam, quad, 4.4, 5.8, 0.9, 0.6, s(rgb(228, 128, 36)));
        }
        FaceDetail::PigSnout { nostril } if is_front => {
            paint_px8(painter, cam, quad, 1.4, 2.4, 1.6, 3.2, s(nostril));
            paint_px8(painter, cam, quad, 5.0, 2.4, 1.6, 3.2, s(nostril));
        }
        FaceDetail::PandaFace if is_front => {
            let black = s(rgb(32, 32, 36));
            paint_px8(painter, cam, quad, 0.9, 2.8, 2.2, 2.2, black);
            paint_px8(painter, cam, quad, 4.9, 2.8, 2.2, 2.2, black);
            paint_px8(painter, cam, quad, 1.6, 3.4, 0.8, 0.8, s(rgb(240, 240, 242)));
            paint_px8(painter, cam, quad, 5.6, 3.4, 0.8, 0.8, s(rgb(240, 240, 242)));
            paint_px8(painter, cam, quad, 3.1, 5.4, 1.8, 1.0, black);
        }
        FaceDetail::BeeBody => {
            let brown = s(rgb(58, 38, 22));
            if is_front {
                paint_px8(painter, cam, quad, 0.6, 2.6, 1.8, 2.6, brown);
                paint_px8(painter, cam, quad, 5.6, 2.6, 1.8, 2.6, brown);
                paint_px8(painter, cam, quad, 1.4, 2.8, 0.9, 1.0, rgb(124, 212, 240));
                paint_px8(painter, cam, quad, 5.7, 2.8, 0.9, 1.0, rgb(124, 212, 240));
            } else if is_side_x {
                // Iconic dark brown bee stripes along the sides
                paint_px8(painter, cam, quad, 2.2, 0.0, 1.5, 8.0, brown);
                paint_px8(painter, cam, quad, 5.0, 0.0, 1.6, 8.0, brown);
            }
        }
        FaceDetail::TntBand if is_horiz_side => {
            paint_px8(painter, cam, quad, 0.0, 2.7, 8.0, 2.6, s(rgb(236, 234, 228)));
            let ink = s(rgb(30, 28, 32));
            paint_px8(painter, cam, quad, 1.0, 3.3, 1.4, 1.4, ink);
            paint_px8(painter, cam, quad, 3.3, 3.3, 1.4, 1.4, ink);
            paint_px8(painter, cam, quad, 5.6, 3.3, 1.4, 1.4, ink);
        }
        FaceDetail::ChestLatch if is_horiz_side => {
            paint_px8(painter, cam, quad, 0.0, 2.5, 8.0, 0.5, s(rgb(64, 44, 22)));
            if is_front {
                paint_px8(painter, cam, quad, 3.2, 2.0, 1.6, 2.2, s(rgb(206, 212, 220)));
            }
        }
        FaceDetail::HazardStripes if face_id == 0 || face_id == 1 => {
            let stripe = s(rgb(32, 32, 36));
            for i in 0..4 {
                let x = 0.6 + i as f32 * 2.0;
                paint_px8(painter, cam, quad, x, 0.4, 0.95, 7.2, stripe);
            }
        }
        _ => {}
    }
}

/// Paints a complete 3D voxel model inside `rect` using Painter's algorithm + directional shading.
///
/// When `stage_mode` is `true`, also renders a subtle Blender-style isometric ground grid and
/// contact shadow directly beneath the model on its floor plane.
pub fn paint_voxel_preview(
    painter: &egui::Painter,
    rect: Rect,
    boxes: &[PreviewBox],
    yaw: f32,
    pitch: f32,
    stage_mode: bool,
) {
    if boxes.is_empty() || rect.width() < 8.0 || rect.height() < 8.0 {
        return;
    }

    let (bmin, bmax) = boxes_bounds(boxes);
    let fill_ratio = if stage_mode { 0.41 } else { 0.46 };
    let y_lift = if stage_mode { 0.02 } else { 0.0 };
    let cam = OrbitCamera::new(rect, yaw, pitch, bmin, bmax, fill_ratio, y_lift);
    let clipped = painter.with_clip_rect(rect.shrink(1.0));

    let cx = (bmin.x + bmax.x) * 0.5;
    let cz = (bmin.z + bmax.z) * 0.5;
    let floor_y = bmin.y;
    let span = ((bmax.x - bmin.x).max(bmax.z - bmin.z)).max(0.75);

    // 1. Subtle Blender-style isometric floor grid (stage mode only)
    if stage_mode {
        let half_grid = (span * 0.95).clamp(0.7, 3.2);
        let steps = 4i32;
        let step = (half_grid * 2.0) / (steps * 2) as f32;
        let grid_stroke = Stroke::new(0.85, Color32::from_rgb(46, 46, 46));
        let axis_x_stroke = Stroke::new(1.0, Color32::from_rgba_unmultiplied(150, 72, 72, 130));
        let axis_z_stroke = Stroke::new(1.0, Color32::from_rgba_unmultiplied(76, 114, 174, 135));

        for i in -steps..=steps {
            let offset = i as f32 * step;
            let a_z = cam.project(Vec3::new(cx + offset, floor_y, cz - half_grid));
            let b_z = cam.project(Vec3::new(cx + offset, floor_y, cz + half_grid));
            clipped.line_segment([a_z, b_z], if i == 0 { axis_z_stroke } else { grid_stroke });

            let a_x = cam.project(Vec3::new(cx - half_grid, floor_y, cz + offset));
            let b_x = cam.project(Vec3::new(cx + half_grid, floor_y, cz + offset));
            clipped.line_segment([a_x, b_x], if i == 0 { axis_x_stroke } else { grid_stroke });
        }
    }

    // 2. Soft contact shadow polygon projected onto the floor plane beneath the model
    {
        let rx = ((bmax.x - bmin.x) * 0.48).max(0.22);
        let rz = ((bmax.z - bmin.z) * 0.48).max(0.22);
        let segs = if stage_mode { 16 } else { 10 };
        let mut shadow_pts = Vec::with_capacity(segs);
        for i in 0..segs {
            let a = (i as f32 / segs as f32) * TAU;
            shadow_pts.push(cam.project(Vec3::new(cx + a.cos() * rx, floor_y, cz + a.sin() * rz)));
        }
        let shadow_alpha = if stage_mode { 86 } else { 64 };
        clipped.add(Shape::convex_polygon(
            shadow_pts,
            Color32::from_rgba_unmultiplied(10, 10, 12, shadow_alpha),
            Stroke::NONE,
        ));
    }

    // 3. Collect all front-facing cuboid faces & sort back-to-front (Painter's algorithm)
    struct RenderFace {
        depth: f32,
        quad: [Vec3; 4],
        face_id: u8,
        base_color: Color32,
        detail: FaceDetail,
        shade: f32,
    }

    let mut faces: Vec<RenderFace> = Vec::with_capacity(boxes.len() * 3);
    for bx in boxes {
        let corners = bx.corners();
        for &(i0, i1, i2, i3, face_id) in &CUBOID_FACES {
            let tl = corners[i0];
            let tr = corners[i1];
            let br = corners[i2];
            let bl = corners[i3];

            let normal = (bl - tl).cross(tr - tl).normalize_or_zero();
            if normal.length_squared() < 1e-6 {
                continue;
            }
            let face_center = (tl + tr + br + bl) * 0.25;
            let view_vec = cam.cam_pos - (face_center - cam.model_center);
            if normal.dot(view_vec) <= 0.0 {
                continue;
            }

            let shade = shade_factor_for_normal(normal);
            // Tiny outward bias resolves coplanar touching faces cleanly
            let depth = cam.depth(face_center + normal * 0.002);
            faces.push(RenderFace {
                depth,
                quad: [tl, tr, br, bl],
                face_id,
                base_color: bx.color,
                detail: bx.face_detail,
                shade,
            });
        }
    }

    faces.sort_by(|a, b| a.depth.total_cmp(&b.depth));

    let edge_w = if stage_mode { 0.7 } else { 0.55 };
    let edge_stroke = Stroke::new(edge_w, Color32::from_rgba_unmultiplied(16, 16, 18, 138));

    // 4. Draw shaded faces + perspective-correct pixel-art details + crisp dark-matte edges
    for f in faces {
        let pts = vec![
            cam.project(f.quad[0]),
            cam.project(f.quad[1]),
            cam.project(f.quad[2]),
            cam.project(f.quad[3]),
        ];
        let shaded = scale_rgb(f.base_color, f.shade);
        if f.detail == FaceDetail::None {
            clipped.add(Shape::convex_polygon(pts, shaded, edge_stroke));
        } else {
            clipped.add(Shape::convex_polygon(pts.clone(), shaded, Stroke::NONE));
            paint_face_detail(&clipped, &cam, f.quad, f.face_id, f.detail, f.shade);
            clipped.add(Shape::closed_line(pts, edge_stroke));
        }
    }
}

// =============================================================================
// Blender 4.2 Matte Asset Browser & Interactive 360° Turntable Preview UI
// =============================================================================

/// Action emitted when a user spawns an item from either the modal or docked Entity Library view.
enum LibrarySpawnClick {
    Static(&'static EntityLibraryEntry),
    CustomBbModel(usize),
}

/// Resolved target currently shown in the live 360° preview stage.
enum PreviewTarget<'a> {
    Static(&'static EntityLibraryEntry),
    CustomBbModel(&'a DynamicBbModelEntry),
}

impl<'a> PreviewTarget<'a> {
    fn id(&self) -> &str {
        match self {
            Self::Static(e) => e.id,
            Self::CustomBbModel(m) => m.id.as_str(),
        }
    }

    fn display_name(&self) -> &str {
        match self {
            Self::Static(e) => e.display_name,
            Self::CustomBbModel(m) => m.display_name.as_str(),
        }
    }

    fn category(&self) -> EntityLibraryCategory {
        match self {
            Self::Static(e) => e.category,
            Self::CustomBbModel(_) => EntityLibraryCategory::Models3D,
        }
    }

    fn summary(&self) -> String {
        match self {
            Self::Static(e) => e.summary.to_string(),
            Self::CustomBbModel(m) => {
                if m.has_texture {
                    format!("{} cubes · textured Blockbench .bbmodel", m.cube_count)
                } else {
                    format!("{} cubes · custom Blockbench .bbmodel", m.cube_count)
                }
            }
        }
    }

    fn to_spawn_click(&self) -> LibrarySpawnClick {
        match self {
            Self::Static(e) => LibrarySpawnClick::Static(e),
            Self::CustomBbModel(m) => LibrarySpawnClick::CustomBbModel(m.source_index),
        }
    }
}

fn resolve_preview_target<'a>(
    preview_id: Option<&str>,
    matches: &[&'static EntityLibraryEntry],
    custom_models: &'a [DynamicBbModelEntry],
) -> Option<PreviewTarget<'a>> {
    if let Some(pid) = preview_id {
        if let Some(m) = custom_models.iter().find(|c| c.id == pid) {
            return Some(PreviewTarget::CustomBbModel(m));
        }
        if let Some(&entry) = matches.iter().find(|e| e.id == pid) {
            return Some(PreviewTarget::Static(entry));
        }
    }
    if let Some(first_custom) = custom_models.first() {
        return Some(PreviewTarget::CustomBbModel(first_custom));
    }
    matches.first().copied().map(PreviewTarget::Static)
}

fn build_preview_geometry(
    state: &StudioState,
    target: &PreviewTarget<'_>,
) -> (Vec<PreviewBox>, [f32; 3]) {
    match target {
        PreviewTarget::Static(entry) => preview_model_for_entry(entry),
        PreviewTarget::CustomBbModel(item) => state
            .custom_models
            .get(item.source_index)
            .map(|placed| preview_model_for_custom_model(&placed.model))
            .unwrap_or_else(|| {
                (
                    vec![PreviewBox::new(
                        Vec3::new(-0.4, 0.0, -0.4),
                        Vec3::new(0.4, 0.8, 0.4),
                        theme::AMBER,
                    )],
                    [0.8, 0.8, 0.8],
                )
            }),
    }
}

fn category_pill_tone(cat: EntityLibraryCategory) -> PillTone {
    match cat {
        EntityLibraryCategory::HostileMobs => PillTone::Danger,
        EntityLibraryCategory::Models3D => PillTone::Warn,
        EntityLibraryCategory::NpcsAndVillagers | EntityLibraryCategory::PassiveAndAnimals => {
            PillTone::Success
        }
        _ => PillTone::Info,
    }
}

fn format_dims_badge(dims: [f32; 3]) -> String {
    let fmt = |v: f32| {
        let s = format!("{v:.2}");
        let trimmed = s.trim_end_matches('0').trim_end_matches('.');
        trimmed.to_string()
    };
    format!("{} × {} × {} blk", fmt(dims[0]), fmt(dims[1]), fmt(dims[2]))
}

/// Interactive Blender 4.2 matte 3D turntable preview stage (drag 360° to inspect before placing).
/// Returns an optional `(LibrarySpawnClick, Vec3)` when the user clicks Spawn or Spawn at Origin.
#[allow(clippy::too_many_arguments)]
fn draw_preview_stage(
    state: &mut StudioState,
    target: Option<&PreviewTarget<'_>>,
    primary_spawn_pos: Vec3,
    primary_label: &str,
    scope: &str,
    stage_height: f32,
    ui: &mut egui::Ui,
) -> Option<(LibrarySpawnClick, Vec3)> {
    let mut spawn_action: Option<(LibrarySpawnClick, Vec3)> = None;
    let origin_pos = Vec3::new(0.0, state.world_spawn.y, 0.0);
    let stage_bg = Color32::from_rgb(31, 31, 31); // #1F1F1F matte Blender viewport stage

    Frame::new()
        .fill(theme::BG_SURFACE)
        .stroke(Stroke::new(1.0, theme::BORDER_SUBTLE))
        .corner_radius(CornerRadius::same(theme::CORNER_RADIUS_U8))
        .inner_margin(Margin::same(7))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 5.0;

            let Some(target) = target else {
                state.entity_preview_request = None;
                let avail_w = ui.available_width().max(120.0);
                let (canvas_rect, _) = ui.allocate_exact_size(
                    Vec2::new(avail_w, stage_height.max(84.0)),
                    Sense::hover(),
                );
                ui.painter().rect(
                    canvas_rect,
                    CornerRadius::same(theme::CORNER_RADIUS_U8),
                    stage_bg,
                    Stroke::new(1.0, theme::BORDER_SUBTLE),
                    StrokeKind::Inside,
                );
                ui.painter().text(
                    canvas_rect.center(),
                    Align2::CENTER_CENTER,
                    "No entity selected",
                    FontId::proportional(11.0),
                    theme::TEXT_MUTED,
                );
                return;
            };

            let (boxes, dims) = build_preview_geometry(state, target);

            // 1. Live interactive 360° orbit canvas + top-right Reset View overlay
            let canvas_w = ui.available_width().max(120.0);
            let canvas_h = stage_height.clamp(92.0, 210.0);
            let (canvas_rect, canvas_resp) =
                ui.allocate_exact_size(Vec2::new(canvas_w, canvas_h), Sense::click_and_drag());

            let reset_btn_rect = Rect::from_min_size(
                Pos2::new(canvas_rect.right() - 62.0, canvas_rect.top() + 5.0),
                Vec2::new(57.0, 18.0),
            );
            let reset_resp = ui.interact(
                reset_btn_rect,
                ui.make_persistent_id((scope, "preview_reset_view")),
                Sense::click(),
            );

            let reset_clicked = reset_resp
                .clone()
                .on_hover_text("Reset 3D preview angle (or double-click viewport)")
                .clicked();
            let over_reset = reset_resp.hovered();

            if reset_clicked || (canvas_resp.double_clicked() && !over_reset) {
                state.entity_library.reset_preview_camera();
                ui.ctx().request_repaint();
            } else if canvas_resp.dragged() && !over_reset {
                ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
                let delta = ui.input(|i| i.pointer.delta());
                state.entity_library.preview_yaw =
                    (state.entity_library.preview_yaw - delta.x * 0.013).rem_euclid(TAU);
                state.entity_library.preview_pitch =
                    (state.entity_library.preview_pitch + delta.y * 0.012).clamp(-1.10, 1.25);
                ui.ctx().request_repaint();
            } else if canvas_resp.hovered() && !over_reset {
                ui.ctx().set_cursor_icon(CursorIcon::Grab);
            } else if state.entity_library.preview_auto_rotate {
                let dt = ui.input(|i| i.stable_dt).clamp(0.0, 0.05);
                if dt > 0.0 {
                    state.entity_library.preview_yaw =
                        (state.entity_library.preview_yaw + dt * 0.42).rem_euclid(TAU);
                    let delay_ms = if state.entity_preview_texture.is_some()
                        && state.entity_preview_is_real_gpu
                    {
                        8
                    } else {
                        33
                    };
                    ui.ctx()
                        .request_repaint_after(Duration::from_millis(delay_ms));
                }
            }

            // Request real GPU Minecraft 26.3 model render for the active entry at the current orbit angle
            let active_entry_id = target.id().to_string();
            let yaw = state.entity_library.preview_yaw;
            let pitch = state.entity_library.preview_pitch;
            state.entity_preview_request = Some((active_entry_id, yaw, pitch));

            // Paint matte viewport backdrop + real GPU MC 26.3 model (or software voxel fallback) + HUD badges
            if ui.is_rect_visible(canvas_rect) {
                let p = ui.painter();
                let border_col = if canvas_resp.dragged() && !over_reset {
                    theme::ACCENT_BLUE
                } else if canvas_resp.hovered() {
                    theme::BORDER_STRONG
                } else {
                    theme::BORDER_SUBTLE
                };
                p.rect_filled(
                    canvas_rect,
                    CornerRadius::same(theme::CORNER_RADIUS_U8),
                    stage_bg,
                );

                let using_real_gpu = if let Some(tex_id) = state.entity_preview_texture
                    && state.entity_preview_is_real_gpu
                {
                    let inner = canvas_rect.shrink(1.0);
                    let side = inner.width().min(inner.height()).max(1.0);
                    let stage_rect = Rect::from_center_size(inner.center(), Vec2::splat(side));
                    p.image(
                        tex_id,
                        stage_rect,
                        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                        Color32::WHITE,
                    );
                    true
                } else {
                    paint_voxel_preview(p, canvas_rect, &boxes, yaw, pitch, true);
                    false
                };

                p.rect_stroke(
                    canvas_rect,
                    CornerRadius::same(theme::CORNER_RADIUS_U8),
                    Stroke::new(1.0, border_col),
                    StrokeKind::Inside,
                );

                // Top-left crisp matte badge when displaying a real GPU Minecraft 26.3 model
                if using_real_gpu {
                    let tag_galley = p.layout_no_wrap(
                        "MC 26.3 Real Model".to_string(),
                        FontId::proportional(9.2),
                        theme::ACCENT_GREEN_BRIGHT,
                    );
                    let tag_size = tag_galley.size() + Vec2::new(10.0, 5.0);
                    let tag_rect = Rect::from_min_size(
                        Pos2::new(canvas_rect.left() + 6.0, canvas_rect.top() + 5.0),
                        tag_size,
                    );
                    if tag_rect.right() < reset_btn_rect.left() - 4.0 {
                        p.rect(
                            tag_rect,
                            CornerRadius::same(theme::CHIP_RADIUS_U8),
                            Color32::from_rgba_unmultiplied(24, 24, 24, 215),
                            Stroke::new(1.0, theme::BORDER_SUBTLE),
                            StrokeKind::Inside,
                        );
                        p.galley(
                            tag_rect.min + Vec2::new(5.0, 2.5),
                            tag_galley,
                            theme::ACCENT_GREEN_BRIGHT,
                        );
                    }
                }

                // Bottom-left matte dimensions pill (`0.6 × 1.95 × 0.6 blk`)
                let dims_text = format_dims_badge(dims);
                let dims_galley = p.layout_no_wrap(
                    dims_text,
                    FontId::monospace(9.5),
                    theme::TEXT_SECONDARY,
                );
                let pill_size = dims_galley.size() + Vec2::new(10.0, 5.0);
                let dims_rect = Rect::from_min_size(
                    Pos2::new(
                        canvas_rect.left() + 6.0,
                        canvas_rect.bottom() - pill_size.y - 6.0,
                    ),
                    pill_size,
                );
                p.rect(
                    dims_rect,
                    CornerRadius::same(theme::CHIP_RADIUS_U8),
                    Color32::from_rgba_unmultiplied(24, 24, 24, 210),
                    Stroke::new(1.0, theme::BORDER_SUBTLE),
                    StrokeKind::Inside,
                );
                p.galley(
                    dims_rect.min + Vec2::new(5.0, 2.5),
                    dims_galley,
                    theme::TEXT_SECONDARY,
                );

                // Bottom-right subtle orbit hint
                let hint_str = if canvas_resp.dragged() && !over_reset {
                    let yaw_deg = (state.entity_library.preview_yaw.to_degrees() % 360.0 + 360.0) % 360.0;
                    format!("{yaw_deg:.0}°")
                } else {
                    "Drag 360°".to_string()
                };
                p.text(
                    Pos2::new(canvas_rect.right() - 7.0, canvas_rect.bottom() - 8.0),
                    Align2::RIGHT_BOTTOM,
                    hint_str,
                    FontId::proportional(9.5),
                    theme::TEXT_MUTED,
                );

                // Top-right overlaid tiny `Reset View` button inside the preview stage corner
                let hov = over_reset;
                p.rect(
                    reset_btn_rect,
                    CornerRadius::same(theme::CHIP_RADIUS_U8),
                    if hov {
                        theme::BG_HOVER
                    } else {
                        Color32::from_rgba_unmultiplied(36, 36, 36, 215)
                    },
                    Stroke::new(
                        1.0,
                        if hov {
                            theme::BORDER_STRONG
                        } else {
                            theme::BORDER_SUBTLE
                        },
                    ),
                    StrokeKind::Inside,
                );
                let icon_rect = Rect::from_center_size(
                    Pos2::new(reset_btn_rect.left() + 10.0, reset_btn_rect.center().y),
                    Vec2::splat(10.0),
                );
                theme::paint_rotate_rings(
                    p,
                    icon_rect,
                    if hov { Color32::WHITE } else { theme::TEXT_SECONDARY },
                );
                p.text(
                    Pos2::new(reset_btn_rect.left() + 18.0, reset_btn_rect.center().y),
                    Align2::LEFT_CENTER,
                    "Reset",
                    FontId::proportional(9.8),
                    if hov { Color32::WHITE } else { theme::TEXT_SECONDARY },
                );
            }

            let _ = canvas_resp.on_hover_text(
                "Click and drag to orbit 360° · Double-click to reset view",
            );

            // 2. Entity title + calm category pill + canonical ID + summary
            ui.horizontal(|ui| {
                ui.add(
                    egui::Label::new(
                        RichText::new(target.display_name())
                            .strong()
                            .size(12.5)
                            .color(theme::TEXT_PRIMARY),
                    )
                    .truncate(),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    theme::status_pill(
                        ui,
                        target.category().pill_label(),
                        category_pill_tone(target.category()),
                    );
                });
            });

            ui.add(
                egui::Label::new(
                    RichText::new(target.id())
                        .monospace()
                        .size(10.0)
                        .color(theme::TEXT_MUTED),
                )
                .truncate(),
            );

            ui.label(
                RichText::new(target.summary())
                    .size(10.8)
                    .color(theme::TEXT_SECONDARY),
            );

            // 3. Primary & secondary Spawn CTAs
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                if theme::styled_button(ui, primary_label, ButtonRole::Primary)
                    .on_hover_text(format!(
                        "Place {} at ({:.1}, {:.1}, {:.1})",
                        target.display_name(),
                        primary_spawn_pos.x,
                        primary_spawn_pos.y,
                        primary_spawn_pos.z
                    ))
                    .clicked()
                {
                    spawn_action = Some((target.to_spawn_click(), primary_spawn_pos));
                }

                if theme::styled_button(ui, "At Origin", ButtonRole::Secondary)
                    .on_hover_text(format!(
                        "Place {} at World Origin ({:.1}, {:.1}, {:.1})",
                        target.display_name(),
                        origin_pos.x,
                        origin_pos.y,
                        origin_pos.z
                    ))
                    .clicked()
                {
                    spawn_action = Some((target.to_spawn_click(), origin_pos));
                }
            });
        });

    spawn_action
}

/// Renders a crisp Blender 4.2 matte graphite search bar matching `studio_ui_kit::search_filter_bar`
/// with optional focus request on modal open.
fn draw_matte_search_bar(
    ui: &mut egui::Ui,
    query: &mut String,
    hint: &str,
    request_focus: bool,
) {
    let total_w = ui.available_width().max(90.0);
    Frame::new()
        .fill(theme::BG_VOID)
        .stroke(Stroke::new(1.0, theme::BORDER_SUBTLE))
        .corner_radius(CornerRadius::same(theme::CORNER_RADIUS_U8))
        .inner_margin(Margin::symmetric(6, 3))
        .show(ui, |ui| {
            ui.set_width((total_w - 14.0).max(76.0));
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                let (icon_rect, _) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
                theme::paint_search(ui.painter(), icon_rect, theme::TEXT_MUTED);

                let clear_reserve = if query.is_empty() { 0.0 } else { 20.0 };
                let edit_w = (ui.available_width() - clear_reserve).max(40.0);
                let resp = ui.add(
                    egui::TextEdit::singleline(query)
                        .hint_text(RichText::new(hint).size(11.5).color(theme::TEXT_MUTED))
                        .frame(Frame::NONE)
                        .desired_width(edit_w),
                );
                if request_focus {
                    resp.request_focus();
                }

                if !query.is_empty() {
                    let (x_rect, x_resp) =
                        ui.allocate_exact_size(Vec2::splat(15.0), Sense::click());
                    let x_col = if x_resp.hovered() {
                        theme::TEXT_PRIMARY
                    } else {
                        theme::TEXT_MUTED
                    };
                    theme::paint_close_x(ui.painter(), x_rect.shrink(2.0), x_col);
                    if x_resp.on_hover_text("Clear search").clicked() {
                        query.clear();
                        resp.request_focus();
                    }
                }
            });
        });
}

/// Renders the **Floating Searchable Entity & 3D Model Library Modal** anchored to the 3D world point
/// stored in `state.entity_library.picker_open_at`, complete with interactive 360° 3D Preview Stage.
pub fn draw_entity_library_modal(state: &mut StudioState, ui: &egui::Ui) {
    let Some((world_pos, screen_pos)) = state.entity_library.picker_open_at else {
        return;
    };
    let ctx = ui.ctx();

    if ctx.input(|i| i.key_pressed(Key::Escape)) {
        state.close_entity_library_picker();
        return;
    }

    let opened_this_frame = state.entity_library.picker_opened_this_frame;
    state.entity_library.picker_opened_this_frame = false;

    let screen = ctx.content_rect();
    let modal_w = (screen.width() - 24.0).clamp(360.0, 720.0);
    let modal_h = (screen.height() - 24.0).clamp(320.0, 520.0);
    let anchor_x = screen_pos.x.clamp(
        screen.left() + 12.0,
        (screen.right() - modal_w - 12.0).max(screen.left() + 12.0),
    );
    let anchor_y = screen_pos.y.clamp(
        screen.top() + 12.0,
        (screen.bottom() - modal_h - 12.0).max(screen.top() + 12.0),
    );

    let mut close_after = false;
    let mut spawn_action: Option<(LibrarySpawnClick, Vec3)> = None;
    let mut selected_preview_id: Option<String> = None;

    let matches = search_entity_library(&state.entity_library.search, state.entity_library.category);
    let custom_models =
        collect_custom_bbmodels(state, &state.entity_library.search, state.entity_library.category);
    let total_shown = matches.len() + custom_models.len();

    let area_resp = Area::new(Id::unique("studio_entity_library_modal"))
        .order(Order::Foreground)
        .fixed_pos(Pos2::new(anchor_x, anchor_y))
        .interactable(true)
        .show(ctx, |ui| {
            Frame::new()
                .fill(theme::BG_PANEL)
                .stroke(Stroke::new(1.0, theme::BORDER_STRONG))
                .corner_radius(CornerRadius::same(theme::CORNER_RADIUS_U8))
                .inner_margin(Margin::same(10))
                .show(ui, |ui| {
                    let inner_w = modal_w - 20.0;
                    let inner_h = modal_h - 20.0;
                    ui.set_width(inner_w);
                    ui.set_min_height(inner_h);
                    ui.set_max_height(inner_h);
                    ui.spacing_mut().item_spacing.y = 6.0;

                    // Calm Blender matte header bar
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Entity & 3D Model Library")
                                .strong()
                                .size(12.5)
                                .color(theme::TEXT_PRIMARY),
                        );
                        ui.label(
                            RichText::new(format!(
                                "@ ({:.1}, {:.1}, {:.1})",
                                world_pos.x, world_pos.y, world_pos.z
                            ))
                            .monospace()
                            .size(10.5)
                            .color(theme::TEXT_MUTED),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if theme::icon_button(
                                ui,
                                20.0,
                                false,
                                true,
                                "Close Entity Library (Esc)",
                                theme::paint_close_x,
                            )
                            .clicked()
                            {
                                close_after = true;
                            }
                            ui.label(
                                RichText::new(format!("{total_shown} assets"))
                                    .monospace()
                                    .size(10.5)
                                    .color(theme::TEXT_SECONDARY),
                            );
                        });
                    });

                    // Search bar (auto-focused on open) + category tabs
                    let focus_now = state.entity_library.focus_search_next_frame;
                    state.entity_library.focus_search_next_frame = false;
                    draw_matte_search_bar(
                        ui,
                        &mut state.entity_library.search,
                        "Search 85+ entities, actors, 3D models, tags...",
                        focus_now,
                    );
                    draw_category_pills(&mut state.entity_library.category, ui);

                    let body_h = ui.available_height().max(150.0);
                    let active_preview_id = resolve_preview_target(
                        state.entity_library.preview_id.as_deref(),
                        &matches,
                        &custom_models,
                    )
                    .map(|t| t.id().to_string());

                    if inner_w >= 520.0 {
                        // Wide side-by-side Asset Browser (Catalog left | Live 360° Preview right)
                        let preview_w = (inner_w * 0.37).clamp(215.0, 260.0);
                        let list_w = (inner_w - preview_w - 8.0).max(220.0);

                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;

                            // Left column: scrollable visual thumbnail grid
                            ui.allocate_ui_with_layout(
                                Vec2::new(list_w, body_h),
                                Layout::top_down(Align::LEFT),
                                |ui| {
                                    egui::ScrollArea::vertical()
                                        .id_salt("entity_library_modal_scroll")
                                        .max_height(body_h)
                                        .auto_shrink([false, false])
                                        .show(ui, |ui| {
                                            if let Some(ev) = draw_recent_strip(
                                                state,
                                                active_preview_id.as_deref(),
                                                ui,
                                            ) {
                                                match ev {
                                                    CardInteraction::Preview(id) => {
                                                        selected_preview_id = Some(id);
                                                    }
                                                    CardInteraction::Spawn(click) => {
                                                        spawn_action = Some((click, world_pos));
                                                    }
                                                }
                                            }
                                            let grid_cols = if list_w >= 340.0 { 2 } else { 1 };
                                            if let Some(ev) = draw_entity_card_grid(
                                                state,
                                                &matches,
                                                &custom_models,
                                                active_preview_id.as_deref(),
                                                ui,
                                                grid_cols,
                                            ) {
                                                match ev {
                                                    CardInteraction::Preview(id) => {
                                                        selected_preview_id = Some(id);
                                                    }
                                                    CardInteraction::Spawn(click) => {
                                                        spawn_action = Some((click, world_pos));
                                                    }
                                                }
                                            }
                                        });
                                },
                            );

                            // Right column: Interactive 360° Turntable Preview + Spawn Options
                            ui.allocate_ui_with_layout(
                                Vec2::new(preview_w, body_h),
                                Layout::top_down(Align::LEFT),
                                |ui| {
                                    let resolved = resolve_preview_target(
                                        selected_preview_id
                                            .as_deref()
                                            .or(state.entity_library.preview_id.as_deref()),
                                        &matches,
                                        &custom_models,
                                    );
                                    if let Some(act) = draw_preview_stage(
                                        state,
                                        resolved.as_ref(),
                                        world_pos,
                                        "Spawn at Cursor",
                                        "modal",
                                        (body_h * 0.44).clamp(120.0, 178.0),
                                        ui,
                                    ) {
                                        spawn_action = Some(act);
                                    }
                                    ui.add_space(4.0);
                                    draw_spawn_options_bar(state, ui, true);
                                },
                            );
                        });
                    } else {
                        // Compact stacked fallback for narrow viewports
                        let resolved = resolve_preview_target(
                            state.entity_library.preview_id.as_deref(),
                            &matches,
                            &custom_models,
                        );
                        if let Some(act) = draw_preview_stage(
                            state,
                            resolved.as_ref(),
                            world_pos,
                            "Spawn at Cursor",
                            "modal_compact",
                            104.0,
                            ui,
                        ) {
                            spawn_action = Some(act);
                        }
                        draw_spawn_options_bar(state, ui, true);
                        let grid_h = ui.available_height().max(90.0);
                        egui::ScrollArea::vertical()
                            .id_salt("entity_library_modal_scroll")
                            .max_height(grid_h)
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                if let Some(ev) = draw_entity_card_grid(
                                    state,
                                    &matches,
                                    &custom_models,
                                    active_preview_id.as_deref(),
                                    ui,
                                    1,
                                ) {
                                    match ev {
                                        CardInteraction::Preview(id) => {
                                            selected_preview_id = Some(id);
                                        }
                                        CardInteraction::Spawn(click) => {
                                            spawn_action = Some((click, world_pos));
                                        }
                                    }
                                }
                            });
                    }
                });
        });

    if let Some(id) = selected_preview_id {
        state.entity_library.select_preview(id.clone());
        state.entity_preview_request = Some((
            id,
            state.entity_library.preview_yaw,
            state.entity_library.preview_pitch,
        ));
    }

    if let Some((click, target_pos)) = spawn_action {
        dispatch_library_click(state, click, target_pos);
        if !state.entity_library.keep_picker_open {
            state.close_entity_library_picker();
            return;
        }
    }

    if close_after {
        state.close_entity_library_picker();
        return;
    }

    // Dismiss when clicking outside the modal (ignoring the opening frame)
    if !opened_this_frame {
        let modal_rect = area_resp.response.rect;
        let clicked_outside = ctx.input(|i| {
            let pressed = i.pointer.any_pressed();
            let pos = i.pointer.interact_pos();
            pressed && pos.is_some_and(|p| !modal_rect.contains(p))
        });
        if clicked_outside {
            state.close_entity_library_picker();
        }
    }
}

/// Renders the permanent dockable **`Entity Library`** panel tab (docked alongside `Block Catalog`
/// in `Build`, `Animate`, and `Logic` workspaces) with interactive 360° 3D preview & thumbnail cards.
pub fn draw_entity_library_panel(state: &mut StudioState, ui: &mut egui::Ui) {
    let spawn_pos = state.entity_library_panel_spawn_pos();
    let matches = search_entity_library(&state.entity_library.search, state.entity_library.category);
    let custom_models =
        collect_custom_bbmodels(state, &state.entity_library.search, state.entity_library.category);
    let total_shown = matches.len() + custom_models.len();

    let mut spawn_action: Option<(LibrarySpawnClick, Vec3)> = None;
    let mut selected_preview_id: Option<String> = None;

    ui.spacing_mut().item_spacing.y = 5.0;

    // Calm Blender header + count
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("Entity Library")
                .strong()
                .size(12.5)
                .color(theme::TEXT_PRIMARY),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(
                RichText::new(format!("{total_shown}"))
                    .monospace()
                    .size(10.5)
                    .color(theme::TEXT_SECONDARY),
            )
            .on_hover_text(format!(
                "Showing {total_shown} matching entries out of {} built-in + custom models",
                ENTITY_LIBRARY.len()
            ));
        });
    });

    // Search bar & category tabs
    draw_matte_search_bar(
        ui,
        &mut state.entity_library.search,
        "Search entities, actors, 3D models...",
        false,
    );
    draw_category_pills(&mut state.entity_library.category, ui);

    let avail_w = ui.available_width();
    let active_preview_id = resolve_preview_target(
        state.entity_library.preview_id.as_deref(),
        &matches,
        &custom_models,
    )
    .map(|t| t.id().to_string());

    if avail_w >= 540.0 {
        // Wide dock: side-by-side Asset Grid (left) + Interactive 360° Turntable Preview (right)
        let preview_w = (avail_w * 0.38).clamp(215.0, 265.0);
        let list_w = (avail_w - preview_w - 8.0).max(200.0);
        let body_h = ui.available_height().max(180.0);

        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;

            ui.allocate_ui_with_layout(
                Vec2::new(list_w, body_h),
                Layout::top_down(Align::LEFT),
                |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt("entity_library_panel_scroll")
                        .max_height(body_h)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            if let Some(ev) =
                                draw_recent_strip(state, active_preview_id.as_deref(), ui)
                            {
                                match ev {
                                    CardInteraction::Preview(id) => selected_preview_id = Some(id),
                                    CardInteraction::Spawn(click) => {
                                        spawn_action = Some((click, spawn_pos));
                                    }
                                }
                            }
                            let cols = if list_w >= 440.0 {
                                3
                            } else if list_w >= 280.0 {
                                2
                            } else {
                                1
                            };
                            if let Some(ev) = draw_entity_card_grid(
                                state,
                                &matches,
                                &custom_models,
                                active_preview_id.as_deref(),
                                ui,
                                cols,
                            ) {
                                match ev {
                                    CardInteraction::Preview(id) => selected_preview_id = Some(id),
                                    CardInteraction::Spawn(click) => {
                                        spawn_action = Some((click, spawn_pos));
                                    }
                                }
                            }
                        });
                },
            );

            ui.allocate_ui_with_layout(
                Vec2::new(preview_w, body_h),
                Layout::top_down(Align::LEFT),
                |ui| {
                    let resolved = resolve_preview_target(
                        selected_preview_id
                            .as_deref()
                            .or(state.entity_library.preview_id.as_deref()),
                        &matches,
                        &custom_models,
                    );
                    if let Some(act) = draw_preview_stage(
                        state,
                        resolved.as_ref(),
                        spawn_pos,
                        "Spawn in Scene",
                        "panel_wide",
                        152.0,
                        ui,
                    ) {
                        spawn_action = Some(act);
                    }
                    ui.add_space(4.0);
                    draw_spawn_options_bar(state, ui, false);
                },
            );
        });
    } else {
        // Standard docked sidebar (240px–539px): Pinned Live 360° Preview at top + scrollable catalog below
        let resolved = resolve_preview_target(
            state.entity_library.preview_id.as_deref(),
            &matches,
            &custom_models,
        );
        if let Some(act) = draw_preview_stage(
            state,
            resolved.as_ref(),
            spawn_pos,
            "Spawn in Scene",
            "panel_sidebar",
            124.0,
            ui,
        ) {
            spawn_action = Some(act);
        }

        theme::collapsible_section(
            ui,
            "entity_library_panel_spawn_opts",
            "Spawn Options",
            None,
            false,
            |ui| {
                draw_spawn_options_bar(state, ui, false);
            },
        );

        let cols = if avail_w >= 330.0 { 2 } else { 1 };
        egui::ScrollArea::vertical()
            .id_salt("entity_library_panel_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if let Some(ev) = draw_recent_strip(state, active_preview_id.as_deref(), ui) {
                    match ev {
                        CardInteraction::Preview(id) => selected_preview_id = Some(id),
                        CardInteraction::Spawn(click) => {
                            spawn_action = Some((click, spawn_pos));
                        }
                    }
                }
                if let Some(ev) = draw_entity_card_grid(
                    state,
                    &matches,
                    &custom_models,
                    active_preview_id.as_deref(),
                    ui,
                    cols,
                ) {
                    match ev {
                        CardInteraction::Preview(id) => selected_preview_id = Some(id),
                        CardInteraction::Spawn(click) => {
                            spawn_action = Some((click, spawn_pos));
                        }
                    }
                }
            });
    }

    if let Some(id) = selected_preview_id {
        state.entity_library.select_preview(id.clone());
        state.entity_preview_request = Some((
            id,
            state.entity_library.preview_yaw,
            state.entity_library.preview_pitch,
        ));
    }

    if let Some((click, target_pos)) = spawn_action {
        dispatch_library_click(state, click, target_pos);
    }
}

/// Renders the Characters & Mobs view embedded inside the unified Creation Workbench,
/// reusing the real Entity Library catalog, 64×64 GPU thumbnails, and live 256×256 GPU
/// turntable preview (`entity_preview_texture` / `entity_preview_request`), spawning directly
/// at `spawn_pos`. Returns `true` when an entity/actor was spawned.
pub(crate) fn draw_characters_in_workbench(
    state: &mut StudioState,
    ui: &mut egui::Ui,
    spawn_pos: Vec3,
) -> bool {
    const CHARACTER_CATS: [EntityLibraryCategory; 6] = [
        EntityLibraryCategory::All,
        EntityLibraryCategory::AnimatedActors,
        EntityLibraryCategory::HostileMobs,
        EntityLibraryCategory::NpcsAndVillagers,
        EntityLibraryCategory::PassiveAndAnimals,
        EntityLibraryCategory::VehiclesAndObjects,
    ];

    let active_cat = if state.entity_library.category == EntityLibraryCategory::Models3D {
        EntityLibraryCategory::All
    } else {
        state.entity_library.category
    };

    let matches: Vec<&'static EntityLibraryEntry> =
        search_entity_library("", active_cat)
            .into_iter()
            .filter(|e| e.category != EntityLibraryCategory::Models3D)
            .collect();
    let empty_custom: Vec<DynamicBbModelEntry> = Vec::new();

    let mut spawn_action: Option<(LibrarySpawnClick, Vec3)> = None;
    let mut selected_preview_id: Option<String> = None;

    ui.spacing_mut().item_spacing.y = 5.0;

    // Compact character/mob sub-filter pills
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(3.0, 3.0);
        for cat in CHARACTER_CATS {
            let active = active_cat == cat;
            let btn = egui::Button::new(
                RichText::new(cat.pill_label())
                    .size(10.5)
                    .color(if active {
                        Color32::WHITE
                    } else {
                        theme::TEXT_SECONDARY
                    }),
            )
            .fill(if active {
                theme::ACCENT_BLUE
            } else {
                theme::BG_ELEVATED
            })
            .stroke(Stroke::new(
                1.0,
                if active {
                    Color32::from_rgb(106, 148, 212)
                } else {
                    theme::BORDER_SUBTLE
                },
            ))
            .corner_radius(CornerRadius::same(theme::CHIP_RADIUS_U8));

            if ui
                .add(btn)
                .on_hover_text(cat.full_label())
                .clicked()
            {
                state.entity_library.category = cat;
            }
        }
    });

    let avail_w = ui.available_width();
    let active_preview_id = resolve_preview_target(
        state.entity_library.preview_id.as_deref(),
        &matches,
        &empty_custom,
    )
    .map(|t| t.id().to_string());

    // Live 256×256 GPU turntable preview stage + 1-click Spawn button
    let resolved = resolve_preview_target(
        state.entity_library.preview_id.as_deref(),
        &matches,
        &empty_custom,
    );
    if let Some(act) = draw_preview_stage(
        state,
        resolved.as_ref(),
        spawn_pos,
        "Spawn at Anchor",
        "workbench_characters",
        126.0,
        ui,
    ) {
        spawn_action = Some(act);
    }

    theme::collapsible_section(
        ui,
        "workbench_chars_spawn_opts",
        "Spawn Options",
        None,
        false,
        |ui| {
            draw_spawn_options_bar(state, ui, false);
        },
    );

    let cols = if avail_w >= 330.0 { 2 } else { 1 };
    egui::ScrollArea::vertical()
        .id_salt("workbench_characters_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if let Some(ev) = draw_recent_strip(state, active_preview_id.as_deref(), ui) {
                match ev {
                    CardInteraction::Preview(id) => selected_preview_id = Some(id),
                    CardInteraction::Spawn(click) => {
                        spawn_action = Some((click, spawn_pos));
                    }
                }
            }
            if let Some(ev) = draw_entity_card_grid(
                state,
                &matches,
                &empty_custom,
                active_preview_id.as_deref(),
                ui,
                cols,
            ) {
                match ev {
                    CardInteraction::Preview(id) => selected_preview_id = Some(id),
                    CardInteraction::Spawn(click) => {
                        spawn_action = Some((click, spawn_pos));
                    }
                }
            }
        });

    if let Some(id) = selected_preview_id {
        state.entity_library.select_preview(id.clone());
        state.entity_preview_request = Some((
            id,
            state.entity_library.preview_yaw,
            state.entity_library.preview_pitch,
        ));
    }

    if let Some((click, target_pos)) = spawn_action {
        dispatch_library_click(state, click, target_pos);
        true
    } else {
        false
    }
}

fn dispatch_library_click(state: &mut StudioState, click: LibrarySpawnClick, world_pos: Vec3) {
    match click {
        LibrarySpawnClick::Static(entry) => state.spawn_from_entity_library(entry, world_pos),
        LibrarySpawnClick::CustomBbModel(source_idx) => {
            let _ = state.spawn_custom_model_clone_at(source_idx, world_pos);
        }
    }
}

fn draw_category_pills(active_cat: &mut EntityLibraryCategory, ui: &mut egui::Ui) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(3.0, 3.0);
        for cat in EntityLibraryCategory::ALL {
            let active = *active_cat == cat;
            let btn = egui::Button::new(
                RichText::new(cat.pill_label())
                    .size(10.5)
                    .color(if active {
                        Color32::WHITE
                    } else {
                        theme::TEXT_SECONDARY
                    }),
            )
            .fill(if active {
                theme::ACCENT_BLUE
            } else {
                theme::BG_ELEVATED
            })
            .stroke(Stroke::new(
                1.0,
                if active {
                    Color32::from_rgb(106, 148, 212)
                } else {
                    theme::BORDER_SUBTLE
                },
            ))
            .corner_radius(CornerRadius::same(theme::CHIP_RADIUS_U8));

            if ui
                .add(btn)
                .on_hover_text(format!(
                    "{} ({} built-in)",
                    cat.full_label(),
                    count_in_category(cat)
                ))
                .clicked()
            {
                *active_cat = cat;
            }
        }
    });
}

fn draw_spawn_options_bar(state: &mut StudioState, ui: &mut egui::Ui, show_keep_open: bool) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(8.0, 4.0);
        ui.checkbox(&mut state.entity_library.spawn_no_ai, "NoAI / Static")
            .on_hover_text(
                "Spawn real Minecraft entities frozen (NoAI) for staging & NPCs; uncheck for live AI",
            );
        ui.checkbox(
            &mut state.entity_library.attach_talk_trigger,
            "+ [F] Talk NPC",
        )
        .on_hover_text(
            "Automatically attach an interactive [F] Talk trigger at the spawn coordinate",
        );
        if show_keep_open {
            ui.checkbox(&mut state.entity_library.keep_picker_open, "Keep Open")
                .on_hover_text("Keep the picker open after placing to stamp multiple entities");
        }
    });

    ui.horizontal(|ui| {
        ui.small(RichText::new("Name:").color(theme::TEXT_MUTED));
        ui.add(
            egui::TextEdit::singleline(&mut state.entity_library.custom_name)
                .desired_width(ui.available_width().max(80.0))
                .hint_text("Optional custom nametag..."),
        );
    });
}

enum CardInteraction {
    Preview(String),
    Spawn(LibrarySpawnClick),
}

/// Renders a compact calm-matte "Recent" chip row when search is empty (click to preview, double-click to place).
fn draw_recent_strip(
    state: &StudioState,
    active_preview_id: Option<&str>,
    ui: &mut egui::Ui,
) -> Option<CardInteraction> {
    if !state.entity_library.search.trim().is_empty() || state.entity_library.recent_ids.is_empty()
    {
        return None;
    }

    let recent_entries: Vec<&'static EntityLibraryEntry> = state
        .entity_library
        .recent_ids
        .iter()
        .filter_map(|id| find_entry_by_id(id))
        .filter(|e| {
            state.entity_library.category == EntityLibraryCategory::All
                || e.category == state.entity_library.category
        })
        .collect();

    if recent_entries.is_empty() {
        return None;
    }

    let mut action: Option<CardInteraction> = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
        ui.small(RichText::new("Recent:").color(theme::TEXT_MUTED));
        for entry in recent_entries {
            let selected = active_preview_id == Some(entry.id);
            let btn = egui::Button::new(
                RichText::new(entry.display_name)
                    .size(10.5)
                    .color(if selected {
                        Color32::WHITE
                    } else {
                        theme::TEXT_PRIMARY
                    }),
            )
            .fill(if selected {
                theme::ACCENT_BLUE
            } else {
                theme::BG_SURFACE
            })
            .stroke(Stroke::new(
                1.0,
                if selected {
                    Color32::from_rgb(106, 148, 212)
                } else {
                    theme::BORDER_SUBTLE
                },
            ))
            .corner_radius(CornerRadius::same(theme::CHIP_RADIUS_U8));

            let resp = ui.add(btn).on_hover_text(format!(
                "{} ({})\nClick to preview · Double-click to place",
                entry.display_name, entry.id
            ));
            if resp.double_clicked() {
                action = Some(CardInteraction::Spawn(LibrarySpawnClick::Static(entry)));
            } else if resp.clicked() {
                action = Some(CardInteraction::Preview(entry.id.to_string()));
            }
        }
    });
    ui.add_space(3.0);
    action
}

fn draw_entity_card_grid(
    state: &mut StudioState,
    entries: &[&'static EntityLibraryEntry],
    custom_models: &[DynamicBbModelEntry],
    active_preview_id: Option<&str>,
    ui: &mut egui::Ui,
    cols: usize,
) -> Option<CardInteraction> {
    if entries.is_empty() && custom_models.is_empty() {
        ui.add_space(16.0);
        ui.vertical_centered(|ui| {
            ui.label(
                RichText::new("No matching entities or 3D models.")
                    .color(theme::TEXT_SECONDARY),
            );
            ui.small(
                RichText::new("Try searching 'warden', 'villager', 'steve', 'crate', or 'boat'.")
                    .color(theme::TEXT_MUTED),
            );
        });
        return None;
    }

    let cols = cols.max(1);
    let spacing = 5.0f32;
    let total_w = ui.available_width().max(120.0);
    let card_w = ((total_w - spacing * (cols.saturating_sub(1) as f32) - 4.0) / cols as f32)
        .max(118.0);
    let card_h = 52.0f32;

    let mut action: Option<CardInteraction> = None;
    let placed_models = &state.custom_models;
    let thumb_textures = &state.entity_thumbnail_textures;
    let thumb_requests = &mut state.entity_thumbnail_requests;

    // 1. Custom loaded `.bbmodel` models (real GPU thumbnail or 3D box preview from CustomModel!)
    if !custom_models.is_empty() {
        ui.small(
            RichText::new(format!("Loaded .bbmodel Assets ({})", custom_models.len()))
                .strong()
                .color(theme::TEXT_SECONDARY),
        );
        for row in custom_models.chunks(cols) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = spacing;
                for item in row {
                    let summary = if item.has_texture {
                        format!("{} cubes · textured .bbmodel", item.cube_count)
                    } else {
                        format!("{} cubes · custom .bbmodel", item.cube_count)
                    };
                    let selected = active_preview_id == Some(item.id.as_str());
                    let model_ref = placed_models.get(item.source_index).map(|p| &p.model);
                    let thumb_tex = thumb_textures.get(&item.id).copied();
                    let ev = draw_library_card(
                        ui,
                        Vec2::new(card_w, card_h),
                        &item.display_name,
                        &item.id,
                        &summary,
                        EntityLibraryCategory::Models3D,
                        selected,
                        thumb_tex,
                        thumb_requests,
                        || {
                            model_ref
                                .map(|m| preview_model_for_custom_model(m).0)
                                .unwrap_or_else(|| {
                                    vec![PreviewBox::new(
                                        Vec3::new(-0.4, 0.0, -0.4),
                                        Vec3::new(0.4, 0.8, 0.4),
                                        theme::AMBER,
                                    )]
                                })
                        },
                    );
                    match ev {
                        Some(CardClickKind::Select) => {
                            action = Some(CardInteraction::Preview(item.id.clone()));
                        }
                        Some(CardClickKind::QuickSpawn) => {
                            action = Some(CardInteraction::Spawn(
                                LibrarySpawnClick::CustomBbModel(item.source_index),
                            ));
                        }
                        None => {}
                    }
                }
            });
            ui.add_space(2.0);
        }
        if !entries.is_empty() {
            ui.add_space(4.0);
        }
    }

    // 2. Built-in 85+ catalog entries with real GPU 64×64 thumbnails (or voxel fallback)
    for row in entries.chunks(cols) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = spacing;
            for entry in row {
                let selected = active_preview_id == Some(entry.id);
                let thumb_tex = thumb_textures.get(entry.id).copied();
                let ev = draw_library_card(
                    ui,
                    Vec2::new(card_w, card_h),
                    entry.display_name,
                    entry.id,
                    entry.summary,
                    entry.category,
                    selected,
                    thumb_tex,
                    thumb_requests,
                    || preview_model_for_entry(entry).0,
                );
                match ev {
                    Some(CardClickKind::Select) => {
                        action = Some(CardInteraction::Preview(entry.id.to_string()));
                    }
                    Some(CardClickKind::QuickSpawn) => {
                        action = Some(CardInteraction::Spawn(LibrarySpawnClick::Static(entry)));
                    }
                    None => {}
                }
            }
        });
        ui.add_space(2.0);
    }

    action
}

enum CardClickKind {
    Select,
    QuickSpawn,
}

/// Paints a calm Blender 4.2 Asset Browser card with a live 38×38 real GPU MC 26.3 thumbnail
/// (falling back seamlessly to the 3D voxel thumbnail until cached), bold name, muted ID,
/// inline `+` quick-spawn vector icon, and steel-blue `#4772B3` selection state.
///
/// Single-clicking selects the entity into the Live 360° Preview Stage; double-clicking or clicking
/// the `+` button places it directly into the scene.
#[allow(clippy::too_many_arguments)]
fn draw_library_card(
    ui: &mut egui::Ui,
    size: Vec2,
    display_name: &str,
    id: &str,
    summary: &str,
    category: EntityLibraryCategory,
    selected: bool,
    thumb_tex: Option<egui::TextureId>,
    thumb_requests: &mut Vec<String>,
    build_boxes: impl FnOnce() -> Vec<PreviewBox>,
) -> Option<CardClickKind> {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());

    // Inline quick-spawn `+` button rect on right edge of card
    let plus_size = 20.0;
    let plus_rect = Rect::from_center_size(
        Pos2::new(rect.right() - 15.0, rect.center().y),
        Vec2::splat(plus_size),
    );
    let plus_resp = ui.interact(
        plus_rect,
        ui.make_persistent_id(("entity_card_spawn_plus", id)),
        Sense::click(),
    );

    let hovered = resp.hovered() || plus_resp.hovered();

    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let bg = if selected {
            Color32::from_rgb(44, 55, 70) // calm matte steel-blue selection tint
        } else if hovered {
            theme::BG_HOVER
        } else {
            theme::BG_SURFACE
        };
        let border = if selected {
            Stroke::new(1.0, theme::ACCENT_BLUE)
        } else if hovered {
            Stroke::new(1.0, theme::BORDER_STRONG)
        } else {
            Stroke::new(1.0, theme::BORDER_SUBTLE)
        };

        p.rect(
            rect,
            CornerRadius::same(theme::CORNER_RADIUS_U8),
            bg,
            border,
            StrokeKind::Inside,
        );

        // Crisp 38×38 matte viewport thumbnail square (real GPU MC 26.3 texture or voxel fallback)
        let thumb_size = (size.y - 12.0).clamp(34.0, 40.0);
        let thumb_rect = Rect::from_min_size(
            Pos2::new(rect.left() + 6.0, rect.center().y - thumb_size * 0.5),
            Vec2::splat(thumb_size),
        );
        p.rect_filled(
            thumb_rect,
            CornerRadius::same(theme::CHIP_RADIUS_U8),
            Color32::from_rgb(31, 31, 31),
        );
        if let Some(tex_id) = thumb_tex {
            p.image(
                tex_id,
                thumb_rect.shrink(1.0),
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                Color32::WHITE,
            );
        } else {
            if thumb_requests.len() < 96 && !thumb_requests.iter().any(|req| req == id) {
                thumb_requests.push(id.to_string());
            }
            let boxes = build_boxes();
            paint_voxel_preview(
                p,
                thumb_rect,
                &boxes,
                DEFAULT_PREVIEW_YAW,
                DEFAULT_PREVIEW_PITCH,
                false,
            );
        }
        p.rect_stroke(
            thumb_rect,
            CornerRadius::same(theme::CHIP_RADIUS_U8),
            Stroke::new(1.0, theme::BORDER_SUBTLE),
            StrokeKind::Inside,
        );

        // Text metadata cleanly clipped between thumbnail and `+` button
        let text_left = thumb_rect.right() + 7.0;
        let text_right = (plus_rect.left() - 5.0).max(text_left + 16.0);
        let text_clip = Rect::from_min_max(
            Pos2::new(text_left, rect.top() + 3.0),
            Pos2::new(text_right, rect.bottom() - 3.0),
        );
        let clipped = p.with_clip_rect(text_clip);

        clipped.text(
            Pos2::new(text_left, rect.top() + 9.0),
            Align2::LEFT_TOP,
            display_name,
            FontId::proportional(11.5),
            if selected || hovered {
                Color32::WHITE
            } else {
                theme::TEXT_PRIMARY
            },
        );

        let short_id = id.split_once(':').map(|(_, r)| r).unwrap_or(id);
        clipped.text(
            Pos2::new(text_left, rect.top() + 24.0),
            Align2::LEFT_TOP,
            short_id,
            FontId::monospace(9.5),
            if selected {
                Color32::from_rgb(166, 198, 240)
            } else {
                theme::TEXT_MUTED
            },
        );

        clipped.text(
            Pos2::new(text_left, rect.bottom() - 13.0),
            Align2::LEFT_TOP,
            summary,
            FontId::proportional(9.5),
            theme::TEXT_SECONDARY,
        );

        // Crisp matte `+` quick-spawn icon button
        let plus_hov = plus_resp.hovered();
        let plus_fill = if plus_hov {
            theme::ACCENT_BLUE
        } else if selected || hovered {
            theme::BG_ELEVATED
        } else {
            Color32::from_rgb(54, 54, 54)
        };
        let plus_border = if plus_hov {
            Color32::from_rgb(112, 156, 220)
        } else {
            theme::BORDER_SUBTLE
        };
        p.rect(
            plus_rect,
            CornerRadius::same(theme::CHIP_RADIUS_U8),
            plus_fill,
            Stroke::new(1.0, plus_border),
            StrokeKind::Inside,
        );
        theme::paint_plus(
            p,
            plus_rect.shrink(4.5),
            if plus_hov {
                Color32::WHITE
            } else {
                theme::TEXT_SECONDARY
            },
        );
    }

    let plus_clicked = plus_resp
        .on_hover_text(format!("Quick-spawn {display_name} into scene"))
        .clicked();
    let double_clicked = resp.double_clicked();
    let clicked = resp.clicked();

    let _ = resp.on_hover_text(format!(
        "{display_name}\nID: {id}\nCategory: {}\n{summary}\n\nClick to preview 360° · Double-click or '+' to place",
        category.full_label()
    ));

    if plus_clicked || double_clicked {
        Some(CardClickKind::QuickSpawn)
    } else if clicked {
        Some(CardClickKind::Select)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::{Selection, StudioCommand, StudioTab, Workspace};
    use std::collections::BTreeSet;
    use studio_gameplay::InteractionKind;

    #[test]
    fn catalog_contains_70_plus_unique_entries_covering_all_six_categories() {
        assert!(
            ENTITY_LIBRARY.len() >= 75,
            "expected at least 75 catalog entries, found {}",
            ENTITY_LIBRARY.len()
        );

        let mut ids = BTreeSet::new();
        for entry in ENTITY_LIBRARY {
            assert!(
                ids.insert(entry.id),
                "duplicate entity library ID detected: {}",
                entry.id
            );
            assert!(!entry.display_name.is_empty());
            assert!(!entry.summary.is_empty());
            assert!(!entry.tags.is_empty());
            assert_ne!(entry.category, EntityLibraryCategory::All);
        }

        for cat in EntityLibraryCategory::CONCRETE {
            let count = count_in_category(cat);
            assert!(
                count >= 6,
                "category {:?} should have at least 6 entries, got {count}",
                cat
            );
        }
        assert_eq!(count_in_category(EntityLibraryCategory::AnimatedActors), 9);
        assert_eq!(count_in_category(EntityLibraryCategory::Models3D), 8);
        assert_eq!(count_in_category(EntityLibraryCategory::HostileMobs), 32);
        assert_eq!(count_in_category(EntityLibraryCategory::NpcsAndVillagers), 6);
        assert_eq!(
            count_in_category(EntityLibraryCategory::PassiveAndAnimals),
            24
        );
        assert_eq!(
            count_in_category(EntityLibraryCategory::VehiclesAndObjects),
            6
        );
    }

    #[test]
    fn search_ranking_finds_expected_top_matches() {
        for (query, expected_id) in [
            ("warden", "minecraft:warden"),
            ("creeper", "minecraft:creeper"),
            ("villager", "minecraft:villager"),
            ("steve", "actor:steve"),
            ("relic", "prop:golden_relic"),
            ("medkit", "prop:medkit"),
            ("happy ghast", "minecraft:happy_ghast"),
        ] {
            let results = search_entity_library(query, EntityLibraryCategory::All);
            assert!(
                !results.is_empty(),
                "search for '{query}' returned no results"
            );
            assert_eq!(
                results[0].id, expected_id,
                "expected top hit for '{query}' to be '{expected_id}', got '{}'",
                results[0].id
            );
        }

        // Category filtering strictly limits results
        let hostile_steve = search_entity_library("steve", EntityLibraryCategory::HostileMobs);
        assert!(hostile_steve.is_empty());
        let actor_steve = search_entity_library("steve", EntityLibraryCategory::AnimatedActors);
        assert_eq!(actor_steve.len(), 1);
    }

    #[test]
    fn opening_picker_and_spawning_dispatches_commands_actors_props_and_options() {
        let mut state = StudioState::default();
        let target = Vec3::new(14.5, 65.0, -8.25);

        state.open_entity_library_picker(target, Pos2::new(320.0, 220.0));
        assert_eq!(
            state.entity_library.picker_open_at,
            Some((target, Pos2::new(320.0, 220.0)))
        );

        // 1. Spawn real MC entity with custom name + NoAI=true + attach_talk_trigger=true
        state.entity_library.custom_name = "Vault Keeper".to_string();
        state.entity_library.spawn_no_ai = true;
        state.entity_library.attach_talk_trigger = true;
        let villager = find_entry_by_id("minecraft:villager").expect("villager entry");
        let prev_interactions = state.npc_world.interactions.len();
        state.spawn_from_entity_library(villager, target);

        let cmds = state.take_commands();
        assert!(cmds.iter().any(|c| matches!(
            c,
            StudioCommand::SummonEntityEx {
                kind,
                custom_name,
                pos,
                no_ai: true,
                attach_dialogue: true,
            } if kind == "minecraft:villager"
                && custom_name.as_deref() == Some("Vault Keeper")
                && (*pos - target).length() < 1e-4
        )));
        assert_eq!(state.npc_world.interactions.len(), prev_interactions + 1);
        assert!(matches!(
            &state.npc_world.interactions.last().unwrap().kind,
            InteractionKind::NpcTalk { npc_name } if npc_name == "Vault Keeper"
        ));
        assert_eq!(
            state.entity_library.recent_ids.first().map(String::as_str),
            Some("minecraft:villager")
        );

        // 2. Spawn live-AI hostile mob without talk trigger
        state.entity_library.custom_name.clear();
        state.entity_library.spawn_no_ai = false;
        state.entity_library.attach_talk_trigger = false;
        let warden = find_entry_by_id("minecraft:warden").expect("warden entry");
        let interactions_before = state.npc_world.interactions.len();
        state.spawn_from_entity_library(warden, target);
        let cmds = state.take_commands();
        assert!(cmds.iter().any(|c| matches!(
            c,
            StudioCommand::SummonEntityEx {
                kind,
                custom_name: None,
                pos,
                no_ai: false,
                attach_dialogue: false,
            } if kind == "minecraft:warden" && (*pos - target).length() < 1e-4
        )));
        assert_eq!(state.npc_world.interactions.len(), interactions_before);

        // 3. Spawn Animated Actor (e.g. Efe)
        let actors_before = state.sequence.actors.len();
        let efe = find_entry_by_id("actor:efe").expect("efe entry");
        state.spawn_from_entity_library(efe, target);
        assert_eq!(state.sequence.actors.len(), actors_before + 1);
        assert_eq!(state.sequence.actors[actors_before].skin_name, "efe");
        assert!(matches!(
            state.selection,
            Selection::ActorBone { actor, .. } if actor == actors_before
        ));

        // 4. Spawn Built-in 3D Prop (e.g. Ammo Box)
        let models_before = state.custom_models.len();
        let ammo = find_entry_by_id("prop:ammo_box").expect("ammo box entry");
        state.spawn_from_entity_library(ammo, target);
        assert_eq!(state.custom_models.len(), models_before + 1);
        assert_eq!(state.custom_models[models_before].model.name, "Ammo Box");
        assert_eq!(state.selection, Selection::CustomModel(models_before));
    }

    #[test]
    fn preview_model_for_entry_covers_every_catalog_item_with_valid_cuboids_and_dimensions() {
        assert_eq!(ENTITY_LIBRARY.len(), 85);
        for entry in ENTITY_LIBRARY {
            let (boxes, dims) = preview_model_for_entry(entry);
            assert!(
                boxes.len() >= 2,
                "expected multi-cuboid voxel silhouette (>= 2 boxes) for '{}', got {}",
                entry.id,
                boxes.len()
            );
            for (axis, &d) in dims.iter().enumerate() {
                assert!(
                    d.is_finite() && d > 0.0,
                    "invalid dimension axis {axis} ({d}) for '{}'",
                    entry.id
                );
            }
            for (idx, b) in boxes.iter().enumerate() {
                let ext = b.max - b.min;
                assert!(
                    ext.x > 0.0 && ext.y > 0.0 && ext.z > 0.0 && ext.is_finite(),
                    "invalid PreviewBox #{idx} extent {:?} for '{}'",
                    ext,
                    entry.id
                );
                for corner in b.corners() {
                    assert!(
                        corner.is_finite(),
                        "non-finite corner {:?} in box #{idx} for '{}'",
                        corner,
                        entry.id
                    );
                }
            }
        }
    }

    #[test]
    fn preview_model_for_custom_model_uses_real_bbmodel_geometry_and_embedded_texture() {
        let mut model = build_builtin_prop_model(BuiltinPropKind::GoldenRelic);
        let (boxes, dims) = preview_model_for_custom_model(&model);
        assert_eq!(boxes.len(), model.cubes.len());
        assert!(dims[0] > 0.3 && dims[1] > 0.5 && dims[2] > 0.3);

        // Attach a solid teal embedded texture + UV rect to verify texture color sampling
        model.embedded_texture = Some(EmbeddedTexture {
            name: "test_tex".to_string(),
            width: 4,
            height: 4,
            rgba: [40u8, 200, 180, 255].repeat(16),
        });
        model.cubes[0].face_uvs = Some([[0.0, 0.0, 1.0, 1.0]; 6]);
        let (tex_boxes, _) = preview_model_for_custom_model(&model);
        assert_eq!(tex_boxes[0].color, Color32::from_rgb(40, 200, 180));
    }

    #[test]
    fn headless_egui_renders_both_entity_library_modal_and_panel() {
        let ctx = egui::Context::default();
        let mut state = StudioState::default();
        let target = Vec3::new(4.0, 64.0, -6.0);

        // Verify Build workspace docks the unified Creation Workbench and EntityLibrary remains
        // dockable on demand in every workspace via `toggle_or_focus_tab`.
        state.set_workspace(Workspace::Build);
        assert!(state.dock_state.find_tab(&StudioTab::Workbench).is_some());
        state.toggle_or_focus_tab(StudioTab::EntityLibrary);
        assert!(state.dock_state.find_tab(&StudioTab::EntityLibrary).is_some());

        // Seed recent IDs + custom .bbmodel to exercise all UI paths
        state.entity_library.record_recent("minecraft:warden");
        state.entity_library.record_recent("actor:steve");
        let mut custom = crate::ui::build_builtin_prop_model(BuiltinPropKind::SciFiCrate);
        custom.name = "Custom Hoverbike".to_string();
        state.custom_models.push(crate::ui::PlacedModel {
            model: custom,
            position: target,
            rotation_deg: Vec3::ZERO,
            scale: 1.0,
            source_path: None,
            texture_slot: Some("hoverbike_tex".to_string()),
            parent_track: studio_timeline::ParentConstraintTrack::default(),
            transform_track: studio_timeline::ObjectTransformTrack::default(),
            bone_tracks: BTreeMap::new(),
        });

        state.open_entity_library_picker(target, Pos2::new(260.0, 140.0));

        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 760.0))),
            ..Default::default()
        };

        // Render docked panel + floating modal across empty & filtered queries
        for query in ["", "warden", "hoverbike", "zzznomatch"] {
            state.entity_library.search = query.to_string();
            let mut out = ctx.run_ui(raw.clone(), |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    draw_entity_library_panel(&mut state, ui);
                });
                draw_entity_library_modal(&mut state, ui);
            });
            out.textures_delta.clear();
        }
    }

    #[test]
    fn headless_3d_preview_renders_across_narrow_sidebar_wide_panel_and_orbit_angles() {
        let ctx = egui::Context::default();
        let mut state = StudioState::default();
        let target = Vec3::new(2.0, 64.0, -3.0);

        let mut custom = build_builtin_prop_model(BuiltinPropKind::Pedestal);
        custom.name = "Hero Statue".to_string();
        state.custom_models.push(crate::ui::PlacedModel {
            model: custom,
            position: target,
            rotation_deg: Vec3::ZERO,
            scale: 1.0,
            source_path: None,
            texture_slot: Some("statue_tex".to_string()),
            parent_track: studio_timeline::ParentConstraintTrack::default(),
            transform_track: studio_timeline::ObjectTransformTrack::default(),
            bone_tracks: BTreeMap::new(),
        });

        // Exercise narrow sidebar (280px), wide dock (640px), and floating modal at varied 360° orbit angles
        let cases = [
            ("minecraft:creeper", 0.62f32, 0.34f32, 280.0f32),
            ("minecraft:warden", 2.40, -0.45, 640.0),
            ("minecraft:ender_dragon", 4.10, 0.72, 360.0),
            ("actor:alex", 5.50, 0.20, 280.0),
            ("minecraft:tnt_minecart", 1.15, 0.55, 640.0),
            ("bbmodel:hero_statue", 0.85, 0.30, 640.0),
        ];

        state.open_entity_library_picker(target, Pos2::new(120.0, 80.0));

        for (preview_id, yaw, pitch, panel_w) in cases {
            state.entity_library.select_preview(preview_id);
            state.entity_library.preview_yaw = yaw;
            state.entity_library.preview_pitch = pitch;

            let raw = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 780.0))),
                ..Default::default()
            };
            let mut out = ctx.run_ui(raw, |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    ui.allocate_ui(Vec2::new(panel_w, 720.0), |ui| {
                        draw_entity_library_panel(&mut state, ui);
                    });
                });
                draw_entity_library_modal(&mut state, ui);
            });
            assert!(
                !out.shapes.is_empty(),
                "expected 3D preview shapes to render for '{preview_id}'"
            );
            out.textures_delta.clear();
        }
    }

    #[test]
    fn audio_toolbar_config_builtin_props_and_doomcraft_showcase_metadata() {
        let mut state = StudioState::default();
        assert!(!state.audio_muted);
        assert!((state.audio_volume - 0.75).abs() < 1e-4);

        state.set_audio_config(true, 1.4);
        assert!(state.audio_muted);
        assert!((state.audio_volume - 1.0).abs() < 1e-4);
        let cmds = state.take_commands();
        assert!(cmds.iter().any(|c| matches!(
            c,
            StudioCommand::SetAudioConfig { muted: true, volume } if (*volume - 1.0).abs() < 1e-4
        )));

        // All 8 built-in 3D props construct multi-cube models cleanly
        for kind in BuiltinPropKind::ALL {
            let model = crate::ui::build_builtin_prop_model(kind);
            assert!(
                model.cubes.len() >= 3,
                "prop {:?} should contain at least 3 cubes",
                kind
            );
            assert_eq!(model.name, kind.label());
        }

        // All 9 animated actor skins resolve with distinct names
        let mut seen_names = BTreeSet::new();
        for skin in [
            "steve", "alex", "kai", "ari", "noor", "sunny", "zuri", "makena", "efe",
        ] {
            let (display, _) = crate::ui::rig_palette_for_skin(skin);
            assert!(seen_names.insert(display));
        }

        // DOOMCRAFT showcase is surfaced in StudioShowcaseKind::ALL
        assert!(
            crate::ui::StudioShowcaseKind::ALL
                .contains(&crate::ui::StudioShowcaseKind::DoomcraftFps)
        );
        assert_eq!(
            crate::ui::StudioShowcaseKind::DoomcraftFps.label(),
            "DOOMCRAFT: Deep Dark (FPS)"
        );

        // Headless UI render with audio popup pinned open
        let ctx = egui::Context::default();
        state.audio_popup_open = true;
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1440.0, 860.0))),
            ..Default::default()
        };
        let mut out = ctx.run_ui(raw, |ui| {
            state.draw_ui(ui, &std::collections::BTreeMap::new());
        });
        out.textures_delta.clear();
    }

    #[test]
    fn gpu_entity_preview_requests_textures_and_thumbnail_queue_work_cleanly() {
        let ctx = egui::Context::default();
        let mut state = StudioState::default();
        state.entity_library.select_preview("minecraft:warden");
        state.entity_library.preview_yaw = 1.25;
        state.entity_library.preview_pitch = 0.28;
        state.entity_library.preview_auto_rotate = false;

        let mut custom = build_builtin_prop_model(BuiltinPropKind::GoldenRelic);
        custom.name = "Dungeon Chalice".to_string();
        state.custom_models.push(crate::ui::PlacedModel {
            model: custom,
            position: Vec3::new(0.0, 64.0, 0.0),
            rotation_deg: Vec3::ZERO,
            scale: 1.0,
            source_path: None,
            texture_slot: Some("chalice_tex".to_string()),
            parent_track: studio_timeline::ParentConstraintTrack::default(),
            transform_track: studio_timeline::ObjectTransformTrack::default(),
            bone_tracks: BTreeMap::new(),
        });

        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 760.0))),
            ..Default::default()
        };

        // 1. Without GPU textures ready: sets preview request, queues visible thumbnails (incl. .bbmodel)
        let mut out1 = ctx.run_ui(raw.clone(), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                draw_entity_library_panel(&mut state, ui);
            });
        });
        out1.textures_delta.clear();

        let (req_id, req_yaw, req_pitch) = state
            .entity_preview_request
            .clone()
            .expect("expected entity_preview_request to be populated");
        assert_eq!(req_id, "minecraft:warden");
        assert!((req_yaw - 1.25).abs() < 1e-4);
        assert!((req_pitch - 0.28).abs() < 1e-4);
        assert!(!state.entity_thumbnail_requests.is_empty());
        assert!(state.entity_thumbnail_requests.len() <= 96);
        assert!(
            state
                .entity_thumbnail_requests
                .iter()
                .any(|id| id == "bbmodel:dungeon_chalice"),
            "custom .bbmodel card should queue GPU thumbnail request"
        );

        // Deduplicated on subsequent frame
        let count_after_first = state.entity_thumbnail_requests.len();
        let mut out2 = ctx.run_ui(raw.clone(), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                draw_entity_library_panel(&mut state, ui);
            });
        });
        out2.textures_delta.clear();
        assert_eq!(state.entity_thumbnail_requests.len(), count_after_first);

        // 2. Supply real GPU preview texture + cached thumbnail textures -> renders textured meshes cleanly
        let preview_tex = egui::TextureId::Managed(501);
        let warden_thumb = egui::TextureId::Managed(601);
        let chalice_thumb = egui::TextureId::Managed(602);
        state.entity_preview_texture = Some(preview_tex);
        state.entity_preview_is_real_gpu = true;
        state
            .entity_thumbnail_textures
            .insert("minecraft:warden".to_string(), warden_thumb);
        state
            .entity_thumbnail_textures
            .insert("bbmodel:dungeon_chalice".to_string(), chalice_thumb);
        state.entity_thumbnail_requests.clear();

        let mut out3 = ctx.run_ui(raw, |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                draw_entity_library_panel(&mut state, ui);
            });
        });
        let has_preview_mesh = out3.shapes.iter().any(|cs| {
            matches!(&cs.shape, egui::Shape::Mesh(m) if m.texture_id == preview_tex)
        });
        let has_chalice_thumb = out3.shapes.iter().any(|cs| {
            matches!(&cs.shape, egui::Shape::Mesh(m) if m.texture_id == chalice_thumb)
        });
        assert!(
            has_preview_mesh,
            "expected real GPU preview TextureId mesh in preview stage"
        );
        assert!(
            has_chalice_thumb,
            "expected real GPU thumbnail TextureId mesh for custom .bbmodel card"
        );
        assert!(
            !state
                .entity_thumbnail_requests
                .iter()
                .any(|id| id == "bbmodel:dungeon_chalice" || id == "minecraft:warden"),
            "cached thumbnails must not be re-requested"
        );
        out3.textures_delta.clear();
    }
}
