//! Cave-free Overworld Surface Arena (`112 × 112`) builder, elevation field,
//! quadrant landmark classification, and fast top-down minimap sampler for
//! **MCBOX Survivors — Overworld Horde**.

use glam::IVec3;
use std::collections::BTreeMap;

use super::types::{OverworldTileKind, SURVIVORS_ARENA_HALF_EXTENT};

/// Center `(rel_x, rel_z)` of the NE shallow crystal wading pond.
pub const POND_CENTER: (i32, i32) = (24, -24);
/// Inner water radius of the NE shallow crystal wading pond.
const POND_WATER_RADIUS: f32 = 9.2;
/// Outer sandy beach radius around the NE wading pond.
const POND_SAND_RADIUS: f32 = 12.6;

/// Centers `(rel_x, rel_z)` of the 4 Ancient Stone Shrines in the SW sunlit meadow
/// (aligned 1:1 with the animated Blockbench `shrine_obelisk.bbmodel` monuments).
pub const STONE_SHRINE_CENTERS: [(i32, i32); 4] = [
    (-18, 16),
    (-34, 18),
    (-18, 34),
    (-34, 34),
];

/// Relative `(rel_x, rel_z)` offsets of the 4 starting Overworld loot chests
/// (3 circling the central campfire clearing + 1 beside the nearest SW Stone Shrine).
pub const INITIAL_CHEST_OFFSETS: [(i32, i32); 4] = [
    (-6, -5),
    (6, -5),
    (6, 5),
    (-18, 19),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TreeSpecies {
    Oak,
    Birch,
    Cherry,
}

#[derive(Clone, Copy, Debug)]
struct TreePlacement {
    x: i32,
    z: i32,
    species: TreeSpecies,
    trunk_height: i32,
}

#[inline]
fn coord_hash(x: i32, z: i32) -> u32 {
    let mut h = (x as u32)
        .wrapping_mul(0x27D4_EB2D)
        .xor_shift_mix((z as u32).wrapping_mul(0x1656_67B1));
    h ^= h >> 15;
    h = h.wrapping_mul(0x85EB_CA6B);
    h ^= h >> 13;
    h
}

trait U32HashExt {
    fn xor_shift_mix(self, other: u32) -> u32;
}

impl U32HashExt for u32 {
    #[inline]
    fn xor_shift_mix(self, other: u32) -> u32 {
        (self ^ other.rotate_left(13)).wrapping_mul(0xC2B2_AE35)
    }
}

#[inline]
fn pond_distance(rel_x: i32, rel_z: i32) -> f32 {
    let dx = (rel_x - POND_CENTER.0) as f32;
    let dz = (rel_z - POND_CENTER.1) as f32;
    dx.hypot(dz)
}

#[inline]
fn is_on_stone_shrine_pad(rel_x: i32, rel_z: i32) -> bool {
    STONE_SHRINE_CENTERS
        .iter()
        .any(|&(cx, cz)| (rel_x - cx).abs() <= 3 && (rel_z - cz).abs() <= 3)
}

#[inline]
fn is_on_crossroads(rel_x: i32, rel_z: i32) -> bool {
    (rel_x.abs() <= 2 && rel_z.abs() <= 42) || (rel_z.abs() <= 2 && rel_x.abs() <= 42)
}

/// Returns whether a cell is reserved clear for camp, paths, pond, shrines, or starter chests.
fn is_tree_exclusion_zone(rel_x: i32, rel_z: i32) -> bool {
    let r = (rel_x as f32).hypot(rel_z as f32);
    if r <= 13.5 {
        return true;
    }
    if rel_x.abs() <= 5 || rel_z.abs() <= 5 {
        return true;
    }
    if pond_distance(rel_x, rel_z) <= POND_SAND_RADIUS + 2.5 {
        return true;
    }
    if STONE_SHRINE_CENTERS
        .iter()
        .any(|&(cx, cz)| (rel_x - cx).abs() <= 5 && (rel_z - cz).abs() <= 5)
    {
        return true;
    }
    if INITIAL_CHEST_OFFSETS
        .iter()
        .any(|&(cx, cz)| (rel_x - cx).abs() <= 3 && (rel_z - cz).abs() <= 3)
    {
        return true;
    }
    false
}

/// Deterministic spaced tree anchor query in a coarse cell grid so both
/// `overworld_tile_kind` (minimap) and `build_survivors_overworld_blocks` stay 100% consistent
/// with generous spacing so hordes and the hero never snag.
fn tree_in_grid_cell(gx: i32, gz: i32) -> Option<TreePlacement> {
    const CELL_STEP: i32 = 10;
    let h = coord_hash(gx * 31 + 7, gz * 17 - 11);
    let ox = 2 + (h % 6) as i32;
    let oz = 2 + ((h >> 4) % 6) as i32;
    let x = gx * CELL_STEP + ox;
    let z = gz * CELL_STEP + oz;

    if x.abs() > SURVIVORS_ARENA_HALF_EXTENT - 2 || z.abs() > SURVIVORS_ARENA_HALF_EXTENT - 2 {
        return None;
    }
    if is_tree_exclusion_zone(x, z) {
        return None;
    }

    let edge = x.abs().max(z.abs());
    let in_rim = edge >= 49;

    // Density per biome quadrant (always generously spaced in playable area)
    if x < -8 && z < -8 {
        // NW Oak & Birch woodland: lush but cleanly spaced
        if !in_rim && h.is_multiple_of(5) {
            return None;
        }
        let species = if (h >> 8).is_multiple_of(3) {
            TreeSpecies::Birch
        } else {
            TreeSpecies::Oak
        };
        let trunk_height = 4 + ((h >> 12) % 2) as i32;
        Some(TreePlacement {
            x,
            z,
            species,
            trunk_height,
        })
    } else if x > 8 && z > 8 {
        // SE Cherry Blossom Grove
        if !in_rim && h.is_multiple_of(4) {
            return None;
        }
        let trunk_height = 4 + ((h >> 12) % 2) as i32;
        Some(TreePlacement {
            x,
            z,
            species: TreeSpecies::Cherry,
            trunk_height,
        })
    } else if x < -8 && z > 8 {
        // SW Sunlit Stone Shrine meadow: sparse scenic oaks around shrines
        if !in_rim && !h.is_multiple_of(2) {
            return None;
        }
        Some(TreePlacement {
            x,
            z,
            species: TreeSpecies::Oak,
            trunk_height: 4,
        })
    } else if x > 8 && z < -8 {
        // NE Pond shore & rim: sparse birches/oaks away from water
        if !in_rim && !h.is_multiple_of(2) {
            return None;
        }
        let species = if (h >> 8).is_multiple_of(2) {
            TreeSpecies::Birch
        } else {
            TreeSpecies::Oak
        };
        Some(TreePlacement {
            x,
            z,
            species,
            trunk_height: 4,
        })
    } else if in_rim {
        let species = if x > 0 && z > 0 {
            TreeSpecies::Cherry
        } else if (h >> 8).is_multiple_of(3) {
            TreeSpecies::Birch
        } else {
            TreeSpecies::Oak
        };
        Some(TreePlacement {
            x,
            z,
            species,
            trunk_height: 4 + ((h >> 12) % 2) as i32,
        })
    } else {
        None
    }
}

fn near_forest_tree_canopy(rel_x: i32, rel_z: i32) -> Option<TreeSpecies> {
    const CELL_STEP: i32 = 10;
    let gx0 = rel_x.div_euclid(CELL_STEP);
    let gz0 = rel_z.div_euclid(CELL_STEP);
    for gz in (gz0 - 1)..=(gz0 + 1) {
        for gx in (gx0 - 1)..=(gx0 + 1) {
            if let Some(tree) = tree_in_grid_cell(gx, gz) {
                let dx = (rel_x - tree.x).abs();
                let dz = (rel_z - tree.z).abs();
                if dx <= 2 && dz <= 2 && (dx + dz) <= 3 {
                    return Some(tree.species);
                }
            }
        }
    }
    None
}

/// Returns smooth, walkable Overworld surface elevation offset relative to `origin.y`:
/// - Flat `0` in the central campfire clearing (`r <= 11`).
/// - `-1` inside the NE shallow wading pond (`minecraft:sand` floor at `origin.y - 1`,
///   `minecraft:water` surface at `origin.y`).
/// - Gentle rolling `0..=2` terraces outward across the meadow, Cherry Grove, and shrines.
/// - Raised `2..=3` scenic forest rim near `|x| >= 50 || |z| >= 50`.
///
/// Strictly Lipschitz-bounded so orthogonally adjacent cells NEVER differ by more than `1` block.
pub fn overworld_surface_height(rel_x: i32, rel_z: i32) -> i32 {
    let fx = rel_x as f32;
    let fz = rel_z as f32;
    let r = fx.hypot(fz);

    // 1. Flat central campfire clearing (r <= 11 -> 0.0, smooth ramp 11..21)
    let camp_blend = ((r - 11.0) / 10.0).clamp(0.0, 1.0);

    // 2. NE shallow crystal wading pond depression (<= 9.2 -> -1, smooth sand shore 9.2..13.5)
    let dp = pond_distance(rel_x, rel_z);
    let pond_depress = (1.0 - ((dp - POND_WATER_RADIUS) / 3.6).clamp(0.0, 1.0)).clamp(0.0, 1.0);
    // Keep the sand beach ring around the pond flat at 0 before rolling hills resume
    let pond_hill_damp = ((dp - POND_SAND_RADIUS) / 6.0).clamp(0.0, 1.0);

    // 3. Gentle low-frequency Overworld hills (value in [0.0, 1.45], max slope < 0.08/block)
    let wave = 0.65
        + 0.48 * (fx * 0.082).sin() * (fz * 0.078).cos()
        + 0.32 * ((fx - fz) * 0.058).sin();
    let gentle_hill = wave.clamp(0.0, 1.45) * camp_blend * pond_hill_damp;

    // 4. Raised scenic forest rim near |x| >= 50 || |z| >= 50 (ramps smoothly over 11 blocks)
    let edge = rel_x.abs().max(rel_z.abs()) as f32;
    let rim_t = ((edge - 42.0) / 11.0).clamp(0.0, 1.0);
    // Smoothstep rim rise reaching ~2.1 at edge=50 and ~2.85 at edge=53..56
    let rim_smooth = rim_t * rim_t * (3.0 - 2.0 * rim_t);
    let rim_boost = rim_smooth * 2.65 * (1.0 - pond_depress);

    let raw = gentle_hill + rim_boost - pond_depress;
    // Ensure edge >= 50 sits in 2..=3 without ever creating a 2-block jump
    let h = raw.round() as i32;
    if r <= 11.0 {
        0
    } else {
        h.clamp(-1, 3)
    }
}

/// Deterministic biome & landmark tile classification matching the 4 Overworld quadrants
/// for both world block dressing and the live top-down minimap.
pub fn overworld_tile_kind(rel_x: i32, rel_z: i32) -> OverworldTileKind {
    // Central campfire hearth
    if rel_x.abs() <= 1 && rel_z.abs() <= 1 {
        return OverworldTileKind::Campfire;
    }

    let r = (rel_x as f32).hypot(rel_z as f32);

    // NE shallow wading pond & sand beach ring
    if rel_x > 10 && rel_z < -10 {
        let dp = pond_distance(rel_x, rel_z);
        if dp <= POND_WATER_RADIUS {
            return OverworldTileKind::Water;
        }
        if dp <= POND_SAND_RADIUS {
            return OverworldTileKind::Sand;
        }
    }

    // Central camp plaza clearing & cardinal N/S/E/W crossroads
    if r <= 6.2 || is_on_crossroads(rel_x, rel_z) {
        return OverworldTileKind::DirtPath;
    }

    // SW Ancient Stone Shrines
    if rel_x < -8 && rel_z > 8 && is_on_stone_shrine_pad(rel_x, rel_z) {
        return OverworldTileKind::StoneShrine;
    }

    // Outer raised forest rim
    let edge = rel_x.abs().max(rel_z.abs());
    if edge >= 51 {
        if rel_x > 8 && rel_z > 8 {
            return OverworldTileKind::CherryGrove;
        }
        return OverworldTileKind::ForestTree;
    }

    // SE Lush Cherry Blossom Grove
    if rel_x > 8 && rel_z > 8 {
        return OverworldTileKind::CherryGrove;
    }

    // NW Oak & Birch Woodland (and scattered woodland canopies)
    if let Some(species) = near_forest_tree_canopy(rel_x, rel_z) {
        return match species {
            TreeSpecies::Cherry => OverworldTileKind::CherryGrove,
            TreeSpecies::Oak | TreeSpecies::Birch => OverworldTileKind::ForestTree,
        };
    }

    OverworldTileKind::Grass
}

/// Precomputes a `size × size` row-major top-down tile grid sampling
/// `[-SURVIVORS_ARENA_HALF_EXTENT..=SURVIVORS_ARENA_HALF_EXTENT]` for ultra-fast minimap rendering.
pub fn overworld_minimap_grid(size: usize) -> Vec<OverworldTileKind> {
    if size == 0 {
        return Vec::new();
    }
    let mut grid = Vec::with_capacity(size * size);
    if size == 1 {
        grid.push(overworld_tile_kind(0, 0));
        return grid;
    }
    let half = SURVIVORS_ARENA_HALF_EXTENT as f32;
    let span = half * 2.0;
    let denom = (size - 1) as f32;
    for row in 0..size {
        let v = row as f32 / denom;
        let rz = (-half + v * span).round() as i32;
        for col in 0..size {
            let u = col as f32 / denom;
            let rx = (-half + u * span).round() as i32;
            grid.push(overworld_tile_kind(rx, rz));
        }
    }
    grid
}

/// Builds a **100% CAVE-FREE** Overworld surface arena over `rel_x, rel_z in -56..=56` anchored
/// at `origin` (`surface_y = origin.y + overworld_surface_height(rel_x, rel_z)`).
///
/// Guarantees:
/// - Solid bedrock (`origin.y - 4`), solid stone (`origin.y - 3 ..= surface_y - 2`), solid dirt
///   or sand sub-layer (`surface_y - 1`), and biome-accurate surface block at `surface_y` —
///   ZERO hollow caves or pits anywhere in the `112 × 112` arena.
/// - Cleanly cleared air above central camp & crossroads (`surface_y + 1 ..= surface_y + 7`).
/// - Central Campfire Clearing (`campfire[lit=true]`, hay stacks, oak benches, crafting table,
///   anvil, lantern posts, and 3 starting loot chests) plus a 4th shrine chest.
/// - 4 distinctive Overworld quadrants: NE shallow crystal wading pond with lily pads & sugar cane,
///   SE Cherry Blossom Grove with `cherry_log`, `cherry_leaves`, & `pink_petals`, SW Ancient Stone
///   Shrines with chiseled pillars & lanterns, and NW spaced Oak & Birch woodland.
pub fn build_survivors_overworld_blocks(origin: IVec3) -> Vec<(IVec3, String)> {
    let mut blocks: BTreeMap<(i32, i32, i32), &'static str> = BTreeMap::new();
    let mut set = |rx: i32, ry: i32, rz: i32, block: &'static str| {
        blocks.insert((origin.x + rx, origin.y + ry, origin.z + rz), block);
    };

    let half = SURVIVORS_ARENA_HALF_EXTENT;

    // 1. Solid cave-free terrain column pass (-56..=56)
    for rz in -half..=half {
        for rx in -half..=half {
            let h = overworld_surface_height(rx, rz);
            let tile = overworld_tile_kind(rx, rz);
            let hash = coord_hash(rx, rz);
            let r = (rx as f32).hypot(rz as f32);

            // Solid bottom sealing: NEVER any hollow pocket beneath surface_y!
            set(rx, -4, rz, "minecraft:bedrock");
            for dy in -3..=(h - 2) {
                set(rx, dy, rz, "minecraft:stone");
            }
            if h - 1 > -4 {
                let sub_block = match tile {
                    OverworldTileKind::Water | OverworldTileKind::Sand => "minecraft:sand",
                    OverworldTileKind::StoneShrine => "minecraft:stone",
                    _ => "minecraft:dirt",
                };
                set(rx, h - 1, rz, sub_block);
            }

            // Surface block at dy = h
            let surface_block = match tile {
                OverworldTileKind::Campfire => {
                    if rx == 0 && rz == 0 {
                        "minecraft:coarse_dirt"
                    } else {
                        "minecraft:cobblestone"
                    }
                }
                OverworldTileKind::DirtPath => {
                    if hash.is_multiple_of(13) {
                        "minecraft:gravel"
                    } else {
                        "minecraft:dirt_path"
                    }
                }
                OverworldTileKind::Water => "minecraft:sand",
                OverworldTileKind::Sand => "minecraft:sand",
                OverworldTileKind::StoneShrine => {
                    if hash.is_multiple_of(5) {
                        "minecraft:mossy_stone_bricks"
                    } else {
                        "minecraft:stone_bricks"
                    }
                }
                OverworldTileKind::CherryGrove
                | OverworldTileKind::ForestTree
                | OverworldTileKind::Grass => "minecraft:grass_block",
            };
            set(rx, h, rz, surface_block);

            // Shallow crystal water sitting flush at dy = 0 above the sand bed (h == -1)
            if tile == OverworldTileKind::Water {
                set(rx, 0, rz, "minecraft:water");
                let dp = pond_distance(rx, rz);
                if (5.4..=8.6).contains(&dp) && hash.is_multiple_of(11) {
                    set(rx, 1, rz, "minecraft:lily_pad");
                }
            }

            // Clear air cleanly above central camp & cardinal crossroads (surface_y + 1..=7)
            if r <= 12.0 || is_on_crossroads(rx, rz) {
                for dy in (h + 1)..=(h + 7) {
                    set(rx, dy, rz, "minecraft:air");
                }
            }

            // Surface foliage & shoreline accents (skipping camp, paths, shrines, starter chests)
            let clear_for_flora = r > 11.5
                && !is_on_crossroads(rx, rz)
                && !is_on_stone_shrine_pad(rx, rz)
                && rx.abs() < half - 1
                && rz.abs() < half - 1;

            if clear_for_flora {
                match tile {
                    OverworldTileKind::Sand => {
                        let dp = pond_distance(rx, rz);
                        if (9.3..=10.7).contains(&dp) && hash.is_multiple_of(9) {
                            set(rx, h + 1, rz, "minecraft:sugar_cane");
                            set(rx, h + 2, rz, "minecraft:sugar_cane");
                        }
                    }
                    OverworldTileKind::CherryGrove => {
                        match hash % 24 {
                            0..=5 => set(rx, h + 1, rz, "minecraft:pink_petals"),
                            6 => set(rx, h + 1, rz, "minecraft:poppy"),
                            7..=8 => set(rx, h + 1, rz, "minecraft:short_grass"),
                            _ => {}
                        }
                    }
                    OverworldTileKind::Grass | OverworldTileKind::ForestTree => {
                        match hash % 42 {
                            0..=1 => set(rx, h + 1, rz, "minecraft:short_grass"),
                            2 => set(rx, h + 1, rz, "minecraft:dandelion"),
                            3 => set(rx, h + 1, rz, "minecraft:poppy"),
                            _ => {}
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    // 2. Central Campfire Clearing at (0, 0) — all cardinal paths (|x| <= 2 || |z| <= 2) stay open!
    let camp_h = overworld_surface_height(0, 0);
    set(0, camp_h + 1, 0, "minecraft:campfire[lit=true]");

    // Cozy oak log benches flanking the clearing diagonally
    for &(bx, bz) in &[
        (-5, -3),
        (-4, -3),
        (4, -3),
        (5, -3),
        (-6, 3),
        (-5, 3),
    ] {
        let bh = overworld_surface_height(bx, bz);
        set(bx, bh + 1, bz, "minecraft:oak_log");
    }

    // Hay bale stacks
    for &(hx, hz, tall) in &[
        (-8, -7, true),
        (-7, -7, false),
        (-8, -6, false),
        (7, 7, true),
        (8, 7, false),
    ] {
        let hh = overworld_surface_height(hx, hz);
        set(hx, hh + 1, hz, "minecraft:hay_block");
        if tall {
            set(hx, hh + 2, hz, "minecraft:hay_block");
        }
    }

    // Camp workshop: crafting table & anvil
    let ct_h = overworld_surface_height(-5, 6);
    set(-5, ct_h + 1, 6, "minecraft:crafting_table");
    let anv_h = overworld_surface_height(-4, 6);
    set(-4, anv_h + 1, 6, "minecraft:anvil");

    // Glowing lanterns atop oak fence posts marking camp corners & path entrances
    for &(lx, lz) in &[
        (-4, -4),
        (4, -4),
        (-4, 4),
        (4, 4),
        (3, -10),
        (-3, 10),
        (10, 3),
        (-10, -3),
    ] {
        let lh = overworld_surface_height(lx, lz);
        set(lx, lh + 1, lz, "minecraft:oak_fence");
        set(lx, lh + 2, lz, "minecraft:lantern");
    }

    // 3. Four Ancient Stone Shrines in the SW sunlit meadow
    for &(cx, cz) in &STONE_SHRINE_CENTERS {
        let ch = overworld_surface_height(cx, cz);
        // Engraved chiseled altar inlay at center (kept clear above so `shrine_obelisk.bbmodel`
        // hovers cleanly without z-fighting!)
        set(cx, ch, cz, "minecraft:chiseled_stone_bricks");
        for dy in 1..=4 {
            set(cx, ch + dy, cz, "minecraft:air");
        }

        // Four corner chiseled stone pillars with warm glowing lanterns
        for &(dx, dz) in &[(-3, -3), (3, -3), (-3, 3), (3, 3)] {
            let px = cx + dx;
            let pz = cz + dz;
            let ph = overworld_surface_height(px, pz);
            set(px, ph + 1, pz, "minecraft:chiseled_stone_bricks");
            set(px, ph + 2, pz, "minecraft:mossy_stone_bricks");
            set(px, ph + 3, pz, "minecraft:lantern");
        }
    }

    // 4. Starting Loot Chests (3 around central camp + 1 at nearest SW Stone Shrine)
    for &(cx, cz) in &INITIAL_CHEST_OFFSETS {
        let ch = overworld_surface_height(cx, cz);
        set(cx, ch + 1, cz, "minecraft:chest");
    }

    // 5. Handcrafted Oak, Birch, and Cherry Trees (guaranteed 2-block walkable clearance under canopy!)
    const CELL_STEP: i32 = 10;
    let g_min = (-half).div_euclid(CELL_STEP) - 1;
    let g_max = half.div_euclid(CELL_STEP) + 1;
    for gz in g_min..=g_max {
        for gx in g_min..=g_max {
            let Some(tree) = tree_in_grid_cell(gx, gz) else {
                continue;
            };
            place_overworld_tree(&mut set, tree);
        }
    }

    // 6. Framing forest rim ring along |x| == 53 || |z| == 53 for endless-Overworld horizon feel
    for step in (-52..=52).step_by(7) {
        for &(rx, rz) in &[
            (step, -53),
            (step, 53),
            (-53, step),
            (53, step),
        ] {
            let h = coord_hash(rx, rz);
            let species = if rx > 6 && rz > 6 {
                TreeSpecies::Cherry
            } else if h.is_multiple_of(3) {
                TreeSpecies::Birch
            } else {
                TreeSpecies::Oak
            };
            place_overworld_tree(
                &mut set,
                TreePlacement {
                    x: rx,
                    z: rz,
                    species,
                    trunk_height: 4 + (h % 2) as i32,
                },
            );
        }
    }

    blocks
        .into_iter()
        .map(|((x, y, z), id)| (IVec3::new(x, y, z), id.to_string()))
        .collect()
}

fn place_overworld_tree(set: &mut impl FnMut(i32, i32, i32, &'static str), tree: TreePlacement) {
    let base_h = overworld_surface_height(tree.x, tree.z);
    let (log_id, leaf_id) = match tree.species {
        TreeSpecies::Oak => ("minecraft:oak_log", "minecraft:oak_leaves"),
        TreeSpecies::Birch => ("minecraft:birch_log", "minecraft:birch_leaves"),
        TreeSpecies::Cherry => ("minecraft:cherry_log", "minecraft:cherry_leaves"),
    };

    // Trunk rises from base_h + 1 ..= base_h + trunk_height (trunk_height >= 4)
    for dy in 1..=tree.trunk_height {
        set(tree.x, base_h + dy, tree.z, log_id);
    }

    // Leaf canopy starts at base_h + 3 (leaving base_h + 1 and base_h + 2 open for walking!)
    let lower_y = base_h + 3;
    let mid_y = base_h + 4;
    let top_y = base_h + 5;
    let crown_y = base_h + 6;

    // Lower & mid wide canopy tiers (radius 2, beveled corners)
    for &cy in &[lower_y, mid_y] {
        for dz in -2i32..=2 {
            for dx in -2i32..=2 {
                if dx == 0 && dz == 0 {
                    continue;
                }
                if dx.abs() == 2 && dz.abs() == 2 {
                    // Cherry trees have fuller blossoming boughs
                    if tree.species != TreeSpecies::Cherry {
                        continue;
                    }
                }
                let nx = tree.x + dx;
                let nz = tree.z + dz;
                if nx.abs() <= SURVIVORS_ARENA_HALF_EXTENT && nz.abs() <= SURVIVORS_ARENA_HALF_EXTENT
                {
                    set(nx, cy, nz, leaf_id);
                }
            }
        }
    }

    // Upper canopy tier (radius 1)
    for dz in -1..=1 {
        for dx in -1..=1 {
            let nx = tree.x + dx;
            let nz = tree.z + dz;
            if nx.abs() <= SURVIVORS_ARENA_HALF_EXTENT && nz.abs() <= SURVIVORS_ARENA_HALF_EXTENT {
                set(nx, top_y, nz, leaf_id);
            }
        }
    }

    // Crown cap
    set(tree.x, crown_y, tree.z, leaf_id);
    if tree.species == TreeSpecies::Cherry {
        for &(dx, dz) in &[(-1, 0), (1, 0), (0, -1), (0, 1)] {
            let nx = tree.x + dx;
            let nz = tree.z + dz;
            if nx.abs() <= SURVIVORS_ARENA_HALF_EXTENT && nz.abs() <= SURVIVORS_ARENA_HALF_EXTENT {
                set(nx, crown_y, nz, leaf_id);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn overworld_surface_height_is_smooth_and_walkable_everywhere() {
        let half = SURVIVORS_ARENA_HALF_EXTENT;
        // Central camp r <= 11 must be completely flat at 0
        for rz in -11..=11 {
            for rx in -11..=11 {
                if ((rx * rx + rz * rz) as f32).sqrt() <= 11.0 {
                    assert_eq!(
                        overworld_surface_height(rx, rz),
                        0,
                        "central camp ({rx}, {rz}) must be flat 0"
                    );
                }
            }
        }

        // NE pond center must sit at -1 for shallow wading water
        assert_eq!(overworld_surface_height(POND_CENTER.0, POND_CENTER.1), -1);

        // Raised forest rim near |x| >= 50 || |z| >= 50 sits in 2..=3
        for &coord in &[-56, -52, 52, 56] {
            let h = overworld_surface_height(coord, 0);
            assert!(
                (2..=3).contains(&h),
                "rim at ({coord}, 0) expected 2..=3, got {h}"
            );
        }

        // Adjacent cells NEVER jump more than 1 block across the entire 113x113 arena
        for rz in -half..=half {
            for rx in -half..=half {
                let h = overworld_surface_height(rx, rz);
                assert!((-1..=3).contains(&h), "height {h} out of range at ({rx},{rz})");
                if rx < half {
                    let hx = overworld_surface_height(rx + 1, rz);
                    assert!(
                        (h - hx).abs() <= 1,
                        "step jump > 1 between ({rx},{rz})={h} and ({},{rz})={hx}",
                        rx + 1
                    );
                }
                if rz < half {
                    let hz = overworld_surface_height(rx, rz + 1);
                    assert!(
                        (h - hz).abs() <= 1,
                        "step jump > 1 between ({rx},{rz})={h} and ({rx},{})={hz}",
                        rz + 1
                    );
                }
            }
        }
    }

    #[test]
    fn overworld_quadrants_and_minimap_grid_cover_all_landmarks() {
        assert_eq!(overworld_tile_kind(0, 0), OverworldTileKind::Campfire);
        assert_eq!(overworld_tile_kind(0, 15), OverworldTileKind::DirtPath);
        assert_eq!(
            overworld_tile_kind(POND_CENTER.0, POND_CENTER.1),
            OverworldTileKind::Water
        );
        assert_eq!(
            overworld_tile_kind(POND_CENTER.0 + 11, POND_CENTER.1),
            OverworldTileKind::Sand
        );
        assert_eq!(overworld_tile_kind(24, 24), OverworldTileKind::CherryGrove);
        assert_eq!(
            overworld_tile_kind(STONE_SHRINE_CENTERS[0].0, STONE_SHRINE_CENTERS[0].1),
            OverworldTileKind::StoneShrine
        );

        let grid = overworld_minimap_grid(64);
        assert_eq!(grid.len(), 64 * 64);
        for required in [
            OverworldTileKind::Campfire,
            OverworldTileKind::DirtPath,
            OverworldTileKind::Water,
            OverworldTileKind::Sand,
            OverworldTileKind::CherryGrove,
            OverworldTileKind::StoneShrine,
            OverworldTileKind::ForestTree,
            OverworldTileKind::Grass,
        ] {
            assert!(
                grid.contains(&required),
                "minimap grid missing tile kind {required:?}"
            );
        }
    }

    #[test]
    fn build_survivors_overworld_blocks_is_100_percent_cave_free_and_has_props() {
        let origin = IVec3::new(0, 64, 0);
        let blocks = build_survivors_overworld_blocks(origin);
        assert!(
            blocks.len() > 60_000 && blocks.len() < 140_000,
            "expected clean efficient block patch count, got {}",
            blocks.len()
        );

        let map: HashMap<IVec3, &str> = blocks.iter().map(|(p, b)| (*p, b.as_str())).collect();
        assert_eq!(map.len(), blocks.len(), "no duplicate block positions");

        // Verify ZERO caves or air pockets beneath surface_y across the entire 113x113 arena
        let half = SURVIVORS_ARENA_HALF_EXTENT;
        for rz in -half..=half {
            for rx in -half..=half {
                let h = overworld_surface_height(rx, rz);
                assert_eq!(
                    map.get(&IVec3::new(origin.x + rx, origin.y - 4, origin.z + rz)),
                    Some(&"minecraft:bedrock"),
                    "missing bedrock floor at ({rx}, {rz})"
                );
                for dy in -4..=h {
                    let pos = IVec3::new(origin.x + rx, origin.y + dy, origin.z + rz);
                    let block = map.get(&pos).copied().unwrap_or("MISSING");
                    assert_ne!(
                        block, "MISSING",
                        "unfilled cave gap at ({rx}, {dy}, {rz})"
                    );
                    assert_ne!(
                        block, "minecraft:air",
                        "air pocket beneath surface at ({rx}, {dy}, {rz})"
                    );
                }
            }
        }

        // Campfire, workshop, Cherry Grove, Pond, Shrines, and 4 starter chests all present
        assert_eq!(
            map.get(&IVec3::new(0, 65, 0)),
            Some(&"minecraft:campfire[lit=true]")
        );
        assert!(blocks.iter().any(|(_, b)| b == "minecraft:cherry_log"));
        assert!(blocks.iter().any(|(_, b)| b == "minecraft:cherry_leaves"));
        assert!(blocks.iter().any(|(_, b)| b == "minecraft:pink_petals"));
        assert!(blocks.iter().any(|(_, b)| b == "minecraft:water"));
        assert!(blocks.iter().any(|(_, b)| b == "minecraft:lily_pad"));
        assert!(blocks.iter().any(|(_, b)| b == "minecraft:sugar_cane"));
        assert!(blocks.iter().any(|(_, b)| b == "minecraft:crafting_table"));
        assert!(blocks.iter().any(|(_, b)| b == "minecraft:anvil"));
        assert!(blocks.iter().any(|(_, b)| b == "minecraft:hay_block"));
        assert!(blocks.iter().any(|(_, b)| b == "minecraft:chiseled_stone_bricks"));
        let chest_count = blocks.iter().filter(|(_, b)| b == "minecraft:chest").count();
        assert_eq!(chest_count, 4, "expected 4 starter Overworld chests");
    }
}
