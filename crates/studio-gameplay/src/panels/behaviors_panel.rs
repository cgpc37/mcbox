//! Interactive list, quick-builder, and JSON editor panel for declarative [`BehaviorRegistry`] rules.

use crate::behavior::{BehaviorAction, BehaviorDef, BehaviorRegistry, Condition, GameEventKind};
use egui::{Color32, RichText, Ui};
use studio_ui_kit::{
    ButtonRole, DANGER_RED, PillTone, TEXT_MUTED, TEXT_PRIMARY, TEXT_SECONDARY, card_frame,
    collapsible_section, empty_state_card, icon_button, paint_close_x, property_row, status_pill,
    styled_button,
};

/// Persistent UI selection & JSON editor buffer for [`behaviors_panel`].
#[derive(Clone, Debug, Default)]
pub struct BehaviorsPanelState {
    pub selected: Option<usize>,
    pub json_buffer: String,
    pub json_error: Option<String>,
    loaded_idx: Option<usize>,
}

impl BehaviorsPanelState {
    fn sync_from_registry(&mut self, registry: &BehaviorRegistry) {
        if let Some(idx) = self.selected {
            if idx >= registry.behaviors.len() {
                self.selected = registry.behaviors.len().checked_sub(1);
            }
        } else if !registry.behaviors.is_empty() {
            self.selected = Some(0);
        }

        if self.selected != self.loaded_idx {
            self.loaded_idx = self.selected;
            self.json_error = None;
            if let Some(idx) = self.selected
                && let Some(def) = registry.behaviors.get(idx)
            {
                self.json_buffer = serde_json::to_string_pretty(def).unwrap_or_default();
            } else {
                self.json_buffer.clear();
            }
        }
    }
}

fn push_new_behavior(registry: &mut BehaviorRegistry, state: &mut BehaviorsPanelState) {
    let next_n = registry.behaviors.len() + 1;
    registry.add(BehaviorDef {
        id: format!("custom_behavior_{next_n}"),
        description: "Describe when this rule triggers.".to_string(),
        trigger: GameEventKind::BlockPlaced,
        conditions: Vec::new(),
        actions: vec![BehaviorAction::ShowMessage {
            text: "Behavior triggered!".to_string(),
            seconds: 2.5,
        }],
        rhai_hook: None,
        enabled: true,
    });
    state.selected = Some(registry.behaviors.len() - 1);
    state.loaded_idx = None;
}

