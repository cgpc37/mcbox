//! Floating Viewport Overlays drawn inside a viewport canvas rect via `egui::Area` + `egui::Painter`:
//! - Left vertical voxel tool rail (Place, Break, Paint, Brush, Box Fill, Eyedropper, First-Person Fly)
//! - Bottom-centered 9-slot building hotbar (dark charcoal Studio style, zero fake Minecraft HUD)
//! - Top-right Blender-style XYZ axis orientation gizmo (per perspective viewport, click to snap, drag to orbit)
//! - Top-left status/hint pill
//! - Deterministic isometric cube fallback icon painter

use super::theme;
use super::workspace::Workspace;
use super::{StudioState, ViewportCameraBinding, ViewportId};
use crate::camera::EditorCamera;
use crate::voxel_edit::{DEFAULT_BLOCK_PALETTE, VoxelEditTool};
use egui::{Align2, Area, Color32, CornerRadius, FontId, Id, Order, Pos2, Rect, Sense, Stroke, Vec2};
use glam::Vec3;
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

    let show_tool_rail = !in_play
        && is_active
        && (state.workspace == Workspace::Build || state.voxel.enabled)
        && rect.width() >= 240.0
        && rect.height() >= 260.0;
    let show_hotbar = !in_play
        && is_active
        && (state.workspace == Workspace::Build || state.voxel.enabled)
        && rect.width() >= 410.0
        && rect.height() >= 180.0;
    let show_axis_gizmo = !in_play
        && matches!(
            binding,
            ViewportCameraBinding::EditorPerspective | ViewportCameraBinding::DirectorTimeline
        )
        && rect.width() >= 220.0
        && rect.height() >= 160.0;

    // 1. Top-left status/hint pill (skip in PlayInHorizon when an Objective card owns top-left)
    let hide_pill_for_objective = in_play
        && state.engine_overrides.should_draw_custom_hud()
        && state.ui_config.hud.show_objective
        && !state.ui_config.hud.objective_text.trim().is_empty();
    if !hide_pill_for_objective && rect.width() >= 180.0 {
        let right_reserve = if show_axis_gizmo { 104.0 } else { 16.0 };
        draw_status_pill(state, ui.painter(), rect, right_reserve, binding);
    }

    // 2. Top-right axis orientation gizmo
    if show_axis_gizmo {
        let gizmo_res = draw_axis_gizmo(state, ctx, rect, vp_id, binding);
        out.consumed_pointer |= gizmo_res.consumed_pointer;
        out.hovered_overlay |= gizmo_res.hovered_overlay;
    }

    // 3. Left vertical tool rail pill (Editor Build tools, active viewport only)
    if show_tool_rail {
        let rail_res = draw_tool_rail(state, ctx, rect, show_hotbar, vp_id);
        out.consumed_pointer |= rail_res.consumed_pointer;
        out.hovered_overlay |= rail_res.hovered_overlay;
    }

    // 4. Bottom-centered 9-slot building hotbar (Editor Build mode only)
    if show_hotbar {
        let hotbar_res = draw_hotbar(state, ctx, rect, vp_id);
        out.consumed_pointer |= hotbar_res.consumed_pointer;
        out.hovered_overlay |= hotbar_res.hovered_overlay;
    }

    out
}

