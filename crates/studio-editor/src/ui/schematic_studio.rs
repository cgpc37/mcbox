//! Dedicated Isolated Schematic & Blueprint Studio (`StudioTab::SchematicStudio`).
//!
//! Full-canvas Blender/NET-Acid voxel blueprint editor backed by Horizon's GPU
//! `SchematicStagePass` (1:1 shared coordinate & camera convention):
//! - Top header strip: active schematic selector, `+ New Blank`, live stats badge,
//!   isolated Undo/Redo, Rotate/Flip/Trim, Save Global/Project, `Paste in World`, Materials toggle.
//! - Left 42px tool rail: Inspect (`V`), Insert (`B`), Delete (`X`), Pick (`I`), Box Fill (`G`),
//!   Extrude (`E`), Sub-Area (`M`), Mirror X/Z symmetry, active brush quick-picker, Frame All (`F`).
//! - Center interactive GPU 3D stage canvas with orbit/pan/zoom, Amanatides–Woo DDA voxel picking,
//!   floor-plane placement, top-left hover telemetry pill, and top-right active mode pills.
//! - Right collapsible side panel (255px): Block Inspector Card (live BlockState property editor),
//!   Sub-Area (`W×H×D`) operations card, and Materials Drawer (`Whole Build` | `This Layer` | `Selected Area`)
//!   with 64-stack counts, 3D Material Highlight, and scoped Material Replace.
//! - Bottom Y-Layer Scrubber (`All` | `Up To` | `Single`, `Ghost Y-1`, `-` / slider / `+`, readout)
//!   plus the floating `All Layers` floor overview modal.

use super::theme::{self, ButtonRole, PillTone};
use super::viewport_overlays::{block_display_name, draw_block_icon};
use super::workbench::WorkbenchCategory;
use super::{PRIMARY_VIEWPORT_ID, StudioCommand, StudioState, StudioTab};
use crate::voxel_edit::VoxelEditTool;
use egui::{
    Align, Align2, Color32, CornerRadius, CursorIcon, FontId, Frame, Id, Key, Layout, Margin,
    Order, PointerButton, Pos2, Rect, RichText, ScrollArea, Sense, Stroke, StrokeKind, Ui,
    Vec2,
};
use glam::{IVec3, Mat4, Vec3, Vec4};
use std::collections::BTreeMap;
use studio_world::{
    LayerVisibilityFilter, PropertyKind, PropertySchema, Schematic, SchematicRaycastHit,
    SchematicScope, SchematicUndoHistory, VanillaStructureEntry, base_block_hash,
    format_minecraft_stacks, parse_block_state_parts, raycast_floor_plane,
    raycast_schematic_voxels,
};

/// Default camera orbit yaw (radians) matching `SchematicStagePass`.
pub const DEFAULT_STUDIO_YAW: f32 = 0.68;
/// Default camera orbit pitch (radians) matching `SchematicStagePass`.
pub const DEFAULT_STUDIO_PITCH: f32 = 0.42;
/// Default camera orbit distance (blocks).
pub const DEFAULT_STUDIO_DISTANCE: f32 = 14.0;
/// Default vertical field of view (degrees) matching `SchematicStagePass`.
pub const DEFAULT_STUDIO_FOV_DEG: f32 = 38.0;

/// Maximum connected voxels extruded by a single click of the Extrude tool.
const MAX_STUDIO_EXTRUDE_BLOCKS: usize = 512;

/// Interactive voxel editing tools available in the Schematic Studio left tool rail.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum SchematicStudioTool {
    #[default]
    Inspect,
    Insert,
    Delete,
    Pick,
    BoxFill,
    Extrude,
    SubArea,
}

impl SchematicStudioTool {
    pub const ALL: [Self; 7] = [
        Self::Inspect,
        Self::Insert,
        Self::Delete,
        Self::Pick,
        Self::BoxFill,
        Self::Extrude,
        Self::SubArea,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Inspect => "Inspect",
            Self::Insert => "Insert",
            Self::Delete => "Delete",
            Self::Pick => "Pick",
            Self::BoxFill => "Box Fill",
            Self::Extrude => "Extrude",
            Self::SubArea => "Sub-Area",
        }
    }

    pub fn short_code(self) -> &'static str {
        match self {
            Self::Inspect => "INSP",
            Self::Insert => "ADD",
            Self::Delete => "DEL",
            Self::Pick => "PICK",
            Self::BoxFill => "BOX",
            Self::Extrude => "EXT",
            Self::SubArea => "AREA",
        }
    }

    pub fn shortcut(self) -> &'static str {
        match self {
            Self::Inspect => "V",
            Self::Insert => "B",
            Self::Delete => "X",
            Self::Pick => "I",
            Self::BoxFill => "G",
            Self::Extrude => "E",
            Self::SubArea => "M",
        }
    }

    pub fn tooltip(self) -> &'static str {
        match self {
            Self::Inspect => "Inspect (V) — Click any block to view & edit its BlockState properties",
            Self::Insert => "Insert (B) — Click a block face or floor grid to place the active block",
            Self::Delete => "Delete (X) — Click any block to erase it (supports Mirror X/Z)",
            Self::Pick => "Pick (I) — Eyedrop a block's exact BlockState into the active brush",
            Self::BoxFill => "Box Fill (G) — Click two opposite corners to fill a 3D box (supports Mirror X/Z)",
            Self::Extrude => "Extrude (E) — Pull a connected coplanar face outward by 1 block",
            Self::SubArea => "Sub-Area (M) — Click two corners to select a 3D W×H×D sub-region",
        }
    }
}

/// Y-Layer visibility slice mode shared 1:1 with `SchematicStagePass`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum BlueprintLayerMode {
    #[default]
    All,
    UpTo,
    Single,
}

impl BlueprintLayerMode {
    pub const ALL: [Self; 3] = [Self::All, Self::UpTo, Self::Single];

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::UpTo => "Up To",
            Self::Single => "Single",
        }
    }

    /// Numeric uniform ID matching `StageLayerMode` (`0 = All`, `1 = UpTo`, `2 = Single`).
    #[inline]
    pub fn as_u32(self) -> u32 {
        match self {
            Self::All => 0,
            Self::UpTo => 1,
            Self::Single => 2,
        }
    }

    /// Converts this UI layer mode + active Y index into `studio_world::LayerVisibilityFilter`.
    #[inline]
    pub fn to_filter(self, active_layer: u32) -> LayerVisibilityFilter {
        match self {
            Self::All => LayerVisibilityFilter::All,
            Self::UpTo => LayerVisibilityFilter::UpTo(active_layer),
            Self::Single => LayerVisibilityFilter::Single(active_layer),
        }
    }
}

/// Scope selector for the right-hand Materials Drawer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum MaterialsScope {
    #[default]
    WholeBuild,
    ThisLayer,
    SelectedArea,
}

impl MaterialsScope {
    pub const ALL: [Self; 3] = [Self::WholeBuild, Self::ThisLayer, Self::SelectedArea];

    pub fn label(self) -> &'static str {
        match self {
            Self::WholeBuild => "Whole Build",
            Self::ThisLayer => "This Layer",
            Self::SelectedArea => "Selected Area",
        }
    }
}

/// 3D wireframe box emitted by [`SchematicStudioState::overlay_boxes`] for GPU rendering
/// by `SchematicStagePass` (matches `StageOverlayBox` field-for-field).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StageWireBox {
    pub min: Vec3,
    pub max: Vec3,
    pub color: [f32; 4],
    pub on_top: bool,
}

/// Complete persistent state for the dedicated `StudioTab::SchematicStudio` Blueprint & Voxel Editor
/// and the lazy Vanilla Minecraft 26.3 structure browser.
#[derive(Clone, Debug)]
pub struct SchematicStudioState {
    // Active schematic sync & GPU stage invalidation
    pub active_schematic_id: Option<String>,
    pub revision: u64,
    pub dirty_subchunks: Vec<[i32; 3]>,
    pub texture_id: Option<egui::TextureId>,
    pub viewport_px: [u32; 2],
    pub needs_render: bool,
    pub is_visible_this_frame: bool,
    pub stats_blocks: usize,
    pub stats_triangles: usize,

    // Orbit camera (exact 1:1 convention with SchematicStagePass::compute_stage_camera)
    pub target: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    pub distance: f32,
    pub fov_deg: f32,
    pub auto_framed_key: Option<String>,

    // Direct voxel editing state
    pub tool: SchematicStudioTool,
    pub active_block: String,
    pub mirror_x: bool,
    pub mirror_z: bool,
    pub box_start: Option<IVec3>,
    pub undo_history: SchematicUndoHistory,

    // Hover & voxel inspector selection
    pub hovered: Option<SchematicRaycastHit>,
    pub hovered_floor: Option<IVec3>,
    pub selected_voxel: Option<[u32; 3]>,

    // Blueprint Y-layer scrubber & All Layers modal
    pub layer_mode: BlueprintLayerMode,
    pub active_layer: u32,
    pub ghost_below: bool,
    pub all_layers_modal_open: bool,

    // 3D Sub-Area (W×H×D) selection bounds
    pub subarea_a: Option<[u32; 3]>,
    pub subarea_b: Option<[u32; 3]>,

    // Right-hand Materials Drawer & 3D Material Highlight
    pub materials_open: bool,
    pub materials_scope: MaterialsScope,
    pub materials_search: String,
    pub highlighted_material: Option<String>,

    // Lazy Vanilla Minecraft 26.3 structure browser (populated by studio-engine)
    pub vanilla_structures: Vec<VanillaStructureEntry>,
    pub vanilla_search: String,
    pub vanilla_category: String,

    // Compact brush quick-picker popover state
    pub block_picker_open: bool,
    pub block_picker_search: String,
}

impl Default for SchematicStudioState {
    fn default() -> Self {
        Self {
            active_schematic_id: None,
            revision: 1,
            dirty_subchunks: Vec::new(),
            texture_id: None,
            viewport_px: [640, 480],
            needs_render: true,
            is_visible_this_frame: false,
            stats_blocks: 0,
            stats_triangles: 0,
            target: Vec3::new(3.5, 2.5, 1.5),
            yaw: DEFAULT_STUDIO_YAW,
            pitch: DEFAULT_STUDIO_PITCH,
            distance: DEFAULT_STUDIO_DISTANCE,
            fov_deg: DEFAULT_STUDIO_FOV_DEG,
            auto_framed_key: None,
            tool: SchematicStudioTool::Inspect,
            active_block: "minecraft:stone_bricks".to_string(),
            mirror_x: false,
            mirror_z: false,
            box_start: None,
            undo_history: SchematicUndoHistory::new(),
            hovered: None,
            hovered_floor: None,
            selected_voxel: None,
            layer_mode: BlueprintLayerMode::All,
            active_layer: 0,
            ghost_below: true,
            all_layers_modal_open: false,
            subarea_a: None,
            subarea_b: None,
            materials_open: true,
            materials_scope: MaterialsScope::WholeBuild,
            materials_search: String::new(),
            highlighted_material: None,
            vanilla_structures: Vec::new(),
            vanilla_search: String::new(),
            vanilla_category: String::new(),
            block_picker_open: false,
            block_picker_search: String::new(),
        }
    }
}

impl SchematicStudioState {
    /// Computes the exact 3D camera eye position matching `SchematicStagePass::compute_stage_camera`.
    #[inline]
    pub fn camera_eye(&self) -> Vec3 {
        let dist = self.distance.clamp(1.0, 400.0);
        let pitch = self.pitch.clamp(-1.48, 1.48);
        self.target
            + Vec3::new(
                dist * pitch.cos() * self.yaw.sin(),
                dist * pitch.sin(),
                dist * pitch.cos() * self.yaw.cos(),
            )
    }

    /// Computes `(eye, view, proj * view)` matching `SchematicStagePass::compute_stage_camera` 1:1.
    #[inline]
    pub fn camera_matrices(&self, aspect: f32) -> (Vec3, Mat4, Mat4) {
        let dist = self.distance.clamp(1.0, 400.0);
        let eye = self.camera_eye();
        let view = Mat4::look_at_rh(eye, self.target, Vec3::Y);
        let proj = Mat4::perspective_rh(
            self.fov_deg.to_radians(),
            aspect.max(0.1),
            0.05,
            (dist * 8.0).max(500.0),
        );
        (eye, view, proj * view)
    }

    /// Unprojects pointer position `pos` inside `rect` into an exact world-space ray
    /// `(origin, dir.normalize())` matching `SchematicStagePass` projection 1:1.
    pub fn screen_to_world_ray(&self, rect: Rect, pos: Pos2) -> (Vec3, Vec3) {
        let w = rect.width().max(1.0);
        let h = rect.height().max(1.0);
        let aspect = (w / h).max(0.1);
        let (eye, _view, vp) = self.camera_matrices(aspect);
        let inv = vp.inverse();

        let x_ndc = ((pos.x - rect.left()) / w) * 2.0 - 1.0;
        let y_ndc = 1.0 - ((pos.y - rect.top()) / h) * 2.0;

        let near_h = inv * Vec4::new(x_ndc, y_ndc, 0.0, 1.0);
        let far_h = inv * Vec4::new(x_ndc, y_ndc, 1.0, 1.0);
        let near = if near_h.w.abs() > 1e-6 {
            near_h.truncate() / near_h.w
        } else {
            eye
        };
        let far = if far_h.w.abs() > 1e-6 {
            far_h.truncate() / far_h.w
        } else {
            self.target
        };
        let delta = far - near;
        let dir = if delta.length_squared() > 1e-10 {
            delta.normalize()
        } else {
            (self.target - eye).normalize_or(Vec3::NEG_Z)
        };
        (near, dir)
    }

    /// Computes camera orthonormal `(right, up, forward)` vectors for smooth panning.
    fn camera_basis(&self) -> (Vec3, Vec3, Vec3) {
        let eye = self.camera_eye();
        let forward = (self.target - eye).normalize_or(Vec3::NEG_Z);
        let right = forward.cross(Vec3::Y).normalize_or(Vec3::X);
        let up = right.cross(forward).normalize_or(Vec3::Y);
        (right, up, forward)
    }

    /// Centers `target` on `schem.size * 0.5` and computes an ideal framing `distance` from its
    /// bounding sphere radius.
    pub fn frame_schematic(&mut self, schem: &Schematic) {
        let sx = schem.size[0].max(1) as f32;
        let sy = schem.size[1].max(1) as f32;
        let sz = schem.size[2].max(1) as f32;
        self.target = Vec3::new(sx * 0.5, sy * 0.5, sz * 0.5);
        let radius = (sx * sx + sy * sy + sz * sz).sqrt() * 0.5;
        let half_fov = (self.fov_deg.to_radians() * 0.5).clamp(0.15, 1.2);
        let ideal_dist = (radius / half_fov.sin()) * 1.35;
        self.distance = ideal_dist.clamp(4.0, 320.0);
        self.yaw = DEFAULT_STUDIO_YAW;
        self.pitch = DEFAULT_STUDIO_PITCH;
        self.auto_framed_key = Some(schem.id.clone());
        self.needs_render = true;
    }

    /// Returns the normalized inclusive `(min, max)` voxel bounds of the active 3D Sub-Area, if set.
    pub fn normalized_subarea(&self) -> Option<([u32; 3], [u32; 3])> {
        let (a, b) = (self.subarea_a?, self.subarea_b?);
        Some((
            [a[0].min(b[0]), a[1].min(b[1]), a[2].min(b[2])],
            [a[0].max(b[0]), a[1].max(b[1]), a[2].max(b[2])],
        ))
    }

    /// Returns the deterministic non-zero FNV-1a material hash for `highlighted_material`,
    /// or `0` when no 3D material highlight is active.
    pub fn highlight_material_hash(&self) -> u32 {
        self.highlighted_material
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(base_block_hash)
            .unwrap_or(0)
    }

    /// Marks the entire schematic stage mesh dirty so `SchematicStagePass` performs a full rebuild.
    pub fn mark_full_rebuild(&mut self) {
        self.revision = self.revision.wrapping_add(1).max(1);
        self.dirty_subchunks.clear();
        self.needs_render = true;
    }

    /// Marks the `16×16×16` sub-chunk containing `pos` (plus any adjacent boundary sub-chunks when
    /// `coord % 16 == 0 || coord % 16 == 15`) dirty for incremental GPU re-meshing.
    pub fn mark_voxel_dirty(&mut self, pos: [u32; 3]) {
        self.revision = self.revision.wrapping_add(1).max(1);
        let cx = (pos[0] as i32).div_euclid(16);
        let cy = (pos[1] as i32).div_euclid(16);
        let cz = (pos[2] as i32).div_euclid(16);

        let mut push_unique = |c: [i32; 3]| {
            if !self.dirty_subchunks.contains(&c) {
                self.dirty_subchunks.push(c);
            }
        };

        push_unique([cx, cy, cz]);

        let lx = pos[0] % 16;
        let ly = pos[1] % 16;
        let lz = pos[2] % 16;
        if lx == 0 && cx > 0 {
            push_unique([cx - 1, cy, cz]);
        } else if lx == 15 {
            push_unique([cx + 1, cy, cz]);
        }
        if ly == 0 && cy > 0 {
            push_unique([cx, cy - 1, cz]);
        } else if ly == 15 {
            push_unique([cx, cy + 1, cz]);
        }
        if lz == 0 && cz > 0 {
            push_unique([cx, cy, cz - 1]);
        } else if lz == 15 {
            push_unique([cx, cy, cz + 1]);
        }

        self.needs_render = true;
    }

