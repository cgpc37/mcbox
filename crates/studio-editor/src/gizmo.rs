//! Interactive 3D Viewport Picking (OBB raycast) and Blender/Godot-style Transform Gizmos
//! (Translate arrows, Rotate rings & Scale handles) rendered directly over any Perspective
//! or Orthographic 3D Viewport pane via `egui::Painter`.

use crate::ui::{
    Selection, StudioCommand, StudioState, ViewportCameraBinding, ViewportId,
};
use egui::{Color32, Pos2, Rect, Stroke, Vec2};
use glam::{Mat4, Quat, Vec3, Vec4};
use std::collections::BTreeMap;
use studio_cinematics::LightKind;
use studio_gameplay::InteractionKind;
use studio_rigging::{CustomBone, CustomModel};
use studio_timeline::BoneId;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GizmoMode {
    Translate,
    Rotate,
    Scale,
}

impl GizmoMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Translate => "Move",
            Self::Rotate => "Rotate",
            Self::Scale => "Scale",
        }
    }
}

/// Reference coordinate space for 3D gizmo axes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GizmoSpace {
    #[default]
    World,
    Local,
}

impl GizmoSpace {
    pub fn label(self) -> &'static str {
        match self {
            Self::World => "World",
            Self::Local => "Local",
        }
    }

    pub fn toggle(self) -> Self {
        match self {
            Self::World => Self::Local,
            Self::Local => Self::World,
        }
    }
}