fn draw_status_pill(
    state: &StudioState,
    painter: &egui::Painter,
    rect: Rect,
    right_reserve: f32,
    binding: ViewportCameraBinding,
) {
    let (text, text_col, dot_col) = if state.is_playing_experience() {
        if state.telemetry.mcpr_recording {
            (
                "REC (.mcpr) | Play in Horizon | Shift+F5 returns to Editor".to_string(),
                Color32::from_rgb(255, 196, 192),
                theme::DANGER_RED,
            )
        } else if state.flash_recording {
            (
                format!(
                    "REC Flashback ({:.1}s) | Play in Horizon | Shift+F5 Editor",
                    state.flash_clip.duration()
                ),
                Color32::from_rgb(255, 196, 192),
                theme::DANGER_RED,
            )
        } else {
            (
                "Play in Horizon | Shift+F5 returns to Studio Editor".to_string(),
                theme::TEXT_PRIMARY,
                theme::ACCENT_GREEN,
            )
        }
    } else if binding.is_ortho() {
        (
            format!("{} | Drag Pan  Scroll Zoom", binding.label()),
            theme::TEXT_PRIMARY,
            theme::CYAN,
        )
    } else if binding == ViewportCameraBinding::DirectorTimeline {
        (
            "Director Camera (Tab Orbit) | Click Bone  G Move  R Rotate  I Key".to_string(),
            theme::TEXT_PRIMARY,
            theme::AMBER,
        )
    } else if binding == ViewportCameraBinding::LiveMinecraftPlayer {
        (
            "Live Horizon Player View | Press F5 to Play in Horizon".to_string(),
            theme::TEXT_PRIMARY,
            theme::ACCENT_GREEN,
        )
    } else if state.first_person_camera {
        (
            "First-Person Fly — WASD/QE Move  Shift Fast  Drag Look  Scroll Zoom  Esc/F exits"
                .to_string(),
            theme::TEXT_PRIMARY,
            theme::ACCENT_GREEN,
        )
    } else if state.workspace == Workspace::Build && !state.voxel.enabled {
        (
            "Select/Move (V) | WASD/QE Fly  RMB Look  Scroll Zoom  G Move  R Rotate  Right-Click Insert"
                .to_string(),
            theme::TEXT_PRIMARY,
            theme::CYAN,
        )
    } else if state.workspace == Workspace::Build || state.voxel.enabled {
        let block = block_display_name(&state.voxel.active_block_id);
        let coord = state
            .voxel
            .hovered
            .map(|h| format!(" @ ({},{},{})", h.block.x, h.block.y, h.block.z))
            .unwrap_or_default();
        (
            format!(
                "{} | {}{} | WASD/QE Fly  RMB Look  Scroll Zoom  Right-Click Insert",
                short_tool_name(state.voxel.tool),
                block,
                coord
            ),
            theme::TEXT_PRIMARY,
            theme::ACCENT_GREEN,
        )
    } else if state.workspace == Workspace::Logic {
        (
            "Viewport Preview | Orbit Drag  Scroll Zoom".to_string(),
            theme::TEXT_SECONDARY,
            theme::CYAN,
        )
    } else if state.workspace == Workspace::Playtest {
        (
            "Playtest Ready | Press F5 or Play to enter real Horizon".to_string(),
            theme::TEXT_PRIMARY,
            theme::ACCENT_GREEN,
        )
    } else {
        (
            "Animate | Click Bone  Drag Gizmo  G Move  R Rotate  I Key  Space Play".to_string(),
            theme::TEXT_PRIMARY,
            theme::CYAN,
        )
    };

    let max_pill_w = (rect.width() - right_reserve - 24.0).max(80.0);
    let font = FontId::proportional(11.5);
    let mut display = text;
    let galley = {
        let g = painter.layout_no_wrap(display.clone(), font.clone(), text_col);
        if g.size().x + 28.0 > max_pill_w {
            while display.len() > 12 {
                display.pop();
                let candidate = format!("{}...", display.trim_end());
                let cg = painter.layout_no_wrap(candidate.clone(), font.clone(), text_col);
                if cg.size().x + 28.0 <= max_pill_w {
                    display = candidate;
                    break;
                }
            }
            painter.layout_no_wrap(display, font, text_col)
        } else {
            g
        }
    };

    let pill_pos = rect.left_top() + Vec2::new(12.0, 10.0);
    let pill_size = Vec2::new(galley.size().x + 24.0, galley.size().y + 10.0);
    let pill_rect = Rect::from_min_size(pill_pos, pill_size);

    painter.rect_filled(pill_rect, theme::CORNER_RADIUS_F32, theme::BG_OVERLAY_PILL);
    painter.rect_stroke(
        pill_rect,
        theme::CORNER_RADIUS_F32,
        Stroke::new(1.0, theme::BORDER_SUBTLE),
        egui::StrokeKind::Inside,
    );
    painter.circle_filled(
        Pos2::new(pill_rect.left() + 10.0, pill_rect.center().y),
        3.5,
        dot_col,
    );
    painter.galley(
        Pos2::new(
            pill_rect.left() + 18.0,
            pill_rect.center().y - galley.size().y * 0.5,
        ),
        galley,
        text_col,
    );
}

