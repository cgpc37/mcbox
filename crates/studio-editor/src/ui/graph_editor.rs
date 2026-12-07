//! Interactive Bezier Graph Editor (F-Curves):
//! - Multi-channel curve overlay across selected dope-sheet tracks/actors (color-coded by axis)
//! - Direct editing of [`studio_timeline::EnvCurves`] (`time_of_day`, `postfx_blend`, `fade`, `letterbox`)
//! - Draggable keyframes & Bezier in/out handles plus quick tangent presets (**Flatten | Auto-Clamp | Linear**).

use super::dope_sheet::DopeTrackId;
use super::theme;
use super::{GraphDragTarget, Selection, StudioState};
use egui::{Color32, Id, Pos2, Rect, Sense, Stroke, Vec2};
use glam::Vec3;
use std::collections::BTreeSet;
use studio_timeline::{BoneId, Channel, EnvChannelId, Interpolation, SequencerDoc, Vec3Track};

#[derive(Clone, Copy, Debug)]
enum EnvDragTarget {
    Keyframe(usize),
    InHandle(usize),
    OutHandle(usize),
}

/// Applies flat (horizontal) Bezier tangents to every keyframe in `ch`.
pub fn apply_tangent_flatten(ch: &mut Channel) {
    for k in &mut ch.keys {
        k.interpolation = Interpolation::Bezier;
        k.in_tangent = [-0.33, 0.0];
        k.out_tangent = [0.33, 0.0];
    }
}

/// Applies Blender-style Auto-Clamped Bezier tangents to `ch` (smooth flow with zero overshoot at extrema).
pub fn apply_tangent_auto_clamp(ch: &mut Channel) {
    let n = ch.keys.len();
    if n == 0 {
        return;
    }
    let snapshot = ch.keys.clone();
    for (i, k) in ch.keys.iter_mut().enumerate() {
        k.interpolation = Interpolation::Bezier;
        if i == 0 || i + 1 == n {
            k.in_tangent = [-0.33, 0.0];
            k.out_tangent = [0.33, 0.0];
            continue;
        }
        let prev = snapshot[i - 1];
        let curr = snapshot[i];
        let next = snapshot[i + 1];
        let d_prev = curr.value - prev.value;
        let d_next = next.value - curr.value;
        if d_prev * d_next <= 0.0 {
            // Local extremum or plateau: flatten handles to prevent overshoot
            k.in_tangent = [-0.33, 0.0];
            k.out_tangent = [0.33, 0.0];
        } else {
            let span_t = (next.time - prev.time).max(1e-4) as f32;
            let slope = (next.value - prev.value) / span_t;
            let dt_in = (curr.time - prev.time).max(1e-4) as f32;
            let dt_out = (next.time - curr.time).max(1e-4) as f32;
            let max_in = d_prev.abs() * 0.5;
            let max_out = d_next.abs() * 0.5;
            let in_dv = (-slope * dt_in * 0.33).clamp(-max_in, max_in);
            let out_dv = (slope * dt_out * 0.33).clamp(-max_out, max_out);
            k.in_tangent = [-0.33, in_dv];
            k.out_tangent = [0.33, out_dv];
        }
    }
}

/// Converts every keyframe in `ch` to linear interpolation with straight tangent handles.
pub fn apply_tangent_linear(ch: &mut Channel) {
    let n = ch.keys.len();
    let snapshot = ch.keys.clone();
    for (i, k) in ch.keys.iter_mut().enumerate() {
        k.interpolation = Interpolation::Linear;
        let in_dv = if i > 0 {
            (snapshot[i - 1].value - snapshot[i].value) * 0.33
        } else {
            0.0
        };
        let out_dv = if i + 1 < n {
            (snapshot[i + 1].value - snapshot[i].value) * 0.33
        } else {
            0.0
        };
        k.in_tangent = [-0.33, in_dv];
        k.out_tangent = [0.33, out_dv];
    }
}

#[derive(Clone, Copy)]
enum TangentPreset {
    Flatten,
    AutoClamp,
    Linear,
    ConvertBezier,
}

