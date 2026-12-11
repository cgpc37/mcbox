//! Calm Two-Row Top Studio Chrome (Row 1: Classic Menu Bar, Row 2: Slim 3-Zone Workspace &
//! Transport Header) and Expanded Interactive Bottom Status Bar.
//!
//! Designed for zero widget collision at `1280x760` and `1600x920`, and zero tofu Unicode glyphs
//! via `studio_ui_kit` pure painter-drawn vector icons.

use super::theme::{
    self, ButtonRole, PillTone, icon_button, paint_chevron_down, paint_external_window, paint_play,
    paint_redo, paint_search, paint_stop, paint_undo,
};
use super::viewport_overlays::draw_isometric_block_icon;
use super::workspace::{self, Workspace};
use super::{
    BuiltinPropKind, PlacedModel, Selection, StudioCommand, StudioShowcaseKind, StudioState,
    StudioTab, ViewportCameraBinding, ViewportLayoutPreset,
};
use crate::voxel_edit::VoxelEditTool;
use egui::{
    Align, Align2, Color32, CornerRadius, FontId, Frame, Layout, Margin, Pos2, Rect, RichText,
    Sense, Stroke, StrokeKind, Vec2,
};
use glam::Vec3;
use std::path::PathBuf;
use studio_cinematics::ParticleKind;
use studio_gameplay::PlayGamemode;
use studio_rigging::CustomModel;
use studio_timeline::Interpolation;
use studio_world::WorldTemplateKind;

/// Ensures `tab` is present in the active workspace dock and brought to the front without
/// toggling it closed if it is already active.
pub(crate) fn ensure_tab_open_and_focused(state: &mut StudioState, tab: StudioTab) {
    if state.dock_state.find_tab(&tab).is_some() {
        state.focus_tab(tab);
    } else {
        state.toggle_or_focus_tab(tab);
    }
}

/// Returns the active world / experience title for the header World Pill and status bar.
fn active_world_display_name(state: &StudioState) -> String {
    if state.telemetry.in_world {
        if !state.telemetry.world_name.trim().is_empty() {
            return state.telemetry.world_name.trim().to_string();
        }
        if !state.telemetry.world_folder.trim().is_empty() {
            return state.telemetry.world_folder.trim().to_string();
        }
    }
    if let Some(showcase) = state.active_showcase {
        return showcase.short_label().to_string();
    }
    if !state.active_experience_name.trim().is_empty() {
        return state.active_experience_name.trim().to_string();
    }
    if !state.sequence.name.trim().is_empty() {
        return state.sequence.name.trim().to_string();
    }
    "Studio World".to_string()
}

/// Renders the two-row top chrome:
/// - Row 1 (`24px`, `BG_VOID`): Classic `egui::MenuBar` (`File | Edit | Scene | View | Play | Window | Help`)
/// - Row 2 (`32px`, `BG_PANEL`): Slim 3-Zone Header (Brand + World Pill + Undo/Redo | Workspaces | Search + Transport)
pub fn draw_top_bar(state: &mut StudioState, ui: &mut egui::Ui) {
    draw_menu_bar_row(state, ui);
    draw_slim_header_row(state, ui);
}

fn draw_menu_bar_row(state: &mut StudioState, ui: &mut egui::Ui) {
    let resp = egui::Panel::top("studio_menu_bar")
        .exact_size(24.0)
        .frame(
            Frame::new()
                .fill(theme::BG_VOID)
                .stroke(Stroke::NONE)
                .inner_margin(Margin::symmetric(8, 1)),
        )
        .show(ui, |ui| {
            egui::MenuBar::new().ui(ui, |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                ui.spacing_mut().button_padding = Vec2::new(6.0, 2.0);

                draw_file_menu(state, ui);
                draw_edit_menu(state, ui);
                draw_scene_menu(state, ui);
                draw_view_menu(state, ui);
                draw_play_menu(state, ui);
                draw_window_menu(state, ui);
                draw_help_menu(state, ui);

                // Ambient export progress readout right-aligned in menu bar when active
                if let Some((cur, total)) = state.export_progress {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        theme::status_pill(
                            ui,
                            &format!("Export {cur}/{total}"),
                            PillTone::Warn,
                        );
                    });
                }
            });
        });

    let rect = resp.response.rect;
    ui.painter().hline(
        rect.x_range(),
        rect.bottom() - 0.5,
        Stroke::new(1.0, theme::BORDER_SUBTLE),
    );
}

fn menu_action(ui: &mut egui::Ui, label: &str, shortcut: Option<&str>) -> bool {
    let mut btn = egui::Button::new(RichText::new(label).size(12.0));
    if let Some(sc) = shortcut {
        btn = btn.shortcut_text(sc);
    }
    ui.add(btn).clicked()
}

fn menu_action_enabled(
    ui: &mut egui::Ui,
    enabled: bool,
    label: &str,
    shortcut: Option<&str>,
) -> bool {
    let mut btn = egui::Button::new(RichText::new(label).size(12.0));
    if let Some(sc) = shortcut {
        btn = btn.shortcut_text(sc);
    }
    ui.add_enabled(enabled, btn).clicked()
}

fn draw_file_menu(state: &mut StudioState, ui: &mut egui::Ui) {
    ui.menu_button("File", |ui| {
        ui.set_min_width(240.0);

        if menu_action(ui, "Project & Showcase Hub...", Some("Ctrl+O")) {
            state.open_world_hub(0);
            ui.close();
        }
        if menu_action(ui, "Save Project", Some("Ctrl+S")) {
            state.trigger_save_project();
            ui.close();
        }
        if menu_action(ui, "Load .mcstudio.json...", None) {
            let path = PathBuf::from(state.project_path_input.trim());
            state.status_message = format!("Loading project {}...", path.display());
            state.pending_commands.push(StudioCommand::LoadProject(path));
            ui.close();
        }

        ui.separator();

        if menu_action(ui, "Import .mca Save...", None) {
            state.new_world_draft.template_kind = WorldTemplateKind::McaImport;
            state.open_world_hub(2);
            ui.close();
        }
        if menu_action(ui, "Import Schematic (.schem / .nbt / .json)...", None) {
            ensure_tab_open_and_focused(state, StudioTab::Schematics);
            state.status_message =
                "Opened Schematics panel — expand Import / Export to load .schem, .nbt, or .mcschematic.json"
                    .to_string();
            ui.close();
        }
        if menu_action(ui, "Export Active Schematic...", None) {
            ensure_tab_open_and_focused(state, StudioTab::Schematics);
            state.status_message = if let Some(schem) = state.schematics.selected_schematic() {
                format!(
                    "Ready to export '{}' in Schematics -> Import / Export",
                    schem.name
                )
            } else {
                "Select a schematic in the Schematics panel to export".to_string()
            };
            ui.close();
        }
        if menu_action(ui, "Import Blockbench (.bbmodel)...", None) {
            let trimmed = state.bbmodel_path_input.trim();
            let path = PathBuf::from(trimmed);
            if !trimmed.is_empty() && path.exists() {
                match CustomModel::load_bbmodel(&path) {
                    Ok(model) => {
                        let name = model.name.clone();
                        let has_tex = model.embedded_texture.is_some();
                        let idx = state.custom_models.len();
                        state.custom_models.push(PlacedModel {
                            model,
                            position: state.default_insert_anchor(),
                            rotation_deg: Vec3::ZERO,
                            texture_slot: None,
                        });
                        if has_tex {
                            state
                                .pending_commands
                                .push(StudioCommand::UploadBbModelTexture(idx));
                        }
                        state.selection = Selection::CustomModel(idx);
                        state.status_message = if has_tex {
                            format!("Imported Blockbench '{name}' with embedded texture")
                        } else {
                            format!("Imported Blockbench '{name}'")
                        };
                    }
                    Err(e) => {
                        state.status_message = format!(".bbmodel import error: {e}");
                    }
                }
            } else {
                state.selection = Selection::WorldStage;
                ensure_tab_open_and_focused(state, StudioTab::Inspector);
                state.status_message =
                    "Set a .bbmodel path in Inspector -> Project I/O & Export to import"
                        .to_string();
            }
            ui.close();
        }

        ui.separator();

        if menu_action(ui, "Export Video (MP4 / PNG)...", None) {
            state.video_export_open = true;
            if state.video_export_end_s <= state.video_export_start_s {
                state.video_export_start_s = 0.0;
                state.video_export_end_s = state.sequence.duration.max(1.0);
            }
            ui.close();
        }

        let export_name = if state.active_experience_name.trim().is_empty() {
            state.sequence.name.clone()
        } else {
            state.active_experience_name.clone()
        };

        if menu_action(ui, "Import Java Mod (.jar)...", None) {
            state.pending_commands.push(StudioCommand::BrowseJavaModJar);
            state.status_message = "Select a local Fabric or NeoForge mod .jar...".to_string();
            ui.close();
        }
        if menu_action(ui, "Mod Subsystems & WASM Port...", None) {
            state.mod_subsystems_open = true;
            state
                .pending_commands
                .push(StudioCommand::RefreshModSubsystems { mod_id: None });
            ui.close();
        }
        if menu_action(ui, "Export Horizon Mod (.hmod)...", None) {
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
            ui.close();
        }
        if menu_action(ui, "Test Mod in Horizon (--dev-mod)", None) {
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
            ui.close();
        }
        if menu_action(ui, "Export Standalone Bundle...", None) {
            state.sync_extensions_to_sequence();
            state.pending_commands.push(StudioCommand::ExportStandalone {
                output_dir: PathBuf::from(".local/standalone_export"),
                name: export_name,
            });
            ui.close();
        }

        ui.separator();

        if menu_action_enabled(ui, state.telemetry.in_world, "Close Active World", None) {
            state.pending_commands.push(StudioCommand::CloseWorld);
            state.status_message = "Closing active Horizon world...".to_string();
            ui.close();
        }
    });
}

