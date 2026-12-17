//! Core Schematic Studio voxel raycasting, signed-coordinate expanding & mirrored editing,
//! coplanar face extrusion, isolated undo history, Minecraft stack formatting,
//! cross-crate material hashing, and lazy Vanilla Minecraft structure scanning.

#![forbid(unsafe_code)]

use crate::schematics::{
    Schematic, canonical_base_id, flip_blockstate, is_air_state, join_blockstate,
    normalize_box_u32, point_in_box_u32, split_blockstate,
};
use glam::{IVec3, Vec3};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};

/// Hard safety cap on any single schematic axis dimension (`[W, H, D] <= 256`).
pub const MAX_SCHEMATIC_DIM: u32 = 256;

/// Maximum number of voxels allowed in a single `fill_box_expanding` box volume.
const MAX_FILL_BOX_VOXELS: usize = 128_000;

/// Default bounded capacity for [`SchematicUndoHistory`].
const DEFAULT_UNDO_MAX_ENTRIES: usize = 64;

/// Maximum dense voxel grid volume (`64^3`) used to accelerate repeated DDA lookups.
const DENSE_RAYCAST_GRID_LIMIT: usize = 262_144;

// ============================================================================
// 1. Exact 3D Amanatides–Woo DDA Voxel Raycasting & Floor Plane Picking
// ============================================================================

/// Controls which Y layers of a [`Schematic`] are visible and pickable during raycasting.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum LayerVisibilityFilter {
    /// All Y layers are visible.
    #[default]
    All,
    /// Only layers with `y <= max_y` are visible.
    UpTo(u32),
    /// Only the single layer `y == target_y` is visible.
    Single(u32),
}

impl LayerVisibilityFilter {
    /// Returns `true` when voxel layer `y` is visible under this filter.
    #[inline]
    pub fn matches(self, y: u32) -> bool {
        match self {
            Self::All => true,
            Self::UpTo(max_y) => y <= max_y,
            Self::Single(target_y) => y == target_y,
        }
    }
}

/// Exact hit information returned by [`raycast_schematic_voxels`].
#[derive(Clone, Debug, PartialEq)]
pub struct SchematicRaycastHit {
    /// Hit voxel grid coordinates `[x, y, z]`.
    pub voxel: [u32; 3],
    /// Outward unit face normal (`±X`, `±Y`, or `±Z`) of the intersected voxel face.
    pub normal: IVec3,
    /// Placement coordinate immediately adjacent to the hit face (`voxel + normal`).
    pub adjacent: IVec3,
    /// BlockState string of the hit voxel.
    pub block_state: String,
    /// Exact Euclidean distance from ray `origin` to the hit surface.
    pub distance: f32,
}

enum RaycastLookup<'a> {
    Linear(&'a Schematic),
    Dense {
        sx: usize,
        sz: usize,
        /// Stores `palette_idx + 1` for non-air voxels, `0` for empty/air.
        data: Vec<u32>,
    },
    Sparse(HashMap<(u16, u16, u16), u16>),
}

impl<'a> RaycastLookup<'a> {
    fn build(schem: &'a Schematic, layer_filter: LayerVisibilityFilter) -> Self {
        if schem.voxels.len() <= 64 {
            return Self::Linear(schem);
        }
        let [sx, sy, sz] = schem.size;
        let volume = (sx as usize)
            .saturating_mul(sy as usize)
            .saturating_mul(sz as usize);
        if volume > 0 && volume <= DENSE_RAYCAST_GRID_LIMIT {
            let mut data = vec![0u32; volume];
            let sx_u = sx as usize;
            let sy_u = sy as usize;
            let sz_u = sz as usize;
            for &[x, y, z, pid] in &schem.voxels {
                let (xu, yu, zu) = (usize::from(x), usize::from(y), usize::from(z));
                if xu >= sx_u || yu >= sy_u || zu >= sz_u || !layer_filter.matches(u32::from(y)) {
                    continue;
                }
                let flat = (yu * sz_u + zu) * sx_u + xu;
                let non_air = schem
                    .palette
                    .get(usize::from(pid))
                    .is_some_and(|s| !is_air_state(s));
                data[flat] = if non_air { u32::from(pid) + 1 } else { 0 };
            }
            return Self::Dense {
                sx: sx_u,
                sz: sz_u,
                data,
            };
        }

        let mut map = HashMap::with_capacity(schem.voxels.len());
        for &[x, y, z, pid] in &schem.voxels {
            if !layer_filter.matches(u32::from(y)) {
                continue;
            }
            let non_air = schem
                .palette
                .get(usize::from(pid))
                .is_some_and(|s| !is_air_state(s));
            if non_air {
                map.insert((x, y, z), pid);
            } else {
                map.remove(&(x, y, z));
            }
        }
        Self::Sparse(map)
    }