fn short_tool_name(tool: VoxelEditTool) -> &'static str {
    match tool {
        VoxelEditTool::Place => "Place",
        VoxelEditTool::Break => "Break",
        VoxelEditTool::Paint => "Paint",
        VoxelEditTool::BrushSphere => "Brush",
        VoxelEditTool::BoxFill => "Box Fill",
        VoxelEditTool::Eyedropper => "Eyedropper",
    }
}

fn draw_tool_rail(
    state: &mut StudioState,
    ctx: &egui::Context,
    viewport_rect: Rect,
    has_hotbar: bool,
    vp_id: ViewportId,
) -> OverlayInteraction {
    let mut out = OverlayInteraction::default();
    let compact = viewport_rect.height() < 410.0;
    let btn_sz = if compact { 26.0 } else { 32.0 };
    let gap = 4.0;
    let pad = 6.0;
    let rail_h = pad * 2.0 + btn_sz * 8.0 + gap * 7.0 + 14.0;
    let bottom_limit = if has_hotbar {
        viewport_rect.bottom() - 82.0
    } else {
        viewport_rect.bottom() - 12.0
    };
    let top_min = viewport_rect.top() + 46.0;
    let desired_top = (viewport_rect.center().y - rail_h * 0.5)
        .clamp(top_min, (bottom_limit - rail_h).max(top_min));
    let pos = Pos2::new(viewport_rect.left() + 12.0, desired_top);

    let area_resp = Area::new(Id::unique(("viewport_tool_rail", vp_id)))
        .order(Order::Foreground)
        .fixed_pos(pos)
        .interactable(true)
        .show(ctx, |ui| {
            theme::overlay_pill_frame().show(ui, |ui| {
                ui.spacing_mut().item_spacing = Vec2::splat(gap);

                // Select / Move 3D Objects toggle (V): 1-click switch between Block Sculpting and 3D Gizmos
                let select_active = !state.voxel.enabled;
                let (sel_rect, sel_resp) =
                    ui.allocate_exact_size(Vec2::splat(btn_sz), Sense::click());
                draw_tool_button_bg(ui.painter(), sel_rect, select_active, sel_resp.hovered());
                let sel_col = if select_active {
                    theme::ACCENT_GREEN_BRIGHT
                } else if sel_resp.hovered() {
                    Color32::WHITE
                } else {
                    theme::TEXT_SECONDARY
                };
                draw_select_move_icon(ui.painter(), sel_rect.shrink(5.0), sel_col);
                if sel_resp.clicked() {
                    state.enter_object_select_mode();
                    out.consumed_pointer = true;
                }
                if sel_resp.hovered() {
                    out.hovered_overlay = true;
                }
                sel_resp.on_hover_text(
                    "Select / Move Objects (V)\nClick & drag Lights, Actors, Triggers, Props or Entities in 3D",
                );

                let (top_sep, _) = ui.allocate_exact_size(Vec2::new(btn_sz, 5.0), Sense::hover());
                ui.painter().line_segment(
                    [
                        Pos2::new(top_sep.left() + 3.0, top_sep.center().y),
                        Pos2::new(top_sep.right() - 3.0, top_sep.center().y),
                    ],
                    Stroke::new(1.0, theme::BORDER_SUBTLE),
                );

                let tools: [(VoxelEditTool, &str, &str); 6] = [
                    (
                        VoxelEditTool::Place,
                        "Place Block",
                        "Place block on hovered face (Alt+1)",
                    ),
                    (
                        VoxelEditTool::Break,
                        "Break Block",
                        "Break hovered block to air (Alt+2)",
                    ),
                    (
                        VoxelEditTool::Paint,
                        "Paint / Replace",
                        "Replace hovered block in-place (Alt+3)",
                    ),
                    (
                        VoxelEditTool::BrushSphere,
                        "Sphere Brush",
                        "3D sphere brush — Shift+Click carves (Alt+4)",
                    ),
                    (
                        VoxelEditTool::BoxFill,
                        "Box Fill",
                        "Two-corner 3D box fill — Shift+Click carves (Alt+5)",
                    ),
                    (
                        VoxelEditTool::Eyedropper,
                        "Eyedropper",
                        "Pick block under cursor (Alt+6 or Alt+Click)",
                    ),
                ];

                for (tool, title, tip) in tools {
                    let active = state.voxel.enabled && state.voxel.tool == tool;
                    let (btn_rect, resp) =
                        ui.allocate_exact_size(Vec2::splat(btn_sz), Sense::click());
                    draw_tool_button_bg(ui.painter(), btn_rect, active, resp.hovered());
                    let icon_col = if active {
                        theme::ACCENT_GREEN_BRIGHT
                    } else if resp.hovered() {
                        Color32::WHITE
                    } else {
                        theme::TEXT_SECONDARY
                    };
                    draw_voxel_tool_icon(ui.painter(), btn_rect.shrink(5.0), tool, icon_col);
                    if resp.clicked() {
                        state.voxel.enabled = true;
                        state.voxel.tool = tool;
                        state.voxel.box_anchor = None;
                        state.status_message = format!("Tool: {title}");
                        out.consumed_pointer = true;
                    }
                    if resp.hovered() {
                        out.hovered_overlay = true;
                    }
                    resp.on_hover_text(format!("{title}\n{tip}"));
                }

                let (sep_rect, _) = ui.allocate_exact_size(Vec2::new(btn_sz, 5.0), Sense::hover());
                ui.painter().line_segment(
                    [
                        Pos2::new(sep_rect.left() + 3.0, sep_rect.center().y),
                        Pos2::new(sep_rect.right() - 3.0, sep_rect.center().y),
                    ],
                    Stroke::new(1.0, theme::BORDER_SUBTLE),
                );

                let fp_active = state.first_person_camera;
                let (fp_rect, fp_resp) =
                    ui.allocate_exact_size(Vec2::splat(btn_sz), Sense::click());
                draw_tool_button_bg(ui.painter(), fp_rect, fp_active, fp_resp.hovered());
                let fp_col = if fp_active {
                    theme::ACCENT_GREEN_BRIGHT
                } else if fp_resp.hovered() {
                    Color32::WHITE
                } else {
                    theme::TEXT_SECONDARY
                };
                draw_first_person_icon(ui.painter(), fp_rect.shrink(5.0), fp_col);
                if fp_resp.clicked() {
                    state.toggle_first_person_camera();
                    out.consumed_pointer = true;
                }
                if fp_resp.hovered() {
                    out.hovered_overlay = true;
                }
                fp_resp.on_hover_text("First-Person Fly (F)\nWASD fly & look; Esc or F exits");
            });
        });

    if let Some(pointer) = ctx.input(|i| i.pointer.hover_pos())
        && area_resp.response.rect.contains(pointer)
    {
        out.hovered_overlay = true;
    }
    out
}

