//! Interactive list & JSON editor panel for declarative [`BehaviorRegistry`] rules.

use crate::behavior::{BehaviorAction, BehaviorDef, BehaviorRegistry, GameEventKind};
use crate::panels::ACCENT_GREEN;
use egui::{Color32, RichText, Ui};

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

/// Renders the declarative Behaviors list + live JSON editor. Returns `true` if `registry` changed.
pub fn behaviors_panel(
    ui: &mut Ui,
    registry: &mut BehaviorRegistry,
    state: &mut BehaviorsPanelState,
) -> bool {
    let mut changed = false;
    state.sync_from_registry(registry);

    ui.horizontal(|ui| {
        if ui
            .small_button(RichText::new("+ Add Behavior").color(ACCENT_GREEN))
            .clicked()
        {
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
            changed = true;
        }
        if ui
            .small_button("Defaults")
            .on_hover_text("Load built-in example behaviors")
            .clicked()
        {
            *registry = BehaviorRegistry::default_behaviors();
            state.selected = Some(0);
            state.loaded_idx = None;
            changed = true;
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(
                RichText::new(format!("{} rules", registry.behaviors.len()))
                    .small()
                    .color(Color32::from_rgb(155, 165, 182)),
            );
        });
    });
    ui.separator();

    // Behavior list
    let mut delete_idx: Option<usize> = None;
    egui::ScrollArea::vertical()
        .id_salt("studio_gameplay_behaviors_list")
        .max_height(180.0)
        .show(ui, |ui| {
            for (idx, def) in registry.behaviors.iter_mut().enumerate() {
                let selected = state.selected == Some(idx);
                ui.horizontal(|ui| {
                    if ui.checkbox(&mut def.enabled, "").changed() {
                        changed = true;
                        if selected {
                            state.loaded_idx = None;
                        }
                    }
                    let label = format!("{}  [{}]", def.id, def.trigger.label());
                    if ui.selectable_label(selected, label).clicked() {
                        state.selected = Some(idx);
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .small_button(RichText::new("×").color(Color32::from_rgb(235, 95, 95)))
                            .on_hover_text("Delete behavior")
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
    ui.separator();

    // JSON editor for the selected behavior
    if let Some(idx) = state.selected
        && idx < registry.behaviors.len()
    {
        ui.horizontal(|ui| {
            ui.strong("Behavior JSON");
            if ui
                .small_button(RichText::new("Apply JSON").color(ACCENT_GREEN))
                .clicked()
            {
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
            if ui.small_button("Revert").clicked() {
                state.json_buffer =
                    serde_json::to_string_pretty(&registry.behaviors[idx]).unwrap_or_default();
                state.json_error = None;
            }
        });

        if let Some(err) = &state.json_error {
            ui.label(RichText::new(err).small().color(Color32::from_rgb(245, 95, 95)));
        }

        egui::ScrollArea::vertical()
            .id_salt("studio_gameplay_behavior_json")
            .show(ui, |ui| {
                ui.add(
                    egui::TextEdit::multiline(&mut state.json_buffer)
                        .code_editor()
                        .desired_rows(12)
                        .desired_width(f32::INFINITY),
                );
            });
    } else {
        ui.weak("Add or select a behavior to edit its declarative JSON.");
    }

    changed
}
