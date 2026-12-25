//! Horizon World-as-Project panel (`egui 0.38`) for the Build workspace dock.

use crate::scenes::{
    DEFAULT_SUPERFLAT_PRESET, ShowcasePreset, WorldProject, WorldProjectManager, WorldTemplate,
    WorldTemplateKind, sanitize_folder_name,
};
use crate::seed_from_text;
use egui::{Align, Color32, CornerRadius, Layout, RichText, ScrollArea, Stroke, Ui, Vec2};
use std::collections::HashSet;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};
use studio_ui_kit::tokens::{
    ACCENT_GREEN, ACCENT_GREEN_FILL, ACCENT_GREEN_SOLID_BG, BG_SURFACE, BG_VOID, BORDER_SUBTLE,
    CHIP_RADIUS_U8, CORNER_RADIUS_U8, TEXT_MUTED, TEXT_PRIMARY, TEXT_SECONDARY,
};
use studio_ui_kit::widgets::{
    ButtonRole, PillTone, card_frame, collapsible_section, empty_state_card, search_filter_bar,
    status_pill, styled_button,
};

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

/// Identifies whether a saved Horizon world folder corresponds to one of the 8 built-in
/// Studio Showcase experiences so it can be cleanly tagged instead of duplicated.
fn matching_showcase_preset(project: &WorldProject) -> Option<ShowcasePreset> {
    let folder = project.folder_name.trim().to_ascii_lowercase();
    let id = project.id.trim().to_ascii_lowercase();
    let stripped_folder = folder.strip_prefix("showcase_").unwrap_or(&folder);
    let stripped_id = id.strip_prefix("showcase_").unwrap_or(&id);

    ShowcasePreset::ALL.into_iter().find(|preset| {
        let pid = preset.id();
        let pfolder = preset.folder_name();
        folder == pfolder
            || folder == pid
            || stripped_folder == pid
            || id == pfolder
            || id == pid
            || stripped_id == pid
    })
}

