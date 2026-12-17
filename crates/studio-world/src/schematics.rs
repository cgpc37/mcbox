//! Pure-Rust Minecraft Schematics Engine supporting `.mcschematic.json`,
//! real gzipped Sponge Schematic v2 (`.schem`), and real gzipped Minecraft Structure NBT (`.nbt`).

#![forbid(unsafe_code)]

use flate2::Compression;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use glam::IVec3;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// Modern Minecraft Java DataVersion written into `.schem` and `.nbt` exports.
const DEFAULT_DATA_VERSION: i32 = 3955;

/// Sparse, palette-indexed 3D voxel blueprint compatible with live Horizon block editing,
/// Sponge Schematic v2 (`.schem`), Minecraft Structure (`.nbt`), and `.mcschematic.json`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Schematic {
    pub id: String,
    pub name: String,
    pub author: String,
    /// Bounding box dimensions `[width_x, height_y, length_z]`.
    pub size: [u32; 3],
    /// Indexed Minecraft BlockState strings (e.g. `"minecraft:stone_bricks"`, `"minecraft:lantern[hanging=true]"`).
    pub palette: Vec<String>,
    /// Sparse non-air voxels `[x, y, z, palette_idx]`.
    pub voxels: Vec<[u16; 4]>,
}

impl Schematic {
    /// Creates an empty schematic with the given display name and bounding box dimensions.
    pub fn empty(name: impl Into<String>, size: [u32; 3]) -> Self {
        let name_str = name.into();
        Self {
            id: slugify_schematic_id(&name_str),
            name: name_str,
            author: "MC Rust Studio".to_string(),
            size,
            palette: vec!["minecraft:air".to_string()],
            voxels: Vec::new(),
        }
    }

    /// Returns the non-air BlockState stored at `(x, y, z)`, if any.
    pub fn voxel_at(&self, x: u32, y: u32, z: u32) -> Option<&str> {
        let xu = u16::try_from(x).ok()?;
        let yu = u16::try_from(y).ok()?;
        let zu = u16::try_from(z).ok()?;
        let pid = self
            .voxels
            .iter()
            .rev()
            .find(|v| v[0] == xu && v[1] == yu && v[2] == zu)?[3];
        let state = self.palette.get(usize::from(pid))?.as_str();
        if is_air_state(state) {
            None
        } else {
            Some(state)
        }
    }

    /// Sets or erases the voxel at `(x, y, z)`.
    /// Passing `None` or an air BlockState (such as `"minecraft:air"`) erases the voxel;
    /// any non-air BlockState inserts/updates the voxel, interns into `self.palette`,
    /// and expands `self.size` if needed.
    pub fn set_voxel(&mut self, x: u32, y: u32, z: u32, block_state: Option<&str>) {
        let (Ok(xu), Ok(yu), Ok(zu)) = (u16::try_from(x), u16::try_from(y), u16::try_from(z))
        else {
            return;
        };

        let Some(state) = block_state.map(str::trim).filter(|s| !is_air_state(s)) else {
            self.voxels
                .retain(|v| !(v[0] == xu && v[1] == yu && v[2] == zu));
            return;
        };

        if self.palette.is_empty() {
            self.palette.push("minecraft:air".to_string());
        }
        let pid = if let Some(idx) = self.palette.iter().position(|p| p == state) {
            idx as u16
        } else if self.palette.len() < u16::MAX as usize {
            let next = self.palette.len() as u16;
            self.palette.push(state.to_string());
            next
        } else {
            return;
        };

        let mut updated = false;
        self.voxels.retain_mut(|v| {
            if v[0] == xu && v[1] == yu && v[2] == zu {
                if !updated {
                    v[3] = pid;
                    updated = true;
                    true
                } else {
                    false
                }
            } else {
                true
            }
        });
        if !updated {
            self.voxels.push([xu, yu, zu, pid]);
        }

        self.size[0] = self.size[0].max(x.saturating_add(1));
        self.size[1] = self.size[1].max(y.saturating_add(1));
        self.size[2] = self.size[2].max(z.saturating_add(1));
    }

    /// Shifts all non-empty voxels so the minimum occupied corner is `(0, 0, 0)`
    /// and shrinks `self.size` to tight bounds.
    pub fn trim_bounds(&mut self) {
        self.voxels.retain(|v| {
            self.palette
                .get(usize::from(v[3]))
                .is_some_and(|s| !is_air_state(s))
        });
        if self.voxels.is_empty() {
            self.size = [0, 0, 0];
            return;
        }
        let mut min_x = u16::MAX;
        let mut min_y = u16::MAX;
        let mut min_z = u16::MAX;
        let mut max_x = 0u16;
        let mut max_y = 0u16;
        let mut max_z = 0u16;
        for &[x, y, z, _] in &self.voxels {
            min_x = min_x.min(x);
            min_y = min_y.min(y);
            min_z = min_z.min(z);
            max_x = max_x.max(x);
            max_y = max_y.max(y);
            max_z = max_z.max(z);
        }
        for v in &mut self.voxels {
            v[0] -= min_x;
            v[1] -= min_y;
            v[2] -= min_z;
        }
        self.size = [
            u32::from(max_x - min_x) + 1,
            u32::from(max_y - min_y) + 1,
            u32::from(max_z - min_z) + 1,
        ];
    }

    /// Returns the number of non-air voxels per Y layer (length `self.size[1] as usize`).
    pub fn layer_counts(&self) -> Vec<usize> {
        let mut counts = vec![0usize; self.size[1] as usize];
        for &[_, y, _, pid] in &self.voxels {
            if self
                .palette
                .get(usize::from(pid))
                .is_some_and(|s| !is_air_state(s))
                && let Some(slot) = counts.get_mut(usize::from(y))
            {
                *slot += 1;
            }
        }
        counts
    }

    /// Counts non-air materials, optionally restricted to a single `y` slice and/or an inclusive
    /// bounding box `(min, max)`. Sorted descending by count, then alphabetically by block state.
    pub fn material_counts(
        &self,
        y_filter: Option<u32>,
        box_filter: Option<([u32; 3], [u32; 3])>,
    ) -> Vec<(String, usize)> {
        let bounds = box_filter.map(normalize_box_u32);
        let mut map: HashMap<String, usize> = HashMap::new();
        for &[x, y, z, pid] in &self.voxels {
            let (xu, yu, zu) = (u32::from(x), u32::from(y), u32::from(z));
            if let Some(target_y) = y_filter
                && yu != target_y
            {
                continue;
            }
            if let Some((lo, hi)) = bounds
                && !point_in_box_u32([xu, yu, zu], lo, hi)
            {
                continue;
            }
            if let Some(state) = self.palette.get(usize::from(pid))
                && !is_air_state(state)
            {
                *map.entry(state.clone()).or_insert(0) += 1;
            }
        }
        let mut out: Vec<(String, usize)> = map.into_iter().collect();
        out.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        out
    }

    /// Returns all voxel positions matching `block_query` (canonical base block ID or exact
    /// blockstate, case-insensitive).
    pub fn matching_positions(&self, block_query: &str) -> Vec<[u32; 3]> {
        if block_query.trim().is_empty() {
            return Vec::new();
        }
        let mut out = Vec::new();
        for &[x, y, z, pid] in &self.voxels {
            if let Some(state) = self.palette.get(usize::from(pid))
                && !is_air_state(state)
                && block_matches_query(state, block_query)
            {
                out.push([u32::from(x), u32::from(y), u32::from(z)]);
            }
        }
        out
    }

    /// Replaces all voxels matching `from_block` (canonical base block ID or exact blockstate,
    /// case-insensitive), optionally constrained to an inclusive `box_filter`, with `to_block`.
    /// Passing an air state as `to_block` erases matching voxels. Returns the count of modified voxels.
    pub fn replace_material(
        &mut self,
        from_block: &str,
        to_block: &str,
        box_filter: Option<([u32; 3], [u32; 3])>,
    ) -> usize {
        if from_block.trim().is_empty() {
            return 0;
        }
        let bounds = box_filter.map(normalize_box_u32);
        let to_trimmed = to_block.trim();

        if is_air_state(to_trimmed) {
            let mut removed = 0usize;
            let palette = &self.palette;
            self.voxels.retain(|v| {
                let pos = [u32::from(v[0]), u32::from(v[1]), u32::from(v[2])];
                let in_box = bounds.is_none_or(|(lo, hi)| point_in_box_u32(pos, lo, hi));
                if in_box
                    && palette
                        .get(usize::from(v[3]))
                        .is_some_and(|s| !is_air_state(s) && block_matches_query(s, from_block))
                {
                    removed += 1;
                    false
                } else {
                    true
                }
            });
            return removed;
        }

        let target_state = canonicalize_block_ref(to_trimmed);
        let mut target_pid: Option<u16> = None;
        let mut replaced = 0usize;

        for idx in 0..self.voxels.len() {
            let v = self.voxels[idx];
            let pos = [u32::from(v[0]), u32::from(v[1]), u32::from(v[2])];
            if let Some((lo, hi)) = bounds
                && !point_in_box_u32(pos, lo, hi)
            {
                continue;
            }
            let matches = self
                .palette
                .get(usize::from(v[3]))
                .is_some_and(|s| !is_air_state(s) && block_matches_query(s, from_block));
            if !matches {
                continue;
            }
            let pid = match target_pid {
                Some(p) => p,
                None => {
                    if self.palette.is_empty() {
                        self.palette.push("minecraft:air".to_string());
                    }
                    let next = if let Some(existing) =
                        self.palette.iter().position(|p| p == &target_state)
                    {
                        existing as u16
                    } else if self.palette.len() < u16::MAX as usize {
                        let n = self.palette.len() as u16;
                        self.palette.push(target_state.clone());
                        n
                    } else {
                        break;
                    };
                    target_pid = Some(next);
                    next
                }
            };
            self.voxels[idx][3] = pid;
            replaced += 1;
        }
        replaced
    }

    /// Extracts an inclusive subregion `[min..=max]` into a new standalone `Schematic`
    /// shifted to origin `(0, 0, 0)`.
    pub fn extract_subregion(
        &self,
        min: [u32; 3],
        max: [u32; 3],
        name: impl Into<String>,
    ) -> Self {
        let (lo, hi) = normalize_box_u32((min, max));
        let sx = (hi[0] - lo[0]).saturating_add(1);
        let sy = (hi[1] - lo[1]).saturating_add(1);
        let sz = (hi[2] - lo[2]).saturating_add(1);

        let mut palette = vec!["minecraft:air".to_string()];
        let mut lookup: HashMap<String, u16> = HashMap::new();
        lookup.insert("minecraft:air".to_string(), 0);
        let mut voxels = Vec::new();

        for &[x, y, z, pid] in &self.voxels {
            let pos = [u32::from(x), u32::from(y), u32::from(z)];
            if !point_in_box_u32(pos, lo, hi) {
                continue;
            }
            let Some(state) = self.palette.get(usize::from(pid)) else {
                continue;
            };
            if is_air_state(state) {
                continue;
            }
            let new_pid = if let Some(&existing) = lookup.get(state) {
                existing
            } else if palette.len() < u16::MAX as usize {
                let next = palette.len() as u16;
                palette.push(state.clone());
                lookup.insert(state.clone(), next);
                next
            } else {
                continue;
            };
            voxels.push([
                (pos[0] - lo[0]) as u16,
                (pos[1] - lo[1]) as u16,
                (pos[2] - lo[2]) as u16,
                new_pid,
            ]);
        }

        let name_str = name.into();
        Self {
            id: slugify_schematic_id(&name_str),
            name: name_str,
            author: self.author.clone(),
            size: [sx, sy, sz],
            palette,
            voxels,
        }
    }

    /// Captures all non-air blocks in the inclusive box `[min..=max]` via `block_at`.
    /// Each axis is safely bounded to at most 256 blocks.
    pub fn from_world_blocks(
        name: impl Into<String>,
        min: IVec3,
        max: IVec3,
        mut block_at: impl FnMut(IVec3) -> String,
    ) -> Self {
        let lo = min.min(max);
        let raw_hi = min.max(max);
        let hi = IVec3::new(
            raw_hi.x.min(lo.x + 255),
            raw_hi.y.min(lo.y + 255),
            raw_hi.z.min(lo.z + 255),
        );
        let sx = (hi.x - lo.x + 1).max(1) as u32;
        let sy = (hi.y - lo.y + 1).max(1) as u32;
        let sz = (hi.z - lo.z + 1).max(1) as u32;

        let mut palette = vec!["minecraft:air".to_string()];
        let mut lookup: HashMap<String, u16> = HashMap::new();
        lookup.insert("minecraft:air".to_string(), 0);
        let mut voxels = Vec::new();

        for y in 0..sy {
            for z in 0..sz {
                for x in 0..sx {
                    let pos = IVec3::new(lo.x + x as i32, lo.y + y as i32, lo.z + z as i32);
                    let state = block_at(pos);
                    if is_air_state(&state) {
                        continue;
                    }
                    let idx = if let Some(&existing) = lookup.get(&state) {
                        existing
                    } else if palette.len() < u16::MAX as usize {
                        let next = palette.len() as u16;
                        palette.push(state.clone());
                        lookup.insert(state, next);
                        next
                    } else {
                        continue;
                    };
                    voxels.push([x as u16, y as u16, z as u16, idx]);
                }
            }
        }

        let name_str = name.into();
        Self {
            id: slugify_schematic_id(&name_str),
            name: name_str,
            author: "MC Rust Studio".to_string(),
            size: [sx, sy, sz],
            palette,
            voxels,
        }
    }

