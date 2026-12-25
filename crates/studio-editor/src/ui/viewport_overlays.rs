//! Floating Viewport Overlays drawn inside a viewport canvas rect via `egui::Area` + `egui::Painter`:
//! - Blender 4.2 left vertical T-Shelf tool rail (Select/Move/Rotate/Scale, Fast Minecraft Block
//!   Construction including Extrude & Wall/Line, Schematics & Trigger Volumes, First-Person Fly)
//! - Rich contextual Tool Settings flyout adjacent to the active construction tool
//! - Bottom-centered 9-slot building hotbar (steel-blue `ACCENT_BLUE` highlight + quiet block name)
//! - Top-right Blender-style XYZ axis orientation gizmo (per perspective viewport, click to snap, drag to orbit)
//! - Concise contextual top-left status pill (only when actively sculpting, axis-locked, recording, or in FP Fly)
//! - Deterministic isometric cube fallback icon painter

use super::theme;
use super::workspace::Workspace;
use super::{StudioCommand, StudioState, ViewportCameraBinding, ViewportId};
use crate::camera::EditorCamera;
use crate::gizmo::GizmoMode;
use crate::voxel_edit::{BrushShape, DEFAULT_BLOCK_PALETTE, ExtrudeMode, VoxelEditTool};
use egui::{
    Align2, Area, Color32, CornerRadius, FontId, Id, Order, Pos2, Rect, RichText, Sense, Stroke,
    StrokeKind, Vec2,
};
use glam::{IVec3, Vec3};
use std::collections::BTreeMap;
use std::f32::consts::{FRAC_PI_2, PI};
use studio_world::{BlockStateSpec, paint_block_icon};

/// Result reported by viewport overlays so viewport input handlers skip consumed events.
#[derive(Clone, Copy, Debug, Default)]
pub struct OverlayInteraction {
    pub consumed_pointer: bool,
    pub hovered_overlay: bool,
}

/// Cardinal axis view target for the top-right orientation gizmo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AxisView {
    PosX,
    NegX,
    PosY,
    NegY,
    PosZ,
    NegZ,
}

impl AxisView {
    pub const ALL: [Self; 6] = [
        Self::PosX,
        Self::NegX,
        Self::PosY,
        Self::NegY,
        Self::PosZ,
        Self::NegZ,
    ];

    pub fn dir(self) -> Vec3 {
        match self {
            Self::PosX => Vec3::X,
            Self::NegX => Vec3::NEG_X,
            Self::PosY => Vec3::Y,
            Self::NegY => Vec3::NEG_Y,
            Self::PosZ => Vec3::Z,
            Self::NegZ => Vec3::NEG_Z,
        }
    }

    pub fn is_positive(self) -> bool {
        matches!(self, Self::PosX | Self::PosY | Self::PosZ)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::PosX => "X",
            Self::NegX => "-X",
            Self::PosY => "Y",
            Self::NegY => "-Y",
            Self::PosZ => "Z",
            Self::NegZ => "-Z",
        }
    }

    pub fn view_name(self) -> &'static str {
        match self {
            Self::PosX => "Right (+X)",
            Self::NegX => "Left (-X)",
            Self::PosY => "Top (+Y)",
            Self::NegY => "Bottom (-Y)",
            Self::PosZ => "Front (+Z)",
            Self::NegZ => "Back (-Z)",
        }
    }

    pub fn color(self) -> Color32 {
        match self {
            Self::PosX => theme::AXIS_X,
            Self::NegX => Color32::from_rgb(122, 54, 54),
            Self::PosY => theme::AXIS_Y,
            Self::NegY => Color32::from_rgb(56, 108, 46),
            Self::PosZ => theme::AXIS_Z,
            Self::NegZ => Color32::from_rgb(48, 76, 130),
        }
    }
}

/// Computes `(yaw, pitch)` radians for `EditorCamera` looking toward `target` from the given axis.
pub fn axis_snap_yaw_pitch(axis: AxisView) -> (f32, f32) {
    match axis {
        AxisView::PosX => (FRAC_PI_2, 0.0),
        AxisView::NegX => (-FRAC_PI_2, 0.0),
        AxisView::PosY => (0.0, 1.46),
        AxisView::NegY => (0.0, -1.46),
        AxisView::PosZ => (0.0, 0.0),
        AxisView::NegZ => (PI, 0.0),
    }
}

/// Snaps `EditorCamera` so its eye sits along `axis` looking at `camera.target`.
pub fn snap_camera_to_axis(camera: &mut EditorCamera, axis: AxisView) {
    let (yaw, pitch) = axis_snap_yaw_pitch(axis);
    camera.yaw = yaw;
    camera.pitch = pitch;
}

/// Projects all 6 cardinal axes into 2D gizmo offsets sorted back-to-front by camera depth.
pub fn project_axis_endpoints(
    right: Vec3,
    up: Vec3,
    forward: Vec3,
    arm_len: f32,
) -> [(AxisView, Vec2, f32); 6] {
    let mut items = AxisView::ALL.map(|axis| {
        let v = axis.dir();
        let offset = Vec2::new(v.dot(right) * arm_len, -v.dot(up) * arm_len);
        let depth = -v.dot(forward);
        (axis, offset, depth)
    });
    items.sort_by(|a, b| a.2.total_cmp(&b.2));
    items
}

