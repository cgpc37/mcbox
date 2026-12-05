//! Minecraft block catalog, BlockState schema, procedural world generation,
//! scene management, and reusable Build-workspace `egui` panels (renderer-agnostic).

pub mod catalog;
pub mod panels;
pub mod procgen;
pub mod scenes;

pub use catalog::{
    BlockCatalog, BlockCategory, BlockEntry, BlockStateSpec, PropertyKind, PropertySchema,
    canonical_block_id, classify, display_name, is_plant_or_flat_sprite, strip_namespace,
};
pub use panels::{
    ACCENT_GREEN, CatalogPanelState, CatalogResponse, SceneAction, ScenesPanelState, catalog_panel,
    paint_block_icon, scenes_panel,
};
pub use procgen::{
    ColumnProfile, GeneratedChunk, SeededNoise, WorldGenParams, WorldPreset, column_profile,
    generate_chunk, seed_from_text,
};
pub use scenes::{SceneDescriptor, SceneKind, SceneManager};
