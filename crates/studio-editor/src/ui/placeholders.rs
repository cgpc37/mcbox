//! Integrated Horizon-native workspace panels backed by `studio-world`, `studio-logic`,
//! `studio-cinematics`, and `studio-gameplay`:
//! - `draw_scene_manager`: real Horizon World-as-Project panel (`studio_world::world_projects_panel`)
//! - `draw_node_graph`: visual logic node graph (`studio_logic::node_editor`) + validation strip
//! - `draw_game_rules`: `studio_gameplay::engine_overrides_panel` + `rules_panel` + live Apply button
//! - `draw_behaviors`: `studio_gameplay::behaviors_panel`
//! - `draw_live_variables`: live Horizon telemetry, `/command` console, Logic & Rhai variables, Event Log

use super::theme;
use super::{StudioCommand, StudioRuntimeMode, StudioShowcaseKind, StudioState};
use crate::runtime_bridge;
use egui::{Color32, RichText};
use studio_cinematics::{CinematicsPanelAction, cinematics_panel_with_actions};
use studio_gameplay::{
    CameraOverrideMode, GameDataAction, RpgCommand, RpgSession, SIDESCROLLER_EXTENSION_KEY,
    SpawnerDef, behaviors_panel, draw_physics_panel, draw_sidescroller_config_panel,
    draw_text_style_editor, engine_overrides_panel, game_data_panel, rules_panel,
    ui_menu_editor_panel,
};
use studio_logic::{
    DiagnosticSeverity, draw_dialogue_tree_editor, node_editor, story_script_panel,
};
use studio_world::{
    Portal, RegionsPanelAction, SceneDef, ShowcasePreset, SpawnPoint, WorldProjectAction,
    regions_panel, world_projects_panel,
};

const ACCENT_BLUE_BORDER: Color32 = Color32::from_rgb(106, 148, 212);
const SOFT_BLUE_TEXT: Color32 = Color32::from_rgb(142, 180, 232);

pub fn draw_scene_manager(state: &mut StudioState, ui: &mut egui::Ui) {
    let mut action: Option<WorldProjectAction> = None;

    // Prominent Blender 4.2 steel-blue Project & Showcase Hub CTA above world_projects_panel
    let hub_btn = egui::Button::new(
        RichText::new("Open Project & Showcase Hub (Ctrl+O)...")
            .size(11.5)
            .strong()
            .color(Color32::WHITE),
    )
    .fill(theme::ACCENT_BLUE)
    .stroke(egui::Stroke::new(1.0, ACCENT_BLUE_BORDER))
    .corner_radius(egui::CornerRadius::same(theme::CORNER_RADIUS_U8));
    if ui
        .add_sized([ui.available_width(), 26.0], hub_btn)
        .on_hover_text("Browse flagship showcases, open existing worlds, or create/import a new Horizon world")
        .clicked()
    {
        state.open_world_hub(0);
    }
    ui.add_space(6.0);

    egui::ScrollArea::vertical()
        .id_salt("world_projects_manager_scroll")
        .show(ui, |ui| {
            action = world_projects_panel(ui, &mut state.world_projects, &mut state.new_world_draft);

            if let Some(progress) = &state.world_gen_progress {
                ui.add_space(6.0);
                theme::card_frame().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal_wrapped(|ui| {
                        theme::status_pill(ui, "WORKING", theme::PillTone::Info);
                        ui.label(
                            RichText::new(progress)
                                .size(11.5)
                                .color(theme::TEXT_PRIMARY),
                        );
                    });
                });
            }
        });

    if let Some(act) = action {
        match act {
            WorldProjectAction::CreateProject(project) => {
                let name = project.display_name.clone();
                let idx = state.world_projects.add_or_update(project.clone());
                state.world_projects.select(idx);
                state.sync_extensions_to_sequence();
                state
                    .pending_commands
                    .push(StudioCommand::CreateWorldProject(project));
                state.push_event_log(format!("[world] Creating Horizon World Project '{name}'"));
                state.status_message = format!("Creating World Project '{name}'...");
            }
            WorldProjectAction::OpenProject(id) => {
                state.world_projects.select_by_id(&id);
                state.sync_extensions_to_sequence();
                state
                    .pending_commands
                    .push(StudioCommand::OpenWorldProject(id.clone()));
                state.push_event_log(format!("[world] Opening World Project '{id}'"));
                state.status_message = format!("Opening World Project '{id}'...");
            }
            WorldProjectAction::ImportMca(path) => {
                state.push_event_log(format!("[world] Importing .mca save: {}", path.display()));
                state.status_message = format!("Importing {}...", path.display());
                state
                    .pending_commands
                    .push(StudioCommand::ImportMcaWorld(path));
            }
            WorldProjectAction::RefreshProjects => {
                state
                    .pending_commands
                    .push(StudioCommand::RefreshWorldProjects);
                state.status_message = "Refreshing Horizon saves/ world projects...".to_string();
            }
            WorldProjectAction::CloseWorld => {
                state.pending_commands.push(StudioCommand::CloseWorld);
                state.push_event_log("[world] Closing active Horizon world");
                state.status_message = "Closing active world...".to_string();
            }
            WorldProjectAction::LaunchShowcase(preset) => {
                let kind = match preset {
                    ShowcasePreset::AnimationSandbox => StudioShowcaseKind::AnimationSandbox,
                    ShowcasePreset::NarrativeAdventure => StudioShowcaseKind::NarrativeAdventure,
                    ShowcasePreset::SideScroller2D => StudioShowcaseKind::SideScroller2D,
                    ShowcasePreset::MinecraftSurfer => StudioShowcaseKind::MinecraftSurfer,
                    ShowcasePreset::DoomcraftFps => StudioShowcaseKind::DoomcraftFps,
                    ShowcasePreset::RiverfrontFishing => StudioShowcaseKind::RiverfrontFishing,
                    ShowcasePreset::EmeraldValeRpg => StudioShowcaseKind::EmeraldValeRpg,
                };
                state
                    .pending_commands
                    .push(StudioCommand::LaunchShowcase(kind));
                state.push_event_log(format!("[showcase] Launching {}", preset.label()));
                state.status_message = format!("Launching Showcase: {}...", preset.label());
            }
        }
    }
}

