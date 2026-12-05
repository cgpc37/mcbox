//! Renderer-agnostic Minecraft block catalog, BlockState schema, classification,
//! and ranked search.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt;
use std::str::FromStr;

/// High-level creative/studio block category matching the 3x2 bottom tabs of the catalog panel.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Default,
)]
#[serde(tag = "type")]
pub enum BlockCategory {
    #[default]
    Building,
    Colored,
    Natural,
    Functional,
    Redstone,
}

impl BlockCategory {
    /// All categories in UI display order.
    pub const ALL: [BlockCategory; 5] = [
        BlockCategory::Building,
        BlockCategory::Colored,
        BlockCategory::Natural,
        BlockCategory::Functional,
        BlockCategory::Redstone,
    ];

    /// Short label for category tabs.
    pub fn label(self) -> &'static str {
        match self {
            BlockCategory::Building => "Building",
            BlockCategory::Colored => "Colored",
            BlockCategory::Natural => "Natural",
            BlockCategory::Functional => "Functional",
            BlockCategory::Redstone => "Redstone",
        }
    }
}

/// Allowed value domain of a Minecraft BlockState property.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(tag = "type", content = "value")]
pub enum PropertyKind {
    #[default]
    Bool,
    Enum(Vec<String>),
    Int { min: i32, max: i32 },
}

impl PropertyKind {
    /// Infers the most specific [`PropertyKind`] from an ordered set of string values
    /// (for instance, from Horizon's `BlockRegistry::property_values`).
    pub fn infer_from_values<'a>(values: impl IntoIterator<Item = &'a str>) -> Self {
        let vals: Vec<String> = values.into_iter().map(str::to_owned).collect();
        if vals.len() == 2
            && ((vals[0] == "true" && vals[1] == "false")
                || (vals[0] == "false" && vals[1] == "true"))
        {
            return PropertyKind::Bool;
        }
        if !vals.is_empty() {
            let parsed: Option<Vec<i32>> = vals.iter().map(|v| v.parse::<i32>().ok()).collect();
            if let Some(mut nums) = parsed {
                nums.sort_unstable();
                nums.dedup();
                if let (Some(&min), Some(&max)) = (nums.first(), nums.last())
                    && max > min
                    && (max - min) as usize + 1 == nums.len()
                {
                    return PropertyKind::Int { min, max };
                }
            }
        }
        PropertyKind::Enum(vals)
    }

    /// Returns all valid string representations for this property.
    pub fn allowed_values(&self) -> Vec<String> {
        match self {
            PropertyKind::Bool => vec!["false".into(), "true".into()],
            PropertyKind::Enum(v) => v.clone(),
            PropertyKind::Int { min, max } => (*min..=*max).map(|n| n.to_string()).collect(),
        }
    }

    /// Returns a sensible default value string for this property kind.
    pub fn default_value(&self) -> String {
        match self {
            PropertyKind::Bool => "false".into(),
            PropertyKind::Enum(v) => v.first().cloned().unwrap_or_default(),
            PropertyKind::Int { min, .. } => min.to_string(),
        }
    }

    /// Checks whether `val` is a legal value for this property kind.
    pub fn is_valid(&self, val: &str) -> bool {
        match self {
            PropertyKind::Bool => matches!(val, "true" | "false"),
            PropertyKind::Enum(v) => v.iter().any(|allowed| allowed == val),
            PropertyKind::Int { min, max } => val
                .parse::<i32>()
                .is_ok_and(|n| n >= *min && n <= *max),
        }
    }
}

/// Named schema for one BlockState property (e.g. `facing`, `half`, `level`, `waterlogged`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct PropertySchema {
    pub name: String,
    pub kind: PropertyKind,
}

impl PropertySchema {
    pub fn bool(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            kind: PropertyKind::Bool,
        }
    }

    pub fn enum_values(name: impl Into<String>, values: &[&str]) -> Self {
        Self {
            name: name.into(),
            kind: PropertyKind::Enum(values.iter().map(|s| (*s).to_owned()).collect()),
        }
    }

    pub fn int(name: impl Into<String>, min: i32, max: i32) -> Self {
        Self {
            name: name.into(),
            kind: PropertyKind::Int { min, max },
        }
    }
}

/// Canonicalizes a block ID so unqualified IDs gain the `"minecraft:"` namespace.
pub fn canonical_block_id(id: &str) -> String {
    let trimmed = id.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    if trimmed.contains(':') {
        trimmed.to_ascii_lowercase()
    } else {
        format!("minecraft:{}", trimmed.to_ascii_lowercase())
    }
}

/// Strips the `"minecraft:"` namespace (or any namespace prefix before `:`) for display & classification.
pub fn strip_namespace(id: &str) -> &str {
    let trimmed = id.trim();
    match trimmed.split_once(':') {
        Some((_, path)) => path,
        None => trimmed,
    }
}

