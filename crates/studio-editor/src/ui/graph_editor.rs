//! Interactive Bezier Graph Editor (F-Curves) visualizing and editing live X/Y/Z channels.

use super::theme;
use super::{GraphDragTarget, Selection, StudioState};
use egui::{Color32, Pos2, Rect, Sense, Stroke, Vec2};
use glam::Vec3;
use studio_timeline::{BoneId, Interpolation, Vec3Track};

pub fn draw_graph_editor(state: &mut StudioState, ui: &mut egui::Ui) {
    let title: String = match state.selection {
        Selection::DirectorCamera => "Director Camera :: Position (X/Y/Z)".to_string(),
        Selection::ActorBone { actor, bone } => {
            if let Some(rig) = state.sequence.actors.get(actor) {
                if bone == BoneId::Root {
                    format!("{} :: Root Position (X/Y/Z)", rig.name)
                } else {
                    format!("{} :: {} Rotation (X/Y/Z)", rig.name, bone.label())
                }
            } else {
                "No Actor Selected".to_string()
            }
        }
        Selection::IkTarget { actor, bone } => {
            if let Some(rig) = state.sequence.actors.get(actor) {
                format!("{} :: {} IK Target (X/Y/Z)", rig.name, bone.label())
            } else {
                "No Actor Selected".to_string()
            }
        }
        _ => "Select a Bone, IK Target or Director Camera to edit F-Curves".to_string(),
    };

    let mut convert_all_bezier = false;
    ui.horizontal(|ui| {
        ui.strong(&title);
        ui.separator();
        ui.selectable_value(&mut state.graph_axis_filter, None, "All");
        ui.selectable_value(
            &mut state.graph_axis_filter,
            Some(0),
            egui::RichText::new("X").color(theme::AXIS_X).strong(),
        );
        ui.selectable_value(
            &mut state.graph_axis_filter,
            Some(1),
            egui::RichText::new("Y").color(theme::AXIS_Y).strong(),
        );
        ui.selectable_value(
            &mut state.graph_axis_filter,
            Some(2),
            egui::RichText::new("Z").color(theme::AXIS_Z).strong(),
        );
        ui.separator();
        if ui
            .small_button("Convert to Bezier")
            .on_hover_text("Enable draggable Bezier tangent handles on all keys in this track")
            .clicked()
        {
            convert_all_bezier = true;
        }
        ui.small("Drag Keyframes or Bezier Handles");
    });
    ui.separator();

    let avail = ui.available_size().max(Vec2::new(240.0, 110.0));
    let (rect, response) = ui.allocate_exact_size(avail, Sense::click_and_drag());
    let dur = state.sequence.duration.max(0.001);

    let painter = ui.painter();
    painter.rect_filled(rect, 4.0, Color32::from_rgb(20, 22, 27));

    // Darkened outside playback range
    let total_f = state.sequence.total_frames().max(1) as f32;
    let rx0 = rect.left() + (state.play_range.0 as f32 / total_f) * rect.width();
    let rx1 = rect.left() + (state.play_range.1 as f32 / total_f) * rect.width();
    if rx0 > rect.left() {
        painter.rect_filled(
            Rect::from_min_max(rect.left_top(), Pos2::new(rx0, rect.bottom())),
            0.0,
            theme::RANGE_OUTSIDE_SHADE,
        );
    }
    if rx1 < rect.right() {
        painter.rect_filled(
            Rect::from_min_max(Pos2::new(rx1, rect.top()), rect.right_bottom()),
            0.0,
            theme::RANGE_OUTSIDE_SHADE,
        );
    }

    for i in 1..4 {
        let y = rect.top() + rect.height() * (i as f32 / 4.0);
        painter.line_segment(
            [Pos2::new(rect.left(), y), Pos2::new(rect.right(), y)],
            Stroke::new(1.0, Color32::from_rgb(36, 40, 48)),
        );
    }

    let track_mut: Option<&mut Vec3Track> = match state.selection {
        Selection::DirectorCamera => Some(&mut state.sequence.camera.position),
        Selection::ActorBone { actor, bone } => {
            state.sequence.actors.get_mut(actor).and_then(|rig| {
                if bone == BoneId::Root {
                    Some(&mut rig.root_position)
                } else {
                    rig.bone_rotations_deg.get_mut(&bone)
                }
            })
        }
        Selection::IkTarget { actor, bone } => state
            .sequence
            .actors
            .get_mut(actor)
            .and_then(|rig| rig.ik_targets.get_mut(&bone)),
        _ => None,
    };

    let mut scrub_playhead = true;
    if let Some(tr) = track_mut {
        if convert_all_bezier {
            for ch in [&mut tr.x, &mut tr.y, &mut tr.z] {
                for k in &mut ch.keys {
                    k.interpolation = Interpolation::Bezier;
                }
            }
            state.active_interpolation = Interpolation::Bezier;
            state.status_message =
                "Converted track to Bezier handles — drag diamonds to shape curve".to_string();
        }

        let samples = 128usize;
        let mut min_v = -10.0f32;
        let mut max_v = 10.0f32;
        let mut pts = Vec::with_capacity(samples + 1);
        for i in 0..=samples {
            let t = (i as f64 / samples as f64) * dur;
            let v = tr.sample(t, Vec3::ZERO);
            min_v = min_v.min(v.x).min(v.y).min(v.z);
            max_v = max_v.max(v.x).max(v.y).max(v.z);
            pts.push((t, v));
        }
        for ch in [&tr.x, &tr.y, &tr.z] {
            for k in &ch.keys {
                min_v = min_v
                    .min(k.value)
                    .min(k.value + k.in_tangent[1])
                    .min(k.value + k.out_tangent[1]);
                max_v = max_v
                    .max(k.value)
                    .max(k.value + k.in_tangent[1])
                    .max(k.value + k.out_tangent[1]);
            }
        }
        let pad = ((max_v - min_v) * 0.14).max(1.5);
        min_v -= pad;
        max_v += pad;
        let range = (max_v - min_v).max(1e-3);

        let to_pos = |t: f64, v: f32| {
            let x = rect.left() + (t / dur) as f32 * rect.width();
            let y = rect.bottom() - ((v - min_v) / range) * rect.height();
            Pos2::new(x, y)
        };
        let from_pos = |p: Pos2| -> (f64, f32) {
            let t = (((p.x - rect.left()) / rect.width().max(1.0)).clamp(0.0, 1.0) as f64) * dur;
            let v = min_v + ((rect.bottom() - p.y) / rect.height().max(1.0)) * range;
            (t, v)
        };

        let axis_colors = [theme::AXIS_X, theme::AXIS_Y, theme::AXIS_Z];
        let axis_visible = |axis: usize| state.graph_axis_filter.is_none_or(|f| f == axis);

        if response.drag_started_by(egui::PointerButton::Primary)
            && let Some(pointer) = response.interact_pointer_pos()
        {
            let mut best: Option<(f32, GraphDragTarget)> = None;
            let channels = [&tr.x, &tr.y, &tr.z];
            for (axis, ch) in channels.iter().enumerate() {
                if !axis_visible(axis) {
                    continue;
                }
                for (ki, k) in ch.keys.iter().enumerate() {
                    if k.interpolation == Interpolation::Bezier && ki + 1 < ch.keys.len() {
                        let seg_dt = (ch.keys[ki + 1].time - k.time).max(1e-4);
                        let hp = to_pos(
                            k.time + seg_dt * k.out_tangent[0] as f64,
                            k.value + k.out_tangent[1],
                        );
                        let d = pointer.distance(hp);
                        if d < 11.0 && best.is_none_or(|(bd, _)| d < bd) {
                            best = Some((d, GraphDragTarget::OutHandle { axis, key_idx: ki }));
                        }
                    }
                    if ki > 0 && ch.keys[ki - 1].interpolation == Interpolation::Bezier {
                        let seg_dt = (k.time - ch.keys[ki - 1].time).max(1e-4);
                        let hp = to_pos(
                            k.time + seg_dt * k.in_tangent[0] as f64,
                            k.value + k.in_tangent[1],
                        );
                        let d = pointer.distance(hp);
                        if d < 11.0 && best.is_none_or(|(bd, _)| d < bd) {
                            best = Some((d, GraphDragTarget::InHandle { axis, key_idx: ki }));
                        }
                    }
                    let kp = to_pos(k.time, k.value);
                    let d = pointer.distance(kp);
                    if d < 10.0 && best.is_none_or(|(bd, _)| d < bd) {
                        best = Some((d, GraphDragTarget::Keyframe { axis, key_idx: ki }));
                    }
                }
            }
            state.graph_drag = best.map(|(_, target)| target);
        }

        if response.dragged_by(egui::PointerButton::Primary)
            && let Some(drag) = state.graph_drag
            && let Some(pointer) = response.interact_pointer_pos()
        {
            scrub_playhead = false;
            let (pt_t, pt_v) = from_pos(pointer);
            let ch = match drag {
                GraphDragTarget::Keyframe { axis, .. }
                | GraphDragTarget::InHandle { axis, .. }
                | GraphDragTarget::OutHandle { axis, .. } => match axis {
                    0 => &mut tr.x,
                    1 => &mut tr.y,
                    _ => &mut tr.z,
                },
            };
            match drag {
                GraphDragTarget::Keyframe { key_idx, .. } => {
                    if key_idx < ch.keys.len() {
                        let min_t = if key_idx > 0 {
                            ch.keys[key_idx - 1].time + 0.02
                        } else {
                            0.0
                        };
                        let max_t = if key_idx + 1 < ch.keys.len() {
                            ch.keys[key_idx + 1].time - 0.02
                        } else {
                            dur
                        };
                        ch.keys[key_idx].time = pt_t.clamp(min_t, max_t);
                        ch.keys[key_idx].value = pt_v;
                    }
                }
                GraphDragTarget::OutHandle { key_idx, .. } => {
                    if key_idx + 1 < ch.keys.len() {
                        let k_time = ch.keys[key_idx].time;
                        let k_val = ch.keys[key_idx].value;
                        let seg_dt = (ch.keys[key_idx + 1].time - k_time).max(1e-4);
                        let frac = ((pt_t - k_time) / seg_dt) as f32;
                        ch.keys[key_idx].out_tangent = [frac.clamp(0.02, 0.96), pt_v - k_val];
                    }
                }
                GraphDragTarget::InHandle { key_idx, .. } => {
                    if key_idx > 0 && key_idx < ch.keys.len() {
                        let k_time = ch.keys[key_idx].time;
                        let k_val = ch.keys[key_idx].value;
                        let seg_dt = (k_time - ch.keys[key_idx - 1].time).max(1e-4);
                        let frac = ((pt_t - k_time) / seg_dt) as f32;
                        ch.keys[key_idx].in_tangent = [frac.clamp(-0.96, -0.02), pt_v - k_val];
                    }
                }
            }
        }
        if response.drag_stopped() {
            state.graph_drag = None;
        }

        for (i, pt) in pts.iter_mut().enumerate() {
            let t = (i as f64 / samples as f64) * dur;
            *pt = (t, tr.sample(t, Vec3::ZERO));
        }

        let channels = [&tr.x, &tr.y, &tr.z];
        let projs: [fn(Vec3) -> f32; 3] = [|v| v.x, |v| v.y, |v| v.z];
        for axis in 0..3 {
            if !axis_visible(axis) {
                continue;
            }
            let ch = channels[axis];
            let color = axis_colors[axis];
            let line: Vec<Pos2> = pts.iter().map(|&(t, v)| to_pos(t, projs[axis](v))).collect();
            painter.add(egui::Shape::line(line, Stroke::new(1.9, color)));

            for (ki, k) in ch.keys.iter().enumerate() {
                let kp = to_pos(k.time, k.value);
                if k.interpolation == Interpolation::Bezier && ki + 1 < ch.keys.len() {
                    let seg_dt = (ch.keys[ki + 1].time - k.time).max(1e-4);
                    let hp = to_pos(
                        k.time + seg_dt * k.out_tangent[0] as f64,
                        k.value + k.out_tangent[1],
                    );
                    painter.line_segment(
                        [kp, hp],
                        Stroke::new(1.1, Color32::from_rgba_unmultiplied(245, 225, 110, 190)),
                    );
                    draw_handle_diamond(painter, hp, Color32::from_rgb(255, 225, 90));
                }
                if ki > 0 && ch.keys[ki - 1].interpolation == Interpolation::Bezier {
                    let seg_dt = (k.time - ch.keys[ki - 1].time).max(1e-4);
                    let hp = to_pos(
                        k.time + seg_dt * k.in_tangent[0] as f64,
                        k.value + k.in_tangent[1],
                    );
                    painter.line_segment(
                        [kp, hp],
                        Stroke::new(1.1, Color32::from_rgba_unmultiplied(245, 225, 110, 190)),
                    );
                    draw_handle_diamond(painter, hp, Color32::from_rgb(255, 225, 90));
                }
                painter.circle_filled(kp, 4.2, color);
                painter.circle_stroke(kp, 4.2, Stroke::new(1.0, Color32::BLACK));
            }
        }

        painter.text(
            rect.left_top() + Vec2::new(6.0, 4.0),
            egui::Align2::LEFT_TOP,
            format!("{max_v:.1}"),
            egui::FontId::monospace(10.0),
            theme::TEXT_MUTED,
        );
        painter.text(
            rect.left_bottom() + Vec2::new(6.0, -4.0),
            egui::Align2::LEFT_BOTTOM,
            format!("{min_v:.1}"),
            egui::FontId::monospace(10.0),
            theme::TEXT_MUTED,
        );
    }

    if scrub_playhead
        && (response.clicked() || response.dragged())
        && let Some(pos) = response.interact_pointer_pos()
    {
        let norm = ((pos.x - rect.left()) / rect.width().max(1.0)).clamp(0.0, 1.0);
        state.sequence.current_time = norm as f64 * dur;
        state.sequence.playing = false;
    }

    let play_x = rect.left() + (state.sequence.current_time / dur) as f32 * rect.width();
    painter.line_segment(
        [Pos2::new(play_x, rect.top()), Pos2::new(play_x, rect.bottom())],
        Stroke::new(2.0, theme::DANGER_RED),
    );
}

fn draw_handle_diamond(painter: &egui::Painter, center: Pos2, fill: Color32) {
    let r = 4.2;
    let pts = vec![
        Pos2::new(center.x, center.y - r),
        Pos2::new(center.x + r, center.y),
        Pos2::new(center.x, center.y + r),
        Pos2::new(center.x - r, center.y),
    ];
    painter.add(egui::Shape::convex_polygon(
        pts,
        fill,
        Stroke::new(1.0, Color32::BLACK),
    ));
}
