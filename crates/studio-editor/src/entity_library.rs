//! Searchable Entity & 3D Model Library (`85+` animatable actors, built-in 3D props,
//! dynamically loaded `.bbmodel` models, and real Minecraft 26.3 Horizon entities).
//!
//! Provides two `egui 0.38` views sharing one unified catalog & state:
//! - [`draw_entity_library_modal`]: floating searchable picker anchored to a 3D world point
//!   (opened from the 3D Viewport right-click context menu).
//! - [`draw_entity_library_panel`]: permanent dockable `Entity Library` tab in `Build`,
//!   `Animate`, and `Logic` workspaces.

use crate::ui::theme;
use crate::ui::{BuiltinPropKind, StudioState};
use egui::{
    Align, Align2, Area, Color32, CornerRadius, FontId, Id, Key, Layout, Order, Pos2, Rect,
    RichText, Sense, Stroke, Vec2,
};
use glam::Vec3;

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

/// Action emitted when a user clicks a card inside either the modal or docked Entity Library view.
enum LibrarySpawnClick {
    Static(&'static EntityLibraryEntry),
    CustomBbModel(usize),
}

/// Renders the **Floating Searchable Entity & 3D Model Library Modal** anchored to the 3D world point
/// stored in `state.entity_library.picker_open_at`.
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
    let modal_w = (screen.width() - 24.0).clamp(320.0, 520.0);
    let modal_h = (screen.height() - 24.0).clamp(300.0, 470.0);
    let anchor_x = screen_pos.x.clamp(
        screen.left() + 12.0,
        (screen.right() - modal_w - 12.0).max(screen.left() + 12.0),
    );
    let anchor_y = screen_pos.y.clamp(
        screen.top() + 12.0,
        (screen.bottom() - modal_h - 12.0).max(screen.top() + 12.0),
    );

    let mut close_after = false;
    let mut clicked_spawn: Option<LibrarySpawnClick> = None;

    let matches = search_entity_library(&state.entity_library.search, state.entity_library.category);
    let custom_models =
        collect_custom_bbmodels(state, &state.entity_library.search, state.entity_library.category);
    let total_shown = matches.len() + custom_models.len();