    /// Generates all 3D wireframe overlay boxes for `SchematicStagePass`:
    /// - Hovered voxel cyan outline
    /// - Insert adjacent emerald ghost box (including mirror previews)
    /// - Delete crimson box (including mirror previews)
    /// - Extrude violet box + target preview
    /// - BoxFill orange preview box
    /// - Selected voxel gold outline
    /// - Sub-Area amber 3D cage
    pub fn overlay_boxes(&self, schem: Option<&Schematic>) -> Vec<StageWireBox> {
        const EPS: f32 = 0.008;
        let voxel_box = |pos: IVec3, pad: f32, color: [f32; 4], on_top: bool| StageWireBox {
            min: pos.as_vec3() - Vec3::splat(pad),
            max: (pos + IVec3::ONE).as_vec3() + Vec3::splat(pad),
            color,
            on_top,
        };

        let mut boxes = Vec::with_capacity(8);

        // 1. Sub-Area amber 3D cage (or first-corner marker while dragging corner B)
        if let Some((lo, hi)) = self.normalized_subarea() {
            boxes.push(StageWireBox {
                min: Vec3::new(lo[0] as f32, lo[1] as f32, lo[2] as f32) - Vec3::splat(0.015),
                max: Vec3::new((hi[0] + 1) as f32, (hi[1] + 1) as f32, (hi[2] + 1) as f32)
                    + Vec3::splat(0.015),
                color: [0.95, 0.72, 0.22, 0.96],
                on_top: true,
            });
        } else if self.tool == SchematicStudioTool::SubArea
            && let Some(a) = self.subarea_a
        {
            boxes.push(voxel_box(
                IVec3::new(a[0] as i32, a[1] as i32, a[2] as i32),
                0.015,
                [0.95, 0.72, 0.22, 0.95],
                true,
            ));
        }

        // 2. Selected voxel gold outline
        if let Some(sel) = self.selected_voxel {
            let exists = schem.is_none_or(|s| s.voxel_at(sel[0], sel[1], sel[2]).is_some());
            if exists {
                boxes.push(voxel_box(
                    IVec3::new(sel[0] as i32, sel[1] as i32, sel[2] as i32),
                    0.012,
                    [1.0, 0.84, 0.22, 1.0],
                    true,
                ));
            }
        }

        // 3. BoxFill orange preview box
        if self.tool == SchematicStudioTool::BoxFill
            && let Some(start) = self.box_start
        {
            let end = self
                .hovered
                .as_ref()
                .map(|h| h.adjacent)
                .or(self.hovered_floor)
                .unwrap_or(start);
            let lo = start.min(end);
            let hi = start.max(end);
            boxes.push(StageWireBox {
                min: lo.as_vec3() - Vec3::splat(0.012),
                max: (hi + IVec3::ONE).as_vec3() + Vec3::splat(0.012),
                color: [0.96, 0.56, 0.16, 0.96],
                on_top: true,
            });
        }

        // 4. Hover & tool-specific target overlays
        if let Some(hit) = &self.hovered {
            let hit_iv = IVec3::new(hit.voxel[0] as i32, hit.voxel[1] as i32, hit.voxel[2] as i32);
            match self.tool {
                SchematicStudioTool::Inspect
                | SchematicStudioTool::Pick
                | SchematicStudioTool::SubArea => {
                    boxes.push(voxel_box(hit_iv, EPS, [0.32, 0.82, 0.96, 0.95], false));
                }
                SchematicStudioTool::Insert => {
                    boxes.push(voxel_box(hit_iv, EPS, [0.32, 0.82, 0.96, 0.55], false));
                    let targets = if let Some(s) = schem {
                        s.mirror_positions(hit.adjacent, self.mirror_x, self.mirror_z)
                    } else {
                        vec![hit.adjacent]
                    };
                    for t in targets {
                        boxes.push(voxel_box(t, EPS, [0.24, 0.92, 0.48, 0.96], true));
                    }
                }
                SchematicStudioTool::Delete => {
                    let targets = if let Some(s) = schem {
                        s.mirror_positions(hit_iv, self.mirror_x, self.mirror_z)
                    } else {
                        vec![hit_iv]
                    };
                    for t in targets {
                        boxes.push(voxel_box(t, 0.012, [0.95, 0.26, 0.28, 0.98], true));
                    }
                }
                SchematicStudioTool::Extrude => {
                    boxes.push(voxel_box(hit_iv, 0.010, [0.72, 0.44, 0.98, 0.96], true));
                    boxes.push(voxel_box(
                        hit.adjacent,
                        0.008,
                        [0.82, 0.58, 1.0, 0.72],
                        false,
                    ));
                }
                SchematicStudioTool::BoxFill => {
                    boxes.push(voxel_box(hit_iv, EPS, [0.32, 0.82, 0.96, 0.60], false));
                    if self.box_start.is_none() {
                        boxes.push(voxel_box(
                            hit.adjacent,
                            0.010,
                            [0.96, 0.56, 0.16, 0.92],
                            true,
                        ));
                    }
                }
            }
        } else if let Some(floor_pos) = self.hovered_floor {
            match self.tool {
                SchematicStudioTool::Insert => {
                    let targets = if let Some(s) = schem {
                        s.mirror_positions(floor_pos, self.mirror_x, self.mirror_z)
                    } else {
                        vec![floor_pos]
                    };
                    for t in targets {
                        boxes.push(voxel_box(t, EPS, [0.24, 0.92, 0.48, 0.92], true));
                    }
                }
                SchematicStudioTool::BoxFill if self.box_start.is_none() => {
                    boxes.push(voxel_box(
                        floor_pos,
                        0.010,
                        [0.96, 0.56, 0.16, 0.90],
                        true,
                    ));
                }
                _ => {}
            }
        }

        boxes
    }

    // ========================================================================
    // Direct Voxel & Blueprint Operations (Pure & Unit-Testable)
    // ========================================================================

    /// Resets per-schematic editing/session overlays when switching to another schematic.
    pub fn reset_for_schematic(&mut self, schem: &Schematic) {
        self.active_schematic_id = Some(schem.id.clone());
        self.undo_history.clear();
        self.hovered = None;
        self.hovered_floor = None;
        self.selected_voxel = None;
        self.box_start = None;
        self.subarea_a = None;
        self.subarea_b = None;
        self.highlighted_material = None;
        self.layer_mode = BlueprintLayerMode::All;
        self.active_layer = 0;
        self.all_layers_modal_open = false;
        self.stats_blocks = schem.block_count();
        self.frame_schematic(schem);
        self.mark_full_rebuild();
    }

    /// Inserts `self.active_block` at signed voxel coordinate `pos` (with X/Z mirroring and
    /// automatic bounds expansion), recording an isolated Undo snapshot and marking dirty sub-chunks.
    pub fn apply_insert(&mut self, schem: &mut Schematic, pos: IVec3) -> Option<String> {
        let block = self.active_block.trim().to_string();
        if block.is_empty() {
            return None;
        }
        let before = schem.clone();
        let pre_targets = schem.mirror_positions(pos, self.mirror_x, self.mirror_z);
        let shift = schem.set_voxel_mirrored(pos, Some(&block), self.mirror_x, self.mirror_z)?;
        self.undo_history
            .record(format!("Insert {}", block_display_name(&block)), &before);

        if shift != IVec3::ZERO {
            if let Some(sel) = &mut self.selected_voxel {
                sel[0] = sel[0].saturating_add(shift.x as u32);
                sel[1] = sel[1].saturating_add(shift.y as u32);
                sel[2] = sel[2].saturating_add(shift.z as u32);
            }
            if let Some(a) = &mut self.subarea_a {
                a[0] = a[0].saturating_add(shift.x as u32);
                a[1] = a[1].saturating_add(shift.y as u32);
                a[2] = a[2].saturating_add(shift.z as u32);
            }
            if let Some(b) = &mut self.subarea_b {
                b[0] = b[0].saturating_add(shift.x as u32);
                b[1] = b[1].saturating_add(shift.y as u32);
                b[2] = b[2].saturating_add(shift.z as u32);
            }
            if let Some(bs) = &mut self.box_start {
                *bs += shift;
            }
            self.active_layer = self.active_layer.saturating_add(shift.y as u32);
            self.target += shift.as_vec3();
            self.mark_full_rebuild();
        } else {
            for t in pre_targets {
                if t.x >= 0 && t.y >= 0 && t.z >= 0 {
                    self.mark_voxel_dirty([t.x as u32, t.y as u32, t.z as u32]);
                }
            }
        }
        self.stats_blocks = schem.block_count();
        let placed = pos + shift;
        Some(format!(
            "Inserted {} at ({}, {}, {})",
            block_display_name(&block),
            placed.x,
            placed.y,
            placed.z
        ))
    }

    /// Erases the voxel at `pos` (and any mirrored counterparts when Mirror X/Z is active),
    /// recording an isolated Undo snapshot and marking affected sub-chunks dirty.
    pub fn apply_delete(&mut self, schem: &mut Schematic, pos: [u32; 3]) -> Option<String> {
        let iv = IVec3::new(pos[0] as i32, pos[1] as i32, pos[2] as i32);
        let targets = schem.mirror_positions(iv, self.mirror_x, self.mirror_z);
        let any_present = targets.iter().any(|t| {
            t.x >= 0
                && t.y >= 0
                && t.z >= 0
                && schem.voxel_at(t.x as u32, t.y as u32, t.z as u32).is_some()
        });
        if !any_present {
            return None;
        }

        let before = schem.clone();
        schem.set_voxel_mirrored(iv, None, self.mirror_x, self.mirror_z)?;
        self.undo_history.record("Delete Block", &before);
        for t in targets {
            if t.x >= 0 && t.y >= 0 && t.z >= 0 {
                self.mark_voxel_dirty([t.x as u32, t.y as u32, t.z as u32]);
            }
        }
        if let Some(sel) = self.selected_voxel
            && schem.voxel_at(sel[0], sel[1], sel[2]).is_none()
        {
            self.selected_voxel = None;
        }
        self.stats_blocks = schem.block_count();
        Some(format!("Deleted block at ({}, {}, {})", pos[0], pos[1], pos[2]))
    }

    /// Eyedrops the voxel at `pos` into `self.active_block` and selects it for inspection.
    pub fn apply_pick(&mut self, schem: &Schematic, pos: [u32; 3]) -> Option<String> {
        let state = schem.voxel_at(pos[0], pos[1], pos[2])?;
        self.active_block = state.to_string();
        self.selected_voxel = Some(pos);
        self.needs_render = true;
        Some(format!("Picked brush: {}", block_display_name(state)))
    }

    /// Handles a 2-click Box Fill interaction: first click anchors `box_start`, second click fills
    /// `[box_start ..= pos]` with `self.active_block` (with mirroring & bounds expansion).
    pub fn apply_box_fill_click(&mut self, schem: &mut Schematic, pos: IVec3) -> Option<String> {
        let Some(start) = self.box_start.take() else {
            self.box_start = Some(pos);
            self.needs_render = true;
            return Some(format!(
                "Box Fill corner 1: ({}, {}, {}) — click opposite corner",
                pos.x, pos.y, pos.z
            ));
        };

        let block = self.active_block.trim().to_string();
        if block.is_empty() {
            return None;
        }
        let before = schem.clone();
        let count =
            schem.fill_box_expanding(start, pos, Some(&block), self.mirror_x, self.mirror_z);
        if count == 0 {
            return None;
        }
        self.undo_history
            .record(format!("Box Fill ({count} blk)"), &before);
        self.stats_blocks = schem.block_count();
        self.mark_full_rebuild();
        Some(format!(
            "Box Fill: placed {count} × {}",
            block_display_name(&block)
        ))
    }

    /// Extrudes the connected coplanar face seeded at `hit.voxel` along `hit.normal`.
    pub fn apply_extrude(
        &mut self,
        schem: &mut Schematic,
        hit: &SchematicRaycastHit,
    ) -> Option<String> {
        let before = schem.clone();
        let count = schem.extrude_coplanar_face(hit.voxel, hit.normal, MAX_STUDIO_EXTRUDE_BLOCKS);
        if count == 0 {
            return None;
        }
        self.undo_history
            .record(format!("Extrude Face ({count} blk)"), &before);
        self.stats_blocks = schem.block_count();
        self.mark_full_rebuild();
        Some(format!("Extruded {count} coplanar blocks"))
    }

    /// Handles a 2-click Sub-Area selection (`subarea_a` -> `subarea_b`).
    pub fn apply_subarea_click(&mut self, pos: [u32; 3]) -> String {
        if self.subarea_a.is_none() || self.subarea_b.is_some() {
            self.subarea_a = Some(pos);
            self.subarea_b = None;
            self.needs_render = true;
            format!(
                "Sub-Area corner A: ({}, {}, {}) — click corner B",
                pos[0], pos[1], pos[2]
            )
        } else {
            self.subarea_b = Some(pos);
            self.needs_render = true;
            if let Some((lo, hi)) = self.normalized_subarea() {
                let w = hi[0] - lo[0] + 1;
                let h = hi[1] - lo[1] + 1;
                let d = hi[2] - lo[2] + 1;
                format!("Selected Sub-Area {w}×{h}×{d}")
            } else {
                "Selected Sub-Area".to_string()
            }
        }
    }

    /// Updates a single BlockState property `key=value` on `pos` with full Undo support.
    pub fn apply_set_voxel_property(
        &mut self,
        schem: &mut Schematic,
        pos: [u32; 3],
        key: &str,
        value: &str,
    ) -> bool {
        let Some(prev_state) = schem.voxel_at(pos[0], pos[1], pos[2]).map(str::to_string) else {
            return false;
        };
        let before = schem.clone();
        if !schem.set_voxel_property(pos[0], pos[1], pos[2], key, value) {
            return false;
        }
        let changed = schem
            .voxel_at(pos[0], pos[1], pos[2])
            .is_none_or(|next| next != prev_state);
        if !changed {
            return false;
        }
        self.undo_history.record(format!("Set {key}={value}"), &before);
        self.mark_voxel_dirty(pos);
        true
    }

    /// Replaces `from_block` with `to_block` within an optional inclusive `box_filter` (with Undo).
    pub fn apply_replace_material(
        &mut self,
        schem: &mut Schematic,
        from_block: &str,
        to_block: &str,
        box_filter: Option<([u32; 3], [u32; 3])>,
    ) -> usize {
        let before = schem.clone();
        let count = schem.replace_material(from_block, to_block, box_filter);
        if count > 0 {
            self.undo_history.record(
                format!(
                    "Replace {} -> {}",
                    block_display_name(from_block),
                    block_display_name(to_block)
                ),
                &before,
            );
            self.stats_blocks = schem.block_count();
            self.mark_full_rebuild();
        }
        count
    }

    /// Clears all non-air blocks inside the normalized Sub-Area (with Undo).
    pub fn apply_clear_subarea(&mut self, schem: &mut Schematic) -> usize {
        let Some((lo, hi)) = self.normalized_subarea() else {
            return 0;
        };
        let before = schem.clone();
        let removed = schem.clear_subregion(lo, hi);
        if removed > 0 {
            self.undo_history
                .record(format!("Clear Sub-Area ({removed} blk)"), &before);
            if let Some(sel) = self.selected_voxel
                && schem.voxel_at(sel[0], sel[1], sel[2]).is_none()
            {
                self.selected_voxel = None;
            }
            self.stats_blocks = schem.block_count();
            self.mark_full_rebuild();
        }
        removed
    }

    /// Extracts the normalized Sub-Area into a new standalone [`Schematic`].
    pub fn extract_subarea_schematic(&self, schem: &Schematic) -> Option<Schematic> {
        let (lo, hi) = self.normalized_subarea()?;
        let name = format!("{} Sub-Area", schem.name);
        Some(schem.extract_subregion(lo, hi, name))
    }

    /// Rotates `schem` 90° clockwise around `+Y` (with Undo).
    pub fn apply_rotate_cw(&mut self, schem: &mut Schematic) {
        let before = schem.clone();
        *schem = schem.rotated_cw(1);
        self.undo_history.record("Rotate 90° CW", &before);
        self.selected_voxel = None;
        self.box_start = None;
        self.subarea_a = None;
        self.subarea_b = None;
        self.stats_blocks = schem.block_count();
        self.mark_full_rebuild();
    }

    /// Mirrors `schem` across X and/or Z (with Undo).
    pub fn apply_flip(&mut self, schem: &mut Schematic, flip_x: bool, flip_z: bool) {
        if !flip_x && !flip_z {
            return;
        }
        let before = schem.clone();
        *schem = schem.flipped(flip_x, flip_z);
        let label = match (flip_x, flip_z) {
            (true, true) => "Flip X/Z",
            (true, false) => "Flip X",
            (false, true) => "Flip Z",
            (false, false) => unreachable!(),
        };
        self.undo_history.record(label, &before);
        self.selected_voxel = None;
        self.box_start = None;
        self.subarea_a = None;
        self.subarea_b = None;
        self.stats_blocks = schem.block_count();
        self.mark_full_rebuild();
    }

    /// Tightens `schem` bounding box to its occupied voxels (with Undo).
    pub fn apply_trim(&mut self, schem: &mut Schematic) {
        let before = schem.clone();
        schem.trim_bounds();
        if *schem == before {
            return;
        }
        self.undo_history.record("Trim Bounds", &before);
        self.selected_voxel = None;
        self.box_start = None;
        self.subarea_a = None;
        self.subarea_b = None;
        self.active_layer = self.active_layer.min(schem.size[1].saturating_sub(1));
        self.stats_blocks = schem.block_count();
        self.frame_schematic(schem);
        self.mark_full_rebuild();
    }

