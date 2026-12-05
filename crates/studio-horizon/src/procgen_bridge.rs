//! Bridge converting `studio-world`'s renderer-agnostic [`GeneratedChunk`] output into
//! Horizon [`Chunk`]s backed by the real Minecraft 26.3 [`BlockRegistry`].

#![allow(dead_code)]

use crate::world_loader;
use horizon_client_render::{
    block_sprites::parse_state,
    chunk::{BIOME_STRATEGY, Chunk, ColumnLayout, Light},
    fast_hash::FxHashMap,
};
use horizon_core::paletted::PalettedContainer;
use horizon_world::registry::BlockRegistry;
use std::sync::Arc;
use studio_world::catalog::BlockStateSpec;
use studio_world::procgen::{GeneratedChunk, WorldGenParams, generate_chunk};

/// Resolves a [`BlockStateSpec`] (including BlockState properties) against Horizon's live
/// [`BlockRegistry`], falling back to the block's default state via [`world_loader::resolve_block_state`]
/// and finally `0` (`minecraft:air`) if the block is unknown.
pub fn resolve_block_state_spec(registry: &BlockRegistry, spec: &BlockStateSpec) -> u32 {
    if !spec.props.is_empty() {
        let full = spec.to_state_string();
        if let Some(id) = parse_state(registry, &full) {
            return id.0;
        }
    }
    world_loader::resolve_block_state(registry, &spec.id).unwrap_or(0)
}

/// Resolves a block-state string (`"minecraft:oak_stairs[facing=north,half=bottom]"` or `"stone"`)
/// into a Horizon numeric state ID, with graceful default-state fallback.
pub fn resolve_state_string(registry: &BlockRegistry, state_str: &str) -> Option<u32> {
    if let Some(id) = parse_state(registry, state_str) {
        return Some(id.0);
    }
    if let Ok(spec) = BlockStateSpec::parse(state_str) {
        return world_loader::resolve_block_state(registry, &spec.id);
    }
    world_loader::resolve_block_state(registry, state_str)
}

/// Converts a single procedural [`GeneratedChunk`] into a Horizon [`Chunk`] with full
/// Overworld `ColumnLayout::VANILLA` (`-64..320`), uniform sky lighting, and plains biome defaults.
pub fn generated_to_horizon_chunk(generated: &GeneratedChunk, registry: &BlockRegistry) -> Chunk {
    generated_to_horizon_chunk_with_biome(generated, registry, 0)
}

/// Converts a procedural [`GeneratedChunk`] into a Horizon [`Chunk`] using an explicit numeric
/// `biome_id` (for instance `u32::from(biomes.id("minecraft:plains"))`).
pub fn generated_to_horizon_chunk_with_biome(
    generated: &GeneratedChunk,
    registry: &BlockRegistry,
    biome_id: u32,
) -> Chunk {
    let mut chunk = Chunk::with_layout(generated.cx, generated.cz, ColumnLayout::VANILLA);
    for sec in &mut chunk.sections {
        let s = Arc::make_mut(sec);
        s.light = Light::Uniform(0xF0);
        s.biomes = PalettedContainer::new(BIOME_STRATEGY, biome_id);
    }

    // Resolve the compact palette once so block writes are O(1) array lookups
    let resolved_palette: Vec<u32> = generated
        .palette
        .iter()
        .map(|spec| resolve_block_state_spec(registry, spec))
        .collect();

    let min_y = generated.min_y;
    let height = generated.height.max(0) as usize;
    let expected = height * 256;
    if generated.blocks.len() < expected {
        return chunk;
    }

    for ly in 0..height {
        let wy = min_y + ly as i32;
        if !(-64..320).contains(&wy) {
            continue;
        }
        let y_base = ly * 256;
        for lz in 0..16usize {
            let z_base = y_base + lz * 16;
            for lx in 0..16usize {
                let pal_idx = generated.blocks[z_base + lx] as usize;
                if pal_idx == 0 {
                    continue;
                }
                if let Some(&state_id) = resolved_palette.get(pal_idx)
                    && state_id != 0
                {
                    chunk.set(lx as i32, wy, lz as i32, state_id);
                }
            }
        }
    }

    chunk
}

