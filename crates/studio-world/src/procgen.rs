//! Deterministic, zero-dependency procedural Minecraft world generation.
//!
//! Includes in-crate seeded gradient noise (2D & 3D) with fractal Brownian motion (fBm),
//! six distinct [`WorldPreset`] profiles, seamless cross-chunk trees & ruins, and compact
//! paletted [`GeneratedChunk`] output in YZX order.

use crate::catalog::BlockStateSpec;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Built-in procedural terrain presets selectable in the Scenes panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(tag = "type")]
pub enum WorldPreset {
    #[default]
    PlainsMeadow,
    RollingHillsRiver,
    FloatingSkyIslands,
    DesertRuins,
    ForestClearing,
    FlatCreative,
}

impl WorldPreset {
    /// All presets in UI display order.
    pub const ALL: [WorldPreset; 6] = [
        WorldPreset::PlainsMeadow,
        WorldPreset::RollingHillsRiver,
        WorldPreset::FloatingSkyIslands,
        WorldPreset::DesertRuins,
        WorldPreset::ForestClearing,
        WorldPreset::FlatCreative,
    ];

    /// Display label for combo boxes and scene cards.
    pub fn label(self) -> &'static str {
        match self {
            WorldPreset::PlainsMeadow => "Plains Meadow",
            WorldPreset::RollingHillsRiver => "Rolling Hills & River",
            WorldPreset::FloatingSkyIslands => "Floating Sky Islands",
            WorldPreset::DesertRuins => "Desert Ruins",
            WorldPreset::ForestClearing => "Forest Clearing",
            WorldPreset::FlatCreative => "Flat Creative",
        }
    }

    /// Concise user-facing summary displayed under the preset picker.
    pub fn description(self) -> &'static str {
        match self {
            WorldPreset::PlainsMeadow => {
                "Gentle rolling meadows, wildflowers, shallow ponds, and scattered oak & birch trees."
            }
            WorldPreset::RollingHillsRiver => {
                "Undulating green hills carved by a winding sandy river valley."
            }
            WorldPreset::FloatingSkyIslands => {
                "3D-sculpted floating grass and stone islands suspended high in the sky."
            }
            WorldPreset::DesertRuins => {
                "Sun-baked sand dunes, cacti, dead bushes, oases, and weathered sandstone ruins."
            }
            WorldPreset::ForestClearing => {
                "Dense oak & birch woodland surrounding a scenic central studio clearing."
            }
            WorldPreset::FlatCreative => {
                "Clean level grass canvas over dirt, stone, and bedrock for fast staging."
            }
        }
    }
}

/// Parameters controlling procedural world generation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WorldGenParams {
    pub seed: u64,
    pub preset: WorldPreset,
    /// Radius in chunks around `(0, 0)` (total generated grid is `(2*radius + 1)^2`).
    pub radius_chunks: u8,
    /// Water / reference elevation in world Y coordinates (default `62`).
    pub sea_level: i32,
}

impl Default for WorldGenParams {
    fn default() -> Self {
        Self {
            seed: 42,
            preset: WorldPreset::PlainsMeadow,
            radius_chunks: 3,
            sea_level: 62,
        }
    }
}

/// Converts user-entered seed text into a deterministic 64-bit world seed.
///
/// Numeric strings parse directly as `i64`/`u64` (matching Minecraft's seed box);
/// arbitrary text is hashed deterministically using FNV-1a + SplitMix64 finalization.
pub fn seed_from_text(text: &str) -> u64 {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return 0;
    }
    if let Ok(v) = trimmed.parse::<u64>() {
        return v;
    }
    if let Ok(v) = trimmed.parse::<i64>() {
        return v as u64;
    }
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in trimmed.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    splitmix64(hash)
}

#[inline]
fn splitmix64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
    let mut z = x;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

#[inline]
fn fade(t: f64) -> f64 {
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

#[inline]
fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + t * (b - a)
}

/// Deterministic seeded 2D/3D gradient noise & fBm generator (in-crate, MIT, zero external deps).
#[derive(Clone, Debug)]
pub struct SeededNoise {
    seed: u64,
    salt_x: u64,
    salt_y: u64,
    salt_z: u64,
}

impl SeededNoise {
    pub fn new(seed: u64) -> Self {
        let s0 = splitmix64(seed);
        let s1 = splitmix64(s0);
        let s2 = splitmix64(s1);
        let s3 = splitmix64(s2);
        Self {
            seed: s0,
            salt_x: s1 | 1,
            salt_y: s2 | 1,
            salt_z: s3 | 1,
        }
    }

    /// Fast deterministic hash for an integer 2D lattice coordinate with an arbitrary salt.
    #[inline]
    pub fn cell_hash(&self, x: i32, z: i32, salt: u64) -> u64 {
        let mut h = self.seed ^ salt;
        h ^= (x as i64 as u64).wrapping_mul(self.salt_x);
        h ^= (z as i64 as u64).wrapping_mul(self.salt_z);
        splitmix64(h)
    }

    /// Fast deterministic hash for an integer 3D lattice coordinate with an arbitrary salt.
    #[inline]
    pub fn cell_hash3(&self, x: i32, y: i32, z: i32, salt: u64) -> u64 {
        let mut h = self.seed ^ salt;
        h ^= (x as i64 as u64).wrapping_mul(self.salt_x);
        h ^= (y as i64 as u64).wrapping_mul(self.salt_y);
        h ^= (z as i64 as u64).wrapping_mul(self.salt_z);
        splitmix64(h)
    }

    /// Returns a deterministic pseudo-random `f64` in `[0.0, 1.0)`.
    #[inline]
    pub fn unit_hash2(&self, x: i32, z: i32, salt: u64) -> f64 {
        let bits = self.cell_hash(x, z, salt) >> 11;
        (bits as f64) * (1.0 / ((1u64 << 53) as f64))
    }

    /// Returns a deterministic pseudo-random `f64` in `[0.0, 1.0)` for a 3D cell.
    #[inline]
    pub fn unit_hash3(&self, x: i32, y: i32, z: i32, salt: u64) -> f64 {
        let bits = self.cell_hash3(x, y, z, salt) >> 11;
        (bits as f64) * (1.0 / ((1u64 << 53) as f64))
    }

    #[inline]
    fn grad2(&self, ix: i32, iz: i32, dx: f64, dz: f64) -> f64 {
        // 8 evenly distributed unit-ish 2D gradients
        match self.cell_hash(ix, iz, 0x2d2d_2d2d) & 7 {
            0 => dx + dz,
            1 => -dx + dz,
            2 => dx - dz,
            3 => -dx - dz,
            4 => dx * std::f64::consts::SQRT_2,
            5 => -dx * std::f64::consts::SQRT_2,
            6 => dz * std::f64::consts::SQRT_2,
            _ => -dz * std::f64::consts::SQRT_2,
        }
    }

