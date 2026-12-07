//! Live Voxel Block Editor (Axiom / Blender-inspired) — 3D DDA Raycast, Coplanar Extrude,
//! Wall Line, Multi-Shape Brushes, Mirror Symmetry, Schematics, Palette & Undo/Redo
//! backed by Horizon's live `ServerHost::edit_blocks` (string BlockState deltas).

use glam::{IVec3, Vec3};
use std::collections::{HashSet, VecDeque};

/// Active editing tool inside the Live Voxel Block Editor.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum VoxelEditTool {
    /// Pure 3D Selection mode — selects/manipulates scene objects and NEVER places blocks.
    #[default]
    Select,
    /// Place a block on the adjacent face of the hovered voxel.
    Place,
    /// Extrude a single voxel or connected coplanar face region outward along the struck normal.
    Extrude,
    /// Click two endpoints to build a straight 3D Bresenham wall extruded vertically by `wall_height`.
    WallLine,
    /// Two-corner Box Fill (click corner A, then click corner B to fill or hollow).
    BoxFill,
    /// 3D sculpting brush (Sphere, Cylinder, or Disc; Shift+click carves air).
    BrushSphere,
    /// Replace (paint) the hovered voxel or coplanar surface in-place with the selected block.
    Paint,
    /// Break (set to air) the hovered voxel.
    Break,
    /// Eyedropper — sample the block ID under the cursor.
    Eyedropper,
    /// Two-corner region selection (`Pos 1` / `Pos 2`) for capturing live Minecraft schematics.
    SchematicSelect,
    /// Stamp the active transformed schematic anchored at the hovered voxel.
    SchematicPaste,
    /// Click in 3D to drop a new rectangular Trigger Volume at the hovered surface.
    PlaceTrigger,
}

impl VoxelEditTool {
    pub fn label(self) -> &'static str {
        match self {
            Self::Select => "Select (V)",
            Self::Place => "Place (1)",
            Self::Extrude => "Extrude (E)",
            Self::WallLine => "Wall Line",
            Self::BoxFill => "Box Fill (5)",
            Self::BrushSphere => "Brush (4)",
            Self::Paint => "Paint (3)",
            Self::Break => "Break (2)",
            Self::Eyedropper => "Eyedrop (6)",
            Self::SchematicSelect => "Region Select",
            Self::SchematicPaste => "Paste Schematic",
            Self::PlaceTrigger => "Place Trigger",
        }
    }
}

/// Face extrusion selection mode for [`VoxelEditTool::Extrude`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ExtrudeMode {
    Single,
    #[default]
    CoplanarRegion,
}

impl ExtrudeMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Single => "Single Block",
            Self::CoplanarRegion => "Coplanar Face",
        }
    }
}

/// Sculpting brush volume shape for [`VoxelEditTool::BrushSphere`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BrushShape {
    #[default]
    Sphere,
    Cylinder,
    Disc,
}

impl BrushShape {
    pub const ALL: [Self; 3] = [Self::Sphere, Self::Cylinder, Self::Disc];

    pub fn label(self) -> &'static str {
        match self {
            Self::Sphere => "Sphere",
            Self::Cylinder => "Cylinder",
            Self::Disc => "Disc",
        }
    }
}

/// Curated palette entry for quick Minecraft 26.3 block building.
#[derive(Clone, Copy, Debug)]
pub struct BlockPaletteEntry {
    pub block_id: &'static str,
    pub label: &'static str,
    pub category: &'static str,
    pub swatch_rgb: [u8; 3],
}

