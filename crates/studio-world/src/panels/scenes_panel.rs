//! Scenes & Procedural World Generator panel (`egui 0.38`) for the Build workspace left dock.

use crate::panels::catalog_panel::ACCENT_GREEN;
use crate::procgen::{WorldGenParams, WorldPreset, seed_from_text};
use crate::scenes::SceneManager;
use egui::{Align, Color32, CornerRadius, Key, Layout, RichText, ScrollArea, Stroke, Ui, Vec2};
use std::time::{SystemTime, UNIX_EPOCH};

const SURFACE_DARK: Color32 = Color32::from_rgb(0x23, 0x26, 0x2D);
const SURFACE_CARD: Color32 = Color32::from_rgb(0x2B, 0x2F, 0x38);
const BORDER_MUTED: Color32 = Color32::from_rgb(0x3E, 0x44, 0x52);
const TEXT_MUTED: Color32 = Color32::from_rgb(0x9E, 0xA6, 0xB4);
const SELECTED_FILL: Color32 = Color32::from_rgba_premultiplied(0x22, 0x48, 0x16, 0x60);

/// High-level scene management action emitted by [`scenes_panel`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SceneAction {
    Switch(usize),
    Generate(WorldGenParams),
    Delete(usize),
    AddFlat,
    AddCourtyard,
}

/// Persistent UI form state for [`scenes_panel`].
#[derive(Clone, Debug)]
pub struct ScenesPanelState {
    pub seed_input: String,
    pub preset: WorldPreset,
    pub radius_chunks: u8,
    pub sea_level: i32,
    pub renaming_index: Option<usize>,
    pub rename_buffer: String,
    randomize_counter: u64,
}

impl Default for ScenesPanelState {
    fn default() -> Self {
        let def = WorldGenParams::default();
        Self {
            seed_input: def.seed.to_string(),
            preset: def.preset,
            radius_chunks: def.radius_chunks,
            sea_level: def.sea_level,
            renaming_index: None,
            rename_buffer: String::new(),
            randomize_counter: 1,
        }
    }
}

impl ScenesPanelState {
    /// Generates a new pseudo-random numeric seed string using wall-clock nanoseconds + counter.
    pub fn randomize_seed(&mut self) {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0x5EED_CAFE_BABE);
        self.randomize_counter = self.randomize_counter.wrapping_add(1);
        let mut x = nanos ^ self.randomize_counter.wrapping_mul(0x9e37_79b9_7f4a_7c15);
        x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        x ^= x >> 31;
        // Keep a human-readable 9-digit seed
        let pretty = (x % 900_000_000) + 100_000_000;
        self.seed_input = pretty.to_string();
    }

    /// Builds [`WorldGenParams`] from the current form values.
    pub fn build_params(&self) -> WorldGenParams {
        WorldGenParams {
            seed: seed_from_text(&self.seed_input),
            preset: self.preset,
            radius_chunks: self.radius_chunks.clamp(1, 16),
            sea_level: self.sea_level.clamp(16, 112),
        }
    }
}