pub fn draw_node_graph(state: &mut StudioState, ui: &mut egui::Ui) {
    let show_strip = state.show_diagnostics_strip && !state.logic_diagnostics.is_empty();
    let strip_h = if show_strip { 92.0 } else { 0.0 };

    let canvas_avail = egui::vec2(
        ui.available_width().max(260.0),
        (ui.available_height() - strip_h).max(160.0),
    );
    let highlight = state.logic_runtime.active_nodes();
    // Only snapshot pre-edit JSON when the user is actually interacting with input (avoid per-frame JSON serialization!).
    let has_input = ui.input(|i| {
        i.pointer.any_pressed()
            || i.pointer.any_down()
            || i.pointer.any_released()
            || !i.events.is_empty()
    });
    let pre_graph_json = if has_input {
        serde_json::to_string(&state.logic_graph).ok()
    } else {
        None
    };

    let resp = ui
        .allocate_ui(canvas_avail, |ui| {
            node_editor(
                ui,
                &mut state.logic_graph,
                &mut state.logic_editor_state,
                &highlight,
            )
        })
        .inner;

    if resp.changed {
        if let Some(before_graph) = pre_graph_json {
            let after_graph = serde_json::to_string(&state.logic_graph).unwrap_or_default();
            if before_graph != after_graph {
                // Record a clean undo boundary for node graph edits
                let new_graph = state.logic_graph.clone();
                if let Ok(prev) = serde_json::from_str(&before_graph) {
                    state.logic_graph = prev;
                    runtime_bridge::begin_doc_edit(state, "Edit Node Graph");
                    state.logic_graph = new_graph;
                    runtime_bridge::commit_doc_edit(state);
                }
            }
        }
        state.logic_diagnostics = state.logic_graph.validate();
        state.sync_extensions_to_sequence();
        if !state.is_playing_experience() {
            state.logic_runtime.reload_graph(&state.logic_graph);
        }
    }

    if show_strip {
        egui::Frame::new()
            .fill(theme::BG_SURFACE)
            .stroke(egui::Stroke::new(1.0, theme::BORDER_SUBTLE))
            .corner_radius(egui::CornerRadius::same(theme::CORNER_RADIUS_U8))
            .inner_margin(egui::Margin::symmetric(8, 5))
            .show(ui, |ui| {
                ui.set_min_height(strip_h - 10.0);
                ui.set_max_height(strip_h - 10.0);
                ui.horizontal(|ui| {
                    let has_error = state
                        .logic_diagnostics
                        .iter()
                        .any(|d| matches!(d.severity, DiagnosticSeverity::Error));
                    ui.label(
                        RichText::new("Validation Diagnostics")
                            .strong()
                            .size(11.5)
                            .color(theme::TEXT_PRIMARY),
                    );
                    theme::status_pill(
                        ui,
                        &format!("{}", state.logic_diagnostics.len()),
                        if has_error {
                            theme::PillTone::Danger
                        } else {
                            theme::PillTone::Warn
                        },
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if theme::styled_button(ui, "Hide", theme::ButtonRole::Ghost).clicked() {
                            state.show_diagnostics_strip = false;
                        }
                    });
                });
                let mut select_node = None;
                let selected_id = state.logic_editor_state.primary_selected;
                egui::ScrollArea::vertical()
                    .id_salt("logic_diag_strip_scroll")
                    .max_height(56.0)
                    .show(ui, |ui| {
                        for d in &state.logic_diagnostics {
                            let (tag, col) = match d.severity {
                                DiagnosticSeverity::Error => ("[ERR]", theme::DANGER_RED),
                                DiagnosticSeverity::Warning => ("[WARN]", theme::AMBER),
                            };
                            let text = RichText::new(format!("{tag} {}", d.message))
                                .size(11.0)
                                .color(col);
                            if let Some(nid) = d.node {
                                let is_sel = selected_id == Some(nid);
                                if ui.selectable_label(is_sel, text).clicked() {
                                    select_node = Some(nid);
                                }
                            } else {
                                ui.label(text);
                            }
                        }
                    });
                if let Some(nid) = select_node {
                    state.logic_editor_state.select_only(nid);
                }
            });
    }
}