/// Lifecycle events emitted by [`GizmoInteraction`] at drag boundaries so undo history
/// can capture clean before/after transactions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GizmoDragEvent {
    Began(String),
    Committed(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GizmoAxis {
    X,
    Y,
    Z,
}

impl GizmoAxis {
    pub const ALL: [Self; 3] = [Self::X, Self::Y, Self::Z];

    pub fn vec(self) -> Vec3 {
        match self {
            Self::X => Vec3::X,
            Self::Y => Vec3::Y,
            Self::Z => Vec3::Z,
        }
    }

    pub fn color(self, active: bool) -> Color32 {
        if active {
            return Color32::from_rgb(255, 235, 90);
        }
        match self {
            Self::X => Color32::from_rgb(245, 75, 75),
            Self::Y => Color32::from_rgb(80, 235, 95),
            Self::Z => Color32::from_rgb(75, 145, 255),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::X => "X",
            Self::Y => "Y",
            Self::Z => "Z",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SnapStep {
    Off,
    Pixel,   // 1/16 block = 0.0625
    Quarter, // 0.25 block
    Block,   // 1.0 block
}

impl SnapStep {
    pub const ALL: [Self; 4] = [Self::Off, Self::Pixel, Self::Quarter, Self::Block];

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Snap: Off",
            Self::Pixel => "Snap: 1px (1/16)",
            Self::Quarter => "Snap: 0.25",
            Self::Block => "Snap: 1 Block",
        }
    }

    pub fn snap_val(self, v: f32) -> f32 {
        let step = match self {
            Self::Off => return v,
            Self::Pixel => 1.0 / 16.0,
            Self::Quarter => 0.25,
            Self::Block => 1.0,
        };
        (v / step).round() * step
    }

    pub fn snap_deg(self, deg: f32) -> f32 {
        let step = match self {
            Self::Off => return deg,
            Self::Pixel => 1.0,
            Self::Quarter => 5.0,
            Self::Block => 15.0,
        };
        (deg / step).round() * step
    }
}

#[derive(Clone, Debug, Default)]
pub struct GizmoInteraction {
    pub hovered_axis: Option<GizmoAxis>,
    pub dragging: Option<ActiveDrag>,
    pub space: GizmoSpace,
    pub surface_snap_enabled: bool,
    /// Optional Blender-style active axis constraint (`X` / `Y` / `Z`).
    pub axis_lock: Option<GizmoAxis>,
    drag_events: Vec<GizmoDragEvent>,
}

impl GizmoInteraction {
    /// Toggles a Blender-style axis constraint (`X` / `Y` / `Z`). Pressing the same axis again clears it.
    pub fn toggle_axis_lock(&mut self, axis: GizmoAxis) {
        if self.axis_lock == Some(axis) {
            self.axis_lock = None;
        } else {
            self.axis_lock = Some(axis);
            if let Some(drag) = &mut self.dragging {
                drag.axis = axis;
                drag.axis_world = axis.vec();
            }
        }
    }

    /// Clears any active axis constraint.
    pub fn clear_axis_lock(&mut self) {
        self.axis_lock = None;
    }

    /// Drains and returns all pending [`GizmoDragEvent`]s emitted since the last call.
    pub fn take_drag_events(&mut self) -> Vec<GizmoDragEvent> {
        std::mem::take(&mut self.drag_events)
    }

    /// Starts an active gizmo drag and records [`GizmoDragEvent::Began`].
    pub fn begin_drag(&mut self, drag: ActiveDrag) {
        if let Some(prev) = self.dragging.take() {
            self.drag_events.push(GizmoDragEvent::Committed(prev.label));
        }
        self.drag_events
            .push(GizmoDragEvent::Began(drag.label.clone()));
        self.dragging = Some(drag);
    }

    /// Completes the active gizmo drag (if any) and records [`GizmoDragEvent::Committed`].
    pub fn finish_drag(&mut self) -> Option<ActiveDrag> {
        let finished = self.dragging.take()?;
        self.axis_lock = None;
        self.drag_events
            .push(GizmoDragEvent::Committed(finished.label.clone()));
        Some(finished)
    }
}

#[derive(Clone, Debug)]
pub struct ActiveDrag {
    pub viewport_id: ViewportId,
    pub axis: GizmoAxis,
    pub axis_world: Vec3,
    pub mode: GizmoMode,
    pub origin_world: Vec3,
    pub start_mouse: Pos2,
    pub start_value: Vec3,
    pub start_axis_t: f32,
    pub start_angle_rad: f32,
    pub last_delta_display: String,
    pub label: String,
}

/// Snaps `pos` onto a raycast surface `hit`, offsetting along `normal` (or `+Y` if omitted)
/// by `half_height`. Returns `pos` unchanged when `hit` is `None`.
pub fn surface_snap(pos: Vec3, hit: Option<Vec3>, normal: Option<Vec3>, half_height: f32) -> Vec3 {
    let Some(hit_pos) = hit else {
        return pos;
    };
    let dir = normal
        .map(Vec3::normalize_or_zero)
        .filter(|n| n.length_squared() > 1e-6)
        .unwrap_or(Vec3::Y);
    hit_pos + dir * half_height.max(0.0)
}

/// Projects a 3D world point to 2D viewport pixel coordinates (returns `None` if behind camera).
pub fn project_world_to_screen(view_proj: Mat4, rect: Rect, world: Vec3) -> Option<Pos2> {
    let clip: Vec4 = view_proj * world.extend(1.0);
    if clip.w <= 1e-4 {
        return None;
    }
    let ndc = clip.truncate() / clip.w;
    let x = rect.left() + (ndc.x * 0.5 + 0.5) * rect.width();
    let y = rect.top() + (0.5 - ndc.y * 0.5) * rect.height();
    Some(Pos2::new(x, y))
}

/// Unprojects a 2D viewport pixel position into a world-space ray `(origin, direction)` for both
/// perspective and orthographic view-projection matrices.
pub fn screen_to_world_ray(view_proj: Mat4, rect: Rect, screen: Pos2) -> (Vec3, Vec3) {
    let inv = view_proj.inverse();
    let nx = ((screen.x - rect.left()) / rect.width().max(1.0)) * 2.0 - 1.0;
    let ny = 1.0 - ((screen.y - rect.top()) / rect.height().max(1.0)) * 2.0;

    let near_h = inv * Vec4::new(nx, ny, 0.0, 1.0);
    let far_h = inv * Vec4::new(nx, ny, 1.0, 1.0);
    let near = near_h.truncate() / near_h.w.max(1e-6);
    let far = far_h.truncate() / far_h.w.max(1e-6);
    (near, (far - near).normalize_or_zero())
}

/// Ray vs Oriented Bounding Box intersection (returns distance along ray `t >= 0` if hit).
pub fn intersect_ray_obb(
    ray_origin: Vec3,
    ray_dir: Vec3,
    box_world_matrix: Mat4,
    box_size: Vec3,
) -> Option<f32> {
    let inv = box_world_matrix.inverse();
    let lo = inv.transform_point3(ray_origin);
    let ld = inv.transform_vector3(ray_dir);
    let half = box_size * 0.5;

    let mut tmin = f32::NEG_INFINITY;
    let mut tmax = f32::INFINITY;

    for i in 0..3 {
        let o = lo[i];
        let d = ld[i];
        let h = half[i];
        if d.abs() < 1e-6 {
            if o < -h || o > h {
                return None;
            }
        } else {
            let inv_d = 1.0 / d;
            let mut t1 = (-h - o) * inv_d;
            let mut t2 = (h - o) * inv_d;
            if t1 > t2 {
                std::mem::swap(&mut t1, &mut t2);
            }
            tmin = tmin.max(t1);
            tmax = tmax.min(t2);
            if tmin > tmax {
                return None;
            }
        }
    }
    if tmax < 0.0 {
        return None;
    }
    Some(if tmin >= 0.0 { tmin } else { tmax })
}

/// Ray vs Sphere intersection (returns closest non-negative distance along ray `t >= 0` if hit).
pub fn intersect_ray_sphere(
    ray_origin: Vec3,
    ray_dir: Vec3,
    center: Vec3,
    radius: f32,
) -> Option<f32> {
    let dir_len_sq = ray_dir.length_squared();
    if dir_len_sq < 1e-8 || radius <= 0.0 {
        return None;
    }
    let oc = ray_origin - center;
    let b = oc.dot(ray_dir);
    let c = oc.length_squared() - radius * radius;
    let disc = b * b - dir_len_sq * c;
    if disc < 0.0 {
        return None;
    }
    let sqrt_d = disc.sqrt();
    let t0 = (-b - sqrt_d) / dir_len_sq;
    let t1 = (-b + sqrt_d) / dir_len_sq;
    if t0 >= 0.0 {
        Some(t0)
    } else if t1 >= 0.0 {
        Some(t1)
    } else {
        None
    }
}

/// Closest parameter `s` along line `line_origin + s * line_dir` to a ray `(ray_origin, ray_dir)`.
fn closest_point_on_axis(
    line_origin: Vec3,
    line_dir: Vec3,
    ray_origin: Vec3,
    ray_dir: Vec3,
) -> Option<f32> {
    let w0 = line_origin - ray_origin;
    let a = line_dir.dot(line_dir);
    let b = line_dir.dot(ray_dir);
    let c = ray_dir.dot(ray_dir);
    let d = line_dir.dot(w0);
    let e = ray_dir.dot(w0);
    let denom = a * c - b * b;
    if denom.abs() < 1e-5 {
        return None;
    }
    Some((b * e - c * d) / denom)
}

fn dist_point_to_segment(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let len2 = ab.length_sq();
    if len2 < 1e-4 {
        return p.distance(a);
    }
    let t = ((p - a).dot(ab) / len2).clamp(0.0, 1.0);
    let proj = a + ab * t;
    p.distance(proj)
}

/// Draws interactive 3D gizmos + scene object handles over viewport `vp_id` and handles picking/dragging.
/// Returns `true` if the gizmo consumed pointer input (so orbit/pan or voxel sculpting shouldn't fire).
pub fn draw_and_interact_gizmos(
    state: &mut StudioState,
    ui: &egui::Ui,
    rect: Rect,
    response: &egui::Response,
    vp_id: ViewportId,
) -> bool {
    draw_and_interact_gizmos_ex(state, ui, rect, response, vp_id, true)
}

/// Extended entry point controlling whether bare primary clicks run 3D object picking.
///
/// When `allow_click_pick` is `false` (for example in Build workspace while voxel sculpting is enabled
/// without `Alt` held), gizmo handles (`GizmoAxis`) remain interactive and consume drags/clicks, while
/// clicking empty viewport pixels passes through to voxel placement/breaking.
pub fn draw_and_interact_gizmos_ex(
    state: &mut StudioState,
    ui: &egui::Ui,
    rect: Rect,
    response: &egui::Response,
    vp_id: ViewportId,
    allow_click_pick: bool,
) -> bool {
    draw_and_interact_gizmos_with_helpers(state, ui, rect, response, vp_id, allow_click_pick, true)
}

/// Full entry point separating **3D Selection + Active Transform Gizmo** (always interactive in
/// Editor Mode!) from **Scene Helper Markers** (`show_scene_helpers`: light diamonds, emitter
/// orbs, trigger dots when not selected).
pub fn draw_and_interact_gizmos_with_helpers(
    state: &mut StudioState,
    ui: &egui::Ui,
    rect: Rect,
    response: &egui::Response,
    vp_id: ViewportId,
    allow_click_pick: bool,
    show_scene_helpers: bool,
) -> bool {
    let aspect = (rect.width() / rect.height().max(1.0)).max(0.01);
    let t = state.sequence.current_time;

    let (view_proj, eye_pos, camera_binding, ortho_half_height) = {
        let slot = state
            .viewport(vp_id)
            .unwrap_or_else(|| state.active_viewport());
        let (vp, eye) = slot.view_proj(&state.sequence, &state.telemetry, aspect);
        (vp, eye, slot.camera_binding, slot.ortho_half_height)
    };
    let is_director = camera_binding == ViewportCameraBinding::DirectorTimeline;

    let painter = ui.painter().with_clip_rect(rect);

    // 1. Draw clickable 3D markers for IK targets, Dynamic Lights, Particle Emitters & Triggers
    //    (decorative world helpers respect `show_scene_helpers`, while 3D click picking & the
    //    active selected object's transform gizmo ALWAYS stay interactive!)
    let ik_handles = if show_scene_helpers {
        draw_scene_handles(state, &painter, view_proj, rect, t)
    } else {
        Vec::new()
    };

    // 2. Determine active gizmo pivot & supported mode for current Selection
    let Some((pivot_world, allowed_modes, current_value)) =
        active_gizmo_target(state, t, is_director)
    else {
        if allow_click_pick {
            return handle_click_pick(state, rect, response, view_proj, &ik_handles, is_director);
        }
        return false;
    };

    let effective_mode = allowed_modes.resolve(state.gizmo_mode);
    let local_rot = selection_local_rotation(state, t);
    let gizmo_space = state.gizmo.space;
    let axis_lock = state.gizmo.axis_lock;

    let gizmo_world_len = if camera_binding.is_ortho() {
        (ortho_half_height * 0.24).max(0.6)
    } else {
        (pivot_world - eye_pos).length().max(0.8) * 0.16
    };

    // Draw subtle Blender-style full axis guide line when an axis constraint (`X` / `Y` / `Z`) is active
    if let Some(locked) = axis_lock {
        let dir = axis_world_dir(locked, gizmo_space, local_rot);
        let span = gizmo_world_len * 18.0;
        if let (Some(a), Some(b)) = (
            project_world_to_screen(view_proj, rect, pivot_world - dir * span),
            project_world_to_screen(view_proj, rect, pivot_world + dir * span),
        ) {
            let c = locked.color(false);
            let guide_col = Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), 155);
            painter.line_segment([a, b], Stroke::new(1.5, guide_col));
        }
    }

    // 3. Draw Translate arrows, Rotate rings, or Scale handles & perform hit-testing
    let mouse_pos = if response.hovered()
        || state
            .gizmo
            .dragging
            .as_ref()
            .is_some_and(|d| d.viewport_id == vp_id)
    {
        ui.input(|i| i.pointer.hover_pos())
    } else {
        None
    };
    let mut hovered_axis = None;
    let drag_in_this_vp = state
        .gizmo
        .dragging
        .as_ref()
        .filter(|d| d.viewport_id == vp_id);

    if let Some(pivot_screen) = project_world_to_screen(view_proj, rect, pivot_world) {
        match effective_mode {
            GizmoMode::Translate => {
                let mut best_dist = 13.0f32;
                for axis in GizmoAxis::ALL {
                    let axis_dir = axis_world_dir(axis, gizmo_space, local_rot);
                    let tip_world = pivot_world + axis_dir * gizmo_world_len;
                    if let Some(tip_screen) = project_world_to_screen(view_proj, rect, tip_world) {
                        // Skip degenerate axes pointing straight out of an ortho view plane
                        if pivot_screen.distance(tip_screen) < 4.0 {
                            continue;
                        }
                        if let Some(mp) = mouse_pos {
                            let d = dist_point_to_segment(mp, pivot_screen, tip_screen);
                            if d < best_dist {
                                best_dist = d;
                                hovered_axis = Some(axis);
                            }
                        }
                        let active = drag_in_this_vp.is_some_and(|d| d.axis == axis)
                            || axis_lock == Some(axis)
                            || (drag_in_this_vp.is_none()
                                && axis_lock.is_none()
                                && hovered_axis == Some(axis));
                        let dimmed = axis_lock.is_some_and(|l| l != axis);
                        let col = if dimmed {
                            axis.color(false).gamma_multiply(0.35)
                        } else {
                            axis.color(active)
                        };
                        let stroke_w = if active { 3.5 } else { 2.5 };
                        painter.line_segment([pivot_screen, tip_screen], Stroke::new(stroke_w, col));

                        let dir = (tip_screen - pivot_screen).normalized();
                        let perp = Vec2::new(-dir.y, dir.x);
                        let head_len = 11.0;
                        let head_w = 5.0;
                        let base = tip_screen - dir * head_len;
                        let arrow = vec![
                            tip_screen,
                            base + perp * head_w,
                            base - perp * head_w,
                        ];
                        painter.add(egui::Shape::convex_polygon(arrow, col, Stroke::NONE));
                        painter.text(
                            tip_screen + dir * 10.0,
                            egui::Align2::CENTER_CENTER,
                            axis.label(),
                            egui::FontId::monospace(11.0),
                            col,
                        );
                    }
                }
                painter.circle_filled(pivot_screen, 4.0, Color32::WHITE);
                painter.circle_stroke(pivot_screen, 4.0, Stroke::new(1.0, Color32::BLACK));
            }
            GizmoMode::Rotate => {
                let ring_radius = gizmo_world_len * 0.85;
                let segments = 36usize;
                let mut best_dist = 10.0f32;
                let mut rings: [(GizmoAxis, Vec<Pos2>); 3] = [
                    (GizmoAxis::X, Vec::new()),
                    (GizmoAxis::Y, Vec::new()),
                    (GizmoAxis::Z, Vec::new()),
                ];

                for (axis, pts) in &mut rings {
                    let (u_base, v_base) = match axis {
                        GizmoAxis::X => (Vec3::Y, Vec3::Z),
                        GizmoAxis::Y => (Vec3::X, Vec3::Z),
                        GizmoAxis::Z => (Vec3::X, Vec3::Y),
                    };
                    let (u_vec, v_vec) = match gizmo_space {
                        GizmoSpace::World => (u_base, v_base),
                        GizmoSpace::Local => (
                            (local_rot * u_base).normalize_or_zero(),
                            (local_rot * v_base).normalize_or_zero(),
                        ),
                    };
                    for i in 0..=segments {
                        let a = (i as f32 / segments as f32) * std::f32::consts::TAU;
                        let p = pivot_world + (u_vec * a.cos() + v_vec * a.sin()) * ring_radius;
                        if let Some(sp) = project_world_to_screen(view_proj, rect, p) {
                            pts.push(sp);
                        }
                    }
                    if let Some(mp) = mouse_pos {
                        for w in pts.windows(2) {
                            let d = dist_point_to_segment(mp, w[0], w[1]);
                            if d < best_dist {
                                best_dist = d;
                                hovered_axis = Some(*axis);
                            }
                        }
                    }
                }

                for (axis, pts) in rings {
                    if pts.len() < 2 {
                        continue;
                    }
                    let active = drag_in_this_vp.is_some_and(|d| d.axis == axis)
                        || axis_lock == Some(axis)
                        || (drag_in_this_vp.is_none()
                            && axis_lock.is_none()
                            && hovered_axis == Some(axis));
                    let dimmed = axis_lock.is_some_and(|l| l != axis);
                    let col = if dimmed {
                        axis.color(false).gamma_multiply(0.35)
                    } else {
                        axis.color(active)
                    };
                    let stroke_w = if active { 3.2 } else { 2.0 };
                    painter.add(egui::Shape::line(pts, Stroke::new(stroke_w, col)));
                }
                painter.circle_filled(pivot_screen, 3.5, Color32::WHITE);
            }
            GizmoMode::Scale => {
                let mut best_dist = 13.0f32;
                for axis in GizmoAxis::ALL {
                    let axis_dir = axis_world_dir(axis, gizmo_space, local_rot);
                    let tip_world = pivot_world + axis_dir * gizmo_world_len;
                    if let Some(tip_screen) = project_world_to_screen(view_proj, rect, tip_world) {
                        if pivot_screen.distance(tip_screen) < 4.0 {
                            continue;
                        }
                        if let Some(mp) = mouse_pos {
                            let d = dist_point_to_segment(mp, pivot_screen, tip_screen);
                            if d < best_dist {
                                best_dist = d;
                                hovered_axis = Some(axis);
                            }
                        }
                        let active = drag_in_this_vp.is_some_and(|d| d.axis == axis)
                            || axis_lock == Some(axis)
                            || (drag_in_this_vp.is_none()
                                && axis_lock.is_none()
                                && hovered_axis == Some(axis));
                        let dimmed = axis_lock.is_some_and(|l| l != axis);
                        let col = if dimmed {
                            axis.color(false).gamma_multiply(0.35)
                        } else {
                            axis.color(active)
                        };
                        let stroke_w = if active { 3.5 } else { 2.5 };
                        painter.line_segment([pivot_screen, tip_screen], Stroke::new(stroke_w, col));

                        let box_size = if active { 10.5 } else { 8.5 };
                        let handle_rect =
                            Rect::from_center_size(tip_screen, Vec2::splat(box_size));
                        painter.rect_filled(handle_rect, 1.5, col);
                        painter.rect_stroke(
                            handle_rect,
                            1.5,
                            Stroke::new(1.0, Color32::BLACK),
                            egui::StrokeKind::Outside,
                        );
                        let dir = (tip_screen - pivot_screen).normalized();
                        painter.text(
                            tip_screen + dir * 11.0,
                            egui::Align2::CENTER_CENTER,
                            axis.label(),
                            egui::FontId::monospace(11.0),
                            col,
                        );
                    }
                }
                let center_rect = Rect::from_center_size(pivot_screen, Vec2::splat(7.0));
                painter.rect_filled(center_rect, 1.0, Color32::WHITE);
                painter.rect_stroke(
                    center_rect,
                    1.0,
                    Stroke::new(1.0, Color32::BLACK),
                    egui::StrokeKind::Outside,
                );
            }
        }
    }

    if response.hovered() {
        state.gizmo.hovered_axis = hovered_axis;
    }

    // 4. Begin / Continue / Finish gizmo drag with Primary Mouse Button
    let primary_pressed = ui.input(|i| i.pointer.primary_pressed());
    let primary_down = ui.input(|i| i.pointer.primary_down());

    let start_axis = axis_lock.or(hovered_axis);
    if primary_pressed
        && response.hovered()
        && let Some(axis) = start_axis
        && (hovered_axis.is_some() || axis_lock.is_some())
        && let Some(mp) = mouse_pos
    {
        let axis_world = axis_world_dir(axis, gizmo_space, local_rot);
        let (ro, rd) = screen_to_world_ray(view_proj, rect, mp);
        let start_axis_t = closest_point_on_axis(pivot_world, axis_world, ro, rd).unwrap_or(0.0);
        let pivot_sp = project_world_to_screen(view_proj, rect, pivot_world).unwrap_or(mp);
        let start_angle_rad = (mp.y - pivot_sp.y).atan2(mp.x - pivot_sp.x);
        let drag_label = gizmo_drag_label(state, effective_mode);
        state.gizmo.begin_drag(ActiveDrag {
            viewport_id: vp_id,
            axis,
            axis_world,
            mode: effective_mode,
            origin_world: pivot_world,
            start_mouse: mp,
            start_value: current_value,
            start_axis_t,
            start_angle_rad,
            last_delta_display: String::new(),
            label: drag_label,
        });
        state.sequence.playing = false;
        return true;
    }

    if !primary_down && state.gizmo.dragging.is_some() {
        state.gizmo.finish_drag();
    }

    if let Some(mut drag) = state
        .gizmo
        .dragging
        .clone()
        .filter(|d| d.viewport_id == vp_id)
    {
        if let Some(mp) = ui.input(|i| i.pointer.interact_pos()) {
            match drag.mode {
                GizmoMode::Translate => {
                    let (ro, rd) = screen_to_world_ray(view_proj, rect, mp);
                    if let Some(cur_t) =
                        closest_point_on_axis(drag.origin_world, drag.axis_world, ro, rd)
                    {
                        let raw_delta = cur_t - drag.start_axis_t;
                        let delta = if matches!(state.selection, Selection::WorldBlock(_)) {
                            raw_delta.round()
                        } else {
                            state.snap_step.snap_val(raw_delta)
                        };
                        let mut new_pos = drag.start_value + drag.axis_world * delta;
                        let mut snapped_surface = false;
                        if state.gizmo.surface_snap_enabled
                            && !matches!(state.selection, Selection::WorldBlock(_))
                            && state.last_raycast_world_pos.is_some()
                        {
                            let normal = state
                                .voxel
                                .hovered
                                .map(|h| h.normal.as_vec3())
                                .or(Some(Vec3::Y));
                            let hh = selection_half_height(state.selection);
                            new_pos =
                                surface_snap(new_pos, state.last_raycast_world_pos, normal, hh);
                            snapped_surface = true;
                        }
                        apply_gizmo_value(state, t, GizmoMode::Translate, new_pos);
                        drag.last_delta_display = if snapped_surface {
                            format!("{}: {:+.2} blk [Snap]", drag.axis.label(), delta)
                        } else if matches!(state.selection, Selection::WorldBlock(_)) {
                            format!("{}: {:+.0} blk", drag.axis.label(), delta)
                        } else {
                            format!("{}: {:+.2} blk", drag.axis.label(), delta)
                        };
                    }
                }
                GizmoMode::Rotate => {
                    let pivot_sp = project_world_to_screen(view_proj, rect, drag.origin_world)
                        .unwrap_or(drag.start_mouse);
                    let cur_angle = (mp.y - pivot_sp.y).atan2(mp.x - pivot_sp.x);
                    let mut diff = cur_angle - drag.start_angle_rad;
                    if diff > std::f32::consts::PI {
                        diff -= std::f32::consts::TAU;
                    } else if diff < -std::f32::consts::PI {
                        diff += std::f32::consts::TAU;
                    }
                    let delta_deg = state.snap_step.snap_deg(diff.to_degrees());
                    let new_rot = compute_rotated_value(
                        state.selection,
                        drag.start_value,
                        drag.axis,
                        drag.axis_world,
                        delta_deg,
                    );
                    apply_gizmo_value(state, t, GizmoMode::Rotate, new_rot);
                    drag.last_delta_display =
                        format!("Rot {}: {:+.1}°", drag.axis.label(), delta_deg);
                }
                GizmoMode::Scale => {
                    let (ro, rd) = screen_to_world_ray(view_proj, rect, mp);
                    if let Some(cur_t) =
                        closest_point_on_axis(drag.origin_world, drag.axis_world, ro, rd)
                    {
                        let raw_delta = cur_t - drag.start_axis_t;
                        let delta = state.snap_step.snap_val(raw_delta);
                        let new_scale = drag.start_value + drag.axis.vec() * delta;
                        apply_gizmo_value(state, t, GizmoMode::Scale, new_scale);
                        drag.last_delta_display =
                            format!("Scale {}: {:+.2}", drag.axis.label(), delta);
                    }
                }
            }
            painter.text(
                mp + Vec2::new(16.0, -14.0),
                egui::Align2::LEFT_CENTER,
                &drag.last_delta_display,
                egui::FontId::monospace(12.0),
                Color32::from_rgb(255, 240, 110),
            );
        }
        state.gizmo.dragging = Some(drag);
        return true;
    }

    // 5. Click-to-select 3D objects if user clicked without dragging
    let picked = if allow_click_pick {
        handle_click_pick(state, rect, response, view_proj, &ik_handles, is_director)
    } else {
        false
    };
    hovered_axis.is_some() || picked
}

