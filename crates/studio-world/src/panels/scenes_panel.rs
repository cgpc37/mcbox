//! Horizon World-as-Project panel (`egui 0.38`) for the Build workspace dock.

use crate::panels::catalog_panel::ACCENT_GREEN;
use crate::scenes::{
    DEFAULT_SUPERFLAT_PRESET, ShowcasePreset, WorldProject, WorldProjectManager, WorldTemplate,
    WorldTemplateKind, sanitize_folder_name,
};
use crate::seed_from_text;
use egui::{Align, Color32, CornerRadius, Layout, RichText, ScrollArea, Stroke, Ui, Vec2};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

const SURFACE_DARK: Color32 = Color32::from_rgb(0x23, 0x26, 0x2D);
const SURFACE_CARD: Color32 = Color32::from_rgb(0x2B, 0x2F, 0x38);
const BORDER_MUTED: Color32 = Color32::from_rgb(0x3E, 0x44, 0x52);
const TEXT_MUTED: Color32 = Color32::from_rgb(0x9E, 0xA6, 0xB4);
const SELECTED_FILL: Color32 = Color32::from_rgba_premultiplied(0x22, 0x48, 0x16, 0x60);
const STUDIO_BADGE_BG: Color32 = Color32::from_rgb(0x1E, 0x3A, 0x24);
const VANILLA_BADGE_BG: Color32 = Color32::from_rgb(0x2E, 0x33, 0x3F);

/// High-level action emitted by [`world_projects_panel`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WorldProjectAction {
    OpenProject(String),
    CreateProject(WorldProject),
    ImportMca(PathBuf),
    RefreshProjects,
    CloseWorld,
    LaunchShowcase(ShowcasePreset),
}

/// Persistent UI form draft for creating or importing a real Horizon World Project.
#[derive(Clone, Debug)]
pub struct NewWorldProjectDraft {
    pub display_name: String,
    pub template_kind: WorldTemplateKind,
    pub seed_input: String,
    pub structures: bool,
    pub superflat_preset: String,
    pub starter_platform: bool,
    pub single_island_in_void: bool,
    pub mca_path: String,
    pub creative: bool,
    pub freeze_time_and_weather: bool,
    randomize_counter: u64,
}

impl Default for NewWorldProjectDraft {
    fn default() -> Self {
        Self {
            display_name: "New Studio World".into(),
            template_kind: WorldTemplateKind::VanillaOverworld,
            seed_input: "42".into(),
            structures: true,
            superflat_preset: DEFAULT_SUPERFLAT_PRESET.into(),
            starter_platform: true,
            single_island_in_void: false,
            mca_path: String::new(),
            creative: true,
            freeze_time_and_weather: true,
            randomize_counter: 1,
        }
    }
}

impl NewWorldProjectDraft {
    /// Generates a new human-readable pseudo-random seed string.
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
        let pretty = (x % 900_000_000) + 100_000_000;
        self.seed_input = pretty.to_string();
    }

    /// Resolves the current seed text into a deterministic signed 64-bit Horizon seed.
    pub fn resolved_seed(&self) -> i64 {
        seed_from_text(&self.seed_input)
    }

    /// Builds the concrete [`WorldTemplate`] described by the current draft fields.
    pub fn build_template(&self) -> WorldTemplate {
        let seed = self.resolved_seed();
        match self.template_kind {
            WorldTemplateKind::VanillaOverworld => WorldTemplate::VanillaOverworld {
                seed,
                structures: self.structures,
            },
            WorldTemplateKind::Superflat => WorldTemplate::Superflat {
                seed,
                preset: if self.superflat_preset.trim().is_empty() {
                    DEFAULT_SUPERFLAT_PRESET.to_owned()
                } else {
                    self.superflat_preset.trim().to_owned()
                },
                structures: self.structures,
            },
            WorldTemplateKind::EmptyVoid => WorldTemplate::EmptyVoid {
                seed,
                starter_platform: self.starter_platform,
            },
            WorldTemplateKind::FloatingIslands => WorldTemplate::FloatingIslands {
                seed,
                single_island_in_void: self.single_island_in_void,
            },
            WorldTemplateKind::McaImport => WorldTemplate::McaImport {
                path: PathBuf::from(self.mca_path.trim()),
            },
        }
    }

    /// Builds a [`WorldProject`] ready to hand off to Horizon's world creation pipeline.
    pub fn build_project(&self) -> WorldProject {
        let trimmed = self.display_name.trim();
        let display_name = if trimmed.is_empty() {
            "New Studio World".to_owned()
        } else {
            trimmed.to_owned()
        };
        let folder = sanitize_folder_name(&display_name);
        WorldProject {
            id: folder.clone(),
            folder_name: folder,
            display_name,
            template: self.build_template(),
            creative: self.creative,
            freeze_time_and_weather: self.freeze_time_and_weather,
            has_studio_dir: true,
        }
    }
}