    /// Number of non-air blocks stored in this schematic.
    pub fn block_count(&self) -> usize {
        self.voxels.len()
    }

    /// Rotates the schematic clockwise around `+Y` (looking down from above) by `quarter_turns` (`0..4`).
    /// Also rotates directional BlockState properties (`facing=north/east/south/west`, `axis=x/z`).
    pub fn rotated_cw(&self, quarter_turns: u8) -> Self {
        let turns = quarter_turns % 4;
        if turns == 0 {
            return self.clone();
        }
        let [sx, sy, sz] = self.size;
        let (new_sx, new_sz) = if turns % 2 == 1 { (sz, sx) } else { (sx, sz) };

        let palette: Vec<String> = self
            .palette
            .iter()
            .map(|s| rotate_blockstate_cw(s, turns))
            .collect();

        let voxels: Vec<[u16; 4]> = self
            .voxels
            .iter()
            .map(|&[x, y, z, pid]| {
                let xu = u32::from(x);
                let zu = u32::from(z);
                let (nx, nz) = match turns {
                    1 => (sz.saturating_sub(1).saturating_sub(zu), xu),
                    2 => (
                        sx.saturating_sub(1).saturating_sub(xu),
                        sz.saturating_sub(1).saturating_sub(zu),
                    ),
                    3 => (zu, sx.saturating_sub(1).saturating_sub(xu)),
                    _ => (xu, zu),
                };
                [nx as u16, y, nz as u16, pid]
            })
            .collect();

        Self {
            id: self.id.clone(),
            name: self.name.clone(),
            author: self.author.clone(),
            size: [new_sx, sy, new_sz],
            palette,
            voxels,
        }
    }

    /// Mirrors the schematic across the X and/or Z axes, updating directional `facing` BlockState properties.
    pub fn flipped(&self, flip_x: bool, flip_z: bool) -> Self {
        if !flip_x && !flip_z {
            return self.clone();
        }
        let [sx, sy, sz] = self.size;
        let palette: Vec<String> = self
            .palette
            .iter()
            .map(|s| flip_blockstate(s, flip_x, flip_z))
            .collect();

        let voxels: Vec<[u16; 4]> = self
            .voxels
            .iter()
            .map(|&[x, y, z, pid]| {
                let nx = if flip_x {
                    sx.saturating_sub(1).saturating_sub(u32::from(x)) as u16
                } else {
                    x
                };
                let nz = if flip_z {
                    sz.saturating_sub(1).saturating_sub(u32::from(z)) as u16
                } else {
                    z
                };
                [nx, y, nz, pid]
            })
            .collect();

        Self {
            id: self.id.clone(),
            name: self.name.clone(),
            author: self.author.clone(),
            size: [sx, sy, sz],
            palette,
            voxels,
        }
    }

    /// Rotates clockwise by `quarter_turns` and then optionally flips across X and/or Z.
    pub fn transformed(&self, quarter_turns: u8, flip_x: bool, flip_z: bool) -> Self {
        self.rotated_cw(quarter_turns).flipped(flip_x, flip_z)
    }

    /// Converts this schematic into world-space `(IVec3, block_state)` edits anchored at `anchor`.
    /// When `skip_air == false`, unoccupied cells inside `size` emit `"minecraft:air"`.
    pub fn to_world_edits(&self, anchor: IVec3, skip_air: bool) -> Vec<(IVec3, String)> {
        if skip_air {
            let mut out = Vec::with_capacity(self.voxels.len());
            for &[x, y, z, pid] in &self.voxels {
                if let Some(state) = self.palette.get(usize::from(pid))
                    && !is_air_state(state)
                {
                    out.push((
                        anchor + IVec3::new(i32::from(x), i32::from(y), i32::from(z)),
                        state.clone(),
                    ));
                }
            }
            return out;
        }

        let [sx, sy, sz] = self.size;
        let total = (sx as usize)
            .saturating_mul(sy as usize)
            .saturating_mul(sz as usize);
        let mut grid: Vec<Option<u16>> = vec![None; total];
        for &[x, y, z, pid] in &self.voxels {
            let (xu, yu, zu) = (usize::from(x), usize::from(y), usize::from(z));
            if xu < sx as usize && yu < sy as usize && zu < sz as usize {
                let flat = (yu * sz as usize + zu) * sx as usize + xu;
                grid[flat] = Some(pid);
            }
        }

        let mut out = Vec::with_capacity(total);
        for y in 0..sy {
            for z in 0..sz {
                for x in 0..sx {
                    let flat = (y as usize * sz as usize + z as usize) * sx as usize + x as usize;
                    let state = grid[flat]
                        .and_then(|pid| self.palette.get(usize::from(pid)))
                        .cloned()
                        .unwrap_or_else(|| "minecraft:air".to_string());
                    out.push((anchor + IVec3::new(x as i32, y as i32, z as i32), state));
                }
            }
        }
        out
    }

    // ------------------------------------------------------------------------
    // Format 1: `.mcschematic.json`
    // ------------------------------------------------------------------------

    /// Serializes this schematic to pretty-printed JSON (`.mcschematic.json`).
    pub fn to_json_pretty(&self) -> Result<String, String> {
        serde_json::to_string_pretty(self).map_err(|e| format!("schematic JSON encode error: {e}"))
    }

    /// Parses a schematic from JSON (`.mcschematic.json`).
    pub fn from_json(text: &str) -> Result<Self, String> {
        serde_json::from_str(text).map_err(|e| format!("schematic JSON decode error: {e}"))
    }

    // ------------------------------------------------------------------------
    // Format 2: Sponge Schematic v2 (`.schem` — gzipped NBT with VarInt BlockData)
    // ------------------------------------------------------------------------

    /// Encodes this schematic as a real gzipped Sponge Schematic v2 (`.schem`) NBT binary.
    pub fn to_sponge_schem_bytes(&self) -> Result<Vec<u8>, String> {
        let [sx, sy, sz] = self.size;
        if sx == 0 || sy == 0 || sz == 0 {
            return Err("schematic dimensions must be non-zero".to_string());
        }
        if sx > i16::MAX as u32 || sy > i16::MAX as u32 || sz > i16::MAX as u32 {
            return Err("schematic dimensions exceed Sponge v2 i16 limit".to_string());
        }

        // Build clean palette guaranteeing index 0 == "minecraft:air"
        let mut sponge_palette: Vec<String> = vec!["minecraft:air".to_string()];
        let mut state_to_idx: HashMap<String, i32> = HashMap::new();
        state_to_idx.insert("minecraft:air".to_string(), 0);

        let mut remap = vec![0i32; self.palette.len()];
        for (i, state) in self.palette.iter().enumerate() {
            if is_air_state(state) {
                remap[i] = 0;
            } else if let Some(&existing) = state_to_idx.get(state) {
                remap[i] = existing;
            } else {
                let next = sponge_palette.len() as i32;
                sponge_palette.push(state.clone());
                state_to_idx.insert(state.clone(), next);
                remap[i] = next;
            }
        }

        let total = (sx as usize)
            .checked_mul(sy as usize)
            .and_then(|v| v.checked_mul(sz as usize))
            .ok_or_else(|| "schematic volume overflow".to_string())?;
        let mut dense = vec![0i32; total];
        for &[x, y, z, pid] in &self.voxels {
            let (xu, yu, zu) = (usize::from(x), usize::from(y), usize::from(z));
            if xu < sx as usize && yu < sy as usize && zu < sz as usize {
                let flat = (yu * sz as usize + zu) * sx as usize + xu;
                if let Some(&mapped) = remap.get(usize::from(pid)) {
                    dense[flat] = mapped;
                }
            }
        }

        let mut block_data: Vec<u8> = Vec::with_capacity(total);
        for id in dense {
            write_varint_u32(id as u32, &mut block_data);
        }

        let mut palette_entries: BTreeMap<String, NbtTag> = BTreeMap::new();
        for (idx, state) in sponge_palette.iter().enumerate() {
            palette_entries.insert(state.clone(), NbtTag::Int(idx as i32));
        }

        let mut metadata = BTreeMap::new();
        metadata.insert("Name".to_string(), NbtTag::String(self.name.clone()));
        metadata.insert("Author".to_string(), NbtTag::String(self.author.clone()));

        let mut root = BTreeMap::new();
        root.insert("Version".to_string(), NbtTag::Int(2));
        root.insert("DataVersion".to_string(), NbtTag::Int(DEFAULT_DATA_VERSION));
        root.insert("Width".to_string(), NbtTag::Short(sx as i16));
        root.insert("Height".to_string(), NbtTag::Short(sy as i16));
        root.insert("Length".to_string(), NbtTag::Short(sz as i16));
        root.insert(
            "PaletteMax".to_string(),
            NbtTag::Int(sponge_palette.len() as i32),
        );
        root.insert("Metadata".to_string(), NbtTag::Compound(metadata));
        root.insert("Palette".to_string(), NbtTag::Compound(palette_entries));
        root.insert("BlockData".to_string(), NbtTag::ByteArray(block_data));

        let mut raw_nbt = Vec::new();
        write_nbt_root("Schematic", &NbtTag::Compound(root), &mut raw_nbt)?;
        gzip_compress(&raw_nbt)
    }

    /// Decodes a real Sponge Schematic v2 (or v3 `Blocks`-nested) `.schem` binary (gzipped or raw NBT).
    pub fn from_sponge_schem_bytes(bytes: &[u8]) -> Result<Self, String> {
        let raw = maybe_gunzip(bytes)?;
        let (_, root_tag) = read_nbt_root(&raw)?;
        let root_map = root_tag
            .as_compound()
            .ok_or_else(|| "Sponge .schem root must be TAG_Compound".to_string())?;
        // Support Sponge v3 wrapper `{ "Schematic": { ... } }` as well as standard v2 root compound.
        let root = root_map
            .get("Schematic")
            .and_then(NbtTag::as_compound)
            .unwrap_or(root_map);

        let sx = root
            .get("Width")
            .and_then(NbtTag::as_int_like)
            .ok_or_else(|| "missing Sponge Width".to_string())?;
        let sy = root
            .get("Height")
            .and_then(NbtTag::as_int_like)
            .ok_or_else(|| "missing Sponge Height".to_string())?;
        let sz = root
            .get("Length")
            .and_then(NbtTag::as_int_like)
            .ok_or_else(|| "missing Sponge Length".to_string())?;
        if sx <= 0 || sy <= 0 || sz <= 0 {
            return Err(format!("invalid Sponge dimensions ({sx}x{sy}x{sz})"));
        }
        let (sx, sy, sz) = (sx as u32, sy as u32, sz as u32);

        let blocks_scope = root
            .get("Blocks")
            .and_then(NbtTag::as_compound)
            .unwrap_or(root);

        let palette_nbt = blocks_scope
            .get("Palette")
            .and_then(NbtTag::as_compound)
            .ok_or_else(|| "missing Sponge Palette compound".to_string())?;
        let block_data = blocks_scope
            .get("BlockData")
            .or_else(|| blocks_scope.get("Data"))
            .and_then(NbtTag::as_byte_array)
            .ok_or_else(|| "missing Sponge BlockData byte array".to_string())?;

        let mut index_to_state: HashMap<i32, String> = HashMap::with_capacity(palette_nbt.len());
        for (state_str, val) in palette_nbt {
            if let Some(idx) = val.as_int_like() {
                index_to_state.insert(idx, state_str.clone());
            }
        }

        let mut palette = vec!["minecraft:air".to_string()];
        let mut out_lookup: HashMap<String, u16> = HashMap::new();
        out_lookup.insert("minecraft:air".to_string(), 0);
        let mut voxels = Vec::new();

        let total = (sx as usize)
            .checked_mul(sy as usize)
            .and_then(|v| v.checked_mul(sz as usize))
            .ok_or_else(|| "Sponge schematic volume overflow".to_string())?;
        let mut cursor = 0usize;

        for flat in 0..total {
            let raw_id = read_varint_u32(block_data, &mut cursor)? as i32;
            let Some(state) = index_to_state.get(&raw_id) else {
                continue;
            };
            if is_air_state(state) {
                continue;
            }
            let pid = if let Some(&existing) = out_lookup.get(state) {
                existing
            } else if palette.len() < u16::MAX as usize {
                let next = palette.len() as u16;
                palette.push(state.clone());
                out_lookup.insert(state.clone(), next);
                next
            } else {
                continue;
            };
            let x = (flat % sx as usize) as u16;
            let rem = flat / sx as usize;
            let z = (rem % sz as usize) as u16;
            let y = (rem / sz as usize) as u16;
            voxels.push([x, y, z, pid]);
        }

        let meta = root.get("Metadata").and_then(NbtTag::as_compound);
        let name = meta
            .and_then(|m| m.get("Name"))
            .and_then(NbtTag::as_string)
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("Imported Schematic")
            .to_string();
        let author = meta
            .and_then(|m| m.get("Author"))
            .and_then(NbtTag::as_string)
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("Unknown")
            .to_string();

        Ok(Self {
            id: slugify_schematic_id(&name),
            name,
            author,
            size: [sx, sy, sz],
            palette,
            voxels,
        })
    }

