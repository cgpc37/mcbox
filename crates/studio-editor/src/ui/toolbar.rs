//! Top Studio Bar (Logo, Workspace Switcher, Context Toolbar, Play/Save/Load/FPS)
//! and Bottom Status Strip (status message, frame readout, active shader).
//!
//! Designed to stay crisp with zero label truncation and zero tofu glyphs at 1440x860.

use super::theme;
use super::viewport_overlays::draw_isometric_block_icon;
use super::workspace::Workspace;
use super::{StudioCommand, StudioState};
use crate::gizmo::{GizmoMode, SnapStep};
use crate::voxel_edit::VoxelEditTool;
use egui::{Align, Color32, CornerRadius, Layout, Pos2, RichText, Sense, Stroke, Vec2};
use std::path::PathBuf;

pub fn draw_top_bar(state: &mut StudioState, ui: &mut egui::Ui) {
    egui::Panel::top("studio_top_bar")
        .frame(
            egui::Frame::new()
                .fill(theme::BG_VOID)
                .stroke(Stroke::new(1.0, theme::BORDER_SUBTLE))
                .inner_margin(egui::Margin::symmetric(10, 5)),
        )
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;

                // 1. Logo mark + title
                let (logo_rect, _) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::hover());
                draw_isometric_block_icon(ui.painter(), logo_rect, "minecraft:grass_block");
                ui.label(
                    RichText::new("MC Rust Studio")
                        .strong()
                        .size(13.5)
                        .color(theme::TEXT_PRIMARY),
                );
                ui.separator();

                // 2. Segmented Blender-style Workspace tabs
                let mut switch_to: Option<Workspace> = None;
                egui::Frame::new()
                    .fill(theme::BG_PANEL)
                    .stroke(Stroke::new(1.0, theme::BORDER_SUBTLE))
                    .corner_radius(CornerRadius::same(theme::CORNER_RADIUS_U8))
                    .inner_margin(egui::Margin::same(2))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 2.0;
                            for ws in Workspace::ALL {
                                let active = state.workspace == ws;
                                let btn = egui::Button::new(
                                    RichText::new(ws.label())
                                        .size(12.0)
                                        .strong()
                                        .color(if active {
                                            Color32::WHITE
                                        } else {
                                            theme::TEXT_SECONDARY
                                        }),
                                )
                                .fill(if active {
                                    theme::ACCENT_GREEN_SOLID_BG
                                } else {
                                    Color32::TRANSPARENT
                                })
                                .stroke(if active {
                                    Stroke::new(1.0, theme::ACCENT_GREEN)
                                } else {
                                    Stroke::NONE
                                })
                                .corner_radius(CornerRadius::same(4));
                                if ui
                                    .add(btn)
                                    .on_hover_text(format!(
                                        "{} Workspace ({})",
                                        ws.label(),
                                        ws.shortcut_hint()
                                    ))
                                    .clicked()
                                {
                                    switch_to = Some(ws);
                                }
                            }
                        });
                    });
                if let Some(ws) = switch_to {
                    state.forced_workspace = None;
                    state.set_workspace(ws);
                }

                ui.separator();

                // 3. Workspace-specific Context Toolbar (decluttered!)
                draw_context_toolbar(state, ui);

                // 4. Right-aligned global actions: Play (F5) | Save | Load | FPS
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;

                    ui.label(
                        RichText::new(format!("{:.0} FPS", state.last_fps))
                            .monospace()
                            .size(11.5)
                            .color(theme::TEXT_MUTED),
                    );

                    if let Some((cur, total)) = state.export_progress {
                        ui.separator();
                        ui.colored_label(theme::AMBER, format!("Export {cur}/{total}"));
                    }

                    if ui
                        .button("Load")
                        .on_hover_text("Load .mcstudio.json project")
                        .clicked()
                    {
                        let path = PathBuf::from(state.project_path_input.trim());
                        state.pending_commands.push(StudioCommand::LoadProject(path));
                    }
                    if ui
                        .button("Save")
                        .on_hover_text("Save .mcstudio.json project (timeline, voxel edits, poses & markers)")
                        .clicked()
                    {
                        state.sync_extensions_to_sequence();
                        let path = PathBuf::from(state.project_path_input.trim());
                        state.pending_commands.push(StudioCommand::SaveProject(path));
                    }

                    ui.separator();

                    // Global Play / Stop CTA button
                    if state.play_session.is_some() {
                        let stop_btn = egui::Button::new(
                            RichText::new("Stop (Esc)").strong().color(Color32::WHITE),
                        )
                        .fill(Color32::from_rgb(164, 46, 46))
                        .stroke(Stroke::new(1.0, theme::DANGER_RED));
                        if ui
                            .add(stop_btn)
                            .on_hover_text("Exit Play-in-Editor (Esc)")
                            .clicked()
                        {
                            state.exit_play_mode();
                        }
                    } else {
                        let play_btn = egui::Button::new(
                            RichText::new("> Play (F5)")
                                .strong()
                                .color(Color32::from_rgb(15, 24, 14)),
                        )
                        .fill(theme::ACCENT_GREEN)
                        .stroke(Stroke::new(1.0, theme::ACCENT_GREEN_BRIGHT));
                        if ui
                            .add(play_btn)
                            .on_hover_text("Enter Play-in-Editor (F5)")
                            .clicked()
                        {
                            state.enter_play_mode();
                        }
                    }
                });
            });
        });
}