    #[inline]
    fn grad3(&self, ix: i32, iy: i32, iz: i32, dx: f64, dy: f64, dz: f64) -> f64 {
        // Classic Ken Perlin 12-edge gradient set
        match self.cell_hash3(ix, iy, iz, 0x3d3d_3d3d) & 15 {
            0 | 12 => dx + dy,
            1 | 13 => -dx + dy,
            2 => dx - dy,
            3 => -dx - dy,
            4 => dx + dz,
            5 => -dx + dz,
            6 => dx - dz,
            7 => -dx - dz,
            8 => dy + dz,
            9 => -dy + dz,
            10 => dy - dz,
            11 => -dy - dz,
            14 => -dy + dx,
            _ => -dy - dz,
        }
    }

    /// Smooth 2D gradient noise in approximately `[-1.0, 1.0]`.
    pub fn noise2(&self, x: f64, z: f64) -> f64 {
        let ix = x.floor() as i32;
        let iz = z.floor() as i32;
        let fx = x - f64::from(ix);
        let fz = z - f64::from(iz);
        let u = fade(fx);
        let v = fade(fz);

        let n00 = self.grad2(ix, iz, fx, fz);
        let n10 = self.grad2(ix + 1, iz, fx - 1.0, fz);
        let n01 = self.grad2(ix, iz + 1, fx, fz - 1.0);
        let n11 = self.grad2(ix + 1, iz + 1, fx - 1.0, fz - 1.0);

        let nx0 = lerp(n00, n10, u);
        let nx1 = lerp(n01, n11, u);
        (lerp(nx0, nx1, v) * std::f64::consts::FRAC_1_SQRT_2).clamp(-1.0, 1.0)
    }

    /// Smooth 3D gradient noise in approximately `[-1.0, 1.0]`.
    pub fn noise3(&self, x: f64, y: f64, z: f64) -> f64 {
        let ix = x.floor() as i32;
        let iy = y.floor() as i32;
        let iz = z.floor() as i32;
        let fx = x - f64::from(ix);
        let fy = y - f64::from(iy);
        let fz = z - f64::from(iz);
        let u = fade(fx);
        let v = fade(fy);
        let w = fade(fz);

        let n000 = self.grad3(ix, iy, iz, fx, fy, fz);
        let n100 = self.grad3(ix + 1, iy, iz, fx - 1.0, fy, fz);
        let n010 = self.grad3(ix, iy + 1, iz, fx, fy - 1.0, fz);
        let n110 = self.grad3(ix + 1, iy + 1, iz, fx - 1.0, fy - 1.0, fz);
        let n001 = self.grad3(ix, iy, iz + 1, fx, fy, fz - 1.0);
        let n101 = self.grad3(ix + 1, iy, iz + 1, fx - 1.0, fy, fz - 1.0);
        let n011 = self.grad3(ix, iy + 1, iz + 1, fx, fy - 1.0, fz - 1.0);
        let n111 = self.grad3(ix + 1, iy + 1, iz + 1, fx - 1.0, fy - 1.0, fz - 1.0);

        let x00 = lerp(n000, n100, u);
        let x10 = lerp(n010, n110, u);
        let x01 = lerp(n001, n101, u);
        let x11 = lerp(n011, n111, u);

        let y0 = lerp(x00, x10, v);
        let y1 = lerp(x01, x11, v);
        lerp(y0, y1, w).clamp(-1.0, 1.0)
    }

    /// 2D fractal Brownian motion normalized to approximately `[-1.0, 1.0]`.
    pub fn fbm2(&self, x: f64, z: f64, octaves: u32, lacunarity: f64, persistence: f64) -> f64 {
        let mut amp = 1.0;
        let mut freq = 1.0;
        let mut sum = 0.0;
        let mut norm = 0.0;
        for o in 0..octaves {
            let offset = f64::from(o) * 19.37;
            sum += self.noise2(x * freq + offset, z * freq - offset * 0.73) * amp;
            norm += amp;
            amp *= persistence;
            freq *= lacunarity;
        }
        if norm > 0.0 { sum / norm } else { 0.0 }
    }

    /// 3D fractal Brownian motion normalized to approximately `[-1.0, 1.0]`.
    pub fn fbm3(
        &self,
        x: f64,
        y: f64,
        z: f64,
        octaves: u32,
        lacunarity: f64,
        persistence: f64,
    ) -> f64 {
        let mut amp = 1.0;
        let mut freq = 1.0;
        let mut sum = 0.0;
        let mut norm = 0.0;
        for o in 0..octaves {
            let offset = f64::from(o) * 17.13;
            sum += self.noise3(
                x * freq + offset,
                y * freq + offset * 0.5,
                z * freq - offset * 0.81,
            ) * amp;
            norm += amp;
            amp *= persistence;
            freq *= lacunarity;
        }
        if norm > 0.0 { sum / norm } else { 0.0 }
    }
}

/// Per-column terrain shape and surface decoration parameters.
///
/// Adding a new [`WorldPreset`] only requires adding a matching arm to [`column_profile`].
#[derive(Clone, Copy, Debug)]
pub struct ColumnProfile {
    pub surface_y: i32,
    pub top_block: &'static str,
    pub filler_block: &'static str,
    pub filler_depth: i32,
    pub tree_chance: f64,
    pub birch_ratio: f64,
    pub grass_chance: f64,
    pub flower_chance: f64,
    pub is_desert: bool,
}

