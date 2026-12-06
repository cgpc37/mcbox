//! Top Studio Bar (Logo, Workspace Switcher, Multi-Viewport Layout Switcher, Editor Pause/Tick,
//! Context Toolbar, .mcpr Record, Play in Horizon, Save/Load, Experiences/Export, FPS)
//! and Bottom Status Strip.

use super::theme;
use super::viewport_overlays::draw_isometric_block_icon;
use super::workspace::Workspace;
use super::{
    StudioCommand, StudioRuntimeMode, StudioShowcaseKind, StudioState, ViewportCameraBinding,
    ViewportLayoutPreset,
};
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
                .inner_margin(egui::Margin::symmetric(8, 5)),
        )
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;

                // 1. Logo mark + compact title
                let (logo_rect, _) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::hover());
                draw_isometric_block_icon(ui.painter(), logo_rect, "minecraft:grass_block");
                ui.label(
                    RichText::new("MC Studio")
                        .strong()
                        .size(13.0)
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
                                        .size(11.5)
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

                // 3. Compact Multi-Viewport Layout Switcher (1x | Dual Cam | Top+3D | Quad)
                let mut layout_pick: Option<ViewportLayoutPreset> = None;
                egui::Frame::new()
                    .fill(theme::BG_PANEL)
                    .stroke(Stroke::new(1.0, theme::BORDER_SUBTLE))
                    .corner_radius(CornerRadius::same(theme::CORNER_RADIUS_U8))
                    .inner_margin(egui::Margin::same(2))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 2.0;
                            for preset in ViewportLayoutPreset::ALL {
                                let active = state.viewport_layout == preset;
                                let btn = egui::Button::new(
                                    RichText::new(preset.label())
                                        .size(11.0)
                                        .color(if active {
                                            Color32::WHITE
                                        } else {
                                            theme::TEXT_SECONDARY
                                        }),
                                )
                                .fill(if active {
                                    theme::BG_ELEVATED
                                } else {
                                    Color32::TRANSPARENT
                                })
                                .stroke(if active {
                                    Stroke::new(1.0, theme::CYAN)
                                } else {
                                    Stroke::NONE
                                })
                                .corner_radius(CornerRadius::same(4));
                                if ui
                                    .add(btn)
                                    .on_hover_text(preset.tooltip())
                                    .clicked()
                                {
                                    layout_pick = Some(preset);
                                }
                            }
                        });
                    });
                if let Some(preset) = layout_pick {
                    state.apply_viewport_layout(preset);
                }

                // 4. Editor Pause / Live World Tick Toggle (Editor mode only)
                if state.runtime_mode == StudioRuntimeMode::Editor {
                    let paused = state.editor_world_paused;
                    let sim_btn = egui::Button::new(
                        RichText::new(if paused { "Paused" } else { "Live World" })
                            .size(11.0)
                            .color(if paused {
                                theme::AMBER
                            } else {
                                theme::ACCENT_GREEN_BRIGHT
                            }),
                    )
                    .fill(if paused {
                        Color32::from_rgba_unmultiplied(64, 52, 24, 160)
                    } else {
                        theme::ACCENT_GREEN_FILL
                    })
                    .stroke(Stroke::new(
                        1.0,
                        if paused {
                            theme::AMBER
                        } else {
                            theme::ACCENT_GREEN
                        },
                    ))
                    .corner_radius(CornerRadius::same(4));
                    if ui
                        .add(sim_btn)
                        .on_hover_text(
                            "Toggle Horizon world simulation ticks in Editor Mode (Paused keeps blocks/lights steady while editing)",
                        )
                        .clicked()
                    {
                        state.set_editor_paused(!paused);
                    }
                }

                ui.separator();

                // 5. Workspace-specific Context Toolbar
                draw_context_toolbar(state, ui);

                // 6. Right-aligned global actions: Play (F5) | .mcpr REC | Save | Load | Export | FPS
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 5.0;

                    ui.label(
                        RichText::new(format!("{:.0} FPS", state.last_fps))
                            .monospace()
                            .size(11.0)
                            .color(theme::TEXT_MUTED),
                    );

                    draw_audio_toolbar_control(state, ui);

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
                        .on_hover_text(if state.telemetry.in_world {
                            "Save co-located studio/ project data inside the active Horizon world"
                        } else {
                            "Save .mcstudio.json project"
                        })
                        .clicked()
                    {
                        state.sync_extensions_to_sequence();
                        if state.telemetry.in_world {
                            state
                                .pending_commands
                                .push(StudioCommand::SaveWorldStudioProject);
                        } else {
                            let path = PathBuf::from(state.project_path_input.trim());
                            state.pending_commands.push(StudioCommand::SaveProject(path));
                        }
                    }

                    // Native Horizon .mcpr Packet Recording button
                    let mcpr_on = state.telemetry.mcpr_recording;
                    let mcpr_btn = egui::Button::new(
                        RichText::new(if mcpr_on { "Stop .mcpr" } else { "REC .mcpr" })
                            .size(11.0)
                            .strong()
                            .color(if mcpr_on {
                                Color32::WHITE
                            } else {
                                theme::TEXT_SECONDARY
                            }),
                    )
                    .fill(if mcpr_on {
                        Color32::from_rgb(175, 42, 42)
                    } else {
                        theme::BG_SURFACE
                    })
                    .stroke(Stroke::new(
                        1.0,
                        if mcpr_on {
                            theme::DANGER_RED
                        } else {
                            theme::BORDER_SUBTLE
                        },
                    ));
                    if ui
                        .add(mcpr_btn)
                        .on_hover_text(
                            "Toggle native Horizon .mcpr packet replay recording of live Minecraft gameplay",
                        )
                        .clicked()
                    {
                        state
                            .pending_commands
                            .push(StudioCommand::ToggleMcprRecording);
                    }

                    // 1-Click Flagship Showcases quick-launch dropdown
                    egui::ComboBox::from_id_salt("toolbar_showcases_menu")
                        .width(96.0)
                        .selected_text(
                            RichText::new("Showcases ▾")
                                .size(11.0)
                                .strong()
                                .color(theme::ACCENT_GREEN_BRIGHT),
                        )
                        .show_ui(ui, |ui| {
                            ui.small(
                                RichText::new("Launch Flagship Showcase")
                                    .color(theme::TEXT_MUTED),
                            );
                            for kind in StudioShowcaseKind::ALL {
                                if ui
                                    .button(kind.label())
                                    .on_hover_text(format!(
                                        "Launch {} showcase directly in MC Rust Studio",
                                        kind.short_label()
                                    ))
                                    .clicked()
                                {
                                    state
                                        .pending_commands
                                        .push(StudioCommand::LaunchShowcase(kind));
                                    state.push_event_log(format!(
                                        "[showcase] Launching {}",
                                        kind.short_label()
                                    ));
                                    state.status_message =
                                        format!("Launching Showcase: {}...", kind.short_label());
                                }
                            }
                        });

                    // Experiences / Export menu
                    egui::ComboBox::from_id_salt("toolbar_experiences_menu")
                        .width(96.0)
                        .selected_text("Export / Exp")
                        .show_ui(ui, |ui| {
                            ui.small(
                                RichText::new("Showcase Templates").color(theme::TEXT_MUTED),
                            );
                            if ui
                                .button("Mini-RPG: Eldergrove")
                                .on_hover_text("Load Ruins of Eldergrove showcase template")
                                .clicked()
                            {
                                state.pending_commands.push(StudioCommand::LoadExperience(
                                    PathBuf::from("examples/experiences/mini_rpg.mcstudio.json"),
                                ));
                            }
                            if ui
                                .button("Narrative: Whispering Cave")
                                .on_hover_text("Load NarrativeCraft / Ink showcase template")
                                .clicked()
                            {
                                state.pending_commands.push(StudioCommand::LoadExperience(
                                    PathBuf::from(
                                        "examples/experiences/narrative_cave.mcstudio.json",
                                    ),
                                ));
                            }
                            if ui
                                .button("Arcade: Subway Dash")
                                .on_hover_text("Load 3-lane Subway Dash showcase template")
                                .clicked()
                            {
                                state.pending_commands.push(StudioCommand::LoadExperience(
                                    PathBuf::from(
                                        "examples/experiences/subway_surfer_mc.mcstudio.json",
                                    ),
                                ));
                            }
                            ui.separator();
                            ui.small(RichText::new("Export").color(theme::TEXT_MUTED));
                            let export_name = if state.active_experience_name.trim().is_empty() {
                                state.sequence.name.clone()
                            } else {
                                state.active_experience_name.clone()
                            };
                            if ui
                                .button("Export Horizon Mod (.hmod)...")
                                .on_hover_text(
                                    "Export native Horizon API 0.2 .hmod content mod (.local/hmod_export)",
                                )
                                .clicked()
                            {
                                state.sync_extensions_to_sequence();
                                let name = if state.hmod_name_input.trim().is_empty() {
                                    export_name.clone()
                                } else {
                                    state.hmod_name_input.clone()
                                };
                                state.pending_commands.push(StudioCommand::ExportHmod {
                                    output_dir: PathBuf::from(".local/hmod_export"),
                                    name,
                                    test_in_horizon: false,
                                });
                            }
                            if ui
                                .button("Test Mod in Horizon (--dev-mod)")
                                .on_hover_text(
                                    "Export .hmod and test it directly inside real Horizon 26.3",
                                )
                                .clicked()
                            {
                                state.sync_extensions_to_sequence();
                                let name = if state.hmod_name_input.trim().is_empty() {
                                    export_name.clone()
                                } else {
                                    state.hmod_name_input.clone()
                                };
                                state.pending_commands.push(StudioCommand::ExportHmod {
                                    output_dir: PathBuf::from(".local/hmod_export"),
                                    name,
                                    test_in_horizon: true,
                                });
                            }
                            if ui
                                .button("Export Standalone...")
                                .on_hover_text(
                                    "Export standalone Horizon-powered experience bundle (.local/standalone_export)",
                                )
                                .clicked()
                            {
                                state.sync_extensions_to_sequence();
                                state.pending_commands.push(StudioCommand::ExportStandalone {
                                    output_dir: PathBuf::from(".local/standalone_export"),
                                    name: export_name,
                                });
                            }
                        });

                    ui.separator();

                    // Global Play in Horizon / Editor CTA button
                    if state.is_playing_experience() {
                        let stop_btn = egui::Button::new(
                            RichText::new("Editor (Shift+F5)")
                                .strong()
                                .size(11.5)
                                .color(Color32::WHITE),
                        )
                        .fill(Color32::from_rgb(164, 46, 46))
                        .stroke(Stroke::new(1.0, theme::DANGER_RED));
                        if ui
                            .add(stop_btn)
                            .on_hover_text("Return from Play in Horizon to Studio Editor (Shift+F5)")
                            .clicked()
                        {
                            state.exit_play_mode();
                        }
                    } else {
                        let play_btn = egui::Button::new(
                            RichText::new("> Play (F5)")
                                .strong()
                                .size(11.5)
                                .color(Color32::from_rgb(15, 24, 14)),
                        )
                        .fill(theme::ACCENT_GREEN)
                        .stroke(Stroke::new(1.0, theme::ACCENT_GREEN_BRIGHT));
                        if ui
                            .add(play_btn)
                            .on_hover_text("Enter live Play in Horizon mode (F5)")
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
                RichText::new(tool_name)
                    .size(11.5)
                    .color(theme::ACCENT_GREEN_BRIGHT),
            );

            if state.voxel.tool == VoxelEditTool::BrushSphere {
                ui.add(
                    egui::DragValue::new(&mut state.voxel.brush_radius)
                        .range(1..=5)
                        .prefix("R "),
                );
            } else if state.voxel.tool == VoxelEditTool::BoxFill {
                ui.checkbox(&mut state.voxel.box_hollow, "Hollow");
            }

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
            ui.selectable_value(&mut state.gizmo_mode, GizmoMode::Translate, "Move")
                .on_hover_text("Translate bone (G)");
            ui.selectable_value(&mut state.gizmo_mode, GizmoMode::Rotate, "Rotate")
                .on_hover_text("Rotate bone (R)");

            egui::ComboBox::from_id_salt("anim_snap_combo")
                .width(62.0)
                .selected_text(short_snap_label(state.snap_step))
                .show_ui(ui, |ui| {
                    for s in SnapStep::ALL {
                        ui.selectable_value(&mut state.snap_step, s, s.label());
                    }
                });

            draw_auto_key_button(state, ui);
            ui.separator();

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
            let is_dir = state.use_director_camera();
            if ui
                .selectable_label(!is_dir, "Orbit")
                .on_hover_text("Bind active viewport to Editor Perspective")
                .clicked()
            {
                state.set_active_camera_binding(ViewportCameraBinding::EditorPerspective);
            }
            if ui
                .selectable_label(is_dir, "Director")
                .on_hover_text("Bind active viewport to Director Timeline Camera")
                .clicked()
            {
                state.set_active_camera_binding(ViewportCameraBinding::DirectorTimeline);
            }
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
            ui.checkbox(&mut state.narrative_mode, "Preview")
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
            if state.flash_recording {
                let rec_secs = state.flash_clip.duration();
                let btn = egui::Button::new(
                    RichText::new(format!("Stop Flash ({rec_secs:.1}s)")).color(Color32::WHITE),
                )
                .fill(Color32::from_rgb(175, 42, 42))
                .stroke(Stroke::new(1.0, theme::DANGER_RED));
                if ui.add(btn).clicked() {
                    state.stop_flash_recording();
                }
            } else if ui
                .button("Record Motion")
                .on_hover_text(
                    "Capture live Horizon player motion at 20Hz into a Timeline Actor track",
                )
                .clicked()
            {
                state.start_flash_recording();
            }

            let has_clip = !state.flash_clip.is_empty();
            let bake_label = if has_clip {
                format!("Bake ({:.1}s)", state.flash_clip.duration())
            } else {
                "Bake Clip".to_string()
            };
            if ui
                .add_enabled(has_clip, egui::Button::new(bake_label))
                .on_hover_text("Convert recorded live Horizon motion into a keyframed Timeline Actor")
                .clicked()
            {
                state.bake_flashback_clip_to_timeline();
            }
        }
    }
}

