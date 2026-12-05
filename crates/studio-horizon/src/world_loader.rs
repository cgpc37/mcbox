//! Minecraft 26.3 world builders and `.mca` save loader for `studio-horizon`.

use glam::{IVec3, Vec3};
use horizon_client_render::{
    assets::{Assets, RenderAssets},
    biome::Biomes,
    blocks::{BlockFacts, Fluid as HorizonFluid},
    chunk::{BIOME_STRATEGY, Chunk, ColumnLayout, Light, block_strategy},
    fast_hash::{FxHashMap, FxHashSet},
    gfx::Renderer,
    graphics::LeafCullingMode,
    mesher::{MeshScratch, MeshTables, Mesher, SectionMesh},
};
use horizon_core::{
    biome::{BiomeZoom, obfuscate_seed},
    geometry::Axis,
    nbt::{Limits, NamedTag, Tag},
    paletted::PalettedContainer,
    position::ChunkPos,
};
use horizon_world::{
    block_collision::BlockCollisionRegistry,
    chunk::BlockState,
    region::RegionFile,
    registry::{BlockRegistry, BlockStateId},
};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use studio_editor::voxel_edit::VoxelDelta;
use studio_gameplay::{Fluid as GameplayFluid, VoxelQuery};
use studio_world::BlockStateSpec;

/// Builds a scenic 3x3 chunk Minecraft 26.3 studio courtyard (Plains grass, stone brick ruins,
/// oak tree, glowing lanterns, pond, flowers) and uploads its meshes to `renderer`.
pub fn build_and_upload_studio_set(
    renderer: &mut Renderer,
    assets: &Assets,
    render: &RenderAssets,
    tables: &MeshTables,
    biomes: &Biomes,
    shader_pack: bool,
) -> (usize, FxHashMap<(i32, i32), Chunk>) {
    renderer.clear_sections(ColumnLayout::VANILLA);
    let reg = assets.registry;
    let state = |name: &str| block_id(reg, name);

    let grass = state("minecraft:grass_block");
    let dirt = state("minecraft:dirt");
    let stone_bricks = state("minecraft:stone_bricks");
    let mossy_bricks = state("minecraft:mossy_stone_bricks");
    let cobble = state("minecraft:cobblestone");
    let oak_log = state("minecraft:oak_log");
    let oak_leaves = state("minecraft:oak_leaves");
    let oak_planks = state("minecraft:oak_planks");
    let lantern = state("minecraft:lantern");
    let water = state("minecraft:water");
    let poppy = state("minecraft:poppy");
    let dandelion = state("minecraft:dandelion");
    let short_grass = state("minecraft:short_grass");
    let glowstone = state("minecraft:glowstone");

    let plains_id = u32::from(biomes.id("minecraft:plains"));
    let mut chunks: FxHashMap<(i32, i32), Chunk> = FxHashMap::default();
    for cx in -1..=1 {
        for cz in -1..=1 {
            let mut chunk = Chunk::empty(cx, cz);
            for sec in &mut chunk.sections {
                let s = Arc::make_mut(sec);
                s.light = Light::Uniform(0xF0);
                s.biomes = PalettedContainer::new(BIOME_STRATEGY, plains_id);
            }
            chunks.insert((cx, cz), chunk);
        }
    }

    let mut set_block = |wx: i32, wy: i32, wz: i32, id: u32| {
        let cx = wx.div_euclid(16);
        let cz = wz.div_euclid(16);
        let lx = wx.rem_euclid(16);
        let lz = wz.rem_euclid(16);
        if let Some(chunk) = chunks.get_mut(&(cx, cz)) {
            chunk.set(lx, wy, lz, id);
        }
    };

    // Base ground layer (y = -3..=-1)
    for x in -12..=12 {
        for z in -12..=12 {
            set_block(x, -3, z, cobble);
            set_block(x, -2, z, dirt);
            if (3..=6).contains(&x) && (2..=5).contains(&z) {
                set_block(x, -1, z, water);
            } else if z.abs() <= 1 && (-5..=5).contains(&x) {
                let b = if (x + z).rem_euclid(3) == 0 {
                    mossy_bricks
                } else {
                    stone_bricks
                };
                set_block(x, -1, z, b);
            } else {
                set_block(x, -1, z, grass);
            }
        }
    }

    // Scenic stone brick archway behind actors at z = -4
    for y in 0..=4 {
        set_block(-3, y, -4, stone_bricks);
        set_block(3, y, -4, mossy_bricks);
    }
    for x in -3..=3 {
        set_block(x, 4, -4, stone_bricks);
    }
    set_block(0, 3, -4, lantern);
    set_block(-3, 5, -4, lantern);
    set_block(3, 5, -4, lantern);

    // Classic Minecraft Oak Tree at (-5, 0, -2)
    for y in 0..5 {
        set_block(-5, y, -2, oak_log);
    }
    for lx in -2i32..=2i32 {
        for lz in -2i32..=2i32 {
            for ly in 3..=4 {
                if lx.abs() == 2 && lz.abs() == 2 && ly == 4 {
                    continue;
                }
                if lx == 0 && lz == 0 && ly < 5 {
                    continue;
                }
                set_block(-5 + lx, ly, -2 + lz, oak_leaves);
            }
        }
    }
    for lx in -1..=1 {
        for lz in -1..=1 {
            set_block(-5 + lx, 5, -2 + lz, oak_leaves);
        }
    }
    set_block(-5, 6, -2, oak_leaves);

    // Director crate + glowstone lamp
    set_block(4, 0, -2, oak_planks);
    set_block(5, 0, -2, oak_planks);
    set_block(4, 1, -2, glowstone);

    // Decorative flowers & grass tufts
    for &(fx, fz, b) in &[
        (-2, 3, poppy),
        (-1, 4, short_grass),
        (1, 3, dandelion),
        (-4, 2, short_grass),
        (2, -2, poppy),
        (6, -1, dandelion),
        (-6, 1, short_grass),
    ] {
        set_block(fx, 0, fz, b);
    }

    let uploaded = mesh_and_upload_chunks(
        renderer,
        &chunks,
        assets,
        render,
        tables,
        biomes,
        42,
        3..=5,
        shader_pack,
    );
    (uploaded, chunks)
}