/// Renders the declarative Behaviors list, quick trigger/condition/action palette, and live JSON editor.
/// Returns `true` if `registry` changed.
pub fn behaviors_panel(
    ui: &mut Ui,
    registry: &mut BehaviorRegistry,
    state: &mut BehaviorsPanelState,
) -> bool {
    let mut changed = false;
    state.sync_from_registry(registry);

    ui.horizontal_wrapped(|ui| {
        if styled_button(ui, "+ Behavior", ButtonRole::Primary).clicked() {
            push_new_behavior(registry, state);
            changed = true;
        }
        if styled_button(ui, "Defaults", ButtonRole::Secondary)
            .on_hover_text("Load built-in example behaviors")
            .clicked()
        {
            *registry = BehaviorRegistry::default_behaviors();
            state.selected = Some(0);
            state.loaded_idx = None;
            changed = true;
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let count_txt = format!("{} rules", registry.behaviors.len());
            let tone = if registry.behaviors.is_empty() {
                PillTone::Neutral
            } else {
                PillTone::Info
            };
            status_pill(ui, &count_txt, tone);
        });
    });
    ui.add_space(4.0);
    ui.separator();
    ui.add_space(4.0);

    if registry.behaviors.is_empty() {
        if empty_state_card(
            ui,
            "No Declarative Behaviors",
            "Create event-driven rules to run Horizon commands, update RPG stats, or dispatch Rhai hooks.",
            Some("+ Add Behavior"),
        ) {
            push_new_behavior(registry, state);
            changed = true;
        }
        return changed;
    }

    // Behavior list
    let mut delete_idx: Option<usize> = None;
    egui::ScrollArea::vertical()
        .id_salt("studio_gameplay_behaviors_list")
        .max_height(152.0)
        .show(ui, |ui| {
            for (idx, def) in registry.behaviors.iter_mut().enumerate() {
                let selected = state.selected == Some(idx);
                ui.push_id(("behavior_list_row", idx), |ui| {
                    ui.horizontal(|ui| {
                        if ui.checkbox(&mut def.enabled, "").changed() {
                            changed = true;
                            if selected {
                                state.loaded_idx = None;
                            }
                        }
                        let label = format!("{}  [{}]", def.id, def.trigger.label());
                        let label_w = (ui.available_width() - 26.0).max(52.0);
                        ui.allocate_ui_with_layout(
                            egui::vec2(label_w, 22.0),
                            egui::Layout::left_to_right(egui::Align::Center),
                            |ui| {
                                ui.set_max_width(label_w);
                                let resp = ui.add(
                                    egui::Button::selectable(
                                        selected,
                                        RichText::new(&label).size(11.5).color(if selected {
                                            Color32::WHITE
                                        } else {
                                            TEXT_PRIMARY
                                        }),
                                    )
                                    .truncate(),
                                );
                                if resp.on_hover_text(&label).clicked() {
                                    state.selected = Some(idx);
                                }
                            },
                        );
                        if icon_button(ui, 20.0, false, true, "Delete behavior", paint_close_x)
                            .clicked()
                        {
                            delete_idx = Some(idx);
                        }
                    });
                });
            }
        });

    if let Some(idx) = delete_idx {
        registry.behaviors.remove(idx);
        state.loaded_idx = None;
        changed = true;
    }

    state.sync_from_registry(registry);
    ui.add_space(4.0);
    ui.separator();
    ui.add_space(4.0);

    // Quick trigger / RPG condition & action builder + collapsible JSON editor for selected behavior
    if let Some(idx) = state.selected
        && idx < registry.behaviors.len()
    {
        let mut quick_edited = false;
        card_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            let def = &mut registry.behaviors[idx];

            property_row(ui, "ID", None, |ui, w| {
                if ui
                    .add(egui::TextEdit::singleline(&mut def.id).desired_width(w))
                    .changed()
                {
                    quick_edited = true;
                }
            });
            property_row(ui, "Description", None, |ui, w| {
                if ui
                    .add(egui::TextEdit::singleline(&mut def.description).desired_width(w))
                    .changed()
                {
                    quick_edited = true;
                }
            });
            property_row(ui, "Trigger", None, |ui, w| {
                egui::ComboBox::from_id_salt("studio_gameplay_behavior_trigger_combo")
                    .selected_text(def.trigger.label())
                    .width(w)
                    .truncate()
                    .show_ui(ui, |ui| {
                        for kind in GameEventKind::ALL {
                            if ui
                                .selectable_value(&mut def.trigger, kind, kind.label())
                                .changed()
                            {
                                quick_edited = true;
                            }
                        }
                    });
            });

            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                status_pill(
                    ui,
                    &format!("{} Cond", def.conditions.len()),
                    if def.conditions.is_empty() {
                        PillTone::Neutral
                    } else {
                        PillTone::Info
                    },
                );
                status_pill(
                    ui,
                    &format!("{} Act", def.actions.len()),
                    if def.actions.is_empty() {
                        PillTone::Neutral
                    } else {
                        PillTone::Success
                    },
                );
            });

            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.menu_button(
                    RichText::new("+ Condition").size(11.5).color(TEXT_PRIMARY),
                    |ui| {
                        if ui.button("Stat Below (hp < 25)").clicked() {
                            def.conditions.push(Condition::StatBelow {
                                stat: "hp".to_string(),
                                value: 25.0,
                            });
                            quick_edited = true;
                            ui.close();
                        }
                        if ui.button("Stat Above (gold > 50)").clicked() {
                            def.conditions.push(Condition::StatAbove {
                                stat: "gold".to_string(),
                                value: 50.0,
                            });
                            quick_edited = true;
                            ui.close();
                        }
                        if ui.button("Quest State (active)").clicked() {
                            def.conditions.push(Condition::QuestState {
                                quest: "restless_crypt".to_string(),
                                state: "active".to_string(),
                            });
                            quick_edited = true;
                            ui.close();
                        }
                        if ui.button("Has Custom Item").clicked() {
                            def.conditions.push(Condition::HasCustomItem {
                                item: "ancient_relic".to_string(),
                                count: 1,
                            });
                            quick_edited = true;
                            ui.close();
                        }
                    },
                );

                ui.menu_button(
                    RichText::new("+ Action").size(11.5).color(TEXT_PRIMARY),
                    |ui| {
                        if ui.button("Modify Stat (hp +20)").clicked() {
                            def.actions.push(BehaviorAction::ModifyStat {
                                target: "player".to_string(),
                                stat: "hp".to_string(),
                                delta: 20.0,
                            });
                            quick_edited = true;
                            ui.close();
                        }
                        if ui.button("Start Quest").clicked() {
                            def.actions.push(BehaviorAction::StartQuest {
                                quest: "restless_crypt".to_string(),
                            });
                            quick_edited = true;
                            ui.close();
                        }
                        if ui.button("Give Custom Item").clicked() {
                            def.actions.push(BehaviorAction::GiveCustomItem {
                                item: "health_potion".to_string(),
                                count: 1,
                            });
                            quick_edited = true;
                            ui.close();
                        }
                        if ui.button("Emit Event").clicked() {
                            def.actions.push(BehaviorAction::EmitEvent {
                                name: "custom.signal".to_string(),
                            });
                            quick_edited = true;
                            ui.close();
                        }
                        if ui.button("Spawn Prefab").clicked() {
                            def.actions.push(BehaviorAction::SpawnPrefab {
                                prefab: "zombie_grunt".to_string(),
                                offset: [0.0, 0.0, 5.0],
                            });
                            quick_edited = true;
                            ui.close();
                        }
                        ui.separator();
                        if ui.button("Show Message").clicked() {
                            def.actions.push(BehaviorAction::ShowMessage {
                                text: "Behavior triggered!".to_string(),
                                seconds: 2.5,
                            });
                            quick_edited = true;
                            ui.close();
                        }
                        if ui.button("Play Sound (MC / Custom / Override)").clicked() {
                            def.actions.push(BehaviorAction::PlaySound {
                                sound: "minecraft:entity.experience_orb.pickup".to_string(),
                                volume: 1.0,
                                pitch: 1.0,
                            });
                            quick_edited = true;
                            ui.close();
                        }
                        if ui.button("Run MC Command").clicked() {
                            def.actions.push(BehaviorAction::RunMcCommand {
                                command: "/time set day".to_string(),
                            });
                            quick_edited = true;
                            ui.close();
                        }
                    },
                );
            });

            if !def.conditions.is_empty() || !def.actions.is_empty() {
                ui.add_space(4.0);
                ui.label(
                    RichText::new("Expand Advanced: Raw JSON below to inspect or customize fields.")
                        .small()
                        .color(TEXT_MUTED),
                );
            }
        });

        if quick_edited {
            state.json_buffer =
                serde_json::to_string_pretty(&registry.behaviors[idx]).unwrap_or_default();
            state.json_error = None;
            changed = true;
        }

        ui.add_space(6.0);
        let json_badge = if state.json_error.is_some() {
            Some(("Error", PillTone::Danger))
        } else {
            Some(("JSON", PillTone::Neutral))
        };
        collapsible_section(
            ui,
            "studio_gameplay_behavior_raw_json",
            "Advanced: Raw JSON",
            json_badge,
            state.json_error.is_some(),
            |ui| {
                ui.horizontal(|ui| {
                    if styled_button(ui, "Apply JSON", ButtonRole::Primary).clicked() {
                        match serde_json::from_str::<BehaviorDef>(&state.json_buffer) {
                            Ok(parsed) => {
                                registry.behaviors[idx] = parsed;
                                state.json_error = None;
                                state.json_buffer =
                                    serde_json::to_string_pretty(&registry.behaviors[idx])
                                        .unwrap_or_default();
                                changed = true;
                            }
                            Err(e) => {
                                state.json_error = Some(format!("JSON error: {e}"));
                            }
                        }
                    }
                    if styled_button(ui, "Revert", ButtonRole::Secondary).clicked() {
                        state.json_buffer =
                            serde_json::to_string_pretty(&registry.behaviors[idx])
                                .unwrap_or_default();
                        state.json_error = None;
                    }
                });

                if let Some(err) = &state.json_error {
                    ui.add_space(2.0);
                    ui.label(RichText::new(err).small().color(DANGER_RED));
                }

                ui.add_space(4.0);
                ui.label(
                    RichText::new("Declarative Behavior Definition")
                        .small()
                        .color(TEXT_SECONDARY),
                );
                egui::ScrollArea::vertical()
                    .id_salt("studio_gameplay_behavior_json")
                    .max_height(220.0)
                    .show(ui, |ui| {
                        ui.add(
                            egui::TextEdit::multiline(&mut state.json_buffer)
                                .code_editor()
                                .desired_rows(10)
                                .desired_width(f32::INFINITY),
                        );
                    });
            },
        );
    } else {
        empty_state_card(
            ui,
            "No Behavior Selected",
            "Select a behavior from the list above to edit its trigger, conditions, actions, or JSON.",
            None,
        );
    }

    changed
}