    #[inline]
    fn get(&self, schem: &'a Schematic, x: u32, y: u32, z: u32) -> Option<&'a str> {
        match self {
            Self::Linear(s) => s.voxel_at(x, y, z),
            Self::Dense { sx, sz, data } => {
                let flat = (y as usize * *sz + z as usize) * *sx + x as usize;
                let stored = *data.get(flat)?;
                if stored == 0 {
                    None
                } else {
                    schem.palette.get((stored - 1) as usize).map(String::as_str)
                }
            }
            Self::Sparse(map) => {
                let pid = *map.get(&(x as u16, y as u16, z as u16))?;
                schem.palette.get(usize::from(pid)).map(String::as_str)
            }
        }
    }
}

#[inline]
fn dominant_neg_cardinal(dir: Vec3) -> IVec3 {
    let ax = dir.x.abs();
    let ay = dir.y.abs();
    let az = dir.z.abs();
    if ax >= ay && ax >= az {
        IVec3::new(if dir.x >= 0.0 { -1 } else { 1 }, 0, 0)
    } else if ay >= az {
        IVec3::new(0, if dir.y >= 0.0 { -1 } else { 1 }, 0)
    } else {
        IVec3::new(0, 0, if dir.z >= 0.0 { -1 } else { 1 })
    }
}

/// Performs an exact slab-AABB entry followed by 3D Amanatides–Woo DDA traversal against
/// `schem`'s unit-cube voxel grid `[0, 0, 0] .. [W, H, D]`.
///
/// Handles rays starting outside the bounding box, starting right on outer faces, and starting
/// inside the bounding box. Returns the closest non-air voxel matching `layer_filter` within
/// `max_dist`, including its exact entry face normal and Euclidean distance.
pub fn raycast_schematic_voxels(
    schem: &Schematic,
    origin: Vec3,
    dir: Vec3,
    max_dist: f32,
    layer_filter: LayerVisibilityFilter,
) -> Option<SchematicRaycastHit> {
    let [sx, sy, sz] = schem.size;
    if sx == 0
        || sy == 0
        || sz == 0
        || schem.voxels.is_empty()
        || !origin.is_finite()
        || !dir.is_finite()
        || !max_dist.is_finite()
        || max_dist <= 0.0
    {
        return None;
    }
    if let LayerVisibilityFilter::Single(target_y) = layer_filter
        && target_y >= sy
    {
        return None;
    }

    let len_sq = dir.length_squared();
    if !len_sq.is_finite() || len_sq <= 1e-12 {
        return None;
    }
    let d = dir / len_sq.sqrt();

    let bmax = [sx as f32, sy as f32, sz as f32];
    let orig = [origin.x, origin.y, origin.z];
    let d_arr = [d.x, d.y, d.z];
    let size_i = [sx as i32, sy as i32, sz as i32];

    // Step 1: Fast slab AABB intersection against [0, 0, 0] .. [W, H, D]
    let mut t_enter = f32::NEG_INFINITY;
    let mut t_exit = f32::INFINITY;
    let mut entry_axis: Option<usize> = None;
    let mut entry_normal = IVec3::ZERO;

    for axis in 0..3 {
        if d_arr[axis].abs() < 1e-8 {
            if orig[axis] < 0.0 || orig[axis] >= bmax[axis] {
                return None;
            }
            continue;
        }
        let inv = 1.0 / d_arr[axis];
        let mut t0 = (0.0 - orig[axis]) * inv;
        let mut t1 = (bmax[axis] - orig[axis]) * inv;
        let mut axis_normal = [0i32; 3];
        if d_arr[axis] > 0.0 {
            axis_normal[axis] = -1;
        } else {
            std::mem::swap(&mut t0, &mut t1);
            axis_normal[axis] = 1;
        }
        if t0 > t_enter {
            t_enter = t0;
            entry_axis = Some(axis);
            entry_normal = IVec3::from_array(axis_normal);
        }
        if t1 < t_exit {
            t_exit = t1;
        }
        if t_enter >= t_exit {
            return None;
        }
    }

    if t_exit <= 0.0 || t_enter > max_dist {
        return None;
    }

    let started_outside_or_on_face = t_enter >= 0.0;
    let t_start = if started_outside_or_on_face {
        t_enter
    } else {
        0.0
    };
    let p_start = origin + d * t_start;
    let p_arr = [p_start.x, p_start.y, p_start.z];

    // Step 2: Determine exact initial voxel coordinate without missing outer boundary faces
    let mut voxel = [0i32; 3];
    for axis in 0..3 {
        let max_idx = size_i[axis] - 1;
        if started_outside_or_on_face && entry_axis == Some(axis) {
            voxel[axis] = if d_arr[axis] > 0.0 { 0 } else { max_idx };
        } else if d_arr[axis] <= -1e-8 {
            // Moving in negative direction: exact integer k enters voxel k - 1 for t > t_start.
            voxel[axis] = (p_arr[axis].ceil() as i32 - 1).clamp(0, max_idx);
        } else {
            voxel[axis] = (p_arr[axis].floor() as i32).clamp(0, max_idx);
        }
    }

    let mut normal = if started_outside_or_on_face && entry_normal != IVec3::ZERO {
        entry_normal
    } else {
        dominant_neg_cardinal(d)
    };

    // Step 3: Initialize Amanatides–Woo DDA step & boundary t_max / t_delta
    let mut step = [0i32; 3];
    let mut t_delta = [f32::INFINITY; 3];
    let mut t_max = [f32::INFINITY; 3];

    for axis in 0..3 {
        if d_arr[axis].abs() < 1e-8 {
            continue;
        }
        if d_arr[axis] > 0.0 {
            step[axis] = 1;
            t_delta[axis] = 1.0 / d_arr[axis];
            t_max[axis] = ((voxel[axis] + 1) as f32 - orig[axis]) / d_arr[axis];
        } else {
            step[axis] = -1;
            t_delta[axis] = -1.0 / d_arr[axis];
            t_max[axis] = (voxel[axis] as f32 - orig[axis]) / d_arr[axis];
        }
    }

    let lookup = RaycastLookup::build(schem, layer_filter);
    let mut t_curr = t_start;
    let max_steps = (sx as usize)
        .saturating_add(sy as usize)
        .saturating_add(sz as usize)
        .saturating_add(4);

    for _ in 0..max_steps {
        if voxel[0] < 0
            || voxel[0] >= size_i[0]
            || voxel[1] < 0
            || voxel[1] >= size_i[1]
            || voxel[2] < 0
            || voxel[2] >= size_i[2]
            || !t_curr.is_finite()
            || t_curr > max_dist
        {
            break;
        }

        let (xu, yu, zu) = (voxel[0] as u32, voxel[1] as u32, voxel[2] as u32);
        if layer_filter.matches(yu)
            && let Some(block_state) = lookup.get(schem, xu, yu, zu)
        {
            return Some(SchematicRaycastHit {
                voxel: [xu, yu, zu],
                normal,
                adjacent: IVec3::new(voxel[0], voxel[1], voxel[2]) + normal,
                block_state: block_state.to_string(),
                distance: t_curr.max(0.0),
            });
        }

        // Advance along the axis whose next voxel boundary is closest
        if t_max[0] <= t_max[1] && t_max[0] <= t_max[2] {
            t_curr = t_max[0];
            voxel[0] += step[0];
            t_max[0] += t_delta[0];
            normal = IVec3::new(-step[0], 0, 0);
        } else if t_max[1] <= t_max[2] {
            t_curr = t_max[1];
            voxel[1] += step[1];
            t_max[1] += t_delta[1];
            normal = IVec3::new(0, -step[1], 0);
        } else {
            t_curr = t_max[2];
            voxel[2] += step[2];
            t_max[2] += t_delta[2];
            normal = IVec3::new(0, 0, -step[2]);
        }
    }

    None
}

/// Intersects a ray `(origin, dir)` with the horizontal plane `y = plane_y`.
///
/// Returns `IVec3::new(hit.x.floor() as i32, plane_y.round() as i32, hit.z.floor() as i32)`
/// when the ray is not parallel (`|dir.y| > 1e-6`) and hits within `(0.0, max_dist]`.
pub fn raycast_floor_plane(
    origin: Vec3,
    dir: Vec3,
    plane_y: f32,
    max_dist: f32,
) -> Option<IVec3> {
    if !origin.is_finite()
        || !dir.is_finite()
        || !plane_y.is_finite()
        || !max_dist.is_finite()
        || max_dist <= 0.0
    {
        return None;
    }
    let len_sq = dir.length_squared();
    if !len_sq.is_finite() || len_sq <= 1e-12 {
        return None;
    }
    let d = dir / len_sq.sqrt();
    if d.y.abs() <= 1e-6 {
        return None;
    }
    let t = (plane_y - origin.y) / d.y;
    if t > 0.0 && t <= max_dist {
        let hit = origin + d * t;
        if hit.x.is_finite() && hit.z.is_finite() {
            return Some(IVec3::new(
                hit.x.floor() as i32,
                plane_y.round() as i32,
                hit.z.floor() as i32,
            ));
        }
    }
    None
}

// ============================================================================
// 2. Signed-Coordinate Expanding Edits, Mirror Symmetry, Extrude, Clear & Props
// ============================================================================

impl Schematic {
    /// Interns a non-air `block_state` into `self.palette` (ensuring index 0 exists)
    /// and returns its palette index, or `None` if palette capacity (`u16::MAX`) is exhausted.
    fn intern_palette_state(&mut self, state: &str) -> Option<u16> {
        if self.palette.is_empty() {
            self.palette.push("minecraft:air".to_string());
        }
        if let Some(idx) = self.palette.iter().position(|p| p == state) {
            Some(idx as u16)
        } else if self.palette.len() < u16::MAX as usize {
            let next = self.palette.len() as u16;
            self.palette.push(state.to_string());
            Some(next)
        } else {
            None
        }
    }

    /// Computes and validates the non-negative shift required to accommodate `min_pos..=max_pos`
    /// without exceeding [`MAX_SCHEMATIC_DIM`] on any axis.
    fn validate_expansion(&self, min_pos: IVec3, max_pos: IVec3) -> Option<(IVec3, [u32; 3])> {
        let cap = MAX_SCHEMATIC_DIM as i32;
        if min_pos.x < -cap || min_pos.y < -cap || min_pos.z < -cap {
            return None;
        }
        let shift = IVec3::new((-min_pos.x).max(0), (-min_pos.y).max(0), (-min_pos.z).max(0));
        let shifted_max_x = max_pos.x.checked_add(shift.x)?;
        let shifted_max_y = max_pos.y.checked_add(shift.y)?;
        let shifted_max_z = max_pos.z.checked_add(shift.z)?;
        if shifted_max_x < 0 || shifted_max_y < 0 || shifted_max_z < 0 {
            return None;
        }

        let new_sx = self.size[0]
            .checked_add(shift.x as u32)?
            .max((shifted_max_x as u32).checked_add(1)?);
        let new_sy = self.size[1]
            .checked_add(shift.y as u32)?
            .max((shifted_max_y as u32).checked_add(1)?);
        let new_sz = self.size[2]
            .checked_add(shift.z as u32)?
            .max((shifted_max_z as u32).checked_add(1)?);

        if new_sx > MAX_SCHEMATIC_DIM || new_sy > MAX_SCHEMATIC_DIM || new_sz > MAX_SCHEMATIC_DIM {
            return None;
        }
        Some((shift, [new_sx, new_sy, new_sz]))
    }

    /// Shifts all existing voxels and grows `self.size` by a validated non-negative `shift`.
    fn apply_shift(&mut self, shift: IVec3) {
        if shift == IVec3::ZERO {
            return;
        }
        let (sx, sy, sz) = (shift.x as u16, shift.y as u16, shift.z as u16);
        for v in &mut self.voxels {
            v[0] = v[0].saturating_add(sx);
            v[1] = v[1].saturating_add(sy);
            v[2] = v[2].saturating_add(sz);
        }
        self.size[0] += shift.x as u32;
        self.size[1] += shift.y as u32;
        self.size[2] += shift.z as u32;
    }

    /// Sets or erases a voxel at signed coordinate `pos`, automatically expanding the schematic
    /// (and shifting existing voxels when `pos` has negative coordinates).
    ///
    /// - Returns `Some(shift)` where `shift` is the non-negative offset applied to existing voxels.
    /// - Returns `None` without modifying `self` if placing would exceed [`MAX_SCHEMATIC_DIM`].
    /// - When `block_state` is `None` (or air) and `pos` is out of bounds, performs a no-op and
    ///   returns `Some(IVec3::ZERO)`.
    pub fn set_voxel_expanding(
        &mut self,
        pos: IVec3,
        block_state: Option<&str>,
    ) -> Option<IVec3> {
        let state = block_state.map(str::trim).filter(|s| !is_air_state(s));
        let Some(state) = state else {
            if pos.x >= 0
                && pos.y >= 0
                && pos.z >= 0
                && (pos.x as u32) < self.size[0]
                && (pos.y as u32) < self.size[1]
                && (pos.z as u32) < self.size[2]
            {
                self.set_voxel(pos.x as u32, pos.y as u32, pos.z as u32, None);
            }
            return Some(IVec3::ZERO);
        };

        let (shift, _new_size) = self.validate_expansion(pos, pos)?;
        self.apply_shift(shift);
        let target = pos + shift;
        self.set_voxel(target.x as u32, target.y as u32, target.z as u32, Some(state));
        Some(shift)
    }

