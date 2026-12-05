//! Embedded Rhai Scripting Panel: code editor, Compile & Hot-Reload, Run `on_start()`,
//! live Quest/Runtime variables, and console output.

use super::theme;
use super::StudioState;

pub fn draw_scripting(state: &mut StudioState, ui: &mut egui::Ui) {
    let narrow = ui.available_width() < 460.0;
    if narrow {
        ui.horizontal(|ui| {
            ui.strong("Experience Script (Rhai)");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if let Some(err) = &state.scripts.last_error {
                    ui.colored_label(theme::DANGER_RED, "Error")
                        .on_hover_text(err);
                } else {
                    ui.colored_label(theme::ACCENT_GREEN_BRIGHT, "Ready");
                }
            });
        });
        ui.horizontal(|ui| {
            if ui.button("Compile & Reload").clicked() {
                match state.scripts.compile() {
                    Ok(()) => {
                        state.status_message = "Rhai script compiled (hot-reload ready)".to_string();
                    }
                    Err(e) => {
                        state.status_message = e;
                    }
                }
            }
            if ui.button("Run on_start()").clicked() {
                let eff = state.scripts.call_on_start();
                state.apply_script_effects(eff);
            }
        });
    } else {
        ui.horizontal(|ui| {
            ui.strong("Experience Script (Rhai)");
            ui.separator();
            if ui.button("Compile & Reload").clicked() {
                match state.scripts.compile() {
                    Ok(()) => {
                        state.status_message = "Rhai script compiled (hot-reload ready)".to_string();
                    }
                    Err(e) => {
                        state.status_message = e;
                    }
                }
            }
            if ui.button("Run on_start()").clicked() {
                let eff = state.scripts.call_on_start();
                state.apply_script_effects(eff);
            }
            if let Some(err) = &state.scripts.last_error {
                ui.colored_label(theme::DANGER_RED, err);
            } else {
                ui.colored_label(theme::ACCENT_GREEN_BRIGHT, "Ready");
            }
        });
    }
    ui.separator();

    let total_w = ui.available_width();
    if total_w >= 500.0 {
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width((total_w * 0.62).max(240.0));
                draw_code_editor(state, ui);
            });
            ui.separator();
            ui.vertical(|ui| {
                draw_vars_and_console(state, ui);
            });
        });
    } else {
        // Vertical layout when docked in a narrow right-hand Logic tab
        egui::ScrollArea::vertical()
            .id_salt("rhai_narrow_scroll")
            .show(ui, |ui| {
                draw_code_editor(state, ui);
                ui.add_space(6.0);
                ui.separator();
                draw_vars_and_console(state, ui);
            });
    }
}

fn draw_code_editor(state: &mut StudioState, ui: &mut egui::Ui) {
    egui::ScrollArea::vertical()
        .id_salt("rhai_code_scroll")
        .max_height(380.0)
        .show(ui, |ui| {
            ui.add(
                egui::TextEdit::multiline(&mut state.scripts.source)
                    .font(egui::TextStyle::Monospace)
                    .code_editor()
                    .desired_width(f32::INFINITY)
                    .desired_rows(14),
            );
        });
}

fn draw_vars_and_console(state: &StudioState, ui: &mut egui::Ui) {
    ui.strong("Quest / Runtime Vars");
    let vars = state.scripts.vars_snapshot();
    if vars.is_empty() {
        ui.small("(none yet — press F5 or Run on_start)");
    } else {
        for (k, v) in vars {
            ui.monospace(format!("{k} = \"{v}\""));
        }
    }
    ui.add_space(6.0);
    ui.separator();
    ui.strong("Console");
    egui::ScrollArea::vertical()
        .id_salt("rhai_console_scroll")
        .max_height(180.0)
        .stick_to_bottom(true)
        .show(ui, |ui| {
            for line in &state.scripts.console_log {
                ui.monospace(line);
            }
        });
}