pub type LoadedMcaWorld = (usize, Vec3, FxHashMap<(i32, i32), Chunk>);

/// Loads Overworld `.mca` region chunks around spawn (or origin) from a real Minecraft save
/// directory and meshes them into `renderer`. Returns `(sections_uploaded, suggested_focus, chunks)`.
#[allow(clippy::too_many_arguments)]
pub fn load_and_upload_mca_world(
    save_dir: &Path,
    radius_chunks: i32,
    renderer: &mut Renderer,
    assets: &Assets,
    render: &RenderAssets,
    tables: &MeshTables,
    biomes: &Biomes,
    shader_pack: bool,
) -> Result<LoadedMcaWorld, String> {
    let region_dir = [
        save_dir.join("dimensions/minecraft/overworld/region"),
        save_dir.join("region"),
    ]
    .into_iter()
    .find(|p| p.is_dir())
    .ok_or_else(|| {
        format!(
            "No region/ folder found inside {} (expected Overworld .mca files)",
            save_dir.display()
        )
    })?;

    let (spawn_x, spawn_y, spawn_z, seed) = read_level_spawn_and_seed(save_dir);
    let center_cx = spawn_x.div_euclid(16);
    let center_cz = spawn_z.div_euclid(16);

    let mut region_cache: FxHashMap<(i32, i32), Option<RegionFile>> = FxHashMap::default();
    let mut chunks: FxHashMap<(i32, i32), Chunk> = FxHashMap::default();

    for cx in (center_cx - radius_chunks - 1)..=(center_cx + radius_chunks + 1) {
        for cz in (center_cz - radius_chunks - 1)..=(center_cz + radius_chunks + 1) {
            let rx = cx >> 5;
            let rz = cz >> 5;
            let file = region_cache.entry((rx, rz)).or_insert_with(|| {
                RegionFile::open(region_dir.join(format!("r.{rx}.{rz}.mca"))).ok()
            });
            let Some(reg_file) = file.as_mut() else {
                continue;
            };
            let nbt = reg_file
                .read(ChunkPos::new(cx, cz))
                .ok()
                .flatten()
                .and_then(|rec| rec.nbt(Limits::default()).ok());
            if let Some(root) = nbt
                && let Some(chunk) = decode_chunk(&root, assets.registry, biomes)
            {
                chunks.insert((cx, cz), chunk);
            }
        }
    }

    if chunks.is_empty() {
        return Err(format!(
            "No readable Minecraft chunks found around ({center_cx}, {center_cz}) in {}",
            region_dir.display()
        ));
    }

    renderer.clear_sections(ColumnLayout::VANILLA);
    let sections_uploaded = mesh_and_upload_chunks(
        renderer,
        &chunks,
        assets,
        render,
        tables,
        biomes,
        seed,
        0..24,
        shader_pack,
    );

    Ok((
        sections_uploaded,
        Vec3::new(spawn_x as f32 + 0.5, spawn_y as f32 + 1.5, spawn_z as f32 + 0.5),
        chunks,
    ))
}