pub const DEFAULT_BLOCK_PALETTE: &[BlockPaletteEntry] = &[
    BlockPaletteEntry {
        block_id: "minecraft:stone_bricks",
        label: "Stone Bricks",
        category: "Stone",
        swatch_rgb: [130, 130, 134],
    },
    BlockPaletteEntry {
        block_id: "minecraft:mossy_stone_bricks",
        label: "Mossy Bricks",
        category: "Stone",
        swatch_rgb: [110, 128, 102],
    },
    BlockPaletteEntry {
        block_id: "minecraft:deepslate_bricks",
        label: "Deepslate Bricks",
        category: "Stone",
        swatch_rgb: [72, 74, 80],
    },
    BlockPaletteEntry {
        block_id: "minecraft:cobblestone",
        label: "Cobblestone",
        category: "Stone",
        swatch_rgb: [122, 122, 122],
    },
    BlockPaletteEntry {
        block_id: "minecraft:grass_block",
        label: "Grass Block",
        category: "Nature",
        swatch_rgb: [102, 168, 72],
    },
    BlockPaletteEntry {
        block_id: "minecraft:dirt",
        label: "Dirt",
        category: "Nature",
        swatch_rgb: [134, 96, 67],
    },
    BlockPaletteEntry {
        block_id: "minecraft:oak_log",
        label: "Oak Log",
        category: "Wood",
        swatch_rgb: [108, 86, 56],
    },
    BlockPaletteEntry {
        block_id: "minecraft:oak_planks",
        label: "Oak Planks",
        category: "Wood",
        swatch_rgb: [176, 142, 86],
    },
    BlockPaletteEntry {
        block_id: "minecraft:spruce_planks",
        label: "Spruce Planks",
        category: "Wood",
        swatch_rgb: [118, 86, 50],
    },
    BlockPaletteEntry {
        block_id: "minecraft:oak_leaves",
        label: "Oak Leaves",
        category: "Nature",
        swatch_rgb: [68, 128, 48],
    },
    BlockPaletteEntry {
        block_id: "minecraft:glass",
        label: "Glass",
        category: "Decor",
        swatch_rgb: [188, 224, 238],
    },
    BlockPaletteEntry {
        block_id: "minecraft:glowstone",
        label: "Glowstone",
        category: "Lights",
        swatch_rgb: [242, 206, 114],
    },
    BlockPaletteEntry {
        block_id: "minecraft:lantern",
        label: "Lantern",
        category: "Lights",
        swatch_rgb: [250, 178, 78],
    },
    BlockPaletteEntry {
        block_id: "minecraft:sea_lantern",
        label: "Sea Lantern",
        category: "Lights",
        swatch_rgb: [172, 226, 218],
    },
    BlockPaletteEntry {
        block_id: "minecraft:water",
        label: "Water",
        category: "Nature",
        swatch_rgb: [52, 116, 224],
    },
    BlockPaletteEntry {
        block_id: "minecraft:gold_block",
        label: "Gold Block",
        category: "Special",
        swatch_rgb: [246, 208, 62],
    },
    BlockPaletteEntry {
        block_id: "minecraft:diamond_block",
        label: "Diamond Block",
        category: "Special",
        swatch_rgb: [94, 228, 222],
    },
    BlockPaletteEntry {
        block_id: "minecraft:red_wool",
        label: "Red Wool",
        category: "Decor",
        swatch_rgb: [178, 44, 40],
    },
    BlockPaletteEntry {
        block_id: "minecraft:white_concrete",
        label: "White Concrete",
        category: "Decor",
        swatch_rgb: [220, 224, 226],
    },
    BlockPaletteEntry {
        block_id: "minecraft:sand",
        label: "Sand",
        category: "Nature",
        swatch_rgb: [222, 208, 152],
    },
];

/// Result of a 3D DDA voxel raycast.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VoxelHit {
    /// Solid/pickable voxel coordinate struck by the ray.
    pub block: IVec3,
    /// Outward face normal (`±X`, `±Y`, `±Z`) of the struck face.
    pub normal: IVec3,
    /// Adjacent cell (`block + normal`) where a new block would be placed.
    pub adjacent: IVec3,
}