pub fn draw_game_rules(state: &mut StudioState, ui: &mut egui::Ui) {
    egui::ScrollArea::vertical()
        .id_salt("game_rules_and_overrides_scroll")
        .show(ui, |ui| {
            // 1. Horizon Engine Overrides (1:1 Vanilla default + selective 15-layer HUD / Camera / Sim / FX / Logic)
            theme::card_frame().show(ui, |ui| {
                ui.set_width(ui.available_width());
                if engine_overrides_panel(ui, &mut state.engine_overrides) {
                    state.sync_extensions_to_sequence();
                }
            });

            if state.sidescroller_active
                || state.engine_overrides.camera_mode == CameraOverrideMode::SideScroller2D
            {
                ui.add_space(8.0);
                theme::card_frame().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    if draw_sidescroller_config_panel(ui, &mut state.sidescroller_engine.config) {
                        if let Ok(val) = serde_json::to_value(&state.sidescroller_engine.config) {
                            state
                                .sequence
                                .extensions
                                .insert(SIDESCROLLER_EXTENSION_KEY.to_string(), val);
                        }
                        state.sync_extensions_to_sequence();
                    }
                });
            }

            ui.add_space(8.0);

            // 2. Apply GameRules straight to Horizon's live Minecraft 26.3 server
            let apply_btn = egui::Button::new(
                RichText::new("Apply Rules to Live World")
                    .strong()
                    .size(11.5)
                    .color(Color32::WHITE),
            )
            .fill(theme::ACCENT_BLUE)
            .stroke(egui::Stroke::new(1.0, ACCENT_BLUE_BORDER))
            .corner_radius(egui::CornerRadius::same(theme::CORNER_RADIUS_U8));
            if ui
                .add_sized([ui.available_width(), 26.0], apply_btn)
                .on_hover_text(
                    "Dispatch /gamemode, /difficulty, /gamerule & /attribute commands to Horizon's live server",
                )
                .clicked()
            {
                let cmds = state.game_rules.to_horizon_commands();
                let count = cmds.len();
                state
                    .pending_commands
                    .push(StudioCommand::ApplyGameRules(cmds));
                state.push_event_log(format!(
                    "[rules] Applied {count} Minecraft 26.3 rule commands to live Horizon world"
                ));
                state.status_message = format!("Applied {count} live game rules to Horizon world");
            }

            ui.add_space(8.0);

            // 3. Configurable Ragdoll & Rigid-Body Block Physics Engine (collapsed when disabled)
            let phys_enabled = state.physics_world.config.enabled;
            let phys_badge = if phys_enabled {
                ("ON", theme::PillTone::Info)
            } else {
                ("OFF", theme::PillTone::Neutral)
            };
            theme::collapsible_section(
                ui,
                "game_rules_physics_section",
                "Ragdoll & Rigid-Body Physics",
                Some(phys_badge),
                phys_enabled,
                |ui| {
                    let focus_pos = if state.telemetry.in_world {
                        state.telemetry.player_pos + glam::Vec3::new(0.0, 2.5, 2.5)
                    } else {
                        state.world_spawn + glam::Vec3::new(0.0, 2.5, 0.0)
                    };
                    draw_physics_panel(&mut state.physics_world, focus_pos, ui);
                },
            );

            ui.add_space(8.0);

            // 4. Schema-driven GameRules sliders & Survival/Creative/Adventure presets
            if rules_panel(ui, &mut state.game_rules) {
                state.sync_extensions_to_sequence();
            }
        });
}