fn draw_edit_menu(state: &mut StudioState, ui: &mut egui::Ui) {
    ui.menu_button("Edit", |ui| {
        ui.set_min_width(240.0);

        let can_undo = state.edit_history.can_undo() || state.voxel.history.undo_count() > 0;
        let undo_label = state
            .edit_history
            .undo_label()
            .map(|l| format!("Undo: {l}"))
            .unwrap_or_else(|| "Undo".to_string());
        if menu_action_enabled(ui, can_undo, &undo_label, Some("Ctrl+Z")) {
            state.universal_undo();
            ui.close();
        }

        let can_redo = state.edit_history.can_redo() || state.voxel.history.redo_count() > 0;
        let redo_label = state
            .edit_history
            .redo_label()
            .map(|l| format!("Redo: {l}"))
            .unwrap_or_else(|| "Redo".to_string());
        if menu_action_enabled(ui, can_redo, &redo_label, Some("Ctrl+Y")) {
            state.universal_redo();
            ui.close();
        }

        if menu_action(ui, "Edit History Stack...", None) {
            state.undo_history_popup_open = !state.undo_history_popup_open;
            ui.close();
        }

        ui.separator();

        if menu_action(ui, "Duplicate Selected", Some("Shift+D")) {
            state.duplicate_selected();
            ui.close();
        }
        if menu_action(ui, "Delete Selected", Some("Delete")) {
            state.delete_selected();
            ui.close();
        }
        if menu_action(ui, "Hide Selected", Some("H")) {
            state.toggle_hide_selected();
            ui.close();
        }
        if menu_action(ui, "Unhide All", Some("Alt+H")) {
            state.unhide_all();
            ui.close();
        }

        ui.separator();

        let sim_label = if state.editor_world_paused {
            "Editor World Simulation: Paused (Click for Live)"
        } else {
            "Editor World Simulation: Live (Click to Pause)"
        };
        if menu_action(ui, sim_label, None) {
            state.set_editor_paused(!state.editor_world_paused);
            ui.close();
        }

        if ui
            .checkbox(&mut state.auto_key, "Auto-Keyframing")
            .changed()
        {
            state.status_message = if state.auto_key {
                "Auto-Key ON — gizmo & inspector edits automatically keyframe".to_string()
            } else {
                "Auto-Key OFF — press I to insert keyframes manually".to_string()
            };
            ui.close();
        }

        ui.menu_button("Interpolation Curve", |ui| {
            for interp in [
                Interpolation::Linear,
                Interpolation::SmoothStep,
                Interpolation::CatmullRom,
                Interpolation::Bezier,
                Interpolation::Constant,
            ] {
                let selected = state.active_interpolation == interp;
                if ui.selectable_label(selected, interp.label()).clicked() {
                    state.active_interpolation = interp;
                    state.status_message =
                        format!("Interpolation curve: {}", interp.label());
                    ui.close();
                }
            }
        });
    });
}

fn draw_scene_menu(state: &mut StudioState, ui: &mut egui::Ui) {
    ui.menu_button("Scene", |ui| {
        ui.set_min_width(235.0);
        let pos = state.default_insert_anchor();

        ui.menu_button("Add Animated Actor", |ui| {
            for (skin, label) in [("steve", "Steve"), ("alex", "Alex"), ("kai", "Kai")] {
                if menu_action(ui, label, None) {
                    state.insert_animated_actor_at(skin, pos);
                    ui.close();
                }
            }
        });

        ui.menu_button("Insert Light", |ui| {
            if menu_action(ui, "Warm Point Light (2800K)", None) {
                state.insert_warm_point_light_at(pos);
                ui.close();
            }
            if menu_action(ui, "Neon Cyan Point Light", None) {
                state.insert_neon_cyan_point_light_at(pos);
                ui.close();
            }
            if menu_action(ui, "Volumetric Spotlight", None) {
                state.insert_volumetric_spotlight_at(pos);
                ui.close();
            }
        });

        ui.menu_button("Insert Particle Emitter", |ui| {
            for (kind, label) in [
                (ParticleKind::Magic, "Magic"),
                (ParticleKind::Fire, "Fire"),
                (ParticleKind::Smoke, "Smoke"),
                (ParticleKind::Dust, "Dust"),
                (ParticleKind::Snow, "Snow"),
            ] {
                if menu_action(ui, label, None) {
                    state.insert_particle_emitter_at(kind, pos);
                    ui.close();
                }
            }
        });

        ui.menu_button("Insert Trigger", |ui| {
            if menu_action(ui, "Walk-In Zone", None) {
                state.insert_trigger_zone_at(pos);
                ui.close();
            }
            if menu_action(ui, "[F] NPC Talk", None) {
                state.insert_npc_talk_interaction_at("Villager NPC", pos);
                ui.close();
            }
            if menu_action(ui, "[E] Inspect Marker", None) {
                state.insert_inspect_marker_at(pos);
                ui.close();
            }
        });

        ui.menu_button("Insert 3D Prop", |ui| {
            for prop in [
                BuiltinPropKind::GoldenRelic,
                BuiltinPropKind::WoodenCrate,
                BuiltinPropKind::Pedestal,
            ] {
                if menu_action(ui, prop.label(), None) {
                    state.insert_builtin_prop_at(prop, pos);
                    ui.close();
                }
            }
        });

        ui.separator();

        if menu_action(ui, "Place Interactive Trigger Volume", None) {
            state.voxel.enabled = true;
            state.voxel.tool = VoxelEditTool::PlaceTrigger;
            state.status_message =
                "Place Trigger Volume — click in 3D to drop a 3×3×3 interactive trigger"
                    .to_string();
            ui.close();
        }
        if menu_action(ui, "Open Schematics Panel", None) {
            ensure_tab_open_and_focused(state, StudioTab::Schematics);
            ui.close();
        }
        if menu_action(ui, "Browse Entity & Model Library (85+)...", None) {
            let screen = ui.ctx().content_rect().center();
            state.open_entity_library_picker(pos, screen);
            ui.close();
        }
        if menu_action(ui, "Lighting & FX Panel", None) {
            ensure_tab_open_and_focused(state, StudioTab::CinematicsFx);
            ui.close();
        }
    });
}