/// Queries the top surface Y of the nearest solid Minecraft block at `(x, z)` at or below `max_y`.
#[allow(dead_code)]
pub fn ground_height_at(
    chunks: &FxHashMap<(i32, i32), Chunk>,
    registry: &BlockRegistry,
    x: f32,
    max_y: f32,
    z: f32,
) -> f32 {
    let wx = x.floor() as i32;
    let wz = z.floor() as i32;
    let cx = wx.div_euclid(16);
    let cz = wz.div_euclid(16);
    let Some(chunk) = chunks.get(&(cx, cz)) else {
        return 0.0;
    };
    let lx = wx.rem_euclid(16);
    let lz = wz.rem_euclid(16);
    let top_y = (max_y.floor() as i32).clamp(-64, 319);
    for wy in (-64..=top_y).rev() {
        let raw = chunk.get(lx, wy, lz);
        if raw == 0 {
            continue;
        }
        let state_id = horizon_world::registry::BlockStateId(raw);
        let is_passable = registry.state(state_id).is_some_and(|st| {
            matches!(
                st.name.as_str(),
                "minecraft:air"
                    | "minecraft:cave_air"
                    | "minecraft:void_air"
                    | "minecraft:water"
                    | "minecraft:short_grass"
                    | "minecraft:tall_grass"
                    | "minecraft:poppy"
                    | "minecraft:dandelion"
            )
        });
        if !is_passable {
            return (wy + 1) as f32;
        }
    }
    -64.0
}

/// Resolves a Minecraft 26.3 block ID (accepting either `"minecraft:stone_bricks"` or `"stone_bricks"`).
pub fn resolve_block_state(registry: &BlockRegistry, name: &str) -> Option<u32> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(id) = registry.default_state(trimmed) {
        return Some(id.0);
    }
    if !trimmed.contains(':') {
        let full = format!("minecraft:{trimmed}");
        return registry.default_state(&full).map(|id| id.0);
    }
    None
}

/// Reads the raw block state ID at integer world coordinate `pos`, returning `0` (air) if unloaded.
pub fn get_block_state(chunks: &FxHashMap<(i32, i32), Chunk>, pos: IVec3) -> u32 {
    if !(-64..=319).contains(&pos.y) {
        return 0;
    }
    let cx = pos.x.div_euclid(16);
    let cz = pos.z.div_euclid(16);
    let Some(chunk) = chunks.get(&(cx, cz)) else {
        return 0;
    };
    chunk.get(pos.x.rem_euclid(16), pos.y, pos.z.rem_euclid(16))
}

/// Returns `true` if the block at `pos` is pickable by the 3D Voxel Block Editor (anything non-air).
pub fn is_pickable_voxel(
    chunks: &FxHashMap<(i32, i32), Chunk>,
    registry: &BlockRegistry,
    pos: IVec3,
) -> bool {
    let raw = get_block_state(chunks, pos);
    if raw == 0 {
        return false;
    }
    let state_id = horizon_world::registry::BlockStateId(raw);
    !registry.state(state_id).is_some_and(|st| {
        matches!(
            st.name.as_str(),
            "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air"
        )
    })
}

/// Returns the canonical block name (e.g. `"minecraft:stone_bricks"`) at `pos`.
#[allow(dead_code)]
pub fn block_name_at(
    chunks: &FxHashMap<(i32, i32), Chunk>,
    registry: &BlockRegistry,
    pos: IVec3,
) -> Option<String> {
    let raw = get_block_state(chunks, pos);
    let st = registry.state(BlockStateId(raw))?;
    Some(st.name.clone())
}