/// Evaluates the deterministic terrain column profile at world coordinates `(wx, wz)`.
pub fn column_profile(
    params: &WorldGenParams,
    noise: &SeededNoise,
    wx: i32,
    wz: i32,
) -> ColumnProfile {
    let x = f64::from(wx);
    let z = f64::from(wz);
    let sea = params.sea_level;

    match params.preset {
        WorldPreset::PlainsMeadow => {
            let hills = noise.fbm2(x * 0.014, z * 0.014, 4, 2.0, 0.5);
            let detail = noise.noise2(x * 0.055, z * 0.055) * 1.5;
            let pond = noise.fbm2(x * 0.02 + 100.0, z * 0.02 - 50.0, 2, 2.0, 0.5);
            let mut h = f64::from(sea) + 4.0 + hills * 9.0 + detail;
            if pond < -0.35 {
                h -= (-0.35 - pond) * 18.0;
            }
            ColumnProfile {
                surface_y: h.round() as i32,
                top_block: "minecraft:grass_block",
                filler_block: "minecraft:dirt",
                filler_depth: 3,
                tree_chance: 0.14,
                birch_ratio: 0.35,
                grass_chance: 0.18,
                flower_chance: 0.06,
                is_desert: false,
            }
        }
        WorldPreset::RollingHillsRiver => {
            let macro_h = noise.fbm2(x * 0.011, z * 0.011, 4, 2.05, 0.52);
            let detail = noise.noise2(x * 0.045, z * 0.045) * 2.0;
            // Winding river channel via ridged noise
            let river_n = noise.fbm2(x * 0.0085 + 31.7, z * 0.0085 - 19.3, 3, 2.0, 0.45);
            let river_dist = river_n.abs();
            let base = f64::from(sea) + 6.0 + macro_h * 22.0 + detail;
            let h = if river_dist < 0.16 {
                let t = river_dist / 0.16;
                let smooth = t * t * (3.0 - 2.0 * t);
                let riverbed = f64::from(sea) - 5.0 + noise.noise2(x * 0.08, z * 0.08) * 1.2;
                lerp(riverbed, base, smooth)
            } else {
                base
            };
            ColumnProfile {
                surface_y: h.round() as i32,
                top_block: "minecraft:grass_block",
                filler_block: "minecraft:dirt",
                filler_depth: 4,
                tree_chance: 0.24,
                birch_ratio: 0.30,
                grass_chance: 0.16,
                flower_chance: 0.04,
                is_desert: false,
            }
        }
        WorldPreset::FloatingSkyIslands => ColumnProfile {
            surface_y: sea + 8,
            top_block: "minecraft:grass_block",
            filler_block: "minecraft:dirt",
            filler_depth: 2,
            tree_chance: 0.22,
            birch_ratio: 0.40,
            grass_chance: 0.15,
            flower_chance: 0.05,
            is_desert: false,
        },
        WorldPreset::DesertRuins => {
            let dunes = noise.fbm2(x * 0.018, z * 0.018, 3, 2.0, 0.48);
            let ripples = noise.noise2(x * 0.065 + z * 0.02, z * 0.065) * 1.6;
            let oasis = noise.fbm2(x * 0.016 - 41.0, z * 0.016 + 77.0, 2, 2.0, 0.5);
            let mut h = f64::from(sea) + 5.0 + dunes * 11.0 + ripples;
            if oasis < -0.46 {
                h -= (-0.46 - oasis) * 26.0;
            }
            ColumnProfile {
                surface_y: h.round() as i32,
                top_block: "minecraft:sand",
                filler_block: "minecraft:sandstone",
                filler_depth: 4,
                tree_chance: 0.0,
                birch_ratio: 0.0,
                grass_chance: 0.0,
                flower_chance: 0.0,
                is_desert: true,
            }
        }
        WorldPreset::ForestClearing => {
            let dist_sq = x * x + z * z;
            let clearing_factor = ((dist_sq.sqrt() - 10.0) / 10.0).clamp(0.0, 1.0);
            let hills = noise.fbm2(x * 0.016, z * 0.016, 4, 2.0, 0.5);
            let h = f64::from(sea) + 4.0 + (hills * 12.0) * (0.25 + 0.75 * clearing_factor);
            ColumnProfile {
                surface_y: h.round() as i32,
                top_block: "minecraft:grass_block",
                filler_block: "minecraft:dirt",
                filler_depth: 3,
                tree_chance: 0.65 * clearing_factor,
                birch_ratio: 0.45,
                grass_chance: 0.22,
                flower_chance: if clearing_factor < 0.5 { 0.08 } else { 0.03 },
                is_desert: false,
            }
        }
        WorldPreset::FlatCreative => ColumnProfile {
            surface_y: sea,
            top_block: "minecraft:grass_block",
            filler_block: "minecraft:dirt",
            filler_depth: 3,
            tree_chance: 0.0,
            birch_ratio: 0.0,
            grass_chance: 0.0,
            flower_chance: 0.0,
            is_desert: false,
        },
    }
}

/// Renderer-agnostic procedural chunk output.
///
/// ## Block Index Order (YZX)
/// `blocks` has length `16 * 16 * (height as usize)`.
/// For chunk-local coordinates `lx in 0..16`, `lz in 0..16`, and world height `wy in min_y..(min_y + height)`:
/// ```text
/// index = ((wy - min_y) as usize) * 256 + (lz as usize) * 16 + (lx as usize)
/// ```
/// Palette index `0` is always `minecraft:air`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GeneratedChunk {
    pub cx: i32,
    pub cz: i32,
    pub min_y: i32,
    pub height: i32,
    pub palette: Vec<BlockStateSpec>,
    pub blocks: Vec<u16>,
}

impl GeneratedChunk {
    /// Computes the flat YZX index for `(lx, wy, lz)` if inside this chunk's bounds.
    #[inline]
    pub fn block_index(&self, lx: usize, wy: i32, lz: usize) -> Option<usize> {
        if lx >= 16 || lz >= 16 || wy < self.min_y || wy >= self.min_y + self.height {
            return None;
        }
        let ly = (wy - self.min_y) as usize;
        Some(ly * 256 + lz * 16 + lx)
    }

    /// Reads the palette index at `(lx, wy, lz)`.
    #[inline]
    pub fn get_palette_id(&self, lx: usize, wy: i32, lz: usize) -> Option<u16> {
        self.block_index(lx, wy, lz).map(|idx| self.blocks[idx])
    }

    /// Reads the [`BlockStateSpec`] at `(lx, wy, lz)`.
    #[inline]
    pub fn get(&self, lx: usize, wy: i32, lz: usize) -> Option<&BlockStateSpec> {
        let pid = self.get_palette_id(lx, wy, lz)?;
        self.palette.get(pid as usize)
    }

    /// Sets the palette index at `(lx, wy, lz)` if in bounds.
    #[inline]
    pub fn set_palette_id(&mut self, lx: usize, wy: i32, lz: usize, id: u16) {
        if let Some(idx) = self.block_index(lx, wy, lz) {
            self.blocks[idx] = id;
        }
    }

    /// Returns the highest world Y coordinate in column `(lx, lz)` holding a non-air block.
    pub fn surface_height(&self, lx: usize, lz: usize) -> Option<i32> {
        if lx >= 16 || lz >= 16 {
            return None;
        }
        for wy in (self.min_y..(self.min_y + self.height)).rev() {
            let idx = ((wy - self.min_y) as usize) * 256 + lz * 16 + lx;
            if self.blocks[idx] != 0 {
                return Some(wy);
            }
        }
        None
    }
}

struct PaletteBuilder {
    palette: Vec<BlockStateSpec>,
    lookup: HashMap<String, u16>,
}