/// Converts a block ID such as `"minecraft:spruce_stairs"` or `"spruce_stairs"`
/// into a human-friendly display name (`"Spruce Stairs"`).
pub fn display_name(id: &str) -> String {
    let path = strip_namespace(id);
    path.split('_')
        .filter(|part| !part.is_empty())
        .map(|part| {
            let mut chars = part.chars();
            match chars.next() {
                None => String::new(),
                Some(first) => {
                    let mut out = String::with_capacity(part.len());
                    for c in first.to_uppercase() {
                        out.push(c);
                    }
                    out.push_str(&chars.as_str().to_ascii_lowercase());
                    out
                }
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Concrete block state specification: canonical block ID plus sorted property map.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct BlockStateSpec {
    pub id: String,
    pub props: BTreeMap<String, String>,
}

impl Default for BlockStateSpec {
    fn default() -> Self {
        Self::new("minecraft:stone")
    }
}

impl BlockStateSpec {
    /// Creates a `BlockStateSpec` with canonicalized ID and empty property map.
    pub fn new(id: impl Into<String>) -> Self {
        Self {
            id: canonical_block_id(&id.into()),
            props: BTreeMap::new(),
        }
    }

    /// Builder helper to insert a property key-value pair.
    pub fn with_prop(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.props.insert(key.into(), value.into());
        self
    }

    /// Returns the namespace-stripped block path (e.g. `"oak_stairs"`).
    pub fn short_id(&self) -> &str {
        strip_namespace(&self.id)
    }

    /// Formats this state into canonical Minecraft block-state syntax:
    /// `"minecraft:oak_stairs[facing=north,half=bottom]"` (or `"minecraft:stone"` when `props` is empty).
    pub fn to_state_string(&self) -> String {
        if self.props.is_empty() {
            return self.id.clone();
        }
        let mut out = String::with_capacity(self.id.len() + self.props.len() * 14 + 2);
        out.push_str(&self.id);
        out.push('[');
        for (i, (k, v)) in self.props.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            out.push_str(k);
            out.push('=');
            out.push_str(v);
        }
        out.push(']');
        out
    }

    /// Parses a Minecraft block-state string such as
    /// `"minecraft:oak_stairs[facing=north,half=bottom]"` or `"stone"`.
    pub fn parse(input: &str) -> Result<Self, String> {
        let trimmed = input.trim();
        if trimmed.is_empty() {
            return Err("empty block state string".into());
        }
        let (raw_id, raw_props) = match trimmed.split_once('[') {
            Some((id_part, rest)) => {
                let inner = rest
                    .strip_suffix(']')
                    .ok_or_else(|| format!("missing closing ']' in block state '{trimmed}'"))?;
                (id_part.trim(), Some(inner))
            }
            None => {
                if trimmed.contains(']') {
                    return Err(format!("unexpected ']' in block state '{trimmed}'"));
                }
                (trimmed, None)
            }
        };

        if raw_id.is_empty() {
            return Err(format!("missing block id in '{trimmed}'"));
        }
        if raw_id.chars().any(char::is_whitespace) {
            return Err(format!("invalid whitespace in block id '{raw_id}'"));
        }

        let mut props = BTreeMap::new();
        if let Some(prop_str) = raw_props {
            let prop_str = prop_str.trim();
            if !prop_str.is_empty() {
                for pair in prop_str.split(',') {
                    let pair = pair.trim();
                    if pair.is_empty() {
                        return Err(format!("empty property entry in '{trimmed}'"));
                    }
                    let (k, v) = pair
                        .split_once('=')
                        .ok_or_else(|| format!("malformed property '{pair}' in '{trimmed}'"))?;
                    let k = k.trim();
                    let v = v.trim();
                    if k.is_empty() || v.is_empty() {
                        return Err(format!(
                            "empty property key or value in '{pair}' of '{trimmed}'"
                        ));
                    }
                    props.insert(k.to_owned(), v.to_owned());
                }
            }
        }

        Ok(Self {
            id: canonical_block_id(raw_id),
            props,
        })
    }
}

impl fmt::Display for BlockStateSpec {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_state_string())
    }
}

impl FromStr for BlockStateSpec {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::parse(s)
    }
}

/// Catalog metadata for a single block type.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct BlockEntry {
    pub id: String,
    pub display_name: String,
    pub category: BlockCategory,
    pub properties: Vec<PropertySchema>,
    pub default_state: BlockStateSpec,
}

impl BlockEntry {
    /// Creates an entry with auto-derived `display_name` and `category` from `id`.
    pub fn from_schema(
        id: impl Into<String>,
        properties: Vec<PropertySchema>,
        default_props: BTreeMap<String, String>,
    ) -> Self {
        let id = canonical_block_id(&id.into());
        let name = display_name(&id);
        let category = classify(&id);
        let default_state = BlockStateSpec {
            id: id.clone(),
            props: default_props,
        };
        Self {
            id,
            display_name: name,
            category,
            properties,
            default_state,
        }
    }
}