/// Formats a raw Horizon block state ID into a full Minecraft BlockState string
/// (e.g. `"minecraft:lantern[hanging=true,waterlogged=false]"`).
pub fn format_block_state_id(registry: &BlockRegistry, raw: u32) -> String {
    let Some(st) = registry.state(BlockStateId(raw)) else {
        return "minecraft:air".to_string();
    };
    let props: BTreeMap<String, String> = st
        .properties
        .iter()
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    BlockStateSpec {
        id: st.name.clone(),
        props,
    }
    .to_state_string()
}

/// Returns the full [`BlockStateSpec`] (block ID + all properties) at `pos` for Eyedropper.
pub fn block_state_spec_at(
    chunks: &FxHashMap<(i32, i32), Chunk>,
    registry: &BlockRegistry,
    pos: IVec3,
) -> Option<BlockStateSpec> {
    let raw = get_block_state(chunks, pos);
    let st = registry.state(BlockStateId(raw))?;
    let props: BTreeMap<String, String> = st
        .properties
        .iter()
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    Some(BlockStateSpec {
        id: st.name.clone(),
        props,
    })
}

/// Live [`VoxelQuery`] over Horizon's resident [`Chunk`] map backed by Minecraft 26.3
/// [`BlockFacts`] and [`BlockCollisionRegistry`] shapes (including half-height slabs & fluids).
pub struct HorizonVoxelQuery<'a> {
    pub chunks: &'a FxHashMap<(i32, i32), Chunk>,
    pub registry: &'a BlockRegistry,
    pub facts: &'a BlockFacts,
    pub collisions: Option<&'a BlockCollisionRegistry<'static>>,
}

impl HorizonVoxelQuery<'_> {
    fn is_pure_non_solid_fluid(&self, id: BlockStateId) -> bool {
        self.registry.state(id).is_some_and(|st| {
            matches!(
                st.name.as_str(),
                "minecraft:water"
                    | "minecraft:lava"
                    | "minecraft:bubble_column"
                    | "minecraft:powder_snow"
            )
        })
    }
}

impl VoxelQuery for HorizonVoxelQuery<'_> {
    fn solid(&self, cell: IVec3) -> bool {
        let raw = get_block_state(self.chunks, cell);
        if raw == 0 {
            return false;
        }
        let id = BlockStateId(raw);
        if self.facts.is_air(id) || self.is_pure_non_solid_fluid(id) {
            return false;
        }
        if let Some(col) = self.collisions {
            if let Ok(Some(shape)) = col.cached_shapes().cached_shape(id) {
                return !shape.is_empty();
            }
            return col.may_collide(id);
        }
        let f = self.facts.get(id);
        f.full_collision || (f.legacy_solid && !f.replaceable)
    }

    fn fluid(&self, cell: IVec3) -> GameplayFluid {
        let raw = get_block_state(self.chunks, cell);
        if raw == 0 {
            return GameplayFluid::None;
        }
        match self.facts.get(BlockStateId(raw)).fluid {
            HorizonFluid::Water => GameplayFluid::Water,
            HorizonFluid::Lava => GameplayFluid::Lava,
            HorizonFluid::None | HorizonFluid::Modded => GameplayFluid::None,
        }
    }

    fn block_height(&self, cell: IVec3) -> f32 {
        if !self.solid(cell) {
            return 0.0;
        }
        let raw = get_block_state(self.chunks, cell);
        let id = BlockStateId(raw);
        if let Some(col) = self.collisions
            && let Ok(Some(shape)) = col.cached_shapes().cached_shape(id)
            && !shape.is_empty()
        {
            let max_y = shape.max(Axis::Y);
            if max_y.is_finite() && max_y > 0.0 {
                return (max_y as f32).clamp(0.0, 1.0);
            }
        }
        let outline = &self.facts.get(id).outline;
        if !outline.is_empty() {
            let max_y = outline
                .iter()
                .map(|b| b[4] as f32)
                .fold(0.0f32, f32::max);
            if max_y > 0.0 {
                return max_y.clamp(0.0, 1.0);
            }
        }
        1.0
    }
}