/// Formats a Minecraft block id (`"minecraft:stone_bricks"`) as a readable display name.
pub fn block_display_name(block_id: &str) -> String {
    let bare = block_id.strip_prefix("minecraft:").unwrap_or(block_id);
    let base = bare.split('[').next().unwrap_or(bare);
    base.split('_')
        .filter(|s| !s.is_empty())
        .map(|part| {
            let mut chars = part.chars();
            match chars.next() {
                Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Deterministic base RGB for any Minecraft block id (used by isometric fallback icon painter).
pub fn deterministic_block_rgb(block_id: &str) -> [u8; 3] {
    let bare = block_id.split('[').next().unwrap_or(block_id);
    if let Some(entry) = DEFAULT_BLOCK_PALETTE.iter().find(|e| e.block_id == bare) {
        return entry.swatch_rgb;
    }
    let name = bare.strip_prefix("minecraft:").unwrap_or(bare);
    if name.contains("lava") {
        return [238, 108, 28];
    }
    if name.contains("torch") {
        return [246, 198, 72];
    }
    if name.contains("spruce") {
        return [116, 84, 52];
    }
    if name.contains("birch") {
        return [214, 206, 178];
    }
    if name.contains("oak") {
        return [168, 134, 82];
    }
    if name.contains("stone") || name.contains("cobble") {
        return [128, 130, 134];
    }
    if name.contains("redstone") {
        return [196, 46, 42];
    }
    if name.contains("emerald") {
        return [58, 204, 104];
    }
    let mut h: u32 = 2166136261;
    for b in name.bytes() {
        h ^= b as u32;
        h = h.wrapping_mul(16777619);
    }
    let r = 84 + ((h & 0xFF) as u8 % 128);
    let g = 84 + (((h >> 8) & 0xFF) as u8 % 128);
    let b = 84 + (((h >> 16) & 0xFF) as u8 % 128);
    [r, g, b]
}

fn shade_rgb(rgb: [u8; 3], factor: f32, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(
        ((rgb[0] as f32) * factor).clamp(0.0, 255.0) as u8,
        ((rgb[1] as f32) * factor).clamp(0.0, 255.0) as u8,
        ((rgb[2] as f32) * factor).clamp(0.0, 255.0) as u8,
        alpha,
    )
}

/// Draws a block icon from `block_icons` via `studio_world::paint_block_icon` (real atlas with fallback).
pub fn draw_block_icon(
    painter: &egui::Painter,
    rect: Rect,
    block_id: &str,
    block_icons: &BTreeMap<String, (egui::TextureId, Rect)>,
) {
    let bare = block_id.split('[').next().unwrap_or(block_id);
    let lookup = |id: &str| -> Option<(egui::TextureId, Rect)> {
        let key = id.split('[').next().unwrap_or(id);
        block_icons
            .get(id)
            .or_else(|| block_icons.get(key))
            .copied()
    };
    paint_block_icon(painter, rect, bare, &lookup);
}

/// Draws a crisp shaded isometric cube fallback icon for a Minecraft block ID.
pub fn draw_isometric_block_icon(painter: &egui::Painter, rect: Rect, block_id: &str) {
    let name = block_id.strip_prefix("minecraft:").unwrap_or(block_id);
    let c = rect.center();
    let s = rect.width().min(rect.height()) * 0.43;

    if name == "lantern" || name == "soul_lantern" {
        let glow = if name == "soul_lantern" {
            Color32::from_rgb(92, 232, 240)
        } else {
            Color32::from_rgb(252, 184, 68)
        };
        let iron = Color32::from_rgb(66, 74, 86);
        let body =
            Rect::from_center_size(c + Vec2::new(0.0, s * 0.14), Vec2::new(s * 0.92, s * 1.12));
        let cap =
            Rect::from_center_size(c + Vec2::new(0.0, -s * 0.50), Vec2::new(s * 0.64, s * 0.24));
        painter.rect_filled(body, 2.0, iron);
        painter.rect_filled(body.shrink(s * 0.16), 1.5, glow);
        painter.rect_filled(cap, 1.5, iron);
        painter.circle_stroke(
            c + Vec2::new(0.0, -s * 0.72),
            s * 0.16,
            Stroke::new(1.4, Color32::from_rgb(130, 140, 155)),
        );
        return;
    }

    let rgb = deterministic_block_rgb(block_id);
    let is_glass = name.contains("glass");
    let is_water = name.contains("water");
    let alpha = if is_glass {
        115
    } else if is_water {
        195
    } else {
        255
    };

    let (top_col, left_col, right_col) = if name == "grass_block" {
        (
            Color32::from_rgb(106, 178, 72),
            Color32::from_rgb(132, 94, 64),
            Color32::from_rgb(102, 72, 48),
        )
    } else if name.ends_with("_log") {
        (
            Color32::from_rgb(186, 154, 108),
            shade_rgb(rgb, 0.90, 255),
            shade_rgb(rgb, 0.68, 255),
        )
    } else {
        (
            shade_rgb(rgb, 1.14, alpha),
            shade_rgb(rgb, 0.86, alpha),
            shade_rgb(rgb, 0.65, alpha),
        )
    };

    let dx = s * 0.86;
    let dy = s * 0.46;
    let h = s * 0.96;

    let top_n = Pos2::new(c.x, c.y - h);
    let top_e = Pos2::new(c.x + dx, c.y - h + dy);
    let top_s = Pos2::new(c.x, c.y - h + dy * 2.0);
    let top_w = Pos2::new(c.x - dx, c.y - h + dy);
    let bot_e = Pos2::new(c.x + dx, c.y + dy);
    let bot_s = Pos2::new(c.x, c.y + dy * 2.0);
    let bot_w = Pos2::new(c.x - dx, c.y + dy);

    let outline = if is_glass {
        Stroke::new(1.1, Color32::from_rgba_unmultiplied(215, 240, 252, 220))
    } else {
        Stroke::new(0.85, Color32::from_rgba_unmultiplied(18, 20, 24, 185))
    };

    painter.add(egui::Shape::convex_polygon(
        vec![top_n, top_e, top_s, top_w],
        top_col,
        outline,
    ));
    painter.add(egui::Shape::convex_polygon(
        vec![top_w, top_s, bot_s, bot_w],
        left_col,
        outline,
    ));
    painter.add(egui::Shape::convex_polygon(
        vec![top_s, top_e, bot_e, bot_s],
        right_col,
        outline,
    ));

    if name == "grass_block" {
        let lip = h * 0.28;
        let lw = Pos2::new(top_w.x, top_w.y + lip);
        let ls = Pos2::new(top_s.x, top_s.y + lip);
        let le = Pos2::new(top_e.x, top_e.y + lip);
        painter.add(egui::Shape::convex_polygon(
            vec![top_w, top_s, ls, lw],
            Color32::from_rgb(92, 156, 62),
            Stroke::NONE,
        ));
        painter.add(egui::Shape::convex_polygon(
            vec![top_s, top_e, le, ls],
            Color32::from_rgb(72, 128, 48),
            Stroke::NONE,
        ));
    }

    if is_glass {
        painter.line_segment(
            [
                Pos2::new(c.x - dx * 0.45, c.y - dy * 0.3),
                Pos2::new(c.x - dx * 0.12, c.y + dy * 0.55),
            ],
            Stroke::new(1.2, Color32::from_rgba_unmultiplied(245, 252, 255, 190)),
        );
    }
}

/// Draws floating viewport overlays for viewport `vp_id` inside its canvas `rect`.
pub fn draw_viewport_overlays(
    state: &mut StudioState,
    ui: &egui::Ui,
    rect: Rect,
    vp_id: ViewportId,
) -> OverlayInteraction {
    let mut out = OverlayInteraction::default();
    if state.standalone_mode || state.show_main_menu {
        return out;
    }
    let ctx = ui.ctx();
    let in_play = state.is_playing_experience();
    let is_active = state.active_viewport_id == vp_id;
    let binding = state
        .viewport(vp_id)
        .map(|v| v.camera_binding)
        .unwrap_or_default();

    let show_voxel_groups = state.workspace == Workspace::Build || state.voxel.is_sculpting();
    let show_tool_rail =
        !in_play && is_active && rect.width() >= 240.0 && rect.height() >= 220.0;
    let show_hotbar = !in_play
        && is_active
        && show_voxel_groups
        && rect.width() >= 410.0
        && rect.height() >= 180.0;
    let show_axis_gizmo = !in_play
        && matches!(
            binding,
            ViewportCameraBinding::EditorPerspective | ViewportCameraBinding::DirectorTimeline
        )
        && rect.width() >= 220.0
        && rect.height() >= 160.0;

    // 1. Concise top-left contextual status pill (ONLY when actively meaningful:
    //    active recording, First-Person Fly, Axis Lock, or active voxel sculpting tool)
    let hide_pill_for_objective = in_play
        && state.engine_overrides.should_draw_custom_hud()
        && state.ui_config.hud.show_objective
        && !state.ui_config.hud.objective_text.trim().is_empty();
    let has_status_pill =
        !hide_pill_for_objective && rect.width() >= 180.0 && contextual_status_pill(state, vp_id).is_some();
    if has_status_pill {
        let right_reserve = if show_axis_gizmo { 104.0 } else { 16.0 };
        draw_status_pill(state, ctx, rect, vp_id, right_reserve);
    }

    // 2. Top-right axis orientation gizmo
    if show_axis_gizmo {
        let gizmo_res = draw_axis_gizmo(state, ctx, rect, vp_id, binding);
        out.consumed_pointer |= gizmo_res.consumed_pointer;
        out.hovered_overlay |= gizmo_res.hovered_overlay;
    }

    // 3. Left vertical Blender 4.2 T-Shelf tool rail + contextual Tool Settings flyout (active viewport only)
    if show_tool_rail {
        let rail_res = draw_tool_rail(
            state,
            ctx,
            rect,
            show_voxel_groups,
            show_hotbar,
            has_status_pill,
            vp_id,
        );
        out.consumed_pointer |= rail_res.consumed_pointer;
        out.hovered_overlay |= rail_res.hovered_overlay;
    }

    // 4. Bottom-centered 9-slot building hotbar + quiet selected-block label (Build workspace or sculpting only)
    if show_hotbar {
        let hotbar_res = draw_hotbar(state, ctx, ui.painter(), rect, vp_id);
        out.consumed_pointer |= hotbar_res.consumed_pointer;
        out.hovered_overlay |= hotbar_res.hovered_overlay;
    }

    out
}

/// Computes the concise contextual top-left viewport pill `(text, text_color, dot_color)`
/// ONLY when an active live state needs immediate eye focus (active recording, First-Person Fly,
/// active axis lock, or active voxel sculpting tool). Returns `None` in calm idle/Select/play states.
pub fn contextual_status_pill(
    state: &StudioState,
    vp_id: ViewportId,
) -> Option<(String, Color32, Color32)> {
    if state.standalone_mode {
        return None;
    }

    // 1. Live recording always takes visual priority (both Editor & Play-in-Editor)
    if state.telemetry.mcpr_recording {
        return Some((
            "REC .mcpr".to_string(),
            Color32::from_rgb(255, 206, 202),
            theme::DANGER_RED,
        ));
    }
    if state.flash_recording {
        return Some((
            format!("REC Flashback · {:.1}s", state.flash_clip.duration()),
            Color32::from_rgb(255, 206, 202),
            theme::DANGER_RED,
        ));
    }

    let in_play = state.is_playing_experience();
    let is_active = state.active_viewport_id == vp_id;
    if in_play || !is_active {
        return None;
    }

    // 2. Active First-Person Fly mode
    if state.first_person_camera {
        return Some((
            "First-Person Fly · WASD · Space/C · Esc exits".to_string(),
            theme::TEXT_PRIMARY,
            theme::ACCENT_BLUE,
        ));
    }

    // 3. Active Blender-style gizmo axis lock (`X` / `Y` / `Z`)
    if let Some(axis) = state.gizmo.axis_lock {
        return Some((
            format!("Axis Lock: {}", axis.label()),
            theme::TEXT_PRIMARY,
            axis.color(false),
        ));
    }

    // 4. Active Voxel Sculpting hover / stateful tool feedback (NEVER fires in Select mode!)
    if state.voxel.is_sculpting() {
        let block = block_display_name(&state.voxel.active_block_id);
        let mirror_tag = match (state.voxel.mirror_x, state.voxel.mirror_z) {
            (true, true) => " · M-XZ",
            (true, false) => " · M-X",
            (false, true) => " · M-Z",
            (false, false) => "",
        };
        match state.voxel.tool {
            VoxelEditTool::Select => {}
            VoxelEditTool::Extrude => {
                let mode = match state.voxel.extrude_mode {
                    ExtrudeMode::Single => "Single",
                    ExtrudeMode::CoplanarRegion => "Region",
                };
                let text = if let Some(h) = state.voxel.hovered {
                    format!(
                        "Extrude ({mode}, d={}) · {} @ ({}, {}, {}){mirror_tag}",
                        state.voxel.extrude_depth, block, h.block.x, h.block.y, h.block.z
                    )
                } else {
                    format!(
                        "Extrude ({mode}, d={}) · {block}{mirror_tag}",
                        state.voxel.extrude_depth
                    )
                };
                return Some((text, theme::TEXT_PRIMARY, theme::ACCENT_BLUE));
            }
            VoxelEditTool::WallLine => {
                let text = if state.voxel.wall_anchor.is_some() {
                    if let Some(h) = state.voxel.hovered {
                        format!(
                            "Wall (H={}) · Pick end point @ ({}, {}, {}){mirror_tag}",
                            state.voxel.wall_height, h.adjacent.x, h.adjacent.y, h.adjacent.z
                        )
                    } else {
                        format!("Wall (H={}) · Pick end point{mirror_tag}", state.voxel.wall_height)
                    }
                } else if let Some(h) = state.voxel.hovered {
                    format!(
                        "Wall (H={}) · {} @ ({}, {}, {}){mirror_tag}",
                        state.voxel.wall_height, block, h.adjacent.x, h.adjacent.y, h.adjacent.z
                    )
                } else {
                    format!("Wall (H={}) · Pick start point{mirror_tag}", state.voxel.wall_height)
                };
                return Some((text, theme::TEXT_PRIMARY, theme::ACCENT_BLUE));
            }
            VoxelEditTool::BrushSphere => {
                let shape = state.voxel.brush_shape;
                let text = if let Some(h) = state.voxel.hovered {
                    format!(
                        "Brush ({}) · R={} · {} @ ({}, {}, {}){mirror_tag}",
                        shape.label(),
                        state.voxel.brush_radius,
                        block,
                        h.block.x,
                        h.block.y,
                        h.block.z
                    )
                } else if shape == BrushShape::Sphere {
                    format!("Sculpt Brush · R={}{mirror_tag}", state.voxel.brush_radius)
                } else {
                    format!(
                        "Brush ({}) · R={}{mirror_tag}",
                        shape.label(),
                        state.voxel.brush_radius
                    )
                };
                return Some((text, theme::TEXT_PRIMARY, theme::ACCENT_BLUE));
            }
            VoxelEditTool::BoxFill => {
                let text = if state.voxel.box_anchor.is_some() {
                    if let Some(h) = state.voxel.hovered {
                        format!(
                            "Box Fill · Select end corner @ ({}, {}, {}){mirror_tag}",
                            h.block.x, h.block.y, h.block.z
                        )
                    } else {
                        format!("Box Fill · Select end corner{mirror_tag}")
                    }
                } else if let Some(h) = state.voxel.hovered {
                    format!(
                        "Box Fill · {} @ ({}, {}, {}){mirror_tag}",
                        block, h.block.x, h.block.y, h.block.z
                    )
                } else {
                    let mode = if state.voxel.box_hollow {
                        "Hollow"
                    } else {
                        "Solid"
                    };
                    format!("Box Fill · {mode} · Click start corner{mirror_tag}")
                };
                return Some((text, theme::TEXT_PRIMARY, theme::CYAN));
            }
            VoxelEditTool::Place => {
                if let Some(h) = state.voxel.hovered {
                    return Some((
                        format!(
                            "Place · {} @ ({}, {}, {}){mirror_tag}",
                            block, h.adjacent.x, h.adjacent.y, h.adjacent.z
                        ),
                        theme::TEXT_PRIMARY,
                        theme::ACCENT_BLUE,
                    ));
                }
            }
            VoxelEditTool::Paint => {
                if let Some(h) = state.voxel.hovered {
                    let prefix = if state.voxel.paint_flood {
                        "Flood Paint"
                    } else {
                        "Paint"
                    };
                    return Some((
                        format!(
                            "{prefix} · {} @ ({}, {}, {}){mirror_tag}",
                            block, h.block.x, h.block.y, h.block.z
                        ),
                        theme::TEXT_PRIMARY,
                        theme::ACCENT_BLUE,
                    ));
                }
            }
            VoxelEditTool::Break => {
                if let Some(h) = state.voxel.hovered {
                    return Some((
                        format!(
                            "Break @ ({}, {}, {}){mirror_tag}",
                            h.block.x, h.block.y, h.block.z
                        ),
                        theme::TEXT_PRIMARY,
                        theme::DANGER_RED,
                    ));
                }
            }
            VoxelEditTool::Eyedropper => {
                if let Some(h) = state.voxel.hovered {
                    return Some((
                        format!("Eyedropper @ ({}, {}, {})", h.block.x, h.block.y, h.block.z),
                        theme::TEXT_PRIMARY,
                        theme::AMBER,
                    ));
                }
            }
            VoxelEditTool::SchematicSelect => {
                let text = match (state.voxel.schematic_pos1, state.voxel.schematic_pos2) {
                    (Some(p1), Some(p2)) => {
                        let sz = (p1.max(p2) - p1.min(p2)) + IVec3::ONE;
                        format!("Region: {}×{}×{} · Click Capture!", sz.x, sz.y, sz.z)
                    }
                    (Some(_), None) => "Region · Pick Pos 2".to_string(),
                    _ => "Region · Pick Pos 1".to_string(),
                };
                return Some((text, theme::TEXT_PRIMARY, theme::AMBER));
            }
            VoxelEditTool::SchematicPaste => {
                let name = state
                    .schematics
                    .selected_schematic()
                    .map(|s| s.name.as_str())
                    .unwrap_or("None");
                let deg = u32::from(state.voxel.schematic_rotation % 4) * 90;
                let text = if let Some(h) = state.voxel.hovered {
                    format!(
                        "Paste: {name} ({deg}°) @ ({}, {}, {}){mirror_tag}",
                        h.adjacent.x, h.adjacent.y, h.adjacent.z
                    )
                } else {
                    format!("Paste: {name} ({deg}°){mirror_tag}")
                };
                return Some((text, theme::TEXT_PRIMARY, theme::CYAN));
            }
            VoxelEditTool::PlaceTrigger => {
                let text = if let Some(h) = state.voxel.hovered {
                    format!(
                        "Place Trigger @ ({}, {}, {})",
                        h.adjacent.x, h.adjacent.y, h.adjacent.z
                    )
                } else {
                    "Place Trigger · Click surface".to_string()
                };
                return Some((text, theme::TEXT_PRIMARY, theme::AMBER));
            }
        }
    }

    None
}

fn draw_status_pill(
    state: &StudioState,
    ctx: &egui::Context,
    rect: Rect,
    vp_id: ViewportId,
    right_reserve: f32,
) {
    let Some((text, text_col, dot_col)) = contextual_status_pill(state, vp_id) else {
        return;
    };

    let max_pill_w = (rect.width() - right_reserve - 24.0).max(80.0);
    let pill_pos = rect.left_top() + Vec2::new(12.0, 10.0);

    Area::new(Id::unique(("viewport_status_pill", vp_id)))
        .order(Order::Foreground)
        .fixed_pos(pill_pos)
        .interactable(false)
        .show(ctx, |ui| {
            theme::overlay_pill_frame()
                .inner_margin(egui::Margin::symmetric(8, 4))
                .show(ui, |ui| {
                    ui.set_max_width(max_pill_w);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        let (dot_r, _) =
                            ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
                        ui.painter().circle_filled(dot_r.center(), 3.5, dot_col);
                        ui.add(
                            egui::Label::new(
                                RichText::new(text).size(11.0).color(text_col),
                            )
                            .truncate(),
                        );
                    });
                });
        });
}

/// Smoothly scales the Blender 4.2 T-Shelf button size from `28px` (at >= 560px height)
/// down to `24px` (at <= 480px height) so all 16 tools stay crisp and never clip.
pub fn tool_rail_button_size(viewport_height: f32) -> f32 {
    if viewport_height >= 560.0 {
        28.0
    } else if viewport_height <= 480.0 {
        24.0
    } else {
        let t = (viewport_height - 480.0) / 80.0;
        (24.0 + 4.0 * t).round()
    }
}

fn tshelf_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(Color32::from_rgba_unmultiplied(36, 36, 36, 238)) // #242424 Blender 4.2 T-Shelf matte
        .stroke(Stroke::new(1.0, Color32::from_rgb(54, 54, 54)))
        .corner_radius(CornerRadius::same(theme::CORNER_RADIUS_U8))
        .inner_margin(egui::Margin::same(4))
}

fn draw_rail_hairline(ui: &mut egui::Ui, width: f32, height: f32) {
    let (sep_rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    ui.painter().line_segment(
        [
            Pos2::new(sep_rect.left() + 2.0, sep_rect.center().y),
            Pos2::new(sep_rect.right() - 2.0, sep_rect.center().y),
        ],
        Stroke::new(1.0, Color32::from_rgb(58, 58, 58)),
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_tool_rail(
    state: &mut StudioState,
    ctx: &egui::Context,
    viewport_rect: Rect,
    show_voxel_groups: bool,
    has_hotbar: bool,
    has_status_pill: bool,
    vp_id: ViewportId,
) -> OverlayInteraction {
    let mut out = OverlayInteraction::default();
    // AI Chat: a calm rail with only Select / Move / Rotate / Scale + Fly. Creation and
    // block sculpting stay in Build (or come from the agent).
    let ai_chat_compact = state.workspace == Workspace::AiChat && !show_voxel_groups;
    let btn_sz = tool_rail_button_size(viewport_rect.height());
    let gap = if btn_sz <= 25.0 { 1.5 } else { 2.0 };
    let sep_h = if btn_sz <= 25.0 { 3.5 } else { 4.5 };
    let pad = 4.0;

    let top_min = viewport_rect.top() + if has_status_pill { 38.0 } else { 10.0 };
    let hotbar_overlaps_left = has_hotbar && viewport_rect.width() < 490.0;
    let bottom_limit = if hotbar_overlaps_left {
        viewport_rect.bottom() - 82.0
    } else {
        viewport_rect.bottom() - 10.0
    };
    let avail_h = (bottom_limit - top_min).max(120.0);

    let single_col_h = if show_voxel_groups {
        pad * 2.0 + btn_sz * 17.0 + sep_h * 4.0 + gap * 20.0
    } else if ai_chat_compact {
        pad * 2.0 + btn_sz * 5.0 + sep_h + gap * 5.0
    } else {
        pad * 2.0 + btn_sz * 6.0 + sep_h * 2.0 + gap * 7.0
    };
    let two_col = show_voxel_groups && single_col_h > avail_h + 2.0;
    let rail_h = if two_col {
        pad * 2.0 + btn_sz * 9.0 + sep_h * 4.0 + gap * 12.0
    } else {
        single_col_h
    };

    let desired_top = if rail_h >= avail_h - 12.0 {
        top_min
    } else {
        (viewport_rect.center().y - rail_h * 0.5)
            .clamp(top_min, (bottom_limit - rail_h).max(top_min))
    };
    let pos = Pos2::new(viewport_rect.left() + 10.0, desired_top);

    let mut active_tool_btn_rect: Option<Rect> = None;

    // Shared tool button painter helper
    let paint_icon_btn = |ui: &mut egui::Ui,
                          out: &mut OverlayInteraction,
                          active: bool,
                          idle_tint: Option<Color32>,
                          tooltip: &str,
                          paint_fn: &dyn Fn(&egui::Painter, Rect, Color32)|
     -> (Rect, bool) {
        let (btn_rect, resp) = ui.allocate_exact_size(Vec2::splat(btn_sz), Sense::click());
        draw_tool_button_bg(ui.painter(), btn_rect, active, resp.hovered());
        let icon_col = if active {
            Color32::WHITE
        } else if let Some(tint) = idle_tint {
            if resp.hovered() {
                Color32::from_rgb(255, 224, 128)
            } else {
                tint
            }
        } else if resp.hovered() {
            Color32::WHITE
        } else {
            theme::TEXT_SECONDARY
        };
        let shrink = if btn_sz <= 24.0 { 4.0 } else { 4.5 };
        paint_fn(ui.painter(), btn_rect.shrink(shrink), icon_col);
        if resp.hovered() {
            out.hovered_overlay = true;
        }
        let clicked = resp.clicked();
        if clicked {
            out.consumed_pointer = true;
        }
        resp.on_hover_text(tooltip);
        (btn_rect, clicked)
    };

    let area_resp = Area::new(Id::unique(("viewport_tool_rail", vp_id)))
        .order(Order::Foreground)
        .fixed_pos(pos)
        .interactable(true)
        .show(ctx, |ui| {
            tshelf_frame().show(ui, |ui| {
                ui.spacing_mut().item_spacing = Vec2::splat(gap);
                let sep_w = if two_col { btn_sz * 2.0 + gap } else { btn_sz };
                let is_sculpting = state.voxel.is_sculpting();

                // -----------------------------------------------------------------
                // Group 0 — Prominent `+` Create (Shift+A) Workbench Trigger
                // -----------------------------------------------------------------
                if !ai_chat_compact {
                    let create_w = if two_col { sep_w } else { btn_sz };
                    let (btn_rect, resp) =
                        ui.allocate_exact_size(Vec2::new(create_w, btn_sz), Sense::click());
                    let active = state.workbench.drawer_open;
                    let fill = if active {
                        theme::ACCENT_BLUE
                    } else if resp.hovered() {
                        Color32::from_rgb(66, 108, 172)
                    } else {
                        Color32::from_rgb(48, 66, 94)
                    };
                    let stroke = Stroke::new(
                        1.0,
                        if active || resp.hovered() {
                            Color32::from_rgb(122, 166, 232)
                        } else {
                            theme::ACCENT_BLUE
                        },
                    );
                    ui.painter().rect(
                        btn_rect,
                        CornerRadius::same(theme::CORNER_RADIUS_U8),
                        fill,
                        stroke,
                        StrokeKind::Inside,
                    );
                    let icon_box = Rect::from_center_size(
                        btn_rect.center(),
                        Vec2::splat((btn_sz - 10.0).max(12.0)),
                    );
                    theme::paint_plus(ui.painter(), icon_box, Color32::WHITE);
                    if resp.hovered() {
                        out.hovered_overlay = true;
                    }
                    let clicked = resp
                        .on_hover_text(
                            "Creation Workbench (Shift+A)\nUnified Blocks, Characters, Schematics, Lights, Audio & Triggers",
                        )
                        .clicked();
                    if clicked {
                        out.consumed_pointer = true;
                        if state.workbench.drawer_open {
                            state.workbench.drawer_open = false;
                        } else {
                            let anchor = state
                                .hovered_world_block
                                .map(|h| h.adjacent.as_vec3() + Vec3::new(0.5, 0.0, 0.5))
                                .or(state.last_raycast_world_pos.filter(|p| p.is_finite()))
                                .unwrap_or_else(|| state.active_camera().target);
                            state.open_workbench(None, Some(anchor));
                        }
                    }
                    draw_rail_hairline(ui, sep_w, sep_h);
                }

                // -----------------------------------------------------------------
                // Group 1 — Selection & 3D Transform (ALWAYS visible at top!)
                // -----------------------------------------------------------------
                let mut draw_transform_slot = |ui: &mut egui::Ui, slot: usize| match slot {
                    0 => {
                        let (_, clicked) = paint_icon_btn(
                            ui,
                            &mut out,
                            !is_sculpting,
                            None,
                            "Select Objects (V)\nClick or drag box to select Actors, Lights, Triggers, Props or Entities\nNever places blocks",
                            &theme::paint_cursor_select,
                        );
                        if clicked {
                            state.enter_object_select_mode();
                        }
                    }
                    1 => {
                        let (_, clicked) = paint_icon_btn(
                            ui,
                            &mut out,
                            !is_sculpting && state.gizmo_mode == GizmoMode::Translate,
                            None,
                            "Move / Translate (G)\nDrag 3D axis arrows to move selected object",
                            &theme::paint_move_arrows,
                        );
                        if clicked {
                            state.set_transform_tool(GizmoMode::Translate);
                        }
                    }
                    2 => {
                        let (_, clicked) = paint_icon_btn(
                            ui,
                            &mut out,
                            !is_sculpting && state.gizmo_mode == GizmoMode::Rotate,
                            None,
                            "Rotate (R)\nDrag 3D rotation rings to rotate selected object",
                            &theme::paint_rotate_rings,
                        );
                        if clicked {
                            state.set_transform_tool(GizmoMode::Rotate);
                        }
                    }
                    _ => {
                        let (_, clicked) = paint_icon_btn(
                            ui,
                            &mut out,
                            !is_sculpting && state.gizmo_mode == GizmoMode::Scale,
                            None,
                            "Scale (T / Alt+S)\nDrag 3D scale handles to resize selected object",
                            &theme::paint_scale_box,
                        );
                        if clicked {
                            state.set_transform_tool(GizmoMode::Scale);
                        }
                    }
                };

                if two_col {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::splat(gap);
                        draw_transform_slot(ui, 0);
                        draw_transform_slot(ui, 1);
                    });
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::splat(gap);
                        draw_transform_slot(ui, 2);
                        draw_transform_slot(ui, 3);
                    });
                } else {
                    for slot in 0..4 {
                        draw_transform_slot(ui, slot);
                    }
                }

                // -----------------------------------------------------------------
                // Groups 2 & 3 — Fast Minecraft Construction + Schematics & Triggers
                // -----------------------------------------------------------------
                if show_voxel_groups {
                    draw_rail_hairline(ui, sep_w, sep_h);

                    let construction_tools: [(VoxelEditTool, &str, &str); 8] = [
                        (
                            VoxelEditTool::Place,
                            "Place Block",
                            "Place Block (Alt+1)\nClick a face to place the active hotbar block",
                        ),
                        (
                            VoxelEditTool::Extrude,
                            "Extrude (E)",
                            "Extrude Face / Region (E)\nClick a face to extrude floors, walls or pillars fast!",
                        ),
                        (
                            VoxelEditTool::WallLine,
                            "Wall / Line",
                            "Wall / Line Builder\nClick start & end points to raise a wall or line",
                        ),
                        (
                            VoxelEditTool::BoxFill,
                            "Box Fill",
                            "Box Fill (Alt+5)\nTwo-corner 3D box fill — Shift+Click carves air",
                        ),
                        (
                            VoxelEditTool::BrushSphere,
                            "Brush",
                            "3D Sculpt Brush (Alt+4)\nSphere, Cylinder, or Disc brush — Shift+Click carves air",
                        ),
                        (
                            VoxelEditTool::Paint,
                            "Paint / Replace",
                            "Paint / Replace (Alt+3)\nReplace hovered block or flood-replace coplanar surface",
                        ),
                        (
                            VoxelEditTool::Eyedropper,
                            "Eyedropper",
                            "Eyedropper (Alt+6 or Middle-Click)\nSample hovered block into the active hotbar slot",
                        ),
                        (
                            VoxelEditTool::Break,
                            "Break Block",
                            "Break Block (Alt+2)\nBreak hovered block to air",
                        ),
                    ];

                    let draw_voxel_btn = |ui: &mut egui::Ui,
                                          state: &mut StudioState,
                                          out: &mut OverlayInteraction,
                                          active_btn_rect: &mut Option<Rect>,
                                          tool: VoxelEditTool,
                                          title: &str,
                                          tip: &str,
                                          idle_tint: Option<Color32>| {
                        let active = state.voxel.is_sculpting() && state.voxel.tool == tool;
                        let (btn_rect, clicked) = paint_icon_btn(
                            ui,
                            out,
                            active,
                            idle_tint,
                            tip,
                            &|painter, r, col| draw_voxel_tool_icon(painter, r, tool, col),
                        );
                        if active {
                            *active_btn_rect = Some(btn_rect);
                        }
                        if clicked {
                            state.voxel.enabled = true;
                            state.voxel.tool = tool;
                            state.voxel.box_anchor = None;
                            state.voxel.extrude_anchor = None;
                            state.voxel.wall_anchor = None;
                            state.gizmo.clear_axis_lock();
                            state.status_message = format!("Tool: {title}");
                        }
                    };

                    if two_col {
                        for pair in construction_tools.chunks(2) {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing = Vec2::splat(gap);
                                for &(tool, title, tip) in pair {
                                    draw_voxel_btn(
                                        ui,
                                        state,
                                        &mut out,
                                        &mut active_tool_btn_rect,
                                        tool,
                                        title,
                                        tip,
                                        None,
                                    );
                                }
                            });
                        }
                    } else {
                        for &(tool, title, tip) in &construction_tools {
                            draw_voxel_btn(
                                ui,
                                state,
                                &mut out,
                                &mut active_tool_btn_rect,
                                tool,
                                title,
                                tip,
                                None,
                            );
                        }
                    }

                    draw_rail_hairline(ui, sep_w, sep_h);

                    let blueprint_tools: [(VoxelEditTool, &str, &str, Option<Color32>); 3] = [
                        (
                            VoxelEditTool::SchematicPaste,
                            "Paste Schematic",
                            "Paste Schematic in 3D\nClick to stamp selected schematic (R rotates 90°)",
                            None,
                        ),
                        (
                            VoxelEditTool::SchematicSelect,
                            "Select Schematic Area",
                            "Capture Schematic Region\nClick Pos 1 & Pos 2 to capture blocks as a Schematic",
                            Some(theme::AMBER),
                        ),
                        (
                            VoxelEditTool::PlaceTrigger,
                            "Place Trigger Volume",
                            "Place Interactive Trigger Volume\nClick in 3D to drop an invisible Walk-In Trigger Box",
                            None,
                        ),
                    ];

                    if two_col {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::splat(gap);
                            let (t0, n0, tip0, tint0) = blueprint_tools[0];
                            let (t1, n1, tip1, tint1) = blueprint_tools[1];
                            draw_voxel_btn(
                                ui,
                                state,
                                &mut out,
                                &mut active_tool_btn_rect,
                                t0,
                                n0,
                                tip0,
                                tint0,
                            );
                            draw_voxel_btn(
                                ui,
                                state,
                                &mut out,
                                &mut active_tool_btn_rect,
                                t1,
                                n1,
                                tip1,
                                tint1,
                            );
                        });
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::splat(gap);
                            let (t2, n2, tip2, tint2) = blueprint_tools[2];
                            draw_voxel_btn(
                                ui,
                                state,
                                &mut out,
                                &mut active_tool_btn_rect,
                                t2,
                                n2,
                                tip2,
                                tint2,
                            );
                            let (_, clicked) = paint_icon_btn(
                                ui,
                                &mut out,
                                state.first_person_camera,
                                None,
                                "First-Person Fly (F)\nWASD fly & drag look — Space Up / Ctrl or C Down work anytime! Esc or F exits",
                                &draw_first_person_icon,
                            );
                            if clicked {
                                state.toggle_first_person_camera();
                            }
                        });
                    } else {
                        for &(tool, title, tip, tint) in &blueprint_tools {
                            draw_voxel_btn(
                                ui,
                                state,
                                &mut out,
                                &mut active_tool_btn_rect,
                                tool,
                                title,
                                tip,
                                tint,
                            );
                        }
                    }
                }

                // -----------------------------------------------------------------
                // Quick Block Construction expander when outside Build workspace
                // -----------------------------------------------------------------
                if !show_voxel_groups && !ai_chat_compact {
                    draw_rail_hairline(ui, sep_w, sep_h);
                    let (_, clicked) = paint_icon_btn(
                        ui,
                        &mut out,
                        false,
                        Some(theme::AMBER),
                        "Block Sculpt Tools (Place / Break / Extrude / Fill)\nClick to show Minecraft block editing tools right in this workspace",
                        &|painter, r, col| draw_voxel_tool_icon(painter, r, VoxelEditTool::Place, col),
                    );
                    if clicked {
                        state.voxel.enabled = true;
                        state.voxel.tool = VoxelEditTool::Place;
                        state.voxel.box_anchor = None;
                        state.voxel.extrude_anchor = None;
                        state.voxel.wall_anchor = None;
                        state.gizmo.clear_axis_lock();
                        state.status_message =
                            "Block Sculpt Tools enabled — click blocks to Place/Break/Extrude, or press V for Select"
                                .to_string();
                    }
                }

                // -----------------------------------------------------------------
                // Group 4 — Camera: First-Person Fly (F)
                // -----------------------------------------------------------------
                if !two_col {
                    draw_rail_hairline(ui, sep_w, sep_h);
                    let (_, clicked) = paint_icon_btn(
                        ui,
                        &mut out,
                        state.first_person_camera,
                        None,
                        "First-Person Fly (F)\nWASD fly & drag look — Space Up / Ctrl or C Down work anytime! Esc or F exits",
                        &draw_first_person_icon,
                    );
                    if clicked {
                        state.toggle_first_person_camera();
                    }
                }
            });
        });

    let rail_rect = area_resp.response.rect;
    if let Some(pointer) = ctx.input(|i| i.pointer.hover_pos())
        && rail_rect.contains(pointer)
    {
        out.hovered_overlay = true;
    }

    // Inline contextual Tool Settings flyout adjacent to the active construction tool
    if state.voxel.is_sculpting()
        && viewport_rect.width() >= 280.0
        && tool_has_settings_flyout(state.voxel.tool)
    {
        let target_y = active_tool_btn_rect
            .map(|r| r.top())
            .unwrap_or(rail_rect.top());
        let flyout_pos = Pos2::new(
            rail_rect.right() + 6.0,
            target_y.clamp(top_min, (bottom_limit - 34.0).max(top_min)),
        );
        let max_flyout_w = (viewport_rect.right() - flyout_pos.x - 14.0).max(120.0);
        let flyout_res =
            draw_tool_settings_flyout(state, ctx, flyout_pos, max_flyout_w, vp_id);
        out.consumed_pointer |= flyout_res.consumed_pointer;
        out.hovered_overlay |= flyout_res.hovered_overlay;
    }

    out
}

