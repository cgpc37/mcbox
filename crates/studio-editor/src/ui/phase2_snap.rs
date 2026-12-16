//! Phase 2 Core Types, Catalogs, Preview States, and Smart Context-Aware Auto-Snap.
//!
//! Provides:
//! - [`SchematicPreviewState`], [`schematic_preview_key`], and [`schematic_thumb_key`] for the
//!   Real GPU Minecraft 26.3 Structure Preview & 40×40 Library Thumbnails.
//! - [`CatalogItemEntry`], [`PaintingVariantEntry`], [`ItemPreviewState`], and [`SceneItemProp`]
//!   for Equipment, Items & Weapons, Paintings, and keyframed 3D item props.
//! - Pure, unit-tested Smart Auto-Snap resolution ([`resolve_wall_decor_block_state`],
//!   [`resolve_auto_snap_target`], [`apply_auto_snap_drop`]) turning Workbench drags / clicks over
//!   Characters, Mobs, Armor Stands, Item Frames, Walls, Ceilings, and Floors into authentic
//!   Minecraft 26.3 actions.

use super::{Selection, StudioCommand, StudioState};
use crate::gizmo::{GizmoMode, intersect_ray_obb};
use crate::ui::viewport::ray_intersect_horizontal_plane;
use crate::voxel_edit::VoxelHit;
use egui::Color32;
use glam::{IVec3, Mat4, Vec3};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use studio_timeline::{
    ActorEquipmentSlot, BoneId, ObjectTransformTrack, ParentConstraintTrack,
};
use studio_world::Schematic;

// ============================================================================
// 1. Real GPU Structure Preview State & Deterministic Invalidation Keys
// ============================================================================

/// Default 3/4 turntable yaw (radians) for the Real GPU Structure Preview.
pub const DEFAULT_SCHEMATIC_ORBIT_YAW: f32 = 0.65;
/// Default 3/4 turntable pitch (radians) for the Real GPU Structure Preview.
pub const DEFAULT_SCHEMATIC_ORBIT_PITCH: f32 = 0.38;
/// Default turntable zoom factor (`1.0` = auto-framed 100%).
pub const DEFAULT_SCHEMATIC_ZOOM: f32 = 1.0;

/// GPU offscreen preview bridge state for the Schematics panel and 40×40 library thumbnails.
///
/// Populated by `studio-engine`'s `SchematicPreviewPass`; read & mutated interactively by
/// `crates/studio-editor/src/ui/schematics_panel.rs`.
#[derive(Clone, Debug)]
pub struct SchematicPreviewState {
    pub primary_texture_id: Option<egui::TextureId>,
    pub thumbnails: BTreeMap<String, egui::TextureId>,
    pub active_key: Option<String>,
    pub orbit_yaw: f32,
    pub orbit_pitch: f32,
    pub zoom: f32,
    pub needs_render: bool,
    pub pending_thumbnails: Vec<String>,
}

impl Default for SchematicPreviewState {
    fn default() -> Self {
        Self {
            primary_texture_id: None,
            thumbnails: BTreeMap::new(),
            active_key: None,
            orbit_yaw: DEFAULT_SCHEMATIC_ORBIT_YAW,
            orbit_pitch: DEFAULT_SCHEMATIC_ORBIT_PITCH,
            zoom: DEFAULT_SCHEMATIC_ZOOM,
            needs_render: true,
            pending_thumbnails: Vec::new(),
        }
    }
}

impl SchematicPreviewState {
    /// Resets orbit yaw, pitch, and zoom back to the default 3/4 hero angle and marks dirty.
    pub fn reset_camera(&mut self) {
        self.orbit_yaw = DEFAULT_SCHEMATIC_ORBIT_YAW;
        self.orbit_pitch = DEFAULT_SCHEMATIC_ORBIT_PITCH;
        self.zoom = DEFAULT_SCHEMATIC_ZOOM;
        self.needs_render = true;
    }

    /// Updates the active primary preview key, marking `needs_render = true` whenever the
    /// selected schematic, its voxel contents, or its paste transform changes.
    pub fn sync_active_key(&mut self, key: String) -> bool {
        if self.active_key.as_deref() != Some(key.as_str()) {
            self.active_key = Some(key);
            self.needs_render = true;
            true
        } else {
            false
        }
    }

    /// Queues a thumbnail key for lazy GPU rendering if not already cached or queued.
    pub fn request_thumbnail(&mut self, key: String) {
        if !self.thumbnails.contains_key(&key)
            && !self.pending_thumbnails.iter().any(|k| k == &key)
        {
            self.pending_thumbnails.push(key);
        }
    }
}

/// Deterministic 64-bit FNV-1a hash over schematic palette & voxel data so any edit invalidates
/// GPU preview caches immediately and deterministically across sessions.
fn schematic_content_hash(schem: &Schematic) -> u64 {
    const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
    const FNV_PRIME: u64 = 0x0100_0000_01b3;
    let mut h = FNV_OFFSET;
    let mut feed = |bytes: &[u8]| {
        for &b in bytes {
            h ^= u64::from(b);
            h = h.wrapping_mul(FNV_PRIME);
        }
    };
    feed(schem.id.as_bytes());
    feed(&[0xff]);
    for dim in schem.size {
        feed(&dim.to_le_bytes());
    }
    feed(&(schem.palette.len() as u64).to_le_bytes());
    for entry in &schem.palette {
        feed(entry.as_bytes());
        feed(&[0xfe]);
    }
    feed(&(schem.voxels.len() as u64).to_le_bytes());
    // Sample every voxel up to 4096, or strided over very large schematics for O(1) UI cost.
    let len = schem.voxels.len();
    let step = (len / 4096).max(1);
    let mut i = 0usize;
    while i < len {
        let v = schem.voxels[i];
        for coord in v {
            feed(&coord.to_le_bytes());
        }
        i += step;
    }
    if len > 0
        && let Some(last) = schem.voxels.last()
    {
        for coord in last {
            feed(&coord.to_le_bytes());
        }
    }
    h
}

/// Computes a deterministic cache key for the live primary GPU structure preview, incorporating
/// schematic identity, dimensions, voxel count, palette/voxel content hash, and paste transforms.
pub fn schematic_preview_key(
    schem: &Schematic,
    rot_steps: u8,
    flip_x: bool,
    flip_z: bool,
) -> String {
    let hash = schematic_content_hash(schem);
    format!(
        "{}|{}x{}x{}|n={}|h={:016x}|r={}|fx={}|fz={}",
        schem.id,
        schem.size[0],
        schem.size[1],
        schem.size[2],
        schem.voxels.len(),
        hash,
        rot_steps % 4,
        u8::from(flip_x),
        u8::from(flip_z),
    )
}

/// Computes a deterministic cache key for a schematic's 40×40 library GPU thumbnail (unrotated).
pub fn schematic_thumb_key(schem: &Schematic) -> String {
    let hash = schematic_content_hash(schem);
    format!(
        "{}|{}x{}x{}|n={}|h={:016x}",
        schem.id,
        schem.size[0],
        schem.size[1],
        schem.size[2],
        schem.voxels.len(),
        hash,
    )
}

// ============================================================================
// 2. Live Item & Painting Catalogs, Item GPU Preview State & SceneItemProp
// ============================================================================

/// Live Minecraft 26.3 item catalog entry (curated starter list replaced at runtime by
/// `bridge.list_items()` with all 2,156 registered items).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CatalogItemEntry {
    pub id: String,
    pub display_name: String,
}

/// Live Minecraft 26.3 painting variant entry (populated at runtime by
/// `bridge.list_painting_variants()`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PaintingVariantEntry {
    pub id: String,
    pub width: i32,
    pub height: i32,
}

impl PaintingVariantEntry {
    /// Human-readable painting title derived from its variant ID (e.g. `skull_and_roses` -> `Skull And Roses`).
    pub fn display_name(&self) -> String {
        pretty_item_display_name(&self.id)
    }

    /// Block dimensions label (e.g. `4×3`).
    pub fn dims_label(&self) -> String {
        format!("{}×{}", self.width.max(1), self.height.max(1))
    }
}

/// Formats any namespaced Minecraft ID (e.g. `"minecraft:diamond_sword"` or `"skull_and_roses"`)
/// into a crisp Title-Case label (`"Diamond Sword"`).
pub fn pretty_item_display_name(item_id: &str) -> String {
    let bare = item_id
        .trim()
        .split('[').next().unwrap_or(item_id)
        .rsplit_once(':')
        .map(|(_, rest)| rest)
        .unwrap_or(item_id.trim());
    let mut out = String::new();
    for (idx, part) in bare.split('_').filter(|p| !p.is_empty()).enumerate() {
        if idx > 0 {
            out.push(' ');
        }
        let mut chars = part.chars();
        if let Some(first) = chars.next() {
            for up in first.to_uppercase() {
                out.push(up);
            }
            out.push_str(chars.as_str());
        }
    }
    if out.is_empty() {
        item_id.to_string()
    } else {
        out
    }
}

/// Normalizes an item ID to lowercase with a `"minecraft:"` namespace when omitted.
pub fn normalize_item_id(item_id: &str) -> String {
    let trimmed = item_id.trim().to_ascii_lowercase();
    if trimmed.is_empty() {
        return String::new();
    }
    if trimmed.contains(':') {
        trimmed
    } else {
        format!("minecraft:{trimmed}")
    }
}