impl PaletteBuilder {
    fn new() -> Self {
        let mut pb = Self {
            palette: Vec::with_capacity(32),
            lookup: HashMap::with_capacity(32),
        };
        pb.intern(BlockStateSpec::new("minecraft:air"));
        pb
    }

    fn intern(&mut self, spec: BlockStateSpec) -> u16 {
        let key = spec.to_state_string();
        if let Some(&id) = self.lookup.get(&key) {
            return id;
        }
        let id = self.palette.len() as u16;
        self.palette.push(spec);
        self.lookup.insert(key, id);
        id
    }

    fn id(&mut self, block: &str) -> u16 {
        self.intern(BlockStateSpec::new(block))
    }
}

/// Generates a single deterministic `16 × height × 16` chunk at chunk coordinates `(cx, cz)`.
///
/// Trees and desert ruins are evaluated over a world-space margin around the chunk so
/// structures that straddle chunk borders are never sliced or clipped.
pub fn generate_chunk(params: &WorldGenParams, cx: i32, cz: i32) -> GeneratedChunk {
    let min_y = 0i32;
    let height = if params.sea_level > 88 {
        ((params.sea_level + 64).min(256) + 15) & !15
    } else {
        128
    };

    let noise = SeededNoise::new(params.seed);
    let mut pb = PaletteBuilder::new();
    let air = 0u16;
    let bedrock = pb.id("minecraft:bedrock");
    let deepslate = pb.id("minecraft:deepslate");
    let stone = pb.id("minecraft:stone");
    let dirt = pb.id("minecraft:dirt");
    let grass_block = pb.id("minecraft:grass_block");
    let sand = pb.id("minecraft:sand");
    let sandstone = pb.id("minecraft:sandstone");
    let gravel = pb.id("minecraft:gravel");
    let water = pb.intern(BlockStateSpec::new("minecraft:water").with_prop("level", "0"));

    // Ores
    let coal_ore = pb.id("minecraft:coal_ore");
    let iron_ore = pb.id("minecraft:iron_ore");
    let copper_ore = pb.id("minecraft:copper_ore");
    let gold_ore = pb.id("minecraft:gold_ore");
    let lapis_ore = pb.id("minecraft:lapis_ore");
    let ds_iron_ore = pb.id("minecraft:deepslate_iron_ore");
    let ds_gold_ore = pb.id("minecraft:deepslate_gold_ore");
    let ds_diamond_ore = pb.id("minecraft:deepslate_diamond_ore");
    let ds_redstone_ore = pb.id("minecraft:deepslate_redstone_ore");

    let mut chunk = GeneratedChunk {
        cx,
        cz,
        min_y,
        height,
        palette: Vec::new(),
        blocks: vec![air; 16 * 16 * height as usize],
    };

    let base_wx = cx * 16;
    let base_wz = cz * 16;
    let max_y = min_y + height - 1;

    if params.preset == WorldPreset::FloatingSkyIslands {
        generate_floating_islands_chunk(
            params,
            &noise,
            &mut chunk,
            &mut pb,
            stone,
            dirt,
            grass_block,
            water,
        );
        chunk.palette = pb.palette;
        return chunk;
    }

    // Track surface heights for decoration pass
    let mut surfaces = [0i32; 256];
    let mut is_grass_top = [false; 256];
    let mut profiles = [ColumnProfile {
        surface_y: params.sea_level,
        top_block: "minecraft:grass_block",
        filler_block: "minecraft:dirt",
        filler_depth: 3,
        tree_chance: 0.0,
        birch_ratio: 0.0,
        grass_chance: 0.0,
        flower_chance: 0.0,
        is_desert: false,
    }; 256];

    for lz in 0..16usize {
        for lx in 0..16usize {
            let wx = base_wx + lx as i32;
            let wz = base_wz + lz as i32;
            let prof = column_profile(params, &noise, wx, wz);
            let surf = prof.surface_y.clamp(min_y + 4, max_y - 12);
            let col_idx = lz * 16 + lx;
            surfaces[col_idx] = surf;
            profiles[col_idx] = prof;

            let deepslate_top = 22 + ((noise.cell_hash(wx, wz, 0xD5) & 3) as i32);
            let bedrock_top = 1 + ((noise.cell_hash(wx, wz, 0xBED) % 2) as i32);

            if params.preset == WorldPreset::FlatCreative {
                chunk.set_palette_id(lx, 0, lz, bedrock);
                let dirt_start = (surf - prof.filler_depth).max(1);
                for wy in 1..dirt_start {
                    chunk.set_palette_id(lx, wy, lz, stone);
                }
                for wy in dirt_start..surf {
                    chunk.set_palette_id(lx, wy, lz, dirt);
                }
                chunk.set_palette_id(lx, surf, lz, grass_block);
                is_grass_top[col_idx] = true;
                continue;
            }

            let underwater = surf < params.sea_level;
            let shoreline = surf <= params.sea_level + 1;

            let filler_id = if prof.is_desert {
                sandstone
            } else if shoreline {
                sand
            } else {
                dirt
            };
            let top_id = if prof.is_desert {
                sand
            } else if underwater {
                if noise.unit_hash2(wx, wz, 0x9A7E) < 0.25 {
                    gravel
                } else {
                    sand
                }
            } else if shoreline {
                sand
            } else {
                grass_block
            };
            is_grass_top[col_idx] = top_id == grass_block;

            let filler_bottom = (surf - prof.filler_depth).max(bedrock_top + 1);

            for wy in min_y..=surf {
                let block_id = if wy == min_y || wy <= bedrock_top {
                    bedrock
                } else if wy == surf {
                    top_id
                } else if wy >= filler_bottom {
                    if prof.is_desert && wy >= surf - 1 {
                        sand
                    } else {
                        filler_id
                    }
                } else if wy <= deepslate_top {
                    // Deepslate strata + deep ores
                    pick_deep_ore(
                        &noise,
                        wx,
                        wy,
                        wz,
                        deepslate,
                        ds_diamond_ore,
                        ds_redstone_ore,
                        ds_gold_ore,
                        ds_iron_ore,
                    )
                } else {
                    // Stone strata + mid/upper ores
                    pick_stone_ore(
                        &noise, wx, wy, wz, stone, coal_ore, copper_ore, iron_ore, gold_ore,
                        lapis_ore,
                    )
                };
                chunk.set_palette_id(lx, wy, lz, block_id);
            }

            // Fill water up to sea_level
            if surf < params.sea_level {
                let water_top = params.sea_level.min(max_y);
                for wy in (surf + 1)..=water_top {
                    chunk.set_palette_id(lx, wy, lz, water);
                }
            }
        }
    }

    if params.preset == WorldPreset::FlatCreative {
        chunk.palette = pb.palette;
        return chunk;
    }

    // Surface flora (short grass, flowers, ferns, desert cactus & dead bush)
    let short_grass = pb.id("minecraft:short_grass");
    let fern = pb.id("minecraft:fern");
    let poppy = pb.id("minecraft:poppy");
    let dandelion = pb.id("minecraft:dandelion");
    let cornflower = pb.id("minecraft:cornflower");
    let oxeye_daisy = pb.id("minecraft:oxeye_daisy");
    let azure_bluet = pb.id("minecraft:azure_bluet");
    let cactus = pb.intern(BlockStateSpec::new("minecraft:cactus").with_prop("age", "0"));
    let dead_bush = pb.id("minecraft:dead_bush");

    for lz in 0..16usize {
        for lx in 0..16usize {
            let col_idx = lz * 16 + lx;
            let surf = surfaces[col_idx];
            let prof = profiles[col_idx];
            let wx = base_wx + lx as i32;
            let wz = base_wz + lz as i32;
            if surf + 1 >= max_y || surf <= params.sea_level {
                continue;
            }

            if prof.is_desert {
                let r = noise.unit_hash2(wx, wz, 0x00DE_5E01);
                if r < 0.010 {
                    // Place cactus only if neighbors don't also spawn a cactus (avoids illegal adjacent cacti)
                    let clear = [(1, 0), (-1, 0), (0, 1), (0, -1)]
                        .iter()
                        .all(|&(dx, dz)| noise.unit_hash2(wx + dx, wz + dz, 0x00DE_5E01) >= 0.010);
                    if clear {
                        let h = 1 + ((noise.cell_hash(wx, wz, 0xCAC7) % 3) as i32);
                        for dy in 1..=h {
                            if surf + dy < max_y {
                                chunk.set_palette_id(lx, surf + dy, lz, cactus);
                            }
                        }
                    }
                } else if r < 0.022 {
                    chunk.set_palette_id(lx, surf + 1, lz, dead_bush);
                }
            } else if is_grass_top[col_idx] {
                let r = noise.unit_hash2(wx, wz, 0x00F1_0801);
                if r < prof.flower_chance {
                    let flower = match noise.cell_hash(wx, wz, 0x00F1_0802) % 5 {
                        0 => poppy,
                        1 => dandelion,
                        2 => cornflower,
                        3 => oxeye_daisy,
                        _ => azure_bluet,
                    };
                    chunk.set_palette_id(lx, surf + 1, lz, flower);
                } else if r < prof.flower_chance + prof.grass_chance {
                    let tuft = if params.preset == WorldPreset::ForestClearing
                        && (noise.cell_hash(wx, wz, 0xFE84) & 3) == 0
                    {
                        fern
                    } else {
                        short_grass
                    };
                    chunk.set_palette_id(lx, surf + 1, lz, tuft);
                }
            }
        }
    }

    // Cross-chunk seamless trees (evaluated in 5x5 macro-cells covering a 3-block margin)
    let oak_log = pb.intern(BlockStateSpec::new("minecraft:oak_log").with_prop("axis", "y"));
    let birch_log = pb.intern(BlockStateSpec::new("minecraft:birch_log").with_prop("axis", "y"));
    let oak_leaves = pb.intern(
        BlockStateSpec::new("minecraft:oak_leaves")
            .with_prop("distance", "1")
            .with_prop("persistent", "true")
            .with_prop("waterlogged", "false"),
    );
    let birch_leaves = pb.intern(
        BlockStateSpec::new("minecraft:birch_leaves")
            .with_prop("distance", "1")
            .with_prop("persistent", "true")
            .with_prop("waterlogged", "false"),
    );

    if params.preset != WorldPreset::DesertRuins {
        place_border_safe_trees(
            params,
            &noise,
            &mut chunk,
            oak_log,
            oak_leaves,
            birch_log,
            birch_leaves,
            &[air, short_grass, fern, poppy, dandelion, cornflower, oxeye_daisy, azure_bluet],
        );
    } else {
        // Desert sandstone ruins evaluated with chunk-margin overlap so ruins never slice across borders
        let cut_sandstone = pb.id("minecraft:cut_sandstone");
        let chiseled_sandstone = pb.id("minecraft:chiseled_sandstone");
        let sandstone_slab = pb.intern(
            BlockStateSpec::new("minecraft:sandstone_slab")
                .with_prop("type", "bottom")
                .with_prop("waterlogged", "false"),
        );
        let lantern = pb.intern(
            BlockStateSpec::new("minecraft:lantern")
                .with_prop("hanging", "false")
                .with_prop("waterlogged", "false"),
        );
        place_desert_ruins(
            params,
            &noise,
            &mut chunk,
            sandstone,
            cut_sandstone,
            chiseled_sandstone,
            sandstone_slab,
            lantern,
        );
    }

    chunk.palette = pb.palette;
    chunk
}

