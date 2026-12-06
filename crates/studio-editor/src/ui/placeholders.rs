//! Integrated Horizon-native workspace panels backed by `studio-world`, `studio-logic`,
//! `studio-cinematics`, and `studio-gameplay`:
//! - `draw_scene_manager`: real Horizon World-as-Project panel (`studio_world::world_projects_panel`)
//! - `draw_node_graph`: visual logic node graph (`studio_logic::node_editor`) + validation strip
//! - `draw_game_rules`: `studio_gameplay::engine_overrides_panel` + `rules_panel` + live Apply button
//! - `draw_behaviors`: `studio_gameplay::behaviors_panel`
//! - `draw_live_variables`: live Horizon telemetry, `/command` console, Logic & Rhai variables, Event Log

use super::theme;
use super::{StudioCommand, StudioRuntimeMode, StudioShowcaseKind, StudioState};
use egui::{Color32, RichText};
use studio_cinematics::cinematics_panel;
use studio_gameplay::{
    behaviors_panel, engine_overrides_panel, rules_panel, ui_menu_editor_panel,
};
use studio_logic::{DiagnosticSeverity, node_editor, story_script_panel};
use studio_world::{ShowcasePreset, WorldProjectAction, world_projects_panel};

pub fn draw_scene_manager(state: &mut StudioState, ui: &mut egui::Ui) {
    let mut action: Option<WorldProjectAction> = None;

    egui::ScrollArea::vertical()
        .id_salt("world_projects_manager_scroll")
        .show(ui, |ui| {
            action = world_projects_panel(ui, &mut state.world_projects, &mut state.new_world_draft);

            if let Some(progress) = &state.world_gen_progress {
                ui.add_space(6.0);
                theme::card_frame().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.colored_label(theme::ACCENT_GREEN_BRIGHT, progress);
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
                    ShowcasePreset::MinecraftSurfer => StudioShowcaseKind::MinecraftSurfer,
                    ShowcasePreset::DoomcraftFps => StudioShowcaseKind::DoomcraftFps,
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
        state.logic_diagnostics = state.logic_graph.validate();
        state.sync_extensions_to_sequence();
        if !state.is_playing_experience() {
            state.logic_runtime.reload_graph(&state.logic_graph);
        }
    }

    if show_strip {
        egui::Frame::new()
            .fill(theme::BG_VOID)
            .stroke(egui::Stroke::new(1.0, theme::BORDER_SUBTLE))
            .inner_margin(egui::Margin::symmetric(8, 4))
            .show(ui, |ui| {
                ui.set_min_height(strip_h - 8.0);
                ui.set_max_height(strip_h - 8.0);
                ui.horizontal(|ui| {
                    ui.strong(
                        RichText::new(format!(
                            "Validation Diagnostics ({})",
                            state.logic_diagnostics.len()
                        ))
                        .size(11.5)
                        .color(theme::AMBER),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("Hide").clicked() {
                            state.show_diagnostics_strip = false;
                        }
                    });
                });
                let mut select_node = None;
                egui::ScrollArea::vertical()
                    .id_salt("logic_diag_strip_scroll")
                    .max_height(60.0)
                    .show(ui, |ui| {
                        for d in &state.logic_diagnostics {
                            let (tag, col) = match d.severity {
                                DiagnosticSeverity::Error => ("[ERR]", theme::DANGER_RED),
                                DiagnosticSeverity::Warning => ("[WARN]", theme::AMBER),
                            };
                            let text = RichText::new(format!("{tag} {}", d.message))
                                .small()
                                .color(col);
                            if let Some(nid) = d.node {
                                if ui.selectable_label(false, text).clicked() {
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

            ui.add_space(8.0);

            // 2. Apply GameRules straight to Horizon's live Minecraft 26.3 server
            let apply_btn = egui::Button::new(
                RichText::new("Apply Rules to Live World")
                    .strong()
                    .color(Color32::from_rgb(15, 24, 14)),
            )
            .fill(theme::ACCENT_GREEN)
            .stroke(egui::Stroke::new(1.0, theme::ACCENT_GREEN_BRIGHT));
            if ui
                .add_sized([ui.available_width(), 28.0], apply_btn)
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

            // 3. Schema-driven GameRules sliders & Survival/Creative/Adventure presets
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
    cinematics_panel(ui, &mut state.cinematics, &actor_names);
    if state.cinematics != prev {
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
    if ui_menu_editor_panel(
        ui,
        &mut state.ui_config,
        &mut state.npc_world,
        &mut state.show_main_menu,
    ) {
        state.sync_extensions_to_sequence();
    }
}

pub fn draw_live_variables(state: &mut StudioState, ui: &mut egui::Ui) {
    ui.heading("Live Horizon Telemetry");
    ui.separator();

    egui::ScrollArea::vertical()
        .id_salt("live_vars_scroll")
        .show(ui, |ui| {
            // 1. Real Horizon Telemetry Card
            theme::card_frame().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.strong("Horizon Engine Telemetry");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let (badge, col) = match state.runtime_mode {
                            StudioRuntimeMode::PlayInHorizon => ("PLAYING", theme::ACCENT_GREEN_BRIGHT),
                            StudioRuntimeMode::Editor if state.editor_world_paused => {
                                ("EDITOR (PAUSED)", theme::AMBER)
                            }
                            StudioRuntimeMode::Editor => ("EDITOR (LIVE)", theme::CYAN),
                        };
                        ui.label(RichText::new(badge).small().strong().color(col));
                    });
                });
                ui.add_space(4.0);
                let tel = &state.telemetry;
                if tel.in_world {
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
                        "angles  = yaw {:.1}°  pitch {:.1}°",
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
                } else {
                    ui.small(
                        RichText::new(
                            "No Horizon world currently loaded — create or open a World Project in Build.",
                        )
                        .color(theme::TEXT_MUTED),
                    );
                }
            });

            ui.add_space(8.0);

            // 2. Quick Real Minecraft 26.3 `/command` Console
            theme::card_frame().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.strong("Minecraft 26.3 Console");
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
                    if ui.button("Run").clicked() {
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

            ui.add_space(8.0);

            // 3. Logic Graph Variables
            theme::card_frame().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.strong("Logic Graph Variables");
                ui.add_space(4.0);
                if state.logic_runtime.vars.is_empty() {
                    ui.small(RichText::new("(no graph variables)").color(theme::TEXT_MUTED));
                } else {
                    for (k, v) in &state.logic_runtime.vars {
                        ui.monospace(format!("{k} = {}", v.as_text()));
                    }
                }
                let active_count = state.logic_runtime.active_nodes().len();
                if active_count > 0 {
                    ui.small(
                        RichText::new(format!("Active / recent nodes: {active_count}"))
                            .color(theme::ACCENT_GREEN_BRIGHT),
                    );
                }
            });

            ui.add_space(8.0);

            // 4. Rhai Script Variables
            theme::card_frame().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.strong("Runtime Variables (Rhai)");
                ui.add_space(4.0);
                let vars = state.scripts.vars_snapshot();
                if vars.is_empty() {
                    ui.small(RichText::new("(no Rhai variables set)").color(theme::TEXT_MUTED));
                } else {
                    for (k, v) in vars {
                        ui.monospace(format!("{k} = \"{v}\""));
                    }
                }
            });

            ui.add_space(8.0);

            // 5. Recent Event Log
            theme::card_frame().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.strong("Recent Event Log");
                ui.add_space(4.0);
                if state.event_log.is_empty() && state.scripts.console_log.is_empty() {
                    ui.small(RichText::new("(no events logged yet)").color(theme::TEXT_MUTED));
                } else {
                    for line in state.event_log.iter().rev().take(12) {
                        ui.label(
                            RichText::new(line)
                                .monospace()
                                .size(10.5)
                                .color(Color32::from_rgb(206, 218, 232)),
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
            });
        });
}