/// Curated vanilla starter item catalog so headless tests and pre-world Studio UI always expose
/// armor, weapons, tools, ranged gear, shields, magic items, food, and decor.
pub fn default_item_catalog() -> Vec<CatalogItemEntry> {
    const IDS: &[&str] = &[
        // Armor & Equipment
        "minecraft:netherite_helmet",
        "minecraft:netherite_chestplate",
        "minecraft:netherite_leggings",
        "minecraft:netherite_boots",
        "minecraft:diamond_helmet",
        "minecraft:diamond_chestplate",
        "minecraft:diamond_leggings",
        "minecraft:diamond_boots",
        "minecraft:iron_helmet",
        "minecraft:iron_chestplate",
        "minecraft:iron_leggings",
        "minecraft:iron_boots",
        "minecraft:golden_helmet",
        "minecraft:golden_chestplate",
        "minecraft:golden_leggings",
        "minecraft:golden_boots",
        "minecraft:chainmail_helmet",
        "minecraft:chainmail_chestplate",
        "minecraft:chainmail_leggings",
        "minecraft:chainmail_boots",
        "minecraft:leather_helmet",
        "minecraft:leather_chestplate",
        "minecraft:leather_leggings",
        "minecraft:leather_boots",
        "minecraft:turtle_helmet",
        "minecraft:elytra",
        "minecraft:wolf_armor",
        "minecraft:leather_horse_armor",
        "minecraft:iron_horse_armor",
        "minecraft:golden_horse_armor",
        "minecraft:diamond_horse_armor",
        "minecraft:shield",
        "minecraft:carved_pumpkin",
        "minecraft:skeleton_skull",
        "minecraft:wither_skeleton_skull",
        "minecraft:zombie_head",
        "minecraft:creeper_head",
        "minecraft:piglin_head",
        "minecraft:dragon_head",
        "minecraft:player_head",
        "minecraft:saddle",
        // Weapons
        "minecraft:netherite_sword",
        "minecraft:diamond_sword",
        "minecraft:iron_sword",
        "minecraft:golden_sword",
        "minecraft:stone_sword",
        "minecraft:wooden_sword",
        "minecraft:mace",
        "minecraft:trident",
        "minecraft:netherite_axe",
        "minecraft:diamond_axe",
        "minecraft:iron_axe",
        "minecraft:golden_axe",
        "minecraft:stone_axe",
        "minecraft:wooden_axe",
        // Ranged
        "minecraft:bow",
        "minecraft:crossbow",
        "minecraft:arrow",
        "minecraft:spectral_arrow",
        "minecraft:wind_charge",
        "minecraft:snowball",
        "minecraft:ender_pearl",
        "minecraft:fire_charge",
        "minecraft:splash_potion",
        // Tools
        "minecraft:netherite_pickaxe",
        "minecraft:diamond_pickaxe",
        "minecraft:iron_pickaxe",
        "minecraft:golden_pickaxe",
        "minecraft:stone_pickaxe",
        "minecraft:wooden_pickaxe",
        "minecraft:netherite_shovel",
        "minecraft:diamond_shovel",
        "minecraft:iron_shovel",
        "minecraft:netherite_hoe",
        "minecraft:diamond_hoe",
        "minecraft:shears",
        "minecraft:flint_and_steel",
        "minecraft:fishing_rod",
        "minecraft:spyglass",
        "minecraft:brush",
        "minecraft:compass",
        "minecraft:recovery_compass",
        "minecraft:clock",
        "minecraft:lead",
        "minecraft:name_tag",
        "minecraft:bucket",
        "minecraft:water_bucket",
        "minecraft:lava_bucket",
        "minecraft:milk_bucket",
        // Magic & Utility
        "minecraft:totem_of_undying",
        "minecraft:enchanted_book",
        "minecraft:book",
        "minecraft:writable_book",
        "minecraft:ender_eye",
        "minecraft:nether_star",
        "minecraft:end_crystal",
        "minecraft:experience_bottle",
        "minecraft:potion",
        "minecraft:firework_rocket",
        "minecraft:goat_horn",
        "minecraft:music_disc_cat",
        "minecraft:music_disc_pigstep",
        "minecraft:emerald",
        "minecraft:diamond",
        "minecraft:gold_ingot",
        "minecraft:iron_ingot",
        "minecraft:netherite_ingot",
        "minecraft:amethyst_shard",
        "minecraft:blaze_rod",
        "minecraft:breeze_rod",
        "minecraft:heart_of_the_sea",
        "minecraft:torch",
        "minecraft:soul_torch",
        "minecraft:redstone_torch",
        "minecraft:lantern",
        "minecraft:soul_lantern",
        "minecraft:bone",
        "minecraft:feather",
        "minecraft:glowstone_dust",
        // Food
        "minecraft:apple",
        "minecraft:golden_apple",
        "minecraft:enchanted_golden_apple",
        "minecraft:bread",
        "minecraft:cooked_beef",
        "minecraft:cooked_porkchop",
        "minecraft:cooked_chicken",
        "minecraft:cooked_salmon",
        "minecraft:golden_carrot",
        "minecraft:carrot",
        "minecraft:baked_potato",
        "minecraft:cookie",
        "minecraft:pumpkin_pie",
        "minecraft:cake",
        "minecraft:sweet_berries",
        "minecraft:glow_berries",
        "minecraft:honey_bottle",
        "minecraft:suspicious_stew",
        "minecraft:melon_slice",
        "minecraft:chorus_fruit",
        // Decor
        "minecraft:painting",
        "minecraft:item_frame",
        "minecraft:glow_item_frame",
        "minecraft:armor_stand",
        "minecraft:oak_sign",
        "minecraft:oak_hanging_sign",
        "minecraft:chest",
        "minecraft:barrel",
        "minecraft:campfire",
        "minecraft:soul_campfire",
        "minecraft:ladder",
        "minecraft:lever",
        "minecraft:oak_button",
        "minecraft:red_banner",
        "minecraft:blue_banner",
        "minecraft:white_banner",
        "minecraft:flower_pot",
        "minecraft:bell",
        "minecraft:candle",
    ];
    let mut entries: Vec<CatalogItemEntry> = IDS
        .iter()
        .map(|&id| CatalogItemEntry {
            id: id.to_string(),
            display_name: pretty_item_display_name(id),
        })
        .collect();
    entries.sort_by(|a, b| a.display_name.cmp(&b.display_name));
    entries.dedup_by(|a, b| a.id == b.id);
    entries
}

/// Canonical vanilla Minecraft 26.3 painting variants with exact block dimensions.
pub fn default_painting_variants() -> Vec<PaintingVariantEntry> {
    const VARIANTS: &[(&str, i32, i32)] = &[
        // 1×1
        ("kebab", 1, 1),
        ("aztec", 1, 1),
        ("alban", 1, 1),
        ("aztec2", 1, 1),
        ("bomb", 1, 1),
        ("plant", 1, 1),
        ("wasteland", 1, 1),
        ("meditative", 1, 1),
        // 2×1
        ("pool", 2, 1),
        ("courbet", 2, 1),
        ("sea", 2, 1),
        ("sunset", 2, 1),
        ("creebet", 2, 1),
        // 1×2
        ("wanderer", 1, 2),
        ("graham", 1, 2),
        ("prairie_ride", 1, 2),
        // 2×2
        ("match", 2, 2),
        ("bust", 2, 2),
        ("stage", 2, 2),
        ("void", 2, 2),
        ("skull_and_roses", 2, 2),
        ("wither", 2, 2),
        ("baroque", 2, 2),
        ("humble", 2, 2),
        // 3×3
        ("bouquet", 3, 3),
        ("cavebird", 3, 3),
        ("cotan", 3, 3),
        ("endboss", 3, 3),
        ("fern", 3, 3),
        ("owlemons", 3, 3),
        ("sunflowers", 3, 3),
        ("tides", 3, 3),
        // 3×4
        ("backyard", 3, 4),
        ("pond", 3, 4),
        // 4×2
        ("fighters", 4, 2),
        ("changing", 4, 2),
        ("finding", 4, 2),
        ("lowmist", 4, 2),
        ("passage", 4, 2),
        // 4×3
        ("skeleton", 4, 3),
        ("donkey_kong", 4, 3),
        // 4×4
        ("pointer", 4, 4),
        ("pigscene", 4, 4),
        ("burning_skull", 4, 4),
        ("orb", 4, 4),
        ("unpacked", 4, 4),
    ];
    VARIANTS
        .iter()
        .map(|&(id, width, height)| PaintingVariantEntry {
            id: id.to_string(),
            width,
            height,
        })
        .collect()
}

/// Default 3D item preview turntable yaw (radians).
pub const DEFAULT_ITEM_ORBIT_YAW: f32 = 0.55;
/// Default 3D item preview turntable pitch (radians).
pub const DEFAULT_ITEM_ORBIT_PITCH: f32 = 0.25;

/// GPU preview bridge state for 3D Equipment & Items in the Workbench.
#[derive(Clone, Debug)]
pub struct ItemPreviewState {
    pub primary_texture_id: Option<egui::TextureId>,
    pub active_item_id: Option<String>,
    pub orbit_yaw: f32,
    pub orbit_pitch: f32,
    pub needs_render: bool,
    pub thumbnails: BTreeMap<String, egui::TextureId>,
    pub pending_thumbnails: Vec<String>,
}

impl Default for ItemPreviewState {
    fn default() -> Self {
        Self {
            primary_texture_id: None,
            active_item_id: None,
            orbit_yaw: DEFAULT_ITEM_ORBIT_YAW,
            orbit_pitch: DEFAULT_ITEM_ORBIT_PITCH,
            needs_render: true,
            thumbnails: BTreeMap::new(),
            pending_thumbnails: Vec::new(),
        }
    }
}

impl ItemPreviewState {
    pub fn reset_orbit(&mut self) {
        self.orbit_yaw = DEFAULT_ITEM_ORBIT_YAW;
        self.orbit_pitch = DEFAULT_ITEM_ORBIT_PITCH;
        self.needs_render = true;
    }

    pub fn sync_active_item(&mut self, item_id: &str) {
        if self.active_item_id.as_deref() != Some(item_id) {
            self.active_item_id = Some(item_id.to_string());
            self.needs_render = true;
        }
    }

    pub fn request_thumbnail(&mut self, item_id: &str) {
        if !self.thumbnails.contains_key(item_id)
            && !self.pending_thumbnails.iter().any(|k| k == item_id)
        {
            self.pending_thumbnails.push(item_id.to_string());
        }
    }
}

/// A standalone 3D Minecraft Item Prop placed in the Studio scene (with optional 3D extrusion,
/// idle bounce/spin animation, and full zero-jump bone parenting support).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SceneItemProp {
    pub id: u64,
    pub name: String,
    pub item_id: String,
    pub position: Vec3,
    pub rotation_deg: Vec3,
    pub scale: f32,
    pub is_3d: bool,
    pub bounce: bool,
    pub spin: bool,
    #[serde(default)]
    pub parent_track: ParentConstraintTrack,
    #[serde(default)]
    pub transform_track: ObjectTransformTrack,
}

impl Default for SceneItemProp {
    fn default() -> Self {
        Self {
            id: 1,
            name: "Diamond Sword".to_string(),
            item_id: "minecraft:diamond_sword".to_string(),
            position: Vec3::ZERO,
            rotation_deg: Vec3::ZERO,
            scale: 1.0,
            is_3d: true,
            bounce: false,
            spin: false,
            parent_track: ParentConstraintTrack::default(),
            transform_track: ObjectTransformTrack::default(),
        }
    }
}

// ============================================================================
// 3. Equipment Protocol Slot Ordinals (Matches Horizon `StudioEquipmentSlot`)
// ============================================================================

/// Maps [`ActorEquipmentSlot`] to Minecraft / Horizon's `StudioEquipmentSlot` ordinal (`0..=5`).
///
/// Protocol order: `0=MainHand, 1=OffHand, 2=Feet, 3=Legs, 4=Chest, 5=Head, 6=Body, 7=Saddle`.
pub const fn actor_slot_to_protocol_ordinal(slot: ActorEquipmentSlot) -> u8 {
    match slot {
        ActorEquipmentSlot::MainHand => 0,
        ActorEquipmentSlot::OffHand => 1,
        ActorEquipmentSlot::Feet => 2,
        ActorEquipmentSlot::Legs => 3,
        ActorEquipmentSlot::Chest => 4,
        ActorEquipmentSlot::Head => 5,
    }
}

/// Infers the protocol equipment slot ordinal (`0..=7`) for a live Minecraft entity (including
/// `6=Body` for wolf/horse armor and `7=Saddle` for saddles).
pub fn equipment_slot_ordinal_for_item(item_id: &str) -> u8 {
    let normalized = item_id.trim().to_ascii_lowercase();
    let bare = normalized
        .rsplit_once(':')
        .map(|(_, r)| r)
        .unwrap_or(normalized.as_str());
    if bare == "wolf_armor" || bare.ends_with("_horse_armor") {
        return 6; // Body
    }
    if bare == "saddle" {
        return 7; // Saddle
    }
    match ActorEquipmentSlot::infer_from_item_id(item_id) {
        Some(slot) => actor_slot_to_protocol_ordinal(slot),
        None => 0, // MainHand fallback
    }
}