    // ------------------------------------------------------------------------
    // Format 3: Minecraft Java Structure `.nbt` (`size`, `palette`, `blocks`)
    // ------------------------------------------------------------------------

    /// Encodes this schematic as a real gzipped Minecraft Structure `.nbt` binary.
    pub fn to_mc_structure_nbt_bytes(&self) -> Result<Vec<u8>, String> {
        let [sx, sy, sz] = self.size;
        if sx == 0 || sy == 0 || sz == 0 {
            return Err("schematic dimensions must be non-zero".to_string());
        }

        let mut palette_list: Vec<NbtTag> = Vec::with_capacity(self.palette.len());
        for state_str in &self.palette {
            let (name, props) = split_blockstate(state_str);
            let mut entry = BTreeMap::new();
            entry.insert("Name".to_string(), NbtTag::String(name));
            if !props.is_empty() {
                let mut prop_map = BTreeMap::new();
                for (k, v) in props {
                    prop_map.insert(k, NbtTag::String(v));
                }
                entry.insert("Properties".to_string(), NbtTag::Compound(prop_map));
            }
            palette_list.push(NbtTag::Compound(entry));
        }
        if palette_list.is_empty() {
            let mut air = BTreeMap::new();
            air.insert("Name".to_string(), NbtTag::String("minecraft:air".to_string()));
            palette_list.push(NbtTag::Compound(air));
        }

        let mut blocks_list: Vec<NbtTag> = Vec::with_capacity(self.voxels.len());
        for &[x, y, z, pid] in &self.voxels {
            if usize::from(pid) >= palette_list.len() {
                continue;
            }
            let mut blk = BTreeMap::new();
            blk.insert(
                "pos".to_string(),
                NbtTag::List {
                    elem_type: TAG_INT,
                    items: vec![
                        NbtTag::Int(i32::from(x)),
                        NbtTag::Int(i32::from(y)),
                        NbtTag::Int(i32::from(z)),
                    ],
                },
            );
            blk.insert("state".to_string(), NbtTag::Int(i32::from(pid)));
            blocks_list.push(NbtTag::Compound(blk));
        }

        let mut root = BTreeMap::new();
        root.insert("DataVersion".to_string(), NbtTag::Int(DEFAULT_DATA_VERSION));
        root.insert("author".to_string(), NbtTag::String(self.author.clone()));
        root.insert("name".to_string(), NbtTag::String(self.name.clone()));
        root.insert(
            "size".to_string(),
            NbtTag::List {
                elem_type: TAG_INT,
                items: vec![
                    NbtTag::Int(sx as i32),
                    NbtTag::Int(sy as i32),
                    NbtTag::Int(sz as i32),
                ],
            },
        );
        root.insert(
            "palette".to_string(),
            NbtTag::List {
                elem_type: TAG_COMPOUND,
                items: palette_list,
            },
        );
        root.insert(
            "blocks".to_string(),
            NbtTag::List {
                elem_type: TAG_COMPOUND,
                items: blocks_list,
            },
        );
        root.insert(
            "entities".to_string(),
            NbtTag::List {
                elem_type: TAG_COMPOUND,
                items: Vec::new(),
            },
        );

        let mut raw_nbt = Vec::new();
        write_nbt_root("", &NbtTag::Compound(root), &mut raw_nbt)?;
        gzip_compress(&raw_nbt)
    }

    /// Decodes a real Minecraft Structure `.nbt` binary (gzipped or uncompressed NBT).
    pub fn from_mc_structure_nbt_bytes(bytes: &[u8]) -> Result<Self, String> {
        let raw = maybe_gunzip(bytes)?;
        let (_, root_tag) = read_nbt_root(&raw)?;
        let root = root_tag
            .as_compound()
            .ok_or_else(|| "Minecraft .nbt root must be TAG_Compound".to_string())?;

        let size_items = root
            .get("size")
            .and_then(NbtTag::as_list)
            .ok_or_else(|| "missing Minecraft structure `size` list".to_string())?;
        if size_items.len() != 3 {
            return Err(format!("expected 3 ints in `size`, got {}", size_items.len()));
        }
        let sx = size_items[0]
            .as_int_like()
            .filter(|&v| v > 0)
            .ok_or_else(|| "invalid structure size X".to_string())? as u32;
        let sy = size_items[1]
            .as_int_like()
            .filter(|&v| v > 0)
            .ok_or_else(|| "invalid structure size Y".to_string())? as u32;
        let sz = size_items[2]
            .as_int_like()
            .filter(|&v| v > 0)
            .ok_or_else(|| "invalid structure size Z".to_string())? as u32;

        let palette_items = root
            .get("palette")
            .and_then(NbtTag::as_list)
            .or_else(|| {
                root.get("palettes")
                    .and_then(NbtTag::as_list)
                    .and_then(|lists| lists.first())
                    .and_then(NbtTag::as_list)
            })
            .ok_or_else(|| "missing Minecraft structure `palette` / `palettes` list".to_string())?;
        let mut raw_palette: Vec<String> = Vec::with_capacity(palette_items.len());
        for entry in palette_items {
            let map = entry
                .as_compound()
                .ok_or_else(|| "palette entry must be TAG_Compound".to_string())?;
            let block_name = map
                .get("Name")
                .or_else(|| map.get("id"))
                .and_then(NbtTag::as_string)
                .unwrap_or("minecraft:air");
            let mut props = BTreeMap::new();
            if let Some(prop_map) = map
                .get("Properties")
                .or_else(|| map.get("properties"))
                .and_then(NbtTag::as_compound)
            {
                for (k, v) in prop_map {
                    if let Some(s) = v.as_string() {
                        props.insert(k.clone(), s.to_string());
                    }
                }
            }
            raw_palette.push(join_blockstate(block_name, &props));
        }

        let mut palette = vec!["minecraft:air".to_string()];
        let mut out_lookup: HashMap<String, u16> = HashMap::new();
        out_lookup.insert("minecraft:air".to_string(), 0);
        let mut voxels = Vec::new();

        if let Some(blocks_items) = root.get("blocks").and_then(NbtTag::as_list) {
            for blk in blocks_items {
                let Some(map) = blk.as_compound() else {
                    continue;
                };
                let Some(pos_list) = map.get("pos").and_then(NbtTag::as_list) else {
                    continue;
                };
                if pos_list.len() != 3 {
                    continue;
                }
                let (Some(x), Some(y), Some(z)) = (
                    pos_list[0].as_int_like(),
                    pos_list[1].as_int_like(),
                    pos_list[2].as_int_like(),
                ) else {
                    continue;
                };
                if x < 0 || y < 0 || z < 0 {
                    continue;
                }
                let Some(state_idx) = map.get("state").and_then(NbtTag::as_int_like) else {
                    continue;
                };
                let Some(state_str) = raw_palette.get(state_idx as usize) else {
                    continue;
                };
                let base_name = state_str.split('[').next().unwrap_or(state_str);
                if is_air_state(state_str)
                    || base_name == "minecraft:structure_void"
                    || base_name == "structure_void"
                {
                    continue;
                }
                let pid = if let Some(&existing) = out_lookup.get(state_str) {
                    existing
                } else if palette.len() < u16::MAX as usize {
                    let next = palette.len() as u16;
                    palette.push(state_str.clone());
                    out_lookup.insert(state_str.clone(), next);
                    next
                } else {
                    continue;
                };
                voxels.push([x as u16, y as u16, z as u16, pid]);
            }
        }

        let name = root
            .get("name")
            .and_then(NbtTag::as_string)
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("Imported Structure")
            .to_string();
        let author = root
            .get("author")
            .and_then(NbtTag::as_string)
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("Unknown")
            .to_string();

        Ok(Self {
            id: slugify_schematic_id(&name),
            name,
            author,
            size: [sx, sy, sz],
            palette,
            voxels,
        })
    }

    // ------------------------------------------------------------------------
    // Unified File Auto-Detect Import / Export
    // ------------------------------------------------------------------------

    /// Imports a schematic from disk, auto-detecting `.mcschematic.json` / `.json`, `.schem`, and `.nbt`.
    pub fn import_from_path(path: &Path) -> Result<Self, String> {
        let lower = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        let bytes = std::fs::read(path)
            .map_err(|e| format!("failed to read schematic {}: {e}", path.display()))?;

        let mut schem = if lower.ends_with(".mcschematic.json") || lower.ends_with(".json") {
            let text = String::from_utf8(bytes)
                .map_err(|e| format!("invalid UTF-8 in JSON schematic: {e}"))?;
            Self::from_json(&text)?
        } else if lower.ends_with(".schem") {
            Self::from_sponge_schem_bytes(&bytes)?
        } else if lower.ends_with(".nbt") {
            Self::from_mc_structure_nbt_bytes(&bytes)?
        } else {
            return Err(format!(
                "unsupported schematic extension for `{}` (expected .mcschematic.json, .schem, or .nbt)",
                path.display()
            ));
        };

        if schem.name.trim().is_empty()
            || schem.name == "Imported Schematic"
            || schem.name == "Imported Structure"
        {
            let stem = clean_schematic_stem(path);
            if !stem.is_empty() {
                schem.name = stem;
                schem.id = slugify_schematic_id(&schem.name);
            }
        }
        Ok(schem)
    }

    /// Exports this schematic to disk, auto-detecting `.mcschematic.json` / `.json`, `.schem`, and `.nbt`.
    pub fn export_to_path(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("failed to create directory {}: {e}", parent.display()))?;
        }

        let lower = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();

        let bytes = if lower.ends_with(".mcschematic.json") || lower.ends_with(".json") {
            self.to_json_pretty()?.into_bytes()
        } else if lower.ends_with(".schem") {
            self.to_sponge_schem_bytes()?
        } else if lower.ends_with(".nbt") {
            self.to_mc_structure_nbt_bytes()?
        } else {
            return Err(format!(
                "unsupported schematic export extension for `{}` (expected .mcschematic.json, .schem, or .nbt)",
                path.display()
            ));
        };

        std::fs::write(path, bytes)
            .map_err(|e| format!("failed to write schematic {}: {e}", path.display()))
    }
}

/// Storage / provenance tier for a schematic entry inside [`SchematicLibrary`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SchematicScope {
    BuiltIn,
    Global,
    Project,
    VanillaStructure,
}

/// Curated + user-captured collection of schematics available in the Build workspace and Triggers.
#[derive(Clone, Debug)]
pub struct SchematicLibrary {
    pub items: Vec<Schematic>,
    pub scopes: Vec<SchematicScope>,
    pub selected: Option<usize>,
    pub default_dir: PathBuf,
}

impl Default for SchematicLibrary {
    fn default() -> Self {
        Self::with_starters()
    }
}

impl SchematicLibrary {
    /// Creates a new library pre-populated with 4 high-craft built-in starter schematics:
    /// `Stone Archway`, `Wooden Watchtower`, `Village Market Stall`, and `Campfire Shrine`.
    pub fn with_starters() -> Self {
        let items = vec![
            build_stone_archway(),
            build_wooden_watchtower(),
            build_village_market_stall(),
            build_campfire_shrine(),
        ];
        let scopes = vec![SchematicScope::BuiltIn; items.len()];
        Self {
            items,
            scopes,
            selected: Some(0),
            default_dir: PathBuf::from(".local/schematics"),
        }
    }

    /// Returns the scope tier of the schematic at `idx` (defaulting to [`SchematicScope::Global`]).
    pub fn scope_of(&self, idx: usize) -> SchematicScope {
        self.scopes
            .get(idx)
            .copied()
            .unwrap_or(SchematicScope::Global)
    }

    /// Sets the scope tier of the schematic at `idx`, keeping `self.scopes` aligned with `self.items`.
    pub fn set_scope(&mut self, idx: usize, scope: SchematicScope) {
        if idx >= self.items.len() {
            return;
        }
        if self.scopes.len() < self.items.len() {
            self.scopes.resize(self.items.len(), SchematicScope::Global);
        }
        self.scopes[idx] = scope;
    }

    /// Inserts `schematic` with an explicit [`SchematicScope`], replacing any existing entry
    /// with the same `id` or case-insensitive `name`. Selects the entry and returns its index.
    pub fn add_or_replace_with_scope(
        &mut self,
        schematic: Schematic,
        scope: SchematicScope,
    ) -> usize {
        self.scopes.resize(self.items.len(), SchematicScope::Global);
        if let Some(idx) = self.items.iter().position(|existing| {
            existing.id == schematic.id || existing.name.eq_ignore_ascii_case(&schematic.name)
        }) {
            self.items[idx] = schematic;
            self.scopes[idx] = scope;
            self.selected = Some(idx);
            idx
        } else {
            self.items.push(schematic);
            self.scopes.push(scope);
            let idx = self.items.len() - 1;
            self.selected = Some(idx);
            idx
        }
    }

