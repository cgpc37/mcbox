//! Minecraft block catalog, BlockState schema, Horizon World-as-Project management,
//! and reusable Build-workspace `egui` panels (renderer-agnostic).

pub mod catalog;
pub mod panels;
pub mod regions;
pub mod scenes;
pub mod schematic_studio;
pub mod schematics;

pub use catalog::{
    BlockCatalog, BlockCategory, BlockEntry, BlockStateSpec, PropertyKind, PropertySchema,
    canonical_block_id, classify, display_name, is_plant_or_flat_sprite, strip_namespace,
};
pub use panels::{
    ACCENT_GREEN, CatalogPanelState, CatalogResponse, NewWorldProjectDraft, RegionsPanelAction,
    WorldProjectAction, catalog_panel, paint_block_icon, regions_panel, world_projects_panel,
};
pub use regions::{
    DEFAULT_TRANSITION_FADE_S, EXTENSION_KEY as SCENES_EXTENSION_KEY, Portal, SceneDef,
    SceneRegistry, SceneRules, SceneTransitionPlan, SpawnPoint,
};
pub use scenes::{
    ShowcasePreset, WorldProject, WorldProjectManager, WorldTemplate, WorldTemplateKind,
    sanitize_folder_name,
};
pub use schematic_studio::{
    LayerVisibilityFilter, MAX_SCHEMATIC_DIM, SchematicRaycastHit, SchematicUndoHistory,
    VanillaStructureEntry, base_block_hash, format_minecraft_stacks, parse_block_state_parts,
    raycast_floor_plane, raycast_schematic_voxels, scan_vanilla_structures_dir,
};
pub use schematics::*;

/// Converts user-entered seed text into a deterministic 64-bit signed world seed (`i64`)
/// matching Minecraft / Horizon world-generation seeds.
///
/// Numeric strings parse directly as `i64` (falling back to `u64 as i64` for unsigned
/// 64-bit literals); arbitrary text is hashed deterministically via FNV-1a + SplitMix64.
pub fn seed_from_text(text: &str) -> i64 {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return 0;
    }
    if let Ok(v) = trimmed.parse::<i64>() {
        return v;
    }
    if let Ok(v) = trimmed.parse::<u64>() {
        return v as i64;
    }
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in trimmed.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    splitmix64(hash) as i64
}

#[inline]
fn splitmix64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}