fn draw_scene_handles(
    state: &StudioState,
    painter: &egui::Painter,
    view_proj: Mat4,
    rect: Rect,
    t: f64,
) -> Vec<(usize, BoneId, Vec3, Pos2)> {
    // 1. Clickable magenta 3D diamond handles for active 2-Bone IK targets
    let mut ik_handles: Vec<(usize, BoneId, Vec3, Pos2)> = Vec::new();
    for (actor_idx, rig) in state.sequence.actors.iter().enumerate() {
        for bone in BoneId::ALL {
            if rig.is_ik_enabled(bone) {
                let target = rig.ik_target_at(bone, t);
                if let Some(sp) = project_world_to_screen(view_proj, rect, target) {
                    let is_sel = state.selection
                        == Selection::IkTarget {
                            actor: actor_idx,
                            bone,
                        };
                    let col = if is_sel {
                        Color32::from_rgb(255, 235, 80)
                    } else {
                        Color32::from_rgb(245, 75, 220)
                    };
                    let r = if is_sel { 8.5 } else { 6.5 };
                    draw_diamond(painter, sp, r, col, Stroke::new(1.5, Color32::BLACK));
                    painter.text(
                        sp + Vec2::new(10.0, -8.0),
                        egui::Align2::LEFT_CENTER,
                        format!("IK {}", bone.label()),
                        egui::FontId::monospace(10.5),
                        col,
                    );
                    ik_handles.push((actor_idx, bone, target, sp));
                }
            }
        }
    }

    // 2. Dynamic Lights (diamond bulb + spotlight direction beam)
    for (idx, light) in state.cinematics.lighting.lights.iter().enumerate() {
        let light_pos = state
            .evaluate_light_world_pose(idx, t as f32)
            .map(|(p, _)| p)
            .unwrap_or(light.position);
        let Some(sp) = project_world_to_screen(view_proj, rect, light_pos) else {
            continue;
        };
        let is_sel = state.selection == Selection::SceneLight(idx);
        let [r_f, g_f, b_f] = light.effective_rgb();
        let fill = if light.enabled {
            Color32::from_rgb(
                (r_f * 255.0).round() as u8,
                (g_f * 255.0).round() as u8,
                (b_f * 255.0).round() as u8,
            )
        } else {
            Color32::from_rgb(95, 100, 110)
        };
        let stroke = if is_sel {
            Stroke::new(2.0, Color32::from_rgb(255, 235, 90))
        } else {
            Stroke::new(1.3, Color32::from_rgb(22, 24, 30))
        };
        let rad = if is_sel { 8.5 } else { 6.0 };
        draw_diamond(painter, sp, rad, fill, stroke);

        if let Some(dir) = light.kind.normalized_direction() {
            let tip = light_pos + dir * 2.2;
            if let Some(tip_sp) = project_world_to_screen(view_proj, rect, tip) {
                let beam_col = if is_sel {
                    Color32::from_rgba_unmultiplied(255, 235, 90, 220)
                } else {
                    Color32::from_rgba_unmultiplied(fill.r(), fill.g(), fill.b(), 150)
                };
                painter.line_segment([sp, tip_sp], Stroke::new(1.6, beam_col));
            }
        }

        if is_sel {
            painter.text(
                sp + Vec2::new(11.0, -9.0),
                egui::Align2::LEFT_CENTER,
                format!("[{}] {}", light.kind.short_badge(), light.name),
                egui::FontId::monospace(10.5),
                Color32::from_rgb(255, 240, 140),
            );
        }
    }

    // 3. Particle Emitters (4-point spark / circle marker)
    for (idx, emitter) in state.cinematics.lighting.emitters.iter().enumerate() {
        let emitter_pos = state
            .evaluate_particle_world_pose(idx, t as f32)
            .map(|(p, _)| p)
            .unwrap_or(emitter.position);
        let Some(sp) = project_world_to_screen(view_proj, rect, emitter_pos) else {
            continue;
        };
        let is_sel = state.selection == Selection::ParticleEmitter(idx);
        let [r_f, g_f, b_f] = emitter.color_rgb;
        let col = if emitter.enabled {
            Color32::from_rgb(
                (r_f.clamp(0.0, 1.0) * 255.0).round() as u8,
                (g_f.clamp(0.0, 1.0) * 255.0).round() as u8,
                (b_f.clamp(0.0, 1.0) * 255.0).round() as u8,
            )
        } else {
            Color32::from_rgb(100, 105, 118)
        };
        let r = if is_sel { 7.5 } else { 5.5 };
        painter.circle_filled(sp, r * 0.55, col);
        painter.circle_stroke(
            sp,
            r,
            Stroke::new(
                if is_sel { 2.0 } else { 1.3 },
                if is_sel {
                    Color32::from_rgb(255, 235, 90)
                } else {
                    col
                },
            ),
        );
        if is_sel {
            painter.text(
                sp + Vec2::new(10.0, -8.0),
                egui::Align2::LEFT_CENTER,
                format!("[FX] {}", emitter.name),
                egui::FontId::monospace(10.5),
                Color32::from_rgb(255, 220, 145),
            );
        }
    }

    // 3b. 3D Minecraft Item Props (cyan-emerald square/diamond handle + active label)
    for (idx, prop) in state.item_props.iter().enumerate() {
        let prop_pos = state
            .evaluate_item_prop_world_pose(idx, t as f32)
            .map(|(p, _)| p)
            .unwrap_or(prop.position);
        let Some(sp) = project_world_to_screen(view_proj, rect, prop_pos) else {
            continue;
        };
        let is_sel = state.selection == Selection::ItemProp(idx);
        let attached = prop.parent_track.is_attached_at(t as f32);
        let fill = if attached {
            Color32::from_rgb(76, 224, 198)
        } else {
            Color32::from_rgb(92, 188, 248)
        };
        let stroke = if is_sel {
            Stroke::new(2.0, Color32::from_rgb(255, 235, 90))
        } else {
            Stroke::new(1.3, Color32::from_rgb(22, 24, 30))
        };
        draw_diamond(painter, sp, if is_sel { 7.5 } else { 5.0 }, fill, stroke);
        if is_sel {
            painter.text(
                sp + Vec2::new(10.0, -8.0),
                egui::Align2::LEFT_CENTER,
                format!("[ITEM] {}", prop.name),
                egui::FontId::monospace(10.5),
                Color32::from_rgb(176, 236, 255),
            );
        }
    }

    // 4. WorldInteraction Triggers (marker + radius ring when selected)
    for (idx, inter) in state.npc_world.interactions.iter().enumerate() {
        let Some(sp) = project_world_to_screen(view_proj, rect, inter.position) else {
            continue;
        };
        let is_sel = state.selection == Selection::Interaction(idx);
        let base_col = match inter.kind {
            InteractionKind::ZoneTrigger => Color32::from_rgb(72, 210, 245),
            InteractionKind::NpcTalk { .. } => Color32::from_rgb(98, 224, 112),
            InteractionKind::InspectPoint | InteractionKind::PickupItem { .. } => {
                Color32::from_rgb(245, 188, 72)
            }
            InteractionKind::CommandTrigger { .. } => Color32::from_rgb(
                inter.color_rgb[0],
                inter.color_rgb[1],
                inter.color_rgb[2],
            ),
        };
        let stroke = if is_sel {
            Stroke::new(2.0, Color32::from_rgb(255, 235, 90))
        } else {
            Stroke::new(1.4, base_col)
        };
        let r = if is_sel { 8.0 } else { 6.0 };
        painter.rect_stroke(
            Rect::from_center_size(sp, Vec2::splat(r * 2.0)),
            3.0,
            stroke,
            egui::StrokeKind::Inside,
        );
        painter.circle_filled(sp, 2.8, base_col);

        if is_sel {
            let wire_col = Color32::from_rgba_unmultiplied(
                base_col.r(),
                base_col.g(),
                base_col.b(),
                195,
            );
            if let Some(box_sz) = inter.box_size {
                let h = box_sz.max(Vec3::splat(0.5)) * 0.5;
                let corners = [
                    inter.position + Vec3::new(-h.x, -h.y, -h.z),
                    inter.position + Vec3::new(h.x, -h.y, -h.z),
                    inter.position + Vec3::new(h.x, -h.y, h.z),
                    inter.position + Vec3::new(-h.x, -h.y, h.z),
                    inter.position + Vec3::new(-h.x, h.y, -h.z),
                    inter.position + Vec3::new(h.x, h.y, -h.z),
                    inter.position + Vec3::new(h.x, h.y, h.z),
                    inter.position + Vec3::new(-h.x, h.y, h.z),
                ];
                let proj: [Option<Pos2>; 8] =
                    corners.map(|c| project_world_to_screen(view_proj, rect, c));
                for &(a, b) in &[
                    (0, 1),
                    (1, 2),
                    (2, 3),
                    (3, 0),
                    (4, 5),
                    (5, 6),
                    (6, 7),
                    (7, 4),
                    (0, 4),
                    (1, 5),
                    (2, 6),
                    (3, 7),
                ] {
                    if let (Some(pa), Some(pb)) = (proj[a], proj[b]) {
                        painter.line_segment([pa, pb], Stroke::new(1.5, wire_col));
                    }
                }
            } else {
                // Draw wireframe horizontal radius circle in world space
                let segs = 32usize;
                let mut ring_pts = Vec::with_capacity(segs + 1);
                let rad = inter.radius.max(0.25);
                for i in 0..=segs {
                    let a = (i as f32 / segs as f32) * std::f32::consts::TAU;
                    let wp = inter.position + Vec3::new(a.cos() * rad, 0.0, a.sin() * rad);
                    if let Some(p2) = project_world_to_screen(view_proj, rect, wp) {
                        ring_pts.push(p2);
                    }
                }
                if ring_pts.len() >= 2 {
                    painter.add(egui::Shape::line(ring_pts, Stroke::new(1.5, wire_col)));
                }
            }
            painter.text(
                sp + Vec2::new(11.0, -9.0),
                egui::Align2::LEFT_CENTER,
                format!("[{}] {}", inter.kind.label(), inter.label),
                egui::FontId::monospace(10.5),
                base_col,
            );
        }
    }

    ik_handles
}