    /// Returns 1, 2, or 4 deduplicated positions mirrored across the schematic's X center
    /// (`size[0] as i32 - 1 - pos.x`) and/or Z center (`size[2] as i32 - 1 - pos.z`).
    pub fn mirror_positions(&self, pos: IVec3, mirror_x: bool, mirror_z: bool) -> Vec<IVec3> {
        let mut out = Vec::with_capacity(4);
        out.push(pos);
        let mx = self.size[0].max(1) as i32 - 1 - pos.x;
        let mz = self.size[2].max(1) as i32 - 1 - pos.z;

        if mirror_x {
            let px = IVec3::new(mx, pos.y, pos.z);
            if !out.contains(&px) {
                out.push(px);
            }
        }
        if mirror_z {
            let pz = IVec3::new(pos.x, pos.y, mz);
            if !out.contains(&pz) {
                out.push(pz);
            }
        }
        if mirror_x && mirror_z {
            let pxz = IVec3::new(mx, pos.y, mz);
            if !out.contains(&pxz) {
                out.push(pxz);
            }
        }
        out
    }

    /// Places or erases a voxel at `pos` together with its X/Z mirrored counterparts,
    /// automatically flipping directional BlockState properties (stairs, doors, torches, rails,
    /// fences, etc.) via [`flip_blockstate`] for mirrored copies.
    ///
    /// Atomically returns `None` if any resulting dimension would exceed [`MAX_SCHEMATIC_DIM`].
    pub fn set_voxel_mirrored(
        &mut self,
        pos: IVec3,
        block_state: Option<&str>,
        mirror_x: bool,
        mirror_z: bool,
    ) -> Option<IVec3> {
        let mx = self.size[0].max(1) as i32 - 1 - pos.x;
        let mz = self.size[2].max(1) as i32 - 1 - pos.z;

        let mut targets: Vec<(IVec3, bool, bool)> = Vec::with_capacity(4);
        targets.push((pos, false, false));
        if mirror_x {
            let p = IVec3::new(mx, pos.y, pos.z);
            if !targets.iter().any(|(existing, _, _)| *existing == p) {
                targets.push((p, true, false));
            }
        }
        if mirror_z {
            let p = IVec3::new(pos.x, pos.y, mz);
            if !targets.iter().any(|(existing, _, _)| *existing == p) {
                targets.push((p, false, true));
            }
        }
        if mirror_x && mirror_z {
            let p = IVec3::new(mx, pos.y, mz);
            if !targets.iter().any(|(existing, _, _)| *existing == p) {
                targets.push((p, true, true));
            }
        }

        let state = block_state.map(str::trim).filter(|s| !is_air_state(s));
        let Some(state) = state else {
            for (tpos, _, _) in targets {
                if tpos.x >= 0
                    && tpos.y >= 0
                    && tpos.z >= 0
                    && (tpos.x as u32) < self.size[0]
                    && (tpos.y as u32) < self.size[1]
                    && (tpos.z as u32) < self.size[2]
                {
                    self.set_voxel(tpos.x as u32, tpos.y as u32, tpos.z as u32, None);
                }
            }
            return Some(IVec3::ZERO);
        };

        let mut min_p = targets[0].0;
        let mut max_p = targets[0].0;
        for &(tpos, _, _) in &targets[1..] {
            min_p = min_p.min(tpos);
            max_p = max_p.max(tpos);
        }

        let (shift, _new_size) = self.validate_expansion(min_p, max_p)?;
        self.apply_shift(shift);

        for (tpos, fx, fz) in targets {
            let placed = tpos + shift;
            if fx || fz {
                let flipped = flip_blockstate(state, fx, fz);
                self.set_voxel(
                    placed.x as u32,
                    placed.y as u32,
                    placed.z as u32,
                    Some(&flipped),
                );
            } else {
                self.set_voxel(
                    placed.x as u32,
                    placed.y as u32,
                    placed.z as u32,
                    Some(state),
                );
            }
        }
        Some(shift)
    }

    /// Fills (or erases when `block_state` is `None`/air) the inclusive 3D box
    /// `[min(a, b) ..= max(a, b)]`, optionally mirroring across X and/or Z and expanding bounds
    /// if needed.
    ///
    /// Safely caps the box volume at `128_000` voxels and dimensions at [`MAX_SCHEMATIC_DIM`].
    /// Returns the number of unique voxels written (or removed when erasing).
    pub fn fill_box_expanding(
        &mut self,
        a: IVec3,
        b: IVec3,
        block_state: Option<&str>,
        mirror_x: bool,
        mirror_z: bool,
    ) -> usize {
        let lo = a.min(b);
        let hi = a.max(b);
        let dx = i64::from(hi.x) - i64::from(lo.x) + 1;
        let dy = i64::from(hi.y) - i64::from(lo.y) + 1;
        let dz = i64::from(hi.z) - i64::from(lo.z) + 1;
        let volume = dx.saturating_mul(dy).saturating_mul(dz);
        if volume <= 0 || volume > MAX_FILL_BOX_VOXELS as i64 {
            return 0;
        }

        let sx_i = self.size[0].max(1) as i32;
        let sz_i = self.size[2].max(1) as i32;

        // Construct 1, 2, or 4 axis-aligned mirrored boxes anchored to the pre-edit symmetry planes.
        let mut boxes: Vec<(IVec3, IVec3, bool, bool)> = Vec::with_capacity(4);
        boxes.push((lo, hi, false, false));
        if mirror_x {
            let x_lo = IVec3::new(sx_i - 1 - hi.x, lo.y, lo.z);
            let x_hi = IVec3::new(sx_i - 1 - lo.x, hi.y, hi.z);
            boxes.push((x_lo, x_hi, true, false));
        }
        if mirror_z {
            let z_lo = IVec3::new(lo.x, lo.y, sz_i - 1 - hi.z);
            let z_hi = IVec3::new(hi.x, hi.y, sz_i - 1 - lo.z);
            boxes.push((z_lo, z_hi, false, true));
        }
        if mirror_x && mirror_z {
            let xz_lo = IVec3::new(sx_i - 1 - hi.x, lo.y, sz_i - 1 - hi.z);
            let xz_hi = IVec3::new(sx_i - 1 - lo.x, hi.y, sz_i - 1 - lo.z);
            boxes.push((xz_lo, xz_hi, true, true));
        }

        let state = block_state.map(str::trim).filter(|s| !is_air_state(s));
        let Some(state) = state else {
            let mut removed = 0usize;
            let palette = &self.palette;
            self.voxels.retain(|v| {
                let p = IVec3::new(i32::from(v[0]), i32::from(v[1]), i32::from(v[2]));
                let hit = boxes.iter().any(|&(blo, bhi, _, _)| {
                    p.x >= blo.x
                        && p.x <= bhi.x
                        && p.y >= blo.y
                        && p.y <= bhi.y
                        && p.z >= blo.z
                        && p.z <= bhi.z
                });
                if hit {
                    if palette
                        .get(usize::from(v[3]))
                        .is_some_and(|s| !is_air_state(s))
                    {
                        removed += 1;
                    }
                    false
                } else {
                    true
                }
            });
            return removed;
        };

        let mut min_p = boxes[0].0;
        let mut max_p = boxes[0].1;
        for &(blo, bhi, _, _) in &boxes[1..] {
            min_p = min_p.min(blo);
            max_p = max_p.max(bhi);
        }

        let Some((shift, new_size)) = self.validate_expansion(min_p, max_p) else {
            return 0;
        };

        // Intern palette entries for each symmetry variant before mutating voxels.
        let mut box_pids: Vec<(IVec3, IVec3, u16)> = Vec::with_capacity(boxes.len());
        for (blo, bhi, fx, fz) in boxes {
            let pid = if fx || fz {
                let flipped = flip_blockstate(state, fx, fz);
                self.intern_palette_state(&flipped)
            } else {
                self.intern_palette_state(state)
            };
            let Some(pid) = pid else {
                return 0;
            };
            box_pids.push((blo + shift, bhi + shift, pid));
        }

        self.apply_shift(shift);

        // Deduplicate overlapping mirrored boxes in priority order (original box wins).
        let est_cap = (volume as usize)
            .saturating_mul(box_pids.len())
            .min(MAX_FILL_BOX_VOXELS.saturating_mul(4));
        let mut pending: HashMap<(u16, u16, u16), u16> = HashMap::with_capacity(est_cap);
        for &(blo, bhi, pid) in &box_pids {
            for y in blo.y..=bhi.y {
                for z in blo.z..=bhi.z {
                    for x in blo.x..=bhi.x {
                        pending
                            .entry((x as u16, y as u16, z as u16))
                            .or_insert(pid);
                    }
                }
            }
        }
        let touched = pending.len();

        // Update existing voxels in-place in O(existing) and drop any pre-existing duplicates.
        let mut updated_coords: HashSet<(u16, u16, u16)> = HashSet::new();
        self.voxels.retain_mut(|v| {
            let key = (v[0], v[1], v[2]);
            if let Some(pid) = pending.remove(&key) {
                v[3] = pid;
                updated_coords.insert(key);
                true
            } else {
                !updated_coords.contains(&key)
            }
        });

        self.voxels.reserve(pending.len());
        for ((x, y, z), pid) in pending {
            self.voxels.push([x, y, z, pid]);
        }

        self.size[0] = self.size[0].max(new_size[0]);
        self.size[1] = self.size[1].max(new_size[1]);
        self.size[2] = self.size[2].max(new_size[2]);
        touched
    }