#[allow(clippy::too_many_arguments)]
#[inline]
fn pick_deep_ore(
    noise: &SeededNoise,
    wx: i32,
    wy: i32,
    wz: i32,
    deepslate: u16,
    diamond: u16,
    redstone: u16,
    gold: u16,
    iron: u16,
) -> u16 {
    // Cluster ores slightly by quantizing coordinates into 2x2x2 vein blobs plus per-block scatter
    let vx = wx >> 1;
    let vy = wy >> 1;
    let vz = wz >> 1;
    let r = noise.unit_hash3(vx, vy, vz, 0x08E_D33);
    if r > 0.045 {
        return deepslate;
    }
    if noise.unit_hash3(wx, wy, wz, 0x08E_5CA) > 0.65 {
        return deepslate;
    }
    if wy <= 14 && r < 0.008 {
        diamond
    } else if wy <= 16 && r < 0.018 {
        redstone
    } else if wy <= 22 && r < 0.028 {
        gold
    } else {
        iron
    }
}

#[allow(clippy::too_many_arguments)]
#[inline]
fn pick_stone_ore(
    noise: &SeededNoise,
    wx: i32,
    wy: i32,
    wz: i32,
    stone: u16,
    coal: u16,
    copper: u16,
    iron: u16,
    gold: u16,
    lapis: u16,
) -> u16 {
    let vx = wx >> 1;
    let vy = wy >> 1;
    let vz = wz >> 1;
    let r = noise.unit_hash3(vx, vy, vz, 0x08E_570);
    if r > 0.055 {
        return stone;
    }
    if noise.unit_hash3(wx, wy, wz, 0x08E_5CB) > 0.62 {
        return stone;
    }
    if wy <= 32 && r < 0.008 {
        gold
    } else if wy <= 34 && r < 0.014 {
        lapis
    } else if wy <= 56 && r < 0.030 {
        iron
    } else if wy <= 64 && r < 0.042 {
        copper
    } else {
        coal
    }
}