/// Human-readable label for a protocol equipment slot ordinal (`0..=7`).
pub const fn equipment_slot_label_from_ordinal(slot_ordinal: u8) -> &'static str {
    match slot_ordinal {
        0 => "Right Hand",
        1 => "Left Hand",
        2 => "Feet",
        3 => "Legs",
        4 => "Chest",
        5 => "Head",
        6 => "Body",
        7 => "Saddle",
        _ => "Right Hand",
    }
}

// ============================================================================
// 4. Wall / Ceiling / Floor Smart Decor & Auto-Snap Resolution
// ============================================================================

/// Context-aware Minecraft 26.3 decorative blocks whose blockstate adapts automatically to
/// wall, floor, or ceiling surface normals when dropped in the 3D Viewport.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum WallDecorKind {
    Torch,
    SoulTorch,
    RedstoneTorch,
    Lantern,
    SoulLantern,
    OakSign,
    OakHangingSign,
    Chest,
    Barrel,
    Campfire,
    SoulCampfire,
    Ladder,
    Lever,
    OakButton,
    RedBanner,
    BlueBanner,
    WhiteBanner,
}

impl WallDecorKind {
    pub const ALL: [Self; 17] = [
        Self::Torch,
        Self::SoulTorch,
        Self::RedstoneTorch,
        Self::Lantern,
        Self::SoulLantern,
        Self::OakSign,
        Self::OakHangingSign,
        Self::Chest,
        Self::Barrel,
        Self::Campfire,
        Self::SoulCampfire,
        Self::Ladder,
        Self::Lever,
        Self::OakButton,
        Self::RedBanner,
        Self::BlueBanner,
        Self::WhiteBanner,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Torch => "Torch",
            Self::SoulTorch => "Soul Torch",
            Self::RedstoneTorch => "Redstone Torch",
            Self::Lantern => "Lantern",
            Self::SoulLantern => "Soul Lantern",
            Self::OakSign => "Oak Sign",
            Self::OakHangingSign => "Oak Hanging Sign",
            Self::Chest => "Chest",
            Self::Barrel => "Barrel",
            Self::Campfire => "Campfire",
            Self::SoulCampfire => "Soul Campfire",
            Self::Ladder => "Ladder",
            Self::Lever => "Lever",
            Self::OakButton => "Oak Button",
            Self::RedBanner => "Red Banner",
            Self::BlueBanner => "Blue Banner",
            Self::WhiteBanner => "White Banner",
        }
    }

    pub const fn item_id(self) -> &'static str {
        match self {
            Self::Torch => "minecraft:torch",
            Self::SoulTorch => "minecraft:soul_torch",
            Self::RedstoneTorch => "minecraft:redstone_torch",
            Self::Lantern => "minecraft:lantern",
            Self::SoulLantern => "minecraft:soul_lantern",
            Self::OakSign => "minecraft:oak_sign",
            Self::OakHangingSign => "minecraft:oak_hanging_sign",
            Self::Chest => "minecraft:chest",
            Self::Barrel => "minecraft:barrel",
            Self::Campfire => "minecraft:campfire",
            Self::SoulCampfire => "minecraft:soul_campfire",
            Self::Ladder => "minecraft:ladder",
            Self::Lever => "minecraft:lever",
            Self::OakButton => "minecraft:oak_button",
            Self::RedBanner => "minecraft:red_banner",
            Self::BlueBanner => "minecraft:blue_banner",
            Self::WhiteBanner => "minecraft:white_banner",
        }
    }

    pub const fn subtitle(self) -> &'static str {
        match self {
            Self::Torch => "Floor torch or auto-angled wall torch",
            Self::SoulTorch => "Blue flame floor or wall torch",
            Self::RedstoneTorch => "Redstone signal floor or wall torch",
            Self::Lantern => "Stands on floor · hangs with chain from ceiling",
            Self::SoulLantern => "Soul-blue lantern · floor or hanging ceiling",
            Self::OakSign => "Floor post sign or wall-mounted placard",
            Self::OakHangingSign => "Ceiling chain sign or wall-bracket sign",
            Self::Chest => "Oriented away from wall face automatically",
            Self::Barrel => "Faces outward along any wall, floor, or ceiling",
            Self::Campfire => "Warm lit hearth campfire on floors",
            Self::SoulCampfire => "Blue-flame soul campfire on floors",
            Self::Ladder => "Snaps flush against any vertical wall",
            Self::Lever => "Snaps to wall, floor, or ceiling automatically",
            Self::OakButton => "Snaps to wall, floor, or ceiling automatically",
            Self::RedBanner => "Standing banner on floor · wall banner on walls",
            Self::BlueBanner => "Standing banner on floor · wall banner on walls",
            Self::WhiteBanner => "Standing banner on floor · wall banner on walls",
        }
    }

    pub const fn swatch(self) -> Color32 {
        match self {
            Self::Torch | Self::Campfire => Color32::from_rgb(250, 178, 64),
            Self::SoulTorch | Self::SoulLantern | Self::SoulCampfire => {
                Color32::from_rgb(76, 224, 238)
            }
            Self::RedstoneTorch => Color32::from_rgb(232, 68, 62),
            Self::Lantern => Color32::from_rgb(246, 198, 86),
            Self::OakSign | Self::OakHangingSign | Self::Ladder | Self::OakButton => {
                Color32::from_rgb(186, 148, 92)
            }
            Self::Chest | Self::Barrel => Color32::from_rgb(164, 114, 60),
            Self::Lever => Color32::from_rgb(154, 158, 166),
            Self::RedBanner => Color32::from_rgb(206, 58, 56),
            Self::BlueBanner => Color32::from_rgb(68, 118, 224),
            Self::WhiteBanner => Color32::from_rgb(230, 232, 238),
        }
    }
}

/// Converts a horizontal face normal (`±X` / `±Z`) to its Minecraft cardinal facing string.
pub fn horizontal_facing_from_normal(normal: IVec3) -> Option<&'static str> {
    if normal.y != 0 {
        return None;
    }
    if normal.x > 0 {
        Some("east")
    } else if normal.x < 0 {
        Some("west")
    } else if normal.z > 0 {
        Some("south")
    } else if normal.z < 0 {
        Some("north")
    } else {
        None
    }
}

/// Human-readable surface orientation name for HUD pills (`"North Wall"`, `"Ceiling"`, `"Floor"`).
pub fn surface_name_from_normal(normal: IVec3) -> &'static str {
    if normal.y > 0 {
        "Floor"
    } else if normal.y < 0 {
        "Ceiling"
    } else if normal.z < 0 {
        "North Wall"
    } else if normal.z > 0 {
        "South Wall"
    } else if normal.x > 0 {
        "East Wall"
    } else if normal.x < 0 {
        "West Wall"
    } else {
        "Surface"
    }
}

/// Resolves the exact Minecraft 26.3 BlockState string for `kind` placed against a block face
/// with outward surface `normal`, or `None` when that surface cannot support `kind` (e.g. a
/// torch on a ceiling or a ladder on a floor).
pub fn resolve_wall_decor_block_state(kind: WallDecorKind, normal: IVec3) -> Option<String> {
    let horiz = horizontal_facing_from_normal(normal);
    match kind {
        WallDecorKind::Torch => {
            if normal.y > 0 {
                Some("minecraft:torch".to_string())
            } else {
                horiz.map(|f| format!("minecraft:wall_torch[facing={f}]"))
            }
        }
        WallDecorKind::SoulTorch => {
            if normal.y > 0 {
                Some("minecraft:soul_torch".to_string())
            } else {
                horiz.map(|f| format!("minecraft:soul_wall_torch[facing={f}]"))
            }
        }
        WallDecorKind::RedstoneTorch => {
            if normal.y > 0 {
                Some("minecraft:redstone_torch[lit=true]".to_string())
            } else {
                horiz.map(|f| format!("minecraft:redstone_wall_torch[facing={f},lit=true]"))
            }
        }
        WallDecorKind::Lantern => {
            if normal.y < 0 {
                Some("minecraft:lantern[hanging=true]".to_string())
            } else {
                Some("minecraft:lantern[hanging=false]".to_string())
            }
        }
        WallDecorKind::SoulLantern => {
            if normal.y < 0 {
                Some("minecraft:soul_lantern[hanging=true]".to_string())
            } else {
                Some("minecraft:soul_lantern[hanging=false]".to_string())
            }
        }
        WallDecorKind::OakSign => {
            if normal.y > 0 {
                Some("minecraft:oak_sign[rotation=0]".to_string())
            } else {
                horiz.map(|f| format!("minecraft:oak_wall_sign[facing={f}]"))
            }
        }
        WallDecorKind::OakHangingSign => {
            if let Some(f) = horiz {
                Some(format!("minecraft:oak_wall_hanging_sign[facing={f}]"))
            } else {
                Some("minecraft:oak_hanging_sign[attached=false,rotation=0]".to_string())
            }
        }
        WallDecorKind::Chest => {
            let f = horiz.unwrap_or("north");
            Some(format!("minecraft:chest[facing={f},type=single]"))
        }
        WallDecorKind::Barrel => {
            if normal.y > 0 {
                Some("minecraft:barrel[facing=up,open=false]".to_string())
            } else if normal.y < 0 {
                Some("minecraft:barrel[facing=down,open=false]".to_string())
            } else {
                horiz.map(|f| format!("minecraft:barrel[facing={f},open=false]"))
            }
        }
        WallDecorKind::Campfire => {
            if normal.y < 0 {
                None
            } else {
                let f = horiz.unwrap_or("north");
                Some(format!("minecraft:campfire[facing={f},lit=true]"))
            }
        }
        WallDecorKind::SoulCampfire => {
            if normal.y < 0 {
                None
            } else {
                let f = horiz.unwrap_or("north");
                Some(format!("minecraft:soul_campfire[facing={f},lit=true]"))
            }
        }
        WallDecorKind::Ladder => horiz.map(|f| format!("minecraft:ladder[facing={f}]")),
        WallDecorKind::Lever => {
            if normal.y > 0 {
                Some("minecraft:lever[face=floor,facing=north,powered=false]".to_string())
            } else if normal.y < 0 {
                Some("minecraft:lever[face=ceiling,facing=north,powered=false]".to_string())
            } else {
                horiz.map(|f| format!("minecraft:lever[face=wall,facing={f},powered=false]"))
            }
        }
        WallDecorKind::OakButton => {
            if normal.y > 0 {
                Some("minecraft:oak_button[face=floor,facing=north,powered=false]".to_string())
            } else if normal.y < 0 {
                Some("minecraft:oak_button[face=ceiling,facing=north,powered=false]".to_string())
            } else {
                horiz.map(|f| format!("minecraft:oak_button[face=wall,facing={f},powered=false]"))
            }
        }
        WallDecorKind::RedBanner => {
            if normal.y > 0 {
                Some("minecraft:red_banner[rotation=0]".to_string())
            } else {
                horiz.map(|f| format!("minecraft:red_wall_banner[facing={f}]"))
            }
        }
        WallDecorKind::BlueBanner => {
            if normal.y > 0 {
                Some("minecraft:blue_banner[rotation=0]".to_string())
            } else {
                horiz.map(|f| format!("minecraft:blue_wall_banner[facing={f}]"))
            }
        }
        WallDecorKind::WhiteBanner => {
            if normal.y > 0 {
                Some("minecraft:white_banner[rotation=0]".to_string())
            } else {
                horiz.map(|f| format!("minecraft:white_wall_banner[facing={f}]"))
            }
        }
    }
}