fn draw_context_toolbar(state: &mut StudioState, ui: &mut egui::Ui) {
    match state.workspace {
        Workspace::Build => {
            let tool_name = match state.voxel.tool {
                VoxelEditTool::Place => "Place",
                VoxelEditTool::Break => "Break",
                VoxelEditTool::Paint => "Paint",
                VoxelEditTool::BrushSphere => "Brush",
                VoxelEditTool::BoxFill => "Box Fill",
                VoxelEditTool::Eyedropper => "Eyedrop",
            };
            ui.label(
                RichText::new(format!("Tool: {tool_name}"))
                    .size(12.0)
                    .color(theme::ACCENT_GREEN_BRIGHT),
            );

            if state.voxel.tool == VoxelEditTool::BrushSphere {
                ui.add(
                    egui::DragValue::new(&mut state.voxel.brush_radius)
                        .range(1..=5)
                        .prefix("Radius "),
                );
            } else if state.voxel.tool == VoxelEditTool::BoxFill {
                ui.checkbox(&mut state.voxel.box_hollow, "Hollow");
            }

            egui::ComboBox::from_id_salt("build_snap_combo")
                .width(84.0)
                .selected_text(short_snap_label(state.snap_step))
                .show_ui(ui, |ui| {
                    for s in SnapStep::ALL {
                        ui.selectable_value(&mut state.snap_step, s, s.label());
                    }
                });

            if ui
                .add_enabled(
                    state.voxel.history.undo_count() > 0,
                    egui::Button::new(format!("Undo ({})", state.voxel.history.undo_count())),
                )
                .on_hover_text("Undo last block edit (Ctrl+Z)")
                .clicked()
            {
                state.pending_commands.push(StudioCommand::VoxelUndo);
            }
            if ui
                .add_enabled(
                    state.voxel.history.redo_count() > 0,
                    egui::Button::new(format!("Redo ({})", state.voxel.history.redo_count())),
                )
                .on_hover_text("Redo block edit (Ctrl+Y)")
                .clicked()
            {
                state.pending_commands.push(StudioCommand::VoxelRedo);
            }

            ui.checkbox(&mut state.overlays.show_grid, "Grid");
        }
        Workspace::Animate => {
            ui.selectable_value(&mut state.gizmo_mode, GizmoMode::Translate, "Move (G)");
            ui.selectable_value(&mut state.gizmo_mode, GizmoMode::Rotate, "Rotate (R)");

            egui::ComboBox::from_id_salt("anim_snap_combo")
                .width(74.0)
                .selected_text(short_snap_label(state.snap_step))
                .show_ui(ui, |ui| {
                    for s in SnapStep::ALL {
                        ui.selectable_value(&mut state.snap_step, s, s.label());
                    }
                });

            // Auto-Key toggle with crisp vector red dot
            draw_auto_key_button(state, ui);

            ui.separator();

            // Compact Transport cluster
            if ui
                .button("|<")
                .on_hover_text("Jump to range Start")
                .clicked()
            {
                let start_t = state.play_range.0 as f64 / state.sequence.fps.max(1.0);
                state.sequence.current_time = start_t;
                state.trigger_armed = true;
            }
            if ui.button("<").on_hover_text("Previous frame").clicked() {
                state.sequence.playing = false;
                state.sequence.step_frames(-1);
            }
            let play_txt = if state.sequence.playing { "Pause" } else { "Play" };
            if ui
                .button(play_txt)
                .on_hover_text("Play / Pause Timeline (Space)")
                .clicked()
            {
                state.sequence.playing = !state.sequence.playing;
            }
            if ui.button(">").on_hover_text("Next frame").clicked() {
                state.sequence.playing = false;
                state.sequence.step_frames(1);
            }

            ui.separator();

            // Range Start / End
            let max_f = state.sequence.total_frames().max(1);
            let mut s = state.play_range.0;
            let mut e = state.play_range.1.min(max_f);
            if ui
                .add(egui::DragValue::new(&mut s).range(0..=e).prefix("S:"))
                .on_hover_text("Playback range start frame")
                .changed()
            {
                state.play_range.0 = s.min(state.play_range.1);
            }
            if ui
                .add(egui::DragValue::new(&mut e).range(s..=max_f).prefix("E:"))
                .on_hover_text("Playback range end frame")
                .changed()
            {
                state.play_range.1 = e.clamp(state.play_range.0, max_f);
            }

            ui.separator();
            ui.selectable_value(&mut state.use_director_camera, false, "Orbit");
            ui.selectable_value(&mut state.use_director_camera, true, "Director");
            ui.checkbox(&mut state.overlays.onion_skin_enabled, "Onion")
                .on_hover_text("3D Onion Skinning ghost frames");
        }
        Workspace::Logic => {
            let err_count = state
                .logic_diagnostics
                .iter()
                .filter(|d| d.severity == studio_logic::DiagnosticSeverity::Error)
                .count();
            let total_diags = state.logic_diagnostics.len();
            let (val_label, val_col) = if err_count > 0 {
                (format!("Validate ({total_diags})"), theme::DANGER_RED)
            } else if total_diags > 0 {
                (format!("Validate ({total_diags})"), theme::AMBER)
            } else {
                ("Validate (0)".to_string(), theme::ACCENT_GREEN_BRIGHT)
            };
            if ui
                .button(RichText::new(val_label).color(val_col))
                .on_hover_text("Validate node graph links/types & compile Rhai script")
                .clicked()
            {
                state.logic_diagnostics = state.logic_graph.validate();
                state.show_diagnostics_strip = !state.logic_diagnostics.is_empty();
                match state.scripts.compile() {
                    Ok(()) => {
                        state.status_message = format!(
                            "Logic validated: {} nodes, {} diagnostics, Rhai script OK",
                            state.logic_graph.nodes.len(),
                            state.logic_diagnostics.len()
                        );
                    }
                    Err(e) => {
                        state.status_message = format!(
                            "Graph: {} diagnostics | Rhai error: {e}",
                            state.logic_diagnostics.len()
                        );
                    }
                }
            }
            ui.checkbox(&mut state.narrative_mode, "Narrative Preview")
                .on_hover_text("Automatically fire logic graph triggers during timeline playback");
            if ui
                .button("Test Dialogue")
                .on_hover_text("Fire OnNpcInteract(NPC_Guardian_02) on the logic graph")
                .clicked()
            {
                state.trigger_demo_dialogue();
            }
        }
        Workspace::Playtest => {
            if let Some(session) = &mut state.play_session {
                let is_rec = session.recording;
                let rec_secs = session.record_time;
                if is_rec {
                    let btn = egui::Button::new(
                        RichText::new(format!("Stop REC ({rec_secs:.1}s)"))
                            .color(Color32::WHITE),
                    )
                    .fill(Color32::from_rgb(175, 42, 42))
                    .stroke(Stroke::new(1.0, theme::DANGER_RED));
                    if ui.add(btn).clicked() {
                        let clip = session.stop_recording();
                        if !clip.samples.is_empty() {
                            state.last_flashback_clip = Some(clip);
                            state.status_message =
                                "Flashback clip recorded — exit Play (Esc) and click Bake to Timeline"
                                    .to_string();
                        }
                    }
                } else if ui
                    .button("Record Flashback")
                    .on_hover_text("Record live gameplay motion at 20Hz to bake into an Actor track")
                    .clicked()
                {
                    session.start_recording();
                    state.status_message = "Recording Flashback clip (20Hz)...".to_string();
                }

                let cam_lbl = if session.third_person {
                    "Cam: 3rd Person (F5)"
                } else {
                    "Cam: 1st Person (F5)"
                };
                if ui.button(cam_lbl).clicked() {
                    session.third_person = !session.third_person;
                }
                if ui
                    .selectable_label(state.inventory_open, "Inventory (E)")
                    .clicked()
                {
                    state.inventory_open = !state.inventory_open;
                }
            } else {
                let has_clip = state.last_flashback_clip.is_some();
                let bake_label = state
                    .last_flashback_clip
                    .as_ref()
                    .map(|c| format!("Bake to Timeline ({:.1}s)", c.duration()))
                    .unwrap_or_else(|| "Bake to Timeline".to_string());
                if ui
                    .add_enabled(has_clip, egui::Button::new(bake_label))
                    .on_hover_text("Convert recorded Flashback clip into a keyframed Timeline Actor")
                    .clicked()
                {
                    state.bake_flashback_clip_to_timeline();
                }
                ui.label(
                    RichText::new("Press Play (F5) to test gameplay & record Flashback clips")
                        .size(11.5)
                        .color(theme::TEXT_MUTED),
                );
            }
        }
    }
}