    /// Reverts the most recent isolated Schematic Studio edit.
    pub fn apply_undo(&mut self, schem: &mut Schematic) -> Option<String> {
        let (label, prev) = self.undo_history.undo(schem)?;
        *schem = prev;
        self.active_layer = self.active_layer.min(schem.size[1].saturating_sub(1));
        if let Some(sel) = self.selected_voxel
            && schem.voxel_at(sel[0], sel[1], sel[2]).is_none()
        {
            self.selected_voxel = None;
        }
        self.stats_blocks = schem.block_count();
        self.mark_full_rebuild();
        Some(label)
    }

    /// Re-applies the most recently undone isolated Schematic Studio edit.
    pub fn apply_redo(&mut self, schem: &mut Schematic) -> Option<String> {
        let (label, next) = self.undo_history.redo(schem)?;
        *schem = next;
        self.active_layer = self.active_layer.min(schem.size[1].saturating_sub(1));
        if let Some(sel) = self.selected_voxel
            && schem.voxel_at(sel[0], sel[1], sel[2]).is_none()
        {
            self.selected_voxel = None;
        }
        self.stats_blocks = schem.block_count();
        self.mark_full_rebuild();
        Some(label)
    }
}

// ============================================================================
// Sync & Active Schematic Helpers
// ============================================================================

/// Syncs `state.schematic_studio` to the schematic currently selected in `state.schematics`
/// (falling back to index `0` when available), framing & rebuilding if the target changed.
pub fn sync_studio_to_selected_schematic(state: &mut StudioState) -> Option<usize> {
    let idx = state
        .schematics
        .selected
        .filter(|&i| i < state.schematics.items.len())
        .or_else(|| (!state.schematics.items.is_empty()).then_some(0))?;
    state.schematics.selected = Some(idx);
    let schem_id = state.schematics.items[idx].id.clone();
    if state.schematic_studio.active_schematic_id.as_deref() != Some(schem_id.as_str()) {
        let schem_clone = state.schematics.items[idx].clone();
        state.schematic_studio.reset_for_schematic(&schem_clone);
    } else if state.schematic_studio.auto_framed_key.as_deref() != Some(schem_id.as_str()) {
        let schem_clone = state.schematics.items[idx].clone();
        state.schematic_studio.frame_schematic(&schem_clone);
        state.schematic_studio.mark_full_rebuild();
    }
    Some(idx)
}

/// Resolves the currently active schematic index for `SchematicStudio`, auto-syncing cleanly when
/// the previously active schematic was removed or not yet initialized.
pub fn resolve_active_schematic_index(state: &mut StudioState) -> Option<usize> {
    if let Some(active_id) = state.schematic_studio.active_schematic_id.as_deref()
        && let Some(idx) = state.schematics.items.iter().position(|s| s.id == active_id)
    {
        if state.schematic_studio.auto_framed_key.as_deref() != Some(active_id) {
            let schem_clone = state.schematics.items[idx].clone();
            state.schematic_studio.frame_schematic(&schem_clone);
        }
        return Some(idx);
    }
    sync_studio_to_selected_schematic(state)
}

/// Switches both `SchematicStudio` and `state.schematics.selected` to library index `idx`.
pub fn switch_active_schematic(state: &mut StudioState, idx: usize) {
    if idx >= state.schematics.items.len() {
        return;
    }
    state.schematics.selected = Some(idx);
    let schem_clone = state.schematics.items[idx].clone();
    state.schematic_studio.reset_for_schematic(&schem_clone);
    state.schematic_preview.needs_render = true;
}

/// Creates a clean blank `16×16×16` schematic in `state.schematics` without touching the live world,
/// switches `SchematicStudio` to it, and arms the `Insert` tool.
pub fn create_blank_schematic(state: &mut StudioState) -> usize {
    let mut n = state.schematics.items.len() + 1;
    let name = loop {
        let candidate = format!("Blueprint {n:02}");
        if state
            .schematics
            .items
            .iter()
            .all(|s| !s.name.eq_ignore_ascii_case(&candidate))
        {
            break candidate;
        }
        n += 1;
    };
    let schem = Schematic::empty(name.clone(), [16, 16, 16]);
    let idx = state
        .schematics
        .add_or_replace_with_scope(schem, SchematicScope::Project);
    switch_active_schematic(state, idx);
    state.schematic_studio.tool = SchematicStudioTool::Insert;
    state.status_message = format!("Created blank 16×16×16 schematic '{name}' — click floor to place blocks");
    idx
}

// ============================================================================
// Vector Tool Icons (Zero Unicode / Tofu Dependency)
// ============================================================================

#[inline]
fn pt(rect: Rect, nx: f32, ny: f32) -> Pos2 {
    Pos2::new(
        rect.left() + rect.width() * nx,
        rect.top() + rect.height() * ny,
    )
}

#[inline]
fn tool_stroke(rect: Rect, color: Color32) -> Stroke {
    let w = (rect.width().min(rect.height()) * 0.11).clamp(1.25, 2.2);
    Stroke::new(w, color)
}

fn paint_tool_insert(painter: &egui::Painter, rect: Rect, color: Color32) {
    let stroke = tool_stroke(rect, color);
    // Crisp isometric cube on lower-left + plus badge top-right
    let cube = Rect::from_min_max(pt(rect, 0.14, 0.34), pt(rect, 0.68, 0.86));
    painter.rect_stroke(cube, CornerRadius::same(1), stroke, StrokeKind::Inside);
    painter.line_segment([pt(rect, 0.14, 0.56), pt(rect, 0.68, 0.56)], stroke);
    // Plus badge
    painter.line_segment([pt(rect, 0.78, 0.12), pt(rect, 0.78, 0.42)], stroke);
    painter.line_segment([pt(rect, 0.63, 0.27), pt(rect, 0.93, 0.27)], stroke);
}

fn paint_tool_pick(painter: &egui::Painter, rect: Rect, color: Color32) {
    let stroke = tool_stroke(rect, color);
    // Diagonal eyedropper body + tip + bulb
    painter.line_segment([pt(rect, 0.18, 0.82), pt(rect, 0.56, 0.44)], stroke);
    painter.line_segment([pt(rect, 0.46, 0.34), pt(rect, 0.66, 0.54)], stroke);
    let bulb = pt(rect, 0.72, 0.28);
    let r = (rect.width().min(rect.height()) * 0.16).max(2.0);
    painter.circle_filled(bulb, r, color);
}

fn paint_tool_box_fill(painter: &egui::Painter, rect: Rect, color: Color32) {
    let stroke = tool_stroke(rect, color);
    let back = Rect::from_min_max(pt(rect, 0.30, 0.14), pt(rect, 0.86, 0.70));
    let front = Rect::from_min_max(pt(rect, 0.14, 0.30), pt(rect, 0.70, 0.86));
    let faint = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 135);
    painter.rect_stroke(
        back,
        CornerRadius::same(1),
        Stroke::new(stroke.width * 0.9, faint),
        StrokeKind::Inside,
    );
    painter.rect_filled(
        front.shrink(2.0),
        CornerRadius::same(1),
        Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 70),
    );
    painter.rect_stroke(front, CornerRadius::same(1), stroke, StrokeKind::Inside);
    painter.line_segment([front.left_top(), back.left_top()], stroke);
    painter.line_segment([front.right_top(), back.right_top()], stroke);
    painter.line_segment([front.right_bottom(), back.right_bottom()], stroke);
}

fn paint_tool_subarea(painter: &egui::Painter, rect: Rect, color: Color32) {
    let stroke = tool_stroke(rect, color);
    let lo = 0.15;
    let hi = 0.85;
    let seg = 0.22;
    painter.line_segment([pt(rect, lo, lo), pt(rect, lo + seg, lo)], stroke);
    painter.line_segment([pt(rect, lo, lo), pt(rect, lo, lo + seg)], stroke);
    painter.line_segment([pt(rect, hi, lo), pt(rect, hi - seg, lo)], stroke);
    painter.line_segment([pt(rect, hi, lo), pt(rect, hi, lo + seg)], stroke);
    painter.line_segment([pt(rect, hi, hi), pt(rect, hi - seg, hi)], stroke);
    painter.line_segment([pt(rect, hi, hi), pt(rect, hi, hi - seg)], stroke);
    painter.line_segment([pt(rect, lo, hi), pt(rect, lo + seg, hi)], stroke);
    painter.line_segment([pt(rect, lo, hi), pt(rect, lo, hi - seg)], stroke);
    // Subtle inner cube dot
    let inner = Rect::from_min_max(pt(rect, 0.36, 0.36), pt(rect, 0.64, 0.64));
    painter.rect_filled(
        inner,
        CornerRadius::same(1),
        Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 150),
    );
}

fn paint_tool_frame(painter: &egui::Painter, rect: Rect, color: Color32) {
    let stroke = tool_stroke(rect, color);
    let lo = 0.16;
    let hi = 0.84;
    let seg = 0.20;
    painter.line_segment([pt(rect, lo, lo), pt(rect, lo + seg, lo)], stroke);
    painter.line_segment([pt(rect, lo, lo), pt(rect, lo, lo + seg)], stroke);
    painter.line_segment([pt(rect, hi, lo), pt(rect, hi - seg, lo)], stroke);
    painter.line_segment([pt(rect, hi, lo), pt(rect, hi, lo + seg)], stroke);
    painter.line_segment([pt(rect, hi, hi), pt(rect, hi - seg, hi)], stroke);
    painter.line_segment([pt(rect, hi, hi), pt(rect, hi, hi - seg)], stroke);
    painter.line_segment([pt(rect, lo, hi), pt(rect, lo + seg, hi)], stroke);
    painter.line_segment([pt(rect, lo, hi), pt(rect, lo, hi - seg)], stroke);
    painter.circle_stroke(rect.center(), rect.width().min(rect.height()) * 0.16, stroke);
}

fn paint_tool_icon(painter: &egui::Painter, rect: Rect, tool: SchematicStudioTool, color: Color32) {
    match tool {
        SchematicStudioTool::Inspect => theme::paint_cursor_select(painter, rect, color),
        SchematicStudioTool::Insert => paint_tool_insert(painter, rect, color),
        SchematicStudioTool::Delete => theme::paint_close_x(painter, rect, color),
        SchematicStudioTool::Pick => paint_tool_pick(painter, rect, color),
        SchematicStudioTool::BoxFill => paint_tool_box_fill(painter, rect, color),
        SchematicStudioTool::Extrude => theme::paint_extrude(painter, rect, color),
        SchematicStudioTool::SubArea => paint_tool_subarea(painter, rect, color),
    }
}

// ============================================================================
// BlockState Property Schema Helper
// ============================================================================

fn infer_fallback_property_kind(key: &str, current_val: &str) -> PropertyKind {
    if matches!(current_val, "true" | "false")
        || matches!(
            key,
            "hanging"
                | "lit"
                | "open"
                | "waterlogged"
                | "powered"
                | "occupied"
                | "persistent"
                | "snowy"
                | "in_wall"
                | "attached"
                | "locked"
                | "north"
                | "south"
                | "east"
                | "west"
                | "up"
                | "down"
        )
    {
        return PropertyKind::Bool;
    }
    match key {
        "facing" => PropertyKind::Enum(
            ["north", "east", "south", "west"]
                .into_iter()
                .map(str::to_string)
                .collect(),
        ),
        "axis" => PropertyKind::Enum(["x", "y", "z"].into_iter().map(str::to_string).collect()),
        "half" => PropertyKind::Enum(
            ["bottom", "top"]
                .into_iter()
                .map(str::to_string)
                .collect(),
        ),
        "type" => PropertyKind::Enum(
            ["bottom", "top", "double"]
                .into_iter()
                .map(str::to_string)
                .collect(),
        ),
        "hinge" => PropertyKind::Enum(["left", "right"].into_iter().map(str::to_string).collect()),
        "shape" => PropertyKind::Enum(
            [
                "straight",
                "inner_left",
                "inner_right",
                "outer_left",
                "outer_right",
            ]
            .into_iter()
            .map(str::to_string)
            .collect(),
        ),
        _ => {
            if let Ok(v) = current_val.parse::<i32>() {
                PropertyKind::Int {
                    min: 0.min(v),
                    max: v.max(15),
                }
            } else {
                PropertyKind::Enum(vec![current_val.to_string()])
            }
        }
    }
}

fn collect_editable_properties(
    block_catalog: &studio_world::BlockCatalog,
    block_state: &str,
) -> (String, Vec<(PropertySchema, String)>) {
    let (base_id, parsed_props) = parse_block_state_parts(block_state);
    let existing_map: BTreeMap<&str, &str> = parsed_props.iter().copied().collect();
    let mut out: Vec<(PropertySchema, String)> = Vec::new();
    let mut seen: Vec<String> = Vec::new();

    if let Some(entry) = block_catalog.get(base_id) {
        for schema in &entry.properties {
            let current = existing_map
                .get(schema.name.as_str())
                .map(|s| (*s).to_string())
                .or_else(|| entry.default_state.props.get(&schema.name).cloned())
                .unwrap_or_else(|| schema.kind.default_value());
            seen.push(schema.name.clone());
            out.push((schema.clone(), current));
        }
    }

    for (k, v) in parsed_props {
        if !seen.iter().any(|s| s == k) {
            let kind = infer_fallback_property_kind(k, v);
            out.push((
                PropertySchema {
                    name: k.to_string(),
                    kind,
                },
                v.to_string(),
            ));
        }
    }

    (base_id.to_string(), out)
}

fn face_normal_name(normal: IVec3) -> &'static str {
    if normal == IVec3::NEG_Z {
        "North"
    } else if normal == IVec3::Z {
        "South"
    } else if normal == IVec3::X {
        "East"
    } else if normal == IVec3::NEG_X {
        "West"
    } else if normal == IVec3::Y {
        "Top"
    } else if normal == IVec3::NEG_Y {
        "Bottom"
    } else {
        "Face"
    }
}

fn short_block_code(block_state: &str) -> String {
    let base = block_state.split('[').next().unwrap_or(block_state).trim();
    base.strip_prefix("minecraft:").unwrap_or(base).to_string()
}

// ============================================================================
// Main Dock Panel Entry Point
// ============================================================================

/// Renders the dedicated isolated **`StudioTab::SchematicStudio`** Blueprint & Voxel Editor tab.
pub fn draw_schematic_studio_panel(state: &mut StudioState, ui: &mut Ui) {
    state.schematic_studio.is_visible_this_frame = true;
    let active_idx = resolve_active_schematic_index(state);

    let tab_rect = ui.available_rect_before_wrap();
    let total_w = tab_rect.width().max(320.0);
    let total_h = tab_rect.height().max(260.0);

    // Background fill for the entire tab body
    ui.painter()
        .rect_filled(tab_rect, CornerRadius::ZERO, theme::BG_VOID);

    ui.spacing_mut().item_spacing = Vec2::ZERO;

    // ------------------------------------------------------------------------
    // 1. Top Header Strip
    // ------------------------------------------------------------------------
    let header_resp = draw_header_strip(state, ui, active_idx, total_w);
    let header_h = header_resp.rect.height();
    let footer_h = 38.0f32;
    let body_h = (total_h - header_h - footer_h).max(160.0);

    // Refresh active_idx in case "+ New Blank" or selector changed it
    let active_idx = resolve_active_schematic_index(state);

    // ------------------------------------------------------------------------
    // 2. Main 3-Column Body (explicit Layout::top_down inside each column)
    // ------------------------------------------------------------------------
    let rail_w = 42.0f32;
    let wants_right = state.schematic_studio.materials_open
        || state.schematic_studio.selected_voxel.is_some()
        || state.schematic_studio.normalized_subarea().is_some();
    let show_right = wants_right && total_w >= rail_w + 260.0 + 180.0;
    let right_w = if show_right {
        (total_w - rail_w - 260.0).min(255.0)
    } else {
        0.0
    };
    let canvas_w = (total_w - rail_w - right_w).max(260.0);

    ui.allocate_ui_with_layout(
        Vec2::new(total_w, body_h),
        Layout::left_to_right(Align::Min),
        |ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;

            // Left Compact Tool Rail (42px)
            ui.allocate_ui_with_layout(
                Vec2::new(rail_w, body_h),
                Layout::top_down(Align::Center),
                |ui| {
                    ui.set_clip_rect(ui.max_rect());
                    draw_left_tool_rail(state, ui, active_idx);
                },
            );

            // Center Interactive GPU 3D Canvas (remaining width, min 260px)
            ui.allocate_ui_with_layout(
                Vec2::new(canvas_w, body_h),
                Layout::top_down(Align::LEFT),
                |ui| {
                    ui.set_clip_rect(ui.max_rect());
                    draw_center_gpu_canvas(state, ui, active_idx, Vec2::new(canvas_w, body_h));
                },
            );

            // Right Collapsible Side Panel (255px)
            if show_right {
                ui.allocate_ui_with_layout(
                    Vec2::new(right_w, body_h),
                    Layout::top_down(Align::LEFT),
                    |ui| {
                        ui.set_clip_rect(ui.max_rect());
                        draw_right_side_panel(state, ui, active_idx, right_w, body_h);
                    },
                );
            }
        },
    );

    // ------------------------------------------------------------------------
    // 3. Bottom Y-Layer Scrubber Bar
    // ------------------------------------------------------------------------
    let active_idx = resolve_active_schematic_index(state);
    draw_bottom_layer_scrubber(state, ui, active_idx, total_w, footer_h);

    // ------------------------------------------------------------------------
    // 4. Floating "All Layers" Floor Overview Modal & Quick Block Picker
    // ------------------------------------------------------------------------
    if state.schematic_studio.all_layers_modal_open {
        draw_all_layers_modal(state, ui.ctx(), active_idx);
    }
    if state.schematic_studio.block_picker_open {
        draw_quick_block_picker_window(state, ui.ctx());
    }
}

// ============================================================================
// Section 1: Top Header Strip
// ============================================================================