/// Active item/asset being dragged (or click-armed) from the Workbench onto the 3D Viewport.
#[derive(Clone, Debug, PartialEq)]
pub enum WorkbenchDragPayload {
    Armor {
        item_id: String,
        preferred_slot: Option<ActorEquipmentSlot>,
    },
    Item {
        item_id: String,
        is_3d: bool,
        bounce: bool,
        spin: bool,
    },
    Painting {
        variant_id: String,
        width: i32,
        height: i32,
    },
    ItemFrame {
        glowing: bool,
        item_id: Option<String>,
    },
    WallDecorBlock {
        kind: WallDecorKind,
    },
    ArmorStand,
}

impl WorkbenchDragPayload {
    /// Short human-readable title shown in cursor ghost pills before hovering a viewport target.
    pub fn display_label(&self) -> String {
        match self {
            Self::Armor { item_id, .. } | Self::Item { item_id, .. } => {
                pretty_item_display_name(item_id)
            }
            Self::Painting {
                variant_id,
                width,
                height,
            } => format!(
                "Painting [{} {}×{}]",
                pretty_item_display_name(variant_id),
                width,
                height
            ),
            Self::ItemFrame { glowing, .. } => {
                if *glowing {
                    "Glow Item Frame".to_string()
                } else {
                    "Item Frame".to_string()
                }
            }
            Self::WallDecorBlock { kind } => kind.label().to_string(),
            Self::ArmorStand => "Armor Stand".to_string(),
        }
    }
}

/// Resolved destination for an active Smart Auto-Snap drag or click-armed drop.
#[derive(Clone, Debug, PartialEq)]
pub enum AutoSnapTargetKind {
    ActorEquipment {
        actor_idx: usize,
        actor_name: String,
        slot: ActorEquipmentSlot,
    },
    LiveEntityEquipment {
        entity_id: u32,
        entity_label: String,
        slot_ordinal: u8,
        slot_label: String,
    },
    LiveItemFrame {
        entity_id: u32,
        entity_label: String,
    },
    SpawnItemProp {
        world_pos: Vec3,
        support_cell: Option<IVec3>,
    },
    PlacePainting {
        support_cell: IVec3,
        facing: IVec3,
        variant_id: String,
    },
    PlaceItemFrame {
        support_cell: IVec3,
        facing: IVec3,
        glowing: bool,
        item_id: Option<String>,
    },
    PlaceWallDecor {
        cell: IVec3,
        block_state: String,
        surface_label: String,
    },
    PlaceArmorStand {
        world_pos: Vec3,
        yaw: f32,
    },
    InvalidSurface {
        reason: String,
    },
}

/// Hover preview produced by [`resolve_auto_snap_target`] for HUD rendering and drop execution.
#[derive(Clone, Debug, PartialEq)]
pub struct AutoSnapPreview {
    pub world_pos: Vec3,
    pub target: AutoSnapTargetKind,
    pub badge_text: String,
    pub is_valid: bool,
}

/// Viewport auto-snap interaction state held on [`StudioState`].
#[derive(Clone, Debug, Default)]
pub struct AutoSnapState {
    pub active_payload: Option<WorkbenchDragPayload>,
    /// True when armed via a Click-to-Equip / Click-to-Place button (drops on click instead of drag release).
    pub click_armed: bool,
    pub preview: Option<AutoSnapPreview>,
}

impl AutoSnapState {
    pub fn begin_drag(&mut self, payload: WorkbenchDragPayload) {
        self.active_payload = Some(payload);
        self.click_armed = false;
        self.preview = None;
    }

    pub fn begin_click_armed(&mut self, payload: WorkbenchDragPayload) {
        self.active_payload = Some(payload);
        self.click_armed = true;
        self.preview = None;
    }

    pub fn cancel(&mut self) {
        self.active_payload = None;
        self.click_armed = false;
        self.preview = None;
    }

    pub fn is_active(&self) -> bool {
        self.active_payload.is_some()
    }
}

fn is_item_frame_kind(kind: &str) -> bool {
    let bare = kind
        .trim()
        .to_ascii_lowercase()
        .rsplit_once(':')
        .map(|(_, r)| r.to_string())
        .unwrap_or_else(|| kind.trim().to_ascii_lowercase());
    bare == "item_frame" || bare == "glow_item_frame"
}

fn is_armor_stand_kind(kind: &str) -> bool {
    let bare = kind
        .trim()
        .to_ascii_lowercase()
        .rsplit_once(':')
        .map(|(_, r)| r.to_string())
        .unwrap_or_else(|| kind.trim().to_ascii_lowercase());
    bare == "armor_stand"
}

fn live_entity_label(ent: &super::LiveEntityEntry) -> String {
    ent.custom_name
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .map(ToString::to_string)
        .unwrap_or_else(|| format!("{} #{}", pretty_item_display_name(&ent.kind), ent.id))
}

struct ActorRayHit {
    dist: f32,
    actor_idx: usize,
    actor_name: String,
    hit_pos: Vec3,
    nearest_hand_slot: ActorEquipmentSlot,
    nearest_hand_pos: Vec3,
}

fn raycast_rigged_actors(
    state: &StudioState,
    ray_origin: Vec3,
    ray_dir: Vec3,
) -> Option<ActorRayHit> {
    let t = state.sequence.current_time;
    let mut best: Option<ActorRayHit> = None;

    for (actor_idx, rig) in state.sequence.actors.iter().enumerate() {
        let (meshes, eval_bones) = rig.evaluate_full(t);
        for part in meshes {
            if part.is_overlay {
                continue;
            }
            if let Some(dist) =
                intersect_ray_obb(ray_origin, ray_dir, part.world_matrix, part.size * 1.28)
                && best.as_ref().is_none_or(|b| dist < b.dist)
            {
                let hit_pos = ray_origin + ray_dir * dist;
                let right_pos = eval_bones
                    .iter()
                    .find(|b| b.id == BoneId::RightArm)
                    .map(|b| b.hand_socket_world_pos())
                    .unwrap_or(hit_pos);
                let left_pos = eval_bones
                    .iter()
                    .find(|b| b.id == BoneId::LeftArm)
                    .map(|b| b.hand_socket_world_pos())
                    .unwrap_or(hit_pos);
                let (nearest_hand_slot, nearest_hand_pos) = if part.bone == BoneId::LeftArm {
                    (ActorEquipmentSlot::OffHand, left_pos)
                } else if part.bone == BoneId::RightArm {
                    (ActorEquipmentSlot::MainHand, right_pos)
                } else if hit_pos.distance_squared(left_pos) < hit_pos.distance_squared(right_pos) {
                    (ActorEquipmentSlot::OffHand, left_pos)
                } else {
                    (ActorEquipmentSlot::MainHand, right_pos)
                };
                best = Some(ActorRayHit {
                    dist,
                    actor_idx,
                    actor_name: rig.name.clone(),
                    hit_pos,
                    nearest_hand_slot,
                    nearest_hand_pos,
                });
            }
        }
    }
    best
}

struct LiveEntityRayHit<'a> {
    dist: f32,
    entry: &'a super::LiveEntityEntry,
    world_pos: Vec3,
}

fn raycast_live_entities<'a>(
    state: &'a StudioState,
    ray_origin: Vec3,
    ray_dir: Vec3,
) -> Option<LiveEntityRayHit<'a>> {
    let mut best: Option<LiveEntityRayHit<'a>> = None;
    for ent in &state.telemetry.entities {
        let (center, extents) = if is_item_frame_kind(&ent.kind) {
            (ent.pos, Vec3::splat(0.85))
        } else if is_armor_stand_kind(&ent.kind) {
            (ent.pos + Vec3::new(0.0, 0.95, 0.0), Vec3::new(1.0, 2.0, 1.0))
        } else {
            (ent.pos + Vec3::new(0.0, 0.9, 0.0), Vec3::new(1.1, 1.95, 1.1))
        };
        if let Some(dist) =
            intersect_ray_obb(ray_origin, ray_dir, Mat4::from_translation(center), extents)
            && best.as_ref().is_none_or(|b| dist < b.dist)
        {
            best = Some(LiveEntityRayHit {
                dist,
                entry: ent,
                world_pos: center,
            });
        }
    }
    best
}