    let area_resp = Area::new(Id::unique("studio_entity_library_modal"))
        .order(Order::Foreground)
        .fixed_pos(Pos2::new(anchor_x, anchor_y))
        .interactable(true)
        .show(ctx, |ui| {
            egui::Frame::new()
                .fill(Color32::from_rgba_unmultiplied(22, 25, 32, 252))
                .stroke(Stroke::new(1.5, theme::ACCENT_GREEN))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(egui::Margin::same(10))
                .show(ui, |ui| {
                    let inner_w = modal_w - 20.0;
                    let inner_h = modal_h - 20.0;
                    ui.set_width(inner_w);
                    ui.set_min_height(inner_h);
                    ui.set_max_height(inner_h);
                    ui.spacing_mut().item_spacing.y = 5.0;

                    // Header bar
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!(
                                "Entity & 3D Model Library — Place at ({:.1}, {:.1}, {:.1})",
                                world_pos.x, world_pos.y, world_pos.z
                            ))
                            .strong()
                            .size(12.5)
                            .color(theme::ACCENT_GREEN_BRIGHT),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui
                                .small_button("×")
                                .on_hover_text("Close Entity Library (Esc)")
                                .clicked()
                            {
                                close_after = true;
                            }
                            ui.label(
                                RichText::new(format!("{total_shown} items"))
                                    .monospace()
                                    .size(10.5)
                                    .color(theme::TEXT_MUTED),
                            );
                        });
                    });

                    // Search box (auto-focused on open)
                    ui.horizontal(|ui| {
                        let search_resp = ui.add(
                            egui::TextEdit::singleline(&mut state.entity_library.search)
                                .desired_width((ui.available_width() - 28.0).max(120.0))
                                .hint_text("Search 85+ entities, actors, 3D models, tags..."),
                        );
                        if state.entity_library.focus_search_next_frame {
                            search_resp.request_focus();
                            state.entity_library.focus_search_next_frame = false;
                        }
                        if !state.entity_library.search.is_empty()
                            && ui
                                .small_button("×")
                                .on_hover_text("Clear search")
                                .clicked()
                        {
                            state.entity_library.search.clear();
                            search_resp.request_focus();
                        }
                    });

                    // Category filter pills
                    draw_category_pills(&mut state.entity_library.category, ui);

                    // Spawn options row
                    draw_spawn_options_bar(state, ui, true);

                    ui.separator();

                    // Scrollable 3-column card grid
                    let grid_h = ui.available_height().max(110.0);
                    egui::ScrollArea::vertical()
                        .id_salt("entity_library_modal_scroll")
                        .max_height(grid_h)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            if let Some(click) = draw_recent_strip(state, ui) {
                                clicked_spawn = Some(click);
                            }
                            if let Some(click) =
                                draw_entity_card_grid(&matches, &custom_models, ui, 3)
                            {
                                clicked_spawn = Some(click);
                            }
                        });
                });
        });

    if let Some(click) = clicked_spawn {
        dispatch_library_click(state, click, world_pos);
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
/// in `Build`, `Animate`, and `Logic` workspaces).
pub fn draw_entity_library_panel(state: &mut StudioState, ui: &mut egui::Ui) {
    let spawn_pos = state.entity_library_panel_spawn_pos();
    let matches = search_entity_library(&state.entity_library.search, state.entity_library.category);
    let custom_models =
        collect_custom_bbmodels(state, &state.entity_library.search, state.entity_library.category);
    let total_shown = matches.len() + custom_models.len();

    let mut clicked_spawn: Option<LibrarySpawnClick> = None;

    ui.spacing_mut().item_spacing.y = 5.0;

    // Header + target placement coordinate badge
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("Entity & Model Library")
                .strong()
                .size(12.5)
                .color(theme::TEXT_PRIMARY),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(
                RichText::new(format!("{total_shown}"))
                    .monospace()
                    .size(10.5)
                    .color(theme::ACCENT_GREEN_BRIGHT),
            )
            .on_hover_text(format!(
                "Showing {total_shown} matching entries out of {} built-in + custom models",
                ENTITY_LIBRARY.len()
            ));
        });
    });

    ui.small(
        RichText::new(format!(
            "Click any card to place @ ({:.1}, {:.1}, {:.1})",
            spawn_pos.x, spawn_pos.y, spawn_pos.z
        ))
        .color(theme::TEXT_MUTED),
    )
    .on_hover_text(
        "Places at the active viewport raycast focus, camera target, or live player position",
    );

    // Search bar
    ui.horizontal(|ui| {
        let w = (ui.available_width() - 26.0).max(90.0);
        ui.add(
            egui::TextEdit::singleline(&mut state.entity_library.search)
                .desired_width(w)
                .hint_text("Search entities, actors, models..."),
        );
        if !state.entity_library.search.is_empty()
            && ui
                .small_button("×")
                .on_hover_text("Clear search")
                .clicked()
        {
            state.entity_library.search.clear();
        }
    });

    // Category filter pills
    draw_category_pills(&mut state.entity_library.category, ui);

    // Spawn options
    draw_spawn_options_bar(state, ui, false);

    ui.separator();

    // Responsive column count for docked sidebar vs wide panel
    let avail_w = ui.available_width();
    let cols = if avail_w >= 430.0 {
        3
    } else if avail_w >= 250.0 {
        2
    } else {
        1
    };

    egui::ScrollArea::vertical()
        .id_salt("entity_library_panel_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if let Some(click) = draw_recent_strip(state, ui) {
                clicked_spawn = Some(click);
            }
            if let Some(click) = draw_entity_card_grid(&matches, &custom_models, ui, cols) {
                clicked_spawn = Some(click);
            }
        });

    if let Some(click) = clicked_spawn {
        dispatch_library_click(state, click, spawn_pos);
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
        ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
        for cat in EntityLibraryCategory::ALL {
            let active = *active_cat == cat;
            let accent = cat.accent_color();
            let btn = egui::Button::new(
                RichText::new(cat.pill_label())
                    .size(10.5)
                    .strong()
                    .color(if active {
                        Color32::WHITE
                    } else {
                        theme::TEXT_SECONDARY
                    }),
            )
            .fill(if active {
                Color32::from_rgba_unmultiplied(
                    accent.r() / 3,
                    accent.g() / 3,
                    accent.b() / 3,
                    220,
                )
            } else {
                theme::BG_SURFACE
            })
            .stroke(Stroke::new(
                1.0,
                if active { accent } else { theme::BORDER_SUBTLE },
            ))
            .corner_radius(CornerRadius::same(10));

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
            "+ [E] Talk NPC",
        )
        .on_hover_text(
            "Automatically attach an interactive [E] Talk trigger at the spawn coordinate",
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

/// Renders a compact "Recently Placed" chip row ONLY when search is empty, without hiding the catalog.
fn draw_recent_strip(state: &StudioState, ui: &mut egui::Ui) -> Option<LibrarySpawnClick> {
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

    let mut picked: Option<LibrarySpawnClick> = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
        ui.small(
            RichText::new("Recent:")
                .strong()
                .color(theme::TEXT_MUTED),
        );
        for entry in recent_entries {
            let accent = entry.accent_color();
            let btn = egui::Button::new(
                RichText::new(entry.display_name)
                    .size(10.5)
                    .color(theme::TEXT_PRIMARY),
            )
            .fill(theme::BG_SURFACE)
            .stroke(Stroke::new(1.0, accent))
            .corner_radius(CornerRadius::same(4));
            if ui
                .add(btn)
                .on_hover_text(format!("Quick-place {} ({})", entry.display_name, entry.id))
                .clicked()
            {
                picked = Some(LibrarySpawnClick::Static(entry));
            }
        }
    });
    ui.add_space(3.0);
    picked
}

