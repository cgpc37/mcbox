//! Flashback-style Camera Inspector:
//! - Camera keyframe bookmarks list (jump to / insert from viewport / delete)
//! - Mini-curve previews for FOV, Roll, and Camera Speed along the camera path

use super::dope_sheet::camera_key_frames;
use super::theme;
use super::{StudioState, ViewportCameraBinding};
use egui::{Align2, Color32, FontId, Pos2, Sense, Stroke, Vec2};
use studio_timeline::CameraPose;

pub fn draw_camera_inspector(state: &mut StudioState, ui: &mut egui::Ui) {
    let fps = state.sequence.fps.max(1.0);
    let t = state.sequence.current_time;
    let interp = state.active_interpolation;

    ui.horizontal(|ui| {
        ui.strong("Director Camera");
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let mut preview_cam = state.use_director_camera();
            if ui.checkbox(&mut preview_cam, "Preview Cam").changed() {
                state.set_active_camera_binding(if preview_cam {
                    ViewportCameraBinding::DirectorTimeline
                } else {
                    ViewportCameraBinding::EditorPerspective
                });
            }
        });
    });

    ui.horizontal(|ui| {
        if ui
            .button("+ From Viewport")
            .on_hover_text(
                "Capture the active viewport camera view as a Director Camera keyframe at the playhead",
            )
            .clicked()
        {
            let cam = *state.active_camera();
            let pose = CameraPose {
                position: cam.eye_position(),
                target: cam.target,
                fov_degrees: cam.fov_degrees,
                roll_degrees: 0.0,
            };
            state.sequence.camera.set_key(t, pose, interp);
            state.status_message = format!(
                "Inserted camera keyframe from viewport @ frame {}",
                state.sequence.current_frame()
            );
        }
        if ui
            .small_button("+ Key Current")
            .on_hover_text("Insert current sampled Director Camera pose at the playhead")
            .clicked()
        {
            let pose = state.sequence.camera.sample(t);
            state.sequence.camera.set_key(t, pose, interp);
            state.status_message = format!(
                "Inserted camera keyframe @ frame {}",
                state.sequence.current_frame()
            );
        }
    });
    ui.separator();

    egui::ScrollArea::vertical()
        .id_salt("camera_inspector_scroll")
        .show(ui, |ui| {
            ui.small(
                egui::RichText::new("Camera Path Curves (click to scrub)").color(theme::TEXT_MUTED),
            );
            ui.add_space(4.0);

            let dur = state.sequence.duration.max(0.01);
            let samples = 64usize;
            let mut fov_pts = Vec::with_capacity(samples + 1);
            let mut roll_pts = Vec::with_capacity(samples + 1);
            let mut speed_pts = Vec::with_capacity(samples + 1);

            for i in 0..=samples {
                let st = (i as f64 / samples as f64) * dur;
                let pose = state.sequence.camera.sample(st);
                fov_pts.push(pose.fov_degrees);
                roll_pts.push(pose.roll_degrees);

                let dt = (dur / samples as f64).max(1e-3);
                let p0 = state
                    .sequence
                    .camera
                    .sample((st - dt * 0.5).max(0.0))
                    .position;
                let p1 = state
                    .sequence
                    .camera
                    .sample((st + dt * 0.5).min(dur))
                    .position;
                let span = ((st + dt * 0.5).min(dur) - (st - dt * 0.5).max(0.0)).max(1e-4) as f32;
                speed_pts.push(p1.distance(p0) / span);
            }

            let cur_pose = state.sequence.camera.sample(t);
            let cur_speed = {
                let dt = 0.02;
                let p0 = state.sequence.camera.sample((t - dt).max(0.0)).position;
                let p1 = state.sequence.camera.sample((t + dt).min(dur)).position;
                let span = ((t + dt).min(dur) - (t - dt).max(0.0)).max(1e-4) as f32;
                p1.distance(p0) / span
            };

            draw_mini_curve(
                state,
                ui,
                "FOV",
                &format!("{:.1} deg", cur_pose.fov_degrees),
                &fov_pts,
                20.0,
                110.0,
                theme::AMBER,
                false,
            );
            ui.add_space(4.0);
            draw_mini_curve(
                state,
                ui,
                "Roll",
                &format!("{:+.1} deg", cur_pose.roll_degrees),
                &roll_pts,
                -45.0,
                45.0,
                theme::CYAN,
                true,
            );
            ui.add_space(4.0);
            let max_speed = speed_pts.iter().copied().fold(4.0f32, f32::max).ceil();
            draw_mini_curve(
                state,
                ui,
                "Speed",
                &format!("{cur_speed:.1} blk/s"),
                &speed_pts,
                0.0,
                max_speed,
                theme::ACCENT_GREEN,
                false,
            );

            ui.add_space(8.0);
            ui.separator();

            let key_frames = camera_key_frames(&state.sequence);
            ui.horizontal(|ui| {
                ui.small(
                    egui::RichText::new(format!("Camera Bookmarks ({})", key_frames.len()))
                        .color(theme::TEXT_MUTED),
                );
            });
            ui.add_space(4.0);

            let mut jump_to_time: Option<f64> = None;
            let mut delete_time: Option<f64> = None;
            let cur_frame = state.sequence.current_frame();

            if key_frames.is_empty() {
                ui.small("No camera keyframes yet. Click '+ From Viewport' to bookmark a shot.");
            } else {
                for (idx, kf) in key_frames.into_iter().enumerate() {
                    let kt = kf as f64 / fps;
                    let pose = state.sequence.camera.sample(kt);
                    let is_cur = kf == cur_frame;
                    let frame_fill = if is_cur {
                        theme::ACCENT_GREEN_FILL
                    } else {
                        theme::BG_SURFACE
                    };
                    let frame_stroke = if is_cur {
                        Stroke::new(1.0, theme::ACCENT_GREEN)
                    } else {
                        Stroke::new(1.0, theme::BORDER_SUBTLE)
                    };

                    egui::Frame::new()
                        .fill(frame_fill)
                        .stroke(frame_stroke)
                        .corner_radius(theme::CORNER_RADIUS_U8)
                        .inner_margin(egui::Margin::symmetric(8, 5))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.strong(format!("#{} f{kf}", idx + 1));
                                ui.small(
                                    egui::RichText::new(format!(
                                        "{kt:.2}s | FOV {:.0} | Roll {:+.0}",
                                        pose.fov_degrees, pose.roll_degrees
                                    ))
                                    .color(theme::TEXT_SECONDARY),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if ui
                                            .small_button("x")
                                            .on_hover_text("Delete camera bookmark")
                                            .clicked()
                                        {
                                            delete_time = Some(kt);
                                        }
                                        if ui
                                            .small_button("Jump")
                                            .on_hover_text("Jump playhead to this camera bookmark")
                                            .clicked()
                                        {
                                            jump_to_time = Some(kt);
                                        }
                                    },
                                );
                            });
                        });
                    ui.add_space(4.0);
                }
            }

            if let Some(jt) = jump_to_time {
                state.sequence.current_time = jt.clamp(0.0, state.sequence.duration);
                state.sequence.playing = false;
                state.set_active_camera_binding(ViewportCameraBinding::DirectorTimeline);
                state.status_message = format!("Jumped to camera bookmark @ {jt:.2}s");
            }
            if let Some(dt) = delete_time {
                let eps = 0.45 / fps;
                state.sequence.camera.position.x.remove_key_near(dt, eps);
                state.sequence.camera.position.y.remove_key_near(dt, eps);
                state.sequence.camera.position.z.remove_key_near(dt, eps);
                state.sequence.camera.target.x.remove_key_near(dt, eps);
                state.sequence.camera.target.y.remove_key_near(dt, eps);
                state.sequence.camera.target.z.remove_key_near(dt, eps);
                state.sequence.camera.fov.remove_key_near(dt, eps);
                state.sequence.camera.roll.remove_key_near(dt, eps);
                state.status_message = format!("Deleted camera bookmark @ {dt:.2}s");
            }
        });
}