/// Renders the "World = Project" panel, listing existing real Horizon saves and providing
/// a clean creator for all 5 native World Project templates.
pub fn world_projects_panel(
    ui: &mut Ui,
    manager: &mut WorldProjectManager,
    draft: &mut NewWorldProjectDraft,
) -> Option<WorldProjectAction> {
    let mut action: Option<WorldProjectAction> = None;

    ui.spacing_mut().item_spacing = Vec2::new(6.0, 8.0);

    // --- 1. Header + Active Project Badge ---
    ui.horizontal(|ui| {
        ui.label(RichText::new("World Projects").strong().size(14.0));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if manager.active_project().is_some()
                && ui
                    .add(
                        egui::Button::new(RichText::new("Close").size(11.5))
                            .fill(SURFACE_CARD)
                            .stroke(Stroke::new(1.0, BORDER_MUTED))
                            .corner_radius(CornerRadius::same(6)),
                    )
                    .on_hover_text("Close the active Horizon world")
                    .clicked()
            {
                action = Some(WorldProjectAction::CloseWorld);
            }
            if ui
                .add(
                    egui::Button::new(RichText::new("Refresh").size(11.5))
                        .fill(SURFACE_CARD)
                        .stroke(Stroke::new(1.0, BORDER_MUTED))
                        .corner_radius(CornerRadius::same(6)),
                )
                .on_hover_text("Rescan Horizon saves/ folder for worlds")
                .clicked()
            {
                action = Some(WorldProjectAction::RefreshProjects);
            }
        });
    });

    if let Some(active) = manager.active_project() {
        egui::Frame::new()
            .fill(SELECTED_FILL)
            .corner_radius(CornerRadius::same(6))
            .stroke(Stroke::new(1.2, ACCENT_GREEN))
            .inner_margin(egui::Margin::symmetric(8, 6))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("ACTIVE")
                            .small()
                            .strong()
                            .color(ACCENT_GREEN),
                    );
                    ui.label(
                        RichText::new(&active.display_name)
                            .strong()
                            .size(12.5)
                            .color(Color32::WHITE),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let badge_label = if active.has_studio_dir {
                            "studio/"
                        } else {
                            "Vanilla"
                        };
                        ui.label(
                            RichText::new(badge_label)
                                .small()
                                .color(if active.has_studio_dir {
                                    ACCENT_GREEN
                                } else {
                                    TEXT_MUTED
                                }),
                        );
                    });
                });
                ui.label(
                    RichText::new(format!(
                        "saves/{} • {}",
                        active.folder_name,
                        active.template.subtitle()
                    ))
                    .small()
                    .color(TEXT_MUTED),
                );
            });
    }

    // --- 1b. Studio Showcase Worlds (1-Click) ---
    ui.label(
        RichText::new("Studio Showcase Worlds (1-Click)")
            .strong()
            .size(13.0)
            .color(Color32::from_rgb(0xE8, 0xEC, 0xF4)),
    );

    egui::Frame::new()
        .fill(SURFACE_DARK)
        .corner_radius(CornerRadius::same(6))
        .stroke(Stroke::new(1.0, BORDER_MUTED))
        .inner_margin(egui::Margin::same(6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            for preset in ShowcasePreset::ALL {
                let (accent, badge_bg) = match preset {
                    ShowcasePreset::AnimationSandbox => (
                        Color32::from_rgb(0xF0, 0xB4, 0x42),
                        Color32::from_rgb(0x3B, 0x2E, 0x16),
                    ),
                    ShowcasePreset::NarrativeAdventure => (
                        Color32::from_rgb(0x5A, 0xC8, 0xFA),
                        Color32::from_rgb(0x16, 0x32, 0x44),
                    ),
                    ShowcasePreset::MinecraftSurfer => (ACCENT_GREEN, STUDIO_BADGE_BG),
                    ShowcasePreset::DoomcraftFps => (
                        Color32::from_rgb(0xF2, 0x52, 0x44),
                        Color32::from_rgb(0x42, 0x16, 0x1A),
                    ),
                };

                egui::Frame::new()
                    .fill(SURFACE_CARD)
                    .corner_radius(CornerRadius::same(6))
                    .stroke(Stroke::new(1.0, BORDER_MUTED))
                    .inner_margin(egui::Margin::symmetric(8, 6))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            egui::Frame::new()
                                .fill(badge_bg)
                                .corner_radius(CornerRadius::same(4))
                                .inner_margin(egui::Margin::symmetric(5, 1))
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new(preset.badge())
                                            .small()
                                            .strong()
                                            .color(accent),
                                    );
                                });
                            let title_resp = ui.add(
                                egui::Label::new(
                                    RichText::new(preset.label())
                                        .strong()
                                        .size(12.5)
                                        .color(Color32::WHITE),
                                )
                                .sense(egui::Sense::click()),
                            );
                            if title_resp.clicked() {
                                action = Some(WorldProjectAction::LaunchShowcase(preset));
                            }
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new("Launch")
                                                .small()
                                                .strong()
                                                .color(Color32::from_rgb(0x10, 0x16, 0x12)),
                                        )
                                        .fill(accent)
                                        .corner_radius(CornerRadius::same(5)),
                                    )
                                    .clicked()
                                {
                                    action = Some(WorldProjectAction::LaunchShowcase(preset));
                                }
                            });
                        });
                        ui.label(RichText::new(preset.subtitle()).small().color(TEXT_MUTED));
                    });
            }
        });

    // --- 2. Existing Real Horizon Worlds List ---
    egui::Frame::new()
        .fill(SURFACE_DARK)
        .corner_radius(CornerRadius::same(6))
        .stroke(Stroke::new(1.0, BORDER_MUTED))
        .inner_margin(egui::Margin::same(6))
        .show(ui, |ui| {
            ScrollArea::vertical()
                .id_salt("studio_world_projects_list")
                .max_height(200.0)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    if manager.projects.is_empty() {
                        ui.label(
                            RichText::new("No Horizon saves found. Create a World Project below.")
                                .small()
                                .color(TEXT_MUTED),
                        );
                        return;
                    }

                    for (idx, project) in manager.projects.iter().enumerate() {
                        let is_active = idx == manager.active;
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
                                    let title_max_w = (ui.available_width() - 68.0).max(64.0);
                                    let title_resp = ui.add_sized(
                                        Vec2::new(title_max_w, 18.0),
                                        egui::Label::new(
                                            RichText::new(&project.display_name)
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
                                        action = Some(WorldProjectAction::OpenProject(
                                            project.id.clone(),
                                        ));
                                    }

                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        let (tag_text, tag_bg, tag_fg) = if project.has_studio_dir {
                                            ("Studio", STUDIO_BADGE_BG, ACCENT_GREEN)
                                        } else {
                                            ("Vanilla", VANILLA_BADGE_BG, TEXT_MUTED)
                                        };
                                        egui::Frame::new()
                                            .fill(tag_bg)
                                            .corner_radius(CornerRadius::same(4))
                                            .inner_margin(egui::Margin::symmetric(5, 1))
                                            .show(ui, |ui| {
                                                ui.label(
                                                    RichText::new(tag_text)
                                                        .small()
                                                        .strong()
                                                        .color(tag_fg),
                                                );
                                            });
                                    });
                                });

                                ui.horizontal(|ui| {
                                    let sub_max_w = (ui.available_width() - 72.0).max(60.0);
                                    let sub_resp = ui.add_sized(
                                        Vec2::new(sub_max_w, 15.0),
                                        egui::Label::new(
                                            RichText::new(project.template.subtitle())
                                                .small()
                                                .color(TEXT_MUTED),
                                        )
                                        .truncate()
                                        .sense(egui::Sense::click()),
                                    );
                                    if sub_resp.clicked() && !is_active {
                                        action = Some(WorldProjectAction::OpenProject(
                                            project.id.clone(),
                                        ));
                                    }
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        ui.label(
                                            RichText::new(project.template.badge())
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

    // --- 3. New World Project Creator ---
    ui.add_space(4.0);
    ui.label(RichText::new("New World Project").strong().size(14.0));

    egui::Frame::new()
        .fill(SURFACE_CARD)
        .corner_radius(CornerRadius::same(6))
        .stroke(Stroke::new(1.0, BORDER_MUTED))
        .inner_margin(egui::Margin::same(8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());

            // Template selector cards
            ui.label(RichText::new("Template").size(12.0).color(TEXT_MUTED));
            ui.horizontal_wrapped(|ui| {
                for kind in WorldTemplateKind::ALL {
                    let selected = draft.template_kind == kind;
                    let btn = egui::Button::new(
                        RichText::new(kind.label())
                            .size(11.5)
                            .color(if selected {
                                Color32::WHITE
                            } else {
                                Color32::from_rgb(0xCF, 0xD5, 0xDF)
                            }),
                    )
                    .fill(if selected {
                        SELECTED_FILL
                    } else {
                        SURFACE_DARK
                    })
                    .stroke(if selected {
                        Stroke::new(1.2, ACCENT_GREEN)
                    } else {
                        Stroke::new(1.0, BORDER_MUTED)
                    })
                    .corner_radius(CornerRadius::same(6));
                    if ui.add(btn).clicked() {
                        draft.template_kind = kind;
                    }
                }
            });
            ui.label(
                RichText::new(draft.template_kind.description())
                    .small()
                    .color(TEXT_MUTED),
            );

            ui.add_space(4.0);

            if draft.template_kind == WorldTemplateKind::McaImport {
                ui.label(
                    RichText::new("Existing Save or .mca Path")
                        .size(12.0)
                        .color(TEXT_MUTED),
                );
                ui.add_sized(
                    Vec2::new(ui.available_width(), 24.0),
                    egui::TextEdit::singleline(&mut draft.mca_path)
                        .hint_text("Path to saves/<world> or region.mca..."),
                );
            } else {
                // World Project Name
                ui.label(RichText::new("Project Name").size(12.0).color(TEXT_MUTED));
                ui.add_sized(
                    Vec2::new(ui.available_width(), 24.0),
                    egui::TextEdit::singleline(&mut draft.display_name)
                        .hint_text("My Minecraft Project"),
                );

                ui.add_space(4.0);

                // Seed input + Randomize button
                ui.label(RichText::new("World Seed").size(12.0).color(TEXT_MUTED));
                ui.horizontal(|ui| {
                    let edit_w = (ui.available_width() - 82.0).max(80.0);
                    ui.add_sized(
                        Vec2::new(edit_w, 24.0),
                        egui::TextEdit::singleline(&mut draft.seed_input)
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
                        draft.randomize_seed();
                    }
                });
                let resolved_seed = draft.resolved_seed();
                if draft.seed_input.trim().parse::<i64>().is_err() {
                    ui.label(
                        RichText::new(format!("Resolved seed: {resolved_seed}"))
                            .small()
                            .color(TEXT_MUTED),
                    );
                }

                ui.add_space(4.0);

                // Template-specific controls
                match draft.template_kind {
                    WorldTemplateKind::VanillaOverworld => {
                        ui.checkbox(&mut draft.structures, "Generate Structures (villages, temples)");
                    }
                    WorldTemplateKind::Superflat => {
                        ui.label(
                            RichText::new("Superflat Preset")
                                .size(12.0)
                                .color(TEXT_MUTED),
                        );
                        ui.add_sized(
                            Vec2::new(ui.available_width(), 24.0),
                            egui::TextEdit::singleline(&mut draft.superflat_preset)
                                .hint_text(DEFAULT_SUPERFLAT_PRESET),
                        );
                        ui.checkbox(&mut draft.structures, "Generate Structures");
                    }
                    WorldTemplateKind::EmptyVoid => {
                        ui.checkbox(
                            &mut draft.starter_platform,
                            "Place Starter Platform at (0, 64, 0)",
                        );
                    }
                    WorldTemplateKind::FloatingIslands => {
                        ui.checkbox(
                            &mut draft.single_island_in_void,
                            "Single Studio Sky-Island in Void",
                        );
                    }
                    WorldTemplateKind::McaImport => {}
                }

                ui.add_space(4.0);

                // Common Creative / Editor Staging toggles
                ui.checkbox(&mut draft.creative, "Creative Mode");
                ui.checkbox(
                    &mut draft.freeze_time_and_weather,
                    "Freeze Daylight & Weather (Studio Staging)",
                );
            }

            ui.add_space(6.0);

            // Primary CTA
            let is_import = draft.template_kind == WorldTemplateKind::McaImport;
            let cta_label = if is_import {
                "Import & Open World"
            } else {
                "Create & Open World"
            };
            let cta_enabled = !is_import || !draft.mca_path.trim().is_empty();
            let cta_btn = egui::Button::new(
                RichText::new(cta_label)
                    .strong()
                    .color(Color32::from_rgb(0x10, 0x18, 0x0C)),
            )
            .fill(ACCENT_GREEN)
            .corner_radius(CornerRadius::same(6));

            if ui
                .add_enabled_ui(cta_enabled, |ui| {
                    ui.add_sized(Vec2::new(ui.available_width(), 30.0), cta_btn)
                })
                .inner
                .clicked()
            {
                if is_import {
                    action = Some(WorldProjectAction::ImportMca(PathBuf::from(
                        draft.mca_path.trim(),
                    )));
                } else {
                    action = Some(WorldProjectAction::CreateProject(draft.build_project()));
                }
            }
        });

    action
}
