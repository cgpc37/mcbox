//! Interactive 3D Viewport Picking (OBB raycast) and Blender/Godot-style Transform Gizmos
//! (Translate arrows & Rotate rings) rendered directly over the 3D Viewport via `egui::Painter`.

use crate::ui::{Selection, StudioState};
use crate::viewport_renderer::director_view_proj;
use egui::{Color32, Pos2, Rect, Stroke, Vec2};
use glam::{Mat4, Vec3, Vec4};
use std::collections::BTreeMap;
use studio_timeline::BoneId;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GizmoMode {
    Translate,
    Rotate,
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
}

#[derive(Clone, Debug)]
pub struct ActiveDrag {
    pub axis: GizmoAxis,
    pub mode: GizmoMode,
    pub origin_world: Vec3,
    pub start_mouse: Pos2,
    pub start_value: Vec3,
    pub start_axis_t: f32,
    pub start_angle_rad: f32,
    pub last_delta_display: String,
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

/// Unprojects a 2D viewport pixel position into a world-space ray `(origin, direction)`.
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

/// Draws interactive 3D gizmos + IK target handles over the viewport and handles picking/dragging.
/// Returns `true` if the gizmo consumed pointer input (so orbit camera shouldn't drag).
pub fn draw_and_interact_gizmos(
    state: &mut StudioState,
    ui: &egui::Ui,
    rect: Rect,
    response: &egui::Response,
) -> bool {
    let aspect = (rect.width() / rect.height().max(1.0)).max(0.01);
    let t = state.sequence.current_time;
    let (view_proj, eye_pos) = if state.use_director_camera {
        let pose = state.sequence.camera.sample(t);
        (director_view_proj(pose, aspect), pose.position)
    } else {
        (
            state.editor_camera.view_proj(aspect),
            state.editor_camera.eye_position(),
        )
    };

    let painter = ui.painter().with_clip_rect(rect);

    // 1. Draw clickable magenta 3D diamond handles for any active 2-Bone IK targets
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
                    let diamond = vec![
                        Pos2::new(sp.x, sp.y - r),
                        Pos2::new(sp.x + r, sp.y),
                        Pos2::new(sp.x, sp.y + r),
                        Pos2::new(sp.x - r, sp.y),
                    ];
                    painter.add(egui::Shape::convex_polygon(
                        diamond,
                        col,
                        Stroke::new(1.5, Color32::BLACK),
                    ));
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

    // 2. Determine active gizmo pivot & supported mode for current Selection
    let Some((pivot_world, allowed_mode, current_value)) = active_gizmo_target(state, t) else {
        // Still allow click-to-pick in 3D even when WorldStage is selected
        handle_click_pick(state, rect, response, view_proj, &ik_handles, t);
        return false;
    };

    let effective_mode = match allowed_mode {
        AllowedMode::TranslateOnly => GizmoMode::Translate,
        AllowedMode::RotateOnly => GizmoMode::Rotate,
        AllowedMode::Both => state.gizmo_mode,
    };

    let cam_dist = (pivot_world - eye_pos).length().max(0.8);
    let gizmo_world_len = cam_dist * 0.16;

    // 3. Draw Translate arrows or Rotate rings & perform hit-testing
    let mouse_pos = ui.input(|i| i.pointer.hover_pos());
    let mut hovered_axis = None;

    if let Some(pivot_screen) = project_world_to_screen(view_proj, rect, pivot_world) {
        match effective_mode {
            GizmoMode::Translate => {
                let mut best_dist = 13.0f32;
                for axis in GizmoAxis::ALL {
                    let tip_world = pivot_world + axis.vec() * gizmo_world_len;
                    if let Some(tip_screen) = project_world_to_screen(view_proj, rect, tip_world) {
                        if let Some(mp) = mouse_pos {
                            let d = dist_point_to_segment(mp, pivot_screen, tip_screen);
                            if d < best_dist {
                                best_dist = d;
                                hovered_axis = Some(axis);
                            }
                        }
                        let active = state
                            .gizmo
                            .dragging
                            .as_ref()
                            .is_some_and(|d| d.axis == axis)
                            || (state.gizmo.dragging.is_none() && hovered_axis == Some(axis));
                        let col = axis.color(active);
                        let stroke_w = if active { 3.5 } else { 2.5 };
                        painter.line_segment([pivot_screen, tip_screen], Stroke::new(stroke_w, col));

                        // Crisp arrowhead triangle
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
                    let (u_vec, v_vec) = match axis {
                        GizmoAxis::X => (Vec3::Y, Vec3::Z),
                        GizmoAxis::Y => (Vec3::X, Vec3::Z),
                        GizmoAxis::Z => (Vec3::X, Vec3::Y),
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
                    let active = state
                        .gizmo
                        .dragging
                        .as_ref()
                        .is_some_and(|d| d.axis == axis)
                        || (state.gizmo.dragging.is_none() && hovered_axis == Some(axis));
                    let col = axis.color(active);
                    let stroke_w = if active { 3.2 } else { 2.0 };
                    painter.add(egui::Shape::line(pts, Stroke::new(stroke_w, col)));
                }
                painter.circle_filled(pivot_screen, 3.5, Color32::WHITE);
            }
        }
    }

    state.gizmo.hovered_axis = hovered_axis;

    // 4. Begin / Continue / Finish gizmo drag with Primary Mouse Button
    let primary_pressed = ui.input(|i| i.pointer.primary_pressed());
    let primary_down = ui.input(|i| i.pointer.primary_down());

    if primary_pressed
        && response.hovered()
        && let Some(axis) = hovered_axis
        && let Some(mp) = mouse_pos
    {
        let (ro, rd) = screen_to_world_ray(view_proj, rect, mp);
        let start_axis_t = closest_point_on_axis(pivot_world, axis.vec(), ro, rd).unwrap_or(0.0);
        let pivot_sp = project_world_to_screen(view_proj, rect, pivot_world).unwrap_or(mp);
        let start_angle_rad = (mp.y - pivot_sp.y).atan2(mp.x - pivot_sp.x);
        state.gizmo.dragging = Some(ActiveDrag {
            axis,
            mode: effective_mode,
            origin_world: pivot_world,
            start_mouse: mp,
            start_value: current_value,
            start_axis_t,
            start_angle_rad,
            last_delta_display: String::new(),
        });
        state.sequence.playing = false;
        return true;
    }

    if !primary_down && state.gizmo.dragging.is_some() {
        state.gizmo.dragging = None;
    }

    if let Some(mut drag) = state.gizmo.dragging.clone() {
        if let Some(mp) = ui.input(|i| i.pointer.interact_pos()) {
            match drag.mode {
                GizmoMode::Translate => {
                    let (ro, rd) = screen_to_world_ray(view_proj, rect, mp);
                    if let Some(cur_t) = closest_point_on_axis(drag.origin_world, drag.axis.vec(), ro, rd) {
                        let raw_delta = cur_t - drag.start_axis_t;
                        let delta = state.snap_step.snap_val(raw_delta);
                        let new_pos = drag.start_value + drag.axis.vec() * delta;
                        apply_gizmo_value(state, t, GizmoMode::Translate, new_pos);
                        drag.last_delta_display = format!("{}: {:+.2} blk", drag.axis.label(), delta);
                    }
                }
                GizmoMode::Rotate => {
                    let pivot_sp =
                        project_world_to_screen(view_proj, rect, drag.origin_world).unwrap_or(drag.start_mouse);
                    let cur_angle = (mp.y - pivot_sp.y).atan2(mp.x - pivot_sp.x);
                    let mut diff = cur_angle - drag.start_angle_rad;
                    if diff > std::f32::consts::PI {
                        diff -= std::f32::consts::TAU;
                    } else if diff < -std::f32::consts::PI {
                        diff += std::f32::consts::TAU;
                    }
                    let delta_deg = state.snap_step.snap_deg(diff.to_degrees());
                    let mut new_rot = drag.start_value;
                    match drag.axis {
                        GizmoAxis::X => new_rot.x = (drag.start_value.x + delta_deg).clamp(-180.0, 180.0),
                        GizmoAxis::Y => new_rot.y = (drag.start_value.y + delta_deg).clamp(-180.0, 180.0),
                        GizmoAxis::Z => new_rot.z = (drag.start_value.z + delta_deg).clamp(-180.0, 180.0),
                    }
                    apply_gizmo_value(state, t, GizmoMode::Rotate, new_rot);
                    drag.last_delta_display = format!("Rot {}: {:+.1}°", drag.axis.label(), delta_deg);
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
    handle_click_pick(state, rect, response, view_proj, &ik_handles, t);
    hovered_axis.is_some()
}

fn handle_click_pick(
    state: &mut StudioState,
    rect: Rect,
    response: &egui::Response,
    view_proj: Mat4,
    ik_handles: &[(usize, BoneId, Vec3, Pos2)],
    t: f64,
) {
    if !response.clicked_by(egui::PointerButton::Primary) {
        return;
    }
    let Some(click_pos) = response.interact_pointer_pos() else {
        return;
    };

    // Priority 1: Screen-space IK Target diamond handles (within 14px)
    for &(actor, bone, _, sp) in ik_handles {
        if click_pos.distance(sp) <= 14.0 {
            state.selection = Selection::IkTarget { actor, bone };
            state.gizmo_mode = GizmoMode::Translate;
            state.status_message = format!("Seleccionado IK Target: {}", bone.label());
            return;
        }
    }

    // Priority 2: Director Camera handle when in Free Orbit
    if !state.use_director_camera {
        let cam_pose = state.sequence.camera.sample(t);
        if let Some(sp) = project_world_to_screen(view_proj, rect, cam_pose.position)
            && click_pos.distance(sp) <= 18.0
        {
            state.selection = Selection::DirectorCamera;
            state.gizmo_mode = GizmoMode::Translate;
            state.status_message = "Seleccionada: Director Camera".to_string();
            return;
        }
    }

    // Priority 3: Exact 3D ray vs OBB against all actors' evaluated mesh parts & Blockbench models
    let (ro, rd) = screen_to_world_ray(view_proj, rect, click_pos);
    let mut best_hit: Option<(f32, Selection, String)> = None;

    for (actor_idx, rig) in state.sequence.actors.iter().enumerate() {
        let (meshes, _) = rig.evaluate_full(t);
        for part in meshes {
            if part.is_overlay {
                continue;
            }
            if let Some(dist) = intersect_ray_obb(ro, rd, part.world_matrix, part.size) {
                if best_hit.as_ref().is_none_or(|(d, _, _)| dist < *d) {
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
    }

    let no_ov = BTreeMap::new();
    for (idx, placed) in state.custom_models.iter().enumerate() {
        for cube in placed
            .model
            .evaluate(placed.position, placed.rotation_deg, &no_ov)
        {
            if let Some(dist) = intersect_ray_obb(ro, rd, cube.world_matrix, cube.size) {
                if best_hit.as_ref().is_none_or(|(d, _, _)| dist < *d) {
                    best_hit = Some((
                        dist,
                        Selection::CustomModel(idx),
                        format!("Blockbench :: {}", placed.model.name),
                    ));
                }
            }
        }
    }

    if let Some((_, sel, label)) = best_hit {
        state.selection = sel;
        if matches!(sel, Selection::ActorBone { bone, .. } if bone != BoneId::Root) {
            state.gizmo_mode = GizmoMode::Rotate;
        } else {
            state.gizmo_mode = GizmoMode::Translate;
        }
        state.status_message = format!("Seleccionado en 3D: {label}");
    }
}

enum AllowedMode {
    TranslateOnly,
    RotateOnly,
    Both,
}

fn active_gizmo_target(state: &StudioState, t: f64) -> Option<(Vec3, AllowedMode, Vec3)> {
    match state.selection {
        Selection::WorldStage => None,
        Selection::DirectorCamera => {
            if state.use_director_camera {
                return None;
            }
            let p = state.sequence.camera.sample(t).position;
            Some((p, AllowedMode::TranslateOnly, p))
        }
        Selection::TriggerZone => Some((
            state.sequence.trigger.center,
            AllowedMode::TranslateOnly,
            state.sequence.trigger.center,
        )),
        Selection::CustomModel(idx) => {
            let m = state.custom_models.get(idx)?;
            let val = if state.gizmo_mode == GizmoMode::Rotate {
                m.rotation_deg
            } else {
                m.position
            };
            Some((m.position, AllowedMode::Both, val))
        }
        Selection::IkTarget { actor, bone } => {
            let rig = state.sequence.actors.get(actor)?;
            let target = rig.ik_target_at(bone, t);
            Some((target, AllowedMode::TranslateOnly, target))
        }
        Selection::ActorBone { actor, bone } => {
            let rig = state.sequence.actors.get(actor)?;
            let (_, bones) = rig.evaluate_full(t);
            let eval = bones.iter().find(|b| b.id == bone)?;
            if bone == BoneId::Root {
                let val = if state.gizmo_mode == GizmoMode::Rotate {
                    rig.bone_rotation_at(BoneId::Root, t)
                } else {
                    rig.root_position.sample(t, Vec3::ZERO)
                };
                Some((eval.world_pivot, AllowedMode::Both, val))
            } else {
                Some((
                    eval.world_pivot,
                    AllowedMode::RotateOnly,
                    rig.bone_rotation_at(bone, t),
                ))
            }
        }
    }
}

fn apply_gizmo_value(state: &mut StudioState, t: f64, mode: GizmoMode, value: Vec3) {
    let interp = state.active_interpolation;
    let eps = 0.5 / state.sequence.fps.max(1.0);
    let can_key = |has_existing: bool| state.auto_key || has_existing;

    match state.selection {
        Selection::DirectorCamera => {
            let has_key = state
                .sequence
                .camera
                .position
                .key_times()
                .iter()
                .any(|&kt| (kt - t).abs() <= eps);
            if can_key(has_key) {
                let mut pose = state.sequence.camera.sample(t);
                pose.position = value;
                state.sequence.camera.set_key(t, pose, interp);
            } else {
                state.status_message =
                    "Auto-Key OFF — enable Auto-Key or press I to insert camera key".to_string();
            }
        }
        Selection::TriggerZone => {
            state.sequence.trigger.center = value;
        }
        Selection::CustomModel(idx) => {
            if let Some(m) = state.custom_models.get_mut(idx) {
                match mode {
                    GizmoMode::Translate => m.position = value,
                    GizmoMode::Rotate => m.rotation_deg = value,
                }
            }
        }
        Selection::IkTarget { actor, bone } => {
            if let Some(rig) = state.sequence.actors.get_mut(actor) {
                let has_key = rig
                    .ik_targets
                    .get(&bone)
                    .is_some_and(|tr| tr.key_times().iter().any(|&kt| (kt - t).abs() <= eps));
                if can_key(has_key) {
                    rig.set_ik_target(bone, t, value, interp);
                } else {
                    state.status_message =
                        "Auto-Key OFF — enable Auto-Key or press I to insert IK key".to_string();
                }
            }
        }
        Selection::ActorBone { actor, bone } => {
            if let Some(rig) = state.sequence.actors.get_mut(actor) {
                match (bone, mode) {
                    (BoneId::Root, GizmoMode::Translate) => {
                        let has_key = rig
                            .root_position
                            .key_times()
                            .iter()
                            .any(|&kt| (kt - t).abs() <= eps);
                        if can_key(has_key) {
                            rig.root_position.set_key(t, value, interp);
                        } else {
                            state.status_message =
                                "Auto-Key OFF — enable Auto-Key or press I to insert root key"
                                    .to_string();
                        }
                    }
                    (_, GizmoMode::Rotate) => {
                        let has_key = rig
                            .bone_rotations_deg
                            .get(&bone)
                            .is_some_and(|tr| tr.key_times().iter().any(|&kt| (kt - t).abs() <= eps));
                        if can_key(has_key) {
                            rig.set_bone_rotation(bone, t, value, interp);
                        } else {
                            state.status_message =
                                "Auto-Key OFF — enable Auto-Key or press I to insert bone key"
                                    .to_string();
                        }
                    }
                    _ => {}
                }
            }
        }
        Selection::WorldStage => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