/// Exact Amanatides-Woo 3D DDA voxel traversal.
///
/// Steps through every integer voxel along `origin + t * dir` for `t in [0, max_dist]`.
/// Returns the first voxel where `is_pickable(voxel)` is `true`, along with the exact entry face normal.
pub fn raycast_voxels<F>(
    origin: Vec3,
    dir: Vec3,
    max_dist: f32,
    mut is_pickable: F,
) -> Option<VoxelHit>
where
    F: FnMut(IVec3) -> bool,
{
    let len = dir.length();
    if len < 1e-6 || max_dist <= 0.0 {
        return None;
    }
    let d = dir / len;

    let mut cell = IVec3::new(
        origin.x.floor() as i32,
        origin.y.floor() as i32,
        origin.z.floor() as i32,
    );

    let step = IVec3::new(
        if d.x >= 0.0 { 1 } else { -1 },
        if d.y >= 0.0 { 1 } else { -1 },
        if d.z >= 0.0 { 1 } else { -1 },
    );

    let init_axis = |o: f32, v: f32, c: i32, s: i32| -> (f32, f32) {
        if v.abs() < 1e-7 {
            (f32::INFINITY, f32::INFINITY)
        } else {
            let next_boundary = if s > 0 { (c + 1) as f32 } else { c as f32 };
            let t_max = (next_boundary - o) / v;
            let t_delta = (1.0 / v).abs();
            (t_max.max(0.0), t_delta)
        }
    };

    let (mut t_max_x, t_delta_x) = init_axis(origin.x, d.x, cell.x, step.x);
    let (mut t_max_y, t_delta_y) = init_axis(origin.y, d.y, cell.y, step.y);
    let (mut t_max_z, t_delta_z) = init_axis(origin.z, d.z, cell.z, step.z);

    let mut last_normal = IVec3::Y;
    let mut t = 0.0f32;
    let max_steps = (max_dist * 3.0).ceil() as usize + 8;

    for _ in 0..max_steps {
        if t > 0.0 && is_pickable(cell) {
            return Some(VoxelHit {
                block: cell,
                normal: last_normal,
                adjacent: cell + last_normal,
            });
        }

        if t_max_x <= t_max_y && t_max_x <= t_max_z {
            t = t_max_x;
            if t > max_dist {
                break;
            }
            cell.x += step.x;
            t_max_x += t_delta_x;
            last_normal = IVec3::new(-step.x, 0, 0);
        } else if t_max_y <= t_max_z {
            t = t_max_y;
            if t > max_dist {
                break;
            }
            cell.y += step.y;
            t_max_y += t_delta_y;
            last_normal = IVec3::new(0, -step.y, 0);
        } else {
            t = t_max_z;
            if t > max_dist {
                break;
            }
            cell.z += step.z;
            t_max_z += t_delta_z;
            last_normal = IVec3::new(0, 0, -step.z);
        }
    }

    None
}

