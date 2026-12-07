//! Shot-first Camera Inspector & Master Sequencer Named Cameras:
//! - Named Cameras stored in `SequencerDoc` (open by default, compact `Activate` + `...` row menu
//!   for `+ Cut Here`, `+ Key View`, `Duplicate`, `Rename`, `Lens`, `Delete`)
//! - Collapsed `Lens, DoF & Framing Guides`, `Camera Path Curves`, and `Keyframe Bookmarks`
//!   using responsive `studio_ui_kit` `collapsible_section` and `property_slider` widgets.

use super::dope_sheet::camera_key_frames;
use super::theme;
use super::{StudioState, ViewportCameraBinding};
use egui::{Align, Align2, Color32, FontId, Id, Layout, Pos2, RichText, Sense, Stroke, Vec2};
use studio_cinematics::{AspectRatioGuide, LensPreset, focal_mm_to_vertical_fov_deg};
use studio_timeline::{CameraPose, CameraTrack, SequencerDoc};

#[derive(Clone, Debug, Default)]
struct NamedCameraUiState {
    selected_cam_id: Option<u32>,
    renaming_cam_id: Option<u32>,
    rename_buf: String,
    new_cut_duration_s: f64,
    new_cut_blend_s: f32,
}

impl NamedCameraUiState {
    fn with_defaults() -> Self {
        Self {
            selected_cam_id: None,
            renaming_cam_id: None,
            rename_buf: String::new(),
            new_cut_duration_s: 2.0,
            new_cut_blend_s: 0.0,
        }
    }
}

/// Applies a [`CameraPose`] onto the active viewport's `EditorCamera` so the user immediately
/// looks through that named camera in the 3D viewport.
fn apply_pose_to_editor_camera(state: &mut StudioState, pose: CameraPose) {
    let offset = pose.position - pose.target;
    let dist = offset.length().max(0.8);
    let pitch = (offset.y / dist).clamp(-0.995, 0.995).asin();
    let yaw = offset.x.atan2(offset.z);
    let cam = state.active_camera_mut();
    cam.target = pose.target;
    cam.distance = dist;
    cam.yaw = yaw;
    cam.pitch = pitch.clamp(-1.48, 1.48);
    cam.fov_degrees = pose.fov_degrees.clamp(15.0, 120.0);
    state.set_active_camera_binding(ViewportCameraBinding::EditorPerspective);
}