/// Generates a square grid of `(2 * radius_chunks + 1)^2` Horizon [`Chunk`]s centered at `(0, 0)`.
pub fn generate_world(params: &WorldGenParams, registry: &BlockRegistry) -> Vec<Chunk> {
    let r = i32::from(params.radius_chunks.min(16));
    let side = (r * 2 + 1) as usize;
    let mut chunks = Vec::with_capacity(side * side);
    for cx in -r..=r {
        for cz in -r..=r {
            let generated = generate_chunk(params, cx, cz);
            chunks.push(generated_to_horizon_chunk(&generated, registry));
        }
    }
    chunks
}

/// Convenience variant returning a `(cx, cz) -> Chunk` map directly compatible with
/// `HorizonStudioApp::world_chunks` and `world_loader::remesh_all_chunks`.
pub fn generate_world_map(
    params: &WorldGenParams,
    registry: &BlockRegistry,
    biome_id: u32,
) -> FxHashMap<(i32, i32), Chunk> {
    let r = i32::from(params.radius_chunks.min(16));
    let mut map = FxHashMap::default();
    for cx in -r..=r {
        for cz in -r..=r {
            let generated = generate_chunk(params, cx, cz);
            let chunk = generated_to_horizon_chunk_with_biome(&generated, registry, biome_id);
            map.insert((cx, cz), chunk);
        }
    }
    map
}

#[cfg(test)]
mod tests {
    use super::*;
    use horizon_client_render::assets::Assets;
    use horizon_world::registry::BlockStateId;
    use std::path::PathBuf;
    use studio_world::procgen::WorldPreset;

    fn prepared_resources_dir() -> Option<PathBuf> {
        let candidates = [
            PathBuf::from(".local/prepared-26.3"),
            PathBuf::from("../../.local/prepared-26.3"),
        ];
        candidates.into_iter().find(|p| p.join("horizon-resources.json").is_file())
    }

    #[test]
    fn converts_all_presets_into_valid_horizon_chunks_when_assets_present() {
        let Some(root) = prepared_resources_dir() else {
            return;
        };
        let assets = Assets::load(&root).expect("load Horizon 26.3 assets");
        let reg = assets.registry;

        // Every palette entry across all presets must resolve cleanly (no silent fallback to air)
        for preset in WorldPreset::ALL {
            let params = WorldGenParams {
                seed: 42,
                preset,
                radius_chunks: 1,
                sea_level: 62,
            };
            let generated = generate_chunk(&params, 0, 0);
            for (idx, spec) in generated.palette.iter().enumerate() {
                let raw = resolve_block_state_spec(reg, spec);
                if idx == 0 {
                    assert_eq!(spec.id, "minecraft:air");
                } else {
                    assert_ne!(
                        raw, 0,
                        "preset {:?} palette entry '{}' resolved to air!",
                        preset,
                        spec.to_state_string()
                    );
                    let st = reg.state(BlockStateId(raw)).expect("valid state id");
                    assert_eq!(st.name, spec.id);
                    for (k, v) in &spec.props {
                        assert_eq!(
                            st.properties.get(k).map(String::as_str),
                            Some(v.as_str()),
                            "property {k} mismatch on {}",
                            spec.to_state_string()
                        );
                    }
                }
            }
            let hchunk = generated_to_horizon_chunk(&generated, reg);
            assert_eq!(hchunk.x, 0);
            assert_eq!(hchunk.z, 0);
        }

        // Verify generate_world produces (2*r + 1)^2 chunks
        let world_params = WorldGenParams {
            seed: 99,
            preset: WorldPreset::FlatCreative,
            radius_chunks: 1,
            sea_level: 62,
        };
        let chunks = generate_world(&world_params, reg);
        assert_eq!(chunks.len(), 9);
        let center = chunks.iter().find(|c| c.x == 0 && c.z == 0).unwrap();
        let top_raw = center.get(0, 62, 0);
        assert_eq!(
            reg.state(BlockStateId(top_raw)).map(|s| s.name.as_str()),
            Some("minecraft:grass_block")
        );
    }
}