pub fn draw_behaviors(state: &mut StudioState, ui: &mut egui::Ui) {
    if behaviors_panel(ui, &mut state.behaviors, &mut state.behaviors_panel_state) {
        state.sync_extensions_to_sequence();
    }
}

pub fn draw_cinematics_fx(state: &mut StudioState, ui: &mut egui::Ui) {
    let actor_names: Vec<String> = state
        .sequence
        .actors
        .iter()
        .map(|a| a.name.clone())
        .collect();
    let prev = state.cinematics.clone();
    let shader_err = state.custom_shader_error.clone();
    let actions = cinematics_panel_with_actions(
        ui,
        &mut state.cinematics,
        &actor_names,
        shader_err.as_deref(),
    );
    if state.cinematics != prev {
        state.engine_overrides.cinematics_fx = true;
        state.sync_extensions_to_sequence();
    }
    for act in actions {
        match act {
            CinematicsPanelAction::StartPostFxTransition { preset, duration_s } => {
                state.engine_overrides.cinematics_fx = true;
                state.cinematics.postfx.enabled = true;
                state
                    .pending_commands
                    .push(StudioCommand::StartPostFxTransition { preset, duration_s });
                state.push_event_log(format!(
                    "[postfx] Smooth transition -> {} ({duration_s:.1}s)",
                    preset.label()
                ));
                state.status_message = format!(
                    "Transitioning PostFX -> {} over {duration_s:.1}s",
                    preset.label()
                );
            }
            CinematicsPanelAction::StartTimeTransition {
                target_ticks,
                duration_s,
            } => {
                state
                    .pending_commands
                    .push(StudioCommand::StartTimeTransition {
                        target_ticks,
                        duration_s,
                    });
                state.push_event_log(format!(
                    "[time] Smooth sky transition -> tick {target_ticks} ({duration_s:.1}s)"
                ));
                state.status_message = format!(
                    "Transitioning day/night cycle -> tick {target_ticks} over {duration_s:.1}s"
                );
            }
            CinematicsPanelAction::ApplyCustomWgsl(snippet) => {
                state.engine_overrides.cinematics_fx = true;
                state.cinematics.postfx.enabled = true;
                state.cinematics.postfx.custom_wgsl_enabled = true;
                state.cinematics.postfx.custom_wgsl_snippet = snippet.clone();
                state
                    .pending_commands
                    .push(StudioCommand::ApplyCustomWgslShader(snippet));
                state.sync_extensions_to_sequence();
                state.status_message = "Compiling & applying live custom WGSL PostFX...".to_string();
            }
            CinematicsPanelAction::ResetCustomWgsl => {
                state.cinematics.postfx.custom_wgsl_enabled = false;
                state.custom_shader_error = None;
                state
                    .pending_commands
                    .push(StudioCommand::ResetCustomWgslShader);
                state.sync_extensions_to_sequence();
                state.status_message = "Reset custom WGSL PostFX shader to default".to_string();
            }
        }
    }
}

