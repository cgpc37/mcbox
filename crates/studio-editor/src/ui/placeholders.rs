//! Phase B integrated workspace panels backed by `studio-world`, `studio-logic`,
//! and `studio-gameplay`:
//! - `draw_scene_manager` (`studio_world::scenes_panel` + `.mca` world loader)
//! - `draw_node_graph` (`studio_logic::node_editor` + validation diagnostics strip)
//! - `draw_game_rules` (`studio_gameplay::rules_panel`)
//! - `draw_behaviors` (`studio_gameplay::behaviors_panel`)
//! - `draw_live_variables` (Play telemetry, `PlayerStats`, Logic & Rhai vars, Event Log)

use super::theme;
use super::{StudioCommand, StudioState};
use egui::{Color32, RichText};
use std::path::PathBuf;
use studio_gameplay::{behaviors_panel, rules_panel};
use studio_logic::{DiagnosticSeverity, node_editor};
use studio_world::{SceneAction, SceneDescriptor, SceneKind, scenes_panel};

pub fn draw_scene_manager(state: &mut StudioState, ui: &mut egui::Ui) {
    let mut action: Option<SceneAction> = None;

    egui::ScrollArea::vertical()
        .id_salt("scene_manager_scroll")
        .show(ui, |ui| {
            action = scenes_panel(ui, &mut state.scene_manager, &mut state.scenes_panel_state);

            if let Some(progress) = &state.world_gen_progress {
                ui.add_space(6.0);
                theme::card_frame().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.colored_label(theme::ACCENT_GREEN_BRIGHT, progress);
                });
            }

            ui.add_space(8.0);
            theme::card_frame().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.strong("Load .mca World Save");
                ui.add_space(4.0);
                ui.add(
                    egui::TextEdit::singleline(&mut state.world_save_input)
                        .desired_width(f32::INFINITY)
                        .hint_text("Path to saves/<world>"),
                );
                ui.add_space(4.0);
                if ui.button("Load World Save").clicked() {
                    let p = PathBuf::from(state.world_save_input.trim());
                    if !p.as_os_str().is_empty() {
                        let name = p
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_else(|| "MCA Save".to_string());
                        let idx = state
                            .scene_manager
                            .add_scene(SceneDescriptor::new(name, SceneKind::McaSave(p.clone())));
                        state.scene_manager.select(idx);
                        state.sync_extensions_to_sequence();
                        state.pending_commands.push(StudioCommand::LoadWorldSave(p));
                    }
                }
            });

            ui.add_space(6.0);
            ui.small(
                RichText::new(format!(
                    "Persisted voxel edits: {} blocks",
                    state.sequence.world_edits.len()
                ))
                .color(theme::TEXT_MUTED),
            );
        });

    if let Some(act) = action {
        match act {
            SceneAction::Switch(idx) => {
                if state.scene_manager.select(idx) {
                    state.sync_extensions_to_sequence();
                    state.pending_commands.push(StudioCommand::SwitchScene(idx));
                }
            }
            SceneAction::Generate(params) => {
                let name = format!("{} #{}", params.preset.label(), params.seed % 10_000);
                let idx = state.scene_manager.add_scene(SceneDescriptor::new(
                    name,
                    SceneKind::Procedural(params.clone()),
                ));
                state.scene_manager.select(idx);
                state.sync_extensions_to_sequence();
                state
                    .pending_commands
                    .push(StudioCommand::GenerateWorld(params));
            }
            SceneAction::AddFlat => {
                let idx = state
                    .scene_manager
                    .add_scene(SceneDescriptor::new("Flat Canvas", SceneKind::FlatCanvas));
                state.scene_manager.select(idx);
                state.sync_extensions_to_sequence();
                state.pending_commands.push(StudioCommand::SwitchScene(idx));
            }
            SceneAction::AddCourtyard => {
                let idx = state.scene_manager.add_scene(SceneDescriptor::new(
                    "Studio Courtyard",
                    SceneKind::CourtyardStudio,
                ));
                state.scene_manager.select(idx);
                state.sync_extensions_to_sequence();
                state.pending_commands.push(StudioCommand::SwitchScene(idx));
            }
            SceneAction::Delete(idx) => {
                let prev_active = state.scene_manager.active;
                if state.scene_manager.remove(idx).is_some() {
                    state.sync_extensions_to_sequence();
                    if idx == prev_active && !state.scene_manager.scenes.is_empty() {
                        state
                            .pending_commands
                            .push(StudioCommand::SwitchScene(state.scene_manager.active));
                    }
                }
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
        if state.play_session.is_none() {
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
    if rules_panel(ui, &mut state.game_rules) {
        state.sync_extensions_to_sequence();
        // Clamp live vitals if max_health/max_hunger changed
        state.player_stats.health = state.player_stats.health.min(state.game_rules.max_health);
        state.player_stats.hunger = state.player_stats.hunger.min(state.game_rules.max_hunger);
    }
}

pub fn draw_behaviors(state: &mut StudioState, ui: &mut egui::Ui) {
    if behaviors_panel(ui, &mut state.behaviors, &mut state.behaviors_panel_state) {
        state.sync_extensions_to_sequence();
    }
}

pub fn draw_live_variables(state: &StudioState, ui: &mut egui::Ui) {
    ui.heading("Live Variables");
    ui.separator();

    egui::ScrollArea::vertical()
        .id_salt("live_vars_scroll")
        .show(ui, |ui| {
            // 1. Live Playtest telemetry
            theme::card_frame().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.strong("Session Telemetry");
                ui.add_space(4.0);
                if let Some(session) = &state.play_session {
                    let p = session.player_pos();
                    let v = session.player_vel();
                    ui.monospace(format!("pos = ({:.2}, {:.2}, {:.2})", p.x, p.y, p.z));
                    ui.monospace(format!("vel = ({:.2}, {:.2}, {:.2})", v.x, v.y, v.z));
                    ui.monospace(format!(
                        "yaw = {:.1}  pitch = {:.1}",
                        session.yaw_deg, session.pitch_deg
                    ));
                    ui.monospace(format!(
                        "ground = {}  fly = {}  fluid = {:?}",
                        session.controller.on_ground,
                        session.controller.flying,
                        session.controller.in_fluid
                    ));
                    ui.monospace(format!(
                        "cam = {}  rec = {} ({:.1}s)",
                        if session.third_person { "3rd" } else { "1st" },
                        session.recording,
                        session.record_time
                    ));
                } else {
                    ui.small(
                        RichText::new("Idle — press Play (F5) to stream live player state.")
                            .color(theme::TEXT_MUTED),
                    );
                }
            });

            ui.add_space(8.0);

            // 2. Player Stats & Inventory summary
            theme::card_frame().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.strong("Player Stats");
                ui.add_space(4.0);
                let s = &state.player_stats;
                let r = &state.game_rules;
                ui.monospace(format!("HP:     {:.1} / {:.1}", s.health, r.max_health));
                ui.monospace(format!(
                    "Hunger: {:.1} / {:.1} (sat {:.1})",
                    s.hunger, r.max_hunger, s.saturation
                ));
                ui.monospace(format!("Air:    {:.1} / 10.0", s.air));
                let held = state
                    .inventory
                    .selected_item()
                    .map(|st| format!("{} x{}", st.display_name(), st.count))
                    .unwrap_or_else(|| "(empty)".to_string());
                ui.monospace(format!("Held:   {held}"));
                if !s.custom.is_empty() {
                    for (k, val) in &s.custom {
                        ui.monospace(format!("{k} = {val:.2}"));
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

            // 5. Recent Gameplay & Logic Event Log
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