/// Resolves the best Smart Auto-Snap target for `payload` along the cursor ray `(ray_origin, ray_dir)`
/// and optional live voxel surface `voxel_hit`.
pub fn resolve_auto_snap_target(
    state: &StudioState,
    payload: &WorkbenchDragPayload,
    ray_origin: Vec3,
    ray_dir: Vec3,
    voxel_hit: Option<VoxelHit>,
) -> Option<AutoSnapPreview> {
    let dir = ray_dir.normalize_or_zero();
    if dir.length_squared() < 1e-6 {
        return None;
    }

    let voxel_dist = voxel_hit.map(|h| {
        let face_center = h.block.as_vec3() + Vec3::splat(0.5) + h.normal.as_vec3() * 0.5;
        (face_center - ray_origin).length()
    });
    let cam_target = state.active_camera().target;

    match payload {
        WorkbenchDragPayload::Armor {
            item_id,
            preferred_slot,
        } => {
            let item_label = pretty_item_display_name(item_id);
            let actor_hit = raycast_rigged_actors(state, ray_origin, dir);
            let live_hit = raycast_live_entities(state, ray_origin, dir);

            let pick_actor = match (&actor_hit, &live_hit) {
                (Some(a), Some(e)) => a.dist <= e.dist,
                (Some(_), None) => true,
                _ => false,
            };

            if pick_actor && let Some(hit) = actor_hit {
                let slot = (*preferred_slot)
                    .or_else(|| ActorEquipmentSlot::infer_from_item_id(item_id))
                    .unwrap_or(ActorEquipmentSlot::Chest);
                let badge = format!(
                    "Equip {item_label} -> {} ({})",
                    hit.actor_name,
                    slot.label()
                );
                return Some(AutoSnapPreview {
                    world_pos: hit.hit_pos,
                    target: AutoSnapTargetKind::ActorEquipment {
                        actor_idx: hit.actor_idx,
                        actor_name: hit.actor_name,
                        slot,
                    },
                    badge_text: badge,
                    is_valid: true,
                });
            }

            if let Some(hit) = live_hit {
                let entity_label = live_entity_label(hit.entry);
                if is_item_frame_kind(&hit.entry.kind) {
                    return Some(AutoSnapPreview {
                        world_pos: hit.world_pos,
                        target: AutoSnapTargetKind::LiveItemFrame {
                            entity_id: hit.entry.id,
                            entity_label: entity_label.clone(),
                        },
                        badge_text: format!("Place {item_label} in {entity_label}"),
                        is_valid: true,
                    });
                }
                let slot_ordinal = preferred_slot
                    .map(actor_slot_to_protocol_ordinal)
                    .unwrap_or_else(|| equipment_slot_ordinal_for_item(item_id));
                let slot_label = equipment_slot_label_from_ordinal(slot_ordinal).to_string();
                return Some(AutoSnapPreview {
                    world_pos: hit.world_pos,
                    target: AutoSnapTargetKind::LiveEntityEquipment {
                        entity_id: hit.entry.id,
                        entity_label: entity_label.clone(),
                        slot_ordinal,
                        slot_label: slot_label.clone(),
                    },
                    badge_text: format!("Equip {item_label} -> {entity_label} ({slot_label})"),
                    is_valid: true,
                });
            }

            let fallback_pos = voxel_hit
                .map(|h| h.adjacent.as_vec3() + Vec3::splat(0.5))
                .unwrap_or_else(|| {
                    ray_intersect_horizontal_plane(ray_origin, dir, cam_target.y, cam_target, 48.0)
                });
            let reason = format!("Hover a Character, Mob, or Armor Stand to equip {item_label}");
            Some(AutoSnapPreview {
                world_pos: fallback_pos,
                target: AutoSnapTargetKind::InvalidSurface {
                    reason: reason.clone(),
                },
                badge_text: reason,
                is_valid: false,
            })
        }

        WorkbenchDragPayload::Item { item_id, .. } => {
            let item_label = pretty_item_display_name(item_id);
            let actor_hit = raycast_rigged_actors(state, ray_origin, dir);
            let live_hit = raycast_live_entities(state, ray_origin, dir);

            // Only snap to an actor/entity if it is in front of any solid wall (with small 0.5m grace)
            let entity_allowed = |dist: f32| voxel_dist.is_none_or(|vd| dist <= vd + 0.5);
            let actor_hit = actor_hit.filter(|h| entity_allowed(h.dist));
            let live_hit = live_hit.filter(|h| entity_allowed(h.dist));

            let pick_actor = match (&actor_hit, &live_hit) {
                (Some(a), Some(e)) => a.dist <= e.dist,
                (Some(_), None) => true,
                _ => false,
            };

            if pick_actor && let Some(hit) = actor_hit {
                let slot = hit.nearest_hand_slot;
                let hand_label = match slot {
                    ActorEquipmentSlot::OffHand => "Left Hand",
                    _ => "Right Hand",
                };
                return Some(AutoSnapPreview {
                    world_pos: hit.nearest_hand_pos,
                    target: AutoSnapTargetKind::ActorEquipment {
                        actor_idx: hit.actor_idx,
                        actor_name: hit.actor_name.clone(),
                        slot,
                    },
                    badge_text: format!("Hold {item_label} -> {} ({hand_label})", hit.actor_name),
                    is_valid: true,
                });
            }

            if let Some(hit) = live_hit {
                let entity_label = live_entity_label(hit.entry);
                if is_item_frame_kind(&hit.entry.kind) {
                    return Some(AutoSnapPreview {
                        world_pos: hit.world_pos,
                        target: AutoSnapTargetKind::LiveItemFrame {
                            entity_id: hit.entry.id,
                            entity_label: entity_label.clone(),
                        },
                        badge_text: format!("Display {item_label} in {entity_label}"),
                        is_valid: true,
                    });
                }
                let inferred = ActorEquipmentSlot::infer_from_item_id(item_id);
                let slot_ordinal = match inferred {
                    Some(ActorEquipmentSlot::OffHand) => 1,
                    _ => 0,
                };
                let slot_label = equipment_slot_label_from_ordinal(slot_ordinal).to_string();
                return Some(AutoSnapPreview {
                    world_pos: hit.world_pos,
                    target: AutoSnapTargetKind::LiveEntityEquipment {
                        entity_id: hit.entry.id,
                        entity_label: entity_label.clone(),
                        slot_ordinal,
                        slot_label: slot_label.clone(),
                    },
                    badge_text: format!("Hold {item_label} -> {entity_label} ({slot_label})"),
                    is_valid: true,
                });
            }

            if let Some(hit) = voxel_hit {
                let world_pos = hit.adjacent.as_vec3() + Vec3::new(0.5, 0.35, 0.5);
                return Some(AutoSnapPreview {
                    world_pos,
                    target: AutoSnapTargetKind::SpawnItemProp {
                        world_pos,
                        support_cell: Some(hit.block),
                    },
                    badge_text: format!(
                        "Spawn 3D {item_label} @ ({}, {}, {})",
                        hit.adjacent.x, hit.adjacent.y, hit.adjacent.z
                    ),
                    is_valid: true,
                });
            }

            let plane_pos =
                ray_intersect_horizontal_plane(ray_origin, dir, cam_target.y, cam_target, 48.0);
            let snapped = Vec3::new(
                plane_pos.x.floor() + 0.5,
                plane_pos.y + 0.35,
                plane_pos.z.floor() + 0.5,
            );
            Some(AutoSnapPreview {
                world_pos: snapped,
                target: AutoSnapTargetKind::SpawnItemProp {
                    world_pos: snapped,
                    support_cell: None,
                },
                badge_text: format!(
                    "Spawn 3D {item_label} @ ({:.1}, {:.1}, {:.1})",
                    snapped.x, snapped.y, snapped.z
                ),
                is_valid: true,
            })
        }

        WorkbenchDragPayload::Painting {
            variant_id,
            width,
            height,
        } => {
            let hit = voxel_hit?;
            let pretty = pretty_item_display_name(variant_id);
            if hit.normal.y == 0 && (hit.normal.x != 0 || hit.normal.z != 0) {
                let wall = surface_name_from_normal(hit.normal);
                let world_pos = hit.adjacent.as_vec3() + Vec3::splat(0.5);
                Some(AutoSnapPreview {
                    world_pos,
                    target: AutoSnapTargetKind::PlacePainting {
                        support_cell: hit.block,
                        facing: hit.normal,
                        variant_id: variant_id.clone(),
                    },
                    badge_text: format!("Place Painting [{pretty} {width}×{height}] on {wall}"),
                    is_valid: true,
                })
            } else {
                let reason = "Snap painting to a vertical wall".to_string();
                Some(AutoSnapPreview {
                    world_pos: hit.adjacent.as_vec3() + Vec3::splat(0.5),
                    target: AutoSnapTargetKind::InvalidSurface {
                        reason: reason.clone(),
                    },
                    badge_text: reason,
                    is_valid: false,
                })
            }
        }

        WorkbenchDragPayload::ItemFrame { glowing, item_id } => {
            let hit = voxel_hit?;
            let label = if *glowing {
                "Glow Item Frame"
            } else {
                "Item Frame"
            };
            let surface = surface_name_from_normal(hit.normal);
            let world_pos = hit.adjacent.as_vec3() + Vec3::splat(0.5);
            Some(AutoSnapPreview {
                world_pos,
                target: AutoSnapTargetKind::PlaceItemFrame {
                    support_cell: hit.block,
                    facing: hit.normal,
                    glowing: *glowing,
                    item_id: item_id.clone(),
                },
                badge_text: format!("Place {label} on {surface}"),
                is_valid: true,
            })
        }

        WorkbenchDragPayload::WallDecorBlock { kind } => {
            let hit = voxel_hit?;
            let surface = surface_name_from_normal(hit.normal);
            let world_pos = hit.adjacent.as_vec3() + Vec3::splat(0.5);
            if let Some(block_state) = resolve_wall_decor_block_state(*kind, hit.normal) {
                let verb = if hit.normal.y < 0
                    && matches!(
                        kind,
                        WallDecorKind::Lantern
                            | WallDecorKind::SoulLantern
                            | WallDecorKind::OakHangingSign
                    ) {
                    "Hang"
                } else {
                    "Place"
                };
                Some(AutoSnapPreview {
                    world_pos,
                    target: AutoSnapTargetKind::PlaceWallDecor {
                        cell: hit.adjacent,
                        block_state,
                        surface_label: surface.to_string(),
                    },
                    badge_text: format!("{verb} {} on {surface}", kind.label()),
                    is_valid: true,
                })
            } else {
                let reason = format!("{} cannot attach to {surface}", kind.label());
                Some(AutoSnapPreview {
                    world_pos,
                    target: AutoSnapTargetKind::InvalidSurface {
                        reason: reason.clone(),
                    },
                    badge_text: reason,
                    is_valid: false,
                })
            }
        }

        WorkbenchDragPayload::ArmorStand => {
            let world_pos = if let Some(hit) = voxel_hit {
                hit.adjacent.as_vec3() + Vec3::new(0.5, 0.0, 0.5)
            } else {
                let plane = ray_intersect_horizontal_plane(
                    ray_origin,
                    dir,
                    cam_target.y,
                    cam_target,
                    48.0,
                );
                Vec3::new(plane.x.floor() + 0.5, plane.y, plane.z.floor() + 0.5)
            };
            let to_cam = state.active_camera().eye_position() - world_pos;
            let yaw = (-to_cam.x).atan2(to_cam.z).to_degrees();
            Some(AutoSnapPreview {
                world_pos,
                target: AutoSnapTargetKind::PlaceArmorStand { world_pos, yaw },
                badge_text: format!(
                    "Place Armor Stand @ ({:.0}, {:.0}, {:.0})",
                    world_pos.x, world_pos.y, world_pos.z
                ),
                is_valid: true,
            })
        }
    }
}