/// Finds a safe dry solid surface near `(0, 0)` (spiral search up to 24 blocks) for camera focus
/// and Play Mode spawn after generating or switching to a procedural / flat world.
pub fn find_spawn_surface_near_origin(
    chunks: &FxHashMap<(i32, i32), Chunk>,
    registry: &BlockRegistry,
    facts: &BlockFacts,
    collisions: Option<&BlockCollisionRegistry<'static>>,
) -> Vec3 {
    let vq = HorizonVoxelQuery {
        chunks,
        registry,
        facts,
        collisions,
    };

    let mut best_fallback: Option<Vec3> = None;

    for r in 0..=24i32 {
        for dz in -r..=r {
            for dx in -r..=r {
                if r > 0 && dx.abs() != r && dz.abs() != r {
                    continue;
                }
                for wy in (-32..=220).rev() {
                    let cell = IVec3::new(dx, wy, dz);
                    if vq.solid(cell) {
                        let above1 = IVec3::new(dx, wy + 1, dz);
                        let above2 = IVec3::new(dx, wy + 2, dz);
                        let top_y = wy as f32 + vq.block_height(cell);
                        let candidate = Vec3::new(dx as f32 + 0.5, top_y, dz as f32 + 0.5);
                        if !vq.solid(above1)
                            && !vq.solid(above2)
                            && vq.fluid(above1) == GameplayFluid::None
                            && vq.fluid(above2) == GameplayFluid::None
                        {
                            return candidate;
                        }
                        if best_fallback.is_none() {
                            best_fallback = Some(candidate);
                        }
                        break;
                    }
                }
            }
        }
    }

    best_fallback.unwrap_or(Vec3::new(0.5, 64.0, 0.5))
}

/// Applies a batch of `(pos, new_state_id)` mutations directly to `chunks`, then incrementally
/// re-meshes and uploads ONLY the affected `(cx, sy, cz)` sections (including seam neighbors!).
/// Returns `(recorded_deltas, sections_remeshed)`.
#[allow(clippy::too_many_arguments)]
pub fn apply_voxel_changes_and_remesh(
    changes: &[(IVec3, u32)],
    chunks: &mut FxHashMap<(i32, i32), Chunk>,
    renderer: &mut Renderer,
    assets: &Assets,
    render: &RenderAssets,
    tables: &MeshTables,
    biomes: &Biomes,
    shader_pack: bool,
) -> (Vec<VoxelDelta>, usize) {
    let plains_id = u32::from(biomes.id("minecraft:plains"));
    let mut deltas = Vec::with_capacity(changes.len());
    let mut dirty_sections: FxHashSet<(i32, i32, i32)> = FxHashSet::default();

    for &(pos, new_state) in changes {
        if !(-64..=319).contains(&pos.y) {
            continue;
        }
        let cx = pos.x.div_euclid(16);
        let cz = pos.z.div_euclid(16);
        // Keep auto-created chunks within a sensible studio radius
        if cx.abs() > 16 || cz.abs() > 16 {
            continue;
        }
        let lx = pos.x.rem_euclid(16);
        let lz = pos.z.rem_euclid(16);

        let chunk = chunks.entry((cx, cz)).or_insert_with(|| {
            let mut c = Chunk::empty(cx, cz);
            for sec in &mut c.sections {
                let s = Arc::make_mut(sec);
                s.light = Light::Uniform(0xF0);
                s.biomes = PalettedContainer::new(BIOME_STRATEGY, plains_id);
            }
            c
        });

        let old_state = chunk.get(lx, pos.y, lz);
        if old_state == new_state {
            continue;
        }
        chunk.set(lx, pos.y, lz, new_state);
        deltas.push(VoxelDelta {
            pos,
            old_state,
            new_state,
        });

        // Section index in Vanilla ColumnLayout (-64..320 -> 0..24)
        let sy = (pos.y + 64).div_euclid(16);
        let ly = pos.y.rem_euclid(16);
        dirty_sections.insert((cx, sy, cz));
        // Mark neighbor sections whenever editing on a chunk/section seam so AO & face culling stay seamless
        if lx == 0 {
            dirty_sections.insert((cx - 1, sy, cz));
        } else if lx == 15 {
            dirty_sections.insert((cx + 1, sy, cz));
        }
        if lz == 0 {
            dirty_sections.insert((cx, sy, cz - 1));
        } else if lz == 15 {
            dirty_sections.insert((cx, sy, cz + 1));
        }
        if ly == 0 && sy > 0 {
            dirty_sections.insert((cx, sy - 1, cz));
        } else if ly == 15 && sy < 23 {
            dirty_sections.insert((cx, sy + 1, cz));
        }
    }

    if dirty_sections.is_empty() {
        return (deltas, 0);
    }

    let mut mesher = Mesher {
        nether_shading: false,
        shader_pack_lighting: shader_pack,
        separate_ao: false,
        shader_pack,
        assets,
        render,
        tables,
        biomes,
        visibility: tables.visibility.clone(),
        zoom: BiomeZoom::new(obfuscate_seed(42)),
        blend_radius: 2,
        smooth_lighting: true,
        cutout_leaves: true,
        opaque_ice: false,
        translucent_layers: &[],
        leaf_culling: LeafCullingMode::Off,
        hidden_states: &[],
        part_tables: Default::default(),
    };
    let mut scratch = MeshScratch::default();
    let mut remeshed = 0usize;

    for (cx, sy, cz) in dirty_sections {
        if !chunks.contains_key(&(cx, cz)) {
            continue;
        }
        let region: [[Option<&Chunk>; 3]; 3] = std::array::from_fn(|dz| {
            std::array::from_fn(|dx| chunks.get(&(cx + dx as i32 - 1, cz + dz as i32 - 1)))
        });
        let mut mesh = mesher.mesh_reusing(&region, sy, SectionMesh::default(), &mut scratch);
        if !mesh.solid.is_empty() {
            mesh.sort_solid();
        }
        // Always upload (even when empty!) so breaking the last block in a section clears its GPU mesh!
        renderer.upload((cx, sy, cz), &mesh);
        remeshed += 1;
    }

    (deltas, remeshed)
}