/// Deterministic vanilla-aware block classifier.
///
/// Single source of truth for mapping any Minecraft block ID into one of the five
/// [`BlockCategory`] buckets (`Building`, `Colored`, `Natural`, `Functional`, `Redstone`).
pub fn classify(id: &str) -> BlockCategory {
    let raw = strip_namespace(id);
    let name = raw.to_ascii_lowercase();
    let s = name.as_str();

    // 1. Ores are always Natural (check before Redstone so `redstone_ore` stays Natural).
    if s.ends_with("_ore") || s.starts_with("raw_") && s.ends_with("_block") {
        return BlockCategory::Natural;
    }

    // 2. Redstone mechanics, sensors, rails, switches, pistons.
    if s == "redstone_wire"
        || s == "redstone_block"
        || s == "redstone_torch"
        || s == "redstone_wall_torch"
        || s == "redstone_lamp"
        || s == "repeater"
        || s == "comparator"
        || s == "piston"
        || s == "sticky_piston"
        || s == "piston_head"
        || s == "moving_piston"
        || s == "lever"
        || s == "observer"
        || s == "hopper"
        || s == "dropper"
        || s == "dispenser"
        || s == "crafter"
        || s == "daylight_detector"
        || s == "tripwire_hook"
        || s == "tripwire"
        || s == "target"
        || s == "sculk_sensor"
        || s == "calibrated_sculk_sensor"
        || s == "sculk_shrieker"
        || s == "note_block"
        || s == "tnt"
        || s == "lightning_rod"
        || s == "trapped_chest"
        || s == "slime_block"
        || s == "honey_block"
        || s == "rail"
        || s.ends_with("_rail")
        || s.ends_with("_button")
        || s.ends_with("_pressure_plate")
        || s.contains("copper_bulb")
    {
        return BlockCategory::Redstone;
    }

    // 3. Colored & decorative pigment/glass blocks.
    if s.ends_with("_wool")
        || s.ends_with("_carpet")
        || s.ends_with("_concrete")
        || s.ends_with("_concrete_powder")
        || s.ends_with("_terracotta")
        || s == "terracotta"
        || s == "glass"
        || s == "glass_pane"
        || s == "tinted_glass"
        || s.ends_with("_stained_glass")
        || s.ends_with("_stained_glass_pane")
        || s.ends_with("_banner")
        || s.ends_with("_wall_banner")
        || s.ends_with("_bed")
        || s.ends_with("_candle")
        || s == "candle"
        || (s.ends_with("_shulker_box") && s != "shulker_box")
    {
        return BlockCategory::Colored;
    }

    // 4. Functional workstations, storage, lighting, utilities, signs, spawners.
    if matches!(
        s,
        "crafting_table"
            | "furnace"
            | "blast_furnace"
            | "smoker"
            | "chest"
            | "ender_chest"
            | "barrel"
            | "shulker_box"
            | "anvil"
            | "chipped_anvil"
            | "damaged_anvil"
            | "smithing_table"
            | "grindstone"
            | "stonecutter"
            | "loom"
            | "cartography_table"
            | "fletching_table"
            | "brewing_stand"
            | "cauldron"
            | "water_cauldron"
            | "lava_cauldron"
            | "powder_snow_cauldron"
            | "enchanting_table"
            | "bookshelf"
            | "chiseled_bookshelf"
            | "lectern"
            | "jukebox"
            | "bell"
            | "beacon"
            | "conduit"
            | "campfire"
            | "soul_campfire"
            | "torch"
            | "wall_torch"
            | "soul_torch"
            | "soul_wall_torch"
            | "copper_torch"
            | "copper_wall_torch"
            | "lantern"
            | "soul_lantern"
            | "ladder"
            | "scaffolding"
            | "flower_pot"
            | "composter"
            | "beehive"
            | "bee_nest"
            | "respawn_anchor"
            | "lodestone"
            | "end_portal_frame"
            | "end_portal"
            | "end_gateway"
            | "nether_portal"
            | "spawner"
            | "trial_spawner"
            | "vault"
            | "command_block"
            | "chain_command_block"
            | "repeating_command_block"
            | "structure_block"
            | "structure_void"
            | "jigsaw"
            | "barrier"
            | "light"
            | "dragon_egg"
            | "end_rod"
            | "glowstone"
            | "sea_lantern"
            | "jack_o_lantern"
            | "shroomlight"
            | "sponge"
            | "wet_sponge"
            | "decorated_pot"
            | "cake"
            | "heavy_core"
            | "dried_ghast"
            | "test_block"
            | "test_instance_block"
    ) || s.starts_with("potted_")
        || s.ends_with("_sign")
        || s.ends_with("_hanging_sign")
        || s.ends_with("_head")
        || s.ends_with("_skull")
        || s.ends_with("_froglight")
        || s.ends_with("_candle_cake")
        || s.ends_with("_lantern")
        || s.ends_with("_shelf")
    {
        return BlockCategory::Functional;
    }

    // 5. Structural building pieces checked before Natural so processed materials
    // (e.g. `oak_stairs`, `stripped_oak_log`, `sandstone_slab`, `stone_bricks`) stay Building.
    if s.ends_with("_planks")
        || s.ends_with("_stairs")
        || s.ends_with("_slab")
        || s.ends_with("_wall")
        || s.ends_with("_fence")
        || s.ends_with("_fence_gate")
        || s.ends_with("_door")
        || s.ends_with("_trapdoor")
        || s.ends_with("_bricks")
        || s.ends_with("_tiles")
        || s.ends_with("_pillar")
        || s.ends_with("_grate")
        || s.starts_with("polished_")
        || s.starts_with("chiseled_")
        || s.starts_with("smooth_")
        || s.starts_with("cut_")
        || s.starts_with("stripped_")
        || s.starts_with("cracked_")
        || s.starts_with("waxed_")
        || matches!(
            s,
            "cobblestone"
                | "mossy_cobblestone"
                | "cobbled_deepslate"
                | "bricks"
                | "iron_bars"
                | "chain"
                | "iron_chain"
                | "sandstone"
                | "red_sandstone"
                | "quartz_block"
                | "purpur_block"
                | "prismarine"
                | "dark_prismarine"
        )
    {
        return BlockCategory::Building;
    }

    // 6. Natural terrain, fluids, flora, foliage, rocks, ice/snow, fungi, corals.
    if matches!(
        s,
        "air"
            | "cave_air"
            | "void_air"
            | "water"
            | "lava"
            | "bubble_column"
            | "fire"
            | "soul_fire"
            | "grass_block"
            | "dirt"
            | "coarse_dirt"
            | "rooted_dirt"
            | "podzol"
            | "mycelium"
            | "dirt_path"
            | "farmland"
            | "mud"
            | "packed_mud"
            | "muddy_mangrove_roots"
            | "clay"
            | "sand"
            | "red_sand"
            | "suspicious_sand"
            | "gravel"
            | "suspicious_gravel"
            | "bedrock"
            | "stone"
            | "deepslate"
            | "granite"
            | "diorite"
            | "andesite"
            | "tuff"
            | "calcite"
            | "dripstone_block"
            | "pointed_dripstone"
            | "obsidian"
            | "crying_obsidian"
            | "netherrack"
            | "crimson_nylium"
            | "warped_nylium"
            | "soul_sand"
            | "soul_soil"
            | "basalt"
            | "blackstone"
            | "magma_block"
            | "end_stone"
            | "ice"
            | "packed_ice"
            | "blue_ice"
            | "frosted_ice"
            | "snow"
            | "snow_block"
            | "powder_snow"
            | "moss_block"
            | "pale_moss_block"
            | "pale_hanging_moss"
            | "sculk"
            | "sculk_vein"
            | "sculk_catalyst"
            | "amethyst_block"
            | "budding_amethyst"
            | "amethyst_cluster"
            | "hay_block"
            | "bone_block"
            | "dried_kelp_block"
            | "honeycomb_block"
            | "cobweb"
            | "dandelion"
            | "poppy"
            | "blue_orchid"
            | "allium"
            | "azure_bluet"
            | "oxeye_daisy"
            | "cornflower"
            | "lily_of_the_valley"
            | "wither_rose"
            | "torchflower"
            | "torchflower_crop"
            | "pitcher_plant"
            | "pitcher_crop"
            | "sunflower"
            | "lilac"
            | "peony"
            | "pink_petals"
            | "wildflowers"
            | "leaf_litter"
            | "cactus"
            | "cactus_flower"
            | "dead_bush"
            | "bush"
            | "firefly_bush"
            | "sugar_cane"
            | "bamboo"
            | "bamboo_sapling"
            | "vine"
            | "lily_pad"
            | "seagrass"
            | "tall_seagrass"
            | "kelp"
            | "kelp_plant"
            | "sea_pickle"
            | "glow_lichen"
            | "spore_blossom"
            | "big_dripleaf"
            | "big_dripleaf_stem"
            | "small_dripleaf"
            | "hanging_roots"
            | "azalea"
            | "flowering_azalea"
            | "fern"
            | "large_fern"
            | "pumpkin"
            | "carved_pumpkin"
            | "melon"
            | "cocoa"
            | "wheat"
            | "carrots"
            | "potatoes"
            | "beetroots"
            | "nether_wart"
            | "nether_wart_block"
            | "warped_wart_block"
            | "chorus_plant"
            | "chorus_flower"
            | "turtle_egg"
            | "sniffer_egg"
            | "frogspawn"
            | "mushroom_stem"
            | "open_eyeblossom"
            | "closed_eyeblossom"
            | "resin_clump"
            | "resin_block"
            | "creaking_heart"
            | "sweet_berry_bush"
            | "cave_vines"
            | "cave_vines_plant"
            | "twisting_vines"
            | "twisting_vines_plant"
            | "weeping_vines"
            | "weeping_vines_plant"
            | "crimson_roots"
            | "warped_roots"
            | "nether_sprouts"
    ) || s.starts_with("infested_")
        || s.ends_with("_log")
        || s.ends_with("_wood")
        || s.ends_with("_stem")
        || s.ends_with("_hyphae")
        || s.ends_with("_leaves")
        || s.ends_with("_sapling")
        || s.ends_with("_propagule")
        || s.ends_with("_roots")
        || s.ends_with("_fungus")
        || s.ends_with("_mushroom")
        || s.ends_with("_mushroom_block")
        || s.ends_with("_tulip")
        || s.ends_with("_flower")
        || s.ends_with("_bush")
        || s.ends_with("_grass")
        || s.ends_with("_fern")
        || s.ends_with("_coral")
        || s.ends_with("_coral_block")
        || s.ends_with("_coral_fan")
        || s.ends_with("_coral_wall_fan")
        || s.ends_with("_amethyst_bud")
        || s.ends_with("_vine")
        || s.ends_with("_vines")
        || s.ends_with("_vines_plant")
        || s.ends_with("_stem")
        || s.ends_with("_petals")
    {
        return BlockCategory::Natural;
    }

    // 7. Default fallback: Building (metal/gem/copper blocks, stone variants, etc.).
    BlockCategory::Building
}