fn draw_view_menu(state: &mut StudioState, ui: &mut egui::Ui) {
    ui.menu_button("View", |ui| {
        ui.set_min_width(220.0);

        ui.menu_button("Viewport Layout", |ui| {
            for (preset, label) in [
                (ViewportLayoutPreset::Single, "Single 1x"),
                (ViewportLayoutPreset::DualEditorAndDirector, "Dual Cam"),
                (ViewportLayoutPreset::DualEditorAndTopOrtho, "Top + 3D"),
                (ViewportLayoutPreset::QuadView, "Quad 2x2"),
            ] {
                let selected = state.viewport_layout == preset;
                if ui.selectable_label(selected, label).clicked() {
                    state.apply_viewport_layout(preset);
                    ui.close();
                }
            }
        });

        ui.menu_button("In-Game UI Font", |ui| {
            use super::mod_overlays::InGameUiFontMode;
            for mode in [
                InGameUiFontMode::ModNativeDefault,
                InGameUiFontMode::MinecraftDefault,
                InGameUiFontMode::StudioClean,
            ] {
                let selected = state.in_game_font_mode == mode;
                if ui.selectable_label(selected, mode.label()).clicked() {
                    state.in_game_font_mode = mode;
                    state.status_message = format!("In-Game UI Font: {}", mode.label());
                    ui.close();
                }
            }
            if let Some(custom_name) = state.custom_in_game_font_name.clone() {
                let selected = state.in_game_font_mode == InGameUiFontMode::CustomTtf;
                if ui
                    .selectable_label(selected, format!("Custom: {custom_name}"))
                    .clicked()
                {
                    state.in_game_font_mode = InGameUiFontMode::CustomTtf;
                    state.status_message = format!("In-Game UI Font: {custom_name}");
                    ui.close();
                }
            }
            ui.separator();
            if ui.button("Load Custom Font (.ttf / .otf)...").clicked() {
                state.pending_commands.push(StudioCommand::BrowseInGameFontFile);
                ui.close();
            }
        });

        ui.separator();

        if ui.checkbox(&mut state.overlays.show_grid, "Show Grid").changed() {
            ui.close();
        }
        if ui
            .checkbox(&mut state.overlays.show_stage, "Show Stage Floor")
            .changed()
        {
            ui.close();
        }
        if ui
            .checkbox(&mut state.overlays.show_skeleton, "Show Skeleton")
            .changed()
        {
            ui.close();
        }
        if ui
            .checkbox(&mut state.overlays.show_camera_path, "Show Camera Path")
            .changed()
        {
            ui.close();
        }
        if ui
            .checkbox(&mut state.overlays.show_trigger_zone, "Show Trigger Zones")
            .changed()
        {
            ui.close();
        }
        if ui
            .checkbox(&mut state.overlays.onion_skin_enabled, "3D Onion Skinning")
            .changed()
        {
            ui.close();
        }

        ui.separator();

        if menu_action(ui, "Frame Selected", Some(".")) {
            state.frame_selected_camera();
            ui.close();
        }
        if menu_action(ui, "Front View", None) {
            state.set_blender_ortho_view(1);
            ui.close();
        }
        if menu_action(ui, "Right View", None) {
            state.set_blender_ortho_view(3);
            ui.close();
        }
        if menu_action(ui, "Top View", None) {
            state.set_blender_ortho_view(7);
            ui.close();
        }
        if menu_action(ui, "Toggle Ortho / Perspective", None) {
            state.set_blender_ortho_view(5);
            ui.close();
        }

        ui.separator();

        let fp_label = if state.first_person_camera {
            "First-Person Fly (Active)"
        } else {
            "First-Person Fly"
        };
        if menu_action(ui, fp_label, Some("F")) {
            state.toggle_first_person_camera();
            ui.close();
        }

        let dir_active = state.use_director_camera();
        let dir_label = if dir_active {
            "Director Camera (Active)"
        } else {
            "Director Camera"
        };
        if menu_action(ui, dir_label, Some("Tab")) {
            state.set_active_camera_binding(if dir_active {
                ViewportCameraBinding::EditorPerspective
            } else {
                ViewportCameraBinding::DirectorTimeline
            });
            ui.close();
        }
    });
}

fn draw_play_menu(state: &mut StudioState, ui: &mut egui::Ui) {
    ui.menu_button("Play", |ui| {
        ui.set_min_width(240.0);

        if state.is_playing_experience() {
            if menu_action(ui, "Stop & Return to Editor", Some("Shift+F5")) {
                state.exit_play_mode();
                ui.close();
            }
        } else if menu_action(ui, "Play in Editor", Some("F5")) {
            state.enter_play_mode();
            ui.close();
        }

        if menu_action(ui, "Launch Standalone Game Window", None) {
            state.sync_extensions_to_sequence();
            state
                .pending_commands
                .push(StudioCommand::LaunchStandaloneWindow(state.active_showcase));
            state.status_message =
                "Launching Standalone Game Window (zero Editor UI)...".to_string();
            ui.close();
        }

        ui.separator();

        ui.menu_button("Gamemode Override", |ui| {
            let current = state.play_gamemode_override;
            if ui
                .selectable_label(current.is_none(), "Default (Experience)")
                .clicked()
            {
                state.play_gamemode_override = None;
                state
                    .pending_commands
                    .push(StudioCommand::SetPlayGamemodeOverride(
                        state.engine_overrides.play_gamemode,
                    ));
                ui.close();
            }
            if ui
                .selectable_label(current == Some(PlayGamemode::Adventure), "Adventure")
                .clicked()
            {
                state.play_gamemode_override = Some(PlayGamemode::Adventure);
                state
                    .pending_commands
                    .push(StudioCommand::SetPlayGamemodeOverride(
                        PlayGamemode::Adventure,
                    ));
                ui.close();
            }
            if ui
                .selectable_label(current == Some(PlayGamemode::Creative), "Creative")
                .clicked()
            {
                state.play_gamemode_override = Some(PlayGamemode::Creative);
                state
                    .pending_commands
                    .push(StudioCommand::SetPlayGamemodeOverride(PlayGamemode::Creative));
                ui.close();
            }
        });

        ui.separator();

        let mcpr_label = if state.telemetry.mcpr_recording {
            "Stop Packet Replay (.mcpr)"
        } else {
            "Record Packet Replay (.mcpr)"
        };
        if menu_action(ui, mcpr_label, None) {
            state
                .pending_commands
                .push(StudioCommand::ToggleMcprRecording);
            ui.close();
        }

        let flash_label = if state.flash_recording {
            format!(
                "Stop Flashback Motion ({:.1}s)",
                state.flash_clip.duration()
            )
        } else {
            "Record Flashback Motion (20Hz)".to_string()
        };
        if menu_action(ui, &flash_label, None) {
            if state.flash_recording {
                state.stop_flash_recording();
            } else {
                state.start_flash_recording();
            }
            ui.close();
        }

        let has_clip = !state.flash_clip.is_empty();
        if menu_action_enabled(ui, has_clip, "Bake Flashback Clip", None) {
            state.bake_flashback_clip_to_timeline();
            ui.close();
        }
    });
}

fn showcase_menu_label(kind: StudioShowcaseKind) -> &'static str {
    match kind {
        StudioShowcaseKind::ForestHorror => "Pine Hollow (1st-Person Horror)",
        StudioShowcaseKind::MinecraftDungeons => "Minecraft Dungeons (Isometric ARPG)",
        StudioShowcaseKind::CaveFallShort => "The Sign in the Dark (Animation)",
        _ => kind.short_label(),
    }
}

fn draw_window_menu(state: &mut StudioState, ui: &mut egui::Ui) {
    ui.menu_button("Window", |ui| {
        ui.set_min_width(230.0);

        ui.menu_button("Workspaces", |ui| {
            for ws in Workspace::ALL {
                let selected = state.workspace == ws;
                let btn = egui::Button::new(ws.label())
                    .selected(selected)
                    .shortcut_text(ws.shortcut_hint());
                if ui.add(btn).clicked() {
                    state.forced_workspace = None;
                    state.set_workspace(ws);
                    ui.close();
                }
            }
        });

        if menu_action(ui, "Open AI Chat", Some("Ctrl+0")) {
            state.forced_workspace = None;
            state.set_workspace(Workspace::AiChat);
            ensure_tab_open_and_focused(state, StudioTab::AiChat);
            state.status_message = "Opened AI Chat & ACP Workspace".to_string();
            ui.close();
        }

        if menu_action(ui, "Open UI Designer", Some("Ctrl+4")) {
            state.forced_workspace = None;
            state.set_workspace(Workspace::Ui);
            ensure_tab_open_and_focused(state, StudioTab::UiCanvas);
            state.status_message = "Opened Visual UI & Menu Designer".to_string();
            ui.close();
        }

        if menu_action(ui, "Open Audio & MC Sound Browser", None) {
            state.open_audio_browser_for(super::AudioBrowserTab::MinecraftSounds, None);
            state.status_message = "Opened Audio & Legal Minecraft Sound Browser".to_string();
            ui.close();
        }

        if menu_action(ui, "Reset Current Workspace Layout", None) {
            state.reset_workspace_layout();
            ui.close();
        }

        ui.separator();

        ui.menu_button("Panels", |ui| {
            ui.set_min_width(190.0);
            for &tab in workspace::all_dockable_panels() {
                let mut is_open = state.dock_state.find_tab(&tab).is_some();
                if ui.checkbox(&mut is_open, tab.panel_label()).changed() {
                    state.toggle_or_focus_tab(tab);
                    ui.close();
                }
            }
        });

        ui.separator();

        ui.menu_button("Showcases & Templates", |ui| {
            ui.set_min_width(330.0);
            ui.label(
                RichText::new("Flagship Showcases")
                    .size(11.0)
                    .color(theme::TEXT_MUTED),
            );
            for kind in StudioShowcaseKind::ALL {
                ui.horizontal(|ui| {
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new("Standalone")
                                    .size(10.5)
                                    .strong()
                                    .color(Color32::WHITE),
                            )
                            .fill(theme::ACCENT_BLUE)
                            .stroke(Stroke::new(1.0, Color32::from_rgb(106, 148, 212)))
                            .corner_radius(CornerRadius::same(theme::CHIP_RADIUS_U8)),
                        )
                        .on_hover_text(format!(
                            "Launch {} in a clean Standalone Game Window",
                            kind.short_label()
                        ))
                        .clicked()
                    {
                        state
                            .pending_commands
                            .push(StudioCommand::LaunchStandaloneWindow(Some(kind)));
                        state.status_message = format!(
                            "Launching {} in Standalone Game Window...",
                            kind.short_label()
                        );
                        ui.close();
                    }

                    if ui
                        .button(showcase_menu_label(kind))
                        .on_hover_text(kind.label())
                        .clicked()
                    {
                        state
                            .pending_commands
                            .push(StudioCommand::LaunchShowcase(kind));
                        state.push_event_log(format!(
                            "[showcase] Opening {} in Editor",
                            kind.short_label()
                        ));
                        state.status_message =
                            format!("Opening Showcase in Editor: {}...", kind.short_label());
                        ui.close();
                    }
                });
            }

            ui.separator();
            ui.label(
                RichText::new("Legacy Templates (.mcstudio.json)")
                    .size(11.0)
                    .color(theme::TEXT_MUTED),
            );
            for (title, rel_path) in [
                (
                    "Mini-RPG: Eldergrove",
                    "examples/experiences/mini_rpg.mcstudio.json",
                ),
                (
                    "Narrative: Whispering Cave",
                    "examples/experiences/narrative_cave.mcstudio.json",
                ),
                (
                    "Arcade: Subway Dash",
                    "examples/experiences/subway_surfer_mc.mcstudio.json",
                ),
            ] {
                if menu_action(ui, title, None) {
                    state
                        .pending_commands
                        .push(StudioCommand::LoadExperience(PathBuf::from(rel_path)));
                    ui.close();
                }
            }
        });
    });
}