/// Returns `true` if `tool` exposes contextual options in the Blender-style Tool Settings flyout.
pub fn tool_has_settings_flyout(tool: VoxelEditTool) -> bool {
    matches!(
        tool,
        VoxelEditTool::Extrude
            | VoxelEditTool::WallLine
            | VoxelEditTool::BrushSphere
            | VoxelEditTool::BoxFill
            | VoxelEditTool::Paint
            | VoxelEditTool::SchematicPaste
            | VoxelEditTool::SchematicSelect
    )
}

fn draw_flyout_sep(ui: &mut egui::Ui) {
    let (sep_r, _) = ui.allocate_exact_size(Vec2::new(4.0, 16.0), Sense::hover());
    ui.painter().line_segment(
        [
            Pos2::new(sep_r.center().x, sep_r.top() + 1.0),
            Pos2::new(sep_r.center().x, sep_r.bottom() - 1.0),
        ],
        Stroke::new(1.0, Color32::from_rgb(62, 62, 62)),
    );
}

fn draw_mirror_flyout_controls(
    ui: &mut egui::Ui,
    state: &mut StudioState,
    out: &mut OverlayInteraction,
) {
    draw_flyout_sep(ui);
    let (icon_r, _) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
    let mirror_any = state.voxel.mirror_x || state.voxel.mirror_z;
    theme::paint_mirror(
        ui.painter(),
        icon_r.shrink(1.0),
        if mirror_any {
            theme::ACCENT_BLUE
        } else {
            theme::TEXT_MUTED
        },
    );

    let mx = draw_flyout_chip(
        ui,
        "M-X",
        30.0,
        state.voxel.mirror_x,
        &format!(
            "Mirror edits across X (origin X={})",
            state.voxel.mirror_origin.x
        ),
    );
    if mx.clicked() {
        state.voxel.mirror_x = !state.voxel.mirror_x;
        state.status_message = format!(
            "Mirror X: {}",
            if state.voxel.mirror_x { "ON" } else { "OFF" }
        );
        out.consumed_pointer = true;
    }
    if mx.hovered() {
        out.hovered_overlay = true;
    }

    let mz = draw_flyout_chip(
        ui,
        "M-Z",
        30.0,
        state.voxel.mirror_z,
        &format!(
            "Mirror edits across Z (origin Z={})",
            state.voxel.mirror_origin.z
        ),
    );
    if mz.clicked() {
        state.voxel.mirror_z = !state.voxel.mirror_z;
        state.status_message = format!(
            "Mirror Z: {}",
            if state.voxel.mirror_z { "ON" } else { "OFF" }
        );
        out.consumed_pointer = true;
    }
    if mz.hovered() {
        out.hovered_overlay = true;
    }
}