    /// Inserts `schematic` with [`SchematicScope::Global`], replacing any existing entry with
    /// the same `id` or case-insensitive `name`. Selects the added/updated schematic and returns its index.
    pub fn add_or_replace(&mut self, schematic: Schematic) -> usize {
        self.add_or_replace_with_scope(schematic, SchematicScope::Global)
    }

    /// Loads all supported schematic files (`.mcschematic.json`, `.json`, `.schem`, `.nbt`)
    /// from `dir` into the library under `scope`. Missing directories and unreadable files
    /// are skipped cleanly. Returns the number of loaded schematics.
    pub fn load_dir(&mut self, dir: &Path, scope: SchematicScope) -> usize {
        let Ok(read_dir) = std::fs::read_dir(dir) else {
            return 0;
        };
        let mut paths: Vec<PathBuf> = read_dir
            .filter_map(|res| res.ok().map(|e| e.path()))
            .filter(|p| p.is_file() && is_supported_schematic_path(p))
            .collect();
        paths.sort();

        let prev_selected = self.selected;
        let mut loaded = 0usize;
        for path in paths {
            if let Ok(schem) = Schematic::import_from_path(&path) {
                self.add_or_replace_with_scope(schem, scope);
                loaded += 1;
            }
        }
        if let Some(sel) = prev_selected
            && sel < self.items.len()
        {
            self.selected = Some(sel);
        } else if self.items.is_empty() {
            self.selected = None;
        } else if self.selected.is_none() {
            self.selected = Some(0);
        }
        loaded
    }

    /// Atomically saves `schematic` into `dir` as `<slug>.mcschematic.json`, creating `dir` if missing.
    pub fn save_schematic_to_dir(schematic: &Schematic, dir: &Path) -> Result<PathBuf, String> {
        std::fs::create_dir_all(dir).map_err(|e| {
            format!(
                "failed to create schematic directory {}: {e}",
                dir.display()
            )
        })?;
        let slug = if schematic.id.trim().is_empty() {
            slugify_schematic_id(&schematic.name)
        } else {
            slugify_schematic_id(&schematic.id)
        };
        let dest = dir.join(format!("{slug}.mcschematic.json"));
        let json = schematic.to_json_pretty()?;

        static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);
        let nonce = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let tmp_path = dir.join(format!(
            ".{slug}.{}.{nonce}.tmp",
            std::process::id()
        ));
        std::fs::write(&tmp_path, json.as_bytes()).map_err(|e| {
            format!(
                "failed to write temporary schematic {}: {e}",
                tmp_path.display()
            )
        })?;
        if let Err(rename_err) = std::fs::rename(&tmp_path, &dest) {
            // Fallback on platforms where overwriting an existing target via rename may fail.
            let _ = std::fs::remove_file(&dest);
            if let Err(retry_err) = std::fs::rename(&tmp_path, &dest) {
                let _ = std::fs::remove_file(&tmp_path);
                return Err(format!(
                    "failed to finalize schematic {} ({rename_err}; retry: {retry_err})",
                    dest.display()
                ));
            }
        }
        Ok(dest)
    }

    /// Removes `<slug>.mcschematic.json` from `dir` if it exists.
    pub fn delete_schematic_file(schematic_id: &str, dir: &Path) {
        let trimmed = schematic_id.trim();
        if trimmed.is_empty() {
            return;
        }
        let slug = slugify_schematic_id(trimmed);
        let path = dir.join(format!("{slug}.mcschematic.json"));
        let _ = std::fs::remove_file(path);
    }

    /// Renames the currently selected schematic and updates its slug `id`.
    pub fn rename_selected(&mut self, new_name: &str) -> bool {
        let trimmed = new_name.trim();
        if trimmed.is_empty() {
            return false;
        }
        let Some(idx) = self.selected else {
            return false;
        };
        let Some(item) = self.items.get_mut(idx) else {
            return false;
        };
        item.name = trimmed.to_string();
        item.id = slugify_schematic_id(trimmed);
        true
    }

    /// Duplicates the currently selected schematic under a unique copy name, selects the clone,
    /// and returns its new index.
    pub fn duplicate_selected(&mut self) -> Option<usize> {
        let idx = self.selected?;
        let orig = self.items.get(idx)?.clone();
        let orig_scope = self.scope_of(idx);
        let dup_scope = match orig_scope {
            SchematicScope::Project => SchematicScope::Project,
            _ => SchematicScope::Global,
        };

        let mut candidate_name = format!("{} Copy", orig.name);
        let mut suffix = 2usize;
        while self.items.iter().any(|s| {
            s.name.eq_ignore_ascii_case(&candidate_name)
                || s.id == slugify_schematic_id(&candidate_name)
        }) {
            candidate_name = format!("{} Copy {suffix}", orig.name);
            suffix += 1;
        }

        let mut dup = orig;
        dup.id = slugify_schematic_id(&candidate_name);
        dup.name = candidate_name;
        Some(self.add_or_replace_with_scope(dup, dup_scope))
    }

    /// Returns the currently selected schematic, if any.
    pub fn selected_schematic(&self) -> Option<&Schematic> {
        self.selected.and_then(|idx| self.items.get(idx))
    }

    /// Looks up a schematic by exact `id` or case-insensitive `name`.
    pub fn find_by_name(&self, query: &str) -> Option<&Schematic> {
        let q = query.trim();
        if q.is_empty() {
            return None;
        }
        let slug = slugify_schematic_id(q);
        self.items
            .iter()
            .find(|s| s.name.eq_ignore_ascii_case(q) || s.id == slug || s.id.eq_ignore_ascii_case(q))
    }

    /// Removes and returns the currently selected schematic, keeping `selected` and `scopes` in bounds.
    pub fn remove_selected(&mut self) -> Option<Schematic> {
        let idx = self.selected?;
        if idx >= self.items.len() {
            self.selected = None;
            return None;
        }
        self.scopes.resize(self.items.len(), SchematicScope::Global);
        let removed = self.items.remove(idx);
        self.scopes.remove(idx);
        if self.items.is_empty() {
            self.selected = None;
        } else {
            self.selected = Some(idx.min(self.items.len() - 1));
        }
        Some(removed)
    }
}

// ============================================================================
// 4 High-Craft Built-In Starter Schematics
// ============================================================================

struct SchematicBuilder {
    name: String,
    author: String,
    size: [u32; 3],
    blocks: HashMap<(u16, u16, u16), String>,
}

impl SchematicBuilder {
    fn new(name: &str, sx: u32, sy: u32, sz: u32) -> Self {
        Self {
            name: name.to_string(),
            author: "MC Rust Studio".to_string(),
            size: [sx, sy, sz],
            blocks: HashMap::new(),
        }
    }

    fn set(&mut self, x: u32, y: u32, z: u32, block: &str) {
        if x < self.size[0] && y < self.size[1] && z < self.size[2] {
            self.blocks
                .insert((x as u16, y as u16, z as u16), block.to_string());
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn fill(&mut self, x0: u32, y0: u32, z0: u32, x1: u32, y1: u32, z1: u32, block: &str) {
        for y in y0..=y1 {
            for z in z0..=z1 {
                for x in x0..=x1 {
                    self.set(x, y, z, block);
                }
            }
        }
    }

    fn finish(self) -> Schematic {
        let [sx, sy, sz] = self.size;
        let blocks = self.blocks;
        let mut s = Schematic::from_world_blocks(
            self.name,
            IVec3::ZERO,
            IVec3::new(sx as i32 - 1, sy as i32 - 1, sz as i32 - 1),
            |p| {
                blocks
                    .get(&(p.x as u16, p.y as u16, p.z as u16))
                    .cloned()
                    .unwrap_or_else(|| "minecraft:air".to_string())
            },
        );
        s.author = self.author;
        s
    }
}

fn build_stone_archway() -> Schematic {
    let mut b = SchematicBuilder::new("Stone Archway", 7, 6, 3);
    // Cobblestone base plinths on left & right pillars
    for &x in &[0u32, 1, 5, 6] {
        for z in 0..3 {
            b.set(x, 0, z, "minecraft:cobblestone");
        }
    }
    // Stone brick pathway through center
    for x in 2..=4 {
        b.set(x, 0, 1, "minecraft:stone_bricks");
    }
    // Left & right carved pillars (y = 1..=4)
    for y in 1..=4 {
        let mat = if y == 2 {
            "minecraft:mossy_stone_bricks"
        } else {
            "minecraft:stone_bricks"
        };
        b.set(1, y, 1, mat);
        b.set(5, y, 1, mat);
        if y <= 2 {
            b.set(0, y, 1, "minecraft:stone_bricks");
            b.set(6, y, 1, "minecraft:stone_bricks");
        }
    }
    // Decorative pillar brackets & inner arch shoulders
    b.set(2, 4, 1, "minecraft:stone_bricks");
    b.set(4, 4, 1, "minecraft:stone_bricks");
    b.fill(1, 5, 1, 5, 5, 1, "minecraft:stone_bricks");
    b.set(3, 5, 1, "minecraft:chiseled_stone_bricks");
    // Top cornice overhang
    b.set(2, 5, 0, "minecraft:stone_brick_slab");
    b.set(3, 5, 0, "minecraft:stone_brick_slab");
    b.set(4, 5, 0, "minecraft:stone_brick_slab");
    b.set(2, 5, 2, "minecraft:stone_brick_slab");
    b.set(3, 5, 2, "minecraft:stone_brick_slab");
    b.set(4, 5, 2, "minecraft:stone_brick_slab");
    // Hanging warm lanterns flanking the archway
    b.set(2, 3, 1, "minecraft:lantern[hanging=true]");
    b.set(4, 3, 1, "minecraft:lantern[hanging=true]");
    b.finish()
}

fn build_wooden_watchtower() -> Schematic {
    let mut b = SchematicBuilder::new("Wooden Watchtower", 5, 10, 5);
    // Stone brick foundation ring
    b.fill(0, 0, 0, 4, 0, 4, "minecraft:stone_bricks");
    b.fill(1, 0, 1, 3, 0, 3, "minecraft:cobblestone");
    // 4 oak log corner pillars rising to watch deck
    for &(x, z) in &[(0, 0), (4, 0), (0, 4), (4, 4)] {
        for y in 1..=8 {
            b.set(x, y, z, "minecraft:oak_log");
        }
    }
    // Cross-bracing spruce beams at y = 3
    for x in 1..=3 {
        b.set(x, 3, 0, "minecraft:spruce_planks");
        b.set(x, 3, 4, "minecraft:spruce_planks");
    }
    for z in 1..=3 {
        b.set(0, 3, z, "minecraft:spruce_planks");
        b.set(4, 3, z, "minecraft:spruce_planks");
    }
    // Elevated lookout platform at y = 5
    b.fill(0, 5, 0, 4, 5, 4, "minecraft:oak_planks");
    // Battlement railing at y = 6
    for i in 1..=3 {
        b.set(i, 6, 0, "minecraft:oak_fence");
        b.set(i, 6, 4, "minecraft:oak_fence");
        b.set(0, 6, i, "minecraft:oak_fence");
        b.set(4, 6, i, "minecraft:oak_fence");
    }
    // Central climb shaft pillar with lantern
    for y in 1..=5 {
        b.set(2, y, 2, "minecraft:spruce_log");
    }
    // Pitched roof canopy at y = 8..9
    b.fill(0, 8, 0, 4, 8, 4, "minecraft:spruce_planks");
    b.fill(1, 9, 1, 3, 9, 3, "minecraft:spruce_planks");
    b.set(2, 9, 2, "minecraft:glowstone");
    b.set(2, 7, 2, "minecraft:lantern[hanging=true]");
    b.finish()
}

fn build_village_market_stall() -> Schematic {
    let mut b = SchematicBuilder::new("Village Market Stall", 7, 5, 5);
    // Cobblestone floor footprint
    b.fill(0, 0, 0, 6, 0, 4, "minecraft:cobblestone");
    b.fill(1, 0, 1, 5, 0, 3, "minecraft:oak_planks");
    // 4 oak log corner posts
    for &(x, z) in &[(0, 0), (6, 0), (0, 4), (6, 4)] {
        for y in 1..=3 {
            b.set(x, y, z, "minecraft:oak_log");
        }
    }
    // Spruce plank sales counter along front & sides
    for x in 1..=5 {
        b.set(x, 1, 1, "minecraft:spruce_planks");
    }
    b.set(1, 1, 2, "minecraft:oak_planks");
    b.set(5, 1, 2, "minecraft:oak_planks");
    // Goods crates & lanterns on counter
    b.set(1, 2, 1, "minecraft:lantern");
    b.set(5, 2, 1, "minecraft:lantern");
    b.set(3, 1, 3, "minecraft:oak_planks");
    b.set(2, 1, 3, "minecraft:gold_block");
    // Iconic red-and-white striped wool market awning (y = 3..4)
    for x in 0..=6 {
        let wool = if x % 2 == 0 {
            "minecraft:red_wool"
        } else {
            "minecraft:white_wool"
        };
        b.set(x, 3, 0, wool);
        b.set(x, 4, 1, wool);
        b.set(x, 4, 2, wool);
        b.set(x, 4, 3, wool);
        b.set(x, 3, 4, wool);
    }
    b.finish()
}

fn build_campfire_shrine() -> Schematic {
    let mut b = SchematicBuilder::new("Campfire Shrine", 7, 5, 7);
    // Stepped stone brick & mossy dais
    b.fill(0, 0, 0, 6, 0, 6, "minecraft:stone_bricks");
    b.fill(1, 0, 1, 5, 0, 5, "minecraft:mossy_stone_bricks");
    b.fill(2, 1, 2, 4, 1, 4, "minecraft:stone_bricks");
    // Central hearth fire glow
    b.set(3, 1, 3, "minecraft:deepslate_bricks");
    b.set(3, 2, 3, "minecraft:glowstone");
    // 4 carved corner lantern obelisks
    for &(x, z) in &[(1, 1), (5, 1), (1, 5), (5, 5)] {
        b.set(x, 1, z, "minecraft:cobblestone");
        b.set(x, 2, z, "minecraft:stone_bricks");
        b.set(x, 3, z, "minecraft:mossy_stone_bricks");
        b.set(x, 4, z, "minecraft:lantern");
    }
    // 4 cardinal bench / offering slabs
    b.set(3, 1, 0, "minecraft:oak_planks");
    b.set(3, 1, 6, "minecraft:oak_planks");
    b.set(0, 1, 3, "minecraft:oak_planks");
    b.set(6, 1, 3, "minecraft:oak_planks");
    b.finish()
}

// ============================================================================
// BlockState Property Transform & Utility Helpers
// ============================================================================

pub(crate) fn normalize_box_u32((a, b): ([u32; 3], [u32; 3])) -> ([u32; 3], [u32; 3]) {
    (
        [a[0].min(b[0]), a[1].min(b[1]), a[2].min(b[2])],
        [a[0].max(b[0]), a[1].max(b[1]), a[2].max(b[2])],
    )
}

pub(crate) fn point_in_box_u32(p: [u32; 3], lo: [u32; 3], hi: [u32; 3]) -> bool {
    p[0] >= lo[0]
        && p[0] <= hi[0]
        && p[1] >= lo[1]
        && p[1] <= hi[1]
        && p[2] >= lo[2]
        && p[2] <= hi[2]
}

fn is_supported_schematic_path(path: &Path) -> bool {
    let lower = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    lower.ends_with(".mcschematic.json")
        || lower.ends_with(".json")
        || lower.ends_with(".schem")
        || lower.ends_with(".nbt")
}

fn canonicalize_block_ref(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let (name, props) = split_blockstate(trimmed);
    let lower_name = name.to_ascii_lowercase();
    let canonical_name = if lower_name.contains(':') {
        lower_name
    } else {
        format!("minecraft:{lower_name}")
    };
    let lower_props: BTreeMap<String, String> = props
        .into_iter()
        .map(|(k, v)| (k.to_ascii_lowercase(), v.to_ascii_lowercase()))
        .collect();
    join_blockstate(&canonical_name, &lower_props)
}

pub(crate) fn canonical_base_id(raw: &str) -> String {
    let trimmed = raw.trim().to_ascii_lowercase();
    let base = trimmed.split('[').next().unwrap_or(&trimmed).trim();
    if base.is_empty() || base.contains(':') {
        base.to_string()
    } else {
        format!("minecraft:{base}")
    }
}

fn block_matches_query(state: &str, query: &str) -> bool {
    let q = query.trim();
    if q.is_empty() {
        return false;
    }
    if q.contains('[') {
        canonicalize_block_ref(state) == canonicalize_block_ref(q)
    } else {
        canonical_base_id(state) == canonical_base_id(q)
    }
}

pub(crate) fn is_air_state(state: &str) -> bool {
    let trimmed = state.trim();
    if trimmed.is_empty() {
        return true;
    }
    let base = trimmed.split('[').next().unwrap_or(trimmed);
    matches!(
        base,
        "minecraft:air" | "air" | "minecraft:cave_air" | "minecraft:void_air"
    )
}

fn slugify_schematic_id(name: &str) -> String {
    let mut out = String::new();
    let mut prev_underscore = false;
    for ch in name.trim().to_ascii_lowercase().chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch);
            prev_underscore = false;
        } else if !prev_underscore && !out.is_empty() {
            out.push('_');
            prev_underscore = true;
        }
    }
    let trimmed = out.trim_matches('_');
    if trimmed.is_empty() {
        "schematic".to_string()
    } else {
        trimmed.to_string()
    }
}