fn draw_help_menu(state: &mut StudioState, ui: &mut egui::Ui) {
    ui.menu_button("Help", |ui| {
        ui.set_min_width(240.0);

        if menu_action(ui, "Command Palette...", Some("Ctrl+K")) {
            state.open_command_palette();
            ui.close();
        }
        if menu_action(ui, "Keyboard Shortcuts...", None) {
            state.command_palette_open = false;
            state.command_palette_just_opened = false;
            state.world_hub_open = false;
            state.shortcuts_modal_open = true;
            ui.close();
        }
        if menu_action(ui, "Show Start-Here Checklist", None) {
            state.start_here_dismissed = false;
            state.status_message = "Start-Here Checklist enabled".to_string();
            ui.close();
        }

        ui.separator();

        ui.checkbox(
            &mut state.show_welcome_on_startup,
            "Show Welcome Hub on Bare Launch",
        );
    });
}

const EDITOR_WORKSPACES: [Workspace; 6] = [
    Workspace::Build,
    Workspace::Animate,
    Workspace::Logic,
    Workspace::Ui,
    Workspace::Game,
    Workspace::Playtest,
];

/// Row 2: Slim 3-Zone Header (`32px`, `BG_PANEL`, `1px BORDER_SUBTLE` bottom border).
/// Allocates 3 strictly disjoint horizontal zone rects so widgets can NEVER collide.
fn draw_slim_header_row(state: &mut StudioState, ui: &mut egui::Ui) {
    let resp = egui::Panel::top("studio_top_bar")
        .exact_size(32.0)
        .frame(
            Frame::new()
                .fill(theme::BG_PANEL)
                .stroke(Stroke::NONE)
                .inner_margin(Margin::symmetric(8, 3)),
        )
        .show(ui, |ui| {
            let full_rect = ui.available_rect_before_wrap();
            let avail_w = full_rect.width().max(320.0);
            let row_h = full_rect.height().max(24.0);

            // Compute exact centered width for AI Chat pill + segmented 6-workspace switcher
            let ws_font = FontId::proportional(11.5);
            let ai_chat_text_w = ui
                .painter()
                .layout_no_wrap("AI Chat".to_owned(), ws_font.clone(), Color32::WHITE)
                .size()
                .x;
            let ai_chat_pill_w = ai_chat_text_w + 26.0;
            let ws_inner_w: f32 = EDITOR_WORKSPACES
                .iter()
                .map(|ws| {
                    ui.painter()
                        .layout_no_wrap(ws.label().to_owned(), ws_font.clone(), Color32::WHITE)
                        .size()
                        .x
                        + 18.0
                })
                .sum::<f32>()
                + (EDITOR_WORKSPACES.len().saturating_sub(1) as f32 * 2.0)
                + 8.0;
            let center_w = (ai_chat_pill_w + 6.0 + ws_inner_w).min((avail_w * 0.44).max(280.0));
            let gap = 8.0f32;
            let side_w = ((avail_w - center_w - gap * 2.0) * 0.5).max(120.0);

            let left_rect = Rect::from_min_size(full_rect.min, Vec2::new(side_w, row_h));
            let center_rect = Rect::from_min_size(
                Pos2::new(full_rect.center().x - center_w * 0.5, full_rect.top()),
                Vec2::new(center_w, row_h),
            );
            let right_rect = Rect::from_min_size(
                Pos2::new(center_rect.right() + gap, full_rect.top()),
                Vec2::new(
                    (full_rect.right() - (center_rect.right() + gap)).max(120.0),
                    row_h,
                ),
            );

            // Allocate the full row so parent layout advances cleanly
            let _ = ui.allocate_rect(full_rect, Sense::hover());

            // --- Left Zone: Brand + World Pill + Compact Vector Undo/Redo + History Count ---
            let mut left_ui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(left_rect)
                    .layout(Layout::left_to_right(Align::Center)),
            );
            draw_header_left_zone(state, &mut left_ui, side_w);

            // --- Center Zone: Segmented Workspace Switcher (Build | Animate | Logic | UI | Game | Playtest) ---
            let mut center_ui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(center_rect)
                    .layout(Layout::left_to_right(Align::Center)),
            );
            draw_header_workspace_switcher(state, &mut center_ui);

            // --- Right Zone: Quick-Search Pill + Conditional REC Pill + Transport Group ---
            let mut right_ui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(right_rect)
                    .layout(Layout::right_to_left(Align::Center)),
            );
            draw_header_right_zone(state, &mut right_ui, avail_w);
        });

    let rect = resp.response.rect;
    ui.painter().hline(
        rect.x_range(),
        rect.bottom() - 0.5,
        Stroke::new(1.0, theme::BORDER_SUBTLE),
    );
}

fn draw_header_left_zone(state: &mut StudioState, ui: &mut egui::Ui, zone_w: f32) {
    ui.spacing_mut().item_spacing.x = 5.0;

    // 1. Grass-block mini emblem + brand title
    let (logo_rect, _) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::hover());
    draw_isometric_block_icon(ui.painter(), logo_rect, "minecraft:grass_block");
    ui.label(
        RichText::new("MC Studio")
            .strong()
            .size(12.5)
            .color(theme::TEXT_PRIMARY),
    );

    // 2. Clickable World Pill (world name + vector chevron -> open_world_hub(0))
    let world_name = active_world_display_name(state);
    // Reserve room for emblem+brand (~96px) + undo/redo/count (~86px)
    let pill_max_w = (zone_w - 196.0).clamp(84.0, 190.0);
    draw_world_pill(state, ui, &world_name, pill_max_w);

    // 3. Compact 22x22 vector Undo/Redo buttons + stack count pill
    let can_undo = state.edit_history.can_undo() || state.voxel.history.undo_count() > 0;
    let can_redo = state.edit_history.can_redo() || state.voxel.history.redo_count() > 0;
    let undo_count = state
        .edit_history
        .undo_len()
        .max(state.voxel.history.undo_count());
    let undo_tip = state
        .edit_history
        .undo_label()
        .map(|l| format!("Undo: {l} (Ctrl+Z)"))
        .unwrap_or_else(|| "Undo (Ctrl+Z)".to_string());
    let redo_tip = state
        .edit_history
        .redo_label()
        .map(|l| format!("Redo: {l} (Ctrl+Y)"))
        .unwrap_or_else(|| "Redo (Ctrl+Y)".to_string());

    ui.spacing_mut().item_spacing.x = 3.0;
    if icon_button(ui, 22.0, false, can_undo, &undo_tip, paint_undo).clicked() {
        state.universal_undo();
    }
    if icon_button(ui, 22.0, false, can_redo, &redo_tip, paint_redo).clicked() {
        state.universal_redo();
    }

    // Subtle clickable history count pill opening `undo_history_popup_open`
    let count_text = undo_count.to_string();
    let active = state.undo_history_popup_open;
    let count_btn = egui::Button::new(
        RichText::new(count_text)
            .monospace()
            .size(10.5)
            .color(if active {
                Color32::WHITE
            } else if undo_count > 0 {
                theme::TEXT_PRIMARY
            } else {
                theme::TEXT_MUTED
            }),
    )
    .fill(if active {
        theme::ACCENT_BLUE
    } else {
        theme::BG_SURFACE
    })
    .stroke(Stroke::new(
        1.0,
        if active {
            Color32::from_rgb(112, 156, 220)
        } else {
            theme::BORDER_SUBTLE
        },
    ))
    .corner_radius(CornerRadius::same(theme::CHIP_RADIUS_U8))
    .min_size(Vec2::new(24.0, 22.0));

    if ui
        .add(count_btn)
        .on_hover_text(format!(
            "Edit History ({undo_count} undo · {} redo) — click to inspect stack",
            state.edit_history.redo_len()
        ))
        .clicked()
    {
        state.undo_history_popup_open = !state.undo_history_popup_open;
    }
}