pub fn draw_dialogue_tree(state: &mut StudioState, ui: &mut egui::Ui) {
    let mut tree_changed = false;
    let prev_tree = state.dialogue_tree.clone();
    let prev_style = state.ui_config.text_style.clone();

    ui.horizontal(|ui| {
        ui.label(
            RichText::new("Twine Dialogue Tree")
                .strong()
                .size(12.0)
                .color(theme::TEXT_PRIMARY),
        );
        let p_badge = format!("{}", state.dialogue_tree.passages.len());
        theme::status_pill(ui, &p_badge, theme::PillTone::Neutral);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if state.dialogue_tree_runtime.active_passage_id.is_some() {
                if theme::styled_button(ui, "Stop Preview", theme::ButtonRole::Danger).clicked() {
                    state.dialogue_tree_runtime.stop();
                    state.status_message = "Stopped Twine dialogue preview".to_string();
                }
            } else if theme::styled_button(
                ui,
                "Preview Entry Passage",
                theme::ButtonRole::Primary,
            )
            .on_hover_text(
                "Launch the entry passage directly in the 3D Viewport with live typewriter box",
            )
            .clicked()
            {
                state.dialogue_tree_runtime.start(&state.dialogue_tree);
                let acts = state.dialogue_tree_runtime.drain_actions();
                state.execute_narrative_actions(acts);
                state.status_message = format!(
                    "Previewing Twine Dialogue Tree '{}'",
                    state.dialogue_tree.name
                );
            }
        });
    });
    ui.separator();

    let style_open_id = egui::Id::unique("dialogue_tree_text_style_was_open");
    let style_was_open = ui.data_mut(|d| *d.get_temp_mut_or(style_open_id, false));
    let total_h = ui.available_height().max(220.0);
    let style_panel_h = if style_was_open {
        (total_h * 0.34).clamp(130.0, 230.0)
    } else {
        34.0
    };
    let tree_h = (total_h - style_panel_h - 8.0).max(160.0);

    let play_passage = ui
        .allocate_ui(egui::vec2(ui.available_width(), tree_h), |ui| {
            draw_dialogue_tree_editor(&mut state.dialogue_tree, &mut state.dialogue_tree_editor, ui)
        })
        .inner;

    if let Some(pid) = play_passage {
        state
            .dialogue_tree_runtime
            .start_at(&state.dialogue_tree, pid);
        let acts = state.dialogue_tree_runtime.drain_actions();
        state.execute_narrative_actions(acts);
        state.status_message = format!("Previewing Twine passage #{pid} in 3D Viewport");
    }

    ui.add_space(4.0);

    let mut is_open_now = false;
    theme::collapsible_section(
        ui,
        "dialogue_tree_text_appearance",
        "Text Appearance & Typewriter Box Styling",
        None,
        false,
        |ui| {
            is_open_now = true;
            egui::ScrollArea::vertical()
                .id_salt("twine_text_style_scroll")
                .max_height((style_panel_h - 32.0).max(96.0))
                .show(ui, |ui| {
                    draw_text_style_editor(&mut state.ui_config.text_style, ui);
                });
        },
    );
    ui.data_mut(|d| d.insert_temp(style_open_id, is_open_now));

    if state.dialogue_tree != prev_tree || state.ui_config.text_style != prev_style {
        tree_changed = true;
    }
    if tree_changed {
        state.sync_extensions_to_sequence();
    }
}

pub fn draw_story_script(state: &mut StudioState, ui: &mut egui::Ui) {
    let prev_src = state.story_script_source.clone();
    if let Some(new_graph) = story_script_panel(
        ui,
        &mut state.story_script_source,
        &mut state.story_script_status,
    ) {
        let n_nodes = new_graph.nodes.len();
        let n_links = new_graph.links.len();
        state.logic_graph = new_graph;
        state.logic_diagnostics = state.logic_graph.validate();
        state.logic_runtime.reload_graph(&state.logic_graph);
        state.logic_editor_state.request_frame_all();
        if let Some(first) = state.logic_graph.nodes.first() {
            state.logic_editor_state.select_only(first.id);
        }
        state.sync_extensions_to_sequence();
        let msg = format!("Compiled Story Script -> {n_nodes} nodes, {n_links} links");
        state.push_event_log(format!("[story] {msg}"));
        state.status_message = msg;
    } else if state.story_script_source != prev_src {
        state.sync_extensions_to_sequence();
    }
}

pub fn draw_ui_menu_editor(state: &mut StudioState, ui: &mut egui::Ui) {
    let prev_style = state.ui_config.text_style.clone();

    let style_open_id = egui::Id::unique("ui_menu_editor_text_style_was_open");
    let style_was_open = ui.data_mut(|d| *d.get_temp_mut_or(style_open_id, false));
    let total_h = ui.available_height().max(220.0);
    let style_panel_h = if style_was_open {
        (total_h * 0.34).clamp(130.0, 230.0)
    } else {
        32.0
    };
    let main_h = (total_h - style_panel_h - 6.0).max(150.0);

    let changed = ui
        .allocate_ui(egui::vec2(ui.available_width(), main_h), |ui| {
            ui_menu_editor_panel(
                ui,
                &mut state.ui_config,
                &mut state.npc_world,
                &mut state.show_main_menu,
            )
        })
        .inner;

    ui.add_space(4.0);
    let mut is_open_now = false;
    theme::collapsible_section(
        ui,
        "ui_menu_editor_text_appearance",
        "Text Appearance & Typewriter Box Styling",
        None,
        false,
        |ui| {
            is_open_now = true;
            egui::ScrollArea::vertical()
                .id_salt("ui_menu_text_style_scroll")
                .max_height((style_panel_h - 30.0).max(96.0))
                .show(ui, |ui| {
                    draw_text_style_editor(&mut state.ui_config.text_style, ui);
                });
        },
    );
    ui.data_mut(|d| d.insert_temp(style_open_id, is_open_now));

    if changed || state.ui_config.text_style != prev_style {
        state.sync_extensions_to_sequence();
    }
}