fn draw_header_strip(
    state: &mut StudioState,
    ui: &mut Ui,
    active_idx: Option<usize>,
    total_w: f32,
) -> egui::Response {
    let resp = Frame::new()
        .fill(theme::BG_PANEL)
        .stroke(Stroke::new(1.0, theme::BORDER_SUBTLE))
        .inner_margin(Margin::symmetric(8, 5))
        .show(ui, |ui| {
            ui.set_width((total_w - 16.0).max(200.0));
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(5.0, 4.0);

                // Blueprint icon + Schematic selector dropdown
                let (icon_r, _) = ui.allocate_exact_size(Vec2::splat(15.0), Sense::hover());
                theme::paint_schematic(ui.painter(), icon_r, theme::CYAN);

                let selected_label = active_idx
                    .and_then(|i| state.schematics.items.get(i))
                    .map(|s| s.name.clone())
                    .unwrap_or_else(|| "(No Schematic)".to_string());

                let mut switch_to: Option<usize> = None;
                egui::ComboBox::from_id_salt("schematic_studio_selector")
                    .width(156.0)
                    .selected_text(RichText::new(selected_label).size(11.5).strong())
                    .show_ui(ui, |ui| {
                        for (idx, item) in state.schematics.items.iter().enumerate() {
                            let is_sel = active_idx == Some(idx);
                            let row_txt = format!(
                                "{} ({}×{}×{})",
                                item.name, item.size[0], item.size[1], item.size[2]
                            );
                            if ui.selectable_label(is_sel, row_txt).clicked() {
                                switch_to = Some(idx);
                            }
                        }
                    });
                if let Some(next_idx) = switch_to {
                    switch_active_schematic(state, next_idx);
                }

                // + New Blank button
                if theme::styled_button(ui, "+ New Blank", ButtonRole::Secondary)
                    .on_hover_text("Create an isolated empty 16×16×16 schematic without editing the live world")
                    .clicked()
                {
                    create_blank_schematic(state);
                }

                // Live stats badge: `42 blk · 516 tris · 7×6×3`
                if let Some(schem) = active_idx.and_then(|i| state.schematics.items.get(i)) {
                    let blocks = schem.block_count();
                    state.schematic_studio.stats_blocks = blocks;
                    let tris = state.schematic_studio.stats_triangles;
                    let [sx, sy, sz] = schem.size;
                    let stats_text = format!("{blocks} blk · {tris} tris · {sx}×{sy}×{sz}");
                    theme::status_pill(ui, &stats_text, PillTone::Info);
                }

                ui.separator();

                // Isolated Undo / Redo buttons
                let can_undo = active_idx.is_some() && state.schematic_studio.undo_history.can_undo();
                let undo_tip = state
                    .schematic_studio
                    .undo_history
                    .undo_label()
                    .map(|l| format!("Undo: {l} (Ctrl+Z)"))
                    .unwrap_or_else(|| "Nothing to undo".to_string());
                if ui
                    .add_enabled(
                        can_undo,
                        egui::Button::new(RichText::new("Undo").size(11.0))
                            .fill(theme::BG_ELEVATED)
                            .stroke(Stroke::new(1.0, theme::BORDER_SUBTLE))
                            .corner_radius(CornerRadius::same(theme::CHIP_RADIUS_U8)),
                    )
                    .on_hover_text(undo_tip)
                    .clicked()
                    && let Some(idx) = active_idx
                    && let Some(schem) = state.schematics.items.get_mut(idx)
                    && let Some(label) = state.schematic_studio.apply_undo(schem)
                {
                    state.schematic_preview.needs_render = true;
                    state.status_message = format!("Schematic Studio Undo: {label}");
                }

                let can_redo = active_idx.is_some() && state.schematic_studio.undo_history.can_redo();
                let redo_tip = state
                    .schematic_studio
                    .undo_history
                    .redo_label()
                    .map(|l| format!("Redo: {l} (Ctrl+Y)"))
                    .unwrap_or_else(|| "Nothing to redo".to_string());
                if ui
                    .add_enabled(
                        can_redo,
                        egui::Button::new(RichText::new("Redo").size(11.0))
                            .fill(theme::BG_ELEVATED)
                            .stroke(Stroke::new(1.0, theme::BORDER_SUBTLE))
                            .corner_radius(CornerRadius::same(theme::CHIP_RADIUS_U8)),
                    )
                    .on_hover_text(redo_tip)
                    .clicked()
                    && let Some(idx) = active_idx
                    && let Some(schem) = state.schematics.items.get_mut(idx)
                    && let Some(label) = state.schematic_studio.apply_redo(schem)
                {
                    state.schematic_preview.needs_render = true;
                    state.status_message = format!("Schematic Studio Redo: {label}");
                }

                ui.separator();

                // Whole-schematic transform tools: Rot 90°, Flip X, Flip Z, Trim
                let has_schem = active_idx.is_some();
                if ui
                    .add_enabled(
                        has_schem,
                        egui::Button::new(RichText::new("Rot 90°").size(11.0))
                            .fill(theme::BG_ELEVATED)
                            .stroke(Stroke::new(1.0, theme::BORDER_SUBTLE))
                            .corner_radius(CornerRadius::same(theme::CHIP_RADIUS_U8)),
                    )
                    .on_hover_text("Rotate entire schematic 90° clockwise around Y")
                    .clicked()
                    && let Some(idx) = active_idx
                    && let Some(schem) = state.schematics.items.get_mut(idx)
                {
                    state.schematic_studio.apply_rotate_cw(schem);
                    state.schematic_preview.needs_render = true;
                    state.status_message = format!("Rotated '{}' 90° CW", schem.name);
                }

                if ui
                    .add_enabled(
                        has_schem,
                        egui::Button::new(RichText::new("Flip X").size(11.0))
                            .fill(theme::BG_ELEVATED)
                            .stroke(Stroke::new(1.0, theme::BORDER_SUBTLE))
                            .corner_radius(CornerRadius::same(theme::CHIP_RADIUS_U8)),
                    )
                    .on_hover_text("Mirror entire schematic along X axis")
                    .clicked()
                    && let Some(idx) = active_idx
                    && let Some(schem) = state.schematics.items.get_mut(idx)
                {
                    state.schematic_studio.apply_flip(schem, true, false);
                    state.schematic_preview.needs_render = true;
                    state.status_message = format!("Flipped '{}' across X", schem.name);
                }

                if ui
                    .add_enabled(
                        has_schem,
                        egui::Button::new(RichText::new("Flip Z").size(11.0))
                            .fill(theme::BG_ELEVATED)
                            .stroke(Stroke::new(1.0, theme::BORDER_SUBTLE))
                            .corner_radius(CornerRadius::same(theme::CHIP_RADIUS_U8)),
                    )
                    .on_hover_text("Mirror entire schematic along Z axis")
                    .clicked()
                    && let Some(idx) = active_idx
                    && let Some(schem) = state.schematics.items.get_mut(idx)
                {
                    state.schematic_studio.apply_flip(schem, false, true);
                    state.schematic_preview.needs_render = true;
                    state.status_message = format!("Flipped '{}' across Z", schem.name);
                }

                if ui
                    .add_enabled(
                        has_schem,
                        egui::Button::new(RichText::new("Trim").size(11.0))
                            .fill(theme::BG_ELEVATED)
                            .stroke(Stroke::new(1.0, theme::BORDER_SUBTLE))
                            .corner_radius(CornerRadius::same(theme::CHIP_RADIUS_U8)),
                    )
                    .on_hover_text("Trim empty air borders to tight voxel bounds")
                    .clicked()
                    && let Some(idx) = active_idx
                    && let Some(schem) = state.schematics.items.get_mut(idx)
                {
                    state.schematic_studio.apply_trim(schem);
                    state.schematic_preview.needs_render = true;
                    state.status_message = format!(
                        "Trimmed '{}' to {}×{}×{}",
                        schem.name, schem.size[0], schem.size[1], schem.size[2]
                    );
                }

                ui.separator();

                // Persistence & World handoff: Save Global, Save Project, Paste in World
                if ui
                    .add_enabled(
                        has_schem,
                        egui::Button::new(RichText::new("Save Global").size(11.0))
                            .fill(theme::BG_ELEVATED)
                            .stroke(Stroke::new(1.0, theme::BORDER_SUBTLE))
                            .corner_radius(CornerRadius::same(theme::CHIP_RADIUS_U8)),
                    )
                    .on_hover_text("Save schematic to the shared global library on disk")
                    .clicked()
                    && let Some(idx) = active_idx
                {
                    state.schematics.set_scope(idx, SchematicScope::Global);
                    state
                        .pending_commands
                        .push(StudioCommand::SaveSchematicToDisk {
                            schematic_index: idx,
                            to_project: false,
                        });
                    if let Some(s) = state.schematics.items.get(idx) {
                        state.status_message = format!("Saving '{}' to Global library...", s.name);
                    }
                }

                if ui
                    .add_enabled(
                        has_schem,
                        egui::Button::new(RichText::new("Save Project").size(11.0))
                            .fill(theme::BG_ELEVATED)
                            .stroke(Stroke::new(1.0, theme::BORDER_SUBTLE))
                            .corner_radius(CornerRadius::same(theme::CHIP_RADIUS_U8)),
                    )
                    .on_hover_text("Save schematic inside the active world project")
                    .clicked()
                    && let Some(idx) = active_idx
                {
                    state.schematics.set_scope(idx, SchematicScope::Project);
                    state
                        .pending_commands
                        .push(StudioCommand::SaveSchematicToDisk {
                            schematic_index: idx,
                            to_project: true,
                        });
                    if let Some(s) = state.schematics.items.get(idx) {
                        state.status_message = format!("Saving '{}' to Project library...", s.name);
                    }
                }

                if ui
                    .add_enabled(
                        has_schem,
                        egui::Button::new(
                            RichText::new("Paste in World")
                                .size(11.0)
                                .strong()
                                .color(Color32::WHITE),
                        )
                        .fill(theme::ACCENT_GREEN_SOLID_BG)
                        .stroke(Stroke::new(1.0, theme::ACCENT_GREEN_BRIGHT))
                        .corner_radius(CornerRadius::same(theme::CHIP_RADIUS_U8)),
                    )
                    .on_hover_text(
                        "Switch to Schematic Paste tool and focus the 3D World Viewport to stamp",
                    )
                    .clicked()
                    && let Some(idx) = active_idx
                {
                    state.schematics.selected = Some(idx);
                    state.voxel.enabled = true;
                    state.voxel.tool = VoxelEditTool::SchematicPaste;
                    state.pending_focus_tab = Some(StudioTab::Viewport(PRIMARY_VIEWPORT_ID));
                    if let Some(s) = state.schematics.items.get(idx) {
                        state.status_message = format!(
                            "Paste in World: '{}' — click in 3D Viewport to stamp (R rotates 90°)",
                            s.name
                        );
                    }
                }

                // Materials drawer toggle
                let mat_open = state.schematic_studio.materials_open;
                let mat_btn = egui::Button::new(
                    RichText::new("Materials")
                        .size(11.0)
                        .color(if mat_open {
                            Color32::WHITE
                        } else {
                            theme::TEXT_SECONDARY
                        }),
                )
                .fill(if mat_open {
                    theme::ACCENT_BLUE
                } else {
                    theme::BG_ELEVATED
                })
                .stroke(Stroke::new(
                    1.0,
                    if mat_open {
                        Color32::from_rgb(112, 156, 220)
                    } else {
                        theme::BORDER_SUBTLE
                    },
                ))
                .corner_radius(CornerRadius::same(theme::CHIP_RADIUS_U8));
                if ui
                    .add(mat_btn)
                    .on_hover_text("Toggle the Materials & Inspector side drawer")
                    .clicked()
                {
                    state.schematic_studio.materials_open = !mat_open;
                }
            });
        });
    resp.response
}

// ============================================================================
// Section 2A: Left Compact Tool Rail (42px)
// ============================================================================

fn draw_left_tool_rail(state: &mut StudioState, ui: &mut Ui, active_idx: Option<usize>) {
    let rail_rect = ui.max_rect();
    ui.painter()
        .rect_filled(rail_rect, CornerRadius::ZERO, theme::BG_PANEL);
    ui.painter().line_segment(
        [
            Pos2::new(rail_rect.right() - 0.5, rail_rect.top()),
            Pos2::new(rail_rect.right() - 0.5, rail_rect.bottom()),
        ],
        Stroke::new(1.0, theme::BORDER_SUBTLE),
    );

    ui.add_space(6.0);
    ui.spacing_mut().item_spacing.y = 4.0;

    // 7 Direct Editing Tool Buttons
    for tool in SchematicStudioTool::ALL {
        let active = state.schematic_studio.tool == tool;
        let resp = theme::icon_button(ui, 30.0, active, true, tool.tooltip(), |p, r, col| {
            let icon_col = if active {
                Color32::WHITE
            } else if tool == SchematicStudioTool::Delete {
                Color32::from_rgb(220, 118, 118)
            } else {
                col
            };
            paint_tool_icon(p, r, tool, icon_col);
        });
        if resp.clicked() {
            state.schematic_studio.tool = tool;
            if tool != SchematicStudioTool::BoxFill {
                state.schematic_studio.box_start = None;
            }
            state.schematic_studio.needs_render = true;
        }
    }

    ui.add_space(2.0);
    let sep_rect = ui.allocate_space(Vec2::new(26.0, 2.0)).1;
    ui.painter().line_segment(
        [
            Pos2::new(sep_rect.left(), sep_rect.center().y),
            Pos2::new(sep_rect.right(), sep_rect.center().y),
        ],
        Stroke::new(1.0, theme::BORDER_STRONG),
    );
    ui.add_space(2.0);

    // MX & MZ Symmetry Toggles
    for (label, flag_ref, tip) in [
        (
            "MX",
            &mut state.schematic_studio.mirror_x,
            "Toggle Mirror X Symmetry across schematic center",
        ),
        (
            "MZ",
            &mut state.schematic_studio.mirror_z,
            "Toggle Mirror Z Symmetry across schematic center",
        ),
    ] {
        let active = *flag_ref;
        let btn = egui::Button::new(
            RichText::new(label)
                .size(10.0)
                .strong()
                .color(if active {
                    Color32::WHITE
                } else {
                    theme::TEXT_SECONDARY
                }),
        )
        .min_size(Vec2::new(30.0, 22.0))
        .fill(if active {
            theme::ACCENT_BLUE
        } else {
            theme::BG_ELEVATED
        })
        .stroke(Stroke::new(
            1.0,
            if active {
                Color32::from_rgb(112, 156, 220)
            } else {
                theme::BORDER_SUBTLE
            },
        ))
        .corner_radius(CornerRadius::same(theme::CHIP_RADIUS_U8));
        if ui.add(btn).on_hover_text(tip).clicked() {
            *flag_ref = !*flag_ref;
            state.schematic_studio.needs_render = true;
        }
    }

    ui.add_space(2.0);

    // Active Brush Block Icon Button (click opens quick block picker popover)
    let brush_block = state.schematic_studio.active_block.clone();
    let (brush_rect, brush_resp) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::click());
    if ui.is_rect_visible(brush_rect) {
        let p = ui.painter();
        let border = if state.schematic_studio.block_picker_open || brush_resp.hovered() {
            theme::ACCENT_BLUE
        } else {
            theme::BORDER_STRONG
        };
        p.rect(
            brush_rect,
            CornerRadius::same(theme::CHIP_RADIUS_U8),
            theme::BG_SURFACE,
            Stroke::new(1.0, border),
            StrokeKind::Inside,
        );
        draw_block_icon(p, brush_rect.shrink(4.0), &brush_block, &state.block_icons);
    }
    if brush_resp
        .on_hover_text(format!(
            "Active Brush: {}\nClick to pick block or open Blocks Workbench",
            block_display_name(&brush_block)
        ))
        .clicked()
    {
        state.schematic_studio.block_picker_open = !state.schematic_studio.block_picker_open;
    }

    // Frame All (F) Button
    if theme::icon_button(
        ui,
        30.0,
        false,
        active_idx.is_some(),
        "Frame All (F) — Re-center camera on entire schematic",
        paint_tool_frame,
    )
    .clicked()
        && let Some(idx) = active_idx
        && let Some(schem) = state.schematics.items.get(idx)
    {
        let schem_clone = schem.clone();
        state.schematic_studio.frame_schematic(&schem_clone);
    }
}

// ============================================================================
// Section 2B: Center Interactive GPU 3D Canvas
// ============================================================================