/// Returns `true` for blocks that are typically rendered as flat sprites / cross plants
/// in block catalogs (flowers, saplings, grass tufts, ferns, mushrooms, dead bushes, vines, etc.).
///
/// Note: 3D plant blocks like `cactus`, `pumpkin`, `melon`, `hay_block`, `moss_block` return `false`.
pub fn is_plant_or_flat_sprite(id: &str) -> bool {
    let s = strip_namespace(id).to_ascii_lowercase();
    let s = s.as_str();
    matches!(
        s,
        "dandelion"
            | "poppy"
            | "blue_orchid"
            | "allium"
            | "azure_bluet"
            | "oxeye_daisy"
            | "cornflower"
            | "lily_of_the_valley"
            | "wither_rose"
            | "torchflower"
            | "pitcher_plant"
            | "sunflower"
            | "lilac"
            | "peony"
            | "rose_bush"
            | "short_grass"
            | "tall_grass"
            | "short_dry_grass"
            | "tall_dry_grass"
            | "fern"
            | "large_fern"
            | "dead_bush"
            | "bush"
            | "firefly_bush"
            | "sweet_berry_bush"
            | "sugar_cane"
            | "vine"
            | "lily_pad"
            | "seagrass"
            | "tall_seagrass"
            | "kelp"
            | "kelp_plant"
            | "cobweb"
            | "glow_lichen"
            | "hanging_roots"
            | "crimson_roots"
            | "warped_roots"
            | "nether_sprouts"
            | "open_eyeblossom"
            | "closed_eyeblossom"
            | "brown_mushroom"
            | "red_mushroom"
            | "crimson_fungus"
            | "warped_fungus"
            | "bamboo_sapling"
            | "cave_vines"
            | "cave_vines_plant"
            | "twisting_vines"
            | "twisting_vines_plant"
            | "weeping_vines"
            | "weeping_vines_plant"
            | "pale_hanging_moss"
            | "cactus_flower"
            | "wheat"
            | "carrots"
            | "potatoes"
            | "beetroots"
            | "nether_wart"
            | "torch"
            | "wall_torch"
            | "soul_torch"
            | "soul_wall_torch"
            | "redstone_torch"
            | "redstone_wall_torch"
            | "copper_torch"
            | "lever"
            | "rail"
            | "powered_rail"
            | "detector_rail"
            | "activator_rail"
            | "ladder"
    ) || s.ends_with("_sapling")
        || s.ends_with("_tulip")
        || s.ends_with("_propagule")
        || s.ends_with("_coral")
        || s.ends_with("_coral_fan")
        || s.ends_with("_coral_wall_fan")
        || s.ends_with("_amethyst_bud")
        || s == "amethyst_cluster"
}

/// Collection of all available Minecraft blocks and their BlockState schemas.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct BlockCatalog {
    pub entries: Vec<BlockEntry>,
}

impl Default for BlockCatalog {
    fn default() -> Self {
        Self::builtin_fallback()
    }
}

impl BlockCatalog {
    /// Creates a catalog from an explicit list of entries.
    pub fn new(entries: Vec<BlockEntry>) -> Self {
        Self { entries }
    }

    /// Number of blocks in the catalog.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Returns `true` if the catalog contains no entries.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Finds an entry by canonical or short block ID (e.g. `"oak_stairs"` or `"minecraft:oak_stairs"`).
    pub fn get(&self, id: &str) -> Option<&BlockEntry> {
        let canonical = canonical_block_id(id);
        self.entries.iter().find(|e| e.id == canonical)
    }

    /// Counts entries matching an optional category filter.
    pub fn count_in_category(&self, category: Option<BlockCategory>) -> usize {
        match category {
            None => self.entries.len(),
            Some(cat) => self.entries.iter().filter(|e| e.category == cat).count(),
        }
    }

    /// Ranked search returning references to matching [`BlockEntry`] items.
    ///
    /// Ranking priority:
    /// 1. Exact match on short ID or display name
    /// 2. Prefix match on short ID or display name
    /// 3. Word-start match (any `_`-delimited or space-delimited word begins with the query)
    /// 4. Substring / multi-token match
    pub fn search(&self, query: &str, category: Option<BlockCategory>) -> Vec<&BlockEntry> {
        self.search_indices(query, category)
            .into_iter()
            .map(|idx| &self.entries[idx])
            .collect()
    }