/// Renders the slim Blender-style contextual Tool Settings bar next to the active construction tool.
fn draw_tool_settings_flyout(
    state: &mut StudioState,
    ctx: &egui::Context,
    pos: Pos2,
    max_width: f32,
    vp_id: ViewportId,
) -> OverlayInteraction {
    let mut out = OverlayInteraction::default();

    let area_resp = Area::new(Id::unique(("viewport_tool_settings_flyout", vp_id)))
        .order(Order::Foreground)
        .fixed_pos(pos)
        .interactable(true)
        .show(ctx, |ui| {
            tshelf_frame()
                .inner_margin(egui::Margin::symmetric(7, 4))
                .show(ui, |ui| {
                    ui.set_max_width(max_width);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(3.0, 3.0);
                        match state.voxel.tool {
                            VoxelEditTool::Extrude => {
                                for (mode, label, tip) in [
                                    (
                                        ExtrudeMode::Single,
                                        "Single",
                                        "Extrude only the clicked voxel face",
                                    ),
                                    (
                                        ExtrudeMode::CoplanarRegion,
                                        "Region",
                                        "Extrude the entire connected coplanar face region",
                                    ),
                                ] {
                                    let resp = draw_flyout_chip(
                                        ui,
                                        label,
                                        42.0,
                                        state.voxel.extrude_mode == mode,
                                        tip,
                                    );
                                    if resp.clicked() {
                                        state.voxel.extrude_mode = mode;
                                        state.status_message =
                                            format!("Extrude Mode: {}", mode.label());
                                        out.consumed_pointer = true;
                                    }
                                    if resp.hovered() {
                                        out.hovered_overlay = true;
                                    }
                                }

                                draw_flyout_sep(ui);
                                ui.label(
                                    RichText::new("Depth")
                                        .size(10.5)
                                        .color(theme::TEXT_SECONDARY),
                                );
                                let dec = draw_flyout_chip(
                                    ui,
                                    "-",
                                    18.0,
                                    false,
                                    "Decrease extrude depth",
                                );
                                if dec.clicked() {
                                    state.voxel.extrude_depth =
                                        (state.voxel.extrude_depth - 1).clamp(1, 16);
                                    out.consumed_pointer = true;
                                }
                                if dec.hovered() {
                                    out.hovered_overlay = true;
                                }

                                let drag = ui.add(
                                    egui::DragValue::new(&mut state.voxel.extrude_depth)
                                        .range(1..=16)
                                        .speed(0.15),
                                );
                                if drag.changed() || drag.dragged() {
                                    out.consumed_pointer = true;
                                }
                                if drag.hovered() {
                                    out.hovered_overlay = true;
                                }

                                let inc = draw_flyout_chip(
                                    ui,
                                    "+",
                                    18.0,
                                    false,
                                    "Increase extrude depth",
                                );
                                if inc.clicked() {
                                    state.voxel.extrude_depth =
                                        (state.voxel.extrude_depth + 1).clamp(1, 16);
                                    out.consumed_pointer = true;
                                }
                                if inc.hovered() {
                                    out.hovered_overlay = true;
                                }

                                draw_mirror_flyout_controls(ui, state, &mut out);
                            }
                            VoxelEditTool::WallLine => {
                                ui.label(
                                    RichText::new("Height")
                                        .size(10.5)
                                        .color(theme::TEXT_SECONDARY),
                                );
                                let dec = draw_flyout_chip(
                                    ui,
                                    "-",
                                    18.0,
                                    false,
                                    "Decrease wall height",
                                );
                                if dec.clicked() {
                                    state.voxel.wall_height =
                                        (state.voxel.wall_height - 1).clamp(1, 16);
                                    out.consumed_pointer = true;
                                }
                                if dec.hovered() {
                                    out.hovered_overlay = true;
                                }

                                let drag = ui.add(
                                    egui::DragValue::new(&mut state.voxel.wall_height)
                                        .range(1..=16)
                                        .speed(0.15),
                                );
                                if drag.changed() || drag.dragged() {
                                    out.consumed_pointer = true;
                                }
                                if drag.hovered() {
                                    out.hovered_overlay = true;
                                }

                                let inc = draw_flyout_chip(
                                    ui,
                                    "+",
                                    18.0,
                                    false,
                                    "Increase wall height",
                                );
                                if inc.clicked() {
                                    state.voxel.wall_height =
                                        (state.voxel.wall_height + 1).clamp(1, 16);
                                    out.consumed_pointer = true;
                                }
                                if inc.hovered() {
                                    out.hovered_overlay = true;
                                }

                                draw_mirror_flyout_controls(ui, state, &mut out);

                                if state.voxel.wall_anchor.is_some() {
                                    draw_flyout_sep(ui);
                                    let clear_resp = theme::icon_button(
                                        ui,
                                        20.0,
                                        false,
                                        true,
                                        "Clear wall start point",
                                        theme::paint_close_x,
                                    );
                                    if clear_resp.clicked() {
                                        state.voxel.wall_anchor = None;
                                        state.status_message =
                                            "Wall Line start point cleared".to_string();
                                        out.consumed_pointer = true;
                                    }
                                    if clear_resp.hovered() {
                                        out.hovered_overlay = true;
                                    }
                                }
                            }
                            VoxelEditTool::BrushSphere => {
                                for shape in BrushShape::ALL {
                                    let resp = draw_flyout_chip(
                                        ui,
                                        shape.label(),
                                        38.0,
                                        state.voxel.brush_shape == shape,
                                        &format!("Set brush volume shape to {}", shape.label()),
                                    );
                                    if resp.clicked() {
                                        state.voxel.brush_shape = shape;
                                        state.status_message =
                                            format!("Brush Shape: {}", shape.label());
                                        out.consumed_pointer = true;
                                    }
                                    if resp.hovered() {
                                        out.hovered_overlay = true;
                                    }
                                }

                                draw_flyout_sep(ui);
                                ui.label(
                                    RichText::new("R")
                                        .size(10.5)
                                        .color(theme::TEXT_SECONDARY),
                                );
                                for r in 1..=5 {
                                    let active = state.voxel.brush_radius == r;
                                    let resp = draw_flyout_chip(
                                        ui,
                                        &format!("{r}"),
                                        19.0,
                                        active,
                                        &format!("Set brush radius to {r}"),
                                    );
                                    if resp.clicked() {
                                        state.voxel.brush_radius = r;
                                        state.status_message = format!("Brush Radius: {r}");
                                        out.consumed_pointer = true;
                                    }
                                    if resp.hovered() {
                                        out.hovered_overlay = true;
                                    }
                                }

                                draw_mirror_flyout_controls(ui, state, &mut out);
                            }
                            VoxelEditTool::BoxFill => {
                                let solid_resp = draw_flyout_chip(
                                    ui,
                                    "Solid",
                                    40.0,
                                    !state.voxel.box_hollow,
                                    "Fill the entire 3D box volume",
                                );
                                if solid_resp.clicked() {
                                    state.voxel.box_hollow = false;
                                    state.status_message = "Box Fill: Solid".to_string();
                                    out.consumed_pointer = true;
                                }
                                if solid_resp.hovered() {
                                    out.hovered_overlay = true;
                                }

                                let hollow_resp = draw_flyout_chip(
                                    ui,
                                    "Hollow",
                                    46.0,
                                    state.voxel.box_hollow,
                                    "Build hollow outer walls only",
                                );
                                if hollow_resp.clicked() {
                                    state.voxel.box_hollow = true;
                                    state.status_message = "Box Fill: Hollow".to_string();
                                    out.consumed_pointer = true;
                                }
                                if hollow_resp.hovered() {
                                    out.hovered_overlay = true;
                                }

                                draw_mirror_flyout_controls(ui, state, &mut out);

                                if state.voxel.box_anchor.is_some() {
                                    draw_flyout_sep(ui);
                                    let clear_resp = theme::icon_button(
                                        ui,
                                        20.0,
                                        false,
                                        true,
                                        "Clear box start corner",
                                        theme::paint_close_x,
                                    );
                                    if clear_resp.clicked() {
                                        state.voxel.box_anchor = None;
                                        state.status_message =
                                            "Box Fill start corner cleared".to_string();
                                        out.consumed_pointer = true;
                                    }
                                    if clear_resp.hovered() {
                                        out.hovered_overlay = true;
                                    }
                                }
                            }
                            VoxelEditTool::Paint => {
                                let single_resp = draw_flyout_chip(
                                    ui,
                                    "Single",
                                    44.0,
                                    !state.voxel.paint_flood,
                                    "Replace only the clicked block in-place",
                                );
                                if single_resp.clicked() {
                                    state.voxel.paint_flood = false;
                                    state.status_message = "Paint Mode: Single Block".to_string();
                                    out.consumed_pointer = true;
                                }
                                if single_resp.hovered() {
                                    out.hovered_overlay = true;
                                }

                                let flood_resp = draw_flyout_chip(
                                    ui,
                                    "Flood",
                                    42.0,
                                    state.voxel.paint_flood,
                                    "Flood-replace the connected coplanar surface with matching blocks",
                                );
                                if flood_resp.clicked() {
                                    state.voxel.paint_flood = true;
                                    state.status_message = "Paint Mode: Flood Surface".to_string();
                                    out.consumed_pointer = true;
                                }
                                if flood_resp.hovered() {
                                    out.hovered_overlay = true;
                                }
                            }
                            VoxelEditTool::SchematicPaste => {
                                let schem_name = state
                                    .schematics
                                    .selected_schematic()
                                    .map(|s| s.name.clone())
                                    .unwrap_or_else(|| "No Schematic".to_string());
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(schem_name)
                                            .strong()
                                            .size(10.5)
                                            .color(theme::TEXT_PRIMARY),
                                    )
                                    .truncate(),
                                );

                                draw_flyout_sep(ui);
                                let deg = u32::from(state.voxel.schematic_rotation % 4) * 90;
                                let rot_resp = draw_flyout_chip(
                                    ui,
                                    &format!("Rot {deg}°"),
                                    52.0,
                                    deg != 0,
                                    "Rotate schematic 90° clockwise (R)",
                                );
                                if rot_resp.clicked() {
                                    state.voxel.schematic_rotation =
                                        (state.voxel.schematic_rotation + 1) % 4;
                                    state.status_message = format!(
                                        "Schematic Rotation: {}°",
                                        u32::from(state.voxel.schematic_rotation) * 90
                                    );
                                    out.consumed_pointer = true;
                                }
                                if rot_resp.hovered() {
                                    out.hovered_overlay = true;
                                }

                                let fx = draw_flyout_chip(
                                    ui,
                                    "Flip X",
                                    40.0,
                                    state.voxel.schematic_flip_x,
                                    "Mirror schematic along X axis",
                                );
                                if fx.clicked() {
                                    state.voxel.schematic_flip_x = !state.voxel.schematic_flip_x;
                                    out.consumed_pointer = true;
                                }
                                if fx.hovered() {
                                    out.hovered_overlay = true;
                                }

                                let fz = draw_flyout_chip(
                                    ui,
                                    "Flip Z",
                                    40.0,
                                    state.voxel.schematic_flip_z,
                                    "Mirror schematic along Z axis",
                                );
                                if fz.clicked() {
                                    state.voxel.schematic_flip_z = !state.voxel.schematic_flip_z;
                                    out.consumed_pointer = true;
                                }
                                if fz.hovered() {
                                    out.hovered_overlay = true;
                                }

                                let skip = draw_flyout_chip(
                                    ui,
                                    "Skip Air",
                                    48.0,
                                    state.voxel.schematic_skip_air,
                                    "Skip air blocks when stamping schematic",
                                );
                                if skip.clicked() {
                                    state.voxel.schematic_skip_air =
                                        !state.voxel.schematic_skip_air;
                                    out.consumed_pointer = true;
                                }
                                if skip.hovered() {
                                    out.hovered_overlay = true;
                                }
                            }
                            VoxelEditTool::SchematicSelect => {
                                let summary = match (
                                    state.voxel.schematic_pos1,
                                    state.voxel.schematic_pos2,
                                ) {
                                    (Some(p1), Some(p2)) => {
                                        let sz = (p1.max(p2) - p1.min(p2)) + IVec3::ONE;
                                        format!(
                                            "P1 ({},{},{}) · P2 ({},{},{}) [{}×{}×{}]",
                                            p1.x, p1.y, p1.z, p2.x, p2.y, p2.z, sz.x, sz.y, sz.z
                                        )
                                    }
                                    (Some(p1), None) => {
                                        format!("P1 ({},{},{}) · Click Pos 2", p1.x, p1.y, p1.z)
                                    }
                                    _ => "Click Pos 1 & Pos 2 in 3D".to_string(),
                                };
                                ui.label(
                                    RichText::new(summary)
                                        .monospace()
                                        .size(10.0)
                                        .color(theme::TEXT_SECONDARY),
                                );

                                if let (Some(p1), Some(p2)) =
                                    (state.voxel.schematic_pos1, state.voxel.schematic_pos2)
                                {
                                    let cap = draw_flyout_chip(
                                        ui,
                                        "Capture!",
                                        56.0,
                                        true,
                                        "Capture selected 3D block region as a reusable Schematic",
                                    );
                                    if cap.clicked() {
                                        let lo = p1.min(p2);
                                        let hi = p1.max(p2);
                                        let n = state.schematics.items.len() + 1;
                                        let name = format!("Captured_{n:02}");
                                        state.pending_commands.push(
                                            StudioCommand::CaptureSchematic {
                                                name: name.clone(),
                                                min: lo,
                                                max: hi,
                                            },
                                        );
                                        state.status_message =
                                            format!("Capturing schematic '{name}'...");
                                        out.consumed_pointer = true;
                                    }
                                    if cap.hovered() {
                                        out.hovered_overlay = true;
                                    }
                                }

                                if state.voxel.schematic_pos1.is_some()
                                    || state.voxel.schematic_pos2.is_some()
                                {
                                    let clr = draw_flyout_chip(
                                        ui,
                                        "Clear",
                                        38.0,
                                        false,
                                        "Clear Pos 1 and Pos 2 selection",
                                    );
                                    if clr.clicked() {
                                        state.voxel.schematic_pos1 = None;
                                        state.voxel.schematic_pos2 = None;
                                        state.status_message =
                                            "Schematic region cleared".to_string();
                                        out.consumed_pointer = true;
                                    }
                                    if clr.hovered() {
                                        out.hovered_overlay = true;
                                    }
                                }
                            }
                            _ => {}
                        }
                    });
                });
        });

    if let Some(pointer) = ctx.input(|i| i.pointer.hover_pos())
        && area_resp.response.rect.contains(pointer)
    {
        out.hovered_overlay = true;
    }

    out
}