fn draw_entity_card_grid(
    entries: &[&'static EntityLibraryEntry],
    custom_models: &[DynamicBbModelEntry],
    ui: &mut egui::Ui,
    cols: usize,
) -> Option<LibrarySpawnClick> {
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
    let spacing = 6.0f32;
    let total_w = ui.available_width().max(120.0);
    let card_w = ((total_w - spacing * (cols.saturating_sub(1) as f32) - 4.0) / cols as f32)
        .max(108.0);
    let card_h = 62.0f32;

    let mut picked: Option<LibrarySpawnClick> = None;

    // 1. Custom loaded `.bbmodel` models (when present in Models3D / All)
    if !custom_models.is_empty() {
        ui.small(
            RichText::new(format!("Loaded .bbmodel Assets ({})", custom_models.len()))
                .strong()
                .color(theme::AMBER),
        );
        for row in custom_models.chunks(cols) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = spacing;
                for item in row {
                    let summary = if item.has_texture {
                        format!("{} cubes • textured .bbmodel", item.cube_count)
                    } else {
                        format!("{} cubes • custom .bbmodel", item.cube_count)
                    };
                    if draw_library_card(
                        ui,
                        Vec2::new(card_w, card_h),
                        &item.display_name,
                        &item.id,
                        &summary,
                        EntityLibraryCategory::Models3D,
                        theme::AMBER,
                    ) {
                        picked = Some(LibrarySpawnClick::CustomBbModel(item.source_index));
                    }
                }
            });
            ui.add_space(2.0);
        }
        if !entries.is_empty() {
            ui.add_space(4.0);
        }
    }

    // 2. Built-in 85+ catalog entries
    for row in entries.chunks(cols) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = spacing;
            for entry in row {
                if draw_library_card(
                    ui,
                    Vec2::new(card_w, card_h),
                    entry.display_name,
                    entry.id,
                    entry.summary,
                    entry.category,
                    entry.accent_color(),
                ) {
                    picked = Some(LibrarySpawnClick::Static(entry));
                }
            }
        });
        ui.add_space(2.0);
    }

    picked
}