fn draw_diamond(painter: &egui::Painter, center: Pos2, r: f32, fill: Color32, stroke: Stroke) {
    let diamond = vec![
        Pos2::new(center.x, center.y - r),
        Pos2::new(center.x + r, center.y),
        Pos2::new(center.x, center.y + r),
        Pos2::new(center.x - r, center.y),
    ];
    painter.add(egui::Shape::convex_polygon(diamond, fill, stroke));
}

fn selection_half_height(selection: Selection) -> f32 {
    match selection {
        Selection::SceneLight(_) => 0.5,
        Selection::ParticleEmitter(_) => 0.35,
        Selection::ItemProp(_) => 0.25,
        _ => 0.0,
    }
}

fn selection_local_rotation(state: &StudioState, t: f64) -> Quat {
    match state.selection {
        Selection::CustomModel(idx) => state
            .evaluate_custom_model_world_pose(idx, t as f32)
            .map(|(_, rot)| studio_timeline::euler_deg_to_quat(rot))
            .unwrap_or(Quat::IDENTITY),
        Selection::ItemProp(idx) => state
            .evaluate_item_prop_world_pose(idx, t as f32)
            .map(|(_, rot)| studio_timeline::euler_deg_to_quat(rot))
            .unwrap_or(Quat::IDENTITY),
        Selection::ActorBone { actor, bone } => state
            .sequence
            .actors
            .get(actor)
            .and_then(|rig| {
                let (_, bones) = rig.evaluate_full(t);
                bones
                    .into_iter()
                    .find(|b| b.id == bone)
                    .map(|b| Quat::from_mat4(&b.world_matrix).normalize())
            })
            .unwrap_or(Quat::IDENTITY),
        Selection::LiveEntity(id) => state
            .telemetry
            .entities
            .iter()
            .find(|e| e.id == id)
            .map(|e| Quat::from_rotation_y(-e.yaw.to_radians()))
            .unwrap_or(Quat::IDENTITY),
        Selection::SceneLight(idx) => state
            .cinematics
            .lighting
            .lights
            .get(idx)
            .and_then(|l| l.kind.normalized_direction())
            .map(|dir| Quat::from_rotation_arc(-Vec3::Y, dir))
            .unwrap_or(Quat::IDENTITY),
        _ => Quat::IDENTITY,
    }
}

fn axis_world_dir(axis: GizmoAxis, space: GizmoSpace, local_rot: Quat) -> Vec3 {
    match space {
        GizmoSpace::World => axis.vec(),
        GizmoSpace::Local => {
            let v = (local_rot * axis.vec()).normalize_or_zero();
            if v.length_squared() < 1e-6 {
                axis.vec()
            } else {
                v
            }
        }
    }
}

fn gizmo_drag_label(state: &StudioState, mode: GizmoMode) -> String {
    let verb = mode.label();
    let target = match state.selection {
        Selection::WorldStage => "World".to_string(),
        Selection::DirectorCamera => "Director Camera".to_string(),
        Selection::TriggerZone => state.sequence.trigger.name.clone(),
        Selection::SceneLight(idx) => state
            .cinematics
            .lighting
            .lights
            .get(idx)
            .map(|l| l.name.clone())
            .unwrap_or_else(|| format!("Light #{idx}")),
        Selection::ParticleEmitter(idx) => state
            .cinematics
            .lighting
            .emitters
            .get(idx)
            .map(|e| e.name.clone())
            .unwrap_or_else(|| format!("Emitter #{idx}")),
        Selection::Interaction(idx) => state
            .npc_world
            .interactions
            .get(idx)
            .map(|i| i.label.clone())
            .unwrap_or_else(|| format!("Interaction #{idx}")),
        Selection::CustomModel(idx) => state
            .custom_models
            .get(idx)
            .map(|m| m.model.name.clone())
            .unwrap_or_else(|| format!("Model #{idx}")),
        Selection::LiveEntity(id) => format!("Entity #{id}"),
        Selection::IkTarget { actor, bone } => state
            .sequence
            .actors
            .get(actor)
            .map(|r| format!("{} IK {}", r.name, bone.label()))
            .unwrap_or_else(|| format!("IK {}", bone.label())),
        Selection::ActorBone { actor, bone } => state
            .sequence
            .actors
            .get(actor)
            .map(|r| format!("{} {}", r.name, bone.label()))
            .unwrap_or_else(|| bone.label().to_string()),
        Selection::WorldBlock(pos) => format!("Block ({}, {}, {})", pos.x, pos.y, pos.z),
        Selection::AudioClip(id) => state
            .sequence
            .audio_clip_by_id(id)
            .map(|c| format!("Audio {}", c.name))
            .unwrap_or_else(|| format!("Audio #{id}")),
        Selection::AudioTrack(id) => format!("Audio Track #{id}"),
        Selection::ItemProp(idx) => state
            .item_props
            .get(idx)
            .map(|p| p.name.clone())
            .unwrap_or_else(|| format!("Item Prop #{idx}")),
    };
    format!("{verb} {target}")
}

fn compute_rotated_value(
    selection: Selection,
    start_value: Vec3,
    axis: GizmoAxis,
    axis_world: Vec3,
    delta_deg: f32,
) -> Vec3 {
    if matches!(selection, Selection::SceneLight(_)) {
        let start_dir = start_value.normalize_or_zero();
        let base = if start_dir.length_squared() < 1e-6 {
            -Vec3::Y
        } else {
            start_dir
        };
        let rot_axis = if axis_world.length_squared() > 1e-6 {
            axis_world.normalize()
        } else {
            axis.vec()
        };
        let q = Quat::from_axis_angle(rot_axis, delta_deg.to_radians());
        let rotated = (q * base).normalize_or_zero();
        if rotated.length_squared() < 1e-6 {
            -Vec3::Y
        } else {
            rotated
        }
    } else {
        let mut new_rot = start_value;
        match axis {
            GizmoAxis::X => {
                new_rot.x = (start_value.x + delta_deg).clamp(-180.0, 180.0);
            }
            GizmoAxis::Y => {
                new_rot.y = (start_value.y + delta_deg).clamp(-180.0, 180.0);
            }
            GizmoAxis::Z => {
                new_rot.z = (start_value.z + delta_deg).clamp(-180.0, 180.0);
            }
        }
        new_rot
    }
}

/// Applies an incremental axis drag (blocks for Translate, degrees for Rotate, units for Scale)
/// to the active selection using `state.snap_step`, returning `true` when the selection has an
/// active gizmo target. Emits [`GizmoDragEvent::Began`] and [`GizmoDragEvent::Committed`].
pub fn drag_gizmo_axis_delta(
    state: &mut StudioState,
    t: f64,
    axis: GizmoAxis,
    mode: GizmoMode,
    raw_delta: f32,
) -> bool {
    let prev_mode = state.gizmo_mode;
    state.gizmo_mode = mode;
    let Some((pivot_world, allowed, start_value)) = active_gizmo_target(state, t, false) else {
        state.gizmo_mode = prev_mode;
        return false;
    };
    let effective_mode = allowed.resolve(mode);
    let local_rot = selection_local_rotation(state, t);
    let axis_world = axis_world_dir(axis, state.gizmo.space, local_rot);
    let drag_label = gizmo_drag_label(state, effective_mode);

    state.gizmo.begin_drag(ActiveDrag {
        viewport_id: state.active_viewport_id,
        axis,
        axis_world,
        mode: effective_mode,
        origin_world: pivot_world,
        start_mouse: Pos2::ZERO,
        start_value,
        start_axis_t: 0.0,
        start_angle_rad: 0.0,
        last_delta_display: String::new(),
        label: drag_label,
    });

    let new_val = match effective_mode {
        GizmoMode::Translate => {
            let delta = state.snap_step.snap_val(raw_delta);
            start_value + axis_world * delta
        }
        GizmoMode::Rotate => {
            let delta_deg = state.snap_step.snap_deg(raw_delta);
            compute_rotated_value(state.selection, start_value, axis, axis_world, delta_deg)
        }
        GizmoMode::Scale => {
            let delta = state.snap_step.snap_val(raw_delta);
            start_value + axis.vec() * delta
        }
    };
    apply_gizmo_value(state, t, effective_mode, new_val);
    state.gizmo.finish_drag();
    true
}

fn handle_click_pick(
    state: &mut StudioState,
    rect: Rect,
    response: &egui::Response,
    view_proj: Mat4,
    ik_handles: &[(usize, BoneId, Vec3, Pos2)],
    is_director: bool,
) -> bool {
    if !response.clicked_by(egui::PointerButton::Primary) {
        return false;
    }
    let Some(click_pos) = response.interact_pointer_pos() else {
        return false;
    };

    // Priority 1: Screen-space IK Target diamond handles (within 14px)
    for &(actor, bone, _, sp) in ik_handles {
        if click_pos.distance(sp) <= 14.0 {
            state.selection = Selection::IkTarget { actor, bone };
            state.gizmo_mode = GizmoMode::Translate;
            state.status_message = format!("Selected IK Target: {}", bone.label());
            return true;
        }
    }

    pick_in_viewport(state, rect, view_proj, click_pos, is_director).is_some()
}