fn apply_preset_to_channel(ch: &mut Channel, preset: TangentPreset) {
    match preset {
        TangentPreset::Flatten => apply_tangent_flatten(ch),
        TangentPreset::AutoClamp => apply_tangent_auto_clamp(ch),
        TangentPreset::Linear => apply_tangent_linear(ch),
        TangentPreset::ConvertBezier => {
            for k in &mut ch.keys {
                k.interpolation = Interpolation::Bezier;
            }
        }
    }
}

fn env_channel_color(id: EnvChannelId) -> Color32 {
    match id {
        EnvChannelId::TimeOfDay => Color32::from_rgb(248, 198, 78),
        EnvChannelId::PostFxBlend => Color32::from_rgb(186, 146, 248),
        EnvChannelId::Fade => Color32::from_rgb(192, 202, 220),
        EnvChannelId::Letterbox => Color32::from_rgb(92, 212, 196),
    }
}

/// Collects secondary selected tracks from the Dope Sheet for multi-channel curve overlay.
fn collect_overlay_tracks(
    state: &StudioState,
    primary_track: Option<DopeTrackId>,
) -> Vec<(DopeTrackId, String)> {
    let mut tracks: BTreeSet<DopeTrackId> = BTreeSet::new();
    for kref in &state.dope_sheet.selected_keys {
        if Some(kref.track) == primary_track {
            continue;
        }
        match kref.track {
            DopeTrackId::Camera
            | DopeTrackId::ActorRootPos(_)
            | DopeTrackId::ActorBoneRot { .. }
            | DopeTrackId::LimbBend { .. }
            | DopeTrackId::IkTarget { .. } => {
                tracks.insert(kref.track);
            }
            DopeTrackId::CameraCut
            | DopeTrackId::Event
            | DopeTrackId::Env(_)
            | DopeTrackId::Audio(_) => {}
        }
    }
    tracks
        .into_iter()
        .map(|tid| {
            let label = match tid {
                DopeTrackId::Camera => "Director Cam".to_string(),
                DopeTrackId::ActorRootPos(a) => {
                    let name = state
                        .sequence
                        .actors
                        .get(a)
                        .map(|r| r.name.as_str())
                        .unwrap_or("Actor");
                    format!("{name}::Root")
                }
                DopeTrackId::ActorBoneRot { actor, bone } => {
                    let name = state
                        .sequence
                        .actors
                        .get(actor)
                        .map(|r| r.name.as_str())
                        .unwrap_or("Actor");
                    format!("{name}::{}", bone.label())
                }
                DopeTrackId::LimbBend { actor, bone } => {
                    let name = state
                        .sequence
                        .actors
                        .get(actor)
                        .map(|r| r.name.as_str())
                        .unwrap_or("Actor");
                    format!("{name}::{} Bend", bone.label())
                }
                DopeTrackId::IkTarget { actor, bone } => {
                    let name = state
                        .sequence
                        .actors
                        .get(actor)
                        .map(|r| r.name.as_str())
                        .unwrap_or("Actor");
                    format!("{name}::{} IK", bone.label())
                }
                _ => String::new(),
            };
            (tid, label)
        })
        .collect()
}