/// Executes a resolved Smart Auto-Snap drop, mutating `state` (with Undo history) or queueing
/// the corresponding live Horizon [`StudioCommand`]. Returns `true` if a valid action executed.
pub fn apply_auto_snap_drop(
    state: &mut StudioState,
    payload: &WorkbenchDragPayload,
    preview: &AutoSnapPreview,
) -> bool {
    if !preview.is_valid {
        state.status_message = preview.badge_text.clone();
        return false;
    }

    let payload_item_id = match payload {
        WorkbenchDragPayload::Armor { item_id, .. }
        | WorkbenchDragPayload::Item { item_id, .. } => Some(normalize_item_id(item_id)),
        WorkbenchDragPayload::ItemFrame { item_id, .. } => item_id.as_deref().map(normalize_item_id),
        _ => None,
    };

    match &preview.target {
        AutoSnapTargetKind::ActorEquipment {
            actor_idx,
            actor_name,
            slot,
        } => {
            let Some(item_id) = payload_item_id else {
                return false;
            };
            if *actor_idx >= state.sequence.actors.len() {
                return false;
            }
            let item_label = pretty_item_display_name(&item_id);
            state.begin_doc_edit(format!("Equip {item_label} on {actor_name}"));
            if let Some(rig) = state.sequence.actors.get_mut(*actor_idx) {
                rig.equipment.set(*slot, Some(item_id));
            }
            let focus_bone = match slot {
                ActorEquipmentSlot::Head => BoneId::Head,
                ActorEquipmentSlot::Chest => BoneId::Body,
                ActorEquipmentSlot::Legs | ActorEquipmentSlot::Feet => BoneId::RightLeg,
                ActorEquipmentSlot::MainHand => BoneId::RightArm,
                ActorEquipmentSlot::OffHand => BoneId::LeftArm,
            };
            state.set_single_selection(Selection::ActorBone {
                actor: *actor_idx,
                bone: focus_bone,
            });
            state.sync_extensions_to_sequence();
            state.commit_doc_edit();
            state.status_message = format!(
                "Equipped {item_label} -> {actor_name} ({})",
                slot.label()
            );
            true
        }

        AutoSnapTargetKind::LiveEntityEquipment {
            entity_id,
            entity_label,
            slot_ordinal,
            slot_label,
        } => {
            let Some(item_id) = payload_item_id else {
                return false;
            };
            let item_label = pretty_item_display_name(&item_id);
            state.pending_commands.push(StudioCommand::EquipLiveEntity {
                entity_id: *entity_id,
                slot_ordinal: *slot_ordinal,
                item_id: Some(item_id),
            });
            state.set_single_selection(Selection::LiveEntity(*entity_id));
            state.telemetry.selected_entity_id = Some(*entity_id);
            state.status_message = format!(
                "Equipped {item_label} -> {entity_label} ({slot_label})"
            );
            true
        }

        AutoSnapTargetKind::LiveItemFrame {
            entity_id,
            entity_label,
        } => {
            let Some(item_id) = payload_item_id else {
                return false;
            };
            let item_label = pretty_item_display_name(&item_id);
            state.pending_commands.push(StudioCommand::SetItemFrameItem {
                entity_id: *entity_id,
                item_id: Some(item_id),
                rotation: 0,
            });
            state.set_single_selection(Selection::LiveEntity(*entity_id));
            state.telemetry.selected_entity_id = Some(*entity_id);
            state.status_message = format!("Displayed {item_label} in {entity_label}");
            true
        }

        AutoSnapTargetKind::SpawnItemProp { world_pos, .. } => {
            let (item_id, is_3d, bounce, spin) = match payload {
                WorkbenchDragPayload::Item {
                    item_id,
                    is_3d,
                    bounce,
                    spin,
                } => (normalize_item_id(item_id), *is_3d, *bounce, *spin),
                _ => return false,
            };
            state.begin_doc_edit(format!(
                "Spawn Item Prop {}",
                pretty_item_display_name(&item_id)
            ));
            let idx = state.insert_item_prop_at(&item_id, *world_pos, is_3d, bounce, spin);
            state.set_single_selection(Selection::ItemProp(idx));
            state.voxel.enabled = false;
            state.gizmo_mode = GizmoMode::Translate;
            state.sync_extensions_to_sequence();
            state.commit_doc_edit();
            state.status_message = format!(
                "Spawned 3D Item '{}' @ ({:.1}, {:.1}, {:.1})",
                pretty_item_display_name(&item_id),
                world_pos.x,
                world_pos.y,
                world_pos.z
            );
            true
        }

        AutoSnapTargetKind::PlacePainting {
            support_cell,
            facing,
            variant_id,
        } => {
            state.pending_commands.push(StudioCommand::SummonPainting {
                support_cell: *support_cell,
                facing: *facing,
                variant: variant_id.clone(),
            });
            state.status_message = format!(
                "Placed Painting '{}' on {}",
                pretty_item_display_name(variant_id),
                surface_name_from_normal(*facing)
            );
            true
        }

        AutoSnapTargetKind::PlaceItemFrame {
            support_cell,
            facing,
            glowing,
            item_id,
        } => {
            state.pending_commands.push(StudioCommand::SummonItemFrame {
                support_cell: *support_cell,
                facing: *facing,
                glowing: *glowing,
                item_id: item_id.clone(),
            });
            let label = if *glowing {
                "Glow Item Frame"
            } else {
                "Item Frame"
            };
            state.status_message = format!(
                "Placed {label} on {}",
                surface_name_from_normal(*facing)
            );
            true
        }

        AutoSnapTargetKind::PlaceWallDecor {
            cell,
            block_state,
            surface_label,
        } => {
            state.pending_commands.push(StudioCommand::BulkVoxelApply {
                edits: vec![(*cell, block_state.clone())],
                label: format!("Place {block_state}"),
            });
            state.status_message = format!(
                "Placed {} on {surface_label} ({}, {}, {})",
                pretty_item_display_name(block_state),
                cell.x,
                cell.y,
                cell.z
            );
            true
        }

        AutoSnapTargetKind::PlaceArmorStand { world_pos, yaw } => {
            state.pending_commands.push(StudioCommand::SummonArmorStand {
                pos: *world_pos,
                yaw: *yaw,
            });
            state.status_message = format!(
                "Placed Armor Stand @ ({:.1}, {:.1}, {:.1})",
                world_pos.x, world_pos.y, world_pos.z
            );
            true
        }

        AutoSnapTargetKind::InvalidSurface { reason } => {
            state.status_message = reason.clone();
            false
        }
    }
}