fn draw_flyout_chip(
    ui: &mut egui::Ui,
    label: &str,
    min_width: f32,
    active: bool,
    tooltip: &str,
) -> egui::Response {
    let font = FontId::proportional(10.5);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font, Color32::PLACEHOLDER);
    let desired = Vec2::new((galley.size().x + 10.0).max(min_width), 20.0);
    let (rect, mut resp) = ui.allocate_exact_size(desired, Sense::click());

    if ui.is_rect_visible(rect) {
        let hovered = resp.hovered();
        let (fill, border, fg) = if active {
            (
                theme::ACCENT_BLUE,
                Color32::from_rgb(112, 156, 220),
                Color32::WHITE,
            )
        } else if hovered {
            (theme::BG_HOVER, theme::BORDER_STRONG, Color32::WHITE)
        } else {
            (theme::BG_ELEVATED, theme::BORDER_SUBTLE, theme::TEXT_SECONDARY)
        };
        let painter = ui.painter();
        painter.rect(
            rect,
            CornerRadius::same(theme::CHIP_RADIUS_U8),
            fill,
            Stroke::new(1.0, border),
            StrokeKind::Inside,
        );
        let text_pos = Pos2::new(
            rect.center().x - galley.size().x * 0.5,
            rect.center().y - galley.size().y * 0.5,
        );
        painter.galley_with_override_text_color(text_pos, galley, fg);
    }

    if !tooltip.is_empty() {
        resp = resp.on_hover_text(tooltip);
    }
    resp
}