pub fn draw_camera_inspector(state: &mut StudioState, ui: &mut egui::Ui) {
    let fps = state.sequence.fps.max(1.0);
    let t = state.sequence.current_time;
    let interp = state.active_interpolation;

    ui.horizontal(|ui| {
        ui.strong("Director Camera");
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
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

    ui.add_space(2.0);
    ui.horizontal(|ui| {
        if theme::styled_button(ui, "+ From Viewport", theme::ButtonRole::Primary)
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
        if theme::styled_button(ui, "+ Key Current", theme::ButtonRole::Secondary)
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
            // 1. Named Cameras & Sequencer Cuts (Open by default — shot-first workflow)
            draw_named_cameras_section(state, ui, t, interp);
            ui.add_space(6.0);

            // 2. Lens, DoF & Framing Guides (Collapsed by default)
            let lens_badge = if state.cinematics.lens.aspect_guide != AspectRatioGuide::Free {
                format!(
                    "{:.0}mm | {}",
                    state.cinematics.lens.focal_length_mm,
                    state.cinematics.lens.aspect_guide.short_label()
                )
            } else {
                format!("{:.0}mm", state.cinematics.lens.focal_length_mm)
            };
            theme::collapsible_section(
                ui,
                "cam_insp_lens_dof_guides",
                "Lens, DoF & Framing Guides",
                Some((&lens_badge, theme::PillTone::Info)),
                false,
                |ui| {
                    let mut ed_fov = state.active_camera().fov_degrees;
                    if theme::property_slider(
                        ui,
                        "Editor FOV",
                        &mut ed_fov,
                        20.0..=120.0,
                        " deg",
                        None,
                    )
                    .changed()
                    {
                        state.active_camera_mut().fov_degrees = ed_fov;
                    }

                    let mut dir_pose = state.sequence.camera.sample(t);
                    let mut dir_changed = false;
                    dir_changed |= theme::property_slider(
                        ui,
                        "Director FOV",
                        &mut dir_pose.fov_degrees,
                        15.0..=130.0,
                        " deg",
                        None,
                    )
                    .changed();
                    dir_changed |= theme::property_slider(
                        ui,
                        "Director Roll",
                        &mut dir_pose.roll_degrees,
                        -45.0..=45.0,
                        " deg",
                        None,
                    )
                    .changed();
                    if dir_changed {
                        state.sequence.camera.set_key(t, dir_pose, interp);
                    }

                    ui.add_space(4.0);
                    ui.small(RichText::new("35mm Cinema Lens Presets").color(theme::TEXT_MUTED));
                    let mut lens_changed = false;
                    ui.horizontal_wrapped(|ui| {
                        for &preset in LensPreset::ALL {
                            let active = state.cinematics.lens.preset == preset;
                            if ui.selectable_label(active, preset.label()).clicked() {
                                state.cinematics.lens.apply_preset(preset);
                                let fov = state.cinematics.lens.effective_vertical_fov_deg();
                                let mut p = state.sequence.camera.sample(t);
                                p.fov_degrees = fov;
                                state.sequence.camera.set_key(t, p, interp);
                                state.active_camera_mut().fov_degrees = fov;
                                lens_changed = true;
                            }
                        }
                    });

                    ui.add_space(4.0);
                    lens_changed |= theme::property_slider(
                        ui,
                        "DoF Blur",
                        &mut state.cinematics.lens.dof_strength,
                        0.0..=1.0,
                        "",
                        None,
                    )
                    .changed();
                    lens_changed |= theme::property_slider(
                        ui,
                        "Focus Dist",
                        &mut state.cinematics.lens.focus_distance,
                        1.0..=80.0,
                        " blk",
                        None,
                    )
                    .changed();

                    ui.add_space(4.0);
                    ui.small(
                        RichText::new("Framing / Aspect Ratio Safe Guide")
                            .color(theme::TEXT_MUTED),
                    );
                    ui.horizontal_wrapped(|ui| {
                        for &guide in AspectRatioGuide::ALL {
                            let active = state.cinematics.lens.aspect_guide == guide;
                            if ui
                                .selectable_label(active, guide.short_label())
                                .on_hover_text(guide.label())
                                .clicked()
                            {
                                state.cinematics.lens.aspect_guide = guide;
                                if guide != AspectRatioGuide::Free {
                                    let [rw, rh] = guide.recommended_resolution();
                                    state.video_export_aspect = guide;
                                    state.video_export_width = rw;
                                    state.video_export_height = rh;
                                }
                                lens_changed = true;
                            }
                        }
                    });
                    let [rw, rh] = state.cinematics.lens.aspect_guide.recommended_resolution();
                    ui.small(
                        RichText::new(format!(
                            "Guide: {} ({rw}x{rh})",
                            state.cinematics.lens.aspect_guide.label()
                        ))
                        .color(theme::CYAN),
                    );

                    if lens_changed {
                        state.engine_overrides.cinematics_fx = true;
                        state.sync_extensions_to_sequence();
                    }
                },
            );
            ui.add_space(6.0);

            // 3. Camera Path Curves (Collapsed by default)
            theme::collapsible_section(
                ui,
                "cam_insp_path_curves",
                "Camera Path Curves",
                Some(("Scrub", theme::PillTone::Neutral)),
                false,
                |ui| {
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
                        let span =
                            ((st + dt * 0.5).min(dur) - (st - dt * 0.5).max(0.0)).max(1e-4) as f32;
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
                },
            );
            ui.add_space(6.0);

            // 4. Keyframe Bookmarks (Collapsed by default)
            let key_frames = camera_key_frames(&state.sequence);
            let bm_badge = format!("{}", key_frames.len());
            let mut jump_to_time: Option<f64> = None;
            let mut delete_time: Option<f64> = None;
            let cur_frame = state.sequence.current_frame();

            theme::collapsible_section(
                ui,
                "cam_insp_keyframe_bookmarks",
                "Keyframe Bookmarks",
                Some((&bm_badge, theme::PillTone::Neutral)),
                false,
                |ui| {
                    if key_frames.is_empty() {
                        theme::empty_state_card(
                            ui,
                            "No Keyframe Bookmarks",
                            "Click '+ From Viewport' above to bookmark the current viewport shot on the Director Camera track.",
                            None,
                        );
                    } else {
                        for (idx, kf) in key_frames.iter().copied().enumerate() {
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
                                            RichText::new(format!(
                                                "{kt:.2}s | {:.0} deg",
                                                pose.fov_degrees
                                            ))
                                            .color(theme::TEXT_SECONDARY),
                                        );
                                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                            if theme::icon_button(
                                                ui,
                                                18.0,
                                                false,
                                                true,
                                                "Delete camera bookmark",
                                                theme::paint_close_x,
                                            )
                                            .clicked()
                                            {
                                                delete_time = Some(kt);
                                            }
                                            if theme::styled_button(
                                                ui,
                                                "Jump",
                                                theme::ButtonRole::Secondary,
                                            )
                                            .on_hover_text("Jump playhead to this camera bookmark")
                                            .clicked()
                                            {
                                                jump_to_time = Some(kt);
                                            }
                                        });
                                    });
                                });
                            ui.add_space(4.0);
                        }
                    }
                },
            );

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