fn draw_tool_button_bg(painter: &egui::Painter, rect: Rect, active: bool, hovered: bool) {
    let (fill, stroke) = if active {
        (
            theme::ACCENT_GREEN_FILL,
            Stroke::new(1.5, theme::ACCENT_GREEN),
        )
    } else if hovered {
        (theme::BG_HOVER, Stroke::new(1.0, theme::BORDER_STRONG))
    } else {
        (
            Color32::from_rgba_unmultiplied(40, 44, 52, 160),
            Stroke::new(1.0, Color32::TRANSPARENT),
        )
    };
    painter.rect_filled(rect, 5.0, fill);
    painter.rect_stroke(rect, 5.0, stroke, egui::StrokeKind::Inside);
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
            let p = Pos2::new(rect.right() - 2.5, rect.top() + 2.5);
            painter.line_segment(
                [p - Vec2::new(3.0, 0.0), p + Vec2::new(3.0, 0.0)],
                Stroke::new(1.6, theme::ACCENT_GREEN_BRIGHT),
            );
            painter.line_segment(
                [p - Vec2::new(0.0, 3.0), p + Vec2::new(0.0, 3.0)],
                Stroke::new(1.6, theme::ACCENT_GREEN_BRIGHT),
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
    }
}

fn draw_select_move_icon(painter: &egui::Painter, rect: Rect, col: Color32) {
    let c = rect.center();
    let r = rect.width().min(rect.height()) * 0.44;
    let st = Stroke::new(1.5, col);
    // Clean 4-way move gizmo crosshair icon
    painter.line_segment([Pos2::new(c.x - r, c.y), Pos2::new(c.x + r, c.y)], st);
    painter.line_segment([Pos2::new(c.x, c.y - r), Pos2::new(c.x, c.y + r)], st);
    let head = r * 0.34;
    // Top arrow
    painter.line_segment([Pos2::new(c.x, c.y - r), Pos2::new(c.x - head, c.y - r + head)], st);
    painter.line_segment([Pos2::new(c.x, c.y - r), Pos2::new(c.x + head, c.y - r + head)], st);
    // Bottom arrow
    painter.line_segment([Pos2::new(c.x, c.y + r), Pos2::new(c.x - head, c.y + r - head)], st);
    painter.line_segment([Pos2::new(c.x, c.y + r), Pos2::new(c.x + head, c.y + r - head)], st);
    // Left arrow
    painter.line_segment([Pos2::new(c.x - r, c.y), Pos2::new(c.x - r + head, c.y - head)], st);
    painter.line_segment([Pos2::new(c.x - r, c.y), Pos2::new(c.x - r + head, c.y + head)], st);
    // Right arrow
    painter.line_segment([Pos2::new(c.x + r, c.y), Pos2::new(c.x + r - head, c.y - head)], st);
    painter.line_segment([Pos2::new(c.x + r, c.y), Pos2::new(c.x + r - head, c.y + head)], st);
    painter.circle_filled(c, 2.0, col);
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
    viewport_rect: Rect,
    vp_id: ViewportId,
) -> OverlayInteraction {
    let mut out = OverlayInteraction::default();
    let compact = viewport_rect.width() < 560.0;
    let slot_sz = if compact { 34.0 } else { 42.0 };
    let gap = 4.0;
    let side_w = 20.0;
    let pad = 6.0;
    let bar_w = pad * 2.0 + side_w * 2.0 + gap * 10.0 + slot_sz * 9.0;
    let bar_h = pad * 2.0 + slot_sz;

    let pos = Pos2::new(
        (viewport_rect.center().x - bar_w * 0.5).max(viewport_rect.left() + 8.0),
        viewport_rect.bottom() - bar_h - 12.0,
    );

    let area_resp = Area::new(Id::unique(("viewport_hotbar", vp_id)))
        .order(Order::Foreground)
        .fixed_pos(pos)
        .interactable(true)
        .show(ctx, |ui| {
            theme::overlay_pill_frame().show(ui, |ui| {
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
                                theme::ACCENT_GREEN_FILL,
                                Stroke::new(2.0, theme::ACCENT_GREEN_BRIGHT),
                            )
                        } else if selected {
                            (
                                Color32::from_rgba_unmultiplied(54, 78, 48, 210),
                                Stroke::new(2.0, theme::ACCENT_GREEN),
                            )
                        } else if resp.hovered() {
                            (theme::BG_HOVER, Stroke::new(1.0, theme::BORDER_STRONG))
                        } else {
                            (
                                Color32::from_rgba_unmultiplied(32, 36, 42, 215),
                                Stroke::new(1.0, theme::BORDER_SUBTLE),
                            )
                        };

                        ui.painter().rect_filled(slot_rect, 5.0, fill);
                        ui.painter().rect_stroke(
                            slot_rect,
                            5.0,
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
                                theme::ACCENT_GREEN_BRIGHT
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
                                    "Slot {} — {}\n{}\nClick or press {} to select\nDrag block here to replace | RMB clears",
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
        let pop_pos = Pos2::new(pos.x, (pos.y - 92.0).max(viewport_rect.top() + 8.0));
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
        theme::ACCENT_GREEN_BRIGHT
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
        theme::ACCENT_GREEN_BRIGHT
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
            theme::ACCENT_GREEN_BRIGHT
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