fn is_air_block_state(state: &str) -> bool {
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

/// Flood-fills a connected coplanar surface region perpendicular to `normal` starting at `start`.
///
/// Includes cells where `block_at(cell) == block_at(start)` and the adjacent exposed face
/// `block_at(cell + normal)` is air, up to `max_cells` voxels (typically 256).
pub fn compute_coplanar_region(
    start: IVec3,
    normal: IVec3,
    max_cells: usize,
    block_at: impl Fn(IVec3) -> String,
) -> Vec<IVec3> {
    if max_cells == 0 || normal == IVec3::ZERO {
        return Vec::new();
    }
    let target_block = block_at(start);
    if is_air_block_state(&target_block) {
        return Vec::new();
    }
    if !is_air_block_state(&block_at(start + normal)) {
        return Vec::new();
    }

    let (axis_a, axis_b) = if normal.x != 0 {
        (IVec3::Y, IVec3::Z)
    } else if normal.y != 0 {
        (IVec3::X, IVec3::Z)
    } else {
        (IVec3::X, IVec3::Y)
    };
    let offsets = [axis_a, -axis_a, axis_b, -axis_b];

    let cap = max_cells.min(4096);
    let mut visited = HashSet::with_capacity(cap.min(512));
    let mut queue = VecDeque::with_capacity(cap.min(512));
    let mut out = Vec::with_capacity(cap.min(512));

    visited.insert(start);
    queue.push_back(start);

    while let Some(cell) = queue.pop_front() {
        out.push(cell);
        if out.len() >= cap {
            break;
        }
        for delta in offsets {
            let next = cell + delta;
            if visited.contains(&next) {
                continue;
            }
            if block_at(next) == target_block && is_air_block_state(&block_at(next + normal)) {
                visited.insert(next);
                queue.push_back(next);
            }
        }
    }
    out
}

/// Extrudes `base_cells` outward along `normal` for `depth` layers (`1..=24`).
pub fn compute_extrude_cells(base_cells: &[IVec3], normal: IVec3, depth: i32) -> Vec<IVec3> {
    if base_cells.is_empty() || normal == IVec3::ZERO {
        return Vec::new();
    }
    let d = depth.clamp(1, 24);
    let mut seen = HashSet::with_capacity(base_cells.len() * d as usize);
    let mut out = Vec::with_capacity(base_cells.len() * d as usize);
    for step in 1..=d {
        let shift = normal * step;
        for &cell in base_cells {
            let target = cell + shift;
            if seen.insert(target) {
                out.push(target);
            }
        }
    }
    out
}

/// Computes a 3D Bresenham line from `a` to `b` (inclusive) extruded vertically upward by `height` (`1..=24`).
pub fn compute_wall_line_cells(a: IVec3, b: IVec3, height: i32) -> Vec<IVec3> {
    let h = height.clamp(1, 24);
    let line = bresenham_3d(a, b);
    let mut seen = HashSet::with_capacity(line.len() * h as usize);
    let mut out = Vec::with_capacity(line.len() * h as usize);
    for p in line {
        for dy in 0..h {
            let cell = IVec3::new(p.x, p.y + dy, p.z);
            if seen.insert(cell) {
                out.push(cell);
            }
        }
    }
    out
}

fn bresenham_3d(a: IVec3, b: IVec3) -> Vec<IVec3> {
    let mut pts = Vec::new();
    let mut x1 = a.x;
    let mut y1 = a.y;
    let mut z1 = a.z;
    let dx = (b.x - a.x).abs();
    let dy = (b.y - a.y).abs();
    let dz = (b.z - a.z).abs();
    let xs = if b.x > a.x { 1 } else { -1 };
    let ys = if b.y > a.y { 1 } else { -1 };
    let zs = if b.z > a.z { 1 } else { -1 };

    pts.push(IVec3::new(x1, y1, z1));

    // Clamp overly long accidental lines to 512 steps so the editor stays snappy
    let max_steps = dx.max(dy).max(dz).min(512);
    if dx >= dy && dx >= dz {
        let mut p1 = 2 * dy - dx;
        let mut p2 = 2 * dz - dx;
        for _ in 0..max_steps {
            x1 += xs;
            if p1 >= 0 {
                y1 += ys;
                p1 -= 2 * dx;
            }
            if p2 >= 0 {
                z1 += zs;
                p2 -= 2 * dx;
            }
            p1 += 2 * dy;
            p2 += 2 * dz;
            pts.push(IVec3::new(x1, y1, z1));
        }
    } else if dy >= dx && dy >= dz {
        let mut p1 = 2 * dx - dy;
        let mut p2 = 2 * dz - dy;
        for _ in 0..max_steps {
            y1 += ys;
            if p1 >= 0 {
                x1 += xs;
                p1 -= 2 * dy;
            }
            if p2 >= 0 {
                z1 += zs;
                p2 -= 2 * dy;
            }
            p1 += 2 * dx;
            p2 += 2 * dz;
            pts.push(IVec3::new(x1, y1, z1));
        }
    } else {
        let mut p1 = 2 * dy - dz;
        let mut p2 = 2 * dx - dz;
        for _ in 0..max_steps {
            z1 += zs;
            if p1 >= 0 {
                y1 += ys;
                p1 -= 2 * dz;
            }
            if p2 >= 0 {
                x1 += xs;
                p2 -= 2 * dz;
            }
            p1 += 2 * dy;
            p2 += 2 * dx;
            pts.push(IVec3::new(x1, y1, z1));
        }
    }
    pts
}

/// Generates voxel positions inside a 3D sphere centered at `center` with integer `radius` (`1..=6`).
pub fn sphere_brush_cells(center: IVec3, radius: i32) -> Vec<IVec3> {
    let r = radius.clamp(1, 6);
    if r <= 1 {
        return vec![center];
    }
    let r_sq = (r as f32 - 0.15) * (r as f32 - 0.15);
    let mut out = Vec::new();
    for dy in -r..=r {
        for dz in -r..=r {
            for dx in -r..=r {
                let dist_sq = (dx * dx + dy * dy + dz * dz) as f32;
                if dist_sq <= r_sq {
                    out.push(center + IVec3::new(dx, dy, dz));
                }
            }
        }
    }
    out
}

/// Generates voxel positions for `BrushShape::Sphere`, `Cylinder`, or horizontal `Disc`.
pub fn compute_brush_cells(center: IVec3, radius: i32, shape: BrushShape) -> Vec<IVec3> {
    match shape {
        BrushShape::Sphere => sphere_brush_cells(center, radius),
        BrushShape::Cylinder => {
            let r = radius.clamp(1, 6);
            if r <= 1 {
                return vec![center];
            }
            let r_sq = (r as f32 - 0.15) * (r as f32 - 0.15);
            let mut out = Vec::new();
            for dy in -r..=r {
                for dz in -r..=r {
                    for dx in -r..=r {
                        let horiz_sq = (dx * dx + dz * dz) as f32;
                        if horiz_sq <= r_sq {
                            out.push(center + IVec3::new(dx, dy, dz));
                        }
                    }
                }
            }
            out
        }
        BrushShape::Disc => {
            let r = radius.clamp(1, 6);
            if r <= 1 {
                return vec![center];
            }
            let r_sq = (r as f32 - 0.15) * (r as f32 - 0.15);
            let mut out = Vec::new();
            for dz in -r..=r {
                for dx in -r..=r {
                    let horiz_sq = (dx * dx + dz * dz) as f32;
                    if horiz_sq <= r_sq {
                        out.push(center + IVec3::new(dx, 0, dz));
                    }
                }
            }
            out
        }
    }
}

/// Expands `(pos, block_state)` edits with optional X and/or Z mirror symmetry about `origin`,
/// deduplicating coincident cells on symmetry planes.
pub fn expand_with_mirror(
    edits: Vec<(IVec3, String)>,
    mirror_x: bool,
    mirror_z: bool,
    origin: IVec3,
) -> Vec<(IVec3, String)> {
    if !mirror_x && !mirror_z {
        return edits;
    }
    let mult = (if mirror_x { 2 } else { 1 }) * (if mirror_z { 2 } else { 1 });
    let mut seen = HashSet::with_capacity(edits.len() * mult);
    let mut out = Vec::with_capacity(edits.len() * mult);

    for (pos, state) in edits {
        let mx = 2 * origin.x - pos.x;
        let mz = 2 * origin.z - pos.z;

        let mut push_unique = |p: IVec3, s: &str| {
            if seen.insert(p) {
                out.push((p, s.to_string()));
            }
        };

        push_unique(pos, &state);
        if mirror_x {
            push_unique(IVec3::new(mx, pos.y, pos.z), &state);
        }
        if mirror_z {
            push_unique(IVec3::new(pos.x, pos.y, mz), &state);
        }
        if mirror_x && mirror_z {
            push_unique(IVec3::new(mx, pos.y, mz), &state);
        }
    }
    out
}

/// Generates voxel positions for a 3D box between `a` and `b` (inclusive), optionally hollow.
/// Clamped to at most 8192 voxels so accidental giant fills never freeze the editor.
pub fn box_fill_cells(a: IVec3, b: IVec3, hollow: bool) -> Vec<IVec3> {
    let min = a.min(b);
    let max = a.max(b);
    let size = (max - min) + IVec3::ONE;
    let volume = (size.x as i64) * (size.y as i64) * (size.z as i64);
    if volume <= 0 || volume > 8192 {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(volume as usize);
    for y in min.y..=max.y {
        for z in min.z..=max.z {
            for x in min.x..=max.x {
                if hollow
                    && x > min.x
                    && x < max.x
                    && y > min.y
                    && y < max.y
                    && z > min.z
                    && z < max.z
                {
                    continue;
                }
                out.push(IVec3::new(x, y, z));
            }
        }
    }
    out
}

/// A single block-state change recorded for Undo/Redo against Horizon's `ServerHost::edit_blocks`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VoxelDelta {
    pub pos: IVec3,
    pub old_state: String,
    pub new_state: String,
}

/// One atomic user edit transaction (single block, brush stroke, or box fill).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VoxelTransaction {
    pub label: String,
    pub deltas: Vec<VoxelDelta>,
}