/// Picks any 3D scene object under `click_pos` inside `rect` using exact 3D ray intersection:
/// - IK Targets (screen-space 14px handles)
/// - Director Camera handle (when `!is_director`)
/// - Dynamic `SceneLight` diamonds (`0.85³` hit box) -> selects `Selection::SceneLight(idx)` & syncs `selected_light`
/// - `ParticleEmitter` origins (`0.8³` hit box) -> selects `Selection::ParticleEmitter(idx)`
/// - `WorldInteraction` triggers (sphere hit test at `interaction.position`) -> selects `Selection::Interaction(idx)`
/// - `TriggerZone`, `ActorBone`, `CustomModel`, and `LiveEntity(u32)`
pub fn pick_in_viewport(
    state: &mut StudioState,
    rect: Rect,
    view_proj: Mat4,
    click_pos: Pos2,
    is_director: bool,
) -> Option<Selection> {
    let t = state.sequence.current_time;

    // Priority 1: Screen-space IK Target diamond handles (within 14px)
    for (actor_idx, rig) in state.sequence.actors.iter().enumerate() {
        for bone in BoneId::ALL {
            if rig.is_ik_enabled(bone) {
                let target = rig.ik_target_at(bone, t);
                if let Some(sp) = project_world_to_screen(view_proj, rect, target)
                    && click_pos.distance(sp) <= 14.0
                {
                    let sel = Selection::IkTarget {
                        actor: actor_idx,
                        bone,
                    };
                    state.selection = sel;
                    state.gizmo_mode = GizmoMode::Translate;
                    state.status_message = format!("Selected IK Target: {}", bone.label());
                    return Some(sel);
                }
            }
        }
    }

    // Priority 2: Director Camera handle when not looking through the Director camera
    if !is_director {
        let cam_pose = state.sequence.camera.sample(t);
        if let Some(sp) = project_world_to_screen(view_proj, rect, cam_pose.position)
            && click_pos.distance(sp) <= 18.0
        {
            state.selection = Selection::DirectorCamera;
            state.gizmo_mode = GizmoMode::Translate;
            state.status_message = "Selected: Director Camera".to_string();
            return Some(Selection::DirectorCamera);
        }
    }

    // Priority 3: Exact 3D ray vs OBB / sphere across Lights, Emitters, Interactions, Triggers,
    // Actors, Blockbench models, and live Horizon entities
    let (ro, rd) = screen_to_world_ray(view_proj, rect, click_pos);
    let mut best_hit: Option<(f32, Selection, String)> = None;

    for (idx, light) in state.cinematics.lighting.lights.iter().enumerate() {
        let light_pos = state
            .evaluate_light_world_pose(idx, t as f32)
            .map(|(p, _)| p)
            .unwrap_or(light.position);
        let mat = Mat4::from_translation(light_pos);
        if let Some(dist) = intersect_ray_obb(ro, rd, mat, Vec3::splat(0.85))
            && best_hit.as_ref().is_none_or(|(d, _, _)| dist < *d)
        {
            best_hit = Some((
                dist,
                Selection::SceneLight(idx),
                format!("Light :: {}", light.name),
            ));
        }
    }

    for (idx, emitter) in state.cinematics.lighting.emitters.iter().enumerate() {
        let emitter_pos = state
            .evaluate_particle_world_pose(idx, t as f32)
            .map(|(p, _)| p)
            .unwrap_or(emitter.position);
        let mat = Mat4::from_translation(emitter_pos);
        if let Some(dist) = intersect_ray_obb(ro, rd, mat, Vec3::splat(0.8))
            && best_hit.as_ref().is_none_or(|(d, _, _)| dist < *d)
        {
            best_hit = Some((
                dist,
                Selection::ParticleEmitter(idx),
                format!("Emitter :: {}", emitter.name),
            ));
        }
    }

    for (idx, prop) in state.item_props.iter().enumerate() {
        let (prop_pos, _) = state
            .evaluate_item_prop_world_pose(idx, t as f32)
            .unwrap_or((prop.position, prop.rotation_deg));
        let ext = Vec3::splat((0.65 * prop.scale).clamp(0.45, 2.5));
        if let Some(dist) = intersect_ray_obb(ro, rd, Mat4::from_translation(prop_pos), ext)
            && best_hit.as_ref().is_none_or(|(d, _, _)| dist < *d)
        {
            best_hit = Some((
                dist,
                Selection::ItemProp(idx),
                format!("Item Prop :: {}", prop.name),
            ));
        }
    }

    for (idx, inter) in state.npc_world.interactions.iter().enumerate() {
        let hit_dist = if let Some(box_sz) = inter.box_size {
            intersect_ray_obb(
                ro,
                rd,
                Mat4::from_translation(inter.position),
                box_sz.clamp(Vec3::splat(0.6), Vec3::splat(8.0)),
            )
        } else {
            let hit_radius = inter.radius.clamp(0.55, 1.25);
            intersect_ray_sphere(ro, rd, inter.position, hit_radius)
        };
        if let Some(dist) = hit_dist
            && best_hit.as_ref().is_none_or(|(d, _, _)| dist < *d)
        {
            best_hit = Some((
                dist,
                Selection::Interaction(idx),
                format!("Trigger :: {}", inter.label),
            ));
        }
    }

    if state.overlays.show_trigger_zone {
        let trig_mat = Mat4::from_translation(state.sequence.trigger.center);
        if let Some(dist) = intersect_ray_obb(ro, rd, trig_mat, Vec3::splat(0.85))
            && best_hit.as_ref().is_none_or(|(d, _, _)| dist < *d)
        {
            best_hit = Some((
                dist,
                Selection::TriggerZone,
                format!("Trigger Zone :: {}", state.sequence.trigger.name),
            ));
        }
    }

    for (actor_idx, rig) in state.sequence.actors.iter().enumerate() {
        let (meshes, _) = rig.evaluate_full(t);
        for part in meshes {
            if part.is_overlay {
                continue;
            }
            if let Some(dist) = intersect_ray_obb(ro, rd, part.world_matrix, part.size * 1.12)
                && best_hit.as_ref().is_none_or(|(d, _, _)| dist < *d)
            {
                best_hit = Some((
                    dist,
                    Selection::ActorBone {
                        actor: actor_idx,
                        bone: part.bone,
                    },
                    format!("{} :: {}", rig.name, part.bone.label()),
                ));
            }
        }
    }

    let no_ov = BTreeMap::new();
    for (idx, placed) in state.custom_models.iter().enumerate() {
        let (model_pos, model_rot) = state
            .evaluate_custom_model_world_pose(idx, t as f32)
            .unwrap_or((placed.position, placed.rotation_deg));
        for cube in placed.model.evaluate(model_pos, model_rot, &no_ov) {
            if let Some(dist) = intersect_ray_obb(ro, rd, cube.world_matrix, cube.size * 1.08)
                && best_hit.as_ref().is_none_or(|(d, _, _)| dist < *d)
            {
                best_hit = Some((
                    dist,
                    Selection::CustomModel(idx),
                    format!("Blockbench :: {}", placed.model.name),
                ));
            }
        }
    }

    for ent in &state.telemetry.entities {
        let box_mat = Mat4::from_translation(ent.pos + Vec3::new(0.0, 0.9, 0.0));
        if let Some(dist) = intersect_ray_obb(ro, rd, box_mat, Vec3::new(0.95, 1.9, 0.95))
            && best_hit.as_ref().is_none_or(|(d, _, _)| dist < *d)
        {
            let label = ent
                .custom_name
                .as_deref()
                .filter(|s| !s.is_empty())
                .unwrap_or(&ent.kind);
            best_hit = Some((
                dist,
                Selection::LiveEntity(ent.id),
                format!("Live Entity :: {label} (#{})", ent.id),
            ));
        }
    }

    if let Some((_, sel, label)) = best_hit {
        state.selection = sel;
        state.selection_set.set_only(sel);
        state.selected_block_id = None;
        match sel {
            Selection::LiveEntity(id) => {
                state.telemetry.selected_entity_id = Some(id);
            }
            Selection::SceneLight(idx) => {
                state.cinematics.lighting.selected_light = Some(idx);
            }
            _ => {}
        }
        // Keep the user's active gizmo mode whenever the selected object supports it
        // (prevents trapping the user when switching Rotate <-> Move <-> Scale!).
        let (can_move, can_rotate, can_scale) = allowed_modes_for_selection(state);
        let current_supported = match state.gizmo_mode {
            GizmoMode::Translate => can_move,
            GizmoMode::Rotate => can_rotate,
            GizmoMode::Scale => can_scale,
        };
        if !current_supported {
            if matches!(sel, Selection::ActorBone { bone, .. } if bone != BoneId::Root)
                && can_rotate
            {
                state.gizmo_mode = GizmoMode::Rotate;
            } else if can_move {
                state.gizmo_mode = GizmoMode::Translate;
            } else if can_rotate {
                state.gizmo_mode = GizmoMode::Rotate;
            } else if can_scale {
                state.gizmo_mode = GizmoMode::Scale;
            }
        }
        state.status_message = format!(
            "Selected in 3D: {label} — drag RGB gizmo ({}) or press G Move / R Rotate / T Scale",
            state.gizmo_mode.label()
        );
        Some(sel)
    } else if let Some(hit) = state.hovered_world_block {
        // Fallback: clicking any real Minecraft block selects it for 3D gizmo movement & inspection!
        let sel = Selection::WorldBlock(hit.block);
        state.selection = sel;
        state.selection_set.set_only(sel);
        state.gizmo_mode = GizmoMode::Translate;
        state.status_message = format!(
            "Selected Block ({}, {}, {}) — drag X/Y/Z arrows to move, Del to break",
            hit.block.x, hit.block.y, hit.block.z
        );
        Some(sel)
    } else {
        None
    }
}

#[derive(Clone, Copy)]
struct AllowedModes {
    translate: bool,
    rotate: bool,
    scale: bool,
}

impl AllowedModes {
    const TRANSLATE_ONLY: Self = Self {
        translate: true,
        rotate: false,
        scale: false,
    };
    const TRANSLATE_ROTATE: Self = Self {
        translate: true,
        rotate: true,
        scale: false,
    };
    const TRANSLATE_SCALE: Self = Self {
        translate: true,
        rotate: false,
        scale: true,
    };
    const ALL: Self = Self {
        translate: true,
        rotate: true,
        scale: true,
    };

    fn resolve(self, requested: GizmoMode) -> GizmoMode {
        match requested {
            GizmoMode::Translate if self.translate => GizmoMode::Translate,
            GizmoMode::Rotate if self.rotate => GizmoMode::Rotate,
            GizmoMode::Scale if self.scale => GizmoMode::Scale,
            _ if self.translate => GizmoMode::Translate,
            _ if self.rotate => GizmoMode::Rotate,
            _ => GizmoMode::Scale,
        }
    }
}

/// Returns `(can_move, can_rotate, can_scale)` supported by `state.selection` so tool rails,
/// headers, and gizmos stay 100% in sync without silently trapping transform mode switches.
pub fn allowed_modes_for_selection(state: &StudioState) -> (bool, bool, bool) {
    let modes = match state.selection {
        Selection::WorldStage => return (false, false, false),
        Selection::DirectorCamera => AllowedModes::TRANSLATE_ROTATE,
        Selection::TriggerZone => AllowedModes::TRANSLATE_SCALE,
        Selection::SceneLight(_) => AllowedModes::ALL,
        Selection::ParticleEmitter(_) => AllowedModes::TRANSLATE_SCALE,
        Selection::Interaction(_) => AllowedModes::TRANSLATE_SCALE,
        Selection::CustomModel(_) => AllowedModes::ALL,
        Selection::LiveEntity(_) => AllowedModes::TRANSLATE_ROTATE,
        Selection::IkTarget { .. } => AllowedModes::TRANSLATE_ONLY,
        Selection::ActorBone { .. } => AllowedModes::ALL,
        Selection::WorldBlock(_) => AllowedModes::TRANSLATE_ONLY,
        Selection::AudioClip(_) => AllowedModes::TRANSLATE_ONLY,
        Selection::AudioTrack(_) => AllowedModes {
            translate: false,
            rotate: false,
            scale: false,
        },
        Selection::ItemProp(_) => AllowedModes::ALL,
    };
    (modes.translate, modes.rotate, modes.scale)
}