pub fn draw_live_variables(state: &mut StudioState, ui: &mut egui::Ui) {
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("Live Telemetry")
                .strong()
                .size(12.0)
                .color(theme::TEXT_PRIMARY),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let (badge, tone) = match state.runtime_mode {
                StudioRuntimeMode::PlayInHorizon => ("PLAYING", theme::PillTone::Success),
                StudioRuntimeMode::Editor if state.editor_world_paused => {
                    ("PAUSED", theme::PillTone::Warn)
                }
                StudioRuntimeMode::Editor => ("LIVE", theme::PillTone::Info),
            };
            theme::status_pill(ui, badge, tone);
        });
    });
    ui.separator();

    let mut open_hub = false;

    egui::ScrollArea::vertical()
        .id_salt("live_vars_scroll")
        .show(ui, |ui| {
            // 1. Real Horizon Telemetry Card
            if state.telemetry.in_world {
                theme::card_frame().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(
                        RichText::new("Horizon Engine Telemetry")
                            .strong()
                            .size(11.5)
                            .color(theme::TEXT_PRIMARY),
                    );
                    ui.add_space(4.0);
                    let tel = &state.telemetry;
                    let wname = if tel.world_name.trim().is_empty() {
                        &tel.world_folder
                    } else {
                        &tel.world_name
                    };
                    ui.monospace(format!("world   = {wname} (saves/{})", tel.world_folder));
                    ui.monospace(format!(
                        "player  = ({:.2}, {:.2}, {:.2})",
                        tel.player_pos.x, tel.player_pos.y, tel.player_pos.z
                    ));
                    ui.monospace(format!(
                        "angles  = yaw {:.1} deg  pitch {:.1} deg",
                        tel.player_yaw, tel.player_pitch
                    ));
                    ui.monospace(format!(
                        "ticks   = {}   entities = {}",
                        tel.world_time_ticks,
                        tel.entities.len()
                    ));
                    ui.monospace(format!(
                        "mcpr    = {}   flash = {} ({:.1}s)",
                        if tel.mcpr_recording { "RECORDING" } else { "idle" },
                        if state.flash_recording { "REC" } else { "idle" },
                        state.flash_clip.duration()
                    ));
                });
            } else if theme::empty_state_card(
                ui,
                "No Horizon World Loaded",
                "Open or create a World Project to inspect live player telemetry, entities, and tick state.",
                Some("Open Project Hub..."),
            ) {
                open_hub = true;
            }

            ui.add_space(6.0);

            // 2. Quick Real Minecraft 26.3 `/command` Console
            theme::card_frame().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    RichText::new("Minecraft 26.3 Console")
                        .strong()
                        .size(11.5)
                        .color(theme::TEXT_PRIMARY),
                );
                ui.add_space(4.0);
                let mut submit = false;
                ui.horizontal(|ui| {
                    let w = (ui.available_width() - 56.0).max(100.0);
                    let resp = ui.add(
                        egui::TextEdit::singleline(&mut state.mc_command_input)
                            .desired_width(w)
                            .hint_text("/time set day, /weather clear, /summon ..."),
                    );
                    if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        submit = true;
                    }
                    if theme::styled_button(ui, "Run", theme::ButtonRole::Primary).clicked() {
                        submit = true;
                    }
                });
                if submit {
                    let cmd = state.mc_command_input.trim().to_string();
                    if !cmd.is_empty() {
                        state
                            .pending_commands
                            .push(StudioCommand::RunMcCommand(cmd.clone()));
                        state.push_event_log(format!("[cmd] {cmd}"));
                        state.status_message = format!("Executed: {cmd}");
                        state.mc_command_input.clear();
                    }
                }
            });

            ui.add_space(6.0);

            // 3. Unified V8 Blackboard & Active RPG Session
            let bb_badge = format!("{}", state.blackboard.vars.len());
            theme::collapsible_section(
                ui,
                "live_vars_blackboard_sec",
                "Unified Blackboard & RPG State",
                Some((&bb_badge, theme::PillTone::Neutral)),
                !state.blackboard.vars.is_empty() || state.rpg_session.is_some(),
                |ui| {
                    if state.blackboard.vars.is_empty() {
                        ui.small(RichText::new("(no blackboard variables)").color(theme::TEXT_MUTED));
                    } else {
                        for (k, v) in &state.blackboard.vars {
                            ui.monospace(format!("{k} = {}", v.as_text()));
                        }
                    }
                    if let Some(sess) = &state.rpg_session {
                        ui.separator();
                        let active_q = sess.quests.tracked_hud_lines(&state.rpg_project.quests).len();
                        ui.small(
                            RichText::new(format!(
                                "RPG Active: {} agents | {} inventory stacks | {} tracked quests",
                                sess.agents.values().filter(|a| a.alive).count(),
                                sess.inventory.slots.len(),
                                active_q
                            ))
                            .color(SOFT_BLUE_TEXT),
                        );
                    }
                    let active_count = state.logic_runtime.active_nodes().len();
                    if active_count > 0 {
                        ui.small(
                            RichText::new(format!("Active / recent nodes: {active_count}"))
                                .color(theme::TEXT_SECONDARY),
                        );
                    }
                },
            );

            ui.add_space(4.0);

            // 4. Rhai Script Variables (collapsed when empty)
            let vars = state.scripts.vars_snapshot();
            let rhai_badge = format!("{}", vars.len());
            theme::collapsible_section(
                ui,
                "live_vars_rhai_sec",
                "Runtime Variables (Rhai)",
                Some((&rhai_badge, theme::PillTone::Neutral)),
                !vars.is_empty(),
                |ui| {
                    if vars.is_empty() {
                        ui.small(RichText::new("(no Rhai variables set)").color(theme::TEXT_MUTED));
                    } else {
                        for (k, v) in &vars {
                            ui.monospace(format!("{k} = \"{v}\""));
                        }
                    }
                },
            );

            ui.add_space(4.0);

            // 5. Recent Event Log
            let log_count = state.event_log.len() + state.scripts.console_log.len();
            let log_badge = format!("{log_count}");
            theme::collapsible_section(
                ui,
                "live_vars_event_log_sec",
                "Recent Event Log",
                Some((&log_badge, theme::PillTone::Neutral)),
                true,
                |ui| {
                    if state.event_log.is_empty() && state.scripts.console_log.is_empty() {
                        ui.small(RichText::new("(no events logged yet)").color(theme::TEXT_MUTED));
                    } else {
                        for line in state.event_log.iter().rev().take(12) {
                            ui.label(
                                RichText::new(line)
                                    .monospace()
                                    .size(10.5)
                                    .color(theme::TEXT_PRIMARY),
                            );
                        }
                        if state.event_log.len() < 8 {
                            for line in state
                                .scripts
                                .console_log
                                .iter()
                                .rev()
                                .take(8 - state.event_log.len())
                            {
                                ui.label(
                                    RichText::new(line)
                                        .monospace()
                                        .size(10.5)
                                        .color(theme::TEXT_MUTED),
                                );
                            }
                        }
                    }
                },
            );
        });

    if open_hub {
        state.open_world_hub(0);
    }
}