impl VoxelTransaction {
    /// Returns the reverse `(pos, old_state)` edits needed to undo this transaction via `BulkVoxelApply`.
    pub fn undo_edits(&self) -> Vec<(IVec3, String)> {
        self.deltas
            .iter()
            .rev()
            .map(|d| (d.pos, d.old_state.clone()))
            .collect()
    }

    /// Returns the forward `(pos, new_state)` edits needed to redo this transaction via `BulkVoxelApply`.
    pub fn redo_edits(&self) -> Vec<(IVec3, String)> {
        self.deltas
            .iter()
            .map(|d| (d.pos, d.new_state.clone()))
            .collect()
    }
}

/// Bounded Undo/Redo stack for live voxel editing.
#[derive(Clone, Debug, Default)]
pub struct VoxelHistory {
    undo: Vec<VoxelTransaction>,
    redo: Vec<VoxelTransaction>,
}

/// Backwards-compatible alias for [`VoxelHistory`].
pub type VoxelUndoStack = VoxelHistory;

impl VoxelHistory {
    const MAX_HISTORY: usize = 128;

    pub fn push(&mut self, tx: VoxelTransaction) {
        if tx.deltas.is_empty() {
            return;
        }
        self.redo.clear();
        self.undo.push(tx);
        if self.undo.len() > Self::MAX_HISTORY {
            self.undo.remove(0);
        }
    }