fn draw_tool_button_bg(painter: &egui::Painter, rect: Rect, active: bool, hovered: bool) {
    let (fill, stroke) = if active {
        (
            theme::ACCENT_BLUE,
            Stroke::new(1.0, Color32::from_rgb(112, 156, 220)),
        )
    } else if hovered {
        (theme::BG_HOVER, Stroke::new(1.0, theme::BORDER_STRONG))
    } else {
        (
            Color32::from_rgba_unmultiplied(48, 48, 48, 120),
            Stroke::new(1.0, Color32::TRANSPARENT),
        )
    };
    painter.rect_filled(rect, theme::CORNER_RADIUS_F32, fill);
    painter.rect_stroke(rect, theme::CORNER_RADIUS_F32, stroke, egui::StrokeKind::Inside);
}

fn draw_voxel_tool_icon(painter: &egui::Painter, rect: Rect, tool: VoxelEditTool, col: Color32) {
    let c = rect.center();
    let r = rect.width().min(rect.height()) * 0.44;
    let st = Stroke::new(1.6, col);

    match tool {
        VoxelEditTool::Place => {
            let pts = [
                Pos2::new(c.x, c.y - r),
                Pos2::new(c.x + r * 0.85, c.y - r * 0.45),
                Pos2::new(c.x + r * 0.85, c.y + r * 0.45),
                Pos2::new(c.x, c.y + r),
                Pos2::new(c.x - r * 0.85, c.y + r * 0.45),
                Pos2::new(c.x - r * 0.85, c.y - r * 0.45),
            ];
            painter.add(egui::Shape::closed_line(pts.to_vec(), st));
            let mid = Pos2::new(c.x, c.y);
            painter.line_segment([pts[5], mid], Stroke::new(1.2, col));
            painter.line_segment([pts[1], mid], Stroke::new(1.2, col));
            painter.line_segment([mid, pts[3]], Stroke::new(1.2, col));
            let p = Pos2::new(rect.right() - 2.0, rect.top() + 2.0);
            painter.line_segment(
                [p - Vec2::new(2.8, 0.0), p + Vec2::new(2.8, 0.0)],
                Stroke::new(1.5, col),
            );
            painter.line_segment(
                [p - Vec2::new(0.0, 2.8), p + Vec2::new(0.0, 2.8)],
                Stroke::new(1.5, col),
            );
        }
        VoxelEditTool::Break => {
            painter.rect_stroke(
                rect.shrink(2.0),
                2.0,
                Stroke::new(1.3, col),
                egui::StrokeKind::Inside,
            );
            painter.line_segment(
                [
                    Pos2::new(c.x - r * 0.55, c.y - r * 0.55),
                    Pos2::new(c.x + r * 0.55, c.y + r * 0.55),
                ],
                Stroke::new(1.8, theme::DANGER_RED),
            );
            painter.line_segment(
                [
                    Pos2::new(c.x + r * 0.55, c.y - r * 0.55),
                    Pos2::new(c.x - r * 0.55, c.y + r * 0.55),
                ],
                Stroke::new(1.8, theme::DANGER_RED),
            );
        }
        VoxelEditTool::Paint => {
            let handle_a = Pos2::new(c.x + r * 0.78, c.y - r * 0.78);
            let ferrule = Pos2::new(c.x - r * 0.1, c.y + r * 0.1);
            painter.line_segment([handle_a, ferrule], Stroke::new(2.2, col));
            let tip = vec![
                Pos2::new(c.x - r * 0.05, c.y - r * 0.15),
                Pos2::new(c.x + r * 0.18, c.y + r * 0.12),
                Pos2::new(c.x - r * 0.65, c.y + r * 0.75),
                Pos2::new(c.x - r * 0.72, c.y + r * 0.35),
            ];
            painter.add(egui::Shape::convex_polygon(tip, col, Stroke::NONE));
        }
        VoxelEditTool::BrushSphere => {
            painter.circle_stroke(c, r * 0.85, st);
            painter.circle_filled(c, r * 0.28, col);
            for ang in [0.0f32, FRAC_PI_2, PI, PI + FRAC_PI_2] {
                let p = c + Vec2::new(ang.cos(), ang.sin()) * (r * 0.85);
                painter.circle_filled(p, 1.8, col);
            }
        }
        VoxelEditTool::BoxFill => {
            let front = Rect::from_center_size(
                c + Vec2::new(-r * 0.18, r * 0.18),
                Vec2::splat(r * 1.15),
            );
            let back = Rect::from_center_size(
                c + Vec2::new(r * 0.24, -r * 0.24),
                Vec2::splat(r * 1.15),
            );
            painter.rect_stroke(
                back,
                1.0,
                Stroke::new(1.1, col.gamma_multiply(0.65)),
                egui::StrokeKind::Inside,
            );
            painter.rect_stroke(
                front,
                1.0,
                Stroke::new(1.5, col),
                egui::StrokeKind::Inside,
            );
            painter.line_segment([front.left_top(), back.left_top()], Stroke::new(1.1, col));
            painter.line_segment([front.right_top(), back.right_top()], Stroke::new(1.1, col));
            painter.line_segment(
                [front.right_bottom(), back.right_bottom()],
                Stroke::new(1.1, col),
            );
        }
        VoxelEditTool::Eyedropper => {
            let tip = Pos2::new(c.x - r * 0.78, c.y + r * 0.78);
            let mid = Pos2::new(c.x + r * 0.22, c.y - r * 0.22);
            let bulb = Pos2::new(c.x + r * 0.56, c.y - r * 0.56);
            painter.line_segment([tip, mid], Stroke::new(2.0, col));
            painter.line_segment(
                [mid + Vec2::new(-3.2, -3.2), mid + Vec2::new(3.2, 3.2)],
                Stroke::new(1.8, col),
            );
            painter.circle_filled(bulb, r * 0.34, col);
        }
        VoxelEditTool::Select => theme::paint_cursor_select(painter, rect, col),
        VoxelEditTool::Extrude => theme::paint_extrude(painter, rect, col),
        VoxelEditTool::WallLine => theme::paint_wall_line(painter, rect, col),
        VoxelEditTool::SchematicSelect | VoxelEditTool::SchematicPaste => {
            theme::paint_schematic(painter, rect, col);
        }
        VoxelEditTool::PlaceTrigger => theme::paint_trigger_volume(painter, rect, col),
    }
}

fn draw_first_person_icon(painter: &egui::Painter, rect: Rect, col: Color32) {
    let c = rect.center();
    let r = rect.width().min(rect.height()) * 0.44;
    let left = Pos2::new(c.x - r * 0.92, c.y);
    let right = Pos2::new(c.x + r * 0.92, c.y);
    let top_pts = [
        left,
        Pos2::new(c.x - r * 0.42, c.y - r * 0.52),
        Pos2::new(c.x + r * 0.42, c.y - r * 0.52),
        right,
    ];
    let bot_pts = [
        left,
        Pos2::new(c.x - r * 0.42, c.y + r * 0.52),
        Pos2::new(c.x + r * 0.42, c.y + r * 0.52),
        right,
    ];
    painter.add(egui::Shape::line(top_pts.to_vec(), Stroke::new(1.5, col)));
    painter.add(egui::Shape::line(bot_pts.to_vec(), Stroke::new(1.5, col)));
    painter.circle_filled(c, r * 0.30, col);
}