fn clean_schematic_stem(path: &Path) -> String {
    let fname = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or_default();
    let stripped = fname
        .strip_suffix(".mcschematic.json")
        .or_else(|| fname.strip_suffix(".schem"))
        .or_else(|| fname.strip_suffix(".nbt"))
        .or_else(|| fname.strip_suffix(".json"))
        .unwrap_or(fname);
    stripped.replace('_', " ").trim().to_string()
}

pub(crate) fn split_blockstate(state: &str) -> (String, BTreeMap<String, String>) {
    let trimmed = state.trim();
    let Some(bracket) = trimmed.find('[') else {
        return (trimmed.to_string(), BTreeMap::new());
    };
    let name = trimmed[..bracket].trim().to_string();
    let inner = trimmed[bracket + 1..].trim_end_matches(']');
    let mut props = BTreeMap::new();
    for pair in inner.split(',') {
        if let Some((k, v)) = pair.split_once('=') {
            let kt = k.trim();
            let vt = v.trim();
            if !kt.is_empty() && !vt.is_empty() {
                props.insert(kt.to_string(), vt.to_string());
            }
        }
    }
    (name, props)
}

pub(crate) fn join_blockstate(name: &str, props: &BTreeMap<String, String>) -> String {
    if props.is_empty() {
        return name.to_string();
    }
    let mut out = String::from(name);
    out.push('[');
    for (i, (k, v)) in props.iter().enumerate() {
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

const CARDINAL_ORDER: [&str; 4] = ["north", "east", "south", "west"];

fn rotate_cardinal_cw(dir: &str, turns: u8) -> Option<&'static str> {
    let pos = CARDINAL_ORDER.iter().position(|&d| d == dir)?;
    Some(CARDINAL_ORDER[(pos + usize::from(turns % 4)) % 4])
}

fn flip_cardinal(dir: &str, flip_x: bool, flip_z: bool) -> Option<&'static str> {
    match dir {
        "east" => Some(if flip_x { "west" } else { "east" }),
        "west" => Some(if flip_x { "east" } else { "west" }),
        "north" => Some(if flip_z { "south" } else { "north" }),
        "south" => Some(if flip_z { "north" } else { "south" }),
        _ => None,
    }
}

fn rotate_rail_shape_cw_once(shape: &str) -> Option<&'static str> {
    match shape {
        "north_south" => Some("east_west"),
        "east_west" => Some("north_south"),
        "ascending_north" => Some("ascending_east"),
        "ascending_east" => Some("ascending_south"),
        "ascending_south" => Some("ascending_west"),
        "ascending_west" => Some("ascending_north"),
        "south_east" => Some("south_west"),
        "south_west" => Some("north_west"),
        "north_west" => Some("north_east"),
        "north_east" => Some("south_east"),
        _ => None,
    }
}

fn flip_rail_shape_x(shape: &str) -> Option<&'static str> {
    match shape {
        "north_south" => Some("north_south"),
        "east_west" => Some("east_west"),
        "ascending_north" => Some("ascending_north"),
        "ascending_south" => Some("ascending_south"),
        "ascending_east" => Some("ascending_west"),
        "ascending_west" => Some("ascending_east"),
        "south_east" => Some("south_west"),
        "south_west" => Some("south_east"),
        "north_east" => Some("north_west"),
        "north_west" => Some("north_east"),
        _ => None,
    }
}

fn flip_rail_shape_z(shape: &str) -> Option<&'static str> {
    match shape {
        "north_south" => Some("north_south"),
        "east_west" => Some("east_west"),
        "ascending_east" => Some("ascending_east"),
        "ascending_west" => Some("ascending_west"),
        "ascending_north" => Some("ascending_south"),
        "ascending_south" => Some("ascending_north"),
        "south_east" => Some("north_east"),
        "north_east" => Some("south_east"),
        "south_west" => Some("north_west"),
        "north_west" => Some("south_west"),
        _ => None,
    }
}

fn rotate_orientation_cw(orientation: &str, turns: u8) -> Option<String> {
    let (front, top) = orientation.split_once('_')?;
    let rot_part = |part: &str| -> Option<&'static str> {
        match part {
            "up" => Some("up"),
            "down" => Some("down"),
            other => rotate_cardinal_cw(other, turns),
        }
    };
    let nf = rot_part(front)?;
    let nt = rot_part(top)?;
    Some(format!("{nf}_{nt}"))
}

fn flip_orientation(orientation: &str, flip_x: bool, flip_z: bool) -> Option<String> {
    let (front, top) = orientation.split_once('_')?;
    let flip_part = |part: &str| -> Option<&'static str> {
        match part {
            "up" => Some("up"),
            "down" => Some("down"),
            other => flip_cardinal(other, flip_x, flip_z),
        }
    };
    let nf = flip_part(front)?;
    let nt = flip_part(top)?;
    Some(format!("{nf}_{nt}"))
}

/// Rotates all directional Minecraft BlockState properties clockwise around `+Y` by `quarter_turns` (`0..4`).
/// Supports `facing`, `axis`, `rotation` (`0..=15`), rail `shape`, cardinal connection keys
/// (`north`/`east`/`south`/`west`), and jigsaw/crafter `orientation`.
pub fn rotate_blockstate_cw(state: &str, quarter_turns: u8) -> String {
    let turns = quarter_turns % 4;
    if turns == 0 || !state.contains('[') {
        return state.to_string();
    }
    let (name, mut props) = split_blockstate(state);

    if let Some(facing) = props.get_mut("facing")
        && let Some(next) = rotate_cardinal_cw(facing.as_str(), turns)
    {
        *facing = next.to_string();
    }

    if turns % 2 == 1
        && let Some(axis) = props.get_mut("axis")
    {
        if axis == "x" {
            *axis = "z".to_string();
        } else if axis == "z" {
            *axis = "x".to_string();
        }
    }

    if let Some(rot) = props.get_mut("rotation")
        && let Ok(r) = rot.parse::<i32>()
        && (0..=15).contains(&r)
    {
        let next = (r + i32::from(turns) * 4).rem_euclid(16);
        *rot = next.to_string();
    }

    if let Some(shape) = props.get_mut("shape") {
        let mut cur = shape.as_str();
        let mut matched = false;
        for _ in 0..turns {
            if let Some(next) = rotate_rail_shape_cw_once(cur) {
                cur = next;
                matched = true;
            } else {
                matched = false;
                break;
            }
        }
        if matched {
            *shape = cur.to_string();
        }
    }

    if let Some(orientation) = props.get_mut("orientation")
        && let Some(next) = rotate_orientation_cw(orientation.as_str(), turns)
    {
        *orientation = next;
    }

    // Permute cardinal connection keys (`north`, `east`, `south`, `west`) used by fences, panes,
    // walls, redstone dust, vines, etc.
    let mut cardinal_vals: Vec<(usize, String)> = Vec::new();
    for (idx, &key) in CARDINAL_ORDER.iter().enumerate() {
        if let Some(val) = props.remove(key) {
            cardinal_vals.push((idx, val));
        }
    }
    for (idx, val) in cardinal_vals {
        let new_key = CARDINAL_ORDER[(idx + usize::from(turns)) % 4];
        props.insert(new_key.to_string(), val);
    }

    join_blockstate(&name, &props)
}