    /// Extrudes a connected coplanar face starting from `seed` along the cardinal unit `normal`.
    ///
    /// Performs a 4-neighbor BFS across voxels orthogonal to `normal` whose base block matches
    /// the seed block and whose neighbor at `v + normal` is currently air or out-of-bounds, up to
    /// `max_blocks`. Places the seed's BlockState at every `v + normal`, expanding bounds (and
    /// shifting if `v + normal` becomes negative) automatically.
    ///
    /// Returns the number of extruded voxels placed.
    pub fn extrude_coplanar_face(
        &mut self,
        seed: [u32; 3],
        normal: IVec3,
        max_blocks: usize,
    ) -> usize {
        if max_blocks == 0 || (normal.x.abs() + normal.y.abs() + normal.z.abs()) != 1 {
            return 0;
        }
        let Some(seed_state) = self.voxel_at(seed[0], seed[1], seed[2]).map(str::to_string) else {
            return 0;
        };
        let seed_base = canonical_base_id(&seed_state);
        let seed_iv = IVec3::new(seed[0] as i32, seed[1] as i32, seed[2] as i32);

        // Build O(1) occupancy lookup (later voxel entries overwrite earlier ones, matching voxel_at).
        let mut occ: HashMap<IVec3, u16> = HashMap::with_capacity(self.voxels.len());
        for &[x, y, z, pid] in &self.voxels {
            let p = IVec3::new(i32::from(x), i32::from(y), i32::from(z));
            let non_air = self
                .palette
                .get(usize::from(pid))
                .is_some_and(|s| !is_air_state(s));
            if non_air {
                occ.insert(p, pid);
            } else {
                occ.remove(&p);
            }
        }

        // Seed face must be exposed in the extrusion direction.
        if occ.contains_key(&(seed_iv + normal)) {
            return 0;
        }

        let offsets: [IVec3; 4] = if normal.x != 0 {
            [
                IVec3::new(0, 1, 0),
                IVec3::new(0, -1, 0),
                IVec3::new(0, 0, 1),
                IVec3::new(0, 0, -1),
            ]
        } else if normal.y != 0 {
            [
                IVec3::new(1, 0, 0),
                IVec3::new(-1, 0, 0),
                IVec3::new(0, 0, 1),
                IVec3::new(0, 0, -1),
            ]
        } else {
            [
                IVec3::new(1, 0, 0),
                IVec3::new(-1, 0, 0),
                IVec3::new(0, 1, 0),
                IVec3::new(0, -1, 0),
            ]
        };

        let mut visited: HashSet<IVec3> = HashSet::new();
        let mut queue: VecDeque<IVec3> = VecDeque::new();
        let mut face_voxels: Vec<IVec3> = Vec::new();
        visited.insert(seed_iv);
        queue.push_back(seed_iv);

        while let Some(v) = queue.pop_front() {
            if face_voxels.len() >= max_blocks {
                break;
            }
            face_voxels.push(v);

            for off in offsets {
                let nb = v + off;
                if nb.x < 0 || nb.y < 0 || nb.z < 0 || visited.contains(&nb) {
                    continue;
                }
                let Some(&nb_pid) = occ.get(&nb) else {
                    continue;
                };
                let matches = self
                    .palette
                    .get(usize::from(nb_pid))
                    .is_some_and(|s| canonical_base_id(s) == seed_base);
                if !matches || occ.contains_key(&(nb + normal)) {
                    continue;
                }
                visited.insert(nb);
                queue.push_back(nb);
            }
        }

        if face_voxels.is_empty() {
            return 0;
        }

        let mut min_t = face_voxels[0] + normal;
        let mut max_t = min_t;
        for &v in &face_voxels[1..] {
            let t = v + normal;
            min_t = min_t.min(t);
            max_t = max_t.max(t);
        }

        let Some((shift, new_size)) = self.validate_expansion(min_t, max_t) else {
            return 0;
        };
        let Some(pid) = self.intern_palette_state(&seed_state) else {
            return 0;
        };

        self.apply_shift(shift);
        self.voxels.reserve(face_voxels.len());
        for v in &face_voxels {
            let placed = *v + normal + shift;
            self.voxels
                .push([placed.x as u16, placed.y as u16, placed.z as u16, pid]);
        }
        self.size[0] = self.size[0].max(new_size[0]);
        self.size[1] = self.size[1].max(new_size[1]);
        self.size[2] = self.size[2].max(new_size[2]);
        face_voxels.len()
    }

    /// Removes all voxels inside the normalized inclusive box `[min(a, b) ..= max(a, b)]`,
    /// returning the count of non-air voxels removed.
    pub fn clear_subregion(&mut self, a: [u32; 3], b: [u32; 3]) -> usize {
        let (lo, hi) = normalize_box_u32((a, b));
        let mut removed = 0usize;
        let palette = &self.palette;
        self.voxels.retain(|v| {
            let pos = [u32::from(v[0]), u32::from(v[1]), u32::from(v[2])];
            if point_in_box_u32(pos, lo, hi) {
                if palette
                    .get(usize::from(v[3]))
                    .is_some_and(|s| !is_air_state(s))
                {
                    removed += 1;
                }
                false
            } else {
                true
            }
        });
        removed
    }

    /// Updates or inserts a single BlockState property `key=value` (sorted deterministically) on
    /// the voxel at `(x, y, z)`. Returns `true` if the voxel existed and was updated.
    pub fn set_voxel_property(&mut self, x: u32, y: u32, z: u32, key: &str, value: &str) -> bool {
        let k = key.trim();
        let v = value.trim();
        if k.is_empty() || v.is_empty() {
            return false;
        }
        let Some(existing) = self.voxel_at(x, y, z).map(str::to_string) else {
            return false;
        };
        let (name, mut props) = split_blockstate(&existing);
        props.insert(k.to_string(), v.to_string());
        let updated = join_blockstate(&name, &props);
        self.set_voxel(x, y, z, Some(&updated));
        true
    }
}

/// Parses a Minecraft BlockState string (`name[k=v,...]`) into its borrowed block name and
/// deterministically key-sorted `(key, value)` property pairs.
pub fn parse_block_state_parts(raw: &str) -> (&str, Vec<(&str, &str)>) {
    let trimmed = raw.trim();
    let Some(bracket) = trimmed.find('[') else {
        return (trimmed, Vec::new());
    };
    let name = trimmed[..bracket].trim();
    let inner = trimmed[bracket + 1..].trim();
    let inner = inner.strip_suffix(']').unwrap_or(inner);

    let mut props: Vec<(&str, &str)> = Vec::new();
    for pair in inner.split(',') {
        if let Some((k, v)) = pair.split_once('=') {
            let kt = k.trim();
            let vt = v.trim();
            if !kt.is_empty() && !vt.is_empty() {
                if let Some(existing) = props.iter_mut().find(|(ek, _)| *ek == kt) {
                    existing.1 = vt;
                } else {
                    props.push((kt, vt));
                }
            }
        }
    }
    props.sort_by(|a, b| a.0.cmp(b.0));
    (name, props)
}

/// Formats an exact Minecraft block count in compact 64-item stack notation:
/// - `< 64` -> `"0"`, `"42"`
/// - exact multiple of 64 -> `"1×64"`, `"2×64"`, `"27×64"`
/// - stacks + remainder -> `"2×64 + 9"`
pub fn format_minecraft_stacks(count: usize) -> String {
    if count < 64 {
        return count.to_string();
    }
    let stacks = count / 64;
    let rem = count % 64;
    if rem == 0 {
        format!("{stacks}×64")
    } else {
        format!("{stacks}×64 + {rem}")
    }
}

/// Deterministic, always-non-zero FNV-1a 32-bit hash of a normalized base block name
/// (stripping `[...]` properties, stripping the `minecraft:` namespace, and lowercasing).
///
/// Shared identically between `studio-editor` and `studio-engine` (`SchematicStagePass`) so GPU
/// `highlight_material_hash` comparisons match 100% across crates (`0` is reserved for "no highlight").
pub fn base_block_hash(block_state: &str) -> u32 {
    let trimmed = block_state.trim();
    let base = trimmed.split('[').next().unwrap_or(trimmed).trim();
    let stripped = if base.len() >= 10 && base[..10].eq_ignore_ascii_case("minecraft:") {
        &base[10..]
    } else {
        base
    };
    let mut hash: u32 = 0x811c_9dc5;
    for byte in stripped.bytes() {
        hash ^= u32::from(byte.to_ascii_lowercase());
        hash = hash.wrapping_mul(0x0100_0193);
    }
    if hash == 0 { 1 } else { hash }
}

// ============================================================================
// 3. Isolated SchematicUndoHistory
// ============================================================================

#[derive(Clone, Debug)]
struct UndoEntry {
    label: String,
    snapshot: Schematic,
}

/// Bounded undo/redo snapshot history isolated to a Schematic Studio editing session.
#[derive(Clone, Debug)]
pub struct SchematicUndoHistory {
    undo_stack: VecDeque<UndoEntry>,
    redo_stack: VecDeque<UndoEntry>,
    max_entries: usize,
}

impl Default for SchematicUndoHistory {
    fn default() -> Self {
        Self::with_max_entries(DEFAULT_UNDO_MAX_ENTRIES)
    }
}

impl SchematicUndoHistory {
    /// Creates an empty history with the default capacity (`64` entries).
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates an empty history bounded to at most `max_entries` (clamped to `>= 1`).
    pub fn with_max_entries(max_entries: usize) -> Self {
        Self {
            undo_stack: VecDeque::new(),
            redo_stack: VecDeque::new(),
            max_entries: max_entries.max(1),
        }
    }