/// Renders the V8 Data-Driven RPG Game Data editor panel (Stats, Status FX, Items, Loot,
/// Shops, Quests, Prefabs, Spawners) with live cross-reference validation and universal undo.
pub fn draw_game_data(state: &mut StudioState, ui: &mut egui::Ui) {
    let pre_rpg = state.rpg_project.clone();
    let (action, changed) = game_data_panel(ui, &mut state.rpg_project, &mut state.game_data_panel);

    if changed {
        let updated = state.rpg_project.clone();
        state.rpg_project = pre_rpg;
        runtime_bridge::begin_doc_edit(state, "Edit RPG Game Data");
        state.rpg_project = updated;
        runtime_bridge::commit_doc_edit(state);
        state.sync_extensions_to_sequence();
    }

    if let Some(act) = action {
        let cursor = state
            .last_raycast_world_pos
            .unwrap_or_else(|| state.active_camera().target);
        match act {
            GameDataAction::SpawnPrefabAtCursor(prefab_id) => {
                if state.rpg_session.is_none() {
                    state.rpg_session = Some(RpgSession::new(&state.rpg_project));
                }
                runtime_bridge::apply_rpg_command(
                    state,
                    RpgCommand::SpawnPrefab {
                        prefab: prefab_id.clone(),
                        pos: cursor.to_array(),
                    },
                );
                state.status_message = format!("Spawned RPG prefab '{prefab_id}'");
            }
            GameDataAction::TestQuest(quest_id) => {
                if state.rpg_session.is_none() {
                    state.rpg_session = Some(RpgSession::new(&state.rpg_project));
                }
                runtime_bridge::apply_rpg_command(state, RpgCommand::StartQuest(quest_id.clone()));
                runtime_bridge::drain_signal_bus(state);
                state.status_message = format!("Started test quest '{quest_id}'");
            }
            GameDataAction::PlaceSpawnerAtCursor(prefab_id) => {
                runtime_bridge::begin_doc_edit(state, "Add RPG Spawner");
                let idx = state.rpg_project.spawners.len() + 1;
                state.rpg_project.spawners.push(SpawnerDef {
                    id: format!("spawner_{idx}"),
                    prefab: prefab_id.clone(),
                    pos: cursor.to_array(),
                    count: 2,
                    radius: 4.0,
                });
                runtime_bridge::commit_doc_edit(state);
                state.sync_extensions_to_sequence();
                state.status_message = format!("Placed spawner for '{prefab_id}'");
            }
            GameDataAction::OpenShopPreview(shop_id) => {
                if state.rpg_session.is_none() {
                    state.rpg_session = Some(RpgSession::new(&state.rpg_project));
                }
                state.rpg_active_shop = Some(shop_id.clone());
                state.status_message = format!("Previewing RPG Shop '{shop_id}'");
            }
        }
    }
}