/// Re-meshes all currently loaded chunks (preserving any live voxel edits!) — e.g. on shader pack toggle.
#[allow(clippy::too_many_arguments)]
pub fn remesh_all_chunks(
    renderer: &mut Renderer,
    chunks: &FxHashMap<(i32, i32), Chunk>,
    assets: &Assets,
    render: &RenderAssets,
    tables: &MeshTables,
    biomes: &Biomes,
    shader_pack: bool,
) -> usize {
    renderer.clear_sections(ColumnLayout::VANILLA);
    mesh_and_upload_chunks(
        renderer,
        chunks,
        assets,
        render,
        tables,
        biomes,
        42,
        0..24,
        shader_pack,
    )
}

#[allow(clippy::too_many_arguments)]
fn mesh_and_upload_chunks(
    renderer: &mut Renderer,
    chunks: &FxHashMap<(i32, i32), Chunk>,
    assets: &Assets,
    render: &RenderAssets,
    tables: &MeshTables,
    biomes: &Biomes,
    seed: i64,
    section_range: impl IntoIterator<Item = i32> + Clone,
    shader_pack: bool,
) -> usize {
    let mut mesher = Mesher {
        nether_shading: false,
        shader_pack_lighting: shader_pack,
        separate_ao: false,
        shader_pack,
        assets,
        render,
        tables,
        biomes,
        visibility: tables.visibility.clone(),
        zoom: BiomeZoom::new(obfuscate_seed(seed)),
        blend_radius: 2,
        smooth_lighting: true,
        cutout_leaves: true,
        opaque_ice: false,
        translucent_layers: &[],
        leaf_culling: LeafCullingMode::Off,
        hidden_states: &[],
        part_tables: Default::default(),
    };
    let mut scratch = MeshScratch::default();
    let mut uploaded = 0usize;

    for &(cx, cz) in chunks.keys() {
        let region: [[Option<&Chunk>; 3]; 3] = std::array::from_fn(|dz| {
            std::array::from_fn(|dx| chunks.get(&(cx + dx as i32 - 1, cz + dz as i32 - 1)))
        });
        for sy in section_range.clone() {
            let mut mesh = mesher.mesh_reusing(&region, sy, SectionMesh::default(), &mut scratch);
            if !mesh.solid.is_empty() || !mesh.translucent.is_empty() {
                mesh.sort_solid();
                renderer.upload((cx, sy, cz), &mesh);
                uploaded += 1;
            }
        }
    }
    uploaded
}

fn block_id(reg: &BlockRegistry, name: &str) -> u32 {
    reg.default_state(name).map(|id| id.0).unwrap_or(0)
}