fn draw_audio_toolbar_control(state: &mut StudioState, ui: &mut egui::Ui) {
    let muted = state.audio_muted || state.audio_volume <= 0.001;
    let label = if state.audio_muted {
        "Muted".to_string()
    } else {
        "Audio: ON".to_string()
    };

    let btn = egui::Button::new(
        RichText::new(label)
            .size(11.0)
            .strong()
            .color(if muted {
                theme::AMBER
            } else {
                theme::ACCENT_GREEN_BRIGHT
            }),
    )
    .fill(if muted {
        Color32::from_rgba_unmultiplied(64, 48, 22, 165)
    } else {
        theme::ACCENT_GREEN_FILL
    })
    .stroke(Stroke::new(
        1.0,
        if muted {
            theme::AMBER
        } else {
            theme::ACCENT_GREEN
        },
    ))
    .corner_radius(CornerRadius::same(4));

    let btn_resp = ui.add(btn).on_hover_text(format!(
        "Studio Master Audio ({:.0}%) — Click to mute/unmute, hover or right-click for volume slider",
        state.audio_volume * 100.0
    ));
    if btn_resp.clicked() {
        let next_muted = !state.audio_muted;
        let next_vol = if !next_muted && state.audio_volume <= 0.001 {
            0.75
        } else {
            state.audio_volume
        };
        state.set_audio_config(next_muted, next_vol);
    }
    if btn_resp.secondary_clicked() {
        state.audio_popup_open = !state.audio_popup_open;
    }

    let ctx = ui.ctx();
    let btn_rect = btn_resp.rect;
    let popup_id = egui::Id::unique("studio_toolbar_audio_popup");
    let hover_open_id = egui::Id::unique("studio_toolbar_audio_hover_open");
    let prev_hover_open = ctx.data(|d| d.get_temp::<bool>(hover_open_id).unwrap_or(false));
    let pointer_pos = ctx.input(|i| i.pointer.hover_pos());
    let btn_bridge_rect = btn_rect.expand2(Vec2::new(6.0, 8.0));
    let hovering_btn = btn_resp.hovered()
        || pointer_pos.is_some_and(|p| btn_bridge_rect.contains(p));
    let show_popup = state.audio_popup_open || hovering_btn || prev_hover_open;

    if !show_popup {
        return;
    }

    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        state.audio_popup_open = false;
        ctx.data_mut(|d| d.insert_temp(hover_open_id, false));
        return;
    }

    let screen = ctx.content_rect();
    let pop_w = 196.0f32;
    let pop_x = (btn_rect.right() - pop_w).clamp(
        screen.left() + 8.0,
        (screen.right() - pop_w - 8.0).max(screen.left() + 8.0),
    );
    let pop_y = (btn_rect.bottom() + 2.0).clamp(screen.top() + 8.0, screen.bottom() - 96.0);

    let mut next_muted = state.audio_muted;
    let mut vol_pct = (state.audio_volume * 100.0).round();
    let mut changed = false;

    let area_resp = egui::Area::new(popup_id)
        .order(egui::Order::Foreground)
        .fixed_pos(Pos2::new(pop_x, pop_y))
        .interactable(true)
        .show(ctx, |ui| {
            egui::Frame::new()
                .fill(Color32::from_rgba_unmultiplied(22, 25, 32, 248))
                .stroke(Stroke::new(1.2, theme::BORDER_STRONG))
                .corner_radius(CornerRadius::same(6))
                .inner_margin(egui::Margin::same(8))
                .show(ui, |ui| {
                    ui.set_width(pop_w - 16.0);
                    ui.spacing_mut().item_spacing.y = 5.0;
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Studio Audio")
                                .strong()
                                .size(11.5)
                                .color(theme::TEXT_PRIMARY),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let mute_txt = if next_muted { "Unmute" } else { "Mute" };
                            if ui.small_button(mute_txt).clicked() {
                                next_muted = !next_muted;
                                changed = true;
                            }
                        });
                    });

                    if ui
                        .add(
                            egui::Slider::new(&mut vol_pct, 0.0..=100.0)
                                .step_by(1.0)
                                .suffix("%")
                                .text("Vol"),
                        )
                        .changed()
                    {
                        if vol_pct > 0.0 && next_muted {
                            next_muted = false;
                        }
                        changed = true;
                    }

                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        for pct in [25.0f32, 50.0, 75.0, 100.0] {
                            if ui.small_button(format!("{pct:.0}%")).clicked() {
                                vol_pct = pct;
                                next_muted = false;
                                changed = true;
                            }
                        }
                    });
                });
        });

    if changed {
        state.set_audio_config(next_muted, vol_pct / 100.0);
    }

    let pop_rect = area_resp.response.rect.expand2(Vec2::new(6.0, 8.0));
    let keep_hover = hovering_btn
        || pointer_pos.is_some_and(|p| pop_rect.contains(p))
        || ctx.input(|i| i.pointer.any_down());
    ctx.data_mut(|d| d.insert_temp(hover_open_id, keep_hover));

    if state.audio_popup_open {
        let clicked_outside = ctx.input(|i| {
            i.pointer.any_pressed()
                && i.pointer
                    .interact_pos()
                    .is_some_and(|p| !pop_rect.contains(p) && !btn_rect.contains(p))
        });
        if clicked_outside {
            state.audio_popup_open = false;
        }
    }
}