/// Mirrors all directional Minecraft BlockState properties across X (`east<->west`) and/or Z (`north<->south`).
/// Supports `facing`, `rotation` (`0..=15`), `hinge` (`left<->right` on odd horizontal flips `flip_x ^ flip_z`),
/// rail & stair `shape`, cardinal connection keys (`north`/`east`/`south`/`west`), and `orientation`.
pub fn flip_blockstate(state: &str, flip_x: bool, flip_z: bool) -> String {
    if (!flip_x && !flip_z) || !state.contains('[') {
        return state.to_string();
    }
    let (name, mut props) = split_blockstate(state);

    if let Some(facing) = props.get_mut("facing")
        && let Some(next) = flip_cardinal(facing.as_str(), flip_x, flip_z)
    {
        *facing = next.to_string();
    }

    if let Some(rot) = props.get_mut("rotation")
        && let Ok(mut r) = rot.parse::<i32>()
        && (0..=15).contains(&r)
    {
        if flip_x {
            r = (16 - r).rem_euclid(16);
        }
        if flip_z {
            r = (8 - r).rem_euclid(16);
        }
        *rot = r.to_string();
    }

    // Any single mirror (flip_x ^ flip_z) reverses 2D handedness, flipping door hinges & stair corner shapes.
    // Flipping both X and Z is a 180° rigid rotation and preserves handedness.
    let odd_flip = flip_x ^ flip_z;
    if odd_flip && let Some(hinge) = props.get_mut("hinge") {
        if hinge == "left" {
            *hinge = "right".to_string();
        } else if hinge == "right" {
            *hinge = "left".to_string();
        }
    }

    if let Some(shape) = props.get_mut("shape") {
        let mut cur = shape.as_str();
        let mut is_rail = false;
        if flip_x && let Some(next) = flip_rail_shape_x(cur) {
            cur = next;
            is_rail = true;
        }
        if flip_z && let Some(next) = flip_rail_shape_z(cur) {
            cur = next;
            is_rail = true;
        }
        if is_rail {
            *shape = cur.to_string();
        } else if odd_flip {
            match shape.as_str() {
                "inner_left" => *shape = "inner_right".to_string(),
                "inner_right" => *shape = "inner_left".to_string(),
                "outer_left" => *shape = "outer_right".to_string(),
                "outer_right" => *shape = "outer_left".to_string(),
                _ => {}
            }
        }
    }

    if let Some(orientation) = props.get_mut("orientation")
        && let Some(next) = flip_orientation(orientation.as_str(), flip_x, flip_z)
    {
        *orientation = next;
    }

    if flip_x {
        let east = props.remove("east");
        let west = props.remove("west");
        if let Some(val) = east {
            props.insert("west".to_string(), val);
        }
        if let Some(val) = west {
            props.insert("east".to_string(), val);
        }
    }
    if flip_z {
        let north = props.remove("north");
        let south = props.remove("south");
        if let Some(val) = north {
            props.insert("south".to_string(), val);
        }
        if let Some(val) = south {
            props.insert("north".to_string(), val);
        }
    }

    join_blockstate(&name, &props)
}

// ============================================================================
// Pure-Safe Big-Endian Minecraft NBT & Gzip + Sponge VarInt Codec
// ============================================================================

const TAG_END: u8 = 0;
const TAG_BYTE: u8 = 1;
const TAG_SHORT: u8 = 2;
const TAG_INT: u8 = 3;
const TAG_LONG: u8 = 4;
const TAG_FLOAT: u8 = 5;
const TAG_DOUBLE: u8 = 6;
const TAG_BYTE_ARRAY: u8 = 7;
const TAG_STRING: u8 = 8;
const TAG_LIST: u8 = 9;
const TAG_COMPOUND: u8 = 10;
const TAG_INT_ARRAY: u8 = 11;
const TAG_LONG_ARRAY: u8 = 12;

#[derive(Clone, Debug)]
enum NbtTag {
    Byte(i8),
    Short(i16),
    Int(i32),
    Long(i64),
    Float(f32),
    Double(f64),
    ByteArray(Vec<u8>),
    String(String),
    List { elem_type: u8, items: Vec<NbtTag> },
    Compound(BTreeMap<String, NbtTag>),
    IntArray(Vec<i32>),
    LongArray(Vec<i64>),
}

impl NbtTag {
    fn tag_id(&self) -> u8 {
        match self {
            Self::Byte(_) => TAG_BYTE,
            Self::Short(_) => TAG_SHORT,
            Self::Int(_) => TAG_INT,
            Self::Long(_) => TAG_LONG,
            Self::Float(_) => TAG_FLOAT,
            Self::Double(_) => TAG_DOUBLE,
            Self::ByteArray(_) => TAG_BYTE_ARRAY,
            Self::String(_) => TAG_STRING,
            Self::List { .. } => TAG_LIST,
            Self::Compound(_) => TAG_COMPOUND,
            Self::IntArray(_) => TAG_INT_ARRAY,
            Self::LongArray(_) => TAG_LONG_ARRAY,
        }
    }

    fn as_compound(&self) -> Option<&BTreeMap<String, NbtTag>> {
        match self {
            Self::Compound(m) => Some(m),
            _ => None,
        }
    }

    fn as_list(&self) -> Option<&[NbtTag]> {
        match self {
            Self::List { items, .. } => Some(items),
            _ => None,
        }
    }

    fn as_string(&self) -> Option<&str> {
        match self {
            Self::String(s) => Some(s),
            _ => None,
        }
    }

    fn as_byte_array(&self) -> Option<&[u8]> {
        match self {
            Self::ByteArray(b) => Some(b),
            _ => None,
        }
    }

    fn as_int_like(&self) -> Option<i32> {
        match *self {
            Self::Byte(v) => Some(i32::from(v)),
            Self::Short(v) => Some(i32::from(v)),
            Self::Int(v) => Some(v),
            Self::Long(v) => i32::try_from(v).ok(),
            _ => None,
        }
    }
}

fn gzip_compress(raw: &[u8]) -> Result<Vec<u8>, String> {
    let mut enc = GzEncoder::new(Vec::new(), Compression::default());
    enc.write_all(raw)
        .map_err(|e| format!("gzip write error: {e}"))?;
    enc.finish()
        .map_err(|e| format!("gzip finish error: {e}"))
}

fn maybe_gunzip(bytes: &[u8]) -> Result<Vec<u8>, String> {
    if bytes.len() >= 2 && bytes[0] == 0x1F && bytes[1] == 0x8B {
        let mut dec = GzDecoder::new(bytes);
        let mut out = Vec::new();
        dec.read_to_end(&mut out)
            .map_err(|e| format!("gzip decode error: {e}"))?;
        Ok(out)
    } else {
        Ok(bytes.to_vec())
    }
}

fn write_varint_u32(mut value: u32, out: &mut Vec<u8>) {
    loop {
        if (value & !0x7F) == 0 {
            out.push(value as u8);
            return;
        }
        out.push(((value & 0x7F) as u8) | 0x80);
        value >>= 7;
    }
}

fn read_varint_u32(data: &[u8], cursor: &mut usize) -> Result<u32, String> {
    let mut result = 0u32;
    let mut shift = 0u32;
    for _ in 0..5 {
        let byte = *data
            .get(*cursor)
            .ok_or_else(|| "unexpected EOF reading Sponge BlockData varint".to_string())?;
        *cursor += 1;
        result |= u32::from(byte & 0x7F) << shift;
        if (byte & 0x80) == 0 {
            return Ok(result);
        }
        shift += 7;
    }
    Err("malformed varint (>5 bytes) in Sponge BlockData".to_string())
}

fn write_nbt_string(s: &str, out: &mut Vec<u8>) -> Result<(), String> {
    let bytes = s.as_bytes();
    let len = u16::try_from(bytes.len())
        .map_err(|_| format!("NBT string exceeds 65535 bytes: {}", bytes.len()))?;
    out.extend_from_slice(&len.to_be_bytes());
    out.extend_from_slice(bytes);
    Ok(())
}

fn write_nbt_payload(tag: &NbtTag, out: &mut Vec<u8>) -> Result<(), String> {
    match tag {
        NbtTag::Byte(v) => out.push(*v as u8),
        NbtTag::Short(v) => out.extend_from_slice(&v.to_be_bytes()),
        NbtTag::Int(v) => out.extend_from_slice(&v.to_be_bytes()),
        NbtTag::Long(v) => out.extend_from_slice(&v.to_be_bytes()),
        NbtTag::Float(v) => out.extend_from_slice(&v.to_be_bytes()),
        NbtTag::Double(v) => out.extend_from_slice(&v.to_be_bytes()),
        NbtTag::ByteArray(bytes) => {
            let len = i32::try_from(bytes.len())
                .map_err(|_| "NBT ByteArray exceeds i32::MAX".to_string())?;
            out.extend_from_slice(&len.to_be_bytes());
            out.extend_from_slice(bytes);
        }
        NbtTag::String(s) => write_nbt_string(s, out)?,
        NbtTag::List { elem_type, items } => {
            let elem_id = if items.is_empty() {
                *elem_type
            } else {
                items[0].tag_id()
            };
            out.push(elem_id);
            let len = i32::try_from(items.len())
                .map_err(|_| "NBT List exceeds i32::MAX".to_string())?;
            out.extend_from_slice(&len.to_be_bytes());
            for item in items {
                write_nbt_payload(item, out)?;
            }
        }
        NbtTag::Compound(map) => {
            for (name, val) in map {
                out.push(val.tag_id());
                write_nbt_string(name, out)?;
                write_nbt_payload(val, out)?;
            }
            out.push(TAG_END);
        }
        NbtTag::IntArray(vals) => {
            let len = i32::try_from(vals.len())
                .map_err(|_| "NBT IntArray exceeds i32::MAX".to_string())?;
            out.extend_from_slice(&len.to_be_bytes());
            for v in vals {
                out.extend_from_slice(&v.to_be_bytes());
            }
        }
        NbtTag::LongArray(vals) => {
            let len = i32::try_from(vals.len())
                .map_err(|_| "NBT LongArray exceeds i32::MAX".to_string())?;
            out.extend_from_slice(&len.to_be_bytes());
            for v in vals {
                out.extend_from_slice(&v.to_be_bytes());
            }
        }
    }
    Ok(())
}

fn write_nbt_root(root_name: &str, root: &NbtTag, out: &mut Vec<u8>) -> Result<(), String> {
    out.push(root.tag_id());
    write_nbt_string(root_name, out)?;
    write_nbt_payload(root, out)
}