fn draw_world_pill(state: &mut StudioState, ui: &mut egui::Ui, name: &str, max_w: f32) {
    let font = FontId::proportional(11.5);
    let text_galley = ui
        .painter()
        .layout_no_wrap(name.to_owned(), font.clone(), theme::TEXT_PRIMARY);
    let desired_w = (text_galley.size().x + 28.0).clamp(72.0, max_w);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(desired_w, 22.0), Sense::click());

    if ui.is_rect_visible(rect) {
        let hovered = resp.hovered();
        let open = state.world_hub_open;
        let fill = if open {
            theme::BG_ELEVATED
        } else if hovered {
            theme::BG_HOVER
        } else {
            theme::BG_SURFACE
        };
        let border = if open {
            theme::ACCENT_BLUE
        } else if hovered {
            theme::BORDER_STRONG
        } else {
            theme::BORDER_SUBTLE
        };

        let painter = ui.painter();
        painter.rect(
            rect,
            CornerRadius::same(theme::CHIP_RADIUS_U8),
            fill,
            Stroke::new(1.0, border),
            StrokeKind::Inside,
        );

        let text_left = rect.left() + 8.0;
        let chevron_w = 16.0;
        let text_clip = Rect::from_min_max(
            Pos2::new(text_left, rect.top()),
            Pos2::new((rect.right() - chevron_w - 2.0).max(text_left), rect.bottom()),
        );
        painter.with_clip_rect(text_clip).text(
            Pos2::new(text_left, rect.center().y),
            Align2::LEFT_CENTER,
            name,
            font,
            if hovered || open {
                Color32::WHITE
            } else {
                theme::TEXT_PRIMARY
            },
        );

        let chev_rect = Rect::from_center_size(
            Pos2::new(rect.right() - 10.0, rect.center().y),
            Vec2::splat(10.0),
        );
        paint_chevron_down(
            painter,
            chev_rect,
            if hovered || open {
                Color32::WHITE
            } else {
                theme::TEXT_SECONDARY
            },
        );
    }

    if resp
        .on_hover_text(format!(
            "Active World: {name}\nClick to open Project & Showcase Hub (Ctrl+O)"
        ))
        .clicked()
    {
        state.open_world_hub(0);
    }
}

fn draw_header_workspace_switcher(state: &mut StudioState, ui: &mut egui::Ui) {
    let mut switch_to: Option<Workspace> = None;

    ui.spacing_mut().item_spacing.x = 6.0;

    // 1. Sleek Unity Spark-style AI Chat pill button (distinct subtle steel-blue highlight + live emerald bridge dot)
    if draw_ai_chat_workspace_pill(
        ui,
        state.workspace == Workspace::AiChat,
        state.acp_chat.bridge_listening,
        state.acp_chat.bridge_port,
    )
    .clicked()
    {
        switch_to = Some(Workspace::AiChat);
    }

    // 2. Clean 6-workspace segmented switcher (Build | Animate | Logic | UI | Game | Playtest)
    Frame::new()
        .fill(theme::BG_VOID)
        .stroke(Stroke::new(1.0, theme::BORDER_SUBTLE))
        .corner_radius(CornerRadius::same(theme::CORNER_RADIUS_U8))
        .inner_margin(Margin::same(2))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                ui.spacing_mut().button_padding = Vec2::new(8.0, 2.0);
                for ws in EDITOR_WORKSPACES {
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
                        theme::ACCENT_BLUE
                    } else {
                        Color32::TRANSPARENT
                    })
                    .stroke(if active {
                        Stroke::new(1.0, Color32::from_rgb(112, 156, 220))
                    } else {
                        Stroke::NONE
                    })
                    .corner_radius(CornerRadius::same(theme::CHIP_RADIUS_U8));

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
}

fn draw_ai_chat_workspace_pill(
    ui: &mut egui::Ui,
    active: bool,
    bridge_listening: bool,
    bridge_port: u16,
) -> egui::Response {
    let font = FontId::proportional(11.5);
    let galley = ui
        .painter()
        .layout_no_wrap("AI Chat".to_owned(), font, Color32::PLACEHOLDER);
    let dot_space = 11.0;
    let pad_x = 8.0;
    let desired = Vec2::new(pad_x * 2.0 + dot_space + galley.size().x, 22.0);
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());

    if ui.is_rect_visible(rect) {
        let hovered = resp.hovered();
        let (fill, border, fg) = if active {
            (
                Color32::from_rgb(44, 68, 108),
                Color32::from_rgb(112, 156, 220),
                Color32::WHITE,
            )
        } else if hovered {
            (
                Color32::from_rgb(38, 46, 62),
                Color32::from_rgb(84, 112, 158),
                Color32::WHITE,
            )
        } else {
            (
                Color32::from_rgb(28, 32, 42),
                Color32::from_rgb(56, 68, 90),
                theme::TEXT_PRIMARY,
            )
        };

        let painter = ui.painter();
        painter.rect(
            rect,
            CornerRadius::same(11),
            fill,
            Stroke::new(1.0, border),
            StrokeKind::Inside,
        );

        let dot_center = Pos2::new(rect.left() + pad_x + 3.0, rect.center().y);
        if bridge_listening {
            let emerald = Color32::from_rgb(76, 184, 114);
            painter.circle_filled(
                dot_center,
                4.8,
                Color32::from_rgba_unmultiplied(emerald.r(), emerald.g(), emerald.b(), 64),
            );
            painter.circle_filled(dot_center, 2.8, emerald);
        } else {
            let idle_dot = if active {
                Color32::from_rgb(142, 180, 232)
            } else {
                theme::TEXT_MUTED
            };
            painter.circle_filled(dot_center, 2.5, idle_dot);
        }

        let text_pos = Pos2::new(
            rect.left() + pad_x + dot_space,
            rect.center().y - galley.size().y * 0.5,
        );
        painter.galley_with_override_text_color(text_pos, galley, fg);
    }

    let bridge_tip = if bridge_listening {
        format!("ACP Bridge LIVE on 127.0.0.1:{bridge_port}")
    } else {
        format!("Local Studio Director (Bridge port :{bridge_port})")
    };
    resp.on_hover_text(format!(
        "AI Chat Workspace (Ctrl+0)\nClean 2-pane Unity Spark-style AI Chat + interactive 3D Viewport\n{bridge_tip}"
    ))
}

fn draw_header_right_zone(state: &mut StudioState, ui: &mut egui::Ui, total_header_w: f32) {
    ui.spacing_mut().item_spacing.x = 6.0;

    // Remember: Layout is right_to_left, so widgets are added right-most first!

    // 1. Secondary Standalone button (painted external-window icon)
    if draw_icon_label_button(
        ui,
        "Standalone",
        ButtonRole::Secondary,
        paint_external_window,
        "Launch the current experience in a clean Standalone Game Window (zero Editor UI)",
    )
    .clicked()
    {
        state.sync_extensions_to_sequence();
        state
            .pending_commands
            .push(StudioCommand::LaunchStandaloneWindow(state.active_showcase));
        state.status_message =
            "Launching Standalone Game Window (zero Editor UI)...".to_string();
    }

    // 2. Primary Play / Stop Transport (+ compact GM toggle only while playing)
    if state.is_playing_experience() {
        draw_play_gamemode_toggle(state, ui);

        if draw_icon_label_button(
            ui,
            "Stop (Shift+F5)",
            ButtonRole::Danger,
            paint_stop,
            "Stop Play in Editor and restore pre-play scene state (Shift+F5)",
        )
        .clicked()
        {
            state.exit_play_mode();
        }
    } else if draw_icon_label_button(
        ui,
        "Play (F5)",
        ButtonRole::Primary,
        paint_play,
        "Playtest inside Studio Editor (F5) — scene & world changes restored on Stop",
    )
    .clicked()
    {
        state.enter_play_mode();
    }

    // 3. Conditional glowing red REC pill ONLY while mcpr_recording || flash_recording
    if state.telemetry.mcpr_recording || state.flash_recording {
        let rec_label = if state.telemetry.mcpr_recording && state.flash_recording {
            "REC .mcpr+Motion".to_string()
        } else if state.telemetry.mcpr_recording {
            "REC .mcpr".to_string()
        } else {
            format!("REC {:.1}s", state.flash_clip.duration())
        };
        let (rect, resp) = draw_rec_pill(ui, &rec_label);
        let _ = rect;
        if resp
            .on_hover_text("Recording active — click to stop recording")
            .clicked()
        {
            if state.telemetry.mcpr_recording {
                state
                    .pending_commands
                    .push(StudioCommand::ToggleMcprRecording);
            }
            if state.flash_recording {
                state.stop_flash_recording();
            }
        }
    }

    // 4. Compact Ctrl+K quick-search pill (compresses cleanly under 1340px)
    let compact_search = total_header_w < 1340.0;
    if draw_quick_search_pill(ui, compact_search, state.command_palette_open).clicked() {
        state.open_command_palette();
    }
}

