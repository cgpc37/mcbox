//! Interactive 3D Viewport Picking (OBB raycast) and Blender/Godot-style Transform Gizmos
//! (Translate arrows & Rotate rings) rendered directly over any Perspective or Orthographic
//! 3D Viewport pane via `egui::Painter`.

use crate::ui::{
    Selection, StudioCommand, StudioState, ViewportCameraBinding, ViewportId,
};
use egui::{Color32, Pos2, Rect, Stroke, Vec2};
use glam::{Mat4, Quat, Vec3, Vec4};
use std::collections::BTreeMap;
use studio_cinematics::LightKind;
use studio_gameplay::InteractionKind;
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
    pub viewport_id: ViewportId,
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
    let ik_handles = draw_scene_handles(state, &painter, view_proj, rect, t);

    // 2. Determine active gizmo pivot & supported mode for current Selection
    let Some((pivot_world, allowed_mode, current_value)) =
        active_gizmo_target(state, t, is_director)
    else {
        if allow_click_pick {
            return handle_click_pick(state, rect, response, view_proj, &ik_handles, is_director);
        }
        return false;
    };

    let effective_mode = match allowed_mode {
        AllowedMode::TranslateOnly => GizmoMode::Translate,
        AllowedMode::RotateOnly => GizmoMode::Rotate,
        AllowedMode::Both => state.gizmo_mode,
    };

    let gizmo_world_len = if camera_binding.is_ortho() {
        (ortho_half_height * 0.24).max(0.6)
    } else {
        (pivot_world - eye_pos).length().max(0.8) * 0.16
    };

    // 3. Draw Translate arrows or Rotate rings & perform hit-testing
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
                    let tip_world = pivot_world + axis.vec() * gizmo_world_len;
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
                            || (drag_in_this_vp.is_none() && hovered_axis == Some(axis));
                        let col = axis.color(active);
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
                    let active = drag_in_this_vp.is_some_and(|d| d.axis == axis)
                        || (drag_in_this_vp.is_none() && hovered_axis == Some(axis));
                    let col = axis.color(active);
                    let stroke_w = if active { 3.2 } else { 2.0 };
                    painter.add(egui::Shape::line(pts, Stroke::new(stroke_w, col)));
                }
                painter.circle_filled(pivot_screen, 3.5, Color32::WHITE);
            }
        }
    }

    if response.hovered() {
        state.gizmo.hovered_axis = hovered_axis;
    }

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
            viewport_id: vp_id,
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
                        closest_point_on_axis(drag.origin_world, drag.axis.vec(), ro, rd)
                    {
                        let raw_delta = cur_t - drag.start_axis_t;
                        let delta = state.snap_step.snap_val(raw_delta);
                        let new_pos = drag.start_value + drag.axis.vec() * delta;
                        apply_gizmo_value(state, t, GizmoMode::Translate, new_pos);
                        drag.last_delta_display = format!("{}: {:+.2} blk", drag.axis.label(), delta);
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
                        delta_deg,
                    );
                    apply_gizmo_value(state, t, GizmoMode::Rotate, new_rot);
                    drag.last_delta_display =
                        format!("Rot {}: {:+.1}°", drag.axis.label(), delta_deg);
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
        let Some(sp) = project_world_to_screen(view_proj, rect, light.position) else {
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
            let tip = light.position + dir * 2.2;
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
        let Some(sp) = project_world_to_screen(view_proj, rect, emitter.position) else {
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
                painter.add(egui::Shape::line(
                    ring_pts,
                    Stroke::new(
                        1.5,
                        Color32::from_rgba_unmultiplied(
                            base_col.r(),
                            base_col.g(),
                            base_col.b(),
                            190,
                        ),
                    ),
                ));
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

fn compute_rotated_value(
    selection: Selection,
    start_value: Vec3,
    axis: GizmoAxis,
    delta_deg: f32,
) -> Vec3 {
    if matches!(selection, Selection::SceneLight(_)) {
        let start_dir = start_value.normalize_or_zero();
        let base = if start_dir.length_squared() < 1e-6 {
            -Vec3::Y
        } else {
            start_dir
        };
        let q = Quat::from_axis_angle(axis.vec(), delta_deg.to_radians());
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

/// Applies an incremental axis drag (in blocks for Translate or degrees for Rotate) to the active
/// selection using `state.snap_step`, returning `true` when the selection has an active gizmo target.
pub fn drag_gizmo_axis_delta(
    state: &mut StudioState,
    t: f64,
    axis: GizmoAxis,
    mode: GizmoMode,
    raw_delta: f32,
) -> bool {
    let prev_mode = state.gizmo_mode;
    state.gizmo_mode = mode;
    let Some((_, allowed, start_value)) = active_gizmo_target(state, t, false) else {
        state.gizmo_mode = prev_mode;
        return false;
    };
    let effective_mode = match allowed {
        AllowedMode::TranslateOnly => GizmoMode::Translate,
        AllowedMode::RotateOnly => GizmoMode::Rotate,
        AllowedMode::Both => mode,
    };
    let new_val = match effective_mode {
        GizmoMode::Translate => {
            let delta = state.snap_step.snap_val(raw_delta);
            start_value + axis.vec() * delta
        }
        GizmoMode::Rotate => {
            let delta_deg = state.snap_step.snap_deg(raw_delta);
            compute_rotated_value(state.selection, start_value, axis, delta_deg)
        }
    };
    apply_gizmo_value(state, t, effective_mode, new_val);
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
        let mat = Mat4::from_translation(light.position);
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
        let mat = Mat4::from_translation(emitter.position);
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

    for (idx, inter) in state.npc_world.interactions.iter().enumerate() {
        let hit_radius = inter.radius.clamp(0.55, 1.25);
        if let Some(dist) = intersect_ray_sphere(ro, rd, inter.position, hit_radius)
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
            if let Some(dist) = intersect_ray_obb(ro, rd, part.world_matrix, part.size)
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
        for cube in placed
            .model
            .evaluate(placed.position, placed.rotation_deg, &no_ov)
        {
            if let Some(dist) = intersect_ray_obb(ro, rd, cube.world_matrix, cube.size)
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
        if let Some(dist) = intersect_ray_obb(ro, rd, box_mat, Vec3::new(0.8, 1.8, 0.8))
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
        match sel {
            Selection::LiveEntity(id) => {
                state.telemetry.selected_entity_id = Some(id);
            }
            Selection::SceneLight(idx) => {
                state.cinematics.lighting.selected_light = Some(idx);
            }
            _ => {}
        }
        if matches!(sel, Selection::ActorBone { bone, .. } if bone != BoneId::Root) {
            state.gizmo_mode = GizmoMode::Rotate;
        } else {
            state.gizmo_mode = GizmoMode::Translate;
        }
        state.status_message = format!("Selected in 3D: {label}");
        Some(sel)
    } else {
        None
    }
}

enum AllowedMode {
    TranslateOnly,
    RotateOnly,
    Both,
}

fn active_gizmo_target(
    state: &StudioState,
    t: f64,
    is_director: bool,
) -> Option<(Vec3, AllowedMode, Vec3)> {
    match state.selection {
        Selection::WorldStage => None,
        Selection::DirectorCamera => {
            if is_director {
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
        Selection::SceneLight(idx) => {
            let light = state.cinematics.lighting.lights.get(idx)?;
            if let Some(dir) = light.kind.normalized_direction() {
                let val = if state.gizmo_mode == GizmoMode::Rotate {
                    dir
                } else {
                    light.position
                };
                Some((light.position, AllowedMode::Both, val))
            } else {
                Some((light.position, AllowedMode::TranslateOnly, light.position))
            }
        }
        Selection::ParticleEmitter(idx) => {
            let emitter = state.cinematics.lighting.emitters.get(idx)?;
            Some((emitter.position, AllowedMode::TranslateOnly, emitter.position))
        }
        Selection::Interaction(idx) => {
            let inter = state.npc_world.interactions.get(idx)?;
            Some((inter.position, AllowedMode::TranslateOnly, inter.position))
        }
        Selection::CustomModel(idx) => {
            let m = state.custom_models.get(idx)?;
            let val = if state.gizmo_mode == GizmoMode::Rotate {
                m.rotation_deg
            } else {
                m.position
            };
            Some((m.position, AllowedMode::Both, val))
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
            Some((ent.pos + Vec3::new(0.0, 0.9, 0.0), AllowedMode::Both, val))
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

pub fn apply_gizmo_value(state: &mut StudioState, t: f64, mode: GizmoMode, value: Vec3) {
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
                            _ => {}
                        }
                    }
                }
            }
            if updated {
                state.cinematics.lighting.selected_light = Some(idx);
                state.sync_extensions_to_sequence();
            }
        }
        Selection::ParticleEmitter(idx) => {
            if mode == GizmoMode::Translate
                && let Some(emitter) = state.cinematics.lighting.emitters.get_mut(idx)
            {
                emitter.position = value;
                state.sync_extensions_to_sequence();
            }
        }
        Selection::Interaction(idx) => {
            if mode == GizmoMode::Translate
                && let Some(inter) = state.npc_world.interactions.get_mut(idx)
            {
                inter.position = value;
                state.sync_extensions_to_sequence();
            }
        }
        Selection::CustomModel(idx) => {
            if let Some(m) = state.custom_models.get_mut(idx) {
                match mode {
                    GizmoMode::Translate => m.position = value,
                    GizmoMode::Rotate => m.rotation_deg = value,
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
                match mode {
                    GizmoMode::Translate => ent.pos = value,
                    GizmoMode::Rotate => {
                        ent.pitch = value.x.clamp(-90.0, 90.0);
                        ent.yaw = value.y;
                    }
                }
                let cmd = StudioCommand::MoveEntity {
                    id: ent.id,
                    pos: ent.pos,
                    yaw: ent.yaw,
                    pitch: ent.pitch,
                };
                state.pending_commands.push(cmd);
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
}