/// Places deterministic oak & birch trees using a 5x5 world-space cell grid evaluated
/// with a 3-block margin around the chunk so no tree canopy is ever cut at a chunk edge.
#[allow(clippy::too_many_arguments)]
fn place_border_safe_trees(
    params: &WorldGenParams,
    noise: &SeededNoise,
    chunk: &mut GeneratedChunk,
    oak_log: u16,
    oak_leaves: u16,
    birch_log: u16,
    birch_leaves: u16,
    replaceable: &[u16],
) {
    const CELL: i32 = 5;
    const MARGIN: i32 = 3;

    let min_wx = chunk.cx * 16;
    let max_wx = min_wx + 15;
    let min_wz = chunk.cz * 16;
    let max_wz = min_wz + 15;

    let cell_x0 = (min_wx - MARGIN).div_euclid(CELL);
    let cell_x1 = (max_wx + MARGIN).div_euclid(CELL);
    let cell_z0 = (min_wz - MARGIN).div_euclid(CELL);
    let cell_z1 = (max_wz + MARGIN).div_euclid(CELL);

    let max_y = chunk.min_y + chunk.height - 1;

    for gx in cell_x0..=cell_x1 {
        for gz in cell_z0..=cell_z1 {
            let h = noise.cell_hash(gx, gz, 0x78EE_C311);
            let ox = (h % (CELL as u64)) as i32;
            let oz = ((h >> 8) % (CELL as u64)) as i32;
            let tx = gx * CELL + ox;
            let tz = gz * CELL + oz;

            // Skip trees whose canopy cannot overlap this chunk
            if tx + 2 < min_wx || tx - 2 > max_wx || tz + 2 < min_wz || tz - 2 > max_wz {
                continue;
            }

            let prof = column_profile(params, noise, tx, tz);
            if prof.tree_chance <= 0.0 || prof.top_block != "minecraft:grass_block" {
                continue;
            }
            let surf = prof.surface_y.clamp(chunk.min_y + 4, max_y - 12);
            if surf <= params.sea_level + 1 {
                continue;
            }
            if noise.unit_hash2(tx, tz, 0x78EE_5A01) >= prof.tree_chance {
                continue;
            }

            let is_birch = noise.unit_hash2(tx, tz, 0x78EE_B18C) < prof.birch_ratio;
            let (log_id, leaf_id) = if is_birch {
                (birch_log, birch_leaves)
            } else {
                (oak_log, oak_leaves)
            };
            let trunk_h = 4 + ((noise.cell_hash(tx, tz, 0x78EE_4E16) % 3) as i32); // 4..=6
            stamp_tree(
                chunk,
                tx,
                surf + 1,
                tz,
                trunk_h,
                log_id,
                leaf_id,
                replaceable,
            );
        }
    }
}

/// Stamps a classic Minecraft tree trunk and layered canopy clipped cleanly to `chunk`.
#[allow(clippy::too_many_arguments)]
fn stamp_tree(
    chunk: &mut GeneratedChunk,
    tx: i32,
    base_y: i32,
    tz: i32,
    trunk_h: i32,
    log_id: u16,
    leaf_id: u16,
    replaceable: &[u16],
) {
    let min_wx = chunk.cx * 16;
    let min_wz = chunk.cz * 16;
    let max_y = chunk.min_y + chunk.height - 1;

    let mut try_set_leaf = |bx: i32, by: i32, bz: i32| {
        if by < chunk.min_y || by > max_y {
            return;
        }
        let lx = bx - min_wx;
        let lz = bz - min_wz;
        if !(0..16).contains(&lx) || !(0..16).contains(&lz) {
            return;
        }
        let existing = chunk
            .get_palette_id(lx as usize, by, lz as usize)
            .unwrap_or(0);
        if replaceable.contains(&existing) {
            chunk.set_palette_id(lx as usize, by, lz as usize, leaf_id);
        }
    };

    // Lower canopy layers (radius 2)
    for dy in (trunk_h - 2)..=(trunk_h - 1) {
        let by = base_y + dy;
        for dx in -2i32..=2 {
            for dz in -2i32..=2 {
                if dx == 0 && dz == 0 {
                    continue;
                }
                // Trim corners on upper-mid layer for organic Minecraft oak silhouette
                if dx.abs() == 2 && dz.abs() == 2 && dy == trunk_h - 1 {
                    continue;
                }
                try_set_leaf(tx + dx, by, tz + dz);
            }
        }
    }

    // Upper canopy layer (radius 1)
    let top_y = base_y + trunk_h;
    for dx in -1i32..=1 {
        for dz in -1i32..=1 {
            try_set_leaf(tx + dx, top_y, tz + dz);
        }
    }
    // Crown cross
    for &(dx, dz) in &[(0, 0), (1, 0), (-1, 0), (0, 1), (0, -1)] {
        try_set_leaf(tx + dx, top_y + 1, tz + dz);
    }

    // Trunk (placed last so logs always override canopy center)
    let lx = tx - min_wx;
    let lz = tz - min_wz;
    if (0..16).contains(&lx) && (0..16).contains(&lz) {
        for dy in 0..trunk_h {
            let by = base_y + dy;
            if by >= chunk.min_y && by <= max_y {
                chunk.set_palette_id(lx as usize, by, lz as usize, log_id);
            }
        }
    }
}