fn custom_model_extents(model: &CustomModel) -> Vec3 {
    if model.cubes.is_empty() {
        return Vec3::ONE;
    }
    let mut min = Vec3::splat(f32::INFINITY);
    let mut max = Vec3::splat(f32::NEG_INFINITY);
    for cube in &model.cubes {
        let half = cube.size * 0.5;
        min = min.min(cube.center - half);
        max = max.max(cube.center + half);
    }
    (max - min).max(Vec3::splat(0.1))
}

fn scale_custom_bone_origins(bone: &mut CustomBone, ratio: Vec3) {
    bone.origin *= ratio;
    for child in &mut bone.children {
        scale_custom_bone_origins(child, ratio);
    }
}

fn scale_custom_model_to_extents(model: &mut CustomModel, target_extents: Vec3) {
    let cur = custom_model_extents(model);
    let clamped = target_extents.clamp(Vec3::splat(0.1), Vec3::splat(64.0));
    let ratio = clamped / cur.max(Vec3::splat(0.05));
    for cube in &mut model.cubes {
        cube.size = (cube.size * ratio).max(Vec3::splat(1.0 / 256.0));
        cube.center *= ratio;
        cube.origin *= ratio;
    }
    for bone in &mut model.root_bones {
        scale_custom_bone_origins(bone, ratio);
    }
}

fn extract_scalar_target(value: Vec3, current: f32) -> f32 {
    if (value.x - value.y).abs() < 1e-4 && (value.y - value.z).abs() < 1e-4 {
        return value.x;
    }
    let candidates = [value.x, value.y, value.z];
    candidates
        .into_iter()
        .max_by(|a, b| (a - current).abs().total_cmp(&(b - current).abs()))
        .unwrap_or(value.x)
}

fn active_gizmo_target(
    state: &StudioState,
    t: f64,
    is_director: bool,
) -> Option<(Vec3, AllowedModes, Vec3)> {
    match state.selection {
        Selection::WorldStage => None,
        Selection::DirectorCamera => {
            if is_director {
                return None;
            }
            let pose = state.sequence.camera.sample(t);
            let val = if state.gizmo_mode == GizmoMode::Rotate {
                let dir = (pose.target - pose.position).normalize_or(Vec3::NEG_Z);
                let pitch_deg = dir.y.clamp(-0.999, 0.999).asin().to_degrees();
                let yaw_deg = dir.x.atan2(dir.z).to_degrees();
                Vec3::new(pitch_deg, yaw_deg, pose.roll_degrees)
            } else {
                pose.position
            };
            Some((pose.position, AllowedModes::TRANSLATE_ROTATE, val))
        }
        Selection::TriggerZone => {
            let val = if state.gizmo_mode == GizmoMode::Scale {
                state.sequence.trigger.size
            } else {
                state.sequence.trigger.center
            };
            Some((
                state.sequence.trigger.center,
                AllowedModes::TRANSLATE_SCALE,
                val,
            ))
        }
        Selection::SceneLight(idx) => {
            let light = state.cinematics.lighting.lights.get(idx)?;
            let pos = state
                .evaluate_light_world_pose(idx, t as f32)
                .map(|(p, _)| p)
                .unwrap_or(light.position);
            let dir = light.kind.normalized_direction().unwrap_or(-Vec3::Y);
            let val = match state.gizmo_mode {
                GizmoMode::Rotate => dir,
                GizmoMode::Scale => Vec3::splat(light.range),
                GizmoMode::Translate => pos,
            };
            Some((pos, AllowedModes::ALL, val))
        }
        Selection::ParticleEmitter(idx) => {
            let emitter = state.cinematics.lighting.emitters.get(idx)?;
            let pos = state
                .evaluate_particle_world_pose(idx, t as f32)
                .map(|(p, _)| p)
                .unwrap_or(emitter.position);
            let val = if state.gizmo_mode == GizmoMode::Scale {
                Vec3::splat(emitter.spread)
            } else {
                pos
            };
            Some((pos, AllowedModes::TRANSLATE_SCALE, val))
        }
        Selection::Interaction(idx) => {
            let inter = state.npc_world.interactions.get(idx)?;
            let val = if state.gizmo_mode == GizmoMode::Scale {
                inter.box_size.unwrap_or(Vec3::splat(inter.radius))
            } else {
                inter.position
            };
            Some((inter.position, AllowedModes::TRANSLATE_SCALE, val))
        }
        Selection::CustomModel(idx) => {
            let m = state.custom_models.get(idx)?;
            let (pos, rot) = state
                .evaluate_custom_model_world_pose(idx, t as f32)
                .unwrap_or((m.position, m.rotation_deg));
            let val = match state.gizmo_mode {
                GizmoMode::Rotate => rot,
                GizmoMode::Scale => custom_model_extents(&m.model),
                GizmoMode::Translate => pos,
            };
            Some((pos, AllowedModes::ALL, val))
        }
        Selection::ItemProp(idx) => {
            let p = state.item_props.get(idx)?;
            let (pos, rot) = state
                .evaluate_item_prop_world_pose(idx, t as f32)
                .unwrap_or((p.position, p.rotation_deg));
            let val = match state.gizmo_mode {
                GizmoMode::Rotate => rot,
                GizmoMode::Scale => Vec3::splat(p.scale),
                GizmoMode::Translate => pos,
            };
            Some((pos, AllowedModes::ALL, val))
        }
        Selection::LiveEntity(entity_id) => {
            let ent = state
                .telemetry
                .entities
                .iter()
                .find(|e| e.id == entity_id)?;
            let val = if state.gizmo_mode == GizmoMode::Rotate {
                Vec3::new(ent.pitch, ent.yaw, 0.0)
            } else {
                ent.pos
            };
            Some((
                ent.pos + Vec3::new(0.0, 0.9, 0.0),
                AllowedModes::TRANSLATE_ROTATE,
                val,
            ))
        }
        Selection::IkTarget { actor, bone } => {
            let rig = state.sequence.actors.get(actor)?;
            let target = rig.ik_target_at(bone, t);
            Some((target, AllowedModes::TRANSLATE_ONLY, target))
        }
        Selection::ActorBone { actor, bone } => {
            let rig = state.sequence.actors.get(actor)?;
            let (_, bones) = rig.evaluate_full(t);
            let eval = bones.iter().find(|b| b.id == bone)?;
            let actor_scale = state
                .cinematics
                .actor_fx
                .get(&rig.name)
                .map(|fx| fx.scale)
                .unwrap_or(1.0);
            // Allow Move, Rotate, AND Scale on EVERY bone! Moving any child bone smoothly translates
            // the actor's Root so switching Rotate <-> Move <-> Scale NEVER traps the user.
            let val = match state.gizmo_mode {
                GizmoMode::Translate => rig.root_position.sample(t, Vec3::ZERO),
                GizmoMode::Rotate => rig.bone_rotation_at(bone, t),
                GizmoMode::Scale => Vec3::splat(actor_scale),
            };
            Some((eval.world_pivot, AllowedModes::ALL, val))
        }
        Selection::WorldBlock(pos) => {
            let center = pos.as_vec3() + Vec3::splat(0.5);
            Some((center, AllowedModes::TRANSLATE_ONLY, pos.as_vec3()))
        }
        Selection::AudioClip(id) => {
            let pos = state.sequence.audio_clip_by_id(id)?.spatial_pos?;
            let v = Vec3::from(pos);
            Some((v, AllowedModes::TRANSLATE_ONLY, v))
        }
        Selection::AudioTrack(_) => None,
    }
}