fn draw_hotbar(
    state: &mut StudioState,
    ctx: &egui::Context,
    viewport_painter: &egui::Painter,
    viewport_rect: Rect,
    vp_id: ViewportId,
) -> OverlayInteraction {
    let mut out = OverlayInteraction::default();
    let compact = viewport_rect.width() < 560.0;
    let slot_sz = if compact { 34.0 } else { 42.0 };
    let gap = 4.0;
    let side_w = 20.0;
    let pad = 5.0;
    let bar_w = pad * 2.0 + side_w * 2.0 + gap * 10.0 + slot_sz * 9.0;
    let bar_h = pad * 2.0 + slot_sz;

    let pos = Pos2::new(
        (viewport_rect.center().x - bar_w * 0.5).max(viewport_rect.left() + 8.0),
        viewport_rect.bottom() - bar_h - 10.0,
    );

    let area_resp = Area::new(Id::unique(("viewport_hotbar", vp_id)))
        .order(Order::Foreground)
        .fixed_pos(pos)
        .interactable(true)
        .show(ctx, |ui| {
            tshelf_frame()
                .inner_margin(egui::Margin::same(pad as i8))
                .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::splat(gap);

                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(0.0, 2.0);
                        let sub_h = ((slot_sz - 4.0) / 3.0).max(10.0);

                        let (up_r, up_resp) =
                            ui.allocate_exact_size(Vec2::new(side_w, sub_h), Sense::click());
                        draw_chevron(ui.painter(), up_r, true, up_resp.hovered());
                        if up_resp.clicked() {
                            state.cycle_hotbar_slot(-1);
                            out.consumed_pointer = true;
                        }
                        up_resp.on_hover_text("Previous hotbar slot");

                        let (dn_r, dn_resp) =
                            ui.allocate_exact_size(Vec2::new(side_w, sub_h), Sense::click());
                        draw_chevron(ui.painter(), dn_r, false, dn_resp.hovered());
                        if dn_resp.clicked() {
                            state.cycle_hotbar_slot(1);
                            out.consumed_pointer = true;
                        }
                        dn_resp.on_hover_text("Next hotbar slot");

                        let (gear_r, gear_resp) =
                            ui.allocate_exact_size(Vec2::new(side_w, sub_h), Sense::click());
                        draw_gear_icon(
                            ui.painter(),
                            gear_r,
                            state.hotbar_settings_open || gear_resp.hovered(),
                        );
                        if gear_resp.clicked() {
                            state.hotbar_settings_open = !state.hotbar_settings_open;
                            out.consumed_pointer = true;
                        }
                        gear_resp.on_hover_text("Hotbar options");
                    });

                    for idx in 0..9 {
                        let selected = state.selected_hotbar == idx;
                        let (slot_rect, resp) =
                            ui.allocate_exact_size(Vec2::splat(slot_sz), Sense::click());

                        let dnd_hover = resp.dnd_hover_payload::<BlockStateSpec>().is_some()
                            || resp.dnd_hover_payload::<String>().is_some();
                        if let Some(dropped) = resp.dnd_release_payload::<BlockStateSpec>() {
                            state.assign_hotbar_slot(idx, (*dropped).clone());
                            state.select_hotbar_slot(idx);
                            out.consumed_pointer = true;
                        } else if let Some(dropped_str) = resp.dnd_release_payload::<String>() {
                            let spec = BlockStateSpec::parse(dropped_str.as_str())
                                .unwrap_or_else(|_| BlockStateSpec::new(dropped_str.as_str()));
                            state.assign_hotbar_slot(idx, spec);
                            state.select_hotbar_slot(idx);
                            out.consumed_pointer = true;
                        }

                        let (fill, stroke) = if dnd_hover {
                            (
                                theme::ACCENT_BLUE_FILL,
                                Stroke::new(2.0, Color32::from_rgb(112, 156, 220)),
                            )
                        } else if selected {
                            (
                                theme::ACCENT_BLUE_FILL,
                                Stroke::new(2.0, theme::ACCENT_BLUE),
                            )
                        } else if resp.hovered() {
                            (theme::BG_HOVER, Stroke::new(1.0, theme::BORDER_STRONG))
                        } else {
                            (
                                Color32::from_rgba_unmultiplied(36, 36, 36, 220),
                                Stroke::new(1.0, theme::BORDER_SUBTLE),
                            )
                        };

                        ui.painter().rect_filled(slot_rect, theme::CORNER_RADIUS_F32, fill);
                        ui.painter().rect_stroke(
                            slot_rect,
                            theme::CORNER_RADIUS_F32,
                            stroke,
                            egui::StrokeKind::Inside,
                        );

                        if let Some(spec) = state.hotbar[idx].as_ref() {
                            draw_block_icon(
                                ui.painter(),
                                slot_rect.shrink(5.0),
                                &spec.id,
                                &state.block_icons,
                            );
                        }

                        ui.painter().text(
                            slot_rect.left_top() + Vec2::new(3.5, 2.0),
                            Align2::LEFT_TOP,
                            format!("{}", idx + 1),
                            FontId::monospace(9.5),
                            if selected {
                                Color32::WHITE
                            } else {
                                theme::TEXT_MUTED
                            },
                        );

                        if resp.clicked_by(egui::PointerButton::Primary) {
                            state.select_hotbar_slot(idx);
                            out.consumed_pointer = true;
                        } else if resp.clicked_by(egui::PointerButton::Secondary) {
                            state.hotbar[idx] = None;
                            out.consumed_pointer = true;
                        }
                        if resp.hovered() {
                            out.hovered_overlay = true;
                        }

                        let tip = match state.hotbar[idx].as_ref() {
                            Some(spec) => {
                                let state_line = if spec.props.is_empty() {
                                    spec.id.clone()
                                } else {
                                    spec.to_state_string()
                                };
                                format!(
                                    "Slot {} - {}\n{}\nClick or press {} to select\nDrag block here to replace | RMB clears",
                                    idx + 1,
                                    block_display_name(&spec.id),
                                    state_line,
                                    idx + 1
                                )
                            }
                            None => format!(
                                "Slot {} (Empty)\nDrag a block from Block Catalog here",
                                idx + 1
                            ),
                        };
                        resp.on_hover_text(tip);
                    }

                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(0.0, 4.0);
                        let sub_h = ((slot_sz - 4.0) * 0.5).max(14.0);

                        let (add_r, add_resp) =
                            ui.allocate_exact_size(Vec2::new(side_w, sub_h), Sense::click());
                        draw_plus_minus_icon(ui.painter(), add_r, true, add_resp.hovered());
                        if add_resp.clicked() {
                            let active = state.active_block_spec();
                            let idx = state.selected_hotbar;
                            state.assign_hotbar_slot(idx, active);
                            out.consumed_pointer = true;
                        }
                        add_resp.on_hover_text("Assign current active block to selected slot");

                        let (clr_r, clr_resp) =
                            ui.allocate_exact_size(Vec2::new(side_w, sub_h), Sense::click());
                        draw_plus_minus_icon(ui.painter(), clr_r, false, clr_resp.hovered());
                        if clr_resp.clicked() {
                            let idx = state.selected_hotbar;
                            state.hotbar[idx] = None;
                            out.consumed_pointer = true;
                        }
                        clr_resp.on_hover_text("Clear selected hotbar slot");
                    });
                });
            });
        });

    let bar_rect = area_resp.response.rect;

    // Quiet 1-line selected block display name pill centered cleanly just above the 9-slot hotbar
    let (label_text, label_col) = match state.hotbar[state.selected_hotbar].as_ref() {
        Some(spec) => (block_display_name(&spec.id), theme::TEXT_PRIMARY),
        None if !state.voxel.active_block_id.trim().is_empty() => (
            block_display_name(&state.voxel.active_block_id),
            theme::TEXT_SECONDARY,
        ),
        None => ("Empty Slot".to_string(), theme::TEXT_MUTED),
    };
    let label_galley = viewport_painter.layout_no_wrap(
        label_text,
        FontId::proportional(11.0),
        label_col,
    );
    let pill_size = label_galley.size() + Vec2::new(16.0, 6.0);
    let label_center_y = (bar_rect.top() - pill_size.y * 0.5 - 6.0).max(viewport_rect.top() + 18.0);
    let label_rect = Rect::from_center_size(Pos2::new(bar_rect.center().x, label_center_y), pill_size);
    viewport_painter.rect(
        label_rect,
        CornerRadius::same(theme::CHIP_RADIUS_U8),
        theme::BG_OVERLAY_PILL,
        Stroke::new(1.0, theme::BORDER_SUBTLE),
        StrokeKind::Inside,
    );
    viewport_painter.galley(
        Pos2::new(
            label_rect.center().x - label_galley.size().x * 0.5,
            label_rect.center().y - label_galley.size().y * 0.5,
        ),
        label_galley,
        label_col,
    );

    if let Some(pointer) = ctx.input(|i| i.pointer.hover_pos())
        && bar_rect.contains(pointer)
    {
        out.hovered_overlay = true;
        let scroll = ctx.input(|i| i.smooth_scroll_delta.y);
        if scroll.abs() > 1.0 {
            state.cycle_hotbar_slot(if scroll > 0.0 { -1 } else { 1 });
            out.consumed_pointer = true;
        }
    }

    if state.hotbar_settings_open {
        let pop_pos = Pos2::new(pos.x, (pos.y - 102.0).max(viewport_rect.top() + 8.0));
        let pop_resp = Area::new(Id::unique(("viewport_hotbar_settings_pop", vp_id)))
            .order(Order::Foreground)
            .fixed_pos(pop_pos)
            .show(ctx, |ui| {
                theme::overlay_pill_frame().show(ui, |ui| {
                    ui.set_min_width(160.0);
                    ui.strong("Hotbar");
                    if ui.button("Reset Default Blocks").clicked() {
                        state.hotbar = super::default_hotbar_slots();
                        state.select_hotbar_slot(0);
                        state.hotbar_settings_open = false;
                        out.consumed_pointer = true;
                    }
                    if ui.button("Clear All Slots").clicked() {
                        state.hotbar = std::array::from_fn(|_| None);
                        state.hotbar_settings_open = false;
                        out.consumed_pointer = true;
                    }
                });
            });
        if let Some(pointer) = ctx.input(|i| i.pointer.hover_pos())
            && pop_resp.response.rect.contains(pointer)
        {
            out.hovered_overlay = true;
        }
    }

    out
}

fn draw_chevron(painter: &egui::Painter, rect: Rect, up: bool, hovered: bool) {
    let col = if hovered {
        Color32::WHITE
    } else {
        theme::TEXT_SECONDARY
    };
    let c = rect.center();
    let dx = 4.2;
    let dy = if up { 2.4 } else { -2.4 };
    painter.line_segment(
        [Pos2::new(c.x - dx, c.y + dy), Pos2::new(c.x, c.y - dy)],
        Stroke::new(1.5, col),
    );
    painter.line_segment(
        [Pos2::new(c.x, c.y - dy), Pos2::new(c.x + dx, c.y + dy)],
        Stroke::new(1.5, col),
    );
}

fn draw_gear_icon(painter: &egui::Painter, rect: Rect, active: bool) {
    let col = if active {
        theme::ACCENT_BLUE
    } else {
        theme::TEXT_SECONDARY
    };
    let c = rect.center();
    painter.circle_stroke(c, 3.6, Stroke::new(1.4, col));
    for i in 0..6 {
        let a = i as f32 * (PI / 3.0);
        let p0 = c + Vec2::new(a.cos(), a.sin()) * 3.6;
        let p1 = c + Vec2::new(a.cos(), a.sin()) * 5.4;
        painter.line_segment([p0, p1], Stroke::new(1.3, col));
    }
}

fn draw_plus_minus_icon(painter: &egui::Painter, rect: Rect, is_plus: bool, hovered: bool) {
    let col = if hovered {
        if is_plus {
            Color32::from_rgb(112, 156, 220)
        } else {
            theme::DANGER_RED
        }
    } else {
        theme::TEXT_SECONDARY
    };
    let c = rect.center();
    painter.rect_stroke(
        Rect::from_center_size(c, Vec2::splat(13.0)),
        CornerRadius::same(3),
        Stroke::new(
            1.0,
            if hovered { col } else { theme::BORDER_SUBTLE },
        ),
        egui::StrokeKind::Inside,
    );
    painter.line_segment(
        [Pos2::new(c.x - 3.5, c.y), Pos2::new(c.x + 3.5, c.y)],
        Stroke::new(1.5, col),
    );
    if is_plus {
        painter.line_segment(
            [Pos2::new(c.x, c.y - 3.5), Pos2::new(c.x, c.y + 3.5)],
            Stroke::new(1.5, col),
        );
    }
}