fn draw_named_cameras_section(
    state: &mut StudioState,
    ui: &mut egui::Ui,
    t: f64,
    interp: studio_timeline::Interpolation,
) {
    let ui_state_id = Id::unique("camera_inspector_named_cams");
    let mut cam_ui = ui.data_mut(|d| {
        d.get_temp_mut_or_insert_with(ui_state_id, NamedCameraUiState::with_defaults)
            .clone()
    });
    let mut seq_doc = SequencerDoc::from_sequence(&state.sequence);
    let mut dirty = false;
    let mut create_from_view = false;

    let cam_badge = format!("{}", seq_doc.cameras.len());
    theme::collapsible_section(
        ui,
        "cam_insp_named_cameras",
        "Named Cameras",
        Some((&cam_badge, theme::PillTone::Warn)),
        true,
        |ui| {
            if seq_doc.cameras.is_empty() {
                if theme::empty_state_card(
                    ui,
                    "No Custom Cameras",
                    "Capture your active viewport framing to create named multi-camera shots and sequencer cuts.",
                    Some("+ Add From View"),
                ) {
                    create_from_view = true;
                }
            } else {
                ui.horizontal(|ui| {
                    if theme::styled_button(ui, "+ Add From View", theme::ButtonRole::Secondary)
                        .on_hover_text(
                            "Create a new Named Camera from the current 3D viewport camera pose",
                        )
                        .clicked()
                    {
                        create_from_view = true;
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.add(
                            egui::DragValue::new(&mut cam_ui.new_cut_blend_s)
                                .range(0.0..=5.0)
                                .speed(0.05)
                                .prefix("Blend ")
                                .suffix("s"),
                        )
                        .on_hover_text("Default cut blend duration");
                        ui.add(
                            egui::DragValue::new(&mut cam_ui.new_cut_duration_s)
                                .range(0.2..=30.0)
                                .speed(0.1)
                                .prefix("Cut ")
                                .suffix("s"),
                        )
                        .on_hover_text("Default cut length");
                    });
                });

                ui.add_space(4.0);
                let mut look_through_pose: Option<(String, CameraPose)> = None;
                let mut key_cam_id: Option<u32> = None;
                let mut cut_cam_id: Option<u32> = None;
                let mut duplicate_cam_id: Option<u32> = None;
                let mut delete_cam_id: Option<u32> = None;

                for cam in &mut seq_doc.cameras {
                    let is_sel = cam_ui.selected_cam_id == Some(cam.id);
                    let fill = if is_sel {
                        theme::ACCENT_GREEN_FILL
                    } else {
                        theme::BG_SURFACE
                    };
                    let stroke = if is_sel {
                        Stroke::new(1.0, theme::ACCENT_GREEN)
                    } else {
                        Stroke::new(1.0, theme::BORDER_SUBTLE)
                    };

                    egui::Frame::new()
                        .fill(fill)
                        .stroke(stroke)
                        .corner_radius(theme::CORNER_RADIUS_U8)
                        .inner_margin(egui::Margin::symmetric(6, 5))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 5.0;
                                if cam_ui.renaming_cam_id == Some(cam.id) {
                                    let resp = ui.add(
                                        egui::TextEdit::singleline(&mut cam_ui.rename_buf)
                                            .desired_width((ui.available_width() - 48.0).max(70.0)),
                                    );
                                    let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
                                    if ui.small_button("OK").clicked() || enter {
                                        let trimmed = cam_ui.rename_buf.trim();
                                        if !trimmed.is_empty() {
                                            cam.name = trimmed.to_string();
                                            dirty = true;
                                        }
                                        cam_ui.renaming_cam_id = None;
                                    }
                                    if resp.lost_focus()
                                        && ui.input(|i| i.key_pressed(egui::Key::Escape))
                                    {
                                        cam_ui.renaming_cam_id = None;
                                    }
                                } else {
                                    let actions_reserve = 104.0f32;
                                    let name_w = (ui.available_width() - actions_reserve).max(52.0);
                                    ui.allocate_ui_with_layout(
                                        Vec2::new(name_w, 22.0),
                                        Layout::left_to_right(Align::Center),
                                        |ui| {
                                            ui.set_max_width(name_w);
                                            let title = format!(
                                                "{} ({:.0}mm)",
                                                cam.name, cam.lens_mm
                                            );
                                            let resp = ui
                                                .add(
                                                    egui::Label::new(
                                                        RichText::new(&title)
                                                            .size(11.5)
                                                            .strong()
                                                            .color(if is_sel {
                                                                Color32::WHITE
                                                            } else {
                                                                theme::TEXT_PRIMARY
                                                            }),
                                                    )
                                                    .truncate()
                                                    .sense(Sense::click()),
                                                )
                                                .on_hover_text(format!(
                                                    "{}\nLens: {:.0}mm | {} keyframes",
                                                    cam.name,
                                                    cam.lens_mm,
                                                    cam.track.position.key_times().len()
                                                ));
                                            if resp.clicked() {
                                                cam_ui.selected_cam_id = Some(cam.id);
                                            }
                                        },
                                    );

                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        ui.menu_button("...", |ui| {
                                            ui.set_min_width(156.0);
                                            if ui.button("+ Cut Here").clicked() {
                                                cam_ui.selected_cam_id = Some(cam.id);
                                                cut_cam_id = Some(cam.id);
                                                ui.close();
                                            }
                                            if ui.button("+ Key Current View").clicked() {
                                                cam_ui.selected_cam_id = Some(cam.id);
                                                key_cam_id = Some(cam.id);
                                                ui.close();
                                            }
                                            ui.separator();
                                            ui.horizontal(|ui| {
                                                ui.label(
                                                    RichText::new("Lens:")
                                                        .small()
                                                        .color(theme::TEXT_SECONDARY),
                                                );
                                                let mut lens = cam.lens_mm;
                                                if ui
                                                    .add(
                                                        egui::DragValue::new(&mut lens)
                                                            .range(12.0..=200.0)
                                                            .speed(1.0)
                                                            .suffix("mm"),
                                                    )
                                                    .changed()
                                                {
                                                    cam.lens_mm = lens;
                                                    let fov = focal_mm_to_vertical_fov_deg(lens);
                                                    let mut p = cam.track.sample(t);
                                                    p.fov_degrees = fov;
                                                    cam.track.set_key(t, p, interp);
                                                    dirty = true;
                                                }
                                            });
                                            ui.separator();
                                            if ui.button("Duplicate").clicked() {
                                                duplicate_cam_id = Some(cam.id);
                                                ui.close();
                                            }
                                            if ui.button("Rename").clicked() {
                                                cam_ui.renaming_cam_id = Some(cam.id);
                                                cam_ui.rename_buf = cam.name.clone();
                                                ui.close();
                                            }
                                            ui.separator();
                                            if ui
                                                .button(
                                                    RichText::new("Delete")
                                                        .color(theme::DANGER_RED),
                                                )
                                                .clicked()
                                            {
                                                delete_cam_id = Some(cam.id);
                                                ui.close();
                                            }
                                        });

                                        if theme::styled_button(
                                            ui,
                                            "Activate",
                                            theme::ButtonRole::Secondary,
                                        )
                                        .on_hover_text(
                                            "Look through this camera in the active 3D viewport",
                                        )
                                        .clicked()
                                        {
                                            cam_ui.selected_cam_id = Some(cam.id);
                                            look_through_pose =
                                                Some((cam.name.clone(), cam.track.sample(t)));
                                        }
                                    });
                                }
                            });
                        });
                    ui.add_space(3.0);
                }

                if let Some((name, pose)) = look_through_pose {
                    apply_pose_to_editor_camera(state, pose);
                    state.status_message = format!("Activated camera '{name}' @ {t:.2}s");
                }
                if let Some(cid) = key_cam_id {
                    let vp_cam = *state.active_camera();
                    let pose = CameraPose {
                        position: vp_cam.eye_position(),
                        target: vp_cam.target,
                        fov_degrees: vp_cam.fov_degrees,
                        roll_degrees: 0.0,
                    };
                    if let Some(cam) = seq_doc.camera_mut(cid) {
                        cam.track.set_key(t, pose, interp);
                        let name = cam.name.clone();
                        dirty = true;
                        state.status_message = format!(
                            "Keyed named camera '{name}' @ frame {}",
                            state.sequence.current_frame()
                        );
                    }
                }
                if let Some(cid) = cut_cam_id {
                    let dur = state.sequence.duration.max(0.25);
                    let end = (t + cam_ui.new_cut_duration_s)
                        .min(dur)
                        .max((t + 0.25).min(dur));
                    let cut_id = seq_doc.add_cut(cid, t, end, cam_ui.new_cut_blend_s);
                    dirty = true;
                    let cname = seq_doc
                        .camera(cid)
                        .map(|c| c.name.as_str())
                        .unwrap_or("Camera");
                    state.status_message =
                        format!("Added cut #{cut_id} ({cname}: {t:.2}s..{end:.2}s)");
                }
                if let Some(cid) = duplicate_cam_id
                    && let Some(src) = seq_doc.camera(cid).cloned()
                {
                    let copy_name = format!("{} Copy", src.name);
                    let new_id = seq_doc.add_camera(copy_name.clone(), src.track, src.lens_mm);
                    cam_ui.selected_cam_id = Some(new_id);
                    dirty = true;
                    state.status_message = format!("Duplicated camera '{copy_name}'");
                }
                if let Some(cid) = delete_cam_id {
                    seq_doc.cameras.retain(|c| c.id != cid);
                    seq_doc.cuts.retain(|c| c.camera_id != cid);
                    if cam_ui.selected_cam_id == Some(cid) {
                        cam_ui.selected_cam_id = seq_doc.cameras.first().map(|c| c.id);
                    }
                    if cam_ui.renaming_cam_id == Some(cid) {
                        cam_ui.renaming_cam_id = None;
                    }
                    dirty = true;
                    state.status_message = "Deleted named camera".to_string();
                }
            }

            if !seq_doc.cuts.is_empty() {
                ui.add_space(4.0);
                ui.small(
                    RichText::new(format!("Active Cut List ({})", seq_doc.cuts.len()))
                        .color(theme::TEXT_MUTED),
                );
                let cam_names: Vec<(u32, String)> = seq_doc
                    .cameras
                    .iter()
                    .map(|c| (c.id, c.name.clone()))
                    .collect();
                let mut del_cut_id: Option<u32> = None;
                for cut in &mut seq_doc.cuts {
                    let cname = cam_names
                        .iter()
                        .find(|(id, _)| *id == cut.camera_id)
                        .map(|(_, n)| n.as_str())
                        .unwrap_or("Cam");
                    ui.horizontal(|ui| {
                        ui.small(
                            RichText::new(format!(
                                "{cname} [{:.2}s..{:.2}s]",
                                cut.start, cut.end
                            ))
                            .color(theme::TEXT_SECONDARY),
                        );
                        if ui
                            .add(
                                egui::DragValue::new(&mut cut.blend_s)
                                    .range(0.0..=5.0)
                                    .speed(0.05)
                                    .prefix("B ")
                                    .suffix("s"),
                            )
                            .changed()
                        {
                            dirty = true;
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if theme::icon_button(
                                ui,
                                18.0,
                                false,
                                true,
                                "Delete cut",
                                theme::paint_close_x,
                            )
                            .clicked()
                            {
                                del_cut_id = Some(cut.id);
                            }
                        });
                    });
                }
                if let Some(cid) = del_cut_id {
                    seq_doc.cuts.retain(|c| c.id != cid);
                    dirty = true;
                }
            }
        },
    );

    if create_from_view {
        let vp_cam = *state.active_camera();
        let pose = CameraPose {
            position: vp_cam.eye_position(),
            target: vp_cam.target,
            fov_degrees: vp_cam.fov_degrees,
            roll_degrees: 0.0,
        };
        let mut track = CameraTrack::default();
        track.set_key(t, pose, interp);
        let name = format!("Camera {}", seq_doc.cameras.len() + 1);
        let lens_mm = state.cinematics.lens.focal_length_mm;
        let id = seq_doc.add_camera(name.clone(), track, lens_mm);
        cam_ui.selected_cam_id = Some(id);
        dirty = true;
        state.status_message = format!("Created named camera '{name}'");
    }

    if dirty {
        seq_doc.write_to(&mut state.sequence);
    }
    ui.data_mut(|d| d.insert_temp(ui_state_id, cam_ui));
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
    painter.rect_filled(rect, 4.0, theme::BG_VOID);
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
            Stroke::new(1.0, theme::BORDER_SUBTLE),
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