fn draw_icon_label_button(
    ui: &mut egui::Ui,
    label: &str,
    role: ButtonRole,
    paint_icon: impl FnOnce(&egui::Painter, Rect, Color32),
    tooltip: &str,
) -> egui::Response {
    let (base_fill, hover_fill, stroke, text_color, icon_color) = match role {
        ButtonRole::Primary => (
            theme::ACCENT_GREEN_SOLID_BG,
            Color32::from_rgb(48, 108, 44),
            Stroke::new(1.0, theme::ACCENT_GREEN),
            Color32::WHITE,
            theme::ACCENT_GREEN_BRIGHT,
        ),
        ButtonRole::Danger => (
            Color32::from_rgb(156, 40, 40),
            Color32::from_rgb(184, 52, 52),
            Stroke::new(1.0, theme::DANGER_RED),
            Color32::WHITE,
            Color32::WHITE,
        ),
        ButtonRole::Secondary => (
            theme::BG_SURFACE,
            theme::BG_HOVER,
            Stroke::new(1.0, theme::BORDER_SUBTLE),
            theme::TEXT_PRIMARY,
            theme::TEXT_SECONDARY,
        ),
        ButtonRole::Ghost => (
            Color32::TRANSPARENT,
            theme::BG_HOVER,
            Stroke::NONE,
            theme::TEXT_SECONDARY,
            theme::TEXT_SECONDARY,
        ),
    };

    let font = FontId::proportional(11.5);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font, text_color);
    let icon_size = 11.0f32;
    let pad_x = 8.0f32;
    let gap = 5.0f32;
    let desired = Vec2::new(pad_x * 2.0 + icon_size + gap + galley.size().x, 22.0);
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());

    if ui.is_rect_visible(rect) {
        let hovered = resp.hovered();
        let fill = if hovered { hover_fill } else { base_fill };
        let active_stroke = if hovered && role == ButtonRole::Secondary {
            Stroke::new(1.0, theme::BORDER_STRONG)
        } else {
            stroke
        };
        let painter = ui.painter();
        painter.rect(
            rect,
            CornerRadius::same(theme::CHIP_RADIUS_U8),
            fill,
            active_stroke,
            StrokeKind::Inside,
        );

        let icon_rect = Rect::from_center_size(
            Pos2::new(rect.left() + pad_x + icon_size * 0.5, rect.center().y),
            Vec2::splat(icon_size),
        );
        paint_icon(
            painter,
            icon_rect,
            if hovered { Color32::WHITE } else { icon_color },
        );

        let text_pos = Pos2::new(
            rect.left() + pad_x + icon_size + gap,
            rect.center().y - galley.size().y * 0.5,
        );
        painter.galley(text_pos, galley, text_color);
    }

    resp.on_hover_text(tooltip)
}

fn draw_quick_search_pill(ui: &mut egui::Ui, compact: bool, open: bool) -> egui::Response {
    let desired_w = if compact { 76.0 } else { 148.0 };
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(desired_w, 22.0), Sense::click());

    if ui.is_rect_visible(rect) {
        let hovered = resp.hovered();
        let painter = ui.painter();
        let fill = if open {
            theme::BG_ELEVATED
        } else if hovered {
            theme::BG_HOVER
        } else {
            theme::BG_VOID
        };
        let border = if open {
            theme::ACCENT_BLUE
        } else if hovered {
            theme::BORDER_STRONG
        } else {
            theme::BORDER_SUBTLE
        };

        painter.rect(
            rect,
            CornerRadius::same(theme::CHIP_RADIUS_U8),
            fill,
            Stroke::new(1.0, border),
            StrokeKind::Inside,
        );

        let icon_rect = Rect::from_center_size(
            Pos2::new(rect.left() + 12.0, rect.center().y),
            Vec2::splat(11.0),
        );
        paint_search(
            painter,
            icon_rect,
            if hovered || open {
                theme::TEXT_PRIMARY
            } else {
                theme::TEXT_MUTED
            },
        );

        if !compact {
            painter.text(
                Pos2::new(rect.left() + 23.0, rect.center().y),
                Align2::LEFT_CENTER,
                "Search...",
                FontId::proportional(11.0),
                if hovered {
                    theme::TEXT_PRIMARY
                } else {
                    theme::TEXT_MUTED
                },
            );
        }

        painter.text(
            Pos2::new(rect.right() - 7.0, rect.center().y),
            Align2::RIGHT_CENTER,
            "Ctrl+K",
            FontId::monospace(10.0),
            if hovered || open {
                theme::TEXT_PRIMARY
            } else {
                theme::TEXT_SECONDARY
            },
        );
    }

    resp.on_hover_text("Open Command Palette (Ctrl+K / Ctrl+Shift+P)")
}

fn draw_rec_pill(ui: &mut egui::Ui, label: &str) -> (Rect, egui::Response) {
    let font = FontId::proportional(10.5);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font, Color32::WHITE);
    let desired = Vec2::new(galley.size().x + 22.0, 22.0);
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());

    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let fill = if resp.hovered() {
            Color32::from_rgb(116, 40, 40)
        } else {
            Color32::from_rgb(82, 34, 34)
        };
        painter.rect(
            rect,
            CornerRadius::same(theme::CHIP_RADIUS_U8),
            fill,
            Stroke::new(1.0, Color32::from_rgb(156, 62, 62)),
            StrokeKind::Inside,
        );
        painter.circle_filled(
            Pos2::new(rect.left() + 9.0, rect.center().y),
            3.2,
            theme::DANGER_RED,
        );
        painter.galley(
            Pos2::new(rect.left() + 17.0, rect.center().y - galley.size().y * 0.5),
            galley,
            Color32::WHITE,
        );
    }

    (rect, resp)
}

fn draw_play_gamemode_toggle(state: &mut StudioState, ui: &mut egui::Ui) {
    let effective = state.effective_play_gamemode();
    let is_creative = effective == PlayGamemode::Creative;
    let gm_label = if is_creative {
        "GM: Creative"
    } else if effective == PlayGamemode::CustomLocked {
        "GM: Locked"
    } else {
        "GM: Adventure"
    };
    let gm_btn = egui::Button::new(
        RichText::new(gm_label)
            .strong()
            .size(11.0)
            .color(if is_creative {
                Color32::from_rgb(236, 206, 138)
            } else {
                theme::TEXT_PRIMARY
            }),
    )
    .fill(if is_creative {
        Color32::from_rgb(58, 50, 34)
    } else {
        theme::BG_SURFACE
    })
    .stroke(Stroke::new(
        1.0,
        if is_creative {
            Color32::from_rgb(122, 96, 48)
        } else {
            theme::ACCENT_BLUE
        },
    ))
    .corner_radius(CornerRadius::same(theme::CHIP_RADIUS_U8));

    if ui
        .add(gm_btn)
        .on_hover_text(
            "Play Mode gamemode override: click to toggle between experience default and Creative mode",
        )
        .clicked()
    {
        let next = if is_creative {
            state.engine_overrides.play_gamemode
        } else {
            PlayGamemode::Creative
        };
        let next_effective = if next == PlayGamemode::VanillaDefault {
            PlayGamemode::Adventure
        } else {
            next
        };
        state.play_gamemode_override = if next == state.engine_overrides.play_gamemode {
            None
        } else {
            Some(next_effective)
        };
        state
            .pending_commands
            .push(StudioCommand::SetPlayGamemodeOverride(next_effective));
    }
}

fn draw_status_hairline(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(1.0, 14.0), Sense::hover());
    if ui.is_rect_visible(rect) {
        let x = rect.center().x;
        ui.painter().line_segment(
            [Pos2::new(x, rect.top()), Pos2::new(x, rect.bottom())],
            Stroke::new(1.0, theme::BG_VOID),
        );
    }
}