/// Paints a single crisp dark library card with colored category swatch/badge, bold title,
/// monospace ID, 1-line summary, and hover accent glow.
fn draw_library_card(
    ui: &mut egui::Ui,
    size: Vec2,
    display_name: &str,
    id: &str,
    summary: &str,
    category: EntityLibraryCategory,
    accent: Color32,
) -> bool {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let hovered = resp.hovered();
    let p = ui.painter();

    let bg = if resp.is_pointer_button_down_on() {
        theme::BG_ACTIVE
    } else if hovered {
        theme::BG_HOVER
    } else {
        theme::BG_SURFACE
    };
    let border = if hovered {
        Stroke::new(1.5, accent)
    } else {
        Stroke::new(1.0, theme::BORDER_SUBTLE)
    };

    p.rect_filled(rect, CornerRadius::same(6), bg);
    p.rect_stroke(rect, CornerRadius::same(6), border, egui::StrokeKind::Inside);

    // Subtle colored left accent bar
    let accent_strip = Rect::from_min_size(rect.min + Vec2::new(1.0, 5.0), Vec2::new(3.0, size.y - 10.0));
    p.rect_filled(accent_strip, CornerRadius::same(2), accent);

    // Colored swatch badge icon
    let badge_rect = Rect::from_min_size(rect.min + Vec2::new(9.0, 8.0), Vec2::splat(24.0));
    draw_entity_badge_icon(p, badge_rect, category, accent, display_name);

    // Text layout clipped cleanly inside card bounds
    let text_left = badge_rect.right() + 7.0;
    let text_max_w = (rect.right() - text_left - 6.0).max(24.0);
    let clipped = p.with_clip_rect(rect.shrink(3.0));

    // Bold display name
    let name_galley = clipped.layout_no_wrap(
        display_name.to_string(),
        FontId::proportional(11.5),
        if hovered {
            Color32::WHITE
        } else {
            theme::TEXT_PRIMARY
        },
    );
    clipped.galley(Pos2::new(text_left, rect.top() + 7.0), name_galley, Color32::WHITE);

    // Monospace ID
    let id_galley = clipped.layout_no_wrap(
        id.to_string(),
        FontId::monospace(9.5),
        if hovered { accent } else { theme::TEXT_MUTED },
    );
    clipped.galley(Pos2::new(text_left, rect.top() + 22.0), id_galley, theme::TEXT_MUTED);

    // 1-line summary across full card bottom
    let sum_left = rect.left() + 9.0;
    let sum_max_w = (rect.width() - 16.0).max(text_max_w);
    let mut sum_text = summary.to_string();
    let max_chars = ((sum_max_w / 5.4).floor() as usize).clamp(14, 46);
    if sum_text.chars().count() > max_chars {
        let cut: String = sum_text.chars().take(max_chars.saturating_sub(1)).collect();
        sum_text = format!("{cut}…");
    }
    let sum_galley = clipped.layout_no_wrap(sum_text, FontId::proportional(9.8), theme::TEXT_SECONDARY);
    clipped.galley(Pos2::new(sum_left, rect.bottom() - 18.0), sum_galley, theme::TEXT_SECONDARY);

    let clicked = resp.clicked();
    resp.on_hover_text(format!(
        "{display_name}\nID: {id}\nCategory: {}\n{summary}\n\nClick to spawn into scene",
        category.full_label()
    ));
    clicked
}