fn draw_center_gpu_canvas(
    state: &mut StudioState,
    ui: &mut Ui,
    active_idx: Option<usize>,
    canvas_size: Vec2,
) {
    let (canvas_rect, canvas_resp) =
        ui.allocate_exact_size(canvas_size, Sense::click_and_drag());

    // Update desired GPU stage pixel size (clamped 64..=1920, 64..=1200)
    let ppp = ui.ctx().pixels_per_point().max(1.0);
    let desired_w = ((canvas_rect.width() * ppp).round() as u32).clamp(64, 1920);
    let desired_h = ((canvas_rect.height() * ppp).round() as u32).clamp(64, 1200);
    if state.schematic_studio.viewport_px != [desired_w, desired_h] {
        state.schematic_studio.viewport_px = [desired_w, desired_h];
        state.schematic_studio.needs_render = true;
    }

    // Paint GPU stage texture (or clean matte studio grid fallback in headless tests)
    if ui.is_rect_visible(canvas_rect) {
        let p = ui.painter().with_clip_rect(canvas_rect);
        if let Some(tex_id) = state.schematic_studio.texture_id {
            p.image(
                tex_id,
                canvas_rect,
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                Color32::WHITE,
            );
        } else {
            paint_headless_stage_fallback(&p, canvas_rect, active_idx.and_then(|i| state.schematics.items.get(i)));
        }
    }

    // Interactive camera & voxel picking only when an active schematic exists
    let (alt_down, shift_down, pointer_pos, primary_down, middle_down, secondary_down, drag_delta, scroll_y) =
        ui.input(|i| {
            (
                i.modifiers.alt,
                i.modifiers.shift,
                i.pointer.hover_pos().or_else(|| i.pointer.interact_pos()),
                i.pointer.button_down(PointerButton::Primary),
                i.pointer.button_down(PointerButton::Middle),
                i.pointer.button_down(PointerButton::Secondary),
                i.pointer.delta(),
                i.smooth_scroll_delta.y,
            )
        });

    // Camera Orbit (MMB or Alt+LMB), Pan (RMB or Shift+MMB), Zoom (Scroll)
    let orbiting = canvas_resp.dragged()
        && ((middle_down && !shift_down) || (alt_down && primary_down));
    let panning = canvas_resp.dragged() && (secondary_down || (middle_down && shift_down));

    if orbiting && drag_delta.length_sq() > 0.0 {
        state.schematic_studio.yaw -= drag_delta.x * 0.008;
        state.schematic_studio.pitch =
            (state.schematic_studio.pitch + drag_delta.y * 0.008).clamp(-1.48, 1.48);
        state.schematic_studio.needs_render = true;
        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
    } else if panning && drag_delta.length_sq() > 0.0 {
        let (right, up, _) = state.schematic_studio.camera_basis();
        let scale = (state.schematic_studio.distance * 0.0024).max(0.01);
        state.schematic_studio.target -= right * (drag_delta.x * scale);
        state.schematic_studio.target += up * (drag_delta.y * scale);
        state.schematic_studio.needs_render = true;
        ui.ctx().set_cursor_icon(CursorIcon::Move);
    }

    if canvas_resp.hovered() && scroll_y.abs() > 0.01 {
        let notches = (scroll_y / 40.0).clamp(-4.0, 4.0);
        let factor = 0.85_f32.powf(notches);
        state.schematic_studio.distance =
            (state.schematic_studio.distance * factor).clamp(1.0, 400.0);
        state.schematic_studio.needs_render = true;
    }

    // Keyboard shortcuts while canvas is hovered (and no text field focused)
    if canvas_resp.hovered() && !ui.ctx().egui_wants_keyboard_input() {
        handle_studio_shortcuts(state, ui, active_idx);
    }

    // Hover DDA voxel raycast + floor plane picking
    if let Some(idx) = active_idx {
        let prev_hover_voxel = state.schematic_studio.hovered.as_ref().map(|h| (h.voxel, h.normal));
        let prev_floor = state.schematic_studio.hovered_floor;

        if canvas_resp.hovered()
            && !orbiting
            && !panning
            && let Some(ptr) = pointer_pos
            && canvas_rect.contains(ptr)
        {
            let (origin, dir) = state.schematic_studio.screen_to_world_ray(canvas_rect, ptr);
            let filter = state
                .schematic_studio
                .layer_mode
                .to_filter(state.schematic_studio.active_layer);
            let hit = state
                .schematics
                .items
                .get(idx)
                .and_then(|s| raycast_schematic_voxels(s, origin, dir, 512.0, filter));

            let floor_plane_y = match state.schematic_studio.layer_mode {
                BlueprintLayerMode::Single => state.schematic_studio.active_layer as f32,
                BlueprintLayerMode::All | BlueprintLayerMode::UpTo => 0.0,
            };
            let floor_hit = if hit.is_none() {
                raycast_floor_plane(origin, dir, floor_plane_y, 512.0)
            } else {
                None
            };

            state.schematic_studio.hovered = hit;
            state.schematic_studio.hovered_floor = floor_hit;
        } else if !canvas_resp.hovered() {
            state.schematic_studio.hovered = None;
            state.schematic_studio.hovered_floor = None;
        }

        let next_hover_voxel = state.schematic_studio.hovered.as_ref().map(|h| (h.voxel, h.normal));
        if prev_hover_voxel != next_hover_voxel || prev_floor != state.schematic_studio.hovered_floor
        {
            state.schematic_studio.needs_render = true;
        }

        // Direct LMB tool click (without Alt)
        if canvas_resp.clicked_by(PointerButton::Primary) && !alt_down {
            let hit_clone = state.schematic_studio.hovered.clone();
            let floor_clone = state.schematic_studio.hovered_floor;
            let tool = state.schematic_studio.tool;

            if let Some(schem) = state.schematics.items.get_mut(idx) {
                let mut mutated = false;
                let status = match tool {
                    SchematicStudioTool::Inspect => {
                        if let Some(h) = hit_clone {
                            state.schematic_studio.selected_voxel = Some(h.voxel);
                            state.schematic_studio.needs_render = true;
                            Some(format!(
                                "Inspecting {} at ({}, {}, {})",
                                block_display_name(&h.block_state),
                                h.voxel[0],
                                h.voxel[1],
                                h.voxel[2]
                            ))
                        } else {
                            state.schematic_studio.selected_voxel = None;
                            state.schematic_studio.needs_render = true;
                            None
                        }
                    }
                    SchematicStudioTool::Insert => {
                        let target = hit_clone.map(|h| h.adjacent).or(floor_clone);
                        if let Some(pos) = target {
                            let msg = state.schematic_studio.apply_insert(schem, pos);
                            mutated = msg.is_some();
                            msg
                        } else {
                            None
                        }
                    }
                    SchematicStudioTool::Delete => {
                        if let Some(h) = hit_clone {
                            let msg = state.schematic_studio.apply_delete(schem, h.voxel);
                            mutated = msg.is_some();
                            msg
                        } else {
                            None
                        }
                    }
                    SchematicStudioTool::Pick => {
                        if let Some(h) = hit_clone {
                            state.schematic_studio.apply_pick(schem, h.voxel)
                        } else {
                            None
                        }
                    }
                    SchematicStudioTool::BoxFill => {
                        let target = hit_clone.map(|h| h.adjacent).or(floor_clone);
                        if let Some(pos) = target {
                            let prev_rev = state.schematic_studio.revision;
                            let msg = state.schematic_studio.apply_box_fill_click(schem, pos);
                            mutated = state.schematic_studio.revision != prev_rev;
                            msg
                        } else {
                            None
                        }
                    }
                    SchematicStudioTool::Extrude => {
                        if let Some(h) = hit_clone {
                            let msg = state.schematic_studio.apply_extrude(schem, &h);
                            mutated = msg.is_some();
                            msg
                        } else {
                            None
                        }
                    }
                    SchematicStudioTool::SubArea => {
                        hit_clone.map(|h| state.schematic_studio.apply_subarea_click(h.voxel))
                    }
                };

                if mutated {
                    state.schematic_preview.needs_render = true;
                }
                if let Some(msg) = status {
                    state.status_message = msg;
                }
            }
        }
    }

    // ------------------------------------------------------------------------
    // Floating Canvas Overlays: Top-Left Hover Telemetry & Top-Right Mode Pills
    // ------------------------------------------------------------------------
    if ui.is_rect_visible(canvas_rect) {
        draw_canvas_hud_overlays(state, ui, canvas_rect);
    }
}

fn paint_headless_stage_fallback(
    p: &egui::Painter,
    rect: Rect,
    schem: Option<&Schematic>,
) {
    p.rect_filled(rect, CornerRadius::ZERO, Color32::from_rgb(22, 24, 30));
    let step = 28.0f32;
    let grid_col = Color32::from_rgba_unmultiplied(64, 72, 86, 55);
    let mut x = rect.left();
    while x < rect.right() {
        p.line_segment(
            [Pos2::new(x, rect.top()), Pos2::new(x, rect.bottom())],
            Stroke::new(1.0, grid_col),
        );
        x += step;
    }
    let mut y = rect.top();
    while y < rect.bottom() {
        p.line_segment(
            [Pos2::new(rect.left(), y), Pos2::new(rect.right(), y)],
            Stroke::new(1.0, grid_col),
        );
        y += step;
    }
    let label = match schem {
        Some(s) => format!(
            "Schematic Studio 3D Stage — {} ({}×{}×{}, {} blocks)",
            s.name,
            s.size[0],
            s.size[1],
            s.size[2],
            s.block_count()
        ),
        None => "Schematic Studio — Create or select a schematic to begin".to_string(),
    };
    p.text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(12.0),
        theme::TEXT_MUTED,
    );
}

fn handle_studio_shortcuts(state: &mut StudioState, ui: &Ui, active_idx: Option<usize>) {
    let (v, b, x, i_k, g, e, m, f, esc, lbracket, rbracket, undo_key, redo_key) = ui.input(|i| {
        let no_mod = !i.modifiers.ctrl && !i.modifiers.command && !i.modifiers.alt;
        let cmd = i.modifiers.ctrl || i.modifiers.command;
        (
            no_mod && i.key_pressed(Key::V),
            no_mod && i.key_pressed(Key::B),
            no_mod && i.key_pressed(Key::X),
            no_mod && i.key_pressed(Key::I),
            no_mod && i.key_pressed(Key::G),
            no_mod && i.key_pressed(Key::E),
            no_mod && i.key_pressed(Key::M),
            no_mod && i.key_pressed(Key::F),
            i.key_pressed(Key::Escape),
            no_mod && i.key_pressed(Key::OpenBracket),
            no_mod && i.key_pressed(Key::CloseBracket),
            cmd && !i.modifiers.shift && i.key_pressed(Key::Z),
            cmd && (i.key_pressed(Key::Y) || (i.modifiers.shift && i.key_pressed(Key::Z))),
        )
    });

    if v {
        state.schematic_studio.tool = SchematicStudioTool::Inspect;
        state.schematic_studio.needs_render = true;
    } else if b {
        state.schematic_studio.tool = SchematicStudioTool::Insert;
        state.schematic_studio.needs_render = true;
    } else if x {
        state.schematic_studio.tool = SchematicStudioTool::Delete;
        state.schematic_studio.needs_render = true;
    } else if i_k {
        state.schematic_studio.tool = SchematicStudioTool::Pick;
        state.schematic_studio.needs_render = true;
    } else if g {
        state.schematic_studio.tool = SchematicStudioTool::BoxFill;
        state.schematic_studio.needs_render = true;
    } else if e {
        state.schematic_studio.tool = SchematicStudioTool::Extrude;
        state.schematic_studio.needs_render = true;
    } else if m {
        state.schematic_studio.tool = SchematicStudioTool::SubArea;
        state.schematic_studio.needs_render = true;
    } else if f
        && let Some(idx) = active_idx
        && let Some(schem) = state.schematics.items.get(idx)
    {
        let s = schem.clone();
        state.schematic_studio.frame_schematic(&s);
    } else if esc {
        state.schematic_studio.box_start = None;
        state.schematic_studio.all_layers_modal_open = false;
        state.schematic_studio.block_picker_open = false;
        state.schematic_studio.highlighted_material = None;
        state.schematic_studio.needs_render = true;
    }

    if let Some(idx) = active_idx {
        let max_y = state
            .schematics
            .items
            .get(idx)
            .map(|s| s.size[1].saturating_sub(1))
            .unwrap_or(0);
        if lbracket && state.schematic_studio.active_layer > 0 {
            state.schematic_studio.active_layer -= 1;
            if state.schematic_studio.layer_mode == BlueprintLayerMode::All {
                state.schematic_studio.layer_mode = BlueprintLayerMode::UpTo;
            }
            state.schematic_studio.needs_render = true;
        } else if rbracket && state.schematic_studio.active_layer < max_y {
            state.schematic_studio.active_layer += 1;
            if state.schematic_studio.layer_mode == BlueprintLayerMode::All {
                state.schematic_studio.layer_mode = BlueprintLayerMode::UpTo;
            }
            state.schematic_studio.needs_render = true;
        }

        if undo_key
            && let Some(schem) = state.schematics.items.get_mut(idx)
            && let Some(label) = state.schematic_studio.apply_undo(schem)
        {
            state.schematic_preview.needs_render = true;
            state.status_message = format!("Schematic Studio Undo: {label}");
        } else if redo_key
            && let Some(schem) = state.schematics.items.get_mut(idx)
            && let Some(label) = state.schematic_studio.apply_redo(schem)
        {
            state.schematic_preview.needs_render = true;
            state.status_message = format!("Schematic Studio Redo: {label}");
        }
    }
}

fn draw_canvas_hud_overlays(state: &mut StudioState, ui: &mut Ui, canvas_rect: Rect) {
    let p = ui.painter().with_clip_rect(canvas_rect);

    // Top-Left Live Hover Telemetry Pill
    let telemetry = if let Some(hit) = &state.schematic_studio.hovered {
        Some((
            format!(
                "{} · {}, {}, {} · {}",
                short_block_code(&hit.block_state),
                hit.voxel[0],
                hit.voxel[1],
                hit.voxel[2],
                face_normal_name(hit.normal)
            ),
            theme::CYAN,
        ))
    } else if let Some(floor) = state.schematic_studio.hovered_floor
        && matches!(
            state.schematic_studio.tool,
            SchematicStudioTool::Insert | SchematicStudioTool::BoxFill
        )
    {
        Some((
            format!("Floor Grid · {}, {}, {}", floor.x, floor.y, floor.z),
            theme::ACCENT_GREEN_BRIGHT,
        ))
    } else {
        None
    };

    if let Some((text, accent)) = telemetry {
        let galley = p.layout_no_wrap(text, FontId::monospace(10.5), theme::TEXT_PRIMARY);
        let pill_size = galley.size() + Vec2::new(20.0, 9.0);
        let pill_rect = Rect::from_min_size(
            Pos2::new(canvas_rect.left() + 8.0, canvas_rect.top() + 8.0),
            pill_size,
        );
        p.rect(
            pill_rect,
            CornerRadius::same(theme::CHIP_RADIUS_U8),
            Color32::from_rgba_unmultiplied(20, 22, 28, 226),
            Stroke::new(1.0, accent.gamma_multiply(0.65)),
            StrokeKind::Inside,
        );
        p.circle_filled(
            Pos2::new(pill_rect.left() + 8.0, pill_rect.center().y),
            3.0,
            accent,
        );
        p.galley(
            Pos2::new(pill_rect.left() + 14.0, pill_rect.center().y - galley.size().y * 0.5),
            galley,
            theme::TEXT_PRIMARY,
        );
    }

    // Bottom-Left compact navigation hint
    if canvas_rect.width() >= 340.0 {
        let hint = format!(
            "{} ({})  ·  MMB/Alt+LMB Orbit  ·  RMB Pan  ·  Scroll Zoom",
            state.schematic_studio.tool.label(),
            state.schematic_studio.tool.shortcut()
        );
        let galley = p.layout_no_wrap(hint, FontId::proportional(9.5), theme::TEXT_MUTED);
        let bg_rect = Rect::from_min_size(
            Pos2::new(
                canvas_rect.left() + 8.0,
                canvas_rect.bottom() - galley.size().y - 12.0,
            ),
            galley.size() + Vec2::new(10.0, 6.0),
        );
        p.rect_filled(
            bg_rect,
            CornerRadius::same(theme::CHIP_RADIUS_U8),
            Color32::from_rgba_unmultiplied(18, 20, 24, 196),
        );
        p.galley(
            bg_rect.min + Vec2::new(5.0, 3.0),
            galley,
            theme::TEXT_MUTED,
        );
    }

    // Top-Right Active Pills (Highlight [×], Mirror X/Z, Sub-Area W×H×D, Box Start)
    let mut cursor_x = canvas_rect.right() - 8.0;
    let pill_y = canvas_rect.top() + 8.0;

    // 1. Highlight pill with interactive [×] clear button
    if let Some(mat) = state.schematic_studio.highlighted_material.clone() {
        let label = format!("Highlight: {}  ×", short_block_code(&mat));
        let galley = p.layout_no_wrap(label, FontId::proportional(10.5), Color32::WHITE);
        let sz = galley.size() + Vec2::new(14.0, 8.0);
        let rect = Rect::from_min_size(Pos2::new(cursor_x - sz.x, pill_y), sz);
        let resp = ui.interact(
            rect,
            ui.scope_id().with("studio_clear_highlight_pill"),
            Sense::click(),
        );
        let bg = if resp.hovered() {
            Color32::from_rgba_unmultiplied(34, 88, 104, 240)
        } else {
            Color32::from_rgba_unmultiplied(24, 62, 74, 228)
        };
        p.rect(
            rect,
            CornerRadius::same(theme::CHIP_RADIUS_U8),
            bg,
            Stroke::new(1.0, theme::CYAN),
            StrokeKind::Inside,
        );
        p.galley(rect.min + Vec2::new(7.0, 4.0), galley, Color32::WHITE);
        if resp
            .on_hover_text("Click to clear 3D material highlight")
            .clicked()
        {
            state.schematic_studio.highlighted_material = None;
            state.schematic_studio.needs_render = true;
        }
        cursor_x = rect.left() - 6.0;
    }

    // 2. Sub-Area pill
    if let Some((lo, hi)) = state.schematic_studio.normalized_subarea() {
        let label = format!(
            "Area {}×{}×{}",
            hi[0] - lo[0] + 1,
            hi[1] - lo[1] + 1,
            hi[2] - lo[2] + 1
        );
        let galley = p.layout_no_wrap(label, FontId::monospace(10.0), theme::AMBER);
        let sz = galley.size() + Vec2::new(12.0, 8.0);
        let rect = Rect::from_min_size(Pos2::new(cursor_x - sz.x, pill_y), sz);
        p.rect(
            rect,
            CornerRadius::same(theme::CHIP_RADIUS_U8),
            Color32::from_rgba_unmultiplied(54, 42, 18, 226),
            Stroke::new(1.0, theme::AMBER),
            StrokeKind::Inside,
        );
        p.galley(rect.min + Vec2::new(6.0, 4.0), galley, theme::AMBER);
        cursor_x = rect.left() - 6.0;
    }

    // 3. Mirror X/Z pill
    if state.schematic_studio.mirror_x || state.schematic_studio.mirror_z {
        let label = match (state.schematic_studio.mirror_x, state.schematic_studio.mirror_z) {
            (true, true) => "Mirror X/Z",
            (true, false) => "Mirror X",
            (false, true) => "Mirror Z",
            (false, false) => "",
        };
        let galley = p.layout_no_wrap(
            label.to_string(),
            FontId::proportional(10.0),
            Color32::from_rgb(176, 212, 255),
        );
        let sz = galley.size() + Vec2::new(12.0, 8.0);
        let rect = Rect::from_min_size(Pos2::new(cursor_x - sz.x, pill_y), sz);
        p.rect(
            rect,
            CornerRadius::same(theme::CHIP_RADIUS_U8),
            Color32::from_rgba_unmultiplied(32, 52, 82, 228),
            Stroke::new(1.0, theme::ACCENT_BLUE),
            StrokeKind::Inside,
        );
        p.galley(
            rect.min + Vec2::new(6.0, 4.0),
            galley,
            Color32::from_rgb(176, 212, 255),
        );
        cursor_x = rect.left() - 6.0;
    }

    // 4. Box Fill anchor pill
    if let Some(bs) = state.schematic_studio.box_start {
        let label = format!("Box ({}, {}, {})", bs.x, bs.y, bs.z);
        let galley = p.layout_no_wrap(
            label,
            FontId::monospace(10.0),
            theme::RANGE_BRACKET_ORANGE,
        );
        let sz = galley.size() + Vec2::new(12.0, 8.0);
        let rect = Rect::from_min_size(Pos2::new(cursor_x - sz.x, pill_y), sz);
        p.rect(
            rect,
            CornerRadius::same(theme::CHIP_RADIUS_U8),
            Color32::from_rgba_unmultiplied(56, 34, 16, 226),
            Stroke::new(1.0, theme::RANGE_BRACKET_ORANGE),
            StrokeKind::Inside,
        );
        p.galley(
            rect.min + Vec2::new(6.0, 4.0),
            galley,
            theme::RANGE_BRACKET_ORANGE,
        );
    }
}