fn draw_status_segment(
    ui: &mut egui::Ui,
    label: &str,
    text_color: Color32,
    dot: Option<Color32>,
) -> egui::Response {
    let font = FontId::proportional(11.0);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font, text_color);
    let pad_x = 5.0f32;
    let dot_space = if dot.is_some() { 9.0 } else { 0.0 };
    let desired = Vec2::new(pad_x * 2.0 + dot_space + galley.size().x, 18.0);
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());

    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        if resp.hovered() {
            p.rect_filled(
                rect,
                CornerRadius::same(theme::CHIP_RADIUS_U8),
                theme::BG_HOVER,
            );
        }
        let mut cursor_x = rect.left() + pad_x;
        if let Some(dot_col) = dot {
            p.circle_filled(Pos2::new(cursor_x + 2.25, rect.center().y), 2.25, dot_col);
            cursor_x += 9.0;
        }
        let fg = if resp.hovered() {
            Color32::WHITE
        } else {
            text_color
        };
        p.galley(
            Pos2::new(cursor_x, rect.center().y - galley.size().y * 0.5),
            galley,
            fg,
        );
    }

    resp
}

/// Renders the calm Blender 4.2 Interactive Bottom Status Bar (`24px`, matte graphite with `1px` `BG_VOID` hairlines):
/// - Left: status dot (+ restrained `REC` marker if recording) + truncated `status_message` (or `world_gen_progress`)
/// - Center-Left: `state.selection_summary_label()`
/// - Right: flat clickable `World` | `Sim: Paused / Live` | `Shader` | monospace `Frame X/Y` |
///   flat clickable `Audio` with volume popover | monospace `FPS`.
pub fn draw_status_bar(state: &mut StudioState, ui: &mut egui::Ui) {
    let status_bar_bg = Color32::from_rgb(34, 34, 34); // #222222 matte Blender status surface
    let resp = egui::Panel::bottom("studio_status_bar")
        .exact_size(24.0)
        .frame(
            Frame::new()
                .fill(status_bar_bg)
                .stroke(Stroke::NONE)
                .inner_margin(Margin::symmetric(10, 2)),
        )
        .show(ui, |ui| {
            let full_rect = ui.available_rect_before_wrap();
            let avail_w = full_rect.width().max(320.0);
            let row_h = full_rect.height().max(18.0);

            // Reserve deterministic right budget so left + selection summary never collide with telemetry
            let right_w = if state.telemetry.in_world {
                (avail_w * 0.56).clamp(440.0, 660.0)
            } else {
                (avail_w * 0.46).clamp(360.0, 520.0)
            }
            .min(avail_w - 180.0)
            .max(240.0);
            let left_total_w = (avail_w - right_w - 10.0).max(160.0);
            let status_w = (left_total_w * 0.56).max(90.0);
            let sel_w = (left_total_w - status_w - 8.0).max(60.0);

            let status_rect = Rect::from_min_size(full_rect.min, Vec2::new(status_w, row_h));
            let sel_rect = Rect::from_min_size(
                Pos2::new(status_rect.right() + 8.0, full_rect.top()),
                Vec2::new(sel_w, row_h),
            );
            let right_rect = Rect::from_min_size(
                Pos2::new(full_rect.right() - right_w, full_rect.top()),
                Vec2::new(right_w, row_h),
            );

            let _ = ui.allocate_rect(full_rect, Sense::hover());

            // 1. Left: Status dot + truncated status/world_gen message
            let mut status_ui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(status_rect)
                    .layout(Layout::left_to_right(Align::Center)),
            );
            status_ui.spacing_mut().item_spacing.x = 5.0;
            let recording = state.telemetry.mcpr_recording || state.flash_recording;
            let (dot_r, _) = status_ui.allocate_exact_size(Vec2::splat(7.0), Sense::hover());
            let dot_color = if recording {
                theme::DANGER_RED
            } else if state.world_gen_progress.is_some() {
                theme::AMBER
            } else if state.is_playing_experience() {
                theme::ACCENT_GREEN
            } else {
                theme::TEXT_MUTED
            };
            status_ui
                .painter()
                .circle_filled(dot_r.center(), 2.5, dot_color);

            if recording {
                status_ui.label(
                    RichText::new("REC")
                        .monospace()
                        .strong()
                        .size(10.5)
                        .color(Color32::from_rgb(232, 118, 118)),
                );
                draw_status_hairline(&mut status_ui);
            }

            let msg = state
                .world_gen_progress
                .as_deref()
                .unwrap_or(&state.status_message)
                .to_string();
            let msg_color = if state.world_gen_progress.is_some() {
                Color32::from_rgb(228, 194, 118)
            } else {
                theme::TEXT_SECONDARY
            };
            status_ui
                .add(
                    egui::Label::new(RichText::new(&msg).size(11.0).color(msg_color)).truncate(),
                )
                .on_hover_text(&msg);

            // 2. Center-Left: Selection / active tool summary
            let mut sel_ui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(sel_rect)
                    .layout(Layout::left_to_right(Align::Center)),
            );
            sel_ui.spacing_mut().item_spacing.x = 6.0;
            draw_status_hairline(&mut sel_ui);
            let sel_label = state.selection_summary_label();
            sel_ui
                .add(
                    egui::Label::new(
                        RichText::new(&sel_label)
                            .size(11.0)
                            .color(theme::TEXT_PRIMARY),
                    )
                    .truncate(),
                )
                .on_hover_text(&sel_label);

            // 3. Right: FPS | Audio | Frame | Shader | Sim | World (added right-to-left)
            let mut right_ui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(right_rect)
                    .layout(Layout::right_to_left(Align::Center)),
            );
            right_ui.spacing_mut().item_spacing.x = 5.0;

            // FPS (monospace)
            right_ui.label(
                RichText::new(format!("{:.0} FPS", state.last_fps))
                    .monospace()
                    .size(11.0)
                    .color(theme::TEXT_MUTED),
            );
            draw_status_hairline(&mut right_ui);

            // Audio flat segment (click mute + hover/secondary volume popover opening ABOVE status bar)
            draw_status_audio_control(state, &mut right_ui);
            draw_status_hairline(&mut right_ui);

            // Frame X/Y (monospace)
            let frame_text = format!(
                "Frame {}/{}",
                state.sequence.current_frame(),
                state.sequence.total_frames()
            );
            right_ui
                .label(
                    RichText::new(frame_text)
                        .monospace()
                        .size(11.0)
                        .color(theme::TEXT_SECONDARY),
                )
                .on_hover_text(format!(
                    "Playhead: {:.2}s / {:.2}s @ {:.0} FPS",
                    state.sequence.current_time, state.sequence.duration, state.sequence.fps
                ));
            draw_status_hairline(&mut right_ui);

            // Clickable Shader label -> focus Lighting & FX
            let shader_short = truncate_chars(&state.active_shader_label, 18);
            let shader_resp = draw_status_segment(
                &mut right_ui,
                &format!("Shader: {shader_short}"),
                theme::TEXT_SECONDARY,
                None,
            )
            .on_hover_text(format!(
                "Active Shader: {}\nClick to open Lighting & FX panel",
                state.active_shader_label
            ));
            if shader_resp.clicked() {
                ensure_tab_open_and_focused(state, StudioTab::CinematicsFx);
            }
            draw_status_hairline(&mut right_ui);

            // Clickable Sim: Paused | Live flat toggle
            draw_status_sim_toggle(state, &mut right_ui);

            // Clickable World: <name> (<N> entities) -> open_world_hub(1)
            if state.telemetry.in_world {
                draw_status_hairline(&mut right_ui);
                let world_full = active_world_display_name(state);
                let world_short = truncate_chars(&world_full, 18);
                let ent_count = state.telemetry.entities.len();
                let world_resp = draw_status_segment(
                    &mut right_ui,
                    &format!("World: {world_short} ({ent_count} entities)"),
                    theme::TEXT_PRIMARY,
                    Some(theme::ACCENT_BLUE),
                )
                .on_hover_text(format!(
                    "Active Horizon World: {world_full} ({ent_count} live entities)\nClick to open My Worlds (Ctrl+O)"
                ));
                if world_resp.clicked() {
                    state.open_world_hub(1);
                }
            }
        });

    let rect = resp.response.rect;
    ui.painter().hline(
        rect.x_range(),
        rect.top() + 0.5,
        Stroke::new(1.0, theme::BG_VOID),
    );
}

fn draw_status_sim_toggle(state: &mut StudioState, ui: &mut egui::Ui) {
    if state.is_playing_experience() {
        draw_status_segment(ui, "Sim: Playing", theme::TEXT_PRIMARY, Some(theme::ACCENT_GREEN))
            .on_hover_text("Play in Editor active — Horizon world simulation running at 20 TPS");
        return;
    }

    let paused = state.editor_world_paused;
    let (label, fg, dot) = if paused {
        (
            "Sim: Paused",
            Color32::from_rgb(228, 194, 118),
            theme::AMBER,
        )
    } else {
        ("Sim: Live", theme::TEXT_PRIMARY, theme::ACCENT_BLUE)
    };

    if draw_status_segment(ui, label, fg, Some(dot))
        .on_hover_text(
            "Click to toggle Editor world simulation ticks (Paused keeps blocks/mobs steady while editing)",
        )
        .clicked()
    {
        state.set_editor_paused(!paused);
    }
}

