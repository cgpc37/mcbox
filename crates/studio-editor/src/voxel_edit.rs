//! Live Voxel Block Editor (Axiom / Godot-inspired) — 3D DDA Raycast, Brushes, Palette & Undo/Redo
//! backed by Horizon's live `ServerHost::edit_blocks` (string BlockState deltas).

use glam::{IVec3, Vec3};

/// Active editing tool inside the Live Voxel Block Editor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VoxelEditTool {
    /// Place a block on the adjacent face of the hovered voxel.
    Place,
    /// Break (set to air) the hovered voxel.
    Break,
    /// Replace (paint) the hovered voxel in-place with the selected block.
    Paint,
    /// 3D spherical brush (left-click places/paints, Shift+left-click carves air).
    BrushSphere,
    /// Two-corner Box Fill (click corner A, then click corner B to fill or hollow).
    BoxFill,
    /// Eyedropper — sample the block ID under the cursor.
    Eyedropper,
}

impl VoxelEditTool {
    pub fn label(self) -> &'static str {
        match self {
            Self::Place => "Place (1)",
            Self::Break => "Break (2)",
            Self::Paint => "Paint (3)",
            Self::BrushSphere => "Brush (4)",
            Self::BoxFill => "Box Fill (5)",
            Self::Eyedropper => "Eyedrop (6)",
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
    pub box_hollow: bool,
    pub hovered: Option<VoxelHit>,
    pub box_anchor: Option<IVec3>,
    pub last_edit_summary: String,
    pub history: VoxelHistory,
}

impl Default for VoxelEditorState {
    fn default() -> Self {
        Self {
            enabled: false,
            tool: VoxelEditTool::Place,
            active_block_id: "minecraft:stone_bricks".to_string(),
            brush_radius: 2,
            box_hollow: false,
            hovered: None,
            box_anchor: None,
            last_edit_summary: "Enable Block Editor (B) and click in any 3D viewport.".to_string(),
            history: VoxelHistory::default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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

        let undone = stack.pop_undo().expect("undo tx");
        assert_eq!(
            undone.undo_edits(),
            vec![(IVec3::new(1, 64, 1), "minecraft:air".to_string())]
        );
        assert_eq!(stack.undo_count(), 0);
        assert_eq!(stack.redo_count(), 1);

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
    }
}