/// Equips `item_id` onto the currently selected `ActorBone`/`IkTarget` or `LiveEntity`.
/// Returns `true` if a valid target was equipped.
pub fn equip_item_to_selected(
    state: &mut StudioState,
    item_id: &str,
    slot_override: Option<ActorEquipmentSlot>,
) -> bool {
    let normalized = normalize_item_id(item_id);
    if normalized.is_empty() {
        return false;
    }
    let item_label = pretty_item_display_name(&normalized);
    match state.selection {
        Selection::ActorBone { actor, .. } | Selection::IkTarget { actor, .. } => {
            if let Some(actor_name) = state.sequence.actors.get(actor).map(|r| r.name.clone()) {
                let slot = slot_override
                    .or_else(|| ActorEquipmentSlot::infer_from_item_id(&normalized))
                    .unwrap_or(ActorEquipmentSlot::MainHand);
                state.begin_doc_edit(format!("Equip {item_label} on {actor_name}"));
                if let Some(rig) = state.sequence.actors.get_mut(actor) {
                    rig.equipment.set(slot, Some(normalized));
                }
                state.sync_extensions_to_sequence();
                state.commit_doc_edit();
                state.status_message =
                    format!("Equipped {item_label} -> {actor_name} ({})", slot.label());
                return true;
            }
            false
        }
        Selection::LiveEntity(entity_id) => {
            let is_frame = state
                .telemetry
                .entities
                .iter()
                .find(|e| e.id == entity_id)
                .is_some_and(|e| is_item_frame_kind(&e.kind));
            if is_frame {
                state.pending_commands.push(StudioCommand::SetItemFrameItem {
                    entity_id,
                    item_id: Some(normalized),
                    rotation: 0,
                });
                state.status_message = format!("Displayed {item_label} in Item Frame #{entity_id}");
                return true;
            }
            let slot_ordinal = slot_override
                .map(actor_slot_to_protocol_ordinal)
                .unwrap_or_else(|| equipment_slot_ordinal_for_item(&normalized));
            let slot_label = equipment_slot_label_from_ordinal(slot_ordinal);
            state.pending_commands.push(StudioCommand::EquipLiveEntity {
                entity_id,
                slot_ordinal,
                item_id: Some(normalized),
            });
            state.status_message =
                format!("Equipped {item_label} -> Entity #{entity_id} ({slot_label})");
            true
        }
        _ => {
            state.status_message =
                "Select an Actor or Live Entity first, or drag directly onto them in 3D".to_string();
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::LiveEntityEntry;
    use crate::ui::workbench::{DecorSubTab, WorkbenchCategory};
    use studio_timeline::{AttachmentTarget, Interpolation, RigTrack};

    fn actor_at(name: &str, root: Vec3) -> RigTrack {
        let mut rig = RigTrack {
            name: name.to_string(),
            skin_name: "steve".to_string(),
            ..Default::default()
        };
        rig.root_position.set_key(0.0, root, Interpolation::Linear);
        rig
    }

    #[test]
    fn wall_decor_block_state_resolution_for_walls_ceilings_and_floors() {
        // Torches: floor vs walls vs invalid ceiling
        assert_eq!(
            resolve_wall_decor_block_state(WallDecorKind::Torch, IVec3::Y).as_deref(),
            Some("minecraft:torch")
        );
        assert_eq!(
            resolve_wall_decor_block_state(WallDecorKind::Torch, IVec3::NEG_Z).as_deref(),
            Some("minecraft:wall_torch[facing=north]")
        );
        assert_eq!(
            resolve_wall_decor_block_state(WallDecorKind::Torch, IVec3::X).as_deref(),
            Some("minecraft:wall_torch[facing=east]")
        );
        assert_eq!(
            resolve_wall_decor_block_state(WallDecorKind::Torch, IVec3::NEG_Y),
            None
        );
        assert_eq!(
            resolve_wall_decor_block_state(WallDecorKind::SoulTorch, IVec3::Z).as_deref(),
            Some("minecraft:soul_wall_torch[facing=south]")
        );
        assert_eq!(
            resolve_wall_decor_block_state(WallDecorKind::RedstoneTorch, IVec3::NEG_X).as_deref(),
            Some("minecraft:redstone_wall_torch[facing=west,lit=true]")
        );

        // Lanterns: ceiling hangs, floor stands
        assert_eq!(
            resolve_wall_decor_block_state(WallDecorKind::Lantern, IVec3::NEG_Y).as_deref(),
            Some("minecraft:lantern[hanging=true]")
        );
        assert_eq!(
            resolve_wall_decor_block_state(WallDecorKind::Lantern, IVec3::Y).as_deref(),
            Some("minecraft:lantern[hanging=false]")
        );
        assert_eq!(
            resolve_wall_decor_block_state(WallDecorKind::SoulLantern, IVec3::NEG_Y).as_deref(),
            Some("minecraft:soul_lantern[hanging=true]")
        );

        // Signs: wall sign vs standing sign vs hanging sign
        assert_eq!(
            resolve_wall_decor_block_state(WallDecorKind::OakSign, IVec3::NEG_Z).as_deref(),
            Some("minecraft:oak_wall_sign[facing=north]")
        );
        assert_eq!(
            resolve_wall_decor_block_state(WallDecorKind::OakSign, IVec3::Y).as_deref(),
            Some("minecraft:oak_sign[rotation=0]")
        );
        assert_eq!(
            resolve_wall_decor_block_state(WallDecorKind::OakSign, IVec3::NEG_Y),
            None
        );
        assert_eq!(
            resolve_wall_decor_block_state(WallDecorKind::OakHangingSign, IVec3::NEG_Y).as_deref(),
            Some("minecraft:oak_hanging_sign[attached=false,rotation=0]")
        );
        assert_eq!(
            resolve_wall_decor_block_state(WallDecorKind::OakHangingSign, IVec3::X).as_deref(),
            Some("minecraft:oak_wall_hanging_sign[facing=east]")
        );

        // Ladders: walls only
        assert_eq!(
            resolve_wall_decor_block_state(WallDecorKind::Ladder, IVec3::Z).as_deref(),
            Some("minecraft:ladder[facing=south]")
        );
        assert_eq!(
            resolve_wall_decor_block_state(WallDecorKind::Ladder, IVec3::Y),
            None
        );
        assert_eq!(
            resolve_wall_decor_block_state(WallDecorKind::Ladder, IVec3::NEG_Y),
            None
        );

        // Levers & Buttons: floor, ceiling, and wall
        assert_eq!(
            resolve_wall_decor_block_state(WallDecorKind::Lever, IVec3::Y).as_deref(),
            Some("minecraft:lever[face=floor,facing=north,powered=false]")
        );
        assert_eq!(
            resolve_wall_decor_block_state(WallDecorKind::Lever, IVec3::NEG_Y).as_deref(),
            Some("minecraft:lever[face=ceiling,facing=north,powered=false]")
        );
        assert_eq!(
            resolve_wall_decor_block_state(WallDecorKind::Lever, IVec3::NEG_X).as_deref(),
            Some("minecraft:lever[face=wall,facing=west,powered=false]")
        );
        assert_eq!(
            resolve_wall_decor_block_state(WallDecorKind::OakButton, IVec3::NEG_Y).as_deref(),
            Some("minecraft:oak_button[face=ceiling,facing=north,powered=false]")
        );

        // Chests, Barrels, Banners
        assert_eq!(
            resolve_wall_decor_block_state(WallDecorKind::Chest, IVec3::X).as_deref(),
            Some("minecraft:chest[facing=east,type=single]")
        );
        assert_eq!(
            resolve_wall_decor_block_state(WallDecorKind::Barrel, IVec3::Y).as_deref(),
            Some("minecraft:barrel[facing=up,open=false]")
        );
        assert_eq!(
            resolve_wall_decor_block_state(WallDecorKind::Barrel, IVec3::NEG_Y).as_deref(),
            Some("minecraft:barrel[facing=down,open=false]")
        );
        assert_eq!(
            resolve_wall_decor_block_state(WallDecorKind::RedBanner, IVec3::NEG_Z).as_deref(),
            Some("minecraft:red_wall_banner[facing=north]")
        );
    }

    #[test]
    fn auto_snap_drop_covers_armor_items_item_frames_paintings_and_decor() {
        let mut state = StudioState::default();
        state.sequence.actors.clear();
        state.sequence.actors.push(actor_at("Steve_Hero", Vec3::new(0.0, 64.0, 0.0)));
        state.telemetry.entities.clear();
        state.telemetry.entities.push(LiveEntityEntry {
            id: 42,
            kind: "minecraft:armor_stand".to_string(),
            custom_name: Some("Knight Stand".to_string()),
            pos: Vec3::new(5.0, 64.0, 0.0),
            yaw: 0.0,
            pitch: 0.0,
            is_mob: false,
        });
        state.telemetry.entities.push(LiveEntityEntry {
            id: 77,
            kind: "minecraft:glow_item_frame".to_string(),
            custom_name: None,
            pos: Vec3::new(-4.0, 65.5, 0.0),
            yaw: 0.0,
            pitch: 0.0,
            is_mob: false,
        });

        // 1. Armor -> Rigged Actor
        let armor_payload = WorkbenchDragPayload::Armor {
            item_id: "minecraft:diamond_helmet".to_string(),
            preferred_slot: None,
        };
        let preview = resolve_auto_snap_target(
            &state,
            &armor_payload,
            Vec3::new(0.0, 65.5, 4.0),
            Vec3::NEG_Z,
            None,
        )
        .expect("armor over actor");
        assert!(preview.is_valid);
        assert!(matches!(
            preview.target,
            AutoSnapTargetKind::ActorEquipment {
                actor_idx: 0,
                slot: ActorEquipmentSlot::Head,
                ..
            }
        ));
        assert!(apply_auto_snap_drop(&mut state, &armor_payload, &preview));
        assert_eq!(
            state.sequence.actors[0].equipment.get(ActorEquipmentSlot::Head),
            Some("minecraft:diamond_helmet")
        );

        // 2. Armor -> LiveEntity (Armor Stand)
        let chest_payload = WorkbenchDragPayload::Armor {
            item_id: "minecraft:netherite_chestplate".to_string(),
            preferred_slot: None,
        };
        let preview = resolve_auto_snap_target(
            &state,
            &chest_payload,
            Vec3::new(5.0, 65.0, 4.0),
            Vec3::NEG_Z,
            None,
        )
        .expect("armor over live armor stand");
        assert!(preview.is_valid);
        assert!(apply_auto_snap_drop(&mut state, &chest_payload, &preview));
        let cmds = state.take_commands();
        assert!(cmds.iter().any(|c| matches!(
            c,
            StudioCommand::EquipLiveEntity {
                entity_id: 42,
                slot_ordinal: 4, // Chest
                item_id: Some(id),
            } if id == "minecraft:netherite_chestplate"
        )));

        // 3. Item -> Actor nearest hand (RightArm at x = -0.375 vs LeftArm at x = +0.375)
        let sword_payload = WorkbenchDragPayload::Item {
            item_id: "minecraft:diamond_sword".to_string(),
            is_3d: true,
            bounce: true,
            spin: false,
        };
        let right_prev = resolve_auto_snap_target(
            &state,
            &sword_payload,
            Vec3::new(-0.375, 65.1, 4.0),
            Vec3::NEG_Z,
            None,
        )
        .expect("item over right arm");
        assert!(matches!(
            right_prev.target,
            AutoSnapTargetKind::ActorEquipment {
                slot: ActorEquipmentSlot::MainHand,
                ..
            }
        ));
        assert!(apply_auto_snap_drop(&mut state, &sword_payload, &right_prev));
        assert_eq!(
            state.sequence.actors[0].equipment.get(ActorEquipmentSlot::MainHand),
            Some("minecraft:diamond_sword")
        );

        let shield_payload = WorkbenchDragPayload::Item {
            item_id: "minecraft:shield".to_string(),
            is_3d: true,
            bounce: false,
            spin: false,
        };
        let left_prev = resolve_auto_snap_target(
            &state,
            &shield_payload,
            Vec3::new(0.375, 65.1, 4.0),
            Vec3::NEG_Z,
            None,
        )
        .expect("item over left arm");
        assert!(matches!(
            left_prev.target,
            AutoSnapTargetKind::ActorEquipment {
                slot: ActorEquipmentSlot::OffHand,
                ..
            }
        ));
        assert!(apply_auto_snap_drop(&mut state, &shield_payload, &left_prev));
        assert_eq!(
            state.sequence.actors[0].equipment.get(ActorEquipmentSlot::OffHand),
            Some("minecraft:shield")
        );

        // 4. Item -> Live ItemFrame
        let frame_prev = resolve_auto_snap_target(
            &state,
            &sword_payload,
            Vec3::new(-4.0, 65.5, 4.0),
            Vec3::NEG_Z,
            None,
        )
        .expect("item over glow item frame");
        assert!(matches!(
            frame_prev.target,
            AutoSnapTargetKind::LiveItemFrame { entity_id: 77, .. }
        ));
        assert!(apply_auto_snap_drop(&mut state, &sword_payload, &frame_prev));
        let cmds = state.take_commands();
        assert!(cmds.iter().any(|c| matches!(
            c,
            StudioCommand::SetItemFrameItem {
                entity_id: 77,
                item_id: Some(id),
                rotation: 0,
            } if id == "minecraft:diamond_sword"
        )));

        // 5. Item -> World block spawns SceneItemProp with 3D/Bounce/Spin flags
        let floor_hit = VoxelHit {
            block: IVec3::new(10, 63, 10),
            normal: IVec3::Y,
            adjacent: IVec3::new(10, 64, 10),
        };
        let world_prev = resolve_auto_snap_target(
            &state,
            &sword_payload,
            Vec3::new(10.5, 68.0, 10.5),
            Vec3::NEG_Y,
            Some(floor_hit),
        )
        .expect("item over world block");
        assert!(matches!(world_prev.target, AutoSnapTargetKind::SpawnItemProp { .. }));
        assert!(apply_auto_snap_drop(&mut state, &sword_payload, &world_prev));
        assert_eq!(state.item_props.len(), 1);
        assert_eq!(state.item_props[0].item_id, "minecraft:diamond_sword");
        assert!(state.item_props[0].is_3d);
        assert!(state.item_props[0].bounce);
        assert!(!state.item_props[0].spin);
        assert_eq!(state.selection, Selection::ItemProp(0));

        // 6. Painting -> Vertical Wall (valid) vs Floor (invalid warning)
        let painting_payload = WorkbenchDragPayload::Painting {
            variant_id: "kebab".to_string(),
            width: 1,
            height: 1,
        };
        let wall_hit = VoxelHit {
            block: IVec3::new(2, 65, -3),
            normal: IVec3::Z,
            adjacent: IVec3::new(2, 65, -2),
        };
        let p_wall = resolve_auto_snap_target(
            &state,
            &painting_payload,
            Vec3::new(2.5, 65.5, 2.0),
            Vec3::NEG_Z,
            Some(wall_hit),
        )
        .expect("painting on wall");
        assert!(p_wall.is_valid);
        assert!(apply_auto_snap_drop(&mut state, &painting_payload, &p_wall));
        let cmds = state.take_commands();
        assert!(cmds.iter().any(|c| matches!(
            c,
            StudioCommand::SummonPainting {
                support_cell,
                facing,
                variant,
            } if *support_cell == IVec3::new(2, 65, -3)
                && *facing == IVec3::Z
                && variant == "kebab"
        )));

        let p_floor = resolve_auto_snap_target(
            &state,
            &painting_payload,
            Vec3::new(10.5, 68.0, 10.5),
            Vec3::NEG_Y,
            Some(floor_hit),
        )
        .expect("painting on floor returns invalid warning");
        assert!(!p_floor.is_valid);
        assert!(p_floor.badge_text.contains("vertical wall"));
        assert!(!apply_auto_snap_drop(&mut state, &painting_payload, &p_floor));

        // 7. ItemFrame -> Ceiling AND Wall
        let frame_payload = WorkbenchDragPayload::ItemFrame {
            glowing: true,
            item_id: None,
        };
        let ceil_hit = VoxelHit {
            block: IVec3::new(1, 68, 1),
            normal: IVec3::NEG_Y,
            adjacent: IVec3::new(1, 67, 1),
        };
        let f_ceil = resolve_auto_snap_target(
            &state,
            &frame_payload,
            Vec3::new(1.5, 65.0, 1.5),
            Vec3::Y,
            Some(ceil_hit),
        )
        .expect("item frame on ceiling");
        assert!(f_ceil.is_valid);
        assert!(apply_auto_snap_drop(&mut state, &frame_payload, &f_ceil));
        let f_wall = resolve_auto_snap_target(
            &state,
            &frame_payload,
            Vec3::new(2.5, 65.5, 2.0),
            Vec3::NEG_Z,
            Some(wall_hit),
        )
        .expect("item frame on wall");
        assert!(f_wall.is_valid);
        assert!(apply_auto_snap_drop(&mut state, &frame_payload, &f_wall));
        let cmds = state.take_commands();
        assert_eq!(
            cmds.iter()
                .filter(|c| matches!(c, StudioCommand::SummonItemFrame { glowing: true, .. }))
                .count(),
            2
        );

        // 8. Ceiling Lantern auto-orients hanging=true
        let lantern_payload = WorkbenchDragPayload::WallDecorBlock {
            kind: WallDecorKind::Lantern,
        };
        let l_ceil = resolve_auto_snap_target(
            &state,
            &lantern_payload,
            Vec3::new(1.5, 65.0, 1.5),
            Vec3::Y,
            Some(ceil_hit),
        )
        .expect("lantern on ceiling");
        assert!(l_ceil.is_valid);
        assert!(apply_auto_snap_drop(&mut state, &lantern_payload, &l_ceil));
        let cmds = state.take_commands();
        assert!(cmds.iter().any(|c| matches!(
            c,
            StudioCommand::BulkVoxelApply { edits, .. }
                if edits.len() == 1
                    && edits[0] == (IVec3::new(1, 67, 1), "minecraft:lantern[hanging=true]".to_string())
        )));
    }

    #[test]
    fn grab_with_nearest_hand_release_here_zero_jump_and_persistence_roundtrip() {
        let mut state = StudioState::default();
        state.sequence.actors.clear();
        let mut hero = actor_at("Hero", Vec3::new(0.0, 64.0, 0.0));
        hero.root_position
            .set_key(2.0, Vec3::new(4.0, 64.0, 2.0), Interpolation::Linear);
        hero.set_bone_rotation(
            BoneId::RightArm,
            1.0,
            Vec3::new(-45.0, 15.0, 0.0),
            Interpolation::Linear,
        );
        hero.set_bone_rotation(
            BoneId::RightArm,
            2.0,
            Vec3::new(-90.0, 25.0, 10.0),
            Interpolation::Linear,
        );
        state.sequence.actors.push(hero);
        state.sequence.duration = 5.0;

        // Place an ItemProp near RightArm at t = 0.5s
        let pickup_pos = Vec3::new(-0.4, 64.9, 0.2);
        let prop_idx = state.insert_item_prop_at(
            "minecraft:diamond_sword",
            pickup_pos,
            true,
            false,
            false,
        );
        state.item_props[prop_idx].rotation_deg = Vec3::new(12.0, 35.0, -8.0);

        // Also place a BuiltinProp CustomModel and a SceneLight to verify multi-type parenting
        let model_idx =
            state.insert_builtin_prop_at(crate::ui::BuiltinPropKind::GoldenRelic, Vec3::new(0.4, 64.8, 0.1));
        let light_idx = state.insert_warm_point_light_at(Vec3::new(-0.3, 65.0, 0.2));

        // 1. Grab ItemProp at t = 0.5s -> zero world jump across boundary
        state.sequence.current_time = 0.5;
        let (before_grab_pos, _) = state
            .evaluate_item_prop_world_pose(prop_idx, 0.499)
            .expect("before grab");
        let (actor_name, bone) = state
            .grab_selection_with_nearest_hand(Selection::ItemProp(prop_idx))
            .expect("grab item prop");
        assert_eq!(actor_name, "Hero");
        assert_eq!(bone, BoneId::RightArm);

        let (after_grab_pos, _) = state
            .evaluate_item_prop_world_pose(prop_idx, 0.501)
            .expect("after grab");
        assert!(
            (after_grab_pos - before_grab_pos).length() < 1e-2,
            "zero-jump across grab: before={before_grab_pos:?}, after={after_grab_pos:?}"
        );

        // 2. Also grab CustomModel and SceneLight at t = 0.5s
        state
            .grab_selection_with_nearest_hand(Selection::CustomModel(model_idx))
            .expect("grab custom model");
        state
            .grab_selection_with_nearest_hand(Selection::SceneLight(light_idx))
            .expect("grab light");

        // 3. Advance to t = 2.0s (Hero walked +4X, +2Z & swung arm) -> ItemProp moved with hand!
        state.sequence.current_time = 2.0;
        let (carried_pos, _) = state
            .evaluate_item_prop_world_pose(prop_idx, 1.999)
            .expect("carried pos");
        assert!(
            (carried_pos - pickup_pos).length() > 3.5,
            "attached prop must follow walking actor: carried={carried_pos:?}"
        );

        // 4. Release ItemProp at t = 2.0s -> zero jump & stays frozen at release spot afterwards
        let (released_pos, _) = state
            .release_selection_here(Selection::ItemProp(prop_idx))
            .expect("release here");
        assert!(
            (released_pos - carried_pos).length() < 2e-2,
            "zero-jump across release: carried={carried_pos:?}, released={released_pos:?}"
        );
        let (later_pos, _) = state
            .evaluate_item_prop_world_pose(prop_idx, 3.5)
            .expect("later pos");
        assert!(
            (later_pos - released_pos).length() < 1e-3,
            "released prop must remain frozen in world space"
        );
        // Scrubbing before grab stays at original pickup spot
        let (pre_grab_pos, _) = state
            .evaluate_item_prop_world_pose(prop_idx, 0.2)
            .expect("pre grab");
        assert!(
            (pre_grab_pos - pickup_pos).length() < 1e-3,
            "pre-grab scrub must preserve original pickup spot"
        );

        // 5. Persistence round-trip via to_project_extensions / apply_project_extensions
        let exts = state.to_project_extensions();
        assert!(exts.contains_key("scene_item_props"));
        assert!(exts.contains_key("object_parenting"));

        let mut restored = StudioState {
            sequence: state.sequence.clone(),
            ..Default::default()
        };
        restored.apply_project_extensions(&exts);

        assert_eq!(restored.item_props.len(), 1);
        assert_eq!(restored.item_props[0].item_id, "minecraft:diamond_sword");
        assert_eq!(restored.item_props[0].parent_track.keys.len(), 2);
        let (restored_later_pos, _) = restored
            .evaluate_item_prop_world_pose(0, 3.5)
            .expect("restored evaluated pos");
        assert!((restored_later_pos - released_pos).length() < 1e-3);
        assert!(!restored.object_parenting.is_empty());

        // 6. Reparent back to ActorBone via Outliner drag-to-parent preserves world pose
        restored.sequence.current_time = 2.5;
        let (world_before, _) = restored
            .evaluate_item_prop_world_pose(0, 2.5)
            .expect("before reparent");
        restored
            .reparent_selection_preserve_world(
                Selection::ItemProp(0),
                AttachmentTarget::ActorBone {
                    actor_name: "Hero".to_string(),
                    bone: BoneId::LeftArm,
                },
            )
            .expect("reparent to left arm");
        let (world_after, _) = restored
            .evaluate_item_prop_world_pose(0, 2.5)
            .expect("after reparent");
        assert!((world_after - world_before).length() < 1e-3);
    }

    #[test]
    fn schematic_preview_key_invalidates_on_rotation_flip_and_voxel_edit() {
        let mut state = StudioState::default();
        let mut schem = state.schematics.items[0].clone();

        let k0 = schematic_preview_key(&schem, 0, false, false);
        let k_rot = schematic_preview_key(&schem, 1, false, false);
        let k_fx = schematic_preview_key(&schem, 0, true, false);
        let k_fz = schematic_preview_key(&schem, 0, false, true);
        let k_wrap = schematic_preview_key(&schem, 4, false, false);

        assert_ne!(k0, k_rot);
        assert_ne!(k0, k_fx);
        assert_ne!(k0, k_fz);
        assert_ne!(k_fx, k_fz);
        assert_eq!(k0, k_wrap);

        // Syncing a new key marks needs_render = true; syncing the same key keeps false
        state.schematic_preview.needs_render = false;
        assert!(state.schematic_preview.sync_active_key(k0.clone()));
        assert!(state.schematic_preview.needs_render);
        state.schematic_preview.needs_render = false;
        assert!(!state.schematic_preview.sync_active_key(k0.clone()));
        assert!(!state.schematic_preview.needs_render);
        assert!(state.schematic_preview.sync_active_key(k_rot));
        assert!(state.schematic_preview.needs_render);

        // Editing a voxel invalidates both primary key and thumb key
        let thumb_before = schematic_thumb_key(&schem);
        schem.set_voxel(0, 0, 0, Some("minecraft:diamond_block"));
        let thumb_after = schematic_thumb_key(&schem);
        let k_edited = schematic_preview_key(&schem, 0, false, false);
        assert_ne!(thumb_before, thumb_after);
        assert_ne!(k0, k_edited);

        // Reset camera restores defaults and marks dirty
        state.schematic_preview.orbit_yaw = 2.5;
        state.schematic_preview.zoom = 2.1;
        state.schematic_preview.needs_render = false;
        state.schematic_preview.reset_camera();
        assert!((state.schematic_preview.orbit_yaw - DEFAULT_SCHEMATIC_ORBIT_YAW).abs() < 1e-5);
        assert!((state.schematic_preview.orbit_pitch - DEFAULT_SCHEMATIC_ORBIT_PITCH).abs() < 1e-5);
        assert!((state.schematic_preview.zoom - DEFAULT_SCHEMATIC_ZOOM).abs() < 1e-5);
        assert!(state.schematic_preview.needs_render);
    }

    #[test]
    fn headless_phase2_ui_renders_schematics_workbench_inspector_and_outliner() {
        let ctx = egui::Context::default();
        crate::ui::theme::apply_theme(&ctx);
        let mut state = StudioState::default();
        let prop_idx = state.insert_item_prop_at(
            "minecraft:diamond_sword",
            Vec3::new(1.0, 64.5, 0.0),
            true,
            true,
            true,
        );
        state.sequence.actors[0]
            .equipment
            .set(ActorEquipmentSlot::Head, Some("minecraft:diamond_helmet".into()));

        // Simulate GPU texture bindings for both Schematics and Items previews
        let gpu_tex = egui::TextureId::Managed(99);
        state.schematic_preview.primary_texture_id = Some(gpu_tex);
        state.item_preview.primary_texture_id = Some(gpu_tex);

        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::Vec2::new(1280.0, 800.0),
            )),
            ..Default::default()
        };

        // 1. Schematics GPU preview + thumbnail queueing
        let mut out = ctx.run_ui(raw.clone(), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                crate::ui::schematics_panel::draw_schematics_panel(&mut state, ui);
            });
        });
        out.textures_delta.clear();
        assert!(state.schematic_preview.active_key.is_some());
        assert!(!state.schematic_preview.pending_thumbnails.is_empty());

        // 2. Workbench Equipment, Items, and all 3 Decor subtabs + search
        for cat in [
            WorkbenchCategory::Equipment,
            WorkbenchCategory::Items,
            WorkbenchCategory::Decor,
        ] {
            state.workbench.category = cat;
            state.workbench.search.clear();
            let subtabs = if cat == WorkbenchCategory::Decor {
                DecorSubTab::ALL.as_slice()
            } else {
                &[DecorSubTab::Paintings]
            };
            for &sub in subtabs {
                state.workbench.decor_tab = sub;
                let mut outcome = crate::ui::UiOutcome::default();
                let mut out = ctx.run_ui(raw.clone(), |ui| {
                    egui::CentralPanel::default().show(ui, |ui| {
                        crate::ui::workbench::draw_workbench_panel(ui, &mut state, &mut outcome);
                    });
                });
                out.textures_delta.clear();
            }
        }

        // 3. Inspector across ActorBone (Equipment card), ItemProp (Parenting card), Light & Emitter
        let light_idx = state.insert_warm_point_light_at(Vec3::new(0.0, 66.0, 0.0));
        let emit_idx = state.insert_particle_emitter_at(
            studio_cinematics::ParticleKind::Magic,
            Vec3::new(0.0, 65.0, 0.0),
        );
        for sel in [
            Selection::ActorBone {
                actor: 0,
                bone: BoneId::RightArm,
            },
            Selection::ItemProp(prop_idx),
            Selection::SceneLight(light_idx),
            Selection::ParticleEmitter(emit_idx),
        ] {
            state.set_single_selection(sel);
            let mut out = ctx.run_ui(raw.clone(), |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    let _ = crate::ui::inspector::draw_inspector_v2(&mut state, ui);
                });
            });
            out.textures_delta.clear();
        }

        // 4. Outliner with Item Props section
        let mut sel_set = crate::selection::SelectionSet::new();
        sel_set.set_only(Selection::ItemProp(prop_idx));
        let mut out = ctx.run_ui(raw, |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                let _ = crate::ui::outliner::draw_outliner_v2(&mut state, &mut sel_set, ui, None);
            });
        });
        out.textures_delta.clear();
    }
}