fn draw_status_audio_control(state: &mut StudioState, ui: &mut egui::Ui) {
    let muted = state.audio_muted || state.audio_volume <= 0.001;
    let label = if state.audio_muted {
        "Audio: Muted".to_string()
    } else {
        format!("Audio: {:.0}%", (state.audio_volume * 100.0).round())
    };

    let (fg, dot) = if muted {
        (Color32::from_rgb(228, 194, 118), theme::AMBER)
    } else {
        (theme::TEXT_SECONDARY, theme::TEXT_MUTED)
    };

    let btn_resp = draw_status_segment(ui, &label, fg, Some(dot)).on_hover_text(format!(
        "Master Audio — Studio + Minecraft Game ({:.0}%)\nClick to mute/unmute all audio; hover or right-click to adjust Game Music, Blocks/Mods & SFX",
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
    let popup_id = egui::Id::unique("studio_status_audio_popup");
    let hover_open_id = egui::Id::unique("studio_status_audio_hover_open");
    let prev_hover_open = ctx.data(|d| d.get_temp::<bool>(hover_open_id).unwrap_or(false));
    let pointer_pos = ctx.input(|i| i.pointer.hover_pos());
    // Bridge upward toward the popover so moving the pointer up keeps it open smoothly
    let btn_bridge_rect = Rect::from_min_max(
        Pos2::new(btn_rect.left() - 6.0, btn_rect.top() - 14.0),
        Pos2::new(btn_rect.right() + 6.0, btn_rect.bottom() + 4.0),
    );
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
    let pop_w = 266.0f32;
    let pop_h = 248.0f32;
    let pop_x = (btn_rect.right() - pop_w).clamp(
        screen.left() + 8.0,
        (screen.right() - pop_w - 8.0).max(screen.left() + 8.0),
    );
    let pop_y = (btn_rect.top() - pop_h - 4.0)
        .clamp(screen.top() + 8.0, (screen.bottom() - pop_h - 8.0).max(screen.top() + 8.0));

    let mut next_muted = state.audio_muted;
    let mut vol_pct = (state.audio_volume * 100.0).round();
    let mut music_pct = (state.game_audio_music * 100.0).round();
    let mut blocks_pct = (state.game_audio_blocks * 100.0).round();
    let mut ambient_pct = (state.game_audio_ambient * 100.0).round();
    let mut entities_pct = (state.game_audio_entities * 100.0).round();
    let mut master_changed = false;
    let mut game_changed = false;

    let area_resp = egui::Area::new(popup_id)
        .order(egui::Order::Foreground)
        .fixed_pos(Pos2::new(pop_x, pop_y))
        .interactable(true)
        .show(ctx, |ui| {
            Frame::new()
                .fill(theme::BG_ELEVATED)
                .stroke(Stroke::new(1.0, theme::BORDER_STRONG))
                .corner_radius(CornerRadius::same(theme::CORNER_RADIUS_U8))
                .inner_margin(Margin::same(9))
                .show(ui, |ui| {
                    ui.set_width(pop_w - 18.0);
                    ui.spacing_mut().item_spacing.y = 5.0;

                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Audio Mixer (Studio + Game)")
                                .strong()
                                .size(11.5)
                                .color(theme::TEXT_PRIMARY),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let mute_txt = if next_muted { "Unmute" } else { "Mute All" };
                            if ui.small_button(mute_txt).clicked() {
                                next_muted = !next_muted;
                                master_changed = true;
                            }
                        });
                    });

                    if ui
                        .add(
                            egui::Slider::new(&mut vol_pct, 0.0..=100.0)
                                .step_by(1.0)
                                .suffix("%")
                                .text("Master"),
                        )
                        .changed()
                    {
                        if vol_pct > 0.0 && next_muted {
                            next_muted = false;
                        }
                        master_changed = true;
                    }

                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        for pct in [0.0f32, 25.0, 50.0, 75.0, 100.0] {
                            if ui.small_button(format!("{pct:.0}%")).clicked() {
                                vol_pct = pct;
                                next_muted = pct <= 0.0;
                                master_changed = true;
                            }
                        }
                    });

                    ui.separator();

                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Minecraft Game Sound")
                                .strong()
                                .size(11.0)
                                .color(theme::TEXT_SECONDARY),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let music_off = music_pct <= 0.5;
                            let btn_lbl = if music_off {
                                "Music: OFF"
                            } else {
                                "Mute Music"
                            };
                            if ui.small_button(btn_lbl).clicked() {
                                music_pct = if music_off { 60.0 } else { 0.0 };
                                game_changed = true;
                            }
                        });
                    });

                    if ui
                        .add(
                            egui::Slider::new(&mut music_pct, 0.0..=100.0)
                                .step_by(1.0)
                                .suffix("%")
                                .text("Music"),
                        )
                        .changed()
                    {
                        game_changed = true;
                    }
                    if ui
                        .add(
                            egui::Slider::new(&mut blocks_pct, 0.0..=100.0)
                                .step_by(1.0)
                                .suffix("%")
                                .text("Blocks/Mods"),
                        )
                        .changed()
                    {
                        game_changed = true;
                    }
                    if ui
                        .add(
                            egui::Slider::new(&mut ambient_pct, 0.0..=100.0)
                                .step_by(1.0)
                                .suffix("%")
                                .text("Ambient"),
                        )
                        .changed()
                    {
                        game_changed = true;
                    }
                    if ui
                        .add(
                            egui::Slider::new(&mut entities_pct, 0.0..=100.0)
                                .step_by(1.0)
                                .suffix("%")
                                .text("Entities"),
                        )
                        .changed()
                    {
                        game_changed = true;
                    }
                });
        });

    if master_changed {
        state.set_audio_config(next_muted, vol_pct / 100.0);
    }
    if game_changed {
        state.set_game_audio_categories(
            music_pct / 100.0,
            blocks_pct / 100.0,
            ambient_pct / 100.0,
            entities_pct / 100.0,
        );
    }

    let pop_rect = area_resp.response.rect.expand2(Vec2::new(6.0, 10.0));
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

fn truncate_chars(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        text.to_string()
    } else {
        let mut out: String = text.chars().take(max_chars.saturating_sub(3)).collect();
        out.push_str("...");
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run_chrome_at(state: &mut StudioState, width: f32, height: f32) {
        let ctx = egui::Context::default();
        theme::apply_theme(&ctx);
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(width, height))),
            ..Default::default()
        };
        let mut out = ctx.run_ui(raw, |ui| {
            draw_top_bar(state, ui);
            draw_status_bar(state, ui);
        });
        out.textures_delta.clear();
    }

    #[test]
    fn headless_two_row_top_chrome_and_status_bar_render_at_1280_and_1600() {
        let mut state = StudioState::default();
        state.telemetry.in_world = true;
        state.telemetry.world_name = "Emerald Vale RPG".into();
        state.status_message = "Ready — MC Rust Studio (Horizon-Native)".into();

        // Editor mode at 1280x760 and 1600x920
        for (w, h) in [(1280.0, 760.0), (1600.0, 920.0)] {
            for ws in Workspace::ALL {
                state.set_workspace(ws);
                run_chrome_at(&mut state, w, h);
            }
        }

        // Active recording + export progress
        state.telemetry.mcpr_recording = true;
        state.export_progress = Some((12, 120));
        run_chrome_at(&mut state, 1280.0, 760.0);

        // Play in Editor mode + audio popup open
        state.enter_play_mode();
        state.audio_popup_open = true;
        run_chrome_at(&mut state, 1280.0, 760.0);
        run_chrome_at(&mut state, 1600.0, 920.0);
    }

    #[test]
    fn ensure_tab_open_and_focused_opens_absent_and_preserves_active_tab() {
        let mut state = StudioState::default();
        assert!(state.dock_state.find_tab(&StudioTab::CinematicsFx).is_none());

        ensure_tab_open_and_focused(&mut state, StudioTab::CinematicsFx);
        assert!(state.dock_state.find_tab(&StudioTab::CinematicsFx).is_some());

        // Calling a second time must keep it open (unlike toggle_or_focus_tab)
        ensure_tab_open_and_focused(&mut state, StudioTab::CinematicsFx);
        assert!(state.dock_state.find_tab(&StudioTab::CinematicsFx).is_some());
    }

    #[test]
    fn showcases_menu_includes_minecraft_dungeons_isometric_arpg() {
        assert!(StudioShowcaseKind::ALL.contains(&StudioShowcaseKind::MinecraftDungeons));
        assert!(StudioShowcaseKind::ALL.contains(&StudioShowcaseKind::CaveFallShort));
        assert_eq!(
            showcase_menu_label(StudioShowcaseKind::MinecraftDungeons),
            "Minecraft Dungeons (Isometric ARPG)"
        );
        assert_eq!(
            showcase_menu_label(StudioShowcaseKind::CaveFallShort),
            "The Sign in the Dark (Animation)"
        );
    }
}