/// Evaluates small weathered sandstone ruins on a 28x28 world-space cell grid with margin
/// so ruins spanning chunk borders stay completely intact.
#[allow(clippy::too_many_arguments)]
fn place_desert_ruins(
    params: &WorldGenParams,
    noise: &SeededNoise,
    chunk: &mut GeneratedChunk,
    sandstone: u16,
    cut_sandstone: u16,
    chiseled_sandstone: u16,
    sandstone_slab: u16,
    lantern: u16,
) {
    const CELL: i32 = 28;
    const MARGIN: i32 = 6;
    let min_wx = chunk.cx * 16;
    let max_wx = min_wx + 15;
    let min_wz = chunk.cz * 16;
    let max_wz = min_wz + 15;
    let max_y = chunk.min_y + chunk.height - 1;

    let gx0 = (min_wx - MARGIN).div_euclid(CELL);
    let gx1 = (max_wx + MARGIN).div_euclid(CELL);
    let gz0 = (min_wz - MARGIN).div_euclid(CELL);
    let gz1 = (max_wz + MARGIN).div_euclid(CELL);

    for gx in gx0..=gx1 {
        for gz in gz0..=gz1 {
            if noise.unit_hash2(gx, gz, 0x801A_0001) > 0.42 {
                continue;
            }
            let h = noise.cell_hash(gx, gz, 0x801A_0002);
            let rx = gx * CELL + 6 + ((h % 16) as i32);
            let rz = gz * CELL + 6 + (((h >> 8) % 16) as i32);
            if rx + 4 < min_wx || rx - 4 > max_wx || rz + 4 < min_wz || rz - 4 > max_wz {
                continue;
            }
            let prof = column_profile(params, noise, rx, rz);
            let base_y = prof.surface_y.clamp(chunk.min_y + 4, max_y - 12);
            if base_y <= params.sea_level + 1 {
                continue;
            }

            let mut put = |bx: i32, by: i32, bz: i32, id: u16| {
                let lx = bx - min_wx;
                let lz = bz - min_wz;
                if (0..16).contains(&lx)
                    && (0..16).contains(&lz)
                    && by >= chunk.min_y
                    && by <= max_y
                {
                    chunk.set_palette_id(lx as usize, by, lz as usize, id);
                }
            };

            // 5x5 weathered temple floor + corner pillars + broken arch
            for dx in -2i32..=2 {
                for dz in -2i32..=2 {
                    // Foundation down 2 blocks into dunes
                    put(rx + dx, base_y - 1, rz + dz, sandstone);
                    let floor_block = if (dx + dz).rem_euclid(2) == 0 {
                        cut_sandstone
                    } else {
                        sandstone
                    };
                    put(rx + dx, base_y, rz + dz, floor_block);
                }
            }
            // Four weathered pillars with varying deterministic heights
            for (pi, &(px, pz)) in [(-2, -2), (2, -2), (-2, 2), (2, 2)].iter().enumerate() {
                let pillar_h = 2 + (((h >> (16 + pi * 3)) % 3) as i32);
                for dy in 1..=pillar_h {
                    let b = if dy == pillar_h {
                        chiseled_sandstone
                    } else {
                        cut_sandstone
                    };
                    put(rx + px, base_y + dy, rz + pz, b);
                }
                if pi == 0 {
                    put(rx + px, base_y + pillar_h + 1, rz + pz, lantern);
                }
            }
            // Broken lintel along north edge
            for dx in -1i32..=1 {
                put(rx + dx, base_y + 3, rz - 2, sandstone_slab);
            }
            // Center chiseled pedestal
            put(rx, base_y + 1, rz, chiseled_sandstone);
        }
    }
}

/// Evaluates the 4x4x4 trilinearly-interpolated floating island density so border-safe
/// tree roots always match the exact voxel surface generated by the coarse density grid.
fn sampled_sky_island_density(
    params: &WorldGenParams,
    noise: &SeededNoise,
    min_band_y: i32,
    wx: i32,
    wy: i32,
    wz: i32,
) -> f64 {
    let gx0 = wx.div_euclid(4) * 4;
    let gz0 = wz.div_euclid(4) * 4;
    let ly_off = wy - min_band_y;
    let gy0 = min_band_y + ly_off.div_euclid(4) * 4;

    let tx = f64::from(wx - gx0) * 0.25;
    let ty = f64::from(wy - gy0) * 0.25;
    let tz = f64::from(wz - gz0) * 0.25;

    let d = |dx: i32, dy: i32, dz: i32| {
        sky_island_density(
            params,
            noise,
            f64::from(gx0 + dx),
            f64::from(gy0 + dy),
            f64::from(gz0 + dz),
        )
    };

    let x00 = lerp(d(0, 0, 0), d(4, 0, 0), tx);
    let x10 = lerp(d(0, 4, 0), d(4, 4, 0), tx);
    let x01 = lerp(d(0, 0, 4), d(4, 0, 4), tx);
    let x11 = lerp(d(0, 4, 4), d(4, 4, 4), tx);
    lerp(lerp(x00, x10, ty), lerp(x01, x11, ty), tz)
}

/// Evaluates the 3D density field for [`WorldPreset::FloatingSkyIslands`] at world point `(wx, wy, wz)`.
/// Positive values indicate solid island interior.
fn sky_island_density(params: &WorldGenParams, noise: &SeededNoise, wx: f64, wy: f64, wz: f64) -> f64 {
    let band_center = f64::from(params.sea_level) + 18.0;
    let dy = wy - band_center;

    // Gentle central spawn island around (0, band_center, 0) so the user always starts on land
    let spawn_dist = ((wx * wx + wz * wz) / (15.0 * 15.0) + (dy * dy) / (9.0 * 9.0)).sqrt();
    let spawn_boost = (1.0 - spawn_dist).max(0.0) * 0.85;

    // Vertical envelope: flat-ish tops, tapered rocky bottoms
    let v_falloff = if dy > 0.0 {
        (dy / 16.0).powi(2)
    } else {
        (dy / 26.0).powi(2)
    };
    let n3 = noise.fbm3(wx * 0.032, wy * 0.048, wz * 0.032, 3, 2.0, 0.5);
    let mask = noise.fbm2(wx * 0.017 + 13.0, wz * 0.017 - 29.0, 2, 2.0, 0.5);

    (n3 + mask * 0.35 + spawn_boost) - (0.28 + v_falloff * 0.85)
}