    /// Ranked search returning indices into `self.entries` (ideal for virtualized UI lists).
    pub fn search_indices(&self, query: &str, category: Option<BlockCategory>) -> Vec<usize> {
        let q = query.trim().to_ascii_lowercase();
        if q.is_empty() {
            return self
                .entries
                .iter()
                .enumerate()
                .filter(|(_, e)| category.is_none_or(|c| e.category == c))
                .map(|(i, _)| i)
                .collect();
        }

        let tokens: Vec<&str> = q.split_whitespace().collect();
        let mut scored: Vec<(u8, usize, &str, usize)> = Vec::new();

        for (idx, entry) in self.entries.iter().enumerate() {
            if let Some(cat) = category
                && entry.category != cat
            {
                continue;
            }
            if let Some(rank) = match_rank(entry, &q, &tokens) {
                scored.push((rank, entry.display_name.len(), &entry.id, idx));
            }
        }

        scored.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.cmp(b.2)));
        scored.into_iter().map(|(_, _, _, idx)| idx).collect()
    }

    /// Built-in fallback catalog (~170 common vanilla Minecraft 26.3 blocks with accurate
    /// BlockState property schemas) for headless tests and running without Horizon assets.
    pub fn builtin_fallback() -> Self {
        let mut entries = Vec::with_capacity(180);

        fn push_plain(entries: &mut Vec<BlockEntry>, id: &str) {
            entries.push(BlockEntry::from_schema(id, Vec::new(), BTreeMap::new()));
        }

        fn push_with(
            entries: &mut Vec<BlockEntry>,
            id: &str,
            props: Vec<PropertySchema>,
            defaults: &[(&str, &str)],
        ) {
            let map: BTreeMap<String, String> = defaults
                .iter()
                .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                .collect();
            entries.push(BlockEntry::from_schema(id, props, map));
        }

        // --- Schema builders ---
        let stairs_schema = || {
            vec![
                PropertySchema::enum_values("facing", &["north", "south", "west", "east"]),
                PropertySchema::enum_values("half", &["bottom", "top"]),
                PropertySchema::enum_values(
                    "shape",
                    &[
                        "straight",
                        "inner_left",
                        "inner_right",
                        "outer_left",
                        "outer_right",
                    ],
                ),
                PropertySchema::bool("waterlogged"),
            ]
        };
        let stairs_defaults: &[(&str, &str)] = &[
            ("facing", "north"),
            ("half", "bottom"),
            ("shape", "straight"),
            ("waterlogged", "false"),
        ];

        let slab_schema = || {
            vec![
                PropertySchema::enum_values("type", &["top", "bottom", "double"]),
                PropertySchema::bool("waterlogged"),
            ]
        };
        let slab_defaults: &[(&str, &str)] = &[("type", "bottom"), ("waterlogged", "false")];

        let axis_schema = || vec![PropertySchema::enum_values("axis", &["x", "y", "z"])];
        let axis_defaults: &[(&str, &str)] = &[("axis", "y")];

        let horizontal_facing_schema = || {
            vec![PropertySchema::enum_values(
                "facing",
                &["north", "south", "west", "east"],
            )]
        };
        let facing_north: &[(&str, &str)] = &[("facing", "north")];

        let all_facing_schema = || {
            vec![PropertySchema::enum_values(
                "facing",
                &["north", "east", "south", "west", "up", "down"],
            )]
        };

        let door_schema = || {
            vec![
                PropertySchema::enum_values("facing", &["north", "south", "west", "east"]),
                PropertySchema::enum_values("half", &["upper", "lower"]),
                PropertySchema::enum_values("hinge", &["left", "right"]),
                PropertySchema::bool("open"),
                PropertySchema::bool("powered"),
            ]
        };
        let door_defaults: &[(&str, &str)] = &[
            ("facing", "north"),
            ("half", "lower"),
            ("hinge", "left"),
            ("open", "false"),
            ("powered", "false"),
        ];

        let trapdoor_schema = || {
            vec![
                PropertySchema::enum_values("facing", &["north", "south", "west", "east"]),
                PropertySchema::enum_values("half", &["top", "bottom"]),
                PropertySchema::bool("open"),
                PropertySchema::bool("powered"),
                PropertySchema::bool("waterlogged"),
            ]
        };
        let trapdoor_defaults: &[(&str, &str)] = &[
            ("facing", "north"),
            ("half", "bottom"),
            ("open", "false"),
            ("powered", "false"),
            ("waterlogged", "false"),
        ];

        let fence_schema = || {
            vec![
                PropertySchema::bool("east"),
                PropertySchema::bool("north"),
                PropertySchema::bool("south"),
                PropertySchema::bool("waterlogged"),
                PropertySchema::bool("west"),
            ]
        };
        let fence_defaults: &[(&str, &str)] = &[
            ("east", "false"),
            ("north", "false"),
            ("south", "false"),
            ("waterlogged", "false"),
            ("west", "false"),
        ];

        let fence_gate_schema = || {
            vec![
                PropertySchema::enum_values("facing", &["north", "south", "west", "east"]),
                PropertySchema::bool("in_wall"),
                PropertySchema::bool("open"),
                PropertySchema::bool("powered"),
            ]
        };
        let fence_gate_defaults: &[(&str, &str)] = &[
            ("facing", "north"),
            ("in_wall", "false"),
            ("open", "false"),
            ("powered", "false"),
        ];

        let wall_schema = || {
            vec![
                PropertySchema::enum_values("east", &["none", "low", "tall"]),
                PropertySchema::enum_values("north", &["none", "low", "tall"]),
                PropertySchema::enum_values("south", &["none", "low", "tall"]),
                PropertySchema::bool("up"),
                PropertySchema::bool("waterlogged"),
                PropertySchema::enum_values("west", &["none", "low", "tall"]),
            ]
        };
        let wall_defaults: &[(&str, &str)] = &[
            ("east", "none"),
            ("north", "none"),
            ("south", "none"),
            ("up", "true"),
            ("waterlogged", "false"),
            ("west", "none"),
        ];

        let leaves_schema = || {
            vec![
                PropertySchema::int("distance", 1, 7),
                PropertySchema::bool("persistent"),
                PropertySchema::bool("waterlogged"),
            ]
        };
        let leaves_defaults: &[(&str, &str)] = &[
            ("distance", "7"),
            ("persistent", "false"),
            ("waterlogged", "false"),
        ];

        let lantern_schema = || {
            vec![
                PropertySchema::bool("hanging"),
                PropertySchema::bool("waterlogged"),
            ]
        };
        let lantern_defaults: &[(&str, &str)] = &[("hanging", "false"), ("waterlogged", "false")];

        let fluid_schema = || vec![PropertySchema::int("level", 0, 15)];
        let fluid_defaults: &[(&str, &str)] = &[("level", "0")];

        let furnace_schema = || {
            vec![
                PropertySchema::enum_values("facing", &["north", "south", "west", "east"]),
                PropertySchema::bool("lit"),
            ]
        };
        let furnace_defaults: &[(&str, &str)] = &[("facing", "north"), ("lit", "false")];

        let button_schema = || {
            vec![
                PropertySchema::enum_values("face", &["floor", "wall", "ceiling"]),
                PropertySchema::enum_values("facing", &["north", "south", "west", "east"]),
                PropertySchema::bool("powered"),
            ]
        };
        let button_defaults: &[(&str, &str)] = &[
            ("face", "wall"),
            ("facing", "north"),
            ("powered", "false"),
        ];

        // 1. Core terrain & natural blocks (placed first to match classic Minecraft palette order)
        push_plain(&mut entries, "stone");
        push_with(&mut entries, 
            "grass_block",
            vec![PropertySchema::bool("snowy")],
            &[("snowy", "false")],
        );
        push_plain(&mut entries, "dirt");
        push_plain(&mut entries, "cobblestone");
        push_plain(&mut entries, "oak_planks");
        push_with(&mut entries, "oak_sapling", vec![PropertySchema::int("stage", 0, 1)], &[("stage", "0")]);
        push_plain(&mut entries, "bedrock");
        push_with(&mut entries, "water", fluid_schema(), fluid_defaults);
        push_with(&mut entries, "lava", fluid_schema(), fluid_defaults);
        push_plain(&mut entries, "sand");
        push_plain(&mut entries, "red_sand");
        push_plain(&mut entries, "gravel");
        push_plain(&mut entries, "coarse_dirt");
        push_plain(&mut entries, "rooted_dirt");
        push_with(&mut entries, "podzol", vec![PropertySchema::bool("snowy")], &[("snowy", "false")]);
        push_with(&mut entries, "mycelium", vec![PropertySchema::bool("snowy")], &[("snowy", "false")]);
        push_plain(&mut entries, "dirt_path");
        push_with(&mut entries, "farmland", vec![PropertySchema::int("moisture", 0, 7)], &[("moisture", "0")]);
        push_plain(&mut entries, "mud");
        push_plain(&mut entries, "clay");
        push_plain(&mut entries, "granite");
        push_plain(&mut entries, "diorite");
        push_plain(&mut entries, "andesite");
        push_with(&mut entries, "deepslate", axis_schema(), axis_defaults);
        push_plain(&mut entries, "tuff");
        push_plain(&mut entries, "calcite");
        push_plain(&mut entries, "dripstone_block");
        push_plain(&mut entries, "obsidian");
        push_plain(&mut entries, "crying_obsidian");
        push_plain(&mut entries, "netherrack");
        push_plain(&mut entries, "soul_sand");
        push_plain(&mut entries, "soul_soil");
        push_with(&mut entries, "basalt", axis_schema(), axis_defaults);
        push_plain(&mut entries, "blackstone");
        push_plain(&mut entries, "magma_block");
        push_plain(&mut entries, "end_stone");
        push_plain(&mut entries, "ice");
        push_plain(&mut entries, "packed_ice");
        push_plain(&mut entries, "blue_ice");
        push_plain(&mut entries, "snow_block");
        push_with(&mut entries, "snow", vec![PropertySchema::int("layers", 1, 8)], &[("layers", "1")]);
        push_plain(&mut entries, "moss_block");
        push_plain(&mut entries, "amethyst_block");
        push_with(&mut entries, "hay_block", axis_schema(), axis_defaults);

        // Ores
        for ore in [
            "coal_ore",
            "iron_ore",
            "copper_ore",
            "gold_ore",
            "redstone_ore",
            "lapis_ore",
            "diamond_ore",
            "emerald_ore",
            "deepslate_coal_ore",
            "deepslate_iron_ore",
            "deepslate_gold_ore",
            "deepslate_redstone_ore",
            "deepslate_diamond_ore",
        ] {
            push_plain(&mut entries, ore);
        }

        // Logs & leaves
        for log in [
            "oak_log",
            "spruce_log",
            "birch_log",
            "jungle_log",
            "acacia_log",
            "dark_oak_log",
            "mangrove_log",
            "cherry_log",
            "stripped_oak_log",
            "stripped_spruce_log",
            "stripped_birch_log",
            "stripped_dark_oak_log",
        ] {
            push_with(&mut entries, log, axis_schema(), axis_defaults);
        }
        for leaves in [
            "oak_leaves",
            "spruce_leaves",
            "birch_leaves",
            "jungle_leaves",
            "acacia_leaves",
            "dark_oak_leaves",
            "cherry_leaves",
            "azalea_leaves",
        ] {
            push_with(&mut entries, leaves, leaves_schema(), leaves_defaults);
        }
        for sap in ["spruce_sapling", "birch_sapling", "cherry_sapling"] {
            push_with(&mut entries, sap, vec![PropertySchema::int("stage", 0, 1)], &[("stage", "0")]);
        }

        // Flora & plants
        for flora in [
            "short_grass",
            "tall_grass",
            "fern",
            "dandelion",
            "poppy",
            "blue_orchid",
            "allium",
            "azure_bluet",
            "red_tulip",
            "oxeye_daisy",
            "cornflower",
            "lily_of_the_valley",
            "sunflower",
            "rose_bush",
            "dead_bush",
            "lily_pad",
            "brown_mushroom",
            "red_mushroom",
            "pumpkin",
            "melon",
        ] {
            push_plain(&mut entries, flora);
        }
        push_with(&mut entries, "cactus", vec![PropertySchema::int("age", 0, 15)], &[("age", "0")]);
        push_with(&mut entries, "sugar_cane", vec![PropertySchema::int("age", 0, 15)], &[("age", "0")]);
        push_with(&mut entries, 
            "bamboo",
            vec![
                PropertySchema::int("age", 0, 1),
                PropertySchema::enum_values("leaves", &["none", "small", "large"]),
                PropertySchema::int("stage", 0, 1),
            ],
            &[("age", "0"), ("leaves", "none"), ("stage", "0")],
        );
        push_with(&mut entries, 
            "vine",
            vec![
                PropertySchema::bool("east"),
                PropertySchema::bool("north"),
                PropertySchema::bool("south"),
                PropertySchema::bool("up"),
                PropertySchema::bool("west"),
            ],
            &[
                ("east", "false"),
                ("north", "false"),
                ("south", "false"),
                ("up", "false"),
                ("west", "false"),
            ],
        );

        // 2. Building blocks: planks, stone/brick variants, metals, stairs, slabs, doors, fences
        for building in [
            "spruce_planks",
            "birch_planks",
            "jungle_planks",
            "acacia_planks",
            "dark_oak_planks",
            "mangrove_planks",
            "cherry_planks",
            "bamboo_planks",
            "crimson_planks",
            "warped_planks",
            "mossy_cobblestone",
            "smooth_stone",
            "stone_bricks",
            "mossy_stone_bricks",
            "cracked_stone_bricks",
            "chiseled_stone_bricks",
            "polished_granite",
            "polished_diorite",
            "polished_andesite",
            "cobbled_deepslate",
            "polished_deepslate",
            "deepslate_bricks",
            "deepslate_tiles",
            "bricks",
            "mud_bricks",
            "sandstone",
            "smooth_sandstone",
            "chiseled_sandstone",
            "cut_sandstone",
            "red_sandstone",
            "prismarine",
            "dark_prismarine",
            "quartz_block",
            "smooth_quartz",
            "nether_bricks",
            "polished_blackstone_bricks",
            "end_stone_bricks",
            "purpur_block",
            "copper_block",
            "cut_copper",
            "oxidized_copper",
            "iron_block",
            "gold_block",
            "diamond_block",
            "emerald_block",
            "netherite_block",
        ] {
            push_plain(&mut entries, building);
        }
        push_with(&mut entries, "quartz_pillar", axis_schema(), axis_defaults);
        push_with(&mut entries, "chain", axis_schema(), axis_defaults);

        for stairs in [
            "oak_stairs",
            "spruce_stairs",
            "birch_stairs",
            "dark_oak_stairs",
            "cherry_stairs",
            "cobblestone_stairs",
            "stone_brick_stairs",
            "brick_stairs",
            "sandstone_stairs",
            "quartz_stairs",
            "deepslate_brick_stairs",
        ] {
            push_with(&mut entries, stairs, stairs_schema(), stairs_defaults);
        }
        for slab in [
            "oak_slab",
            "spruce_slab",
            "birch_slab",
            "dark_oak_slab",
            "cobblestone_slab",
            "stone_brick_slab",
            "smooth_stone_slab",
            "brick_slab",
            "sandstone_slab",
            "quartz_slab",
        ] {
            push_with(&mut entries, slab, slab_schema(), slab_defaults);
        }
        for fence in ["oak_fence", "spruce_fence", "birch_fence", "nether_brick_fence"] {
            push_with(&mut entries, fence, fence_schema(), fence_defaults);
        }
        for gate in ["oak_fence_gate", "spruce_fence_gate", "birch_fence_gate"] {
            push_with(&mut entries, gate, fence_gate_schema(), fence_gate_defaults);
        }
        for wall in [
            "cobblestone_wall",
            "stone_brick_wall",
            "deepslate_brick_wall",
            "sandstone_wall",
        ] {
            push_with(&mut entries, wall, wall_schema(), wall_defaults);
        }
        push_with(&mut entries, "iron_bars", fence_schema(), fence_defaults);
        for door in ["oak_door", "spruce_door", "birch_door", "iron_door"] {
            push_with(&mut entries, door, door_schema(), door_defaults);
        }
        for trapdoor in [
            "oak_trapdoor",
            "spruce_trapdoor",
            "birch_trapdoor",
            "iron_trapdoor",
        ] {
            push_with(&mut entries, trapdoor, trapdoor_schema(), trapdoor_defaults);
        }

        // 3. Colored blocks (wool, concrete, terracotta, glass, candles, beds)
        const COLORS: [&str; 16] = [
            "white",
            "light_gray",
            "gray",
            "black",
            "brown",
            "red",
            "orange",
            "yellow",
            "lime",
            "green",
            "cyan",
            "light_blue",
            "blue",
            "purple",
            "magenta",
            "pink",
        ];
        for color in COLORS {
            push_plain(&mut entries, &format!("{color}_wool"));
        }
        for color in [
            "white", "light_gray", "gray", "black", "brown", "red", "orange", "yellow", "lime",
            "green", "cyan", "light_blue", "blue", "purple", "magenta", "pink",
        ] {
            push_plain(&mut entries, &format!("{color}_concrete"));
        }
        push_plain(&mut entries, "terracotta");
        for color in ["white", "red", "orange", "yellow", "cyan", "blue", "brown"] {
            push_plain(&mut entries, &format!("{color}_terracotta"));
        }
        push_plain(&mut entries, "glass");
        push_with(&mut entries, "glass_pane", fence_schema(), fence_defaults);
        push_plain(&mut entries, "tinted_glass");
        for color in ["white", "red", "orange", "yellow", "lime", "cyan", "blue", "purple", "black"]
        {
            push_plain(&mut entries, &format!("{color}_stained_glass"));
        }
        for color in ["white", "red", "blue", "green"] {
            push_plain(&mut entries, &format!("{color}_carpet"));
        }
        for bed in ["red_bed", "white_bed", "blue_bed"] {
            push_with(&mut entries, 
                bed,
                vec![
                    PropertySchema::enum_values("facing", &["north", "south", "west", "east"]),
                    PropertySchema::bool("occupied"),
                    PropertySchema::enum_values("part", &["head", "foot"]),
                ],
                &[("facing", "north"), ("occupied", "false"), ("part", "foot")],
            );
        }
        push_with(&mut entries, 
            "candle",
            vec![
                PropertySchema::int("candles", 1, 4),
                PropertySchema::bool("lit"),
                PropertySchema::bool("waterlogged"),
            ],
            &[("candles", "1"), ("lit", "false"), ("waterlogged", "false")],
        );

        // 4. Functional blocks (workstations, lighting, storage, utilities)
        push_plain(&mut entries, "crafting_table");
        push_with(&mut entries, "furnace", furnace_schema(), furnace_defaults);
        push_with(&mut entries, "blast_furnace", furnace_schema(), furnace_defaults);
        push_with(&mut entries, "smoker", furnace_schema(), furnace_defaults);
        push_with(&mut entries, 
            "chest",
            vec![
                PropertySchema::enum_values("facing", &["north", "south", "west", "east"]),
                PropertySchema::enum_values("type", &["single", "left", "right"]),
                PropertySchema::bool("waterlogged"),
            ],
            &[
                ("facing", "north"),
                ("type", "single"),
                ("waterlogged", "false"),
            ],
        );
        push_with(&mut entries, 
            "barrel",
            vec![
                PropertySchema::enum_values(
                    "facing",
                    &["north", "east", "south", "west", "up", "down"],
                ),
                PropertySchema::bool("open"),
            ],
            &[("facing", "up"), ("open", "false")],
        );
        push_with(&mut entries, 
            "ender_chest",
            vec![
                PropertySchema::enum_values("facing", &["north", "south", "west", "east"]),
                PropertySchema::bool("waterlogged"),
            ],
            &[("facing", "north"), ("waterlogged", "false")],
        );
        push_with(&mut entries, "shulker_box", all_facing_schema(), &[("facing", "up")]);
        push_with(&mut entries, "anvil", horizontal_facing_schema(), facing_north);
        push_plain(&mut entries, "smithing_table");
        push_with(&mut entries, "stonecutter", horizontal_facing_schema(), facing_north);
        push_with(&mut entries, "loom", horizontal_facing_schema(), facing_north);
        push_plain(&mut entries, "cartography_table");
        push_plain(&mut entries, "fletching_table");
        push_plain(&mut entries, "enchanting_table");
        push_plain(&mut entries, "bookshelf");
        push_with(&mut entries, 
            "lectern",
            vec![
                PropertySchema::enum_values("facing", &["north", "south", "west", "east"]),
                PropertySchema::bool("has_book"),
                PropertySchema::bool("powered"),
            ],
            &[
                ("facing", "north"),
                ("has_book", "false"),
                ("powered", "false"),
            ],
        );
        push_plain(&mut entries, "jukebox");
        push_plain(&mut entries, "beacon");
        push_plain(&mut entries, "cauldron");
        push_plain(&mut entries, "glowstone");
        push_plain(&mut entries, "sea_lantern");
        push_plain(&mut entries, "torch");
        push_plain(&mut entries, "soul_torch");
        push_with(&mut entries, "lantern", lantern_schema(), lantern_defaults);
        push_with(&mut entries, "soul_lantern", lantern_schema(), lantern_defaults);
        push_with(&mut entries, 
            "campfire",
            vec![
                PropertySchema::enum_values("facing", &["north", "south", "west", "east"]),
                PropertySchema::bool("lit"),
                PropertySchema::bool("signal_fire"),
                PropertySchema::bool("waterlogged"),
            ],
            &[
                ("facing", "north"),
                ("lit", "true"),
                ("signal_fire", "false"),
                ("waterlogged", "false"),
            ],
        );
        push_with(&mut entries, 
            "ladder",
            vec![
                PropertySchema::enum_values("facing", &["north", "south", "west", "east"]),
                PropertySchema::bool("waterlogged"),
            ],
            &[("facing", "north"), ("waterlogged", "false")],
        );
        push_plain(&mut entries, "flower_pot");
        push_with(&mut entries, "composter", vec![PropertySchema::int("level", 0, 8)], &[("level", "0")]);
        push_plain(&mut entries, "sponge");
        push_plain(&mut entries, "lodestone");

        // 5. Redstone & mechanisms
        push_with(&mut entries, 
            "redstone_wire",
            vec![
                PropertySchema::enum_values("east", &["up", "side", "none"]),
                PropertySchema::enum_values("north", &["up", "side", "none"]),
                PropertySchema::int("power", 0, 15),
                PropertySchema::enum_values("south", &["up", "side", "none"]),
                PropertySchema::enum_values("west", &["up", "side", "none"]),
            ],
            &[
                ("east", "none"),
                ("north", "none"),
                ("power", "0"),
                ("south", "none"),
                ("west", "none"),
            ],
        );
        push_plain(&mut entries, "redstone_block");
        push_with(&mut entries, 
            "redstone_torch",
            vec![PropertySchema::bool("lit")],
            &[("lit", "true")],
        );
        push_with(&mut entries, 
            "redstone_lamp",
            vec![PropertySchema::bool("lit")],
            &[("lit", "false")],
        );
        push_with(&mut entries, 
            "repeater",
            vec![
                PropertySchema::int("delay", 1, 4),
                PropertySchema::enum_values("facing", &["north", "south", "west", "east"]),
                PropertySchema::bool("locked"),
                PropertySchema::bool("powered"),
            ],
            &[
                ("delay", "1"),
                ("facing", "north"),
                ("locked", "false"),
                ("powered", "false"),
            ],
        );
        push_with(&mut entries, 
            "comparator",
            vec![
                PropertySchema::enum_values("facing", &["north", "south", "west", "east"]),
                PropertySchema::enum_values("mode", &["compare", "subtract"]),
                PropertySchema::bool("powered"),
            ],
            &[
                ("facing", "north"),
                ("mode", "compare"),
                ("powered", "false"),
            ],
        );
        for piston in ["piston", "sticky_piston"] {
            push_with(&mut entries, 
                piston,
                vec![
                    PropertySchema::bool("extended"),
                    PropertySchema::enum_values(
                        "facing",
                        &["north", "east", "south", "west", "up", "down"],
                    ),
                ],
                &[("extended", "false"), ("facing", "north")],
            );
        }
        push_with(&mut entries, 
            "observer",
            vec![
                PropertySchema::enum_values(
                    "facing",
                    &["north", "east", "south", "west", "up", "down"],
                ),
                PropertySchema::bool("powered"),
            ],
            &[("facing", "south"), ("powered", "false")],
        );
        for disp in ["dispenser", "dropper"] {
            push_with(&mut entries, 
                disp,
                vec![
                    PropertySchema::enum_values(
                        "facing",
                        &["north", "east", "south", "west", "up", "down"],
                    ),
                    PropertySchema::bool("triggered"),
                ],
                &[("facing", "north"), ("triggered", "false")],
            );
        }
        push_with(&mut entries, 
            "hopper",
            vec![
                PropertySchema::bool("enabled"),
                PropertySchema::enum_values("facing", &["down", "north", "south", "west", "east"]),
            ],
            &[("enabled", "true"), ("facing", "down")],
        );
        push_with(&mut entries, "lever", button_schema(), button_defaults);
        push_with(&mut entries, "oak_button", button_schema(), button_defaults);
        push_with(&mut entries, "stone_button", button_schema(), button_defaults);
        push_with(&mut entries, 
            "oak_pressure_plate",
            vec![PropertySchema::bool("powered")],
            &[("powered", "false")],
        );
        push_with(&mut entries, 
            "stone_pressure_plate",
            vec![PropertySchema::bool("powered")],
            &[("powered", "false")],
        );
        push_with(&mut entries, 
            "daylight_detector",
            vec![
                PropertySchema::bool("inverted"),
                PropertySchema::int("power", 0, 15),
            ],
            &[("inverted", "false"), ("power", "0")],
        );
        push_with(&mut entries, "target", vec![PropertySchema::int("power", 0, 15)], &[("power", "0")]);
        push_with(&mut entries, 
            "note_block",
            vec![
                PropertySchema::int("note", 0, 24),
                PropertySchema::bool("powered"),
            ],
            &[("note", "0"), ("powered", "false")],
        );
        push_with(&mut entries, "tnt", vec![PropertySchema::bool("unstable")], &[("unstable", "false")]);
        push_with(&mut entries, 
            "rail",
            vec![
                PropertySchema::enum_values(
                    "shape",
                    &[
                        "north_south",
                        "east_west",
                        "ascending_east",
                        "ascending_west",
                        "ascending_north",
                        "ascending_south",
                        "south_east",
                        "south_west",
                        "north_west",
                        "north_east",
                    ],
                ),
                PropertySchema::bool("waterlogged"),
            ],
            &[("shape", "north_south"), ("waterlogged", "false")],
        );
        push_with(&mut entries, 
            "powered_rail",
            vec![
                PropertySchema::bool("powered"),
                PropertySchema::enum_values(
                    "shape",
                    &[
                        "north_south",
                        "east_west",
                        "ascending_east",
                        "ascending_west",
                        "ascending_north",
                        "ascending_south",
                    ],
                ),
                PropertySchema::bool("waterlogged"),
            ],
            &[
                ("powered", "false"),
                ("shape", "north_south"),
                ("waterlogged", "false"),
            ],
        );
        push_plain(&mut entries, "slime_block");
        push_plain(&mut entries, "honey_block");

        Self { entries }
    }
}