// ============================================================================
// Section 2C: Right Collapsible Side Panel (Block Inspector, Sub-Area, Materials)
// ============================================================================

fn draw_right_side_panel(
    state: &mut StudioState,
    ui: &mut Ui,
    active_idx: Option<usize>,
    panel_w: f32,
    panel_h: f32,
) {
    let panel_rect = ui.max_rect();
    ui.painter()
        .rect_filled(panel_rect, CornerRadius::ZERO, theme::BG_PANEL);
    ui.painter().line_segment(
        [
            Pos2::new(panel_rect.left() + 0.5, panel_rect.top()),
            Pos2::new(panel_rect.left() + 0.5, panel_rect.bottom()),
        ],
        Stroke::new(1.0, theme::BORDER_SUBTLE),
    );

    let inner_w = (panel_w - 14.0).max(140.0);
    Frame::new()
        .inner_margin(Margin::symmetric(7, 7))
        .show(ui, |ui| {
            ui.set_width(inner_w);
            ui.set_max_height((panel_h - 14.0).max(100.0));
            ScrollArea::vertical()
                .id_salt("schematic_studio_right_panel_scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.set_width(inner_w);
                    ui.spacing_mut().item_spacing.y = 7.0;

                    let Some(idx) = active_idx else {
                        theme::empty_state_card(
                            ui,
                            "No Active Schematic",
                            "Select a schematic from the header or create a new blank 16×16×16 blueprint.",
                            None,
                        );
                        return;
                    };

                    // A. Block Inspector Card (when a voxel is selected & exists)
                    if let Some(sel) = state.schematic_studio.selected_voxel
                        && let Some(block_state) = state
                            .schematics
                            .items
                            .get(idx)
                            .and_then(|s| s.voxel_at(sel[0], sel[1], sel[2]))
                            .map(str::to_string)
                    {
                        draw_block_inspector_card(state, ui, idx, sel, &block_state, inner_w);
                    }

                    // B. Sub-Area (`Area W×H×D`) Card
                    if let Some((lo, hi)) = state.schematic_studio.normalized_subarea() {
                        draw_subarea_card(state, ui, idx, lo, hi, inner_w);
                    }

                    // C. Materials Drawer
                    if state.schematic_studio.materials_open {
                        draw_materials_drawer(state, ui, idx, inner_w);
                    }
                });
        });
}

fn draw_block_inspector_card(
    state: &mut StudioState,
    ui: &mut Ui,
    schem_idx: usize,
    pos: [u32; 3],
    block_state: &str,
    card_w: f32,
) {
    let (base_id, props) = collect_editable_properties(&state.block_catalog, block_state);
    let orient_hint = props.iter().find_map(|(schema, val)| match schema.name.as_str() {
        "facing" => Some(format!("Facing: {}", val.to_ascii_uppercase())),
        "axis" => Some(format!("Axis: {}", val.to_ascii_uppercase())),
        "half" => Some(format!("Half: {val}")),
        _ => None,
    });

    theme::card_frame().show(ui, |ui| {
        ui.set_width((card_w - 18.0).max(120.0));
        ui.spacing_mut().item_spacing.y = 5.0;

        // Card header: icon + display name + (x, y, z) badge
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let (icon_r, _) = ui.allocate_exact_size(Vec2::splat(26.0), Sense::hover());
            draw_block_icon(ui.painter(), icon_r, block_state, &state.block_icons);

            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.add(
                    egui::Label::new(
                        RichText::new(block_display_name(&base_id))
                            .strong()
                            .size(11.5)
                            .color(theme::TEXT_PRIMARY),
                    )
                    .truncate(),
                );
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(4.0, 2.0);
                    theme::status_pill(
                        ui,
                        &format!("{}, {}, {}", pos[0], pos[1], pos[2]),
                        PillTone::Neutral,
                    );
                    if let Some(hint) = &orient_hint {
                        theme::status_pill(ui, hint, PillTone::Info);
                    }
                });
            });
        });

        // Editable BlockState Properties
        let mut pending_prop_change: Option<(String, String)> = None;
        if !props.is_empty() {
            ui.separator();
            for (schema, current_val) in &props {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(4.0, 3.0);
                    ui.label(
                        RichText::new(&schema.name)
                            .monospace()
                            .size(10.0)
                            .color(theme::TEXT_SECONDARY),
                    );
                    match &schema.kind {
                        PropertyKind::Bool => {
                            let is_true = current_val == "true";
                            let pill = egui::Button::new(
                                RichText::new(if is_true { "true" } else { "false" })
                                    .monospace()
                                    .size(10.0)
                                    .color(if is_true {
                                        Color32::WHITE
                                    } else {
                                        theme::TEXT_SECONDARY
                                    }),
                            )
                            .fill(if is_true {
                                theme::ACCENT_BLUE
                            } else {
                                theme::BG_ELEVATED
                            })
                            .stroke(Stroke::new(1.0, theme::BORDER_SUBTLE))
                            .corner_radius(CornerRadius::same(theme::CHIP_RADIUS_U8));
                            if ui.add(pill).clicked() {
                                pending_prop_change = Some((
                                    schema.name.clone(),
                                    if is_true { "false" } else { "true" }.to_string(),
                                ));
                            }
                        }
                        PropertyKind::Enum(values) => {
                            if values.len() <= 4 {
                                for val in values {
                                    let active = val == current_val;
                                    let btn = egui::Button::new(
                                        RichText::new(val).size(9.5).color(if active {
                                            Color32::WHITE
                                        } else {
                                            theme::TEXT_SECONDARY
                                        }),
                                    )
                                    .fill(if active {
                                        theme::ACCENT_BLUE
                                    } else {
                                        theme::BG_ELEVATED
                                    })
                                    .stroke(Stroke::new(1.0, theme::BORDER_SUBTLE))
                                    .corner_radius(CornerRadius::same(theme::CHIP_RADIUS_U8));
                                    if ui.add(btn).clicked() && !active {
                                        pending_prop_change =
                                            Some((schema.name.clone(), val.clone()));
                                    }
                                }
                            } else {
                                // Compact cycling pill for enums with 5+ values
                                let btn = egui::Button::new(
                                    RichText::new(format!("{current_val} ▸"))
                                        .size(10.0)
                                        .color(theme::TEXT_PRIMARY),
                                )
                                .fill(theme::BG_ELEVATED)
                                .stroke(Stroke::new(1.0, theme::BORDER_SUBTLE))
                                .corner_radius(CornerRadius::same(theme::CHIP_RADIUS_U8));
                                if ui
                                    .add(btn)
                                    .on_hover_text("Click to cycle to next valid state value")
                                    .clicked()
                                {
                                    let cur_idx = values
                                        .iter()
                                        .position(|v| v == current_val)
                                        .unwrap_or(0);
                                    let next_val = &values[(cur_idx + 1) % values.len()];
                                    pending_prop_change =
                                        Some((schema.name.clone(), next_val.clone()));
                                }
                            }
                        }
                        PropertyKind::Int { min, max } => {
                            let cur = current_val.parse::<i32>().unwrap_or(*min);
                            if ui
                                .add_enabled(cur > *min, egui::Button::new("-").small())
                                .clicked()
                            {
                                pending_prop_change =
                                    Some((schema.name.clone(), (cur - 1).to_string()));
                            }
                            ui.label(
                                RichText::new(format!("{cur}"))
                                    .monospace()
                                    .size(10.5)
                                    .color(theme::TEXT_PRIMARY),
                            );
                            if ui
                                .add_enabled(cur < *max, egui::Button::new("+").small())
                                .clicked()
                            {
                                pending_prop_change =
                                    Some((schema.name.clone(), (cur + 1).to_string()));
                            }
                        }
                    }
                });
            }
        }

        if let Some((key, val)) = pending_prop_change
            && let Some(schem) = state.schematics.items.get_mut(schem_idx)
            && state
                .schematic_studio
                .apply_set_voxel_property(schem, pos, &key, &val)
        {
            state.schematic_preview.needs_render = true;
            state.status_message = format!("Updated block property {key}={val}");
        }

        // Action row: Highlight All, Pick Brush, Delete
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
            let is_hl = state
                .schematic_studio
                .highlighted_material
                .as_deref()
                .is_some_and(|h| base_block_hash(h) == base_block_hash(&base_id));
            let hl_btn = egui::Button::new(
                RichText::new("Highlight All").size(10.0).color(if is_hl {
                    Color32::WHITE
                } else {
                    theme::TEXT_PRIMARY
                }),
            )
            .fill(if is_hl {
                Color32::from_rgb(30, 118, 134)
            } else {
                theme::BG_ELEVATED
            })
            .stroke(Stroke::new(
                1.0,
                if is_hl {
                    theme::CYAN
                } else {
                    theme::BORDER_SUBTLE
                },
            ))
            .corner_radius(CornerRadius::same(theme::CHIP_RADIUS_U8));
            if ui.add(hl_btn).clicked() {
                state.schematic_studio.highlighted_material = if is_hl {
                    None
                } else {
                    Some(base_id.clone())
                };
                state.schematic_studio.needs_render = true;
            }

            if ui
                .add(
                    egui::Button::new(RichText::new("Pick Brush").size(10.0))
                        .fill(theme::BG_ELEVATED)
                        .stroke(Stroke::new(1.0, theme::BORDER_SUBTLE))
                        .corner_radius(CornerRadius::same(theme::CHIP_RADIUS_U8)),
                )
                .clicked()
            {
                state.schematic_studio.active_block = block_state.to_string();
                state.status_message = format!("Brush set to {}", block_display_name(block_state));
            }

            if ui
                .add(
                    egui::Button::new(
                        RichText::new("Delete").size(10.0).color(Color32::WHITE),
                    )
                    .fill(theme::DANGER_RED_FILL)
                    .stroke(Stroke::new(1.0, theme::DANGER_RED))
                    .corner_radius(CornerRadius::same(theme::CHIP_RADIUS_U8)),
                )
                .clicked()
                && let Some(schem) = state.schematics.items.get_mut(schem_idx)
                && let Some(msg) = state.schematic_studio.apply_delete(schem, pos)
            {
                state.schematic_preview.needs_render = true;
                state.status_message = msg;
            }
        });
    });
}

fn draw_subarea_card(
    state: &mut StudioState,
    ui: &mut Ui,
    schem_idx: usize,
    lo: [u32; 3],
    hi: [u32; 3],
    card_w: f32,
) {
    let w = hi[0] - lo[0] + 1;
    let h = hi[1] - lo[1] + 1;
    let d = hi[2] - lo[2] + 1;
    let area_mats = state
        .schematics
        .items
        .get(schem_idx)
        .map(|s| s.material_counts(None, Some((lo, hi))))
        .unwrap_or_default();
    let area_blocks: usize = area_mats.iter().map(|(_, c)| *c).sum();

    Frame::new()
        .fill(theme::BG_SURFACE)
        .stroke(Stroke::new(1.0, theme::AMBER.gamma_multiply(0.65)))
        .corner_radius(CornerRadius::same(theme::CORNER_RADIUS_U8))
        .inner_margin(Margin::same(8))
        .show(ui, |ui| {
            ui.set_width((card_w - 18.0).max(120.0));
            ui.spacing_mut().item_spacing.y = 5.0;

            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!("Area {w}×{h}×{d}"))
                        .strong()
                        .size(11.5)
                        .color(theme::AMBER),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    theme::status_pill(ui, &format!("{area_blocks} blk"), PillTone::Warn);
                });
            });

            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);

                // Extract New -> adds subregion as a standalone library schematic
                if theme::styled_button(ui, "Extract New", ButtonRole::Primary)
                    .on_hover_text("Extract this 3D sub-area into a new schematic in your library")
                    .clicked()
                    && let Some(extracted) = state
                        .schematics
                        .items
                        .get(schem_idx)
                        .and_then(|s| state.schematic_studio.extract_subarea_schematic(s))
                {
                    let name = extracted.name.clone();
                    let blk = extracted.block_count();
                    let new_idx = state
                        .schematics
                        .add_or_replace_with_scope(extracted, SchematicScope::Project);
                    switch_active_schematic(state, new_idx);
                    state.status_message =
                        format!("Extracted sub-area '{name}' ({blk} blocks) into library");
                }

                // Replace Material inside Sub-Area
                let replace_target = state
                    .schematic_studio
                    .highlighted_material
                    .clone()
                    .or_else(|| {
                        state.schematic_studio.selected_voxel.and_then(|sel| {
                            state
                                .schematics
                                .items
                                .get(schem_idx)
                                .and_then(|s| s.voxel_at(sel[0], sel[1], sel[2]))
                                .map(str::to_string)
                        })
                    })
                    .or_else(|| area_mats.first().map(|(m, _)| m.clone()));
                let active_brush = state.schematic_studio.active_block.clone();
                if ui
                    .add_enabled(
                        replace_target.is_some(),
                        egui::Button::new(RichText::new("Replace Material").size(10.5))
                            .fill(theme::BG_ELEVATED)
                            .stroke(Stroke::new(1.0, theme::BORDER_SUBTLE))
                            .corner_radius(CornerRadius::same(theme::CHIP_RADIUS_U8)),
                    )
                    .on_hover_text(format!(
                        "Replace highlighted/selected material inside Sub-Area with {}",
                        block_display_name(&active_brush)
                    ))
                    .clicked()
                    && let Some(from_mat) = replace_target
                    && let Some(schem) = state.schematics.items.get_mut(schem_idx)
                {
                    let count = state.schematic_studio.apply_replace_material(
                        schem,
                        &from_mat,
                        &active_brush,
                        Some((lo, hi)),
                    );
                    if count > 0 {
                        state.schematic_preview.needs_render = true;
                        state.status_message = format!(
                            "Replaced {count} blocks in Sub-Area -> {}",
                            block_display_name(&active_brush)
                        );
                    }
                }

                // Clear Area
                if theme::styled_button(ui, "Clear Area", ButtonRole::Danger)
                    .on_hover_text("Erase all blocks inside this 3D sub-area (Undoable)")
                    .clicked()
                    && let Some(schem) = state.schematics.items.get_mut(schem_idx)
                {
                    let removed = state.schematic_studio.apply_clear_subarea(schem);
                    if removed > 0 {
                        state.schematic_preview.needs_render = true;
                        state.status_message = format!("Cleared {removed} blocks in Sub-Area");
                    }
                }

                // Clear Box
                if theme::styled_button(ui, "Clear Box", ButtonRole::Secondary)
                    .on_hover_text("Dismiss the Sub-Area selection box without editing blocks")
                    .clicked()
                {
                    state.schematic_studio.subarea_a = None;
                    state.schematic_studio.subarea_b = None;
                    state.schematic_studio.needs_render = true;
                }
            });
        });
}