    pub fn pop_undo(&mut self) -> Option<VoxelTransaction> {
        let tx = self.undo.pop()?;
        self.redo.push(tx.clone());
        Some(tx)
    }

    pub fn pop_redo(&mut self) -> Option<VoxelTransaction> {
        let tx = self.redo.pop()?;
        self.undo.push(tx.clone());
        Some(tx)
    }

    pub fn undo_count(&self) -> usize {
        self.undo.len()
    }

    pub fn redo_count(&self) -> usize {
        self.redo.len()
    }

    pub fn last_label(&self) -> Option<&str> {
        self.undo.last().map(|tx| tx.label.as_str())
    }

    pub fn redo_label(&self) -> Option<&str> {
        self.redo.last().map(|tx| tx.label.as_str())
    }

    pub fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
    }
}

/// Editor state for the Live Voxel Block Editor.
#[derive(Clone, Debug)]
pub struct VoxelEditorState {
    pub enabled: bool,
    pub tool: VoxelEditTool,
    pub active_block_id: String,
    pub brush_radius: i32,
    pub brush_shape: BrushShape,
    pub box_hollow: bool,
    pub hovered: Option<VoxelHit>,
    pub box_anchor: Option<IVec3>,
    pub extrude_mode: ExtrudeMode,
    pub extrude_depth: i32,
    pub extrude_anchor: Option<VoxelHit>,
    pub wall_height: i32,
    pub wall_anchor: Option<IVec3>,
    pub paint_flood: bool,
    pub mirror_x: bool,
    pub mirror_z: bool,
    pub mirror_origin: IVec3,
    pub schematic_pos1: Option<IVec3>,
    pub schematic_pos2: Option<IVec3>,
    pub schematic_rotation: u8,
    pub schematic_flip_x: bool,
    pub schematic_flip_z: bool,
    pub schematic_skip_air: bool,
    pub last_edit_summary: String,
    pub history: VoxelHistory,
}

/// Convenience alias for [`VoxelEditorState`].
pub type VoxelEditState = VoxelEditorState;