pub fn draw_graph_editor(state: &mut StudioState, ui: &mut egui::Ui) {
    let overlay_id = Id::unique("graph_editor_overlay_selected");
    let mut overlay_selected = ui.data_mut(|d| *d.get_temp_mut_or(overlay_id, true));

    let active_env = state.dope_sheet.active_env_channel;

    let title: String = if let Some(env_id) = active_env {
        format!("Environment :: {}", env_id.label())
    } else {
        match state.selection {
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
            _ => "Select a Bone, IK Target, Camera, or Env Curve to edit F-Curves".to_string(),
        }
    };

    let mut tangent_preset: Option<TangentPreset> = None;
    let mut add_env_key = false;

    // Clean 2-row grouped header: Row 1 (Target | View), Row 2 (Axis | Tangents)
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 5.0;
        ui.label(
            egui::RichText::new("Target")
                .size(10.5)
                .strong()
                .color(theme::TEXT_MUTED),
        );
        if ui
            .selectable_label(state.dope_sheet.active_env_channel.is_none(), "Selection")
            .on_hover_text("Edit F-Curves of the selected Actor Bone / IK Target / Camera")
            .clicked()
        {
            state.dope_sheet.active_env_channel = None;
        }
        for env_id in EnvChannelId::ALL {
            let active = state.dope_sheet.active_env_channel == Some(env_id);
            let txt = egui::RichText::new(env_id.short_label())
                .size(11.0)
                .color(env_channel_color(env_id));
            if ui
                .selectable_label(active, txt)
                .on_hover_text(format!("Edit Environment curve: {}", env_id.label()))
                .clicked()
            {
                state.dope_sheet.active_env_channel = Some(env_id);
            }
        }

        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if state.dope_sheet.active_env_channel.is_none() {
                if ui
                    .checkbox(&mut overlay_selected, "Overlay")
                    .on_hover_text(
                        "Overlay F-curves of all tracks selected in the Dope Sheet across actors",
                    )
                    .changed()
                {
                    ui.data_mut(|d| d.insert_temp(overlay_id, overlay_selected));
                }
                ui.label(
                    egui::RichText::new("View")
                        .size(10.5)
                        .strong()
                        .color(theme::TEXT_MUTED),
                );
            } else if theme::styled_button(ui, "+ Key @ Playhead", theme::ButtonRole::Primary)
                .on_hover_text("Insert an environment curve keyframe at the current playhead")
                .clicked()
            {
                add_env_key = true;
            }
        });
    });

    ui.add_space(2.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 5.0;
        if state.dope_sheet.active_env_channel.is_none() {
            ui.label(
                egui::RichText::new("Axis")
                    .size(10.5)
                    .strong()
                    .color(theme::TEXT_MUTED),
            );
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
        }

        ui.label(
            egui::RichText::new("Tangents")
                .size(10.5)
                .strong()
                .color(theme::TEXT_MUTED),
        );
        if theme::styled_button(ui, "Flatten", theme::ButtonRole::Secondary)
            .on_hover_text("Set horizontal Bezier tangents on all keys in the active curve")
            .clicked()
        {
            tangent_preset = Some(TangentPreset::Flatten);
        }
        if theme::styled_button(ui, "Auto-Clamp", theme::ButtonRole::Secondary)
            .on_hover_text(
                "Compute smooth Auto-Clamped Bezier tangents with zero overshoot at peaks/valleys",
            )
            .clicked()
        {
            tangent_preset = Some(TangentPreset::AutoClamp);
        }
        if theme::styled_button(ui, "Linear", theme::ButtonRole::Secondary)
            .on_hover_text("Set linear interpolation between keyframes")
            .clicked()
        {
            tangent_preset = Some(TangentPreset::Linear);
        }
        if theme::styled_button(ui, "Bezier", theme::ButtonRole::Secondary)
            .on_hover_text("Enable draggable Bezier tangent handles on all keys in this track")
            .clicked()
        {
            tangent_preset = Some(TangentPreset::ConvertBezier);
        }

        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.add(
                egui::Label::new(
                    egui::RichText::new(&title)
                        .size(11.0)
                        .color(theme::TEXT_SECONDARY),
                )
                .truncate(),
            )
            .on_hover_text(&title);
        });
    });
    ui.separator();

    let avail = ui.available_size().max(Vec2::new(240.0, 110.0));
    let (rect, response) = ui.allocate_exact_size(avail, Sense::click_and_drag());
    let dur = state.sequence.duration.max(0.001);

    let painter = ui.painter();
    painter.rect_filled(rect, 4.0, theme::BG_VOID);
    painter.rect_stroke(
        rect,
        4.0,
        Stroke::new(1.0, theme::BORDER_SUBTLE),
        egui::StrokeKind::Inside,
    );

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
            Stroke::new(1.0, theme::BORDER_SUBTLE),
        );
    }

    let mut scrub_playhead = true;

    if let Some(env_id) = state.dope_sheet.active_env_channel {
        let mut seq_doc = SequencerDoc::from_sequence(&state.sequence);
        let mut dirty = false;
        let (v_lo, v_hi) = env_id.value_range();
        let default_v = env_id.default_key_value();
        let ch = seq_doc.env.channel_mut(env_id);

        if add_env_key {
            let t = state.sequence.current_time;
            let v = ch.sample(t, default_v).clamp(v_lo, v_hi);
            ch.set_key(t, v, state.active_interpolation);
            dirty = true;
            state.status_message = format!(
                "Keyed {} = {v:.2} @ frame {}",
                env_id.label(),
                state.sequence.current_frame()
            );
        }
        if let Some(preset) = tangent_preset {
            apply_preset_to_channel(ch, preset);
            dirty = true;
            if matches!(
                preset,
                TangentPreset::Flatten | TangentPreset::AutoClamp | TangentPreset::ConvertBezier
            ) {
                state.active_interpolation = Interpolation::Bezier;
            } else {
                state.active_interpolation = Interpolation::Linear;
            }
            state.status_message = format!("Updated {} tangents", env_id.label());
        }

        let mut min_v = v_lo;
        let mut max_v = v_hi;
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
        let pad = ((max_v - min_v) * 0.1).max(0.08);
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

        let env_drag_id = Id::unique("graph_editor_env_drag");
        let mut env_drag: Option<EnvDragTarget> = ui.data_mut(|d| d.get_temp(env_drag_id));

        if response.drag_started_by(egui::PointerButton::Primary)
            && let Some(pointer) = response.interact_pointer_pos()
        {
            let mut best: Option<(f32, EnvDragTarget)> = None;
            for (ki, k) in ch.keys.iter().enumerate() {
                if k.interpolation == Interpolation::Bezier && ki + 1 < ch.keys.len() {
                    let seg_dt = (ch.keys[ki + 1].time - k.time).max(1e-4);
                    let hp = to_pos(
                        k.time + seg_dt * k.out_tangent[0] as f64,
                        k.value + k.out_tangent[1],
                    );
                    let d = pointer.distance(hp);
                    if d < 11.0 && best.is_none_or(|(bd, _)| d < bd) {
                        best = Some((d, EnvDragTarget::OutHandle(ki)));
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
                        best = Some((d, EnvDragTarget::InHandle(ki)));
                    }
                }
                let kp = to_pos(k.time, k.value);
                let d = pointer.distance(kp);
                if d < 10.0 && best.is_none_or(|(bd, _)| d < bd) {
                    best = Some((d, EnvDragTarget::Keyframe(ki)));
                }
            }
            env_drag = best.map(|(_, target)| target);
        }

        if response.dragged_by(egui::PointerButton::Primary)
            && let Some(drag) = env_drag
            && let Some(pointer) = response.interact_pointer_pos()
        {
            scrub_playhead = false;
            let (pt_t, pt_v) = from_pos(pointer);
            match drag {
                EnvDragTarget::Keyframe(ki) => {
                    if ki < ch.keys.len() {
                        let min_t = if ki > 0 {
                            ch.keys[ki - 1].time + 0.02
                        } else {
                            0.0
                        };
                        let max_t = if ki + 1 < ch.keys.len() {
                            ch.keys[ki + 1].time - 0.02
                        } else {
                            dur
                        };
                        ch.keys[ki].time = pt_t.clamp(min_t, max_t);
                        ch.keys[ki].value = pt_v.clamp(v_lo, v_hi);
                        dirty = true;
                    }
                }
                EnvDragTarget::OutHandle(ki) => {
                    if ki + 1 < ch.keys.len() {
                        let k_time = ch.keys[ki].time;
                        let k_val = ch.keys[ki].value;
                        let seg_dt = (ch.keys[ki + 1].time - k_time).max(1e-4);
                        let frac = ((pt_t - k_time) / seg_dt) as f32;
                        ch.keys[ki].out_tangent = [frac.clamp(0.02, 0.96), pt_v - k_val];
                        dirty = true;
                    }
                }
                EnvDragTarget::InHandle(ki) => {
                    if ki > 0 && ki < ch.keys.len() {
                        let k_time = ch.keys[ki].time;
                        let k_val = ch.keys[ki].value;
                        let seg_dt = (k_time - ch.keys[ki - 1].time).max(1e-4);
                        let frac = ((pt_t - k_time) / seg_dt) as f32;
                        ch.keys[ki].in_tangent = [frac.clamp(-0.96, -0.02), pt_v - k_val];
                        dirty = true;
                    }
                }
            }
        }
        if response.drag_stopped() {
            env_drag = None;
        }
        ui.data_mut(|d| {
            if let Some(target) = env_drag {
                d.insert_temp(env_drag_id, target);
            } else {
                d.remove::<EnvDragTarget>(env_drag_id);
            }
        });

        let color = env_channel_color(env_id);
        if ch.keys.is_empty() {
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                format!(
                    "No keys on {} yet - click '+ Key @ Playhead' to animate",
                    env_id.label()
                ),
                egui::FontId::proportional(11.5),
                theme::TEXT_MUTED,
            );
        } else {
            let samples = 128usize;
            let line: Vec<Pos2> = (0..=samples)
                .map(|i| {
                    let st = (i as f64 / samples as f64) * dur;
                    to_pos(st, ch.sample(st, default_v))
                })
                .collect();
            painter.add(egui::Shape::line(line, Stroke::new(2.0, color)));
            draw_channel_keys_and_handles(painter, ch, color, &to_pos);
        }

        painter.text(
            rect.left_top() + Vec2::new(6.0, 4.0),
            egui::Align2::LEFT_TOP,
            format!("{max_v:.2}"),
            egui::FontId::monospace(10.0),
            theme::TEXT_MUTED,
        );
        painter.text(
            rect.left_bottom() + Vec2::new(6.0, -4.0),
            egui::Align2::LEFT_BOTTOM,
            format!("{min_v:.2}"),
            egui::FontId::monospace(10.0),
            theme::TEXT_MUTED,
        );

        if dirty {
            seq_doc.write_to(&mut state.sequence);
        }
    } else {
        let primary_track_id = match state.selection {
            Selection::DirectorCamera => Some(DopeTrackId::Camera),
            Selection::ActorBone { actor, bone } => {
                if bone == BoneId::Root {
                    Some(DopeTrackId::ActorRootPos(actor))
                } else {
                    Some(DopeTrackId::ActorBoneRot { actor, bone })
                }
            }
            Selection::IkTarget { actor, bone } => Some(DopeTrackId::IkTarget { actor, bone }),
            _ => None,
        };

        let overlay_list = if overlay_selected {
            collect_overlay_tracks(state, primary_track_id)
        } else {
            Vec::new()
        };

        // Pre-sample overlay curves before taking mutable borrow on primary track
        let samples = 128usize;
        let axis_colors = [theme::AXIS_X, theme::AXIS_Y, theme::AXIS_Z];
        let axis_visible = |axis: usize| state.graph_axis_filter.is_none_or(|f| f == axis);

        enum OverlaySample {
            Vec3 {
                label: String,
                pts: Vec<(f64, Vec3)>,
            },
            Scalar {
                label: String,
                pts: Vec<(f64, f32)>,
            },
        }

        let mut overlays: Vec<OverlaySample> = Vec::new();
        for (tid, label) in overlay_list {
            match tid {
                DopeTrackId::Camera => {
                    let pts = (0..=samples)
                        .map(|i| {
                            let t = (i as f64 / samples as f64) * dur;
                            (t, state.sequence.camera.position.sample(t, Vec3::ZERO))
                        })
                        .collect();
                    overlays.push(OverlaySample::Vec3 { label, pts });
                }
                DopeTrackId::ActorRootPos(actor) => {
                    if let Some(rig) = state.sequence.actors.get(actor) {
                        let pts = (0..=samples)
                            .map(|i| {
                                let t = (i as f64 / samples as f64) * dur;
                                (t, rig.root_position.sample(t, Vec3::ZERO))
                            })
                            .collect();
                        overlays.push(OverlaySample::Vec3 { label, pts });
                    }
                }
                DopeTrackId::ActorBoneRot { actor, bone } => {
                    if let Some(rig) = state.sequence.actors.get(actor)
                        && let Some(tr) = rig.bone_rotations_deg.get(&bone)
                    {
                        let pts = (0..=samples)
                            .map(|i| {
                                let t = (i as f64 / samples as f64) * dur;
                                (t, tr.sample(t, Vec3::ZERO))
                            })
                            .collect();
                        overlays.push(OverlaySample::Vec3 { label, pts });
                    }
                }
                DopeTrackId::LimbBend { actor, bone } => {
                    if let Some(rig) = state.sequence.actors.get(actor)
                        && let Some(ch) = rig.limb_bends_deg.get(&bone)
                    {
                        let pts = (0..=samples)
                            .map(|i| {
                                let t = (i as f64 / samples as f64) * dur;
                                (t, ch.sample(t, 0.0))
                            })
                            .collect();
                        overlays.push(OverlaySample::Scalar { label, pts });
                    }
                }
                DopeTrackId::IkTarget { actor, bone } => {
                    if let Some(rig) = state.sequence.actors.get(actor)
                        && let Some(tr) = rig.ik_targets.get(&bone)
                    {
                        let pts = (0..=samples)
                            .map(|i| {
                                let t = (i as f64 / samples as f64) * dur;
                                (t, tr.sample(t, Vec3::ZERO))
                            })
                            .collect();
                        overlays.push(OverlaySample::Vec3 { label, pts });
                    }
                }
                _ => {}
            }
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

        if let Some(tr) = track_mut {
            if let Some(preset) = tangent_preset {
                for (axis, ch) in [&mut tr.x, &mut tr.y, &mut tr.z].into_iter().enumerate() {
                    if axis_visible(axis) {
                        apply_preset_to_channel(ch, preset);
                    }
                }
                state.active_interpolation = match preset {
                    TangentPreset::Linear => Interpolation::Linear,
                    _ => Interpolation::Bezier,
                };
                state.status_message = match preset {
                    TangentPreset::Flatten => "Flattened Bezier tangents on track".to_string(),
                    TangentPreset::AutoClamp => "Applied Auto-Clamp Bezier tangents".to_string(),
                    TangentPreset::Linear => "Converted track to Linear interpolation".to_string(),
                    TangentPreset::ConvertBezier => {
                        "Converted track to Bezier handles - drag diamonds to shape curve"
                            .to_string()
                    }
                };
            }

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
            for ov in &overlays {
                match ov {
                    OverlaySample::Vec3 { pts: ov_pts, .. } => {
                        for &(_, v) in ov_pts {
                            if axis_visible(0) {
                                min_v = min_v.min(v.x);
                                max_v = max_v.max(v.x);
                            }
                            if axis_visible(1) {
                                min_v = min_v.min(v.y);
                                max_v = max_v.max(v.y);
                            }
                            if axis_visible(2) {
                                min_v = min_v.min(v.z);
                                max_v = max_v.max(v.z);
                            }
                        }
                    }
                    OverlaySample::Scalar { pts: ov_pts, .. } => {
                        for &(_, v) in ov_pts {
                            min_v = min_v.min(v);
                            max_v = max_v.max(v);
                        }
                    }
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
                let t =
                    (((p.x - rect.left()) / rect.width().max(1.0)).clamp(0.0, 1.0) as f64) * dur;
                let v = min_v + ((rect.bottom() - p.y) / rect.height().max(1.0)) * range;
                (t, v)
            };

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

            // Draw secondary overlay curves softly (color-coded by axis)
            let projs: [fn(Vec3) -> f32; 3] = [|v| v.x, |v| v.y, |v| v.z];
            let mut legend_labels: Vec<String> = Vec::new();
            for ov in &overlays {
                match ov {
                    OverlaySample::Vec3 { label, pts: ov_pts } => {
                        legend_labels.push(label.clone());
                        for axis in 0..3 {
                            if !axis_visible(axis) {
                                continue;
                            }
                            let col = axis_colors[axis].gamma_multiply(0.45);
                            let line: Vec<Pos2> = ov_pts
                                .iter()
                                .map(|&(t, v)| to_pos(t, projs[axis](v)))
                                .collect();
                            painter.add(egui::Shape::line(line, Stroke::new(1.2, col)));
                        }
                    }
                    OverlaySample::Scalar { label, pts: ov_pts } => {
                        legend_labels.push(label.clone());
                        let col = theme::AMBER.gamma_multiply(0.55);
                        let line: Vec<Pos2> =
                            ov_pts.iter().map(|&(t, v)| to_pos(t, v)).collect();
                        painter.add(egui::Shape::line(line, Stroke::new(1.2, col)));
                    }
                }
            }

            // Re-sample primary track after any drag
            for (i, pt) in pts.iter_mut().enumerate() {
                let t = (i as f64 / samples as f64) * dur;
                *pt = (t, tr.sample(t, Vec3::ZERO));
            }

            let channels = [&tr.x, &tr.y, &tr.z];
            for axis in 0..3 {
                if !axis_visible(axis) {
                    continue;
                }
                let ch = channels[axis];
                let color = axis_colors[axis];
                let line: Vec<Pos2> = pts
                    .iter()
                    .map(|&(t, v)| to_pos(t, projs[axis](v)))
                    .collect();
                painter.add(egui::Shape::line(line, Stroke::new(1.9, color)));
                draw_channel_keys_and_handles(painter, ch, color, &to_pos);
            }

            if !legend_labels.is_empty() {
                let summary = format!("Overlay ({}): {}", legend_labels.len(), legend_labels.join(", "));
                painter.text(
                    rect.right_top() + Vec2::new(-8.0, 4.0),
                    egui::Align2::RIGHT_TOP,
                    summary,
                    egui::FontId::proportional(10.0),
                    theme::TEXT_SECONDARY,
                );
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

fn draw_channel_keys_and_handles(
    painter: &egui::Painter,
    ch: &Channel,
    color: Color32,
    to_pos: &impl Fn(f64, f32) -> Pos2,
) {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn graph_editor_tangent_presets_flatten_auto_clamp_linear() {
        let mut ch = Channel::new();
        ch.set_key(0.0, 0.0, Interpolation::Linear);
        ch.set_key(1.0, 10.0, Interpolation::Linear);
        ch.set_key(2.0, 4.0, Interpolation::Linear);

        apply_tangent_flatten(&mut ch);
        assert!(ch.keys.iter().all(|k| k.interpolation == Interpolation::Bezier));
        assert!(ch.keys.iter().all(|k| k.in_tangent[1] == 0.0 && k.out_tangent[1] == 0.0));

        // Middle key is a local peak (0 -> 10 -> 4): auto-clamp keeps peak tangents flat (no overshoot)
        apply_tangent_auto_clamp(&mut ch);
        assert_eq!(ch.keys[1].in_tangent[1], 0.0);
        assert_eq!(ch.keys[1].out_tangent[1], 0.0);
        assert!(ch.sample(0.5, 0.0) <= 10.0 + 1e-4);

        // Monotonic curve (0 -> 5 -> 10): auto-clamp gives non-zero smooth slope at middle key
        ch.keys[2].value = 10.0;
        ch.keys[1].value = 5.0;
        apply_tangent_auto_clamp(&mut ch);
        assert!(ch.keys[1].out_tangent[1] > 0.0);
        assert!(ch.keys[1].in_tangent[1] < 0.0);

        apply_tangent_linear(&mut ch);
        assert!(ch.keys.iter().all(|k| k.interpolation == Interpolation::Linear));
        assert!((ch.sample(0.5, 0.0) - 2.5).abs() < 1e-4);
    }
}