/// Computes match rank (lower = better match) for ranked catalog search.
fn match_rank(entry: &BlockEntry, query_lower: &str, tokens: &[&str]) -> Option<u8> {
    let short_id = strip_namespace(&entry.id).to_ascii_lowercase();
    let display_lower = entry.display_name.to_ascii_lowercase();

    // Tier 0: Exact match
    if short_id == query_lower || display_lower == query_lower || entry.id == query_lower {
        return Some(0);
    }

    // Tier 1: Prefix match on short_id or display_name
    if short_id.starts_with(query_lower) || display_lower.starts_with(query_lower) {
        return Some(1);
    }

    // Tier 2: Word-prefix match on any `_` or space-delimited word
    if short_id.split('_').any(|w| w.starts_with(query_lower))
        || display_lower.split_whitespace().any(|w| w.starts_with(query_lower))
    {
        return Some(2);
    }

    // Tier 3: Substring match on full query
    if short_id.contains(query_lower) || display_lower.contains(query_lower) {
        return Some(3);
    }

    // Tier 4: Multi-word token match (every token must appear somewhere in id or display name)
    if tokens.len() > 1
        && tokens
            .iter()
            .all(|tok| short_id.contains(tok) || display_lower.contains(tok))
    {
        // Promote if every token matches a word prefix
        let all_word_prefix = tokens.iter().all(|tok| {
            short_id.split('_').any(|w| w.starts_with(tok))
                || display_lower.split_whitespace().any(|w| w.starts_with(tok))
        });
        return Some(if all_word_prefix { 2 } else { 4 });
    }

    None
}