fn draw_auto_key_button(state: &mut StudioState, ui: &mut egui::Ui) {
    let on = state.auto_key;
    let size = Vec2::new(78.0, 22.0);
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
        Pos2::new(rect.left() + 10.0, rect.center().y),
        3.8,
        if on { theme::DANGER_RED } else { theme::TEXT_MUTED },
    );
    p.text(
        Pos2::new(rect.left() + 19.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        "Auto-Key",
        egui::FontId::proportional(11.0),
        if on {
            Color32::WHITE
        } else {
            theme::TEXT_SECONDARY
        },
    );
    if resp.clicked() {
        state.auto_key = !state.auto_key;
        state.status_message = if state.auto_key {
            "Auto-Key ON — gizmo & inspector edits automatically keyframe".to_string()
        } else {
            "Auto-Key OFF — press I to insert keyframes manually".to_string()
        };
    }
    resp.on_hover_text(
        "Auto-Key: automatically insert keyframes when transforming bones or camera",
    );
}

fn short_snap_label(snap: SnapStep) -> &'static str {
    match snap {
        SnapStep::Off => "Snap: Off",
        SnapStep::Pixel => "1px",
        SnapStep::Quarter => "0.25",
        SnapStep::Block => "1 Blk",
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
                let right_reserved = 420.0;
                let max_msg_w = (ui.available_width() - right_reserved).max(120.0);

                ui.allocate_ui_with_layout(
                    Vec2::new(max_msg_w, 16.0),
                    Layout::left_to_right(Align::Center),
                    |ui| {
                        let (dot_r, _) = ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
                        ui.painter().circle_filled(
                            dot_r.center(),
                            3.0,
                            if state.telemetry.mcpr_recording {
                                theme::DANGER_RED
                            } else if state.world_gen_progress.is_some() {
                                theme::AMBER
                            } else if state.is_playing_experience() {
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
                    if state.telemetry.in_world {
                        ui.separator();
                        let world_label = if state.telemetry.world_name.trim().is_empty() {
                            state.telemetry.world_folder.as_str()
                        } else {
                            state.telemetry.world_name.as_str()
                        };
                        ui.label(
                            RichText::new(format!(
                                "World: {world_label} ({} entities)",
                                state.telemetry.entities.len()
                            ))
                            .size(11.0)
                            .color(theme::ACCENT_GREEN_BRIGHT),
                        );
                    }
                });
            });
        });
}