impl VoxelEditorState {
    /// Returns `true` when block sculpting / blueprint tools are actively intercepting viewport clicks.
    /// `VoxelEditTool::Select` NEVER sculpts blocks even when `enabled == true`.
    pub fn is_sculpting(&self) -> bool {
        self.enabled && self.tool != VoxelEditTool::Select
    }
}

impl Default for VoxelEditorState {
    fn default() -> Self {
        Self {
            enabled: false,
            tool: VoxelEditTool::Select,
            active_block_id: "minecraft:stone_bricks".to_string(),
            brush_radius: 2,
            brush_shape: BrushShape::Sphere,
            box_hollow: false,
            hovered: None,
            box_anchor: None,
            extrude_mode: ExtrudeMode::CoplanarRegion,
            extrude_depth: 1,
            extrude_anchor: None,
            wall_height: 3,
            wall_anchor: None,
            paint_flood: false,
            mirror_x: false,
            mirror_z: false,
            mirror_origin: IVec3::ZERO,
            schematic_pos1: None,
            schematic_pos2: None,
            schematic_rotation: 0,
            schematic_flip_x: false,
            schematic_flip_z: false,
            schematic_skip_air: true,
            last_edit_summary: "Select mode (V) — choose Place, Extrude, Brush or Schematic tool to sculpt."
                .to_string(),
            history: VoxelHistory::default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn select_is_default_and_never_sculpting() {
        let mut st = VoxelEditorState::default();
        assert_eq!(st.tool, VoxelEditTool::Select);
        assert!(!st.is_sculpting());

        st.enabled = true;
        assert!(!st.is_sculpting(), "Select tool must never report is_sculpting()");

        st.tool = VoxelEditTool::Extrude;
        assert!(st.is_sculpting());
    }

    #[test]
    fn dda_raycast_hits_top_face_with_exact_normal() {
        let hit = raycast_voxels(Vec3::new(0.5, 3.5, 0.5), Vec3::NEG_Y, 20.0, |p| p.y == -1)
            .expect("should hit floor");
        assert_eq!(hit.block, IVec3::new(0, -1, 0));
        assert_eq!(hit.normal, IVec3::Y);
        assert_eq!(hit.adjacent, IVec3::new(0, 0, 0));
    }

    #[test]
    fn dda_raycast_hits_side_wall_normal() {
        let hit = raycast_voxels(Vec3::new(0.2, 1.5, 0.5), Vec3::X, 20.0, |p| p.x == 4)
            .expect("should hit wall");
        assert_eq!(hit.block, IVec3::new(4, 1, 0));
        assert_eq!(hit.normal, IVec3::NEG_X);
        assert_eq!(hit.adjacent, IVec3::new(3, 1, 0));
    }

    #[test]
    fn coplanar_region_and_extrude_cells_respect_material_exposure_and_depth() {
        // 3x3 stone floor at y=0, with one block at (1,1,1) covering (1,0,1)
        let block_at = |p: IVec3| -> String {
            if p.y == 0 && (0..=2).contains(&p.x) && (0..=2).contains(&p.z) {
                "minecraft:stone_bricks".to_string()
            } else if p == IVec3::new(1, 1, 1) {
                "minecraft:oak_planks".to_string()
            } else {
                "minecraft:air".to_string()
            }
        };

        let region = compute_coplanar_region(IVec3::new(0, 0, 0), IVec3::Y, 256, block_at);
        // 9 floor cells minus the 1 covered cell (1,0,1) = 8 exposed coplanar cells
        assert_eq!(region.len(), 8);
        assert!(!region.contains(&IVec3::new(1, 0, 1)));

        let extruded = compute_extrude_cells(&region, IVec3::Y, 3);
        assert_eq!(extruded.len(), 24);
        assert!(extruded.contains(&IVec3::new(0, 1, 0)));
        assert!(extruded.contains(&IVec3::new(0, 3, 0)));
        assert!(!extruded.contains(&IVec3::new(1, 1, 1)));
    }

    #[test]
    fn wall_line_cells_extrude_bresenham_path_vertically() {
        let wall = compute_wall_line_cells(IVec3::new(0, 64, 0), IVec3::new(4, 64, 0), 3);
        assert_eq!(wall.len(), 5 * 3);
        assert!(wall.contains(&IVec3::new(0, 64, 0)));
        assert!(wall.contains(&IVec3::new(4, 66, 0)));

        let diag = compute_wall_line_cells(IVec3::new(0, 64, 0), IVec3::new(3, 64, 3), 2);
        assert_eq!(diag.len(), 4 * 2);
    }

    #[test]
    fn brush_shapes_sphere_cylinder_and_disc_have_expected_volumes() {
        let sphere = compute_brush_cells(IVec3::ZERO, 2, BrushShape::Sphere);
        let cyl = compute_brush_cells(IVec3::ZERO, 2, BrushShape::Cylinder);
        let disc = compute_brush_cells(IVec3::ZERO, 2, BrushShape::Disc);

        assert!(!sphere.is_empty());
        assert!(cyl.len() > sphere.len(), "cylinder should contain more voxels than sphere");
        assert!(disc.iter().all(|p| p.y == 0), "disc must stay flat on y == 0");
        assert_eq!(cyl.len(), disc.len() * 5, "r=2 cylinder has 5 layers (-2..=2) of disc");
    }

    #[test]
    fn expand_with_mirror_handles_x_z_and_both_with_plane_dedup() {
        let origin = IVec3::new(10, 64, 20);
        let base = vec![
            (IVec3::new(12, 64, 23), "minecraft:stone_bricks".to_string()),
            (IVec3::new(10, 64, 20), "minecraft:gold_block".to_string()),
        ];

        let mx = expand_with_mirror(base.clone(), true, false, origin);
        assert_eq!(mx.len(), 3); // (12,64,23), (8,64,23), and deduplicated (10,64,20)
        assert!(mx.iter().any(|(p, _)| *p == IVec3::new(8, 64, 23)));

        let both = expand_with_mirror(base, true, true, origin);
        // 4 quadrants for (12,64,23) + 1 deduplicated center (10,64,20) = 5
        assert_eq!(both.len(), 5);
        assert!(both.iter().any(|(p, _)| *p == IVec3::new(8, 64, 17)));
    }

    #[test]
    fn box_fill_solid_and_hollow_counts_match() {
        let solid = box_fill_cells(IVec3::ZERO, IVec3::splat(2), false);
        assert_eq!(solid.len(), 27);
        let hollow = box_fill_cells(IVec3::ZERO, IVec3::splat(2), true);
        assert_eq!(hollow.len(), 26);
        assert!(!hollow.contains(&IVec3::ONE));
    }

    #[test]
    fn undo_redo_history_roundtrips_string_block_states() {
        let mut stack = VoxelHistory::default();
        stack.push(VoxelTransaction {
            label: "Place lantern".into(),
            deltas: vec![VoxelDelta {
                pos: IVec3::new(1, 64, 1),
                old_state: "minecraft:air".into(),
                new_state: "minecraft:lantern[hanging=true]".into(),
            }],
        });
        assert_eq!(stack.undo_count(), 1);
        assert_eq!(stack.redo_count(), 0);
        assert_eq!(stack.last_label(), Some("Place lantern"));
        assert_eq!(stack.redo_label(), None);

        let undone = stack.pop_undo().expect("undo tx");
        assert_eq!(
            undone.undo_edits(),
            vec![(IVec3::new(1, 64, 1), "minecraft:air".to_string())]
        );
        assert_eq!(stack.undo_count(), 0);
        assert_eq!(stack.redo_count(), 1);
        assert_eq!(stack.last_label(), None);
        assert_eq!(stack.redo_label(), Some("Place lantern"));

        let redone = stack.pop_redo().expect("redo tx");
        assert_eq!(
            redone.redo_edits(),
            vec![(
                IVec3::new(1, 64, 1),
                "minecraft:lantern[hanging=true]".to_string()
            )]
        );
        assert_eq!(stack.undo_count(), 1);
        assert_eq!(stack.redo_count(), 0);
        assert_eq!(stack.last_label(), Some("Place lantern"));
        assert_eq!(stack.redo_label(), None);
    }
}