/// Paints a crisp category-themed mini emblem swatch inside `rect`.
fn draw_entity_badge_icon(
    painter: &egui::Painter,
    rect: Rect,
    category: EntityLibraryCategory,
    accent: Color32,
    display_name: &str,
) {
    let dark_bg = Color32::from_rgba_unmultiplied(
        (accent.r() as u16 / 4) as u8,
        (accent.g() as u16 / 4) as u8,
        (accent.b() as u16 / 4) as u8,
        220,
    );
    painter.rect_filled(rect, CornerRadius::same(5), dark_bg);
    painter.rect_stroke(
        rect,
        CornerRadius::same(5),
        Stroke::new(1.0, accent),
        egui::StrokeKind::Inside,
    );

    let c = rect.center();
    match category {
        EntityLibraryCategory::AnimatedActors => {
            // Stylized Minecraft actor head + shoulders
            let head = Rect::from_center_size(c - Vec2::new(0.0, 3.0), Vec2::splat(9.0));
            painter.rect_filled(head, CornerRadius::same(1), accent);
            let eyes = Color32::from_rgb(20, 24, 30);
            painter.rect_filled(
                Rect::from_min_size(head.min + Vec2::new(1.5, 4.0), Vec2::splat(2.0)),
                0.0,
                eyes,
            );
            painter.rect_filled(
                Rect::from_min_size(head.min + Vec2::new(5.5, 4.0), Vec2::splat(2.0)),
                0.0,
                eyes,
            );
            let body = Rect::from_center_size(c + Vec2::new(0.0, 6.0), Vec2::new(12.0, 5.5));
            painter.rect_filled(body, CornerRadius::same(1), accent.gamma_multiply(0.75));
        }
        EntityLibraryCategory::Models3D => {
            // Isometric 3D wireframe cube
            let top = Pos2::new(c.x, c.y - 7.0);
            let left = Pos2::new(c.x - 6.5, c.y - 3.0);
            let right = Pos2::new(c.x + 6.5, c.y - 3.0);
            let mid = Pos2::new(c.x, c.y + 0.5);
            let bot = Pos2::new(c.x, c.y + 7.5);
            let bot_l = Pos2::new(c.x - 6.5, c.y + 3.5);
            let bot_r = Pos2::new(c.x + 6.5, c.y + 3.5);
            let s = Stroke::new(1.3, accent);
            painter.line_segment([top, left], s);
            painter.line_segment([top, right], s);
            painter.line_segment([left, mid], s);
            painter.line_segment([right, mid], s);
            painter.line_segment([left, bot_l], s);
            painter.line_segment([right, bot_r], s);
            painter.line_segment([mid, bot], s);
            painter.line_segment([bot_l, bot], s);
            painter.line_segment([bot_r, bot], s);
        }
        EntityLibraryCategory::HostileMobs => {
            // Angry glowing eyes emblem
            let face = Rect::from_center_size(c, Vec2::splat(13.0));
            painter.rect_filled(face, CornerRadius::same(2), accent.gamma_multiply(0.45));
            painter.rect_filled(
                Rect::from_min_size(face.min + Vec2::new(2.0, 4.0), Vec2::new(3.2, 2.5)),
                0.0,
                accent,
            );
            painter.rect_filled(
                Rect::from_min_size(face.min + Vec2::new(7.8, 4.0), Vec2::new(3.2, 2.5)),
                0.0,
                accent,
            );
            painter.rect_filled(
                Rect::from_min_size(face.min + Vec2::new(4.2, 8.2), Vec2::new(4.6, 2.2)),
                0.0,
                Color32::from_rgb(18, 20, 24),
            );
        }
        _ => {
            // Clean bold initial badge
            let initial: String = display_name
                .chars()
                .next()
                .unwrap_or('E')
                .to_uppercase()
                .collect();
            painter.text(
                c,
                Align2::CENTER_CENTER,
                initial,
                FontId::proportional(13.0),
                accent,
            );
        }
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
    fn headless_egui_renders_both_entity_library_modal_and_panel() {
        let ctx = egui::Context::default();
        let mut state = StudioState::default();
        let target = Vec3::new(4.0, 64.0, -6.0);

        // Verify EntityLibrary tab is docked in Build, Animate, and Logic workspaces
        for ws in [Workspace::Build, Workspace::Animate, Workspace::Logic] {
            state.set_workspace(ws);
            assert!(
                state.dock_state.find_tab(&StudioTab::EntityLibrary).is_some(),
                "expected EntityLibrary tab in {:?} workspace",
                ws
            );
        }

        // Seed recent IDs + custom .bbmodel to exercise all UI paths
        state.entity_library.record_recent("minecraft:warden");
        state.entity_library.record_recent("actor:steve");
        let mut custom = crate::ui::build_builtin_prop_model(BuiltinPropKind::SciFiCrate);
        custom.name = "Custom Hoverbike".to_string();
        state.custom_models.push(crate::ui::PlacedModel {
            model: custom,
            position: target,
            rotation_deg: Vec3::ZERO,
            texture_slot: Some("hoverbike_tex".to_string()),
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
}