fn draw_axis_gizmo(
    state: &mut StudioState,
    ctx: &egui::Context,
    viewport_rect: Rect,
    vp_id: ViewportId,
    binding: ViewportCameraBinding,
) -> OverlayInteraction {
    let mut out = OverlayInteraction::default();
    let radius = 34.0f32;
    let diam = radius * 2.0 + 4.0;
    let pos = Pos2::new(
        viewport_rect.right() - diam - 12.0,
        viewport_rect.top() + 10.0,
    );

    let (right, up, forward) = if binding == ViewportCameraBinding::DirectorTimeline {
        let pose = state.sequence.camera.sample(state.sequence.current_time);
        let fwd = (pose.target - pose.position).normalize_or_zero();
        let r = fwd.cross(Vec3::Y).normalize_or_zero();
        let r = if r.length_squared() < 1e-5 { Vec3::X } else { r };
        let u = r.cross(fwd).normalize_or_zero();
        (r, u, fwd)
    } else {
        state
            .viewport(vp_id)
            .map(|v| v.editor_camera.basis())
            .unwrap_or_else(|| state.active_camera().basis())
    };

    let arm_len = radius - 11.0;
    let endpoints = project_axis_endpoints(right, up, forward, arm_len);

    Area::new(Id::unique(("viewport_axis_gizmo", vp_id)))
        .order(Order::Foreground)
        .fixed_pos(pos)
        .interactable(true)
        .show(ctx, |ui| {
            let (gizmo_rect, resp) =
                ui.allocate_exact_size(Vec2::splat(diam), Sense::click_and_drag());
            let center = gizmo_rect.center();
            let pointer = ctx.input(|i| i.pointer.hover_pos());
            let in_circle = pointer.is_some_and(|p| p.distance(center) <= radius + 2.0);
            if in_circle || resp.dragged() {
                out.hovered_overlay = true;
            }

            let mut hovered_axis: Option<AxisView> = None;
            if let Some(p) = pointer {
                for &(axis, offset, _) in endpoints.iter().rev() {
                    let ep = center + offset;
                    let hit_r = if axis.is_positive() { 10.5 } else { 8.5 };
                    if p.distance(ep) <= hit_r {
                        hovered_axis = Some(axis);
                        break;
                    }
                }
            }

            if resp.dragged_by(egui::PointerButton::Primary) {
                let d = resp.drag_delta();
                if d.length_sq() > 0.01 {
                    state.active_viewport_id = vp_id;
                    if let Some(slot) = state.viewport_mut(vp_id) {
                        slot.camera_binding = ViewportCameraBinding::EditorPerspective;
                        slot.editor_camera.orbit(d.x * 1.15, d.y * 1.15);
                    }
                    out.consumed_pointer = true;
                }
            } else if resp.clicked_by(egui::PointerButton::Primary)
                && let Some(axis) = hovered_axis
            {
                state.active_viewport_id = vp_id;
                if let Some(slot) = state.viewport_mut(vp_id) {
                    slot.camera_binding = ViewportCameraBinding::EditorPerspective;
                    snap_camera_to_axis(&mut slot.editor_camera, axis);
                }
                state.status_message = format!("Camera View: {}", axis.view_name());
                out.consumed_pointer = true;
            }

            let painter = ui.painter();
            let bg_col = if in_circle || resp.dragged() {
                Color32::from_rgba_unmultiplied(30, 34, 42, 205)
            } else {
                Color32::from_rgba_unmultiplied(20, 23, 28, 155)
            };
            painter.circle_filled(center, radius, bg_col);
            painter.circle_stroke(
                center,
                radius,
                Stroke::new(
                    1.0,
                    if in_circle {
                        theme::BORDER_STRONG
                    } else {
                        Color32::from_rgba_unmultiplied(76, 84, 96, 120)
                    },
                ),
            );

            for (axis, offset, _) in endpoints {
                let ep = center + offset;
                let is_hov = hovered_axis == Some(axis);
                let col = axis.color();
                if axis.is_positive() {
                    painter.line_segment([center, ep], Stroke::new(2.0, col));
                    let r = if is_hov { 9.5 } else { 8.5 };
                    painter.circle_filled(ep, r, col);
                    if is_hov {
                        painter.circle_stroke(ep, r, Stroke::new(1.5, Color32::WHITE));
                    }
                    painter.text(
                        ep,
                        Align2::CENTER_CENTER,
                        axis.label(),
                        FontId::proportional(10.5),
                        Color32::WHITE,
                    );
                } else {
                    let r = if is_hov { 8.0 } else { 6.2 };
                    painter.circle_filled(ep, r, col);
                    painter.circle_stroke(
                        ep,
                        r,
                        Stroke::new(
                            if is_hov { 1.5 } else { 1.0 },
                            if is_hov {
                                Color32::WHITE
                            } else {
                                col.linear_multiply(1.35)
                            },
                        ),
                    );
                    if is_hov {
                        painter.text(
                            ep,
                            Align2::CENTER_CENTER,
                            axis.label(),
                            FontId::proportional(9.0),
                            Color32::WHITE,
                        );
                    }
                }
            }

            if let Some(axis) = hovered_axis {
                resp.on_hover_text(format!(
                    "Click: Snap to {} view\nDrag: Orbit camera",
                    axis.view_name()
                ));
            } else {
                resp.on_hover_text("Drag to orbit camera | Click axis to snap view");
            }
        });

    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::PRIMARY_VIEWPORT_ID;
    use crate::voxel_edit::VoxelHit;
    use glam::IVec3;

    #[test]
    fn viewport_contextual_status_pill_declutters_idle_and_shows_active_states() {
        let mut state = StudioState::default();
        state.set_workspace(Workspace::Animate);
        assert!(contextual_status_pill(&state, PRIMARY_VIEWPORT_ID).is_none());

        // Play Mode without recording shows no top-left pill
        state.enter_play_mode();
        assert!(contextual_status_pill(&state, PRIMARY_VIEWPORT_ID).is_none());

        // Active .mcpr recording shows concise REC pill
        state.telemetry.mcpr_recording = true;
        let (rec_text, _, _) =
            contextual_status_pill(&state, PRIMARY_VIEWPORT_ID).expect("REC .mcpr pill");
        assert_eq!(rec_text, "REC .mcpr");
        state.telemetry.mcpr_recording = false;

        // Active Flashback recording shows concise REC Flashback pill
        state.flash_recording = true;
        let (fb_text, _, _) =
            contextual_status_pill(&state, PRIMARY_VIEWPORT_ID).expect("REC Flashback pill");
        assert!(fb_text.starts_with("REC Flashback"));
        state.flash_recording = false;
        state.exit_play_mode();

        // First-Person Fly shows concise fly pill
        state.first_person_camera = true;
        let (fly_text, _, _) =
            contextual_status_pill(&state, PRIMARY_VIEWPORT_ID).expect("FP fly pill");
        assert!(fly_text.contains("First-Person Fly") && fly_text.contains("Esc exits"));
        state.first_person_camera = false;

        // Build Mode: Place with no hover stays quiet; hovering a block shows coordinate
        state.set_workspace(Workspace::Build);
        state.voxel.tool = VoxelEditTool::Place;
        state.voxel.hovered = None;
        assert!(contextual_status_pill(&state, PRIMARY_VIEWPORT_ID).is_none());

        state.voxel.hovered = Some(VoxelHit {
            block: IVec3::new(12, 63, -3),
            normal: IVec3::Y,
            adjacent: IVec3::new(12, 64, -3),
        });
        let (place_text, _, _) =
            contextual_status_pill(&state, PRIMARY_VIEWPORT_ID).expect("Place hover pill");
        assert_eq!(place_text, "Place · Stone Bricks @ (12, 64, -3)");

        // BrushSphere shows active radius
        state.voxel.tool = VoxelEditTool::BrushSphere;
        state.voxel.brush_radius = 3;
        state.voxel.hovered = None;
        let (brush_text, _, _) =
            contextual_status_pill(&state, PRIMARY_VIEWPORT_ID).expect("Brush pill");
        assert_eq!(brush_text, "Sculpt Brush · R=3");

        // BoxFill with start corner prompts for end corner
        state.voxel.tool = VoxelEditTool::BoxFill;
        state.voxel.box_anchor = Some(IVec3::new(0, 64, 0));
        let (box_text, _, _) =
            contextual_status_pill(&state, PRIMARY_VIEWPORT_ID).expect("BoxFill pill");
        assert_eq!(box_text, "Box Fill · Select end corner");

        // Select mode NEVER produces a sculpting status pill even when voxel.enabled == true
        state.voxel.enabled = true;
        state.voxel.tool = VoxelEditTool::Select;
        assert!(contextual_status_pill(&state, PRIMARY_VIEWPORT_ID).is_none());

        // Axis Lock shows concise Axis Lock pill
        state.gizmo.axis_lock = Some(crate::gizmo::GizmoAxis::X);
        let (axis_text, _, _) =
            contextual_status_pill(&state, PRIMARY_VIEWPORT_ID).expect("Axis Lock pill");
        assert_eq!(axis_text, "Axis Lock: X");
        state.gizmo.axis_lock = None;

        // Extrude, WallLine, SchematicPaste, SchematicSelect, and PlaceTrigger status pills
        state.voxel.tool = VoxelEditTool::Extrude;
        state.voxel.extrude_mode = ExtrudeMode::CoplanarRegion;
        state.voxel.extrude_depth = 4;
        state.voxel.hovered = Some(VoxelHit {
            block: IVec3::new(2, 64, -1),
            normal: IVec3::Y,
            adjacent: IVec3::new(2, 65, -1),
        });
        let (ext_text, _, _) =
            contextual_status_pill(&state, PRIMARY_VIEWPORT_ID).expect("Extrude pill");
        assert_eq!(ext_text, "Extrude (Region, d=4) · Stone Bricks @ (2, 64, -1)");

        state.voxel.tool = VoxelEditTool::WallLine;
        state.voxel.wall_height = 3;
        state.voxel.wall_anchor = Some(IVec3::new(0, 64, 0));
        state.voxel.hovered = None;
        let (wall_text, _, _) =
            contextual_status_pill(&state, PRIMARY_VIEWPORT_ID).expect("WallLine pill");
        assert_eq!(wall_text, "Wall (H=3) · Pick end point");

        state.voxel.tool = VoxelEditTool::SchematicPaste;
        state.voxel.schematic_rotation = 1;
        let (paste_text, _, _) =
            contextual_status_pill(&state, PRIMARY_VIEWPORT_ID).expect("SchematicPaste pill");
        assert_eq!(paste_text, "Paste: Stone Archway (90°)");

        state.voxel.tool = VoxelEditTool::PlaceTrigger;
        state.voxel.hovered = Some(VoxelHit {
            block: IVec3::new(4, 63, 7),
            normal: IVec3::Y,
            adjacent: IVec3::new(4, 64, 7),
        });
        let (trig_text, _, _) =
            contextual_status_pill(&state, PRIMARY_VIEWPORT_ID).expect("PlaceTrigger pill");
        assert_eq!(trig_text, "Place Trigger @ (4, 64, 7)");
    }

    #[test]
    fn viewport_overlays_flyout_and_hotbar_label_render_headlessly() {
        assert_eq!(tool_rail_button_size(640.0), 28.0);
        assert_eq!(tool_rail_button_size(560.0), 28.0);
        assert_eq!(tool_rail_button_size(520.0), 26.0);
        assert_eq!(tool_rail_button_size(480.0), 24.0);
        assert_eq!(tool_rail_button_size(320.0), 24.0);

        let ctx = egui::Context::default();
        theme::apply_theme(&ctx);
        let mut state = StudioState::default();
        state.set_workspace(Workspace::Build);
        state.voxel.enabled = true;

        let all_tools = [
            VoxelEditTool::Select,
            VoxelEditTool::Place,
            VoxelEditTool::Extrude,
            VoxelEditTool::WallLine,
            VoxelEditTool::BoxFill,
            VoxelEditTool::BrushSphere,
            VoxelEditTool::Paint,
            VoxelEditTool::Eyedropper,
            VoxelEditTool::Break,
            VoxelEditTool::SchematicPaste,
            VoxelEditTool::SchematicSelect,
            VoxelEditTool::PlaceTrigger,
        ];

        for height in [620.0f32, 500.0, 340.0] {
            let raw = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, height))),
                ..Default::default()
            };
            for tool in all_tools {
                state.voxel.tool = tool;
                state.voxel.box_anchor =
                    (tool == VoxelEditTool::BoxFill).then_some(IVec3::new(1, 64, 1));
                state.voxel.wall_anchor =
                    (tool == VoxelEditTool::WallLine).then_some(IVec3::new(0, 64, 0));
                if tool == VoxelEditTool::SchematicSelect {
                    state.voxel.schematic_pos1 = Some(IVec3::new(0, 64, 0));
                    state.voxel.schematic_pos2 = Some(IVec3::new(4, 67, 4));
                }
                let mut out = ctx.run_ui(raw.clone(), |ui| {
                    egui::CentralPanel::default().show(ui, |ui| {
                        let rect = ui.max_rect();
                        let _ = draw_viewport_overlays(&mut state, ui, rect, PRIMARY_VIEWPORT_ID);
                    });
                });
                out.textures_delta.clear();
            }
        }
    }
}