/// Renders the "World = Project" panel with a crisp Active World summary card, a deduplicated
/// `My Worlds` list (tagging built-in showcase saves with a subtle `Showcase` pill), and
/// collapsed `Quick Showcase Launch` + `New World Project` accordions.
pub fn world_projects_panel(
    ui: &mut Ui,
    manager: &mut WorldProjectManager,
    draft: &mut NewWorldProjectDraft,
) -> Option<WorldProjectAction> {
    let mut action: Option<WorldProjectAction> = None;

    ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);

    // --- 1. Header + Active World Summary Card ---
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("World Projects")
                .strong()
                .size(13.5)
                .color(TEXT_PRIMARY),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if manager.active_project().is_some()
                && styled_button(ui, "Close", ButtonRole::Secondary)
                    .on_hover_text("Close the active Horizon world")
                    .clicked()
            {
                action = Some(WorldProjectAction::CloseWorld);
            }
            if styled_button(ui, "Refresh", ButtonRole::Secondary)
                .on_hover_text("Rescan Horizon saves/ folder for worlds")
                .clicked()
            {
                action = Some(WorldProjectAction::RefreshProjects);
            }
        });
    });

    if let Some(active) = manager.active_project() {
        let is_showcase = matching_showcase_preset(active).is_some();
        egui::Frame::new()
            .fill(ACCENT_GREEN_FILL)
            .corner_radius(CornerRadius::same(CORNER_RADIUS_U8))
            .stroke(Stroke::new(1.2, ACCENT_GREEN))
            .inner_margin(egui::Margin::symmetric(8, 6))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    status_pill(ui, "Active", PillTone::Success);
                    ui.add(
                        egui::Label::new(
                            RichText::new(&active.display_name)
                                .strong()
                                .size(12.5)
                                .color(Color32::WHITE),
                        )
                        .truncate(),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if active.has_studio_dir {
                            status_pill(ui, "Studio", PillTone::Success);
                        } else {
                            status_pill(ui, "Vanilla", PillTone::Neutral);
                        }
                        if is_showcase {
                            status_pill(ui, "Showcase", PillTone::Info);
                        }
                    });
                });
                ui.label(
                    RichText::new(format!(
                        "saves/{} · {}",
                        active.folder_name,
                        active.template.subtitle()
                    ))
                    .small()
                    .color(TEXT_SECONDARY),
                );
            });
    }

    // --- 2. Deduplicated My Worlds List ---
    let mut deduped_indices: Vec<usize> = Vec::with_capacity(manager.projects.len());
    let mut seen_keys: HashSet<String> = HashSet::with_capacity(manager.projects.len());
    // Reserve the active project's canonical folder key first if valid so the active entry always wins
    if let Some(active) = manager.active_project() {
        let key = active.folder_name.trim().to_ascii_lowercase();
        seen_keys.insert(key);
        deduped_indices.push(manager.active);
    }
    for (idx, project) in manager.projects.iter().enumerate() {
        if Some(idx) == manager.active_project().map(|_| manager.active) {
            continue;
        }
        let key = project.folder_name.trim().to_ascii_lowercase();
        if seen_keys.insert(key) {
            deduped_indices.push(idx);
        }
    }
    // Preserve original display ordering while keeping deduplication deterministic
    deduped_indices.sort_unstable();

    let search_id = ui.scope_id().with("world_projects_search_query");
    let mut search_query = ui
        .data(|d| d.get_temp::<String>(search_id))
        .unwrap_or_default();

    ui.horizontal(|ui| {
        ui.label(
            RichText::new("My Worlds")
                .strong()
                .size(12.5)
                .color(TEXT_PRIMARY),
        );
        status_pill(ui, &deduped_indices.len().to_string(), PillTone::Neutral);
    });

    if !deduped_indices.is_empty() {
        let _ = search_filter_bar(ui, &mut search_query, "Filter saved worlds...");
    }

    let needle = search_query.trim().to_ascii_lowercase();
    let visible_indices: Vec<usize> = deduped_indices
        .iter()
        .copied()
        .filter(|&idx| {
            if needle.is_empty() {
                return true;
            }
            let p = &manager.projects[idx];
            p.display_name.to_ascii_lowercase().contains(&needle)
                || p.folder_name.to_ascii_lowercase().contains(&needle)
                || p.template.badge().to_ascii_lowercase().contains(&needle)
        })
        .collect();

    ui.data_mut(|d| d.insert_temp(search_id, search_query));

    if manager.projects.is_empty() {
        empty_state_card(
            ui,
            "No Horizon Worlds Found",
            "Create a new world project below or launch one of the curated showcases.",
            None,
        );
    } else if visible_indices.is_empty() {
        empty_state_card(
            ui,
            "No Matching Worlds",
            "Try a different search term or clear the filter above.",
            None,
        );
    } else {
        egui::Frame::new()
            .fill(BG_VOID)
            .corner_radius(CornerRadius::same(CORNER_RADIUS_U8))
            .stroke(Stroke::new(1.0, BORDER_SUBTLE))
            .inner_margin(egui::Margin::same(6))
            .show(ui, |ui| {
                ScrollArea::vertical()
                    .id_salt("studio_world_projects_list")
                    .max_height(240.0)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        for idx in visible_indices {
                            let project = &manager.projects[idx];
                            let is_active = idx == manager.active;
                            let is_showcase = matching_showcase_preset(project).is_some();
                            let fill = if is_active {
                                ACCENT_GREEN_FILL
                            } else {
                                BG_SURFACE
                            };
                            let stroke = if is_active {
                                Stroke::new(1.3, ACCENT_GREEN)
                            } else {
                                Stroke::new(1.0, BORDER_SUBTLE)
                            };

                            egui::Frame::new()
                                .fill(fill)
                                .corner_radius(CornerRadius::same(CORNER_RADIUS_U8))
                                .stroke(stroke)
                                .inner_margin(egui::Margin::symmetric(8, 6))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.horizontal(|ui| {
                                        let pills_reserve = if is_showcase { 118.0 } else { 62.0 };
                                        let title_max_w =
                                            (ui.available_width() - pills_reserve).max(60.0);
                                        let title_resp = ui.add_sized(
                                            Vec2::new(title_max_w, 18.0),
                                            egui::Label::new(
                                                RichText::new(&project.display_name)
                                                    .strong()
                                                    .size(12.0)
                                                    .color(if is_active {
                                                        Color32::WHITE
                                                    } else {
                                                        TEXT_PRIMARY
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
                                            if project.has_studio_dir {
                                                status_pill(ui, "Studio", PillTone::Success);
                                            } else {
                                                status_pill(ui, "Vanilla", PillTone::Neutral);
                                            }
                                            if is_showcase {
                                                status_pill(ui, "Showcase", PillTone::Info);
                                            }
                                        });
                                    });

                                    ui.horizontal(|ui| {
                                        let sub_max_w = (ui.available_width() - 68.0).max(56.0);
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
    }

    // --- 3. Collapsed Quick Showcase Launch (full Welcome & Showcase Hub opens via Ctrl+O) ---
    collapsible_section(
        ui,
        "world_projects_quick_showcase",
        "Quick Showcase Launch",
        Some(("12", PillTone::Info)),
        false,
        |ui| {
            egui::Frame::new()
                .fill(BG_VOID)
                .corner_radius(CornerRadius::same(CORNER_RADIUS_U8))
                .stroke(Stroke::new(1.0, BORDER_SUBTLE))
                .inner_margin(egui::Margin::same(6))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    for preset in ShowcasePreset::ALL {
                        let tone = match preset {
                            ShowcasePreset::AnimationSandbox
                            | ShowcasePreset::SideScroller2D
                            | ShowcasePreset::MinecraftDungeons => PillTone::Warn,
                            ShowcasePreset::NarrativeAdventure
                            | ShowcasePreset::RiverfrontFishing
                            | ShowcasePreset::CaveFallShort => PillTone::Info,
                            ShowcasePreset::ForestHorror => PillTone::Danger,
                            ShowcasePreset::MinecraftSurfer
                            | ShowcasePreset::EmeraldValeRpg
                            | ShowcasePreset::MinecraftSurvivors
                            | ShowcasePreset::BlockSims
                            | ShowcasePreset::WheelieSkyBalance => PillTone::Success,
                            ShowcasePreset::DoomcraftFps => PillTone::Danger,
                        };

                        card_frame()
                            .inner_margin(egui::Margin::symmetric(8, 5))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    status_pill(ui, preset.badge(), tone);
                                    let title_w = (ui.available_width() - 62.0).max(48.0);
                                    let title_resp = ui.add_sized(
                                        Vec2::new(title_w, 18.0),
                                        egui::Label::new(
                                            RichText::new(preset.label())
                                                .strong()
                                                .size(12.0)
                                                .color(TEXT_PRIMARY),
                                        )
                                        .truncate()
                                        .sense(egui::Sense::click()),
                                    );
                                    if title_resp.clicked() {
                                        action = Some(WorldProjectAction::LaunchShowcase(preset));
                                    }
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        if styled_button(ui, "Launch", ButtonRole::Secondary)
                                            .clicked()
                                        {
                                            action =
                                                Some(WorldProjectAction::LaunchShowcase(preset));
                                        }
                                    });
                                });
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(preset.subtitle()).small().color(TEXT_MUTED),
                                    )
                                    .truncate(),
                                );
                            });
                    }
                });
        },
    );

    // --- 4. Collapsed New World Project Creator (open by default only when no worlds exist) ---
    collapsible_section(
        ui,
        "world_projects_new_world",
        "New World Project",
        None,
        manager.projects.is_empty(),
        |ui| {
            card_frame().show(ui, |ui| {
                ui.set_width(ui.available_width());

                // Template selector chips
                ui.label(RichText::new("Template").size(11.5).color(TEXT_SECONDARY));
                ui.horizontal_wrapped(|ui| {
                    for kind in WorldTemplateKind::ALL {
                        let selected = draft.template_kind == kind;
                        let btn = egui::Button::new(RichText::new(kind.label()).size(11.5).color(
                            if selected {
                                Color32::WHITE
                            } else {
                                TEXT_SECONDARY
                            },
                        ))
                        .fill(if selected {
                            ACCENT_GREEN_SOLID_BG
                        } else {
                            BG_VOID
                        })
                        .stroke(if selected {
                            Stroke::new(1.2, ACCENT_GREEN)
                        } else {
                            Stroke::new(1.0, BORDER_SUBTLE)
                        })
                        .corner_radius(CornerRadius::same(CHIP_RADIUS_U8));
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
                            .size(11.5)
                            .color(TEXT_SECONDARY),
                    );
                    ui.add_sized(
                        Vec2::new(ui.available_width(), 24.0),
                        egui::TextEdit::singleline(&mut draft.mca_path)
                            .hint_text("Path to saves/<world> or region.mca..."),
                    );
                } else {
                    // World Project Name
                    ui.label(
                        RichText::new("Project Name")
                            .size(11.5)
                            .color(TEXT_SECONDARY),
                    );
                    ui.add_sized(
                        Vec2::new(ui.available_width(), 24.0),
                        egui::TextEdit::singleline(&mut draft.display_name)
                            .hint_text("My Minecraft Project"),
                    );

                    ui.add_space(4.0);

                    // Seed input + Randomize button
                    ui.label(RichText::new("World Seed").size(11.5).color(TEXT_SECONDARY));
                    ui.horizontal(|ui| {
                        let edit_w = (ui.available_width() - 82.0).max(80.0);
                        ui.add_sized(
                            Vec2::new(edit_w, 24.0),
                            egui::TextEdit::singleline(&mut draft.seed_input)
                                .hint_text("Number or text seed..."),
                        );
                        if styled_button(ui, "Randomize", ButtonRole::Secondary).clicked() {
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
                            ui.checkbox(
                                &mut draft.structures,
                                "Generate Structures (villages, temples)",
                            );
                        }
                        WorldTemplateKind::Superflat => {
                            ui.label(
                                RichText::new("Superflat Preset")
                                    .size(11.5)
                                    .color(TEXT_SECONDARY),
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

                if ui
                    .add_enabled_ui(cta_enabled, |ui| {
                        ui.allocate_ui_with_layout(
                            Vec2::new(ui.available_width(), 28.0),
                            Layout::centered_and_justified(egui::Direction::LeftToRight),
                            |ui| styled_button(ui, cta_label, ButtonRole::Primary),
                        )
                        .inner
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
        },
    );

    action
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn showcase_matcher_identifies_all_builtin_showcase_folders() {
        for preset in ShowcasePreset::ALL {
            let mut proj = WorldProject::new(preset.label(), WorldTemplate::default());
            proj.folder_name = preset.folder_name().to_owned();
            proj.id = preset.folder_name().to_owned();
            assert_eq!(matching_showcase_preset(&proj), Some(preset));

            proj.folder_name = preset.id().to_owned();
            proj.id = preset.id().to_owned();
            assert_eq!(matching_showcase_preset(&proj), Some(preset));
        }

        let custom = WorldProject::new("My Custom Kingdom", WorldTemplate::default());
        assert_eq!(matching_showcase_preset(&custom), None);
    }

    #[test]
    fn world_projects_panel_handles_empty_and_deduplicated_showcase_worlds() {
        let ctx = egui::Context::default();
        let mut mgr = WorldProjectManager::default();
        let mut draft = NewWorldProjectDraft::default();

        // Empty state renders cleanly
        let mut out_empty = ctx.run_ui(egui::RawInput::default(), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                ui.set_min_size(Vec2::new(260.0, 640.0));
                assert!(world_projects_panel(ui, &mut mgr, &mut draft).is_none());
            });
        });
        out_empty.textures_delta.clear();

        // Populated with showcase + duplicate folder (including BlockSims, Pine Hollow, Survivors & Minecraft Dungeons) renders cleanly
        assert_eq!(ShowcasePreset::ALL.len(), 12);
        let mut sims = WorldProject::new("BlockSims — Suburban Life", WorldTemplate::default());
        sims.folder_name = "blocksims_suburban".to_owned();
        sims.id = "blocksims_suburban".to_owned();
        assert_eq!(
            matching_showcase_preset(&sims),
            Some(ShowcasePreset::BlockSims)
        );
        let mut survivors =
            WorldProject::new("MCBOX Survivors — Overworld Horde", WorldTemplate::default());
        survivors.folder_name = "mcbox_survivors".to_owned();
        survivors.id = "mcbox_survivors".to_owned();
        assert_eq!(
            matching_showcase_preset(&survivors),
            Some(ShowcasePreset::MinecraftSurvivors)
        );
        let mut horror = WorldProject::new("Pine Hollow — 1st-Person Horror", WorldTemplate::default());
        horror.folder_name = "pine_hollow_horror".to_owned();
        horror.id = "pine_hollow_horror".to_owned();
        assert_eq!(
            matching_showcase_preset(&horror),
            Some(ShowcasePreset::ForestHorror)
        );
        let mut rpg = WorldProject::new("Emerald Vale RPG", WorldTemplate::default());
        rpg.folder_name = "emerald_vale_rpg".to_owned();
        rpg.id = "emerald_vale_rpg".to_owned();
        let mut rpg_dup = rpg.clone();
        rpg_dup.id = "emerald_vale_rpg_copy".to_owned();
        let mut dungeons = WorldProject::new("Minecraft Dungeons — Creeper Woods", WorldTemplate::default());
        dungeons.folder_name = "minecraft_dungeons".to_owned();
        dungeons.id = "minecraft_dungeons".to_owned();
        assert_eq!(
            matching_showcase_preset(&dungeons),
            Some(ShowcasePreset::MinecraftDungeons)
        );
        let mut dungeons_dup = dungeons.clone();
        dungeons_dup.id = "minecraft_dungeons_dup".to_owned();
        mgr.sync_from_disk_list(vec![rpg, rpg_dup, dungeons, dungeons_dup]);

        let mut out_pop = ctx.run_ui(egui::RawInput::default(), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                ui.set_min_size(Vec2::new(260.0, 640.0));
                assert!(world_projects_panel(ui, &mut mgr, &mut draft).is_none());
            });
        });
        out_pop.textures_delta.clear();
    }
}