fn draw_materials_drawer(
    state: &mut StudioState,
    ui: &mut Ui,
    schem_idx: usize,
    drawer_w: f32,
) {
    let scope = state.schematic_studio.materials_scope;
    let active_layer = state.schematic_studio.active_layer;
    let subarea = state.schematic_studio.normalized_subarea();

    let (raw_materials, missing_subarea) = match state.schematics.items.get(schem_idx) {
        Some(schem) => match scope {
            MaterialsScope::WholeBuild => (schem.material_counts(None, None), false),
            MaterialsScope::ThisLayer => {
                let y = active_layer.min(schem.size[1].saturating_sub(1));
                (schem.material_counts(Some(y), None), false)
            }
            MaterialsScope::SelectedArea => match subarea {
                Some(bounds) => (schem.material_counts(None, Some(bounds)), false),
                None => (Vec::new(), true),
            },
        },
        None => (Vec::new(), false),
    };

    // Aggregate material counts by base block ID (e.g. combine all facing/shape variants of
    // `minecraft:oak_stairs` into one clean material entry matching 3D Highlight & Replace).
    let mut grouped: std::collections::BTreeMap<String, usize> = std::collections::BTreeMap::new();
    for (block_state, count) in raw_materials {
        let base = block_state
            .split('[')
            .next()
            .unwrap_or(&block_state)
            .to_owned();
        *grouped.entry(base).or_insert(0) += count;
    }
    let mut materials: Vec<(String, usize)> = grouped.into_iter().collect();
    materials.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));

    let total_types = materials.len();
    let total_blocks: usize = materials.iter().map(|(_, c)| *c).sum();

    theme::card_frame().show(ui, |ui| {
        ui.set_width((drawer_w - 18.0).max(120.0));
        ui.spacing_mut().item_spacing.y = 5.0;

        // Drawer header + summary
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Materials")
                    .strong()
                    .size(11.5)
                    .color(theme::TEXT_PRIMARY),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(
                    RichText::new(format!("{total_types} types · {total_blocks} blocks"))
                        .size(9.5)
                        .color(theme::TEXT_MUTED),
                );
            });
        });

        // Scope selector pills: Whole Build | This Layer | Selected Area
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(3.0, 3.0);
            for s in MaterialsScope::ALL {
                let active = state.schematic_studio.materials_scope == s;
                let btn = egui::Button::new(
                    RichText::new(s.label()).size(9.5).color(if active {
                        Color32::WHITE
                    } else {
                        theme::TEXT_SECONDARY
                    }),
                )
                .fill(if active {
                    theme::ACCENT_BLUE
                } else {
                    theme::BG_ELEVATED
                })
                .stroke(Stroke::new(1.0, theme::BORDER_SUBTLE))
                .corner_radius(CornerRadius::same(theme::CHIP_RADIUS_U8));
                if ui.add(btn).clicked() {
                    state.schematic_studio.materials_scope = s;
                }
            }
        });

        // Search filter
        theme::search_filter_bar(
            ui,
            &mut state.schematic_studio.materials_search,
            "Filter materials...",
        );

        if missing_subarea {
            ui.small(
                RichText::new("Use the Sub-Area tool (M) to select a 3D box first.")
                    .color(theme::TEXT_MUTED),
            );
            return;
        }

        let q = state
            .schematic_studio
            .materials_search
            .trim()
            .to_ascii_lowercase();
        let filtered: Vec<(String, usize)> = materials
            .into_iter()
            .filter(|(m, _)| {
                q.is_empty()
                    || m.to_ascii_lowercase().contains(&q)
                    || block_display_name(m).to_ascii_lowercase().contains(&q)
            })
            .collect();

        if filtered.is_empty() {
            ui.small(
                RichText::new("No materials in this scope.")
                    .color(theme::TEXT_MUTED),
            );
            return;
        }

        let mut toggle_highlight: Option<String> = None;
        let mut replace_mat: Option<String> = None;
        let active_brush = state.schematic_studio.active_block.clone();

        for (block_state, count) in &filtered {
            let is_hl = state
                .schematic_studio
                .highlighted_material
                .as_deref()
                .is_some_and(|h| base_block_hash(h) == base_block_hash(block_state));

            Frame::new()
                .fill(if is_hl {
                    Color32::from_rgba_unmultiplied(24, 56, 66, 210)
                } else {
                    theme::BG_PANEL
                })
                .stroke(Stroke::new(
                    1.0,
                    if is_hl {
                        theme::CYAN
                    } else {
                        theme::BORDER_SUBTLE
                    },
                ))
                .corner_radius(CornerRadius::same(theme::CHIP_RADIUS_U8))
                .inner_margin(Margin::symmetric(5, 4))
                .show(ui, |ui| {
                    ui.set_width((drawer_w - 30.0).max(110.0));
                    ui.spacing_mut().item_spacing.y = 3.0;

                    // Row 1: Block icon + display name + exact count & 64-stack readout
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 5.0;
                        let (icon_r, _) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::hover());
                        draw_block_icon(ui.painter(), icon_r, block_state, &state.block_icons);
                        ui.add(
                            egui::Label::new(
                                RichText::new(block_display_name(block_state))
                                    .size(10.5)
                                    .color(theme::TEXT_PRIMARY),
                            )
                            .truncate(),
                        )
                        .on_hover_text(block_state);
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let stack_txt = if *count >= 64 {
                                format!("{count} ({})", format_minecraft_stacks(*count))
                            } else {
                                format_minecraft_stacks(*count)
                            };
                            ui.label(
                                RichText::new(stack_txt)
                                    .monospace()
                                    .size(9.5)
                                    .color(theme::TEXT_SECONDARY),
                            );
                        });
                    });

                    // Row 2: Highlight toggle + Replace button
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        let hl_btn = egui::Button::new(
                            RichText::new(if is_hl { "Highlighted" } else { "Highlight" })
                                .size(9.5)
                                .color(if is_hl {
                                    Color32::WHITE
                                } else {
                                    theme::CYAN
                                }),
                        )
                        .fill(if is_hl {
                            Color32::from_rgb(30, 118, 134)
                        } else {
                            theme::BG_ELEVATED
                        })
                        .stroke(Stroke::new(
                            1.0,
                            if is_hl {
                                theme::CYAN
                            } else {
                                theme::BORDER_SUBTLE
                            },
                        ))
                        .corner_radius(CornerRadius::same(theme::CHIP_RADIUS_U8));
                        if ui
                            .add(hl_btn)
                            .on_hover_text("Isolate and glow all matching blocks in 3D")
                            .clicked()
                        {
                            toggle_highlight = Some(block_state.clone());
                        }

                        if ui
                            .add(
                                egui::Button::new(RichText::new("Replace").size(9.5))
                                    .fill(theme::BG_ELEVATED)
                                    .stroke(Stroke::new(1.0, theme::BORDER_SUBTLE))
                                    .corner_radius(CornerRadius::same(theme::CHIP_RADIUS_U8)),
                            )
                            .on_hover_text(format!(
                                "Replace all {} in {} with active brush ({})",
                                block_display_name(block_state),
                                scope.label(),
                                block_display_name(&active_brush)
                            ))
                            .clicked()
                        {
                            replace_mat = Some(block_state.clone());
                        }
                    });
                });
        }

        if let Some(mat) = toggle_highlight {
            let currently_same = state
                .schematic_studio
                .highlighted_material
                .as_deref()
                .is_some_and(|h| base_block_hash(h) == base_block_hash(&mat));
            state.schematic_studio.highlighted_material = if currently_same {
                None
            } else {
                Some(mat)
            };
            state.schematic_studio.needs_render = true;
        }

        if let Some(from_mat) = replace_mat
            && let Some(schem) = state.schematics.items.get_mut(schem_idx)
        {
            let box_filter = match scope {
                MaterialsScope::WholeBuild => None,
                MaterialsScope::ThisLayer => {
                    let y = active_layer.min(schem.size[1].saturating_sub(1));
                    Some((
                        [0, y, 0],
                        [
                            schem.size[0].saturating_sub(1),
                            y,
                            schem.size[2].saturating_sub(1),
                        ],
                    ))
                }
                MaterialsScope::SelectedArea => subarea,
            };
            let count = state.schematic_studio.apply_replace_material(
                schem,
                &from_mat,
                &active_brush,
                box_filter,
            );
            if count > 0 {
                state.schematic_preview.needs_render = true;
                state.status_message = format!(
                    "Replaced {count} × {} -> {}",
                    block_display_name(&from_mat),
                    block_display_name(&active_brush)
                );
            }
        }
    });
}

// ============================================================================
// Section 3: Bottom Y-Layer Scrubber Bar
// ============================================================================

fn draw_bottom_layer_scrubber(
    state: &mut StudioState,
    ui: &mut Ui,
    active_idx: Option<usize>,
    total_w: f32,
    footer_h: f32,
) {
    let (total_layers, layer_counts) = active_idx
        .and_then(|i| state.schematics.items.get(i))
        .map(|s| (s.size[1].max(1), s.layer_counts()))
        .unwrap_or_else(|| (1, vec![0]));

    state.schematic_studio.active_layer =
        state.schematic_studio.active_layer.min(total_layers - 1);
    let active_y = state.schematic_studio.active_layer;
    let active_layer_blocks = layer_counts.get(active_y as usize).copied().unwrap_or(0);

    Frame::new()
        .fill(theme::BG_PANEL)
        .stroke(Stroke::new(1.0, theme::BORDER_SUBTLE))
        .inner_margin(Margin::symmetric(8, 5))
        .show(ui, |ui| {
            ui.set_width((total_w - 16.0).max(200.0));
            ui.set_min_height((footer_h - 10.0).max(24.0));
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;

                // Mode pills: All | Up To | Single
                for mode in BlueprintLayerMode::ALL {
                    let active = state.schematic_studio.layer_mode == mode;
                    let btn = egui::Button::new(
                        RichText::new(mode.label()).size(10.5).color(if active {
                            Color32::WHITE
                        } else {
                            theme::TEXT_SECONDARY
                        }),
                    )
                    .fill(if active {
                        theme::ACCENT_BLUE
                    } else {
                        theme::BG_ELEVATED
                    })
                    .stroke(Stroke::new(1.0, theme::BORDER_SUBTLE))
                    .corner_radius(CornerRadius::same(theme::CHIP_RADIUS_U8));
                    if ui.add(btn).clicked() {
                        state.schematic_studio.layer_mode = mode;
                        state.schematic_studio.needs_render = true;
                    }
                }

                // Ghost Y-1 toggle (enabled in Single mode)
                let single_mode = state.schematic_studio.layer_mode == BlueprintLayerMode::Single;
                ui.add_enabled_ui(single_mode, |ui| {
                    if ui
                        .checkbox(&mut state.schematic_studio.ghost_below, "Ghost Y-1")
                        .on_hover_text(
                            "Show translucent blueprint ghost of layer Y - 1 underneath the active floor",
                        )
                        .changed()
                    {
                        state.schematic_studio.needs_render = true;
                    }
                });

                ui.separator();

                // Step - button
                if ui
                    .add_enabled(active_y > 0, egui::Button::new("-").min_size(Vec2::new(22.0, 20.0)))
                    .on_hover_text("Step down one layer ([)")
                    .clicked()
                {
                    state.schematic_studio.active_layer = active_y.saturating_sub(1);
                    if state.schematic_studio.layer_mode == BlueprintLayerMode::All {
                        state.schematic_studio.layer_mode = BlueprintLayerMode::UpTo;
                    }
                    state.schematic_studio.needs_render = true;
                }

                // Horizontal slider 1 ..= H (1-indexed display -> 0..H internal)
                let mut display_layer = active_y + 1;
                let slider_w = (ui.available_width() - 255.0).clamp(80.0, 260.0);
                ui.spacing_mut().slider_width = slider_w;
                if ui
                    .add(
                        egui::Slider::new(&mut display_layer, 1..=total_layers)
                            .show_value(false)
                            .clamping(egui::SliderClamping::Always),
                    )
                    .changed()
                {
                    state.schematic_studio.active_layer = display_layer.saturating_sub(1);
                    if state.schematic_studio.layer_mode == BlueprintLayerMode::All {
                        state.schematic_studio.layer_mode = BlueprintLayerMode::UpTo;
                    }
                    state.schematic_studio.needs_render = true;
                }

                // Step + button
                if ui
                    .add_enabled(
                        active_y + 1 < total_layers,
                        egui::Button::new("+").min_size(Vec2::new(22.0, 20.0)),
                    )
                    .on_hover_text("Step up one layer (])")
                    .clicked()
                {
                    state.schematic_studio.active_layer = (active_y + 1).min(total_layers - 1);
                    if state.schematic_studio.layer_mode == BlueprintLayerMode::All {
                        state.schematic_studio.layer_mode = BlueprintLayerMode::UpTo;
                    }
                    state.schematic_studio.needs_render = true;
                }

                // Live readout: Layer 3 / 6 · 8 blk
                ui.label(
                    RichText::new(format!(
                        "Layer {} / {} · {} blk",
                        active_y + 1,
                        total_layers,
                        active_layer_blocks
                    ))
                    .monospace()
                    .size(10.5)
                    .color(theme::TEXT_PRIMARY),
                );

                // Right-aligned "All Layers" modal trigger
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let modal_open = state.schematic_studio.all_layers_modal_open;
                    let btn = egui::Button::new(
                        RichText::new("All Layers")
                            .size(10.5)
                            .strong()
                            .color(if modal_open {
                                Color32::WHITE
                            } else {
                                theme::TEXT_PRIMARY
                            }),
                    )
                    .fill(if modal_open {
                        theme::ACCENT_BLUE
                    } else {
                        theme::BG_ELEVATED
                    })
                    .stroke(Stroke::new(1.0, theme::BORDER_STRONG))
                    .corner_radius(CornerRadius::same(theme::CHIP_RADIUS_U8));
                    if ui
                        .add(btn)
                        .on_hover_text("Open the All Layers floor-by-floor blueprint overview modal")
                        .clicked()
                    {
                        state.schematic_studio.all_layers_modal_open = !modal_open;
                    }
                });
            });
        });
}

// ============================================================================
// Section 4A: Floating "All Layers" Blueprint Modal
// ============================================================================

fn draw_all_layers_modal(state: &mut StudioState, ctx: &egui::Context, active_idx: Option<usize>) {
    let mut open = state.schematic_studio.all_layers_modal_open;
    let Some(schem) = active_idx.and_then(|i| state.schematics.items.get(i)).cloned() else {
        state.schematic_studio.all_layers_modal_open = false;
        return;
    };

    let counts = schem.layer_counts();
    let total_layers = counts.len().max(1);
    let max_count = counts.iter().copied().max().unwrap_or(1).max(1);
    let mut jump_target: Option<(u32, BlueprintLayerMode)> = None;

    egui::Window::new(format!("All Layers — {}", schem.name))
        .id(Id::unique("schematic_studio_all_layers_modal"))
        .open(&mut open)
        .collapsible(false)
        .resizable(true)
        .default_size(Vec2::new(560.0, 400.0))
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        .order(Order::Foreground)
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!(
                        "{} floors · {} total blocks ({}×{}×{})",
                        total_layers,
                        schem.block_count(),
                        schem.size[0],
                        schem.size[1],
                        schem.size[2]
                    ))
                    .size(11.0)
                    .color(theme::TEXT_SECONDARY),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if theme::styled_button(ui, "Show All", ButtonRole::Secondary).clicked() {
                        jump_target = Some((
                            state.schematic_studio.active_layer,
                            BlueprintLayerMode::All,
                        ));
                    }
                });
            });
            ui.add_space(4.0);
            ui.separator();
            ui.add_space(4.0);

            ScrollArea::vertical()
                .id_salt("schematic_studio_all_layers_grid_scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let avail_w = ui.available_width().max(240.0);
                    let cols = ((avail_w / 128.0).floor() as usize).clamp(2, 5);
                    let gap = 6.0f32;
                    let card_w = ((avail_w - gap * (cols.saturating_sub(1) as f32)) / cols as f32)
                        .max(100.0);
                    let card_h = 66.0f32;

                    ui.spacing_mut().item_spacing = Vec2::splat(gap);

                    for chunk_start in (0..total_layers).step_by(cols) {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = gap;
                            for y in chunk_start..(chunk_start + cols).min(total_layers) {
                                let count = counts.get(y).copied().unwrap_or(0);
                                let is_active = state.schematic_studio.active_layer == y as u32;
                                let (card_rect, card_resp) = ui.allocate_exact_size(
                                    Vec2::new(card_w, card_h),
                                    Sense::click(),
                                );

                                let upto_rect = Rect::from_min_size(
                                    Pos2::new(card_rect.right() - 42.0, card_rect.top() + 6.0),
                                    Vec2::new(36.0, 16.0),
                                );
                                let upto_resp = ui.interact(
                                    upto_rect,
                                    ui.scope_id().with(("all_layers_upto", y)),
                                    Sense::click(),
                                );

                                if ui.is_rect_visible(card_rect) {
                                    let p = ui.painter();
                                    let hovered = card_resp.hovered() && !upto_resp.hovered();
                                    let fill = if is_active {
                                        theme::ACCENT_BLUE_FILL
                                    } else if hovered {
                                        theme::BG_HOVER
                                    } else {
                                        theme::BG_SURFACE
                                    };
                                    let stroke = Stroke::new(
                                        1.0,
                                        if is_active {
                                            theme::ACCENT_BLUE
                                        } else if hovered {
                                            theme::BORDER_STRONG
                                        } else {
                                            theme::BORDER_SUBTLE
                                        },
                                    );
                                    p.rect(
                                        card_rect,
                                        CornerRadius::same(theme::CORNER_RADIUS_U8),
                                        fill,
                                        stroke,
                                        StrokeKind::Inside,
                                    );

                                    // Layer title
                                    p.text(
                                        Pos2::new(card_rect.left() + 8.0, card_rect.top() + 14.0),
                                        Align2::LEFT_CENTER,
                                        format!("Layer {}", y + 1),
                                        FontId::proportional(11.5),
                                        if is_active {
                                            Color32::WHITE
                                        } else {
                                            theme::TEXT_PRIMARY
                                        },
                                    );

                                    // Compact "Up To" chip on top-right of card
                                    p.rect(
                                        upto_rect,
                                        CornerRadius::same(theme::CHIP_RADIUS_U8),
                                        if upto_resp.hovered() {
                                            theme::ACCENT_BLUE
                                        } else {
                                            theme::BG_ELEVATED
                                        },
                                        Stroke::new(1.0, theme::BORDER_SUBTLE),
                                        StrokeKind::Inside,
                                    );
                                    p.text(
                                        upto_rect.center(),
                                        Align2::CENTER_CENTER,
                                        "Up To",
                                        FontId::proportional(8.8),
                                        if upto_resp.hovered() {
                                            Color32::WHITE
                                        } else {
                                            theme::TEXT_SECONDARY
                                        },
                                    );

                                    // Block count text
                                    p.text(
                                        Pos2::new(card_rect.left() + 8.0, card_rect.top() + 34.0),
                                        Align2::LEFT_CENTER,
                                        format!("{count} blk"),
                                        FontId::monospace(10.0),
                                        if count > 0 {
                                            theme::TEXT_SECONDARY
                                        } else {
                                            theme::TEXT_MUTED
                                        },
                                    );

                                    // Proportional progress bar
                                    let bar_bg = Rect::from_min_max(
                                        Pos2::new(card_rect.left() + 8.0, card_rect.bottom() - 14.0),
                                        Pos2::new(card_rect.right() - 8.0, card_rect.bottom() - 8.0),
                                    );
                                    p.rect_filled(bar_bg, CornerRadius::same(2), theme::BG_VOID);
                                    let frac = (count as f32 / max_count as f32).clamp(0.0, 1.0);
                                    if frac > 0.0 {
                                        let bar_fill = Rect::from_min_max(
                                            bar_bg.min,
                                            Pos2::new(
                                                bar_bg.left() + bar_bg.width() * frac,
                                                bar_bg.max.y,
                                            ),
                                        );
                                        let bar_col = if is_active {
                                            theme::ACCENT_BLUE
                                        } else {
                                            theme::CYAN
                                        };
                                        p.rect_filled(bar_fill, CornerRadius::same(2), bar_col);
                                    }
                                }

                                if upto_resp
                                    .on_hover_text(format!("View layers 1..={} (Up To)", y + 1))
                                    .clicked()
                                {
                                    jump_target = Some((y as u32, BlueprintLayerMode::UpTo));
                                } else if card_resp
                                    .on_hover_text(format!("Isolate Layer {} (Single)", y + 1))
                                    .clicked()
                                {
                                    jump_target = Some((y as u32, BlueprintLayerMode::Single));
                                }
                            }
                        });
                    }
                });
        });

    if let Some((y, mode)) = jump_target {
        state.schematic_studio.active_layer = y;
        state.schematic_studio.layer_mode = mode;
        state.schematic_studio.needs_render = true;
        open = false;
    }
    state.schematic_studio.all_layers_modal_open = open;
}