    /// Records the `before` snapshot prior to an edit labeled `label` and clears the redo stack.
    pub fn record(&mut self, label: impl Into<String>, before: &Schematic) {
        let cap = self.max_entries.max(1);
        if self.undo_stack.len() >= cap {
            self.undo_stack.pop_front();
        }
        self.undo_stack.push_back(UndoEntry {
            label: label.into(),
            snapshot: before.clone(),
        });
        self.redo_stack.clear();
    }

    /// Undoes the most recent edit, pushing `current` onto the redo stack and returning
    /// `(label, previous_snapshot)`.
    pub fn undo(&mut self, current: &Schematic) -> Option<(String, Schematic)> {
        let entry = self.undo_stack.pop_back()?;
        let cap = self.max_entries.max(1);
        if self.redo_stack.len() >= cap {
            self.redo_stack.pop_front();
        }
        self.redo_stack.push_back(UndoEntry {
            label: entry.label.clone(),
            snapshot: current.clone(),
        });
        Some((entry.label, entry.snapshot))
    }

    /// Redoes the most recently undone edit, pushing `current` back onto the undo stack and
    /// returning `(label, redo_snapshot)`.
    pub fn redo(&mut self, current: &Schematic) -> Option<(String, Schematic)> {
        let entry = self.redo_stack.pop_back()?;
        let cap = self.max_entries.max(1);
        if self.undo_stack.len() >= cap {
            self.undo_stack.pop_front();
        }
        self.undo_stack.push_back(UndoEntry {
            label: entry.label.clone(),
            snapshot: current.clone(),
        });
        Some((entry.label, entry.snapshot))
    }

    /// Returns `true` if at least one undo entry is available.
    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    /// Returns `true` if at least one redo entry is available.
    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    /// Returns the label of the next edit that [`Self::undo`] would revert.
    pub fn undo_label(&self) -> Option<&str> {
        self.undo_stack.back().map(|e| e.label.as_str())
    }

    /// Returns the label of the next edit that [`Self::redo`] would reapply.
    pub fn redo_label(&self) -> Option<&str> {
        self.redo_stack.back().map(|e| e.label.as_str())
    }

    /// Returns the number of snapshots currently stored on the undo stack.
    pub fn undo_len(&self) -> usize {
        self.undo_stack.len()
    }

    /// Returns the number of snapshots currently stored on the redo stack.
    pub fn redo_len(&self) -> usize {
        self.redo_stack.len()
    }

    /// Empties both undo and redo stacks.
    pub fn clear(&mut self) {
        self.undo_stack.clear();
        self.redo_stack.clear();
    }
}

// ============================================================================
// 4. Lazy Vanilla Minecraft 26.3 Structure Scanner
// ============================================================================

/// Metadata entry for a vanilla Minecraft structure `.nbt` file discovered lazily on disk
/// (without reading or decompressing its NBT bytes).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VanillaStructureEntry {
    /// Forward-slash relative structure ID without `.nbt` (e.g. `"village/plains/houses/plains_medium_house_1"`).
    pub rel_id: String,
    /// Human-friendly category label (e.g. `"Village · Plains"`, `"Ancient City"`, `"Igloo"`).
    pub category: String,
    /// Title-cased display name derived from the file stem (e.g. `"Plains Medium House 1"`).
    pub display_name: String,
    /// Full path to the `.nbt` file on disk.
    pub path: PathBuf,
}

/// Lazily scans a prepared Vanilla Minecraft resources directory for all `*.nbt` structure files
/// without reading or decompressing their bytes.
///
/// Checks `resources_dir/data/minecraft/structure` first and falls back to
/// `resources_dir/worldgen/structure/minecraft`. Skips placeholder `empty.nbt` files and returns
/// entries sorted deterministically by `(category, display_name, rel_id)`.
pub fn scan_vanilla_structures_dir(resources_dir: &Path) -> Vec<VanillaStructureEntry> {
    let primary = resources_dir
        .join("data")
        .join("minecraft")
        .join("structure");
    let root = if primary.is_dir() {
        primary
    } else {
        let fallback = resources_dir
            .join("worldgen")
            .join("structure")
            .join("minecraft");
        if fallback.is_dir() {
            fallback
        } else {
            return Vec::new();
        }
    };

    let mut entries = Vec::new();
    let mut stack = vec![root.clone()];

    while let Some(dir) = stack.pop() {
        let Ok(read_dir) = std::fs::read_dir(&dir) else {
            continue;
        };
        for item in read_dir.flatten() {
            let path = item.path();
            let is_dir = item
                .file_type()
                .map(|ft| ft.is_dir() || (ft.is_symlink() && path.is_dir()))
                .unwrap_or_else(|_| path.is_dir());
            if is_dir {
                stack.push(path);
                continue;
            }

            let Some(file_name) = path.file_name().and_then(|s| s.to_str()) else {
                continue;
            };
            if file_name.eq_ignore_ascii_case("empty.nbt") {
                continue;
            }
            if file_name.len() <= 4 || !file_name[file_name.len() - 4..].eq_ignore_ascii_case(".nbt")
            {
                continue;
            }

            let Ok(rel_path) = path.strip_prefix(&root) else {
                continue;
            };
            let components: Vec<String> = rel_path
                .components()
                .filter_map(|c| c.as_os_str().to_str().map(str::to_string))
                .collect();
            let Some((last, parent_dirs)) = components.split_last() else {
                continue;
            };
            let stem = &last[..last.len() - 4];
            if stem.is_empty() {
                continue;
            }

            let rel_id = if parent_dirs.is_empty() {
                stem.to_string()
            } else {
                format!("{}/{stem}", parent_dirs.join("/"))
            };
            let parent_refs: Vec<&str> = parent_dirs.iter().map(String::as_str).collect();
            let category = format_vanilla_category(&parent_refs);
            let display_name = title_case_slug(stem);

            entries.push(VanillaStructureEntry {
                rel_id,
                category,
                display_name,
                path,
            });
        }
    }

    entries.sort_by(|a, b| {
        a.category
            .cmp(&b.category)
            .then_with(|| a.display_name.cmp(&b.display_name))
            .then_with(|| a.rel_id.cmp(&b.rel_id))
    });
    entries
}

fn format_vanilla_category(parent_dirs: &[&str]) -> String {
    match parent_dirs {
        [] => "General".to_string(),
        [first] => title_case_slug(first),
        [first, second, ..] if first.eq_ignore_ascii_case("village") => {
            format!("{} · {}", title_case_slug(first), title_case_slug(second))
        }
        [first, ..] => title_case_slug(first),
    }
}