/// Renders the V8 In-Project Scenes / Regions & Portals editor panel (`scenes_v8`).
pub fn draw_regions(state: &mut StudioState, ui: &mut egui::Ui) {
    let player_pos = if state.telemetry.in_world {
        state.telemetry.player_pos.to_array()
    } else {
        state.active_camera().target.to_array()
    };
    let pre_reg = state.scene_registry.clone();
    let action = regions_panel(ui, &mut state.scene_registry, player_pos);

    if state.scene_registry != pre_reg {
        let updated = state.scene_registry.clone();
        state.scene_registry = pre_reg;
        runtime_bridge::begin_doc_edit(state, "Edit Scene Regions");
        state.scene_registry = updated;
        runtime_bridge::commit_doc_edit(state);
        state.sync_extensions_to_sequence();
    }

    if let Some(act) = action {
        match act {
            RegionsPanelAction::AddSceneHere => {
                runtime_bridge::begin_doc_edit(state, "Add Scene Region");
                let n = state.scene_registry.scenes.len() + 1;
                let id = format!("scene_{n}");
                state.scene_registry.scenes.push(SceneDef {
                    id: id.clone(),
                    display_name: format!("Region {n}"),
                    bounds_min: [player_pos[0] - 24.0, 0.0, player_pos[2] - 24.0],
                    bounds_max: [player_pos[0] + 24.0, 256.0, player_pos[2] + 24.0],
                    spawns: vec![SpawnPoint {
                        id: "entry".to_string(),
                        pos: player_pos,
                        yaw: state.telemetry.player_yaw,
                    }],
                    portals: Vec::new(),
                    rules: Default::default(),
                });
                if state.scene_registry.start_scene.is_empty() {
                    state.scene_registry.start_scene = id.clone();
                }
                runtime_bridge::commit_doc_edit(state);
                state.sync_extensions_to_sequence();
                state.status_message = format!("Added scene region '{id}'");
            }
            RegionsPanelAction::AddSpawnHere => {
                runtime_bridge::begin_doc_edit(state, "Add Spawn Point");
                if state.scene_registry.scenes.is_empty() {
                    state.scene_registry.scenes.push(SceneDef {
                        id: "main".to_string(),
                        display_name: "Main Scene".to_string(),
                        ..Default::default()
                    });
                    state.scene_registry.start_scene = "main".to_string();
                }
                if let Some(scene) = state.scene_registry.scenes.first_mut() {
                    let n = scene.spawns.len() + 1;
                    scene.spawns.push(SpawnPoint {
                        id: format!("spawn_{n}"),
                        pos: player_pos,
                        yaw: state.telemetry.player_yaw,
                    });
                }
                runtime_bridge::commit_doc_edit(state);
                state.sync_extensions_to_sequence();
                state.status_message = "Added spawn point at cursor/player".to_string();
            }
            RegionsPanelAction::AddPortalHere => {
                runtime_bridge::begin_doc_edit(state, "Add Scene Portal");
                let target_scene = state
                    .scene_registry
                    .scenes
                    .get(1)
                    .or_else(|| state.scene_registry.scenes.first())
                    .map(|s| s.id.clone())
                    .unwrap_or_else(|| "scene_2".to_string());
                if let Some(scene) = state.scene_registry.scenes.first_mut() {
                    let n = scene.portals.len() + 1;
                    scene.portals.push(Portal {
                        id: format!("portal_{n}"),
                        center: player_pos,
                        size: [3.0, 3.0, 3.0],
                        target_scene,
                        target_spawn: "entry".to_string(),
                        fade_s: 0.45,
                    });
                }
                runtime_bridge::commit_doc_edit(state);
                state.sync_extensions_to_sequence();
                state.status_message = "Added portal volume at current position".to_string();
            }
            RegionsPanelAction::TestLoadScene { scene, spawn } => {
                runtime_bridge::execute_load_scene(state, &scene, &spawn);
            }
        }
    }
}