fn draw_auto_key_button(state: &mut StudioState, ui: &mut egui::Ui) {
    let on = state.auto_key;
    let size = Vec2::new(82.0, 22.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let fill = if on {
        theme::DANGER_RED_FILL
    } else if resp.hovered() {
        theme::BG_HOVER
    } else {
        theme::BG_SURFACE
    };
    let stroke = if on {
        Stroke::new(1.2, theme::DANGER_RED)
    } else {
        Stroke::new(1.0, theme::BORDER_SUBTLE)
    };
    let p = ui.painter();
    p.rect_filled(rect, 5.0, fill);
    p.rect_stroke(rect, 5.0, stroke, egui::StrokeKind::Inside);
    p.circle_filled(
        Pos2::new(rect.left() + 11.0, rect.center().y),
        4.0,
        if on { theme::DANGER_RED } else { theme::TEXT_MUTED },
    );
    p.text(
        Pos2::new(rect.left() + 20.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        "Auto-Key",
        egui::FontId::proportional(11.5),
        if on { Color32::WHITE } else { theme::TEXT_SECONDARY },
    );
    if resp.clicked() {
        state.auto_key = !state.auto_key;
        state.status_message = if state.auto_key {
            "Auto-Key ON — gizmo & inspector edits automatically keyframe".to_string()
        } else {
            "Auto-Key OFF — press I to insert keyframes manually".to_string()
        };
    }
    resp.on_hover_text("Auto-Key: automatically insert keyframes when transforming bones or camera");
}

fn short_snap_label(snap: SnapStep) -> &'static str {
    match snap {
        SnapStep::Off => "Snap: Off",
        SnapStep::Pixel => "Snap: 1px",
        SnapStep::Quarter => "Snap: 0.25",
        SnapStep::Block => "Snap: 1 Blk",
    }
}

pub fn draw_status_bar(state: &StudioState, ui: &mut egui::Ui) {
    egui::Panel::bottom("studio_status_bar")
        .frame(
            egui::Frame::new()
                .fill(theme::BG_VOID)
                .stroke(Stroke::new(1.0, theme::BORDER_SUBTLE))
                .inner_margin(egui::Margin::symmetric(10, 4)),
        )
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                // Right side first so status message never pushes Frame/Shader off-screen
                let right_reserved = 360.0;
                let max_msg_w = (ui.available_width() - right_reserved).max(120.0);

                ui.allocate_ui_with_layout(
                    Vec2::new(max_msg_w, 16.0),
                    Layout::left_to_right(Align::Center),
                    |ui| {
                        let (dot_r, _) = ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
                        ui.painter().circle_filled(
                            dot_r.center(),
                            3.0,
                            if state.world_gen_progress.is_some() {
                                theme::AMBER
                            } else if state.play_session.is_some() {
                                theme::ACCENT_GREEN
                            } else {
                                theme::TEXT_MUTED
                            },
                        );
                        let msg = state
                            .world_gen_progress
                            .as_deref()
                            .unwrap_or(&state.status_message);
                        ui.add(
                            egui::Label::new(
                                RichText::new(msg)
                                    .size(11.0)
                                    .color(if state.world_gen_progress.is_some() {
                                        theme::AMBER
                                    } else {
                                        theme::TEXT_SECONDARY
                                    }),
                            )
                            .truncate(),
                        );
                    },
                );

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(
                        RichText::new(format!("Shader: {}", state.active_shader_label))
                            .size(11.0)
                            .color(theme::TEXT_SECONDARY),
                    );
                    ui.separator();
                    ui.label(
                        RichText::new(format!(
                            "Frame {}/{} ({:.2}s)",
                            state.sequence.current_frame(),
                            state.sequence.total_frames(),
                            state.sequence.current_time
                        ))
                        .monospace()
                        .size(11.0)
                        .color(theme::TEXT_SECONDARY),
                    );
                });
            });
        });
}
