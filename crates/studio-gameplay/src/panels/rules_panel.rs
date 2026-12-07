//! Auto-generated schema-driven inspector panel for [`GameRules`].

use crate::rules::{GameModePreset, GameRules, RuleFieldKind, RuleValue};
use egui::{RichText, Ui};
use studio_ui_kit::{
    ButtonRole, PillTone, TEXT_MUTED, TEXT_PRIMARY, collapsible_section, property_row,
    property_slider, property_slider_i32, styled_button,
};

/// Renders the collapsible, schema-driven Game Rules panel with Survival/Creative/Adventure presets
/// and responsive `studio_ui_kit` property sliders.
/// Returns `true` if any rule changed.
pub fn rules_panel(ui: &mut Ui, rules: &mut GameRules) -> bool {
    let mut changed = false;
    let defaults = GameRules::default();

    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new("Presets").strong().size(12.0).color(TEXT_PRIMARY));
        for preset in GameModePreset::ALL {
            let is_match = *rules == GameRules::preset(preset);
            let role = if is_match {
                ButtonRole::Primary
            } else {
                ButtonRole::Secondary
            };
            if styled_button(ui, preset.label(), role).clicked() {
                *rules = GameRules::preset(preset);
                changed = true;
            }
        }
        if styled_button(ui, "Reset", ButtonRole::Ghost)
            .on_hover_text("Restore default Survival rules")
            .clicked()
        {
            *rules = GameRules::default();
            changed = true;
        }
    });
    ui.add_space(4.0);
    ui.separator();
    ui.add_space(4.0);

    for &group in GameRules::groups() {
        let group_fields: Vec<_> = GameRules::fields()
            .iter()
            .filter(|f| f.group == group)
            .collect();
        let modified_count = group_fields
            .iter()
            .filter(|f| rules.get(f.key) != defaults.get(f.key))
            .count();

        let (badge_text, badge_tone) = if modified_count > 0 {
            (format!("{modified_count} mod"), PillTone::Warn)
        } else {
            (format!("{}", group_fields.len()), PillTone::Neutral)
        };

        // Primary gameplay/physics & player groups open by default; secondary rule groups folded.
        let default_open = matches!(group, "Movement" | "Survival" | "Physics" | "Player");

        collapsible_section(
            ui,
            ("game_rules_group", group),
            group,
            Some((badge_text.as_str(), badge_tone)),
            default_open,
            |ui| {
                for field in group_fields {
                    let Some(current) = rules.get(field.key) else {
                        property_row(ui, field.label, Some(field.tooltip), |ui, _| {
                            ui.label(RichText::new("n/a").small().color(TEXT_MUTED));
                        });
                        continue;
                    };

                    match (field.kind, current) {
                        (
                            RuleFieldKind::Float { min, max, step },
                            RuleValue::Float(mut val),
                        ) => {
                            let resp = property_slider(
                                ui,
                                field.label,
                                &mut val,
                                min..=max,
                                "",
                                Some(field.tooltip),
                            );
                            if resp.changed() {
                                let snapped = if step > 0.0 {
                                    (val / step).round() * step
                                } else {
                                    val
                                };
                                if rules
                                    .set(field.key, RuleValue::Float(snapped.clamp(min, max)))
                                    .is_ok()
                                {
                                    changed = true;
                                }
                            }
                        }
                        (RuleFieldKind::Bool, RuleValue::Bool(mut b)) => {
                            let status_lbl = if b { "Enabled" } else { "Disabled" };
                            let resp =
                                property_row(ui, field.label, Some(field.tooltip), |ui, _| {
                                    ui.checkbox(&mut b, status_lbl)
                                        .on_hover_text(field.tooltip)
                                });
                            if resp.changed()
                                && rules.set(field.key, RuleValue::Bool(b)).is_ok()
                            {
                                changed = true;
                            }
                        }
                        (RuleFieldKind::Int { min, max }, RuleValue::Int(mut i)) => {
                            let resp = property_slider_i32(
                                ui,
                                field.label,
                                &mut i,
                                min..=max,
                                "",
                                Some(field.tooltip),
                            );
                            if resp.changed()
                                && rules.set(field.key, RuleValue::Int(i)).is_ok()
                            {
                                changed = true;
                            }
                        }
                        _ => {
                            property_row(ui, field.label, Some(field.tooltip), |ui, _| {
                                ui.label(RichText::new("type mismatch").small().color(TEXT_MUTED));
                            });
                        }
                    }
                }
            },
        );
        ui.add_space(4.0);
    }

    changed
}