fn title_case_slug(slug: &str) -> String {
    slug.split(['_', '-', ' '])
        .filter(|part| !part.is_empty())
        .map(|part| {
            let mut chars = part.chars();
            match chars.next() {
                Some(first) => {
                    let mut out = String::with_capacity(part.len());
                    for ch in first.to_uppercase() {
                        out.push(ch);
                    }
                    out.push_str(&chars.as_str().to_lowercase());
                    out
                }
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

// ============================================================================
// Comprehensive Unit Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_box_schematic() -> Schematic {
        // 3x3x3 schematic with corner/boundary blocks and interior blocks
        let mut s = Schematic::empty("Raycast Lab", [3, 3, 3]);
        s.set_voxel(0, 0, 0, Some("minecraft:stone_bricks"));
        s.set_voxel(2, 0, 0, Some("minecraft:cobblestone"));
        s.set_voxel(1, 1, 1, Some("minecraft:gold_block"));
        s.set_voxel(2, 2, 2, Some("minecraft:diamond_block"));
        s.set_voxel(0, 2, 1, Some("minecraft:oak_planks"));
        s
    }

    #[test]
    fn dda_raycast_hits_all_six_outer_boundary_faces_cleanly() {
        let mut s = Schematic::empty("Cube", [3, 3, 3]);
        // Fill all 27 voxels so every outer face is occupied
        for y in 0..3 {
            for z in 0..3 {
                for x in 0..3 {
                    s.set_voxel(x, y, z, Some("minecraft:stone"));
                }
            }
        }

        // -X face (x = 0)
        let h = raycast_schematic_voxels(
            &s,
            Vec3::new(-4.0, 1.5, 1.5),
            Vec3::X,
            20.0,
            LayerVisibilityFilter::All,
        )
        .expect("-X face hit");
        assert_eq!(h.voxel, [0, 1, 1]);
        assert_eq!(h.normal, IVec3::NEG_X);
        assert_eq!(h.adjacent, IVec3::new(-1, 1, 1));
        assert!((h.distance - 4.0).abs() < 1e-4);

        // +X face (x = W - 1 = 2)
        let h = raycast_schematic_voxels(
            &s,
            Vec3::new(7.0, 1.5, 1.5),
            Vec3::NEG_X,
            20.0,
            LayerVisibilityFilter::All,
        )
        .expect("+X face hit");
        assert_eq!(h.voxel, [2, 1, 1]);
        assert_eq!(h.normal, IVec3::X);
        assert_eq!(h.adjacent, IVec3::new(3, 1, 1));
        assert!((h.distance - 4.0).abs() < 1e-4);

        // -Y face (y = 0)
        let h = raycast_schematic_voxels(
            &s,
            Vec3::new(1.5, -2.5, 1.5),
            Vec3::Y,
            20.0,
            LayerVisibilityFilter::All,
        )
        .expect("-Y face hit");
        assert_eq!(h.voxel, [1, 0, 1]);
        assert_eq!(h.normal, IVec3::NEG_Y);
        assert_eq!(h.adjacent, IVec3::new(1, -1, 1));
        assert!((h.distance - 2.5).abs() < 1e-4);

        // +Y face (y = H - 1 = 2)
        let h = raycast_schematic_voxels(
            &s,
            Vec3::new(1.5, 6.0, 1.5),
            Vec3::NEG_Y,
            20.0,
            LayerVisibilityFilter::All,
        )
        .expect("+Y face hit");
        assert_eq!(h.voxel, [1, 2, 1]);
        assert_eq!(h.normal, IVec3::Y);
        assert_eq!(h.adjacent, IVec3::new(1, 3, 1));
        assert!((h.distance - 3.0).abs() < 1e-4);

        // -Z face (z = 0)
        let h = raycast_schematic_voxels(
            &s,
            Vec3::new(0.5, 2.5, -3.0),
            Vec3::Z,
            20.0,
            LayerVisibilityFilter::All,
        )
        .expect("-Z face hit");
        assert_eq!(h.voxel, [0, 2, 0]);
        assert_eq!(h.normal, IVec3::NEG_Z);
        assert_eq!(h.adjacent, IVec3::new(0, 2, -1));
        assert!((h.distance - 3.0).abs() < 1e-4);

        // +Z face (z = D - 1 = 2)
        let h = raycast_schematic_voxels(
            &s,
            Vec3::new(2.5, 0.5, 8.0),
            Vec3::NEG_Z,
            20.0,
            LayerVisibilityFilter::All,
        )
        .expect("+Z face hit");
        assert_eq!(h.voxel, [2, 0, 2]);
        assert_eq!(h.normal, IVec3::Z);
        assert_eq!(h.adjacent, IVec3::new(2, 0, 3));
        assert!((h.distance - 5.0).abs() < 1e-4);
    }

    #[test]
    fn dda_raycast_handles_interior_stepping_inside_origin_filters_and_misses() {
        let s = sample_box_schematic();

        // Diagonal ray passing through air voxels before hitting interior gold_block at (1,1,1)
        let h = raycast_schematic_voxels(
            &s,
            Vec3::new(-2.0, 1.5, 1.5),
            Vec3::X,
            20.0,
            LayerVisibilityFilter::All,
        )
        .expect("interior gold block hit");
        assert_eq!(h.voxel, [1, 1, 1]);
        assert_eq!(h.normal, IVec3::NEG_X);
        assert_eq!(h.adjacent, IVec3::new(0, 1, 1));
        assert_eq!(h.block_state, "minecraft:gold_block");
        assert!((h.distance - 3.0).abs() < 1e-4);

        // Ray starting INSIDE the AABB in empty voxel (1, 1, 0) looking +Z hits (1, 1, 1)
        let h = raycast_schematic_voxels(
            &s,
            Vec3::new(1.5, 1.5, 0.25),
            Vec3::Z,
            10.0,
            LayerVisibilityFilter::All,
        )
        .expect("inside origin hit");
        assert_eq!(h.voxel, [1, 1, 1]);
        assert_eq!(h.normal, IVec3::NEG_Z);
        assert_eq!(h.adjacent, IVec3::new(1, 1, 0));
        assert!((h.distance - 0.75).abs() < 1e-4);

        // LayerVisibilityFilter: vertical ray down column x=2, z=2 has diamond at y=2 only;
        // add stone at (2, 0, 2) and test All vs UpTo(1) vs Single(0) vs Single(1).
        let mut layered = s.clone();
        layered.set_voxel(2, 0, 2, Some("minecraft:emerald_block"));

        let top_hit = raycast_schematic_voxels(
            &layered,
            Vec3::new(2.5, 10.0, 2.5),
            Vec3::NEG_Y,
            30.0,
            LayerVisibilityFilter::All,
        )
        .expect("All hits y=2");
        assert_eq!(top_hit.voxel, [2, 2, 2]);
        assert_eq!(top_hit.block_state, "minecraft:diamond_block");
        assert_eq!(top_hit.normal, IVec3::Y);

        let upto_hit = raycast_schematic_voxels(
            &layered,
            Vec3::new(2.5, 10.0, 2.5),
            Vec3::NEG_Y,
            30.0,
            LayerVisibilityFilter::UpTo(1),
        )
        .expect("UpTo(1) skips y=2 and hits y=0");
        assert_eq!(upto_hit.voxel, [2, 0, 2]);
        assert_eq!(upto_hit.block_state, "minecraft:emerald_block");
        assert_eq!(upto_hit.normal, IVec3::Y);
        assert!((upto_hit.distance - 9.0).abs() < 1e-4);

        let single_miss = raycast_schematic_voxels(
            &layered,
            Vec3::new(2.5, 10.0, 2.5),
            Vec3::NEG_Y,
            30.0,
            LayerVisibilityFilter::Single(1),
        );
        assert!(single_miss.is_none());

        let single_hit = raycast_schematic_voxels(
            &layered,
            Vec3::new(2.5, 10.0, 2.5),
            Vec3::NEG_Y,
            30.0,
            LayerVisibilityFilter::Single(0),
        )
        .expect("Single(0) hits emerald");
        assert_eq!(single_hit.voxel, [2, 0, 2]);

        // Miss: ray outside AABB
        assert!(
            raycast_schematic_voxels(
                &layered,
                Vec3::new(10.0, 10.0, 10.0),
                Vec3::X,
                50.0,
                LayerVisibilityFilter::All,
            )
            .is_none()
        );

        // Miss: max_dist shorter than hit distance
        assert!(
            raycast_schematic_voxels(
                &layered,
                Vec3::new(-5.0, 1.5, 1.5),
                Vec3::X,
                5.5, // gold block is at distance 6.0
                LayerVisibilityFilter::All,
            )
            .is_none()
        );

        // Dense grid path (> 64 voxels) produces identical hit
        let mut dense = Schematic::empty("Dense", [6, 6, 6]);
        for x in 0..6 {
            for z in 0..6 {
                dense.set_voxel(x, 0, z, Some("minecraft:stone"));
                dense.set_voxel(x, 1, z, Some("minecraft:dirt"));
            }
        }
        assert!(dense.voxels.len() > 64);
        let dh = raycast_schematic_voxels(
            &dense,
            Vec3::new(3.2, 8.0, 4.7),
            Vec3::NEG_Y,
            20.0,
            LayerVisibilityFilter::UpTo(0),
        )
        .expect("dense raycast");
        assert_eq!(dh.voxel, [3, 0, 4]);
        assert_eq!(dh.block_state, "minecraft:stone");
        assert_eq!(dh.normal, IVec3::Y);
        assert!((dh.distance - 7.0).abs() < 1e-4);

        // Ray starting directly inside a solid voxel returns distance 0 and a unit cardinal normal
        let inside_solid = raycast_schematic_voxels(
            &s,
            Vec3::new(1.5, 1.5, 1.5),
            Vec3::new(0.0, 0.0, -1.0),
            10.0,
            LayerVisibilityFilter::All,
        )
        .expect("inside solid hit");
        assert_eq!(inside_solid.voxel, [1, 1, 1]);
        assert_eq!(inside_solid.normal, IVec3::Z);
        assert_eq!(inside_solid.distance, 0.0);

        // Sparse grid path (volume > DENSE_RAYCAST_GRID_LIMIT and > 64 voxels)
        let mut sparse = Schematic::empty("SparseLarge", [80, 80, 80]);
        for i in 0..70u32 {
            sparse.set_voxel(i, 10, 40, Some("minecraft:bricks"));
        }
        let sh = raycast_schematic_voxels(
            &sparse,
            Vec3::new(35.5, 50.0, 40.5),
            Vec3::NEG_Y,
            100.0,
            LayerVisibilityFilter::All,
        )
        .expect("sparse raycast hit");
        assert_eq!(sh.voxel, [35, 10, 40]);
        assert_eq!(sh.normal, IVec3::Y);
        assert_eq!(sh.block_state, "minecraft:bricks");
        assert!((sh.distance - 39.0).abs() < 1e-4);
    }

    #[test]
    fn floor_plane_raycast_intersects_and_rejects_parallel_or_behind() {
        let hit = raycast_floor_plane(
            Vec3::new(1.5, 4.0, -2.5),
            Vec3::new(0.0, -1.0, 0.0),
            0.0,
            20.0,
        );
        assert_eq!(hit, Some(IVec3::new(1, 0, -3)));

        // Angled ray hitting y = 2.0 at (3.5, 2.0, 1.5)
        let dir = Vec3::new(1.0, -1.0, 0.5).normalize();
        let hit = raycast_floor_plane(Vec3::new(1.5, 4.0, 0.5), dir, 2.0, 20.0);
        assert_eq!(hit, Some(IVec3::new(3, 2, 1)));

        // Parallel ray -> None
        assert_eq!(
            raycast_floor_plane(Vec3::new(0.0, 4.0, 0.0), Vec3::X, 0.0, 100.0),
            None
        );

        // Pointing away from plane -> None
        assert_eq!(
            raycast_floor_plane(Vec3::new(0.0, 4.0, 0.0), Vec3::Y, 0.0, 100.0),
            None
        );

        // Exceeds max_dist -> None
        assert_eq!(
            raycast_floor_plane(Vec3::new(0.0, 10.0, 0.0), Vec3::NEG_Y, 0.0, 5.0),
            None
        );
    }

    #[test]
    fn expanding_and_mirrored_edits_shift_cleanly_and_flip_blockstates() {
        let mut s = Schematic::empty("Mirror Test", [3, 2, 3]);
        s.set_voxel(1, 0, 1, Some("minecraft:stone_bricks"));

        // Positive expansion
        let shift = s
            .set_voxel_expanding(IVec3::new(4, 1, 2), Some("minecraft:cobblestone"))
            .expect("positive expand");
        assert_eq!(shift, IVec3::ZERO);
        assert_eq!(s.size, [5, 2, 3]);
        assert_eq!(s.voxel_at(4, 1, 2), Some("minecraft:cobblestone"));

        // Negative expansion shifts all existing blocks by (+2, +1, +1)
        let shift = s
            .set_voxel_expanding(IVec3::new(-2, -1, -1), Some("minecraft:gold_block"))
            .expect("negative expand");
        assert_eq!(shift, IVec3::new(2, 1, 1));
        assert_eq!(s.size, [7, 3, 4]);
        assert_eq!(s.voxel_at(0, 0, 0), Some("minecraft:gold_block"));
        assert_eq!(s.voxel_at(3, 1, 2), Some("minecraft:stone_bricks"));
        assert_eq!(s.voxel_at(6, 2, 3), Some("minecraft:cobblestone"));

        // Out-of-bounds erase is a no-op returning Some(ZERO)
        assert_eq!(
            s.set_voxel_expanding(IVec3::new(-5, 0, 0), None),
            Some(IVec3::ZERO)
        );
        assert_eq!(s.size, [7, 3, 4]);

        // Exceeding MAX_SCHEMATIC_DIM returns None without modifying schematic
        assert_eq!(
            s.set_voxel_expanding(
                IVec3::new(MAX_SCHEMATIC_DIM as i32, 0, 0),
                Some("minecraft:stone")
            ),
            None
        );
        assert_eq!(s.size, [7, 3, 4]);

        // Mirror positions & mirrored stair placement with authentic blockstate flipping
        let mut sym = Schematic::empty("Sym", [5, 3, 5]);
        assert_eq!(
            sym.mirror_positions(IVec3::new(1, 0, 1), true, true),
            vec![
                IVec3::new(1, 0, 1),
                IVec3::new(3, 0, 1),
                IVec3::new(1, 0, 3),
                IVec3::new(3, 0, 3),
            ]
        );
        // Center column deduplicates to 1 position
        assert_eq!(
            sym.mirror_positions(IVec3::new(2, 0, 2), true, true),
            vec![IVec3::new(2, 0, 2)]
        );

        let mshift = sym
            .set_voxel_mirrored(
                IVec3::new(0, 0, 0),
                Some("minecraft:oak_stairs[facing=east,half=bottom,shape=outer_left]"),
                true,
                true,
            )
            .expect("mirrored stairs");
        assert_eq!(mshift, IVec3::ZERO);
        assert_eq!(
            sym.voxel_at(0, 0, 0),
            Some("minecraft:oak_stairs[facing=east,half=bottom,shape=outer_left]")
        );
        assert_eq!(
            sym.voxel_at(4, 0, 0),
            Some("minecraft:oak_stairs[facing=west,half=bottom,shape=outer_right]")
        );
        assert_eq!(
            sym.voxel_at(0, 0, 4),
            Some("minecraft:oak_stairs[facing=east,half=bottom,shape=outer_right]")
        );
        assert_eq!(
            sym.voxel_at(4, 0, 4),
            Some("minecraft:oak_stairs[facing=west,half=bottom,shape=outer_left]")
        );

        // Negative mirrored placement shifts symmetrically on both sides
        let nshift = sym
            .set_voxel_mirrored(
                IVec3::new(-1, 0, 2),
                Some("minecraft:oak_stairs[facing=east]"),
                true,
                false,
            )
            .expect("negative mirrored expand");
        assert_eq!(nshift, IVec3::new(1, 0, 0));
        assert_eq!(sym.size, [7, 3, 5]);
        assert_eq!(sym.voxel_at(0, 0, 2), Some("minecraft:oak_stairs[facing=east]"));
        assert_eq!(sym.voxel_at(6, 0, 2), Some("minecraft:oak_stairs[facing=west]"));
    }

    #[test]
    fn fill_box_extrude_clear_subregion_and_property_editing_work() {
        let mut s = Schematic::empty("Builder", [5, 3, 5]);

        // Fill box with X mirror symmetry
        let filled = s.fill_box_expanding(
            IVec3::new(0, 0, 0),
            IVec3::new(1, 1, 0),
            Some("minecraft:oak_stairs[facing=east]"),
            true,
            false,
        );
        assert_eq!(filled, 8);
        assert_eq!(s.voxel_at(0, 0, 0), Some("minecraft:oak_stairs[facing=east]"));
        assert_eq!(s.voxel_at(4, 1, 0), Some("minecraft:oak_stairs[facing=west]"));

        // Clear subregion removes normalized inclusive box
        let cleared = s.clear_subregion([4, 1, 0], [3, 0, 0]);
        assert_eq!(cleared, 4);
        assert_eq!(s.voxel_at(4, 1, 0), None);
        assert_eq!(s.voxel_at(0, 0, 0), Some("minecraft:oak_stairs[facing=east]"));

        // Mirrored box erase removes both sides cleanly without expanding
        s.set_voxel(4, 0, 0, Some("minecraft:stone"));
        let erased = s.fill_box_expanding(
            IVec3::new(0, 0, 0),
            IVec3::new(0, 0, 0),
            None,
            true,
            false,
        );
        assert_eq!(erased, 2);
        assert_eq!(s.voxel_at(0, 0, 0), None);
        assert_eq!(s.voxel_at(4, 0, 0), None);

        // Excessive box volume (> 128_000) is safely rejected as 0
        assert_eq!(
            s.fill_box_expanding(
                IVec3::ZERO,
                IVec3::new(99, 99, 19),
                Some("minecraft:stone"),
                false,
                false,
            ),
            0
        );

        // Negative fill_box_expanding shifts existing blocks cleanly
        let mut neg_box = Schematic::empty("NegBox", [2, 2, 2]);
        neg_box.set_voxel(1, 1, 1, Some("minecraft:gold_block"));
        let neg_filled = neg_box.fill_box_expanding(
            IVec3::new(-1, 0, 0),
            IVec3::new(0, 0, 0),
            Some("minecraft:stone"),
            false,
            false,
        );
        assert_eq!(neg_filled, 2);
        assert_eq!(neg_box.size, [3, 2, 2]);
        assert_eq!(neg_box.voxel_at(2, 1, 1), Some("minecraft:gold_block"));
        assert_eq!(neg_box.voxel_at(0, 0, 0), Some("minecraft:stone"));
        assert_eq!(neg_box.voxel_at(1, 0, 0), Some("minecraft:stone"));

        // Extrude coplanar wall along +Z and along -Z (requiring negative shift!)
        let mut wall = Schematic::empty("Wall", [3, 3, 1]);
        for y in 0..3 {
            for x in 0..3 {
                wall.set_voxel(x, y, 0, Some("minecraft:stone_bricks"));
            }
        }
        // Place a different block in the corner to ensure BFS stays within matching material
        wall.set_voxel(2, 2, 0, Some("minecraft:cobblestone"));

        // Non-cardinal normal is rejected cleanly
        assert_eq!(wall.extrude_coplanar_face([0, 0, 0], IVec3::new(1, 1, 0), 64), 0);

        // Respect max_blocks cap on a temporary clone
        let mut capped = wall.clone();
        assert_eq!(capped.extrude_coplanar_face([0, 0, 0], IVec3::Z, 4), 4);
        assert_eq!(capped.block_count(), wall.block_count() + 4);

        let extruded_pos = wall.extrude_coplanar_face([0, 0, 0], IVec3::Z, 1024);
        assert_eq!(extruded_pos, 8);
        assert_eq!(wall.size, [3, 3, 2]);
        assert_eq!(wall.voxel_at(1, 1, 1), Some("minecraft:stone_bricks"));
        assert_eq!(wall.voxel_at(2, 2, 1), None);

        // Blocked seed face (z=0 already has z=1 occupied) returns 0
        assert_eq!(wall.extrude_coplanar_face([0, 0, 0], IVec3::Z, 1024), 0);

        // Extrude back side along -Z -> expands negatively and shifts existing Z by +1
        let extruded_neg = wall.extrude_coplanar_face([0, 0, 0], IVec3::NEG_Z, 1024);
        assert_eq!(extruded_neg, 8);
        assert_eq!(wall.size, [3, 3, 3]);
        assert_eq!(wall.voxel_at(0, 0, 0), Some("minecraft:stone_bricks"));
        assert_eq!(wall.voxel_at(2, 2, 1), Some("minecraft:cobblestone"));

        // Single-voxel property editing (insert + overwrite + invalid) & parse_block_state_parts
        assert!(wall.set_voxel_property(0, 0, 0, "waterlogged", "true"));
        assert!(wall.set_voxel_property(0, 0, 0, "facing", "north"));
        assert_eq!(
            wall.voxel_at(0, 0, 0),
            Some("minecraft:stone_bricks[facing=north,waterlogged=true]")
        );
        assert!(wall.set_voxel_property(0, 0, 0, "facing", "west"));
        assert_eq!(
            wall.voxel_at(0, 0, 0),
            Some("minecraft:stone_bricks[facing=west,waterlogged=true]")
        );
        assert!(!wall.set_voxel_property(0, 0, 0, "", "west"));
        assert!(!wall.set_voxel_property(2, 2, 2, "facing", "south")); // empty cell

        let (name, props) =
            parse_block_state_parts("minecraft:oak_door[open=false,facing=east,hinge=left]");
        assert_eq!(name, "minecraft:oak_door");
        assert_eq!(
            props,
            vec![("facing", "east"), ("hinge", "left"), ("open", "false")]
        );
    }

    #[test]
    fn stack_formatting_and_base_block_hash_are_deterministic_and_nonzero() {
        assert_eq!(format_minecraft_stacks(0), "0");
        assert_eq!(format_minecraft_stacks(42), "42");
        assert_eq!(format_minecraft_stacks(63), "63");
        assert_eq!(format_minecraft_stacks(64), "1×64");
        assert_eq!(format_minecraft_stacks(128), "2×64");
        assert_eq!(format_minecraft_stacks(137), "2×64 + 9");
        assert_eq!(format_minecraft_stacks(1728), "27×64");

        let h1 = base_block_hash("minecraft:stone_bricks[waterlogged=true]");
        let h2 = base_block_hash("stone_bricks");
        let h3 = base_block_hash("  MINECRAFT:Stone_Bricks[facing=north] ");
        assert_eq!(h1, h2);
        assert_eq!(h2, h3);
        assert_ne!(h1, 0);
        assert_ne!(base_block_hash("minecraft:oak_planks"), h1);
        assert_ne!(base_block_hash(""), 0);
    }

    #[test]
    fn undo_history_records_undoes_redoes_clears_and_respects_capacity() {
        let mut hist = SchematicUndoHistory::with_max_entries(3);
        assert!(!hist.can_undo());
        assert!(!hist.can_redo());
        assert_eq!(hist.undo_label(), None);
        assert_eq!(hist.redo_label(), None);

        let mut cur = Schematic::empty("Undo Lab", [3, 3, 3]);
        for i in 0..4u32 {
            hist.record(format!("Step {i}"), &cur);
            cur.set_voxel(i % 3, i / 3, 0, Some("minecraft:stone"));
        }
        // Capacity 3 dropped Step 0 -> remaining: Step 1, Step 2, Step 3
        assert_eq!(hist.undo_len(), 3);
        assert_eq!(hist.undo_label(), Some("Step 3"));

        // Undo Step 3
        let (lbl, prev) = hist.undo(&cur).expect("undo step 3");
        assert_eq!(lbl, "Step 3");
        assert_eq!(prev.block_count(), 3);
        cur = prev;
        assert!(hist.can_redo());
        assert_eq!(hist.redo_label(), Some("Step 3"));
        assert_eq!(hist.undo_label(), Some("Step 2"));

        // Redo Step 3
        let (lbl, next) = hist.redo(&cur).expect("redo step 3");
        assert_eq!(lbl, "Step 3");
        assert_eq!(next.block_count(), 4);
        cur = next;
        assert!(!hist.can_redo());

        // New edit after undo clears redo stack
        let (_, prev) = hist.undo(&cur).expect("undo again");
        cur = prev;
        assert!(hist.can_redo());
        hist.record("Branch Edit", &cur);
        assert!(!hist.can_redo());
        assert_eq!(hist.undo_label(), Some("Branch Edit"));

        hist.clear();
        assert!(!hist.can_undo());
        assert!(!hist.can_redo());

        // Default capacity is 64
        let mut def = SchematicUndoHistory::default();
        for i in 0..70 {
            def.record(format!("E{i}"), &cur);
        }
        assert_eq!(def.undo_len(), 64);
        assert_eq!(def.undo_label(), Some("E69"));
    }

    #[test]
    fn vanilla_structure_scanner_indexes_temp_tree_lazily_and_skips_empty() {
        let tmp = std::env::temp_dir().join(format!(
            "mc_rust_studio_vanilla_scan_test_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&tmp);
        let root = tmp.join("data").join("minecraft").join("structure");

        // Write invalid NBT bytes to prove the scanner NEVER opens/decompresses files!
        let files = [
            "empty.nbt",
            "bastion/mobs/empty.nbt",
            "village/plains/houses/plains_medium_house_1.nbt",
            "ancient_city/city/entrance/entrance_path_1.nbt",
            "igloo/top.nbt",
            "woodland_mansion/1x1_a1.nbt",
            "igloo/readme.txt",
        ];
        for rel in files {
            let p = root.join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, b"not-even-gzip-bytes").unwrap();
        }

        let entries = scan_vanilla_structures_dir(&tmp);
        assert_eq!(entries.len(), 4);

        assert_eq!(entries[0].category, "Ancient City");
        assert_eq!(entries[0].display_name, "Entrance Path 1");
        assert_eq!(
            entries[0].rel_id,
            "ancient_city/city/entrance/entrance_path_1"
        );

        assert_eq!(entries[1].category, "Igloo");
        assert_eq!(entries[1].display_name, "Top");
        assert_eq!(entries[1].rel_id, "igloo/top");

        assert_eq!(entries[2].category, "Village · Plains");
        assert_eq!(entries[2].display_name, "Plains Medium House 1");
        assert_eq!(
            entries[2].rel_id,
            "village/plains/houses/plains_medium_house_1"
        );

        assert_eq!(entries[3].category, "Woodland Mansion");
        assert_eq!(entries[3].display_name, "1x1 A1");
        assert_eq!(entries[3].rel_id, "woodland_mansion/1x1_a1");

        // Verify fallback directory (`worldgen/structure/minecraft`) works when `data/...` is absent
        let fb_tmp = std::env::temp_dir().join(format!(
            "mc_rust_studio_vanilla_scan_fb_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&fb_tmp);
        let fb_file = fb_tmp
            .join("worldgen")
            .join("structure")
            .join("minecraft")
            .join("pillager_outpost")
            .join("watchtower.nbt");
        std::fs::create_dir_all(fb_file.parent().unwrap()).unwrap();
        std::fs::write(&fb_file, b"placeholder").unwrap();
        let fb_entries = scan_vanilla_structures_dir(&fb_tmp);
        assert_eq!(fb_entries.len(), 1);
        assert_eq!(fb_entries[0].category, "Pillager Outpost");
        assert_eq!(fb_entries[0].display_name, "Watchtower");

        let _ = std::fs::remove_dir_all(&tmp);
        let _ = std::fs::remove_dir_all(&fb_tmp);

        // Sanity check against real `.local/prepared-26.3` if present in the workspace
        let workspace_prepared = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join(".local")
            .join("prepared-26.3");
        if workspace_prepared.is_dir() {
            let real_entries = scan_vanilla_structures_dir(&workspace_prepared);
            assert!(
                real_entries.len() > 1000,
                "expected >1000 vanilla 26.3 structures, found {}",
                real_entries.len()
            );
            assert!(
                real_entries
                    .iter()
                    .all(|e| !e.rel_id.ends_with("/empty") && e.rel_id != "empty")
            );
            assert!(
                real_entries
                    .iter()
                    .any(|e| e.category == "Village · Plains")
            );
            assert!(real_entries.iter().any(|e| e.category == "Ancient City"));
            assert!(real_entries.iter().any(|e| e.category == "Trial Chambers"));
        }
    }
}