struct NbtReader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> NbtReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }

    fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        let end = self
            .pos
            .checked_add(n)
            .ok_or_else(|| "NBT offset overflow".to_string())?;
        if end > self.data.len() {
            return Err(format!(
                "unexpected EOF reading {n} NBT byte(s) at offset {}",
                self.pos
            ));
        }
        let slice = &self.data[self.pos..end];
        self.pos = end;
        Ok(slice)
    }

    fn read_u8(&mut self) -> Result<u8, String> {
        Ok(self.take(1)?[0])
    }

    fn read_i16(&mut self) -> Result<i16, String> {
        let b = self.take(2)?;
        Ok(i16::from_be_bytes([b[0], b[1]]))
    }

    fn read_u16(&mut self) -> Result<u16, String> {
        let b = self.take(2)?;
        Ok(u16::from_be_bytes([b[0], b[1]]))
    }

    fn read_i32(&mut self) -> Result<i32, String> {
        let b = self.take(4)?;
        Ok(i32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn read_i64(&mut self) -> Result<i64, String> {
        let b = self.take(8)?;
        Ok(i64::from_be_bytes([
            b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
        ]))
    }

    fn read_f32(&mut self) -> Result<f32, String> {
        let b = self.take(4)?;
        Ok(f32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn read_f64(&mut self) -> Result<f64, String> {
        let b = self.take(8)?;
        Ok(f64::from_be_bytes([
            b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
        ]))
    }

    fn read_string(&mut self) -> Result<String, String> {
        let len = usize::from(self.read_u16()?);
        let bytes = self.take(len)?;
        Ok(String::from_utf8_lossy(bytes).into_owned())
    }

    fn read_payload(&mut self, tag_id: u8, depth: usize) -> Result<NbtTag, String> {
        if depth > 64 {
            return Err("NBT nesting depth exceeded limit".to_string());
        }
        match tag_id {
            TAG_BYTE => Ok(NbtTag::Byte(self.read_u8()? as i8)),
            TAG_SHORT => Ok(NbtTag::Short(self.read_i16()?)),
            TAG_INT => Ok(NbtTag::Int(self.read_i32()?)),
            TAG_LONG => Ok(NbtTag::Long(self.read_i64()?)),
            TAG_FLOAT => Ok(NbtTag::Float(self.read_f32()?)),
            TAG_DOUBLE => Ok(NbtTag::Double(self.read_f64()?)),
            TAG_BYTE_ARRAY => {
                let len = self.read_i32()?;
                if len < 0 {
                    return Err(format!("negative NBT ByteArray length: {len}"));
                }
                let bytes = self.take(len as usize)?.to_vec();
                Ok(NbtTag::ByteArray(bytes))
            }
            TAG_STRING => Ok(NbtTag::String(self.read_string()?)),
            TAG_LIST => {
                let elem_type = self.read_u8()?;
                let len = self.read_i32()?;
                if len < 0 {
                    return Err(format!("negative NBT List length: {len}"));
                }
                let mut items = Vec::with_capacity((len as usize).min(65536));
                for _ in 0..len {
                    items.push(self.read_payload(elem_type, depth + 1)?);
                }
                Ok(NbtTag::List { elem_type, items })
            }
            TAG_COMPOUND => {
                let mut map = BTreeMap::new();
                loop {
                    let next_id = self.read_u8()?;
                    if next_id == TAG_END {
                        break;
                    }
                    let name = self.read_string()?;
                    let val = self.read_payload(next_id, depth + 1)?;
                    map.insert(name, val);
                }
                Ok(NbtTag::Compound(map))
            }
            TAG_INT_ARRAY => {
                let len = self.read_i32()?;
                if len < 0 {
                    return Err(format!("negative NBT IntArray length: {len}"));
                }
                let mut vals = Vec::with_capacity((len as usize).min(65536));
                for _ in 0..len {
                    vals.push(self.read_i32()?);
                }
                Ok(NbtTag::IntArray(vals))
            }
            TAG_LONG_ARRAY => {
                let len = self.read_i32()?;
                if len < 0 {
                    return Err(format!("negative NBT LongArray length: {len}"));
                }
                let mut vals = Vec::with_capacity((len as usize).min(65536));
                for _ in 0..len {
                    vals.push(self.read_i64()?);
                }
                Ok(NbtTag::LongArray(vals))
            }
            other => Err(format!("unknown NBT tag id {other}")),
        }
    }
}

fn read_nbt_root(raw: &[u8]) -> Result<(String, NbtTag), String> {
    let mut reader = NbtReader::new(raw);
    let root_id = reader.read_u8()?;
    if root_id != TAG_COMPOUND {
        return Err(format!(
            "expected root TAG_Compound (10), got tag id {root_id}"
        ));
    }
    let name = reader.read_string()?;
    let tag = reader.read_payload(root_id, 0)?;
    Ok((name, tag))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    fn edits_set(s: &Schematic) -> HashSet<(IVec3, String)> {
        s.to_world_edits(IVec3::ZERO, true).into_iter().collect()
    }

    #[test]
    fn rotation_and_flip_symmetry_preserve_voxels_and_blockstate_directions() {
        let mut b = SchematicBuilder::new("Asym Gate", 4, 3, 2);
        b.set(0, 0, 0, "minecraft:stone_bricks");
        b.set(3, 0, 1, "minecraft:oak_stairs[facing=north]");
        b.set(1, 2, 0, "minecraft:oak_log[axis=x]");
        b.set(2, 1, 1, "minecraft:lantern[hanging=true]");
        let orig = b.finish();

        // 1 CW turn swaps X/Z dimensions and rotates facing=north -> east, axis=x -> z
        let r1 = orig.rotated_cw(1);
        assert_eq!(r1.size, [2, 3, 4]);
        let r1_edits = edits_set(&r1);
        assert!(r1_edits.contains(&(IVec3::new(0, 0, 3), "minecraft:oak_stairs[facing=east]".into())));
        assert!(r1_edits.contains(&(IVec3::new(1, 2, 1), "minecraft:oak_log[axis=z]".into())));

        // 4 CW turns return exact original coordinates and blockstates
        let r4 = orig
            .rotated_cw(1)
            .rotated_cw(1)
            .rotated_cw(1)
            .rotated_cw(1);
        assert_eq!(r4.size, orig.size);
        assert_eq!(edits_set(&r4), edits_set(&orig));

        // Flip X twice and Flip Z twice are exact identities
        let fx2 = orig.flipped(true, false).flipped(true, false);
        assert_eq!(edits_set(&fx2), edits_set(&orig));
        let fz = orig.flipped(false, true);
        assert!(edits_set(&fz).contains(&(
            IVec3::new(3, 0, 0),
            "minecraft:oak_stairs[facing=south]".into()
        )));
        let fz2 = fz.flipped(false, true);
        assert_eq!(edits_set(&fz2), edits_set(&orig));

        // skip_air=false emits full bounding box volume
        let dense_edits = orig.to_world_edits(IVec3::new(10, 64, -5), false);
        assert_eq!(dense_edits.len(), 4 * 3 * 2);
    }

    #[test]
    fn json_roundtrip_preserves_schematic_verbatim() {
        let lib = SchematicLibrary::with_starters();
        let archway = &lib.items[0];
        let json = archway.to_json_pretty().expect("json encode");
        let back = Schematic::from_json(&json).expect("json decode");
        assert_eq!(&back, archway);
    }

    #[test]
    fn sponge_schem_gzipped_nbt_roundtrip_including_multibyte_varint_palette() {
        let lib = SchematicLibrary::with_starters();
        let stall = &lib.items[2];
        let bytes = stall.to_sponge_schem_bytes().expect("encode .schem");
        // Confirm real gzip magic header
        assert_eq!(&bytes[0..2], &[0x1F, 0x8B]);

        let decoded = Schematic::from_sponge_schem_bytes(&bytes).expect("decode .schem");
        assert_eq!(decoded.name, stall.name);
        assert_eq!(decoded.author, stall.author);
        assert_eq!(decoded.size, stall.size);
        assert_eq!(decoded.block_count(), stall.block_count());
        assert_eq!(edits_set(&decoded), edits_set(stall));

        // Also exercise multi-byte VarInt palette indices (> 127 distinct block states)
        let mut big = SchematicBuilder::new("Large Palette", 140, 1, 1);
        for x in 0..140u32 {
            big.set(x, 0, 0, &format!("minecraft:custom_block_{x}[variant={x}]"));
        }
        let big_s = big.finish();
        let big_bytes = big_s.to_sponge_schem_bytes().expect("encode big .schem");
        let big_back = Schematic::from_sponge_schem_bytes(&big_bytes).expect("decode big .schem");
        assert_eq!(big_back.block_count(), 140);
        assert_eq!(edits_set(&big_back), edits_set(&big_s));
    }

    #[test]
    fn minecraft_structure_nbt_gzipped_roundtrip_with_properties() {
        let lib = SchematicLibrary::with_starters();
        let archway = &lib.items[0];
        let bytes = archway
            .to_mc_structure_nbt_bytes()
            .expect("encode structure .nbt");
        assert_eq!(&bytes[0..2], &[0x1F, 0x8B]);

        let decoded =
            Schematic::from_mc_structure_nbt_bytes(&bytes).expect("decode structure .nbt");
        assert_eq!(decoded.size, archway.size);
        assert_eq!(decoded.block_count(), archway.block_count());
        assert_eq!(edits_set(&decoded), edits_set(archway));
        // Verify BlockState properties (`hanging=true`) survived NBT Properties compound
        assert!(decoded
            .palette
            .iter()
            .any(|s| s == "minecraft:lantern[hanging=true]"));
    }

    #[test]
    fn starter_library_and_path_autodetect_import_export_work_end_to_end() {
        let mut lib = SchematicLibrary::with_starters();
        assert_eq!(lib.items.len(), 4);
        assert_eq!(lib.items[0].name, "Stone Archway");
        assert_eq!(lib.items[1].name, "Wooden Watchtower");
        assert_eq!(lib.items[2].name, "Village Market Stall");
        assert_eq!(lib.items[3].name, "Campfire Shrine");
        for item in &lib.items {
            assert!(
                item.block_count() >= 20,
                "starter schematic '{}' should have rich geometry, got {}",
                item.name,
                item.block_count()
            );
        }

        let tmp = std::env::temp_dir().join("mc_rust_studio_schematics_test");
        let _ = std::fs::remove_dir_all(&tmp);
        let sample = lib.selected_schematic().expect("selected").clone();

        for ext in ["test.mcschematic.json", "test.schem", "test.nbt"] {
            let p = tmp.join(ext);
            sample.export_to_path(&p).expect("export");
            let loaded = Schematic::import_from_path(&p).expect("import");
            assert_eq!(loaded.size, sample.size, "size mismatch for {ext}");
            assert_eq!(edits_set(&loaded), edits_set(&sample), "voxels mismatch for {ext}");
        }
        let _ = std::fs::remove_dir_all(&tmp);

        // Library management: add_or_replace & remove_selected
        let custom = Schematic::from_world_blocks(
            "Tiny Pillar",
            IVec3::ZERO,
            IVec3::new(0, 2, 0),
            |_| "minecraft:gold_block".to_string(),
        );
        let idx = lib.add_or_replace(custom);
        assert_eq!(idx, 4);
        assert_eq!(lib.selected_schematic().unwrap().name, "Tiny Pillar");
        let removed = lib.remove_selected().expect("removed");
        assert_eq!(removed.name, "Tiny Pillar");
        assert_eq!(lib.items.len(), 4);
        assert_eq!(lib.scopes.len(), 4);
    }

    #[test]
    fn full_blockstate_rotation_and_flip_cover_rails_signs_fences_walls_doors_and_orientation() {
        // 1. Signs / banners / skulls: rotation 0..=15
        assert_eq!(
            rotate_blockstate_cw("minecraft:oak_sign[rotation=0,waterlogged=false]", 1),
            "minecraft:oak_sign[rotation=4,waterlogged=false]"
        );
        assert_eq!(
            rotate_blockstate_cw("minecraft:oak_sign[rotation=14]", 1),
            "minecraft:oak_sign[rotation=2]"
        );
        assert_eq!(
            flip_blockstate("minecraft:oak_sign[rotation=2]", true, false),
            "minecraft:oak_sign[rotation=14]"
        );
        assert_eq!(
            flip_blockstate("minecraft:oak_sign[rotation=2]", false, true),
            "minecraft:oak_sign[rotation=6]"
        );
        for r in 0..=15 {
            let s = format!("minecraft:oak_sign[rotation={r}]");
            assert_eq!(rotate_blockstate_cw(&s, 4), s);
            assert_eq!(flip_blockstate(&flip_blockstate(&s, true, false), true, false), s);
            assert_eq!(flip_blockstate(&flip_blockstate(&s, false, true), false, true), s);
            assert_eq!(
                flip_blockstate(&s, true, true),
                rotate_blockstate_cw(&s, 2),
                "flip_x + flip_z must equal CW 180° for rotation={r}"
            );
        }

        // 2. Doors: facing + hinge (odd flip reverses hinge; both flips or CW preserve hinge)
        let door = "minecraft:oak_door[facing=north,half=lower,hinge=left,open=false]";
        assert_eq!(
            rotate_blockstate_cw(door, 1),
            "minecraft:oak_door[facing=east,half=lower,hinge=left,open=false]"
        );
        assert_eq!(
            flip_blockstate(door, true, false),
            "minecraft:oak_door[facing=north,half=lower,hinge=right,open=false]"
        );
        assert_eq!(
            flip_blockstate(door, false, true),
            "minecraft:oak_door[facing=south,half=lower,hinge=right,open=false]"
        );
        assert_eq!(
            flip_blockstate(door, true, true),
            "minecraft:oak_door[facing=south,half=lower,hinge=left,open=false]"
        );
        assert_eq!(flip_blockstate(door, true, true), rotate_blockstate_cw(door, 2));

        // 3. Rails: all 10 shapes
        let all_rails = [
            "north_south",
            "east_west",
            "ascending_north",
            "ascending_east",
            "ascending_south",
            "ascending_west",
            "south_east",
            "south_west",
            "north_west",
            "north_east",
        ];
        assert_eq!(
            rotate_blockstate_cw("minecraft:rail[shape=north_south]", 1),
            "minecraft:rail[shape=east_west]"
        );
        assert_eq!(
            rotate_blockstate_cw("minecraft:rail[shape=ascending_north]", 1),
            "minecraft:rail[shape=ascending_east]"
        );
        assert_eq!(
            rotate_blockstate_cw("minecraft:rail[shape=south_east]", 1),
            "minecraft:rail[shape=south_west]"
        );
        assert_eq!(
            flip_blockstate("minecraft:rail[shape=south_east]", true, false),
            "minecraft:rail[shape=south_west]"
        );
        assert_eq!(
            flip_blockstate("minecraft:rail[shape=south_east]", false, true),
            "minecraft:rail[shape=north_east]"
        );
        assert_eq!(
            flip_blockstate("minecraft:rail[shape=ascending_east]", true, false),
            "minecraft:rail[shape=ascending_west]"
        );
        assert_eq!(
            flip_blockstate("minecraft:rail[shape=ascending_north]", false, true),
            "minecraft:rail[shape=ascending_south]"
        );
        for shape in all_rails {
            let s = format!("minecraft:rail[shape={shape}]");
            assert_eq!(rotate_blockstate_cw(&s, 4), s);
            assert_eq!(flip_blockstate(&flip_blockstate(&s, true, false), true, false), s);
            assert_eq!(flip_blockstate(&flip_blockstate(&s, false, true), false, true), s);
            assert_eq!(
                flip_blockstate(&s, true, true),
                rotate_blockstate_cw(&s, 2),
                "flip_x + flip_z must equal CW 180° for rail shape={shape}"
            );
        }

        // 4. Cardinal connection properties: fences, walls, redstone dust
        let fence = "minecraft:oak_fence[east=false,north=true,south=false,west=false]";
        assert_eq!(
            rotate_blockstate_cw(fence, 1),
            "minecraft:oak_fence[east=true,north=false,south=false,west=false]"
        );
        let wall = "minecraft:cobblestone_wall[east=tall,north=low,south=none,up=true,west=none]";
        assert_eq!(
            rotate_blockstate_cw(wall, 1),
            "minecraft:cobblestone_wall[east=low,north=none,south=tall,up=true,west=none]"
        );
        assert_eq!(
            flip_blockstate(wall, true, false),
            "minecraft:cobblestone_wall[east=none,north=low,south=none,up=true,west=tall]"
        );
        assert_eq!(
            flip_blockstate(wall, false, true),
            "minecraft:cobblestone_wall[east=tall,north=none,south=low,up=true,west=none]"
        );
        assert_eq!(flip_blockstate(wall, true, true), rotate_blockstate_cw(wall, 2));

        let dust = "minecraft:redstone_wire[east=up,north=side,power=7,south=none,west=none]";
        assert_eq!(
            rotate_blockstate_cw(dust, 1),
            "minecraft:redstone_wire[east=side,north=none,power=7,south=up,west=none]"
        );

        // 5. Jigsaw / crafter orientation (all 12 FrontAndTop states)
        let all_orientations = [
            "north_up",
            "east_up",
            "south_up",
            "west_up",
            "up_north",
            "up_east",
            "up_south",
            "up_west",
            "down_north",
            "down_east",
            "down_south",
            "down_west",
        ];
        assert_eq!(
            rotate_blockstate_cw("minecraft:jigsaw[orientation=north_up]", 1),
            "minecraft:jigsaw[orientation=east_up]"
        );
        assert_eq!(
            rotate_blockstate_cw("minecraft:crafter[orientation=up_north]", 1),
            "minecraft:crafter[orientation=up_east]"
        );
        assert_eq!(
            flip_blockstate("minecraft:crafter[orientation=down_east]", true, false),
            "minecraft:crafter[orientation=down_west]"
        );
        for ori in all_orientations {
            let s = format!("minecraft:jigsaw[orientation={ori}]");
            assert_eq!(rotate_blockstate_cw(&s, 4), s);
            assert_eq!(flip_blockstate(&flip_blockstate(&s, true, false), true, false), s);
            assert_eq!(flip_blockstate(&flip_blockstate(&s, false, true), false, true), s);
            assert_eq!(
                flip_blockstate(&s, true, true),
                rotate_blockstate_cw(&s, 2),
                "flip_x + flip_z must equal CW 180° for orientation={ori}"
            );
        }
    }

    #[test]
    fn schematic_mutation_queries_replace_trim_and_subregion_work() {
        let mut s = Schematic::empty("Workshop", [2, 2, 2]);
        assert_eq!(s.id, "workshop");
        assert_eq!(s.block_count(), 0);
        assert_eq!(s.voxel_at(0, 0, 0), None);

        // Insert voxels beyond initial size -> expands size automatically
        s.set_voxel(2, 1, 3, Some("minecraft:stone_bricks"));
        s.set_voxel(3, 1, 3, Some("minecraft:stone_bricks"));
        s.set_voxel(3, 2, 3, Some("minecraft:lantern[hanging=true]"));
        s.set_voxel(4, 2, 4, Some("minecraft:oak_stairs[facing=east]"));
        assert_eq!(s.size, [5, 3, 5]);
        assert_eq!(s.block_count(), 4);
        assert_eq!(s.voxel_at(2, 1, 3), Some("minecraft:stone_bricks"));

        // Overwrite & erase via None and minecraft:air
        s.set_voxel(2, 1, 3, Some("minecraft:cobblestone"));
        assert_eq!(s.voxel_at(2, 1, 3), Some("minecraft:cobblestone"));
        s.set_voxel(2, 1, 3, Some("minecraft:air"));
        assert_eq!(s.voxel_at(2, 1, 3), None);
        assert_eq!(s.block_count(), 3);
        s.set_voxel(2, 1, 3, Some("minecraft:stone_bricks"));
        s.set_voxel(2, 1, 3, None);
        assert_eq!(s.voxel_at(2, 1, 3), None);

        // Layer counts before trim
        assert_eq!(s.layer_counts(), vec![0, 1, 2]);

        // Trim bounds shifts min corner (3,1,3) -> (0,0,0) and tightens size to [2,2,2]
        s.trim_bounds();
        assert_eq!(s.size, [2, 2, 2]);
        assert_eq!(s.voxel_at(0, 0, 0), Some("minecraft:stone_bricks"));
        assert_eq!(s.voxel_at(0, 1, 0), Some("minecraft:lantern[hanging=true]"));
        assert_eq!(s.voxel_at(1, 1, 1), Some("minecraft:oak_stairs[facing=east]"));
        assert_eq!(s.layer_counts(), vec![1, 2]);

        // Add one more stone_bricks so counts are distinct + deterministic tie-break
        s.set_voxel(1, 0, 0, Some("minecraft:stone_bricks"));
        let all_mats = s.material_counts(None, None);
        assert_eq!(
            all_mats,
            vec![
                ("minecraft:stone_bricks".to_string(), 2),
                ("minecraft:lantern[hanging=true]".to_string(), 1),
                ("minecraft:oak_stairs[facing=east]".to_string(), 1),
            ]
        );
        let y1_mats = s.material_counts(Some(1), None);
        assert_eq!(
            y1_mats,
            vec![
                ("minecraft:lantern[hanging=true]".to_string(), 1),
                ("minecraft:oak_stairs[facing=east]".to_string(), 1),
            ]
        );
        let box_mats = s.material_counts(None, Some(([0, 0, 0], [0, 1, 0])));
        assert_eq!(
            box_mats,
            vec![
                ("minecraft:lantern[hanging=true]".to_string(), 1),
                ("minecraft:stone_bricks".to_string(), 1),
            ]
        );

        // matching_positions: base ID (with or without namespace), exact blockstate, case-insensitive
        assert_eq!(s.matching_positions("OAK_STAIRS"), vec![[1, 1, 1]]);
        assert_eq!(
            s.matching_positions("minecraft:oak_stairs[facing=east]"),
            vec![[1, 1, 1]]
        );
        assert!(s.matching_positions("minecraft:oak_stairs[facing=west]").is_empty());
        assert_eq!(s.matching_positions("stone_bricks").len(), 2);

        // replace_material with box filter, then full replace
        let replaced_box = s.replace_material(
            "stone_bricks",
            "minecraft:deepslate_bricks",
            Some(([0, 0, 0], [0, 0, 0])),
        );
        assert_eq!(replaced_box, 1);
        assert_eq!(s.voxel_at(0, 0, 0), Some("minecraft:deepslate_bricks"));
        assert_eq!(s.voxel_at(1, 0, 0), Some("minecraft:stone_bricks"));

        // extract_subregion copies slice shifted to (0,0,0)
        let sub = s.extract_subregion([1, 0, 0], [1, 1, 1], "Right Slice");
        assert_eq!(sub.name, "Right Slice");
        assert_eq!(sub.id, "right_slice");
        assert_eq!(sub.size, [1, 2, 2]);
        assert_eq!(sub.block_count(), 2);
        assert_eq!(sub.voxel_at(0, 0, 0), Some("minecraft:stone_bricks"));
        assert_eq!(sub.voxel_at(0, 1, 1), Some("minecraft:oak_stairs[facing=east]"));
    }

    #[test]
    fn library_scopes_rename_duplicate_and_dir_persistence_roundtrip() {
        let mut lib = SchematicLibrary::with_starters();
        assert_eq!(lib.items.len(), 4);
        assert_eq!(lib.scopes.len(), 4);
        for i in 0..4 {
            assert_eq!(lib.scope_of(i), SchematicScope::BuiltIn);
        }

        // Duplicate built-in -> gets Global scope & unique name
        lib.selected = Some(0);
        let dup_idx = lib.duplicate_selected().expect("duplicate");
        assert_eq!(dup_idx, 4);
        assert_eq!(lib.items[dup_idx].name, "Stone Archway Copy");
        assert_eq!(lib.scope_of(dup_idx), SchematicScope::Global);
        assert_eq!(lib.scopes.len(), lib.items.len());

        // Rename & change scope to Project
        assert!(lib.rename_selected("Courtyard Gate"));
        assert_eq!(lib.items[dup_idx].name, "Courtyard Gate");
        assert_eq!(lib.items[dup_idx].id, "courtyard_gate");
        lib.set_scope(dup_idx, SchematicScope::Project);
        assert_eq!(lib.scope_of(dup_idx), SchematicScope::Project);

        // Persist to temp dir, add an unreadable garbage file, and reload into a fresh library
        let tmp = std::env::temp_dir().join(format!(
            "mc_rust_studio_schem_lib_persist_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&tmp);

        // Missing directory returns 0 cleanly
        assert_eq!(lib.load_dir(&tmp, SchematicScope::Project), 0);

        let saved_path = SchematicLibrary::save_schematic_to_dir(&lib.items[dup_idx], &tmp)
            .expect("save schematic to dir");
        assert!(saved_path.ends_with("courtyard_gate.mcschematic.json"));
        assert!(saved_path.exists());

        // Write a malformed JSON file to confirm load_dir skips unreadable files cleanly
        std::fs::write(tmp.join("corrupted.mcschematic.json"), b"{ not valid json")
            .expect("write corrupt file");

        let mut reloaded = SchematicLibrary::with_starters();
        let count = reloaded.load_dir(&tmp, SchematicScope::Project);
        assert_eq!(count, 1);
        let loaded_idx = reloaded
            .items
            .iter()
            .position(|s| s.id == "courtyard_gate")
            .expect("reloaded schematic present");
        assert_eq!(reloaded.scope_of(loaded_idx), SchematicScope::Project);
        assert_eq!(
            edits_set(&reloaded.items[loaded_idx]),
            edits_set(&lib.items[dup_idx])
        );

        // Delete schematic file cleans up disk copy
        SchematicLibrary::delete_schematic_file("courtyard_gate", &tmp);
        assert!(!saved_path.exists());

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn mc26_3_nbt_lowercase_id_properties_and_palettes_decode_cleanly() {
        // Synthesize a Minecraft 26.3 structure NBT using `palettes` (plural) + lowercase `id`/`properties`
        // plus a `minecraft:structure_void` marker that must be skipped cleanly.
        let mut p0 = BTreeMap::new();
        p0.insert("id".to_string(), NbtTag::String("minecraft:oak_stairs".into()));
        let mut props = BTreeMap::new();
        props.insert("facing".to_string(), NbtTag::String("north".into()));
        p0.insert("properties".to_string(), NbtTag::Compound(props));

        let mut p1 = BTreeMap::new();
        p1.insert("id".to_string(), NbtTag::String("minecraft:structure_void".into()));

        let palette_list = NbtTag::List {
            elem_type: TAG_COMPOUND,
            items: vec![NbtTag::Compound(p0), NbtTag::Compound(p1)],
        };

        let mut b0 = BTreeMap::new();
        b0.insert(
            "pos".to_string(),
            NbtTag::List {
                elem_type: TAG_INT,
                items: vec![NbtTag::Int(1), NbtTag::Int(0), NbtTag::Int(2)],
            },
        );
        b0.insert("state".to_string(), NbtTag::Int(0));

        let mut b1 = BTreeMap::new();
        b1.insert(
            "pos".to_string(),
            NbtTag::List {
                elem_type: TAG_INT,
                items: vec![NbtTag::Int(0), NbtTag::Int(0), NbtTag::Int(0)],
            },
        );
        b1.insert("state".to_string(), NbtTag::Int(1));

        let mut root = BTreeMap::new();
        root.insert(
            "size".to_string(),
            NbtTag::List {
                elem_type: TAG_INT,
                items: vec![NbtTag::Int(3), NbtTag::Int(2), NbtTag::Int(3)],
            },
        );
        root.insert(
            "palettes".to_string(),
            NbtTag::List {
                elem_type: TAG_LIST,
                items: vec![palette_list],
            },
        );
        root.insert(
            "blocks".to_string(),
            NbtTag::List {
                elem_type: TAG_COMPOUND,
                items: vec![NbtTag::Compound(b0), NbtTag::Compound(b1)],
            },
        );

        let mut raw = Vec::new();
        write_nbt_root("", &NbtTag::Compound(root), &mut raw).expect("encode nbt");
        let gz = gzip_compress(&raw).expect("gzip");
        let decoded = Schematic::from_mc_structure_nbt_bytes(&gz).expect("decode MC 26.3 nbt");
        assert_eq!(decoded.size, [3, 2, 3]);
        assert_eq!(decoded.block_count(), 1);
        assert_eq!(
            decoded.voxel_at(1, 0, 2),
            Some("minecraft:oak_stairs[facing=north]")
        );
        assert_eq!(decoded.voxel_at(0, 0, 0), None);

        // If local prepared-26.3 vanilla structures exist, verify real MC 26.3 NBT files load non-empty!
        let house_path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join(".local")
            .join("prepared-26.3")
            .join("data")
            .join("minecraft")
            .join("structure")
            .join("village")
            .join("plains")
            .join("houses")
            .join("plains_medium_house_1.nbt");
        if house_path.is_file() {
            let house = Schematic::import_from_path(&house_path).expect("import MC 26.3 house");
            assert_eq!(house.size, [13, 8, 11]);
            assert!(
                house.block_count() > 200,
                "expected >200 blocks in plains_medium_house_1, got {}",
                house.block_count()
            );
        }
    }
}