/// Generates a 3D-density floating sky islands chunk using 4×4×4 coarse sampling + trilinear
/// interpolation (fast and smooth), topped with grass, dirt, flowers, and cross-chunk trees.
#[allow(clippy::too_many_arguments)]
fn generate_floating_islands_chunk(
    params: &WorldGenParams,
    noise: &SeededNoise,
    chunk: &mut GeneratedChunk,
    pb: &mut PaletteBuilder,
    stone: u16,
    dirt: u16,
    grass_block: u16,
    water: u16,
) {
    let min_band_y = (params.sea_level - 18).max(chunk.min_y + 4);
    let max_band_y = (params.sea_level + 46).min(chunk.min_y + chunk.height - 12);
    let span_y = (max_band_y - min_band_y).max(4);
    let cells_y = (span_y + 3) / 4;

    let base_wx = chunk.cx * 16;
    let base_wz = chunk.cz * 16;

    // Sample 3D density on 5 x (cells_y + 1) x 5 coarse lattice
    let ny = (cells_y + 1) as usize;
    let mut grid = vec![0.0f64; 5 * ny * 5];
    for cy in 0..ny {
        let wy = f64::from(min_band_y + (cy as i32) * 4);
        for cz in 0..5usize {
            let wz = f64::from(base_wz + (cz as i32) * 4);
            for cx in 0..5usize {
                let wx = f64::from(base_wx + (cx as i32) * 4);
                grid[(cy * 5 + cz) * 5 + cx] = sky_island_density(params, noise, wx, wy, wz);
            }
        }
    }

    let sample_grid = |cx: usize, cy: usize, cz: usize| -> f64 { grid[(cy * 5 + cz) * 5 + cx] };

    // Fill solid stone interior from interpolated density
    for ly_off in 0..span_y {
        let wy = min_band_y + ly_off;
        let gy = (ly_off / 4) as usize;
        let ty = f64::from(ly_off % 4) * 0.25;
        for lz in 0..16usize {
            let gz = lz / 4;
            let tz = ((lz % 4) as f64) * 0.25;
            for lx in 0..16usize {
                let gx = lx / 4;
                let tx = ((lx % 4) as f64) * 0.25;

                let d000 = sample_grid(gx, gy, gz);
                let d100 = sample_grid(gx + 1, gy, gz);
                let d010 = sample_grid(gx, gy + 1, gz);
                let d110 = sample_grid(gx + 1, gy + 1, gz);
                let d001 = sample_grid(gx, gy, gz + 1);
                let d101 = sample_grid(gx + 1, gy, gz + 1);
                let d011 = sample_grid(gx, gy + 1, gz + 1);
                let d111 = sample_grid(gx + 1, gy + 1, gz + 1);

                let x00 = lerp(d000, d100, tx);
                let x10 = lerp(d010, d110, tx);
                let x01 = lerp(d001, d101, tx);
                let x11 = lerp(d011, d111, tx);
                let density = lerp(lerp(x00, x10, ty), lerp(x01, x11, ty), tz);

                if density > 0.0 {
                    chunk.set_palette_id(lx, wy, lz, stone);
                }
            }
        }
    }

    // Paint grass + dirt cap on sky-exposed island tops and add wildflowers/grass
    let short_grass = pb.id("minecraft:short_grass");
    let poppy = pb.id("minecraft:poppy");
    let dandelion = pb.id("minecraft:dandelion");
    let cornflower = pb.id("minecraft:cornflower");
    let oak_log = pb.intern(BlockStateSpec::new("minecraft:oak_log").with_prop("axis", "y"));
    let birch_log = pb.intern(BlockStateSpec::new("minecraft:birch_log").with_prop("axis", "y"));
    let oak_leaves = pb.intern(
        BlockStateSpec::new("minecraft:oak_leaves")
            .with_prop("distance", "1")
            .with_prop("persistent", "true")
            .with_prop("waterlogged", "false"),
    );
    let birch_leaves = pb.intern(
        BlockStateSpec::new("minecraft:birch_leaves")
            .with_prop("distance", "1")
            .with_prop("persistent", "true")
            .with_prop("waterlogged", "false"),
    );

    let max_y = chunk.min_y + chunk.height - 1;
    for lz in 0..16usize {
        for lx in 0..16usize {
            let wx = base_wx + lx as i32;
            let wz = base_wz + lz as i32;
            let mut air_above = true;
            let mut dirt_left = 0i32;

            for wy in (min_band_y..=(min_band_y + span_y)).rev() {
                let id = chunk.get_palette_id(lx, wy, lz).unwrap_or(0);
                if id == stone {
                    if air_above {
                        // Tiny decorative spring pond on central island
                        if wx.abs() <= 2 && wz.abs() <= 2 && (wx * wx + wz * wz) <= 3 {
                            chunk.set_palette_id(lx, wy, lz, water);
                        } else {
                            chunk.set_palette_id(lx, wy, lz, grass_block);
                            if wy + 1 < max_y {
                                let r = noise.unit_hash2(wx, wz, 0x561_F10);
                                if r < 0.05 {
                                    let fl = match noise.cell_hash(wx, wz, 0x561_F11) % 3 {
                                        0 => poppy,
                                        1 => dandelion,
                                        _ => cornflower,
                                    };
                                    chunk.set_palette_id(lx, wy + 1, lz, fl);
                                } else if r < 0.19 {
                                    chunk.set_palette_id(lx, wy + 1, lz, short_grass);
                                }
                            }
                        }
                        dirt_left = 2;
                        air_above = false;
                    } else if dirt_left > 0 {
                        chunk.set_palette_id(lx, wy, lz, dirt);
                        dirt_left -= 1;
                    }
                } else {
                    air_above = true;
                    dirt_left = 0;
                }
            }
        }
    }

    // Border-safe trees on sky island tops evaluated directly via the density function
    const CELL: i32 = 6;
    const MARGIN: i32 = 3;
    let gx0 = (base_wx - MARGIN).div_euclid(CELL);
    let gx1 = (base_wx + 15 + MARGIN).div_euclid(CELL);
    let gz0 = (base_wz - MARGIN).div_euclid(CELL);
    let gz1 = (base_wz + 15 + MARGIN).div_euclid(CELL);
    let replaceable = [0u16, short_grass, poppy, dandelion, cornflower];

    for gx in gx0..=gx1 {
        for gz in gz0..=gz1 {
            let h = noise.cell_hash(gx, gz, 0x561_78EE);
            let tx = gx * CELL + ((h % (CELL as u64)) as i32);
            let tz = gz * CELL + (((h >> 8) % (CELL as u64)) as i32);
            if tx + 2 < base_wx || tx - 2 > base_wx + 15 || tz + 2 < base_wz || tz - 2 > base_wz + 15
            {
                continue;
            }
            if tx.abs() <= 3 && tz.abs() <= 3 {
                continue;
            }
            if noise.unit_hash2(tx, tz, 0x561_78EF) >= 0.35 {
                continue;
            }
            // Find highest positive interpolated density Y for column (tx, tz)
            let mut top_solid = None;
            for wy in (min_band_y..=(min_band_y + span_y - 1)).rev() {
                if sampled_sky_island_density(params, noise, min_band_y, tx, wy, tz) > 0.0 {
                    top_solid = Some(wy);
                    break;
                }
            }
            if let Some(surf) = top_solid
                && surf + 7 < max_y
            {
                let is_birch = noise.unit_hash2(tx, tz, 0x561_B18C) < 0.4;
                let (log_id, leaf_id) = if is_birch {
                    (birch_log, birch_leaves)
                } else {
                    (oak_log, oak_leaves)
                };
                let trunk_h = 4 + ((noise.cell_hash(tx, tz, 0x561_4E16) % 2) as i32);
                stamp_tree(
                    chunk,
                    tx,
                    surf + 1,
                    tz,
                    trunk_h,
                    log_id,
                    leaf_id,
                    &replaceable,
                );
            }
        }
    }
}