/// Renders the Scenes & Worlds panel, returning any [`SceneAction`] triggered by the user.
pub fn scenes_panel(
    ui: &mut Ui,
    manager: &mut SceneManager,
    state: &mut ScenesPanelState,
) -> Option<SceneAction> {
    let mut action: Option<SceneAction> = None;

    ui.spacing_mut().item_spacing = Vec2::new(6.0, 8.0);

    // --- 1. Scenes List ---
    ui.horizontal(|ui| {
        ui.label(RichText::new("Scenes").strong().size(14.0));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui
                .add(
                    egui::Button::new(RichText::new("+ Flat").size(11.5))
                        .fill(SURFACE_CARD)
                        .stroke(Stroke::new(1.0, BORDER_MUTED))
                        .corner_radius(CornerRadius::same(6)),
                )
                .on_hover_text("Add a flat creative grass canvas scene")
                .clicked()
            {
                action = Some(SceneAction::AddFlat);
            }
            if ui
                .add(
                    egui::Button::new(RichText::new("+ Courtyard").size(11.5))
                        .fill(SURFACE_CARD)
                        .stroke(Stroke::new(1.0, BORDER_MUTED))
                        .corner_radius(CornerRadius::same(6)),
                )
                .on_hover_text("Add the default 3x3 Minecraft studio courtyard")
                .clicked()
            {
                action = Some(SceneAction::AddCourtyard);
            }
        });
    });

    let can_delete = manager.scenes.len() > 1;
    let mut rename_commit: Option<(usize, String)> = None;

    egui::Frame::new()
        .fill(SURFACE_DARK)
        .corner_radius(CornerRadius::same(6))
        .stroke(Stroke::new(1.0, BORDER_MUTED))
        .inner_margin(egui::Margin::same(6))
        .show(ui, |ui| {
            ScrollArea::vertical()
                .id_salt("studio_world_scenes_list")
                .max_height(210.0)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    if manager.scenes.is_empty() {
                        ui.label(RichText::new("No scenes yet").color(TEXT_MUTED));
                        return;
                    }

                    for idx in 0..manager.scenes.len() {
                        let scene = &manager.scenes[idx];
                        let is_active = idx == manager.active;
                        let is_renaming = state.renaming_index == Some(idx);

                        let fill = if is_active {
                            SELECTED_FILL
                        } else {
                            SURFACE_CARD
                        };
                        let stroke = if is_active {
                            Stroke::new(1.5, ACCENT_GREEN)
                        } else {
                            Stroke::new(1.0, BORDER_MUTED)
                        };

                        egui::Frame::new()
                            .fill(fill)
                            .corner_radius(CornerRadius::same(6))
                            .stroke(stroke)
                            .inner_margin(egui::Margin::symmetric(8, 6))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    if is_renaming {
                                        let edit = ui.add_sized(
                                            Vec2::new((ui.available_width() - 52.0).max(60.0), 22.0),
                                            egui::TextEdit::singleline(&mut state.rename_buffer),
                                        );
                                        if edit.lost_focus()
                                            && ui.input(|i| i.key_pressed(Key::Enter))
                                        {
                                            rename_commit =
                                                Some((idx, state.rename_buffer.clone()));
                                            state.renaming_index = None;
                                        } else if ui.input(|i| i.key_pressed(Key::Escape)) {
                                            state.renaming_index = None;
                                        }
                                        if ui.small_button("OK").clicked() {
                                            rename_commit =
                                                Some((idx, state.rename_buffer.clone()));
                                            state.renaming_index = None;
                                        }
                                    } else {
                                        let title_max_w = (ui.available_width() - 56.0).max(64.0);
                                        let title_resp = ui.add_sized(
                                            Vec2::new(title_max_w, 18.0),
                                            egui::Label::new(
                                                RichText::new(&scene.name)
                                                    .strong()
                                                    .size(12.5)
                                                    .color(if is_active {
                                                        Color32::WHITE
                                                    } else {
                                                        Color32::from_rgb(0xDC, 0xE0, 0xE8)
                                                    }),
                                            )
                                            .truncate()
                                            .sense(egui::Sense::click()),
                                        );
                                        if title_resp.clicked() && !is_active {
                                            action = Some(SceneAction::Switch(idx));
                                        }
                                        if title_resp.double_clicked() {
                                            state.renaming_index = Some(idx);
                                            state.rename_buffer = scene.name.clone();
                                        }

                                        ui.with_layout(
                                            Layout::right_to_left(Align::Center),
                                            |ui| {
                                                if ui
                                                    .add_enabled(
                                                        can_delete,
                                                        egui::Button::new("x")
                                                            .small()
                                                            .fill(Color32::TRANSPARENT),
                                                    )
                                                    .on_hover_text("Delete scene")
                                                    .clicked()
                                                {
                                                    action = Some(SceneAction::Delete(idx));
                                                }
                                                if ui
                                                    .add(
                                                        egui::Button::new(
                                                            RichText::new("Ren")
                                                                .small()
                                                                .color(TEXT_MUTED),
                                                        )
                                                        .small()
                                                        .fill(Color32::TRANSPARENT),
                                                    )
                                                    .on_hover_text("Rename scene")
                                                    .clicked()
                                                {
                                                    state.renaming_index = Some(idx);
                                                    state.rename_buffer = scene.name.clone();
                                                }
                                            },
                                        );
                                    }
                                });

                                ui.horizontal(|ui| {
                                    let sub_max_w = (ui.available_width() - 68.0).max(60.0);
                                    let sub_resp = ui.add_sized(
                                        Vec2::new(sub_max_w, 15.0),
                                        egui::Label::new(
                                            RichText::new(scene.kind.subtitle())
                                                .small()
                                                .color(TEXT_MUTED),
                                        )
                                        .truncate()
                                        .sense(egui::Sense::click()),
                                    );
                                    if sub_resp.clicked() && !is_active && !is_renaming {
                                        action = Some(SceneAction::Switch(idx));
                                    }
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        ui.label(
                                            RichText::new(scene.kind.badge())
                                                .small()
                                                .strong()
                                                .color(if is_active {
                                                    ACCENT_GREEN
                                                } else {
                                                    TEXT_MUTED
                                                }),
                                        );
                                    });
                                });
                            });
                    }
                });
        });

    if let Some((idx, new_name)) = rename_commit {
        manager.rename(idx, new_name);
    }

    // --- 2. New Procedural World Form ---
    ui.add_space(4.0);
    ui.label(RichText::new("New Procedural World").strong().size(14.0));

    egui::Frame::new()
        .fill(SURFACE_CARD)
        .corner_radius(CornerRadius::same(6))
        .stroke(Stroke::new(1.0, BORDER_MUTED))
        .inner_margin(egui::Margin::same(8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());

            // Seed input + Randomize button
            ui.label(RichText::new("Seed").size(12.0).color(TEXT_MUTED));
            ui.horizontal(|ui| {
                let edit_w = (ui.available_width() - 82.0).max(80.0);
                ui.add_sized(
                    Vec2::new(edit_w, 24.0),
                    egui::TextEdit::singleline(&mut state.seed_input)
                        .hint_text("Number or text seed..."),
                );
                if ui
                    .add_sized(
                        Vec2::new(76.0, 24.0),
                        egui::Button::new(RichText::new("Randomize").size(11.5))
                            .fill(SURFACE_DARK)
                            .stroke(Stroke::new(1.0, BORDER_MUTED))
                            .corner_radius(CornerRadius::same(6)),
                    )
                    .clicked()
                {
                    state.randomize_seed();
                }
            });
            let resolved_seed = seed_from_text(&state.seed_input);
            if state.seed_input.trim().parse::<u64>().is_err() {
                ui.label(
                    RichText::new(format!("Resolved seed: {resolved_seed}"))
                        .small()
                        .color(TEXT_MUTED),
                );
            }

            ui.add_space(4.0);

            // Preset dropdown + description
            ui.label(RichText::new("World Preset").size(12.0).color(TEXT_MUTED));
            egui::ComboBox::from_id_salt("studio_world_preset_combo")
                .selected_text(state.preset.label())
                .width(ui.available_width())
                .show_ui(ui, |ui| {
                    for preset in WorldPreset::ALL {
                        ui.selectable_value(&mut state.preset, preset, preset.label());
                    }
                });
            ui.label(
                RichText::new(state.preset.description())
                    .small()
                    .color(TEXT_MUTED),
            );

            ui.add_space(4.0);

            // Radius slider (1..=16 chunks)
            let span = (i32::from(state.radius_chunks)) * 2 + 1;
            ui.horizontal(|ui| {
                ui.label(RichText::new("Radius").size(12.0).color(TEXT_MUTED));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(
                        RichText::new(format!("{} ({span}×{span} chunks)", state.radius_chunks))
                            .small()
                            .color(TEXT_MUTED),
                    );
                });
            });
            ui.add(egui::Slider::new(&mut state.radius_chunks, 1..=16).show_value(false));

            // Sea Level slider
            ui.horizontal(|ui| {
                ui.label(RichText::new("Sea Level").size(12.0).color(TEXT_MUTED));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(
                        RichText::new(format!("Y = {}", state.sea_level))
                            .small()
                            .color(TEXT_MUTED),
                    );
                });
            });
            ui.add(egui::Slider::new(&mut state.sea_level, 16..=96).show_value(false));

            ui.add_space(6.0);

            // Primary Generate button
            let gen_btn = egui::Button::new(
                RichText::new("Generate World")
                    .strong()
                    .color(Color32::from_rgb(0x10, 0x18, 0x0C)),
            )
            .fill(ACCENT_GREEN)
            .corner_radius(CornerRadius::same(6));
            if ui
                .add_sized(Vec2::new(ui.available_width(), 30.0), gen_btn)
                .clicked()
            {
                action = Some(SceneAction::Generate(state.build_params()));
            }
        });

    action
}