// ============================================================================
// Section 4B: Compact Quick Block Brush Picker Popover
// ============================================================================

fn draw_quick_block_picker_window(state: &mut StudioState, ctx: &egui::Context) {
    let mut open = state.schematic_studio.block_picker_open;
    let mut picked: Option<String> = None;
    let mut open_blocks_workbench = false;

    egui::Window::new("Brush Block Picker")
        .id(Id::unique("schematic_studio_block_picker"))
        .open(&mut open)
        .collapsible(false)
        .resizable(true)
        .default_size(Vec2::new(300.0, 320.0))
        .anchor(Align2::LEFT_TOP, Vec2::new(56.0, 92.0))
        .order(Order::Foreground)
        .show(ctx, |ui| {
            theme::search_filter_bar(
                ui,
                &mut state.schematic_studio.block_picker_search,
                "Search blocks...",
            );
            ui.add_space(4.0);

            let matches = state
                .block_catalog
                .search_indices(&state.schematic_studio.block_picker_search, None);

            ScrollArea::vertical()
                .id_salt("schematic_studio_block_picker_scroll")
                .max_height(220.0)
                .auto_shrink([false, false])
                .show_rows(ui, 24.0, matches.len(), |ui, range| {
                    for idx_pos in range {
                        let entry = &state.block_catalog.entries[matches[idx_pos]];
                        let active = state.schematic_studio.active_block == entry.id;
                        ui.horizontal(|ui| {
                            let (icon_r, _) =
                                ui.allocate_exact_size(Vec2::splat(18.0), Sense::hover());
                            draw_block_icon(ui.painter(), icon_r, &entry.id, &state.block_icons);
                            if ui
                                .selectable_label(active, &entry.display_name)
                                .on_hover_text(&entry.id)
                                .clicked()
                            {
                                picked = Some(entry.default_state.to_state_string());
                            }
                        });
                    }
                });

            ui.separator();
            if theme::styled_button(ui, "Open Blocks Workbench", ButtonRole::Secondary).clicked() {
                open_blocks_workbench = true;
            }
        });

    if let Some(block) = picked {
        state.schematic_studio.active_block = block.clone();
        state.status_message = format!("Studio Brush: {}", block_display_name(&block));
        open = false;
    }
    if open_blocks_workbench {
        state.open_workbench(Some(WorkbenchCategory::Blocks), None);
        open = false;
    }
    state.schematic_studio.block_picker_open = open;
}

// ============================================================================
// Thorough Unit & Headless UI Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn run_studio_panel_once(state: &mut StudioState, width: f32, height: f32) {
        let ctx = egui::Context::default();
        theme::apply_theme(&ctx);
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(width, height))),
            ..Default::default()
        };
        let mut out = ctx.run_ui(raw, |ui| {
            egui::CentralPanel::default()
                .frame(Frame::NONE)
                .show(ui, |ui| {
                    draw_schematic_studio_panel(state, ui);
                });
        });
        out.textures_delta.clear();
    }

    fn test_cube_schematic() -> Schematic {
        let mut s = Schematic::empty("Test Tower", [5, 5, 5]);
        s.set_voxel(2, 2, 2, Some("minecraft:stone_bricks"));
        s.set_voxel(2, 0, 2, Some("minecraft:oak_planks"));
        s.set_voxel(
            1,
            1,
            2,
            Some("minecraft:lantern[hanging=false,waterlogged=false]"),
        );
        s.set_voxel(
            3,
            1,
            2,
            Some("minecraft:oak_stairs[facing=north,half=bottom,shape=straight]"),
        );
        s
    }

    #[test]
    fn camera_eye_and_ray_unprojection_hit_known_voxel_center() {
        let mut studio = SchematicStudioState::default();
        let schem = test_cube_schematic();
        // Aim directly at center of voxel [2, 2, 2] = (2.5, 2.5, 2.5) from +Z axis
        studio.target = Vec3::new(2.5, 2.5, 2.5);
        studio.yaw = 0.0;
        studio.pitch = 0.0;
        studio.distance = 10.0;
        studio.fov_deg = 38.0;

        let eye = studio.camera_eye();
        assert!((eye - Vec3::new(2.5, 2.5, 12.5)).length() < 1e-4);

        let rect = Rect::from_min_size(Pos2::new(100.0, 50.0), Vec2::new(800.0, 600.0));
        let (origin, dir) = studio.screen_to_world_ray(rect, rect.center());
        assert!((dir - Vec3::NEG_Z).length() < 1e-4);

        let hit = raycast_schematic_voxels(&schem, origin, dir, 100.0, LayerVisibilityFilter::All)
            .expect("center ray must hit voxel [2, 2, 2]");
        assert_eq!(hit.voxel, [2, 2, 2]);
        assert_eq!(hit.normal, IVec3::Z);
        assert_eq!(hit.adjacent, IVec3::new(2, 2, 3));
        assert_eq!(hit.block_state, "minecraft:stone_bricks");
    }

    #[test]
    fn editing_ops_insert_delete_pick_boxfill_extrude_subarea_props_and_undo_redo() {
        let mut studio = SchematicStudioState::default();
        let mut schem = Schematic::empty("Edit Lab", [4, 4, 4]);
        studio.active_block = "minecraft:cobblestone".to_string();

        // 1. Insert on floor plane with negative coordinate expansion
        let floor_hit = raycast_floor_plane(
            Vec3::new(1.5, 5.0, 1.5),
            Vec3::NEG_Y,
            0.0,
            20.0,
        )
        .expect("floor hit");
        assert_eq!(floor_hit, IVec3::new(1, 0, 1));
        assert!(studio.apply_insert(&mut schem, floor_hit).is_some());
        assert_eq!(schem.voxel_at(1, 0, 1), Some("minecraft:cobblestone"));
        assert!(!studio.dirty_subchunks.is_empty());

        // Insert at negative X -> expands bounds & shifts existing voxel
        assert!(studio.apply_insert(&mut schem, IVec3::new(-1, 0, 1)).is_some());
        assert_eq!(schem.size[0], 5);
        assert_eq!(schem.voxel_at(0, 0, 1), Some("minecraft:cobblestone"));
        assert_eq!(schem.voxel_at(2, 0, 1), Some("minecraft:cobblestone"));

        // 2. Pick brush
        schem.set_voxel(3, 0, 1, Some("minecraft:lantern[hanging=false]"));
        assert!(studio.apply_pick(&schem, [3, 0, 1]).is_some());
        assert_eq!(studio.active_block, "minecraft:lantern[hanging=false]");
        assert_eq!(studio.selected_voxel, Some([3, 0, 1]));

        // 3. Set BlockState property with Undo
        assert!(studio.apply_set_voxel_property(&mut schem, [3, 0, 1], "hanging", "true"));
        assert_eq!(
            schem.voxel_at(3, 0, 1),
            Some("minecraft:lantern[hanging=true]")
        );

        // 4. BoxFill (2 clicks)
        studio.active_block = "minecraft:oak_planks".to_string();
        assert!(studio.apply_box_fill_click(&mut schem, IVec3::new(0, 1, 0)).is_some());
        assert_eq!(studio.box_start, Some(IVec3::new(0, 1, 0)));
        assert!(studio.apply_box_fill_click(&mut schem, IVec3::new(1, 1, 1)).is_some());
        assert_eq!(studio.box_start, None);
        assert_eq!(schem.voxel_at(0, 1, 0), Some("minecraft:oak_planks"));
        assert_eq!(schem.voxel_at(1, 1, 1), Some("minecraft:oak_planks"));

        // 5. Extrude coplanar face (+Y on the 2x2 oak_planks layer)
        let extrude_hit = SchematicRaycastHit {
            voxel: [0, 1, 0],
            normal: IVec3::Y,
            adjacent: IVec3::new(0, 2, 0),
            block_state: "minecraft:oak_planks".to_string(),
            distance: 3.0,
        };
        assert!(studio.apply_extrude(&mut schem, &extrude_hit).is_some());
        assert_eq!(schem.voxel_at(0, 2, 0), Some("minecraft:oak_planks"));
        assert_eq!(schem.voxel_at(1, 2, 1), Some("minecraft:oak_planks"));

        // 6. SubArea select + Extract + Clear
        studio.apply_subarea_click([0, 1, 0]);
        studio.apply_subarea_click([1, 2, 1]);
        assert_eq!(studio.normalized_subarea(), Some(([0, 1, 0], [1, 2, 1])));
        let extracted = studio
            .extract_subarea_schematic(&schem)
            .expect("extract subregion");
        assert_eq!(extracted.size, [2, 2, 2]);
        assert_eq!(extracted.block_count(), 8);

        let cleared = studio.apply_clear_subarea(&mut schem);
        assert_eq!(cleared, 8);
        assert_eq!(schem.voxel_at(0, 2, 0), None);

        // 7. Delete single block
        assert!(studio.apply_delete(&mut schem, [0, 0, 1]).is_some());
        assert_eq!(schem.voxel_at(0, 0, 1), None);

        // 8. Undo / Redo round-trip
        let before_undo_count = schem.block_count();
        assert!(studio.apply_undo(&mut schem).is_some()); // undo Delete
        assert_eq!(schem.voxel_at(0, 0, 1), Some("minecraft:cobblestone"));
        assert!(studio.apply_undo(&mut schem).is_some()); // undo Clear Sub-Area
        assert_eq!(schem.voxel_at(0, 2, 0), Some("minecraft:oak_planks"));
        assert!(studio.apply_redo(&mut schem).is_some()); // redo Clear Sub-Area
        assert_eq!(schem.voxel_at(0, 2, 0), None);
        assert!(studio.apply_redo(&mut schem).is_some()); // redo Delete
        assert_eq!(schem.block_count(), before_undo_count);
    }

    #[test]
    fn overlay_boxes_cover_hover_insert_delete_selected_boxfill_and_subarea() {
        let mut studio = SchematicStudioState::default();
        let schem = test_cube_schematic();
        let hit = SchematicRaycastHit {
            voxel: [2, 2, 2],
            normal: IVec3::Y,
            adjacent: IVec3::new(2, 3, 2),
            block_state: "minecraft:stone_bricks".to_string(),
            distance: 5.0,
        };
        studio.hovered = Some(hit);
        studio.selected_voxel = Some([2, 2, 2]);
        studio.subarea_a = Some([0, 0, 0]);
        studio.subarea_b = Some([2, 2, 2]);

        // Insert mode: SubArea + Selected + Hover + Adjacent emerald ghost
        studio.tool = SchematicStudioTool::Insert;
        let insert_boxes = studio.overlay_boxes(Some(&schem));
        assert_eq!(insert_boxes.len(), 4);
        assert!(insert_boxes.iter().any(|b| b.min.y > 2.9 && b.color[1] > 0.85));

        // Delete mode with Mirror X: SubArea + Selected + 2 crimson boxes (original + mirrored)
        studio.tool = SchematicStudioTool::Delete;
        studio.mirror_x = true;
        // Pick an asymmetric voxel x=1 so mirror x=3 is distinct
        studio.hovered.as_mut().unwrap().voxel = [1, 1, 2];
        let del_boxes = studio.overlay_boxes(Some(&schem));
        let crimson_count = del_boxes
            .iter()
            .filter(|b| b.color[0] > 0.9 && b.color[1] < 0.35)
            .count();
        assert_eq!(crimson_count, 2);

        // BoxFill preview box
        studio.tool = SchematicStudioTool::BoxFill;
        studio.box_start = Some(IVec3::new(0, 0, 0));
        let bf_boxes = studio.overlay_boxes(Some(&schem));
        assert!(bf_boxes.iter().any(|b| b.color[0] > 0.9 && b.color[1] > 0.5 && b.color[2] < 0.25));

        // Highlight material hash
        assert_eq!(studio.highlight_material_hash(), 0);
        studio.highlighted_material = Some("minecraft:stone_bricks".to_string());
        assert_eq!(
            studio.highlight_material_hash(),
            base_block_hash("stone_bricks")
        );
    }

    #[test]
    fn dirty_subchunks_marks_adjacent_boundary_chunks() {
        let mut studio = SchematicStudioState::default();
        studio.mark_voxel_dirty([16, 15, 0]);
        assert!(studio.dirty_subchunks.contains(&[1, 0, 0]));
        assert!(studio.dirty_subchunks.contains(&[0, 0, 0])); // lx == 0, cx > 0 -> cx - 1
        assert!(studio.dirty_subchunks.contains(&[1, 1, 0])); // ly == 15 -> cy + 1
        assert!(!studio.dirty_subchunks.contains(&[1, 0, -1])); // lz == 0, cz == 0 -> no negative chunk

        studio.mark_full_rebuild();
        assert!(studio.dirty_subchunks.is_empty());
        assert!(studio.needs_render);
    }

    #[test]
    fn headless_renders_schematic_studio_all_modes_modal_inspector_and_materials_scopes() {
        let mut state = StudioState::default();
        let idx = state
            .schematics
            .add_or_replace_with_scope(test_cube_schematic(), SchematicScope::Project);
        switch_active_schematic(&mut state, idx);

        state.schematic_studio.selected_voxel = Some([1, 1, 2]);
        state.schematic_studio.subarea_a = Some([0, 0, 0]);
        state.schematic_studio.subarea_b = Some([3, 2, 3]);
        state.schematic_studio.highlighted_material = Some("minecraft:stone_bricks".to_string());
        state.schematic_studio.mirror_x = true;
        state.schematic_studio.hovered = Some(SchematicRaycastHit {
            voxel: [2, 2, 2],
            normal: IVec3::NEG_Z,
            adjacent: IVec3::new(2, 2, 1),
            block_state: "minecraft:stone_bricks".to_string(),
            distance: 6.5,
        });

        for mode in BlueprintLayerMode::ALL {
            state.schematic_studio.layer_mode = mode;
            state.schematic_studio.active_layer = 1;
            for scope in MaterialsScope::ALL {
                state.schematic_studio.materials_scope = scope;
                run_studio_panel_once(&mut state, 1180.0, 740.0);
                assert!(state.schematic_studio.is_visible_this_frame);
            }
        }

        // Floating All Layers modal + Quick Block Picker
        state.schematic_studio.all_layers_modal_open = true;
        state.schematic_studio.block_picker_open = true;
        run_studio_panel_once(&mut state, 1180.0, 740.0);

        // Narrow dock width (graceful side-panel collapse without overflow)
        state.schematic_studio.all_layers_modal_open = false;
        state.schematic_studio.block_picker_open = false;
        run_studio_panel_once(&mut state, 480.0, 460.0);

        // Verify vanilla browser entries & helper
        state.schematic_studio.vanilla_structures.push(VanillaStructureEntry {
            rel_id: "village/plains/houses/plains_medium_house_1".to_string(),
            category: "Village · Plains".to_string(),
            display_name: "Plains Medium House 1".to_string(),
            path: PathBuf::from("data/minecraft/structure/village/plains/houses/plains_medium_house_1.nbt"),
        });
        assert_eq!(state.schematic_studio.vanilla_structures.len(), 1);
    }
}