pub fn apply_gizmo_value(state: &mut StudioState, t: f64, mode: GizmoMode, value: Vec3) {
    let interp = state.active_interpolation;

    match state.selection {
        Selection::DirectorCamera => match mode {
            GizmoMode::Translate => {
                let mut pose = state.sequence.camera.sample(t);
                pose.position = value;
                state.sequence.camera.set_key(t, pose, interp);
            }
            GizmoMode::Rotate => {
                let mut pose = state.sequence.camera.sample(t);
                let dist = (pose.target - pose.position).length().max(1.0);
                let pitch = value.x.clamp(-88.0, 88.0).to_radians();
                let yaw = value.y.to_radians();
                let dir = Vec3::new(
                    pitch.cos() * yaw.sin(),
                    pitch.sin(),
                    pitch.cos() * yaw.cos(),
                )
                .normalize_or(Vec3::NEG_Z);
                pose.target = pose.position + dir * dist;
                pose.roll_degrees = value.z.clamp(-180.0, 180.0);
                state.sequence.camera.set_key(t, pose, interp);
            }
            GizmoMode::Scale => {}
        },
        Selection::TriggerZone => match mode {
            GizmoMode::Translate => state.sequence.trigger.center = value,
            GizmoMode::Scale => {
                state.sequence.trigger.size = value.clamp(Vec3::splat(0.25), Vec3::splat(128.0));
            }
            GizmoMode::Rotate => {}
        },
        Selection::SceneLight(idx) => {
            let mut updated = false;
            if let Some(light) = state.cinematics.lighting.lights.get_mut(idx) {
                match mode {
                    GizmoMode::Translate => {
                        light.position = value;
                        updated = true;
                    }
                    GizmoMode::Rotate => {
                        let dir = value.normalize_or_zero();
                        let safe_dir = if dir.length_squared() < 1e-6 {
                            -Vec3::Y
                        } else {
                            dir
                        };
                        match &mut light.kind {
                            LightKind::Spot { direction, .. }
                            | LightKind::Area { direction, .. } => {
                                *direction = safe_dir;
                                updated = true;
                            }
                            LightKind::Point => {
                                light.kind = LightKind::Spot {
                                    direction: safe_dir,
                                    inner_angle_deg: 20.0,
                                    outer_angle_deg: 38.0,
                                };
                                updated = true;
                            }
                            LightKind::SunOverride {
                                azimuth_deg,
                                elevation_deg,
                            } => {
                                *azimuth_deg = safe_dir.x.atan2(safe_dir.z).to_degrees();
                                *elevation_deg =
                                    (-safe_dir.y).clamp(-1.0, 1.0).asin().to_degrees();
                                updated = true;
                            }
                        }
                    }
                    GizmoMode::Scale => {
                        light.range = extract_scalar_target(value, light.range).clamp(1.0, 64.0);
                        updated = true;
                    }
                }
            }
            if updated {
                state.cinematics.lighting.selected_light = Some(idx);
                state.engine_overrides.cinematics_fx = true;
                state.sync_extensions_to_sequence();
            }
        }
        Selection::ParticleEmitter(idx) => {
            if let Some(emitter) = state.cinematics.lighting.emitters.get_mut(idx) {
                match mode {
                    GizmoMode::Translate => {
                        emitter.position = value;
                        state.sync_extensions_to_sequence();
                    }
                    GizmoMode::Scale => {
                        emitter.spread =
                            extract_scalar_target(value, emitter.spread).clamp(0.1, 8.0);
                        state.engine_overrides.cinematics_fx = true;
                        state.sync_extensions_to_sequence();
                    }
                    GizmoMode::Rotate => {}
                }
            }
        }
        Selection::Interaction(idx) => {
            if let Some(inter) = state.npc_world.interactions.get_mut(idx) {
                match mode {
                    GizmoMode::Translate => {
                        inter.position = value;
                        state.sync_extensions_to_sequence();
                    }
                    GizmoMode::Scale => {
                        if let Some(box_sz) = &mut inter.box_size {
                            *box_sz = value.clamp(Vec3::splat(0.5), Vec3::splat(64.0));
                        } else {
                            inter.radius =
                                extract_scalar_target(value, inter.radius).clamp(0.5, 24.0);
                        }
                        state.sync_extensions_to_sequence();
                    }
                    GizmoMode::Rotate => {}
                }
            }
        }
        Selection::CustomModel(idx) => {
            if let Some(m) = state.custom_models.get_mut(idx) {
                match mode {
                    GizmoMode::Translate => m.position = value,
                    GizmoMode::Rotate => m.rotation_deg = value,
                    GizmoMode::Scale => scale_custom_model_to_extents(&mut m.model, value),
                }
            }
        }
        Selection::LiveEntity(entity_id) => {
            if let Some(ent) = state
                .telemetry
                .entities
                .iter_mut()
                .find(|e| e.id == entity_id)
            {
                let mut moved = false;
                match mode {
                    GizmoMode::Translate => {
                        ent.pos = value;
                        moved = true;
                    }
                    GizmoMode::Rotate => {
                        ent.pitch = value.x.clamp(-90.0, 90.0);
                        ent.yaw = value.y;
                        moved = true;
                    }
                    GizmoMode::Scale => {}
                }
                if moved {
                    let cmd = StudioCommand::MoveEntity {
                        id: ent.id,
                        pos: ent.pos,
                        yaw: ent.yaw,
                        pitch: ent.pitch,
                    };
                    state.pending_commands.push(cmd);
                }
            }
        }
        Selection::IkTarget { actor, bone } => {
            if mode == GizmoMode::Translate
                && let Some(rig) = state.sequence.actors.get_mut(actor)
            {
                rig.set_ik_target(bone, t, value, interp);
            }
        }
        Selection::ActorBone { actor, bone } => {
            if mode == GizmoMode::Scale {
                if let Some(actor_name) = state.sequence.actors.get(actor).map(|r| r.name.clone()) {
                    let cur = state
                        .cinematics
                        .actor_fx
                        .get(&actor_name)
                        .map(|fx| fx.scale)
                        .unwrap_or(1.0);
                    let next_scale = extract_scalar_target(value, cur).clamp(0.2, 5.0);
                    state
                        .cinematics
                        .actor_fx
                        .entry(actor_name)
                        .or_default()
                        .scale = next_scale;
                    state.engine_overrides.cinematics_fx = true;
                    state.sync_extensions_to_sequence();
                }
            } else if let Some(rig) = state.sequence.actors.get_mut(actor) {
                match mode {
                    GizmoMode::Translate => {
                        rig.root_position.set_key(t, value, interp);
                    }
                    GizmoMode::Rotate => {
                        rig.set_bone_rotation(bone, t, value, interp);
                    }
                    GizmoMode::Scale => {}
                }
            }
        }
        Selection::WorldBlock(cur_pos) => {
            if mode == GizmoMode::Translate {
                let next_pos = glam::IVec3::new(
                    value.x.round() as i32,
                    value.y.round() as i32,
                    value.z.round() as i32,
                );
                if next_pos != cur_pos {
                    let fallback_block_id = state
                        .selected_block_id
                        .clone()
                        .filter(|b| !b.is_empty() && b != "minecraft:air")
                        .unwrap_or_else(|| state.active_block_spec().id.clone());
                    state.pending_commands.push(StudioCommand::MoveBlock {
                        from: cur_pos,
                        to: next_pos,
                        fallback_block_id,
                    });
                    let next_sel = Selection::WorldBlock(next_pos);
                    state.selection = next_sel;
                    state.selection_set.set_only(next_sel);
                    state.status_message = format!(
                        "Moved block ({}, {}, {}) -> ({}, {}, {})",
                        cur_pos.x, cur_pos.y, cur_pos.z, next_pos.x, next_pos.y, next_pos.z
                    );
                }
            }
        }
        Selection::AudioClip(id) => {
            if mode == GizmoMode::Translate
                && let Some(clip) = state.sequence.audio_clip_by_id_mut(id)
            {
                clip.spatial_pos = Some(value.to_array());
            }
        }
        Selection::ItemProp(idx) => {
            if let Some(prop) = state.item_props.get_mut(idx) {
                match mode {
                    GizmoMode::Translate => {
                        prop.position = value;
                        if !prop.transform_track.is_empty() && !prop.parent_track.is_attached_at(t as f32) {
                            prop.transform_track.insert_key(t as f32, value, prop.rotation_deg, interp);
                        }
                    }
                    GizmoMode::Rotate => {
                        prop.rotation_deg = value;
                        if !prop.transform_track.is_empty() && !prop.parent_track.is_attached_at(t as f32) {
                            prop.transform_track.insert_key(t as f32, prop.position, value, interp);
                        }
                    }
                    GizmoMode::Scale => {
                        prop.scale = extract_scalar_target(value, prop.scale).clamp(0.15, 6.0);
                    }
                }
                state.sync_extensions_to_sequence();
            }
        }
        Selection::AudioTrack(_) | Selection::WorldStage => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::ortho_view_proj;
    use std::f32::consts::FRAC_PI_2;

    #[test]
    fn obb_raycast_hits_and_misses_accurately() {
        let box_mat = Mat4::from_translation(Vec3::new(0.0, 1.0, 0.0));
        let size = Vec3::splat(1.0);
        let hit = intersect_ray_obb(Vec3::new(0.0, 1.0, 5.0), Vec3::NEG_Z, box_mat, size);
        assert!(hit.is_some());
        assert!((hit.unwrap() - 4.5).abs() < 1e-4);

        let miss = intersect_ray_obb(Vec3::new(3.0, 1.0, 5.0), Vec3::NEG_Z, box_mat, size);
        assert!(miss.is_none());
    }

    #[test]
    fn ortho_screen_to_world_ray_hits_center_box() {
        let target = Vec3::new(4.0, 64.0, -2.0);
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 400.0));
        let vp = ortho_view_proj(target, 0.0, FRAC_PI_2, 10.0, 2.0);
        let (ro, rd) = screen_to_world_ray(vp, rect, rect.center());
        assert!((rd - Vec3::NEG_Y).length() < 1e-4);
        let hit = intersect_ray_obb(ro, rd, Mat4::from_translation(target), Vec3::splat(1.0));
        assert!(hit.is_some(), "center ortho ray should intersect target OBB");
    }

    #[test]
    fn gizmo_pick_and_drag_scene_light_emitter_and_interaction() {
        let mut state = StudioState::default();
        // Clear default lights/emitters/actors so coordinates are isolated cleanly
        state.cinematics.lighting.lights.clear();
        state.cinematics.lighting.emitters.clear();
        state.sequence.actors.clear();
        state.npc_world.interactions.clear();

        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0));

        // 1. Pick & translate + rotate SceneLight(0) (Volumetric Spotlight)
        let light_base = Vec3::new(12.0, 65.0, -4.0);
        let light_idx = state.insert_volumetric_spotlight_at(light_base);
        assert_eq!(light_idx, 0);
        let light_pos = state.cinematics.lighting.lights[0].position;
        state.selection = Selection::WorldStage;
        state.cinematics.lighting.selected_light = None;

        let vp_light = ortho_view_proj(light_pos, 0.0, FRAC_PI_2, 10.0, 800.0 / 600.0);
        let sp_light = project_world_to_screen(vp_light, rect, light_pos).expect("light projected");
        let picked = pick_in_viewport(&mut state, rect, vp_light, sp_light, false);
        assert_eq!(picked, Some(Selection::SceneLight(0)));
        assert_eq!(state.selection, Selection::SceneLight(0));
        assert_eq!(state.cinematics.lighting.selected_light, Some(0));

        // Translate SceneLight(0) with Quarter snap
        state.snap_step = SnapStep::Quarter;
        assert!(drag_gizmo_axis_delta(
            &mut state,
            0.0,
            GizmoAxis::X,
            GizmoMode::Translate,
            1.38
        ));
        // 1.38 snaps to 1.50 under SnapStep::Quarter
        assert!(
            (state.cinematics.lighting.lights[0].position.x - (light_pos.x + 1.5)).abs() < 1e-4
        );

        // Rotate Spotlight direction cleanly around X by 30 deg
        state.snap_step = SnapStep::Off;
        let before_dir = state.cinematics.lighting.lights[0]
            .kind
            .normalized_direction()
            .expect("spot direction");
        assert!(drag_gizmo_axis_delta(
            &mut state,
            0.0,
            GizmoAxis::X,
            GizmoMode::Rotate,
            30.0
        ));
        let after_dir = state.cinematics.lighting.lights[0]
            .kind
            .normalized_direction()
            .expect("spot direction");
        assert!(
            before_dir.dot(after_dir) < 0.90,
            "rotating spotlight 30 deg should noticeably tilt direction"
        );
        assert!((after_dir.length() - 1.0).abs() < 1e-4);

        // 2. Pick & drag ParticleEmitter(0)
        let emit_base = Vec3::new(-6.0, 65.0, 8.0);
        let emit_idx = state.insert_particle_emitter_at(studio_cinematics::ParticleKind::Magic, emit_base);
        assert_eq!(emit_idx, 0);
        let emit_pos = state.cinematics.lighting.emitters[0].position;
        state.selection = Selection::WorldStage;

        let vp_emit = ortho_view_proj(emit_pos, 0.0, FRAC_PI_2, 10.0, 800.0 / 600.0);
        let sp_emit = project_world_to_screen(vp_emit, rect, emit_pos).expect("emitter projected");
        let picked_emit = pick_in_viewport(&mut state, rect, vp_emit, sp_emit, false);
        assert_eq!(picked_emit, Some(Selection::ParticleEmitter(0)));
        assert!(drag_gizmo_axis_delta(
            &mut state,
            0.0,
            GizmoAxis::Y,
            GizmoMode::Translate,
            2.0
        ));
        assert!((state.cinematics.lighting.emitters[0].position.y - (emit_pos.y + 2.0)).abs() < 1e-4);

        // 3. Pick & drag WorldInteraction(0)
        let inter_pos = Vec3::new(3.0, 65.0, 14.0);
        let inter_idx = state.insert_trigger_zone_at(inter_pos);
        assert_eq!(inter_idx, 0);
        state.selection = Selection::WorldStage;

        let vp_inter = ortho_view_proj(inter_pos, 0.0, FRAC_PI_2, 10.0, 800.0 / 600.0);
        let sp_inter = project_world_to_screen(vp_inter, rect, inter_pos).expect("inter projected");
        let picked_inter = pick_in_viewport(&mut state, rect, vp_inter, sp_inter, false);
        assert_eq!(picked_inter, Some(Selection::Interaction(0)));
        assert!(drag_gizmo_axis_delta(
            &mut state,
            0.0,
            GizmoAxis::Z,
            GizmoMode::Translate,
            -3.0
        ));
        assert!(
            (state.npc_world.interactions[0].position - Vec3::new(3.0, 65.0, 11.0)).length() < 1e-4
        );
    }

    #[test]
    fn surface_snap_offsets_by_normal() {
        let orig = Vec3::new(1.0, 2.0, 3.0);
        // No hit returns original position untouched
        assert_eq!(surface_snap(orig, None, Some(Vec3::Y), 0.5), orig);

        let hit = Vec3::new(10.0, 64.0, -4.0);
        // Floor hit (+Y normal)
        let on_floor = surface_snap(orig, Some(hit), Some(Vec3::Y), 0.5);
        assert!((on_floor - Vec3::new(10.0, 64.5, -4.0)).length() < 1e-5);

        // Non-unit side-wall normal gets normalized cleanly
        let on_wall = surface_snap(orig, Some(hit), Some(Vec3::new(3.0, 0.0, 0.0)), 0.75);
        assert!((on_wall - Vec3::new(10.75, 64.0, -4.0)).length() < 1e-5);

        // Missing normal defaults to +Y
        let default_up = surface_snap(orig, Some(hit), None, 0.5);
        assert!((default_up - Vec3::new(10.0, 64.5, -4.0)).length() < 1e-5);
    }

    #[test]
    fn gizmo_drag_events_start_end() {
        let mut gizmo = GizmoInteraction::default();
        assert!(gizmo.take_drag_events().is_empty());

        gizmo.begin_drag(ActiveDrag {
            viewport_id: 0,
            axis: GizmoAxis::X,
            axis_world: Vec3::X,
            mode: GizmoMode::Translate,
            origin_world: Vec3::ZERO,
            start_mouse: Pos2::ZERO,
            start_value: Vec3::ZERO,
            start_axis_t: 0.0,
            start_angle_rad: 0.0,
            last_delta_display: String::new(),
            label: "Move Warm Lantern".to_string(),
        });
        assert_eq!(
            gizmo.take_drag_events(),
            vec![GizmoDragEvent::Began("Move Warm Lantern".to_string())]
        );
        assert!(gizmo.take_drag_events().is_empty());

        assert!(gizmo.finish_drag().is_some());
        assert_eq!(
            gizmo.take_drag_events(),
            vec![GizmoDragEvent::Committed("Move Warm Lantern".to_string())]
        );
        assert!(gizmo.take_drag_events().is_empty());

        // Also verify programmatic drag emits Began -> Committed
        let mut state = StudioState::default();
        state.selection = Selection::SceneLight(0);
        state.snap_step = SnapStep::Off;
        assert!(drag_gizmo_axis_delta(
            &mut state,
            0.0,
            GizmoAxis::Y,
            GizmoMode::Translate,
            1.0
        ));
        let events = state.gizmo.take_drag_events();
        assert_eq!(events.len(), 2);
        assert!(matches!(&events[0], GizmoDragEvent::Began(s) if s.starts_with("Move ")));
        assert!(matches!(&events[1], GizmoDragEvent::Committed(s) if s.starts_with("Move ")));
    }

    #[test]
    fn gizmo_scale_mode_updates_model_light_emitter_interaction_and_actor() {
        let mut state = StudioState::default();
        state.snap_step = SnapStep::Off;

        // 1. CustomModel extents scale cleanly along X
        let model_idx = state.insert_builtin_prop_at(crate::ui::BuiltinPropKind::WoodenCrate, Vec3::ZERO);
        let before_ext = custom_model_extents(&state.custom_models[model_idx].model);
        assert!(drag_gizmo_axis_delta(
            &mut state,
            0.0,
            GizmoAxis::X,
            GizmoMode::Scale,
            0.5
        ));
        let after_ext = custom_model_extents(&state.custom_models[model_idx].model);
        assert!((after_ext.x - (before_ext.x + 0.5)).abs() < 1e-3);
        assert!((after_ext.y - before_ext.y).abs() < 1e-3);

        // 2. SceneLight range scales cleanly
        state.selection = Selection::SceneLight(0);
        let before_range = state.cinematics.lighting.lights[0].range;
        assert!(drag_gizmo_axis_delta(
            &mut state,
            0.0,
            GizmoAxis::X,
            GizmoMode::Scale,
            4.0
        ));
        assert!((state.cinematics.lighting.lights[0].range - (before_range + 4.0)).abs() < 1e-3);

        // 3. ParticleEmitter spread scales cleanly
        state.selection = Selection::ParticleEmitter(0);
        let before_spread = state.cinematics.lighting.emitters[0].spread;
        assert!(drag_gizmo_axis_delta(
            &mut state,
            0.0,
            GizmoAxis::Y,
            GizmoMode::Scale,
            1.0
        ));
        assert!(
            (state.cinematics.lighting.emitters[0].spread - (before_spread + 1.0)).abs() < 1e-3
        );

        // 4. WorldInteraction radius scales cleanly
        let inter_idx = state.insert_trigger_zone_at(Vec3::ZERO);
        let before_rad = state.npc_world.interactions[inter_idx].radius;
        assert!(drag_gizmo_axis_delta(
            &mut state,
            0.0,
            GizmoAxis::Z,
            GizmoMode::Scale,
            2.0
        ));
        assert!((state.npc_world.interactions[inter_idx].radius - (before_rad + 2.0)).abs() < 1e-3);

        // 5. Actor uniform scale writes to cinematics.actor_fx
        state.selection = Selection::ActorBone {
            actor: 0,
            bone: BoneId::Root,
        };
        let actor_name = state.sequence.actors[0].name.clone();
        assert!(drag_gizmo_axis_delta(
            &mut state,
            0.0,
            GizmoAxis::Y,
            GizmoMode::Scale,
            0.5
        ));
        let fx_scale = state.cinematics.actor_fx[&actor_name].scale;
        assert!((fx_scale - 1.5).abs() < 1e-3);
    }

    #[test]
    fn rotate_move_scale_never_traps_on_child_bone_camera_point_light_or_box_trigger() {
        let mut state = StudioState::default();
        state.snap_step = SnapStep::Off;

        // 1. Child bone (RightArm) supports ALL modes: Move translates Root, Rotate rotates RightArm
        state.selection = Selection::ActorBone {
            actor: 0,
            bone: BoneId::RightArm,
        };
        assert_eq!(allowed_modes_for_selection(&state), (true, true, true));
        let root_before = state.sequence.actors[0].root_position.sample(0.0, Vec3::ZERO);
        assert!(drag_gizmo_axis_delta(
            &mut state,
            0.0,
            GizmoAxis::X,
            GizmoMode::Translate,
            2.0
        ));
        let root_after = state.sequence.actors[0].root_position.sample(0.0, Vec3::ZERO);
        assert!((root_after.x - (root_before.x + 2.0)).abs() < 1e-3);

        let arm_before = state.sequence.actors[0].bone_rotation_at(BoneId::RightArm, 0.0);
        assert!(drag_gizmo_axis_delta(
            &mut state,
            0.0,
            GizmoAxis::X,
            GizmoMode::Rotate,
            25.0
        ));
        let arm_after = state.sequence.actors[0].bone_rotation_at(BoneId::RightArm, 0.0);
        assert!((arm_after.x - (arm_before.x + 25.0)).abs() < 1e-3);

        // 2. DirectorCamera supports Translate + Rotate
        state.selection = Selection::DirectorCamera;
        assert_eq!(allowed_modes_for_selection(&state), (true, true, false));
        let cam_before = state.sequence.camera.sample(0.0);
        assert!(drag_gizmo_axis_delta(
            &mut state,
            0.0,
            GizmoAxis::Y,
            GizmoMode::Rotate,
            35.0
        ));
        let cam_after = state.sequence.camera.sample(0.0);
        assert!(
            (cam_after.target - cam_before.target).length() > 0.25,
            "rotating DirectorCamera yaw should pan its look target"
        );

        // 3. Point SceneLight supports Rotate (promotes cleanly to Spot)
        let pt_idx = state.insert_warm_point_light_at(Vec3::new(0.0, 64.0, 0.0));
        assert_eq!(allowed_modes_for_selection(&state), (true, true, true));
        assert!(drag_gizmo_axis_delta(
            &mut state,
            0.0,
            GizmoAxis::X,
            GizmoMode::Rotate,
            30.0
        ));
        assert!(matches!(
            state.cinematics.lighting.lights[pt_idx].kind,
            LightKind::Spot { .. }
        ));

        // 4. Rectangular WorldInteraction (`box_size`) scales independently along X/Y/Z
        let inter_idx = state.insert_trigger_zone_at(Vec3::new(4.0, 64.0, 4.0));
        state.npc_world.interactions[inter_idx].box_size = Some(Vec3::new(4.0, 3.0, 4.0));
        assert!(drag_gizmo_axis_delta(
            &mut state,
            0.0,
            GizmoAxis::X,
            GizmoMode::Scale,
            2.5
        ));
        let sz = state.npc_world.interactions[inter_idx].box_size.unwrap();
        assert!((sz.x - 6.5).abs() < 1e-3);
        assert!((sz.y - 3.0).abs() < 1e-3);

        // 5. Axis constraint toggles cleanly
        state.gizmo.toggle_axis_lock(GizmoAxis::Y);
        assert_eq!(state.gizmo.axis_lock, Some(GizmoAxis::Y));
        state.gizmo.toggle_axis_lock(GizmoAxis::Y);
        assert_eq!(state.gizmo.axis_lock, None);
    }

    #[test]
    fn world_block_pick_move_and_direct_animation_edit_work() {
        use crate::showcase_experiences::build_cave_fall_animation_experience;
        use crate::voxel_edit::VoxelHit;
        use glam::IVec3;

        // 1. Pre-made Cave Fall animation: picking Steve in DirectorTimeline works and dragging
        //    an actor bone edits the animation keyframe immediately even when auto_key == false.
        let mut state = StudioState::default();
        state.sequence = build_cave_fall_animation_experience();
        state.sequence.current_time = 1.2;
        state.auto_key = false;
        state.selection = Selection::WorldStage;
        state.primary_viewport_mut().camera_binding = ViewportCameraBinding::DirectorTimeline;
        state.primary_viewport_mut().show_gizmos = false;

        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 720.0));
        let (vp, _) = state
            .primary_viewport()
            .view_proj(&state.sequence, &state.telemetry, 1280.0 / 720.0);
        let steve_torso = state.sequence.actors[0]
            .root_position
            .sample(1.2, Vec3::ZERO)
            + Vec3::new(0.0, 1.15, 0.0);
        let click_steve =
            project_world_to_screen(vp, rect, steve_torso).expect("Steve projects onto viewport");
        let picked = pick_in_viewport(&mut state, rect, vp, click_steve, true);
        assert!(
            matches!(picked, Some(Selection::ActorBone { actor: 0, .. })),
            "clicking Steve in DirectorTimeline must select Steve: got {picked:?}"
        );
        assert!(state.selection_set.contains(state.selection));

        // Direct gizmo edit must mutate the animation at t=1.2 even with auto_key = false
        let root_before = state.sequence.actors[0].root_position.sample(1.2, Vec3::ZERO);
        assert!(drag_gizmo_axis_delta(
            &mut state,
            1.2,
            GizmoAxis::X,
            GizmoMode::Translate,
            1.5
        ));
        let root_after = state.sequence.actors[0].root_position.sample(1.2, Vec3::ZERO);
        assert!(
            (root_after.x - (root_before.x + 1.5)).abs() < 1e-3,
            "direct gizmo translate must update Steve's timeline keyframe"
        );

        // 2. Clicking a real Minecraft block (when no actor/entity is under the ray) selects
        //    Selection::WorldBlock(pos), and translating it along +Y emits StudioCommand::MoveBlock!
        let target_cell = IVec3::new(10, 63, 10);
        state.hovered_world_block = Some(VoxelHit {
            block: target_cell,
            normal: IVec3::Y,
            adjacent: target_cell + IVec3::Y,
        });
        state.selected_block_id = Some("minecraft:stone_bricks".to_string());
        // Click top-left corner away from Steve so picking falls back to hovered_world_block
        let picked_block = pick_in_viewport(&mut state, rect, vp, Pos2::new(8.0, 8.0), true);
        assert_eq!(picked_block, Some(Selection::WorldBlock(target_cell)));
        assert_eq!(state.selection, Selection::WorldBlock(target_cell));
        assert_eq!(state.gizmo_mode, GizmoMode::Translate);

        state.pending_commands.clear();
        assert!(drag_gizmo_axis_delta(
            &mut state,
            1.2,
            GizmoAxis::Y,
            GizmoMode::Translate,
            2.0
        ));
        let moved_cell = target_cell + IVec3::new(0, 2, 0);
        assert_eq!(state.selection, Selection::WorldBlock(moved_cell));
        assert!(
            state.pending_commands.iter().any(|cmd| matches!(
                cmd,
                StudioCommand::MoveBlock { from, to, .. } if *from == target_cell && *to == moved_cell
            )),
            "dragging WorldBlock along +Y must emit StudioCommand::MoveBlock"
        );

        // 3. EditorCamera::sync_from_look_at preserves Director pose on smooth detach
        let pose = state.sequence.camera.sample(1.2);
        let mut cam = crate::camera::EditorCamera::default();
        cam.sync_from_look_at(pose.position, pose.target, pose.fov_degrees);
        assert!(
            (cam.eye_position() - pose.position).length() < 0.02,
            "sync_from_look_at must match Director eye position"
        );
        assert!((cam.target - pose.target).length() < 1e-4);
    }
}
