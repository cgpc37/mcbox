//! Auto-generated schema-driven inspector panel for [`GameRules`].

use crate::panels::ACCENT_GREEN;
use crate::rules::{GameModePreset, GameRules, RuleFieldKind, RuleValue};
use egui::{Color32, RichText, Ui};

/// Renders the collapsible, schema-driven Game Rules panel with Survival/Creative/Adventure presets.
/// Returns `true` if any rule changed.
pub fn rules_panel(ui: &mut Ui, rules: &mut GameRules) -> bool {
    let mut changed = false;

    ui.horizontal_wrapped(|ui| {
        ui.strong("Presets:");
        for preset in GameModePreset::ALL {
            let is_match = *rules == GameRules::preset(preset);
            let text = if is_match {
                RichText::new(preset.label()).strong().color(ACCENT_GREEN)
            } else {
                RichText::new(preset.label())
            };
            if ui.button(text).clicked() {
                *rules = GameRules::preset(preset);
                changed = true;
            }
        }
        if ui
            .small_button("Reset")
            .on_hover_text("Restore default Survival rules")
            .clicked()
        {
            *rules = GameRules::default();
            changed = true;
        }
    });
    ui.separator();

    egui::ScrollArea::vertical()
        .id_salt("studio_gameplay_rules_scroll")
        .show(ui, |ui| {
            let avail_w = ui.available_width();
            // Keep slider tracks compact so both full labels and numeric values fit inside ~290 px side docks
            ui.spacing_mut().slider_width = (avail_w - 198.0).clamp(40.0, 84.0);
            for &group in GameRules::groups() {
                egui::CollapsingHeader::new(RichText::new(group).strong())
                    .default_open(true)
                    .show(ui, |ui| {
                        egui::Grid::new(("game_rules_group", group))
                            .num_columns(2)
                            .spacing([6.0, 5.0])
                            .min_col_width(110.0)
                            .striped(true)
                            .show(ui, |ui| {
                                for field in GameRules::fields().iter().filter(|f| f.group == group) {
                                    ui.label(RichText::new(field.label).size(11.5))
                                        .on_hover_text(field.tooltip);

                                    let Some(current) = rules.get(field.key) else {
                                        ui.label(
                                            RichText::new("n/a")
                                                .small()
                                                .color(Color32::from_rgb(160, 160, 170)),
                                        );
                                        ui.end_row();
                                        continue;
                                    };

                                    match (field.kind, current) {
                                        (
                                            RuleFieldKind::Float { min, max, step },
                                            RuleValue::Float(mut val),
                                        ) => {
                                            let resp = ui
                                                .add(
                                                    egui::Slider::new(&mut val, min..=max)
                                                        .step_by(step as f64)
                                                        .clamping(egui::SliderClamping::Always),
                                                )
                                                .on_hover_text(field.tooltip);
                                            if resp.changed()
                                                && rules
                                                    .set(field.key, RuleValue::Float(val))
                                                    .is_ok()
                                            {
                                                changed = true;
                                            }
                                        }
                                        (RuleFieldKind::Bool, RuleValue::Bool(mut b)) => {
                                            let resp = ui
                                                .checkbox(&mut b, "")
                                                .on_hover_text(field.tooltip);
                                            if resp.changed()
                                                && rules
                                                    .set(field.key, RuleValue::Bool(b))
                                                    .is_ok()
                                            {
                                                changed = true;
                                            }
                                        }
                                        (
                                            RuleFieldKind::Int { min, max },
                                            RuleValue::Int(mut i),
                                        ) => {
                                            let resp = ui
                                                .add(
                                                    egui::Slider::new(&mut i, min..=max)
                                                        .clamping(egui::SliderClamping::Always),
                                                )
                                                .on_hover_text(field.tooltip);
                                            if resp.changed()
                                                && rules
                                                    .set(field.key, RuleValue::Int(i))
                                                    .is_ok()
                                            {
                                                changed = true;
                                            }
                                        }
                                        _ => {
                                            ui.weak("type mismatch");
                                        }
                                    }

                                    ui.end_row();
                                }
                            });
                    });
            }
        });

    changed
}