#[allow(clippy::too_many_arguments)]
fn draw_mini_curve(
    state: &mut StudioState,
    ui: &mut egui::Ui,
    label: &str,
    value_text: &str,
    samples: &[f32],
    min_v: f32,
    max_v: f32,
    color: Color32,
    zero_center_line: bool,
) {
    let avail_w = ui.available_width().max(140.0);
    let height = 42.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(avail_w, height), Sense::click_and_drag());

    if (resp.clicked() || resp.dragged())
        && let Some(pos) = resp.interact_pointer_pos()
    {
        let norm = ((pos.x - rect.left()) / rect.width().max(1.0)).clamp(0.0, 1.0);
        state.sequence.current_time = norm as f64 * state.sequence.duration;
        state.sequence.playing = false;
    }

    let painter = ui.painter();
    painter.rect_filled(rect, 4.0, Color32::from_rgb(20, 23, 28));
    painter.rect_stroke(
        rect,
        4.0,
        Stroke::new(1.0, theme::BORDER_SUBTLE),
        egui::StrokeKind::Inside,
    );

    if zero_center_line {
        let mid_y = rect.center().y;
        painter.line_segment(
            [
                Pos2::new(rect.left() + 2.0, mid_y),
                Pos2::new(rect.right() - 2.0, mid_y),
            ],
            Stroke::new(1.0, Color32::from_rgb(44, 50, 58)),
        );
    }

    let range = (max_v - min_v).max(1e-3);
    let pad_y = 6.0;
    let plot_h = (rect.height() - pad_y * 2.0).max(6.0);
    let n = samples.len().saturating_sub(1).max(1);
    let pts: Vec<Pos2> = samples
        .iter()
        .enumerate()
        .map(|(i, &v)| {
            let x = rect.left() + (i as f32 / n as f32) * rect.width();
            let norm = ((v - min_v) / range).clamp(0.0, 1.0);
            let y = rect.bottom() - pad_y - norm * plot_h;
            Pos2::new(x, y)
        })
        .collect();
    if pts.len() >= 2 {
        painter.add(egui::Shape::line(pts, Stroke::new(1.8, color)));
    }

    let dur = state.sequence.duration.max(0.001);
    let px = rect.left() + (state.sequence.current_time / dur) as f32 * rect.width();
    painter.line_segment(
        [
            Pos2::new(px, rect.top() + 1.0),
            Pos2::new(px, rect.bottom() - 1.0),
        ],
        Stroke::new(1.5, theme::DANGER_RED),
    );

    painter.text(
        rect.left_top() + Vec2::new(6.0, 3.0),
        Align2::LEFT_TOP,
        label,
        FontId::proportional(10.0),
        theme::TEXT_MUTED,
    );
    painter.text(
        rect.right_top() + Vec2::new(-6.0, 3.0),
        Align2::RIGHT_TOP,
        value_text,
        FontId::monospace(10.0),
        color,
    );
}