fn read_level_spawn_and_seed(save: &Path) -> (i32, i32, i32, i64) {
    let Some(level) = horizon_world::datafix::files::read_dat(&save.join("level.dat"))
        .ok()
        .flatten()
    else {
        return (0, 64, 0, 0);
    };
    let Some(data) = level.get("Data") else {
        return (0, 64, 0, 0);
    };
    let int = |k: &str, def: i32| match data.get(k) {
        Some(Tag::Int(v)) => *v,
        _ => def,
    };
    let sx = int("SpawnX", 0);
    let sy = int("SpawnY", 72);
    let sz = int("SpawnZ", 0);
    let seed = match data.get("WorldGenSettings").and_then(|t| t.get("seed")) {
        Some(Tag::Long(s)) => *s,
        _ => 0,
    };
    (sx, sy, sz, seed)
}

fn decode_chunk(root: &NamedTag, registry: &BlockRegistry, biomes: &Biomes) -> Option<Chunk> {
    let tag = &root.tag;
    let (Some(Tag::Int(x)), Some(Tag::Int(z))) = (tag.get("xPos"), tag.get("zPos")) else {
        return None;
    };
    let mut chunk = Chunk::with_layout(*x, *z, ColumnLayout::VANILLA);
    let air = registry.default_state("minecraft:air")?.0;
    let Some(Tag::List(sections)) = tag.get("sections") else {
        return Some(chunk);
    };
    let longs = |t: Option<&Tag>| match t {
        Some(Tag::LongArray(data)) => Some(data.iter().map(|&w| w as u64).collect::<Vec<_>>()),
        _ => None,
    };

    let mut layers = vec![(None, None); chunk.sections.len()];
    for section in sections {
        let Some(Tag::Byte(y)) = section.get("Y") else {
            continue;
        };
        let Some(si) = chunk.section_index(i32::from(*y) * 16) else {
            continue;
        };
        let target = Arc::make_mut(&mut chunk.sections[si]);
        if let Some(states) = section.get("block_states")
            && let Some(Tag::List(palette)) = states.get("palette")
        {
            let palette: Vec<u32> = palette
                .iter()
                .map(|p| {
                    BlockState::from_nbt(p)
                        .ok()
                        .and_then(|s| {
                            registry.id(&s).or_else(|| {
                                let default = registry.default_state(&s.name)?;
                                let mut full = registry.state(default)?.clone();
                                for (k, v) in &s.properties {
                                    if full.properties.contains_key(k) {
                                        full.properties.insert(k.clone(), v.clone());
                                    }
                                }
                                registry.id(&full).or(Some(default))
                            })
                        })
                        .map_or(air, |id| id.0)
                })
                .collect();
            let data = longs(states.get("data"));
            if let Ok(blocks) =
                PalettedContainer::from_packed(block_strategy(), palette, data.as_deref())
            {
                target.blocks = blocks;
            }
        }
        if let Some(b) = section.get("biomes")
            && let Some(Tag::List(palette)) = b.get("palette")
        {
            let palette: Vec<u32> = palette
                .iter()
                .map(|p| match p {
                    Tag::String(s) => u32::from(biomes.id(&s.to_string_lossy())),
                    _ => 0,
                })
                .collect();
            let data = longs(b.get("data"));
            if let Ok(container) =
                PalettedContainer::from_packed(BIOME_STRATEGY, palette, data.as_deref())
            {
                target.biomes = container;
            }
        }
        let layer = |name: &str| match section.get(name) {
            Some(Tag::ByteArray(a)) if a.len() == 2048 => Some(a.clone()),
            _ => None,
        };
        layers[si] = (layer("SkyLight"), layer("BlockLight"));
    }

    let mut above = [15u8; 256];
    for (si, (sky, block)) in layers.into_iter().enumerate().rev() {
        let mut data = Box::new([0u8; 4096]);
        for (i, v) in data.iter_mut().enumerate() {
            let nibble =
                |layer: &Option<Vec<u8>>| layer.as_ref().map(|l| l[i >> 1] >> ((i & 1) << 2) & 15);
            let s = nibble(&sky).unwrap_or(above[i & 255]);
            let b = nibble(&block).unwrap_or(0);
            *v = s << 4 | b;
        }
        for col in 0..256 {
            above[col] = data[col] >> 4;
        }
        Arc::make_mut(&mut chunk.sections[si]).light = Light::packed(data);
    }

    Some(chunk)
}
