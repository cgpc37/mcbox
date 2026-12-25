//! 3-Tab Welcome, Project & Showcase Hub modal (`Ctrl+O`).
//!
//! - Tab 0 (`Showcases`): 2-column grid of all 9 flagship showcases with Genre pill,
//!   `Open in Editor` (Secondary) and `Play Standalone` (Primary) buttons, plus collapsed
//!   legacy `.mcstudio.json` templates.
//! - Tab 1 (`My Worlds`): Deduplicated list of Horizon worlds with `Active` / `Studio` / `Vanilla`
//!   pills and `Open`, `Refresh`, and `Close Active World` actions.
//! - Tab 2 (`New World / Import`): Reuses `state.new_world_draft` for native world creation
//!   and `.mca` save import.

use super::theme::{
    self, ButtonRole, PillTone, card_frame, collapsible_section, empty_state_card, icon_button,
    paint_close_x, paint_play, status_pill, styled_button,
};
use super::viewport_overlays::draw_isometric_block_icon;
use super::{StudioCommand, StudioShowcaseKind, StudioState};
use egui::{
    Align, Color32, CornerRadius, FontId, Frame, Id, Key, Layout, Margin, Modifiers, Order, Pos2,
    Rect, RichText, ScrollArea, Sense, Stroke, StrokeKind, Vec2,
};
use std::collections::HashSet;
use std::path::PathBuf;
use studio_world::scenes::DEFAULT_SUPERFLAT_PRESET;
use studio_world::{ShowcasePreset, WorldProject, WorldTemplateKind, sanitize_folder_name};

struct ShowcaseCardMeta {
    kind: StudioShowcaseKind,
    title: &'static str,
    genre: &'static str,
    tone: PillTone,
    description: &'static str,
}

const FLAGSHIP_SHOWCASES: [ShowcaseCardMeta; 13] = [
    ShowcaseCardMeta {
        kind: StudioShowcaseKind::WheelieSkyBalance,
        title: "MCBOX Wheelie — Sky Balance",
        genre: "Sky Physics",
        tone: PillTone::Info,
        description: "Balance an articulated Minecraft rider atop a carved wooden WHEELIE wheel high above the clouds across 90° curved bridges, rotating discs & swinging oak pendulums.",
    },
    ShowcaseCardMeta {
        kind: StudioShowcaseKind::BlockSims,
        title: "BlockSims — Suburban Life",
        genre: "Life Sim",
        tone: PillTone::Success,
        description: "2-story American suburban house with free isometric camera, live 1F/2F/Roof cutaway walls, Radial Pie Menu, 6 Needs, Steve & Alex, and spinning 3D Plumbob.",
    },
    ShowcaseCardMeta {
        kind: StudioShowcaseKind::MinecraftSurvivors,
        title: "MCBOX Survivors",
        genre: "Overworld Horde",
        tone: PillTone::Success,
        description: "Megabonk / Vampire Survivors wave survival: 10 auto-weapons, Wind Charge Mace air-slams, 3-card Level-Up, chests & Warden Champions.",
    },
    ShowcaseCardMeta {
        kind: StudioShowcaseKind::ForestHorror,
        title: "Pine Hollow",
        genre: "1st-Person Horror",
        tone: PillTone::Danger,
        description: "2-story forest house & attic, Blockbench car/boxes/glitch entity, 1st-person carry & jumpscare.",
    },
    ShowcaseCardMeta {
        kind: StudioShowcaseKind::CaveFallShort,
        title: "The Sign in the Dark",
        genre: "3D Cinema Short",
        tone: PillTone::Info,
        description: "4-shot Steve animation: sad-face sign zoom, breaking floor & slow-mo dark cave spotlight fall.",
    },
    ShowcaseCardMeta {
        kind: StudioShowcaseKind::MinecraftDungeons,
        title: "Minecraft Dungeons",
        genre: "Isometric ARPG",
        tone: PillTone::Warn,
        description: "Diablo-style isometric combat, 3 artifacts, loot rarities, Camp NPCs & Redstone Golem boss.",
    },
    ShowcaseCardMeta {
        kind: StudioShowcaseKind::EmeraldValeRpg,
        title: "Emerald Vale RPG",
        genre: "RPG",
        tone: PillTone::Success,
        description: "Data-driven quests, Villager NPCs, shop economy, cutscenes & crypt portals.",
    },
    ShowcaseCardMeta {
        kind: StudioShowcaseKind::SideScroller2D,
        title: "Emerald Kingdom 2D",
        genre: "2D Platformer",
        tone: PillTone::Warn,
        description: "Orthographic Mario-style level with lucky blocks, mobs & retro CRT shaders.",
    },
    ShowcaseCardMeta {
        kind: StudioShowcaseKind::MinecraftSurfer,
        title: "Minecraft Surfer",
        genre: "Arcade",
        tone: PillTone::Info,
        description: "Infinite 3-lane obstacle runner with Warden chaser & custom title menu.",
    },
    ShowcaseCardMeta {
        kind: StudioShowcaseKind::DoomcraftFps,
        title: "DOOMCRAFT: Deep Dark",
        genre: "FPS",
        tone: PillTone::Danger,
        description: "Classic DOOM-inspired arena with 4 weapons, hostile waves & Warden boss.",
    },
    ShowcaseCardMeta {
        kind: StudioShowcaseKind::RiverfrontFishing,
        title: "Riverfront Fishing",
        genre: "Cozy",
        tone: PillTone::Info,
        description: "Scenic river dock, over-shoulder camera & Stardew-style fishing minigame.",
    },
    ShowcaseCardMeta {
        kind: StudioShowcaseKind::NarrativeAdventure,
        title: "Narrative Adventure",
        genre: "Story",
        tone: PillTone::Info,
        description: "Hand-built shrine with branching Twine dialogues, triggers & camera cuts.",
    },
    ShowcaseCardMeta {
        kind: StudioShowcaseKind::AnimationSandbox,
        title: "Animation Sandbox",
        genre: "Cinema",
        tone: PillTone::Warn,
        description: "Flat staging floor with 3-point volumetric lights & rigged animated actors.",
    },
];

/// Deduplicated world entry for the `My Worlds` tab.
#[derive(Clone, Debug)]
pub struct DeduplicatedWorldEntry {
    pub project: WorldProject,
    pub is_active: bool,
    pub is_showcase_folder: bool,
}

/// Returns deduplicated Horizon worlds from `state.world_projects`, collapsing duplicate
/// folder names / IDs while always prioritizing the currently active world.
pub fn deduplicated_worlds(state: &StudioState) -> Vec<DeduplicatedWorldEntry> {
    let active_idx = state.world_projects.active;
    let active_folder_tel = if state.telemetry.in_world {
        state.telemetry.world_folder.trim().to_ascii_lowercase()
    } else {
        String::new()
    };

    let showcase_folders: HashSet<&'static str> = ShowcasePreset::ALL
        .iter()
        .map(|p| p.folder_name())
        .collect();

    // First pass: identify canonical active entry index if present
    let mut order: Vec<usize> = Vec::with_capacity(state.world_projects.projects.len());
    if active_idx < state.world_projects.projects.len() {
        order.push(active_idx);
    }
    for idx in 0..state.world_projects.projects.len() {
        if idx != active_idx {
            order.push(idx);
        }
    }

    let mut seen_keys: HashSet<String> = HashSet::new();
    let mut result: Vec<DeduplicatedWorldEntry> = Vec::new();

    for idx in order {
        let proj = &state.world_projects.projects[idx];
        let folder_key = proj.folder_name.trim().to_ascii_lowercase();
        let id_key = proj.id.trim().to_ascii_lowercase();
        let dedup_key = if !folder_key.is_empty() {
            folder_key.clone()
        } else {
            id_key
        };
        if !seen_keys.insert(dedup_key) {
            continue;
        }
        let is_active = (state.telemetry.in_world && !active_folder_tel.is_empty() && folder_key == active_folder_tel)
            || (idx == active_idx && state.world_projects.active_project().is_some());
        let is_showcase_folder = showcase_folders.contains(folder_key.as_str());
        result.push(DeduplicatedWorldEntry {
            project: proj.clone(),
            is_active,
            is_showcase_folder,
        });
    }

    result
}

/// Renders the 3-tab Project & Showcase Hub modal (`Showcases` / `My Worlds` / `New World / Import`)
/// when `state.world_hub_open` is set.
pub fn draw_world_hub(state: &mut StudioState, ctx: &egui::Context) {
    if !state.world_hub_open {
        return;
    }

    if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
        state.world_hub_open = false;
        return;
    }

    let screen = ctx.content_rect();

    // Dimmed full-screen backdrop; clicking outside modal closes the hub
    let backdrop_clicked = egui::Area::new(Id::unique("studio_world_hub_backdrop"))
        .order(Order::Foreground)
        .fixed_pos(screen.min)
        .interactable(true)
        .show(ctx, |ui| {
            let (rect, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
            ui.painter()
                .rect_filled(rect, 0.0, Color32::from_rgba_unmultiplied(8, 10, 14, 165));
            resp.clicked()
        })
        .inner;

    if backdrop_clicked {
        state.world_hub_open = false;
        return;
    }

    let modal_w = 820.0f32.min((screen.width() - 32.0).max(360.0));
    let modal_h = 620.0f32.min((screen.height() - 48.0).max(320.0));
    let modal_pos = Pos2::new(
        screen.center().x - modal_w * 0.5,
        screen.center().y - modal_h * 0.5,
    );

    let worlds = deduplicated_worlds(state);
    let world_count = worlds.len();
    let mut close_requested = false;

    let area_resp = egui::Area::new(Id::unique("studio_world_hub_modal"))
        .order(Order::Foreground)
        .fixed_pos(modal_pos)
        .interactable(true)
        .show(ctx, |ui| {
            Frame::new()
                .fill(theme::BG_PANEL)
                .stroke(Stroke::new(1.2, theme::BORDER_STRONG))
                .corner_radius(CornerRadius::same(theme::CORNER_RADIUS_U8))
                .inner_margin(Margin::same(14))
                .shadow(egui::Shadow {
                    offset: [0, 10],
                    blur: 28,
                    spread: 0,
                    color: Color32::from_rgba_unmultiplied(0, 0, 0, 155),
                })
                .show(ui, |ui| {
                    let inner_w = (modal_w - 28.0).max(300.0);
                    let inner_h = (modal_h - 28.0).max(260.0);
                    ui.set_width(inner_w);
                    ui.set_min_height(inner_h);
                    ui.set_max_height(inner_h);
                    ui.spacing_mut().item_spacing.y = 10.0;

                    // --- Header: Grass Emblem + Title + Show on Bare Startup + Vector Close X ---
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        let (logo_rect, _) =
                            ui.allocate_exact_size(Vec2::splat(20.0), Sense::hover());
                        draw_isometric_block_icon(
                            ui.painter(),
                            logo_rect,
                            "minecraft:grass_block",
                        );
                        ui.label(
                            RichText::new("Project & Showcase Hub")
                                .strong()
                                .size(15.0)
                                .color(theme::TEXT_PRIMARY),
                        );

                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 10.0;
                            if icon_button(
                                ui,
                                22.0,
                                false,
                                true,
                                "Close Project Hub (Esc)",
                                paint_close_x,
                            )
                            .clicked()
                            {
                                close_requested = true;
                            }
                            ui.checkbox(
                                &mut state.show_welcome_on_startup,
                                RichText::new("Show on bare startup")
                                    .size(11.5)
                                    .color(theme::TEXT_SECONDARY),
                            )
                            .on_hover_text(
                                "Automatically show this Welcome Hub when launching MC Rust Studio without CLI project flags",
                            );
                        });
                    });

                    // --- 3-Tab Segmented Switcher ---
                    draw_hub_tab_bar(&mut state.world_hub_tab, world_count, ui);

                    // --- Scrollable Tab Body ---
                    let body_h = (inner_h - 86.0).max(160.0);
                    ScrollArea::vertical()
                        .id_salt(("studio_world_hub_body", state.world_hub_tab))
                        .max_height(body_h)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.set_width((inner_w - 8.0).max(280.0));
                            match state.world_hub_tab {
                                0 => {
                                    if draw_showcases_tab(state, ui) {
                                        close_requested = true;
                                    }
                                }
                                1 => {
                                    if draw_my_worlds_tab(state, &worlds, ui) {
                                        close_requested = true;
                                    }
                                }
                                _ => {
                                    if draw_new_world_tab(state, ui) {
                                        close_requested = true;
                                    }
                                }
                            }
                            ui.add_space(6.0);
                        });
                });
        });

    ctx.move_to_top(area_resp.response.layer_id);

    if close_requested {
        state.world_hub_open = false;
    }
}

fn draw_hub_tab_bar(active_tab: &mut u8, world_count: usize, ui: &mut egui::Ui) {
    let worlds_label = if world_count > 0 {
        format!("My Worlds ({world_count})")
    } else {
        "My Worlds".to_string()
    };

    Frame::new()
        .fill(theme::BG_VOID)
        .stroke(Stroke::new(1.0, theme::BORDER_SUBTLE))
        .corner_radius(CornerRadius::same(theme::CORNER_RADIUS_U8))
        .inner_margin(Margin::same(3))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                for (tab_idx, label) in [
                    (0u8, format!("Showcases ({})", FLAGSHIP_SHOWCASES.len())),
                    (1u8, worlds_label),
                    (2u8, "New World / Import".to_string()),
                ] {
                    let active = *active_tab == tab_idx;
                    let btn = egui::Button::new(
                        RichText::new(label)
                            .size(12.0)
                            .strong()
                            .color(if active {
                                Color32::WHITE
                            } else {
                                theme::TEXT_SECONDARY
                            }),
                    )
                    .fill(if active {
                        theme::ACCENT_GREEN_SOLID_BG
                    } else {
                        Color32::TRANSPARENT
                    })
                    .stroke(if active {
                        Stroke::new(1.0, theme::ACCENT_GREEN)
                    } else {
                        Stroke::NONE
                    })
                    .corner_radius(CornerRadius::same(theme::CHIP_RADIUS_U8))
                    .min_size(Vec2::new(124.0, 24.0));

                    if ui.add(btn).clicked() {
                        *active_tab = tab_idx;
                    }
                }
            });
        });
}

/// Tab 0: 2-column grid of all 9 flagship showcases + collapsed legacy templates section.
/// Returns `true` when an action should close the hub.
fn draw_showcases_tab(state: &mut StudioState, ui: &mut egui::Ui) -> bool {
    let mut should_close = false;
    ui.spacing_mut().item_spacing.y = 8.0;

    ui.label(
        RichText::new(
            "Launch a curated Horizon-native showcase directly in the Studio Editor or a clean Standalone Game Window.",
        )
        .size(11.5)
        .color(theme::TEXT_SECONDARY),
    );

    let mut launch_editor: Option<StudioShowcaseKind> = None;
    let mut launch_standalone: Option<StudioShowcaseKind> = None;

    for pair in FLAGSHIP_SHOWCASES.chunks(2) {
        ui.columns(2, |cols| {
            for (col_idx, meta) in pair.iter().enumerate() {
                let col_ui = &mut cols[col_idx];
                let is_active = state.active_showcase == Some(meta.kind);
                let mut frame = card_frame();
                if is_active {
                    frame = frame.stroke(Stroke::new(1.2, theme::ACCENT_GREEN));
                }
                frame.show(col_ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.spacing_mut().item_spacing.y = 6.0;

                    // Title + Genre Pill
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(meta.title)
                                .strong()
                                .size(13.0)
                                .color(theme::TEXT_PRIMARY),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let _ = status_pill(ui, meta.genre, meta.tone);
                            if is_active {
                                let _ = status_pill(ui, "Active", PillTone::Success);
                            }
                        });
                    });

                    // 1-line description
                    ui.add(
                        egui::Label::new(
                            RichText::new(meta.description)
                                .size(11.5)
                                .color(theme::TEXT_SECONDARY),
                        )
                        .wrap(),
                    );

                    // Action buttons: Open in Editor (Secondary) + Play Standalone (Primary w/ vector play icon)
                    ui.add_space(2.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        if styled_button(ui, "Open in Editor", ButtonRole::Secondary)
                            .on_hover_text(format!(
                                "Open {} inside MC Rust Studio Editor",
                                meta.title
                            ))
                            .clicked()
                        {
                            launch_editor = Some(meta.kind);
                        }
                        if draw_primary_play_button(
                            ui,
                            "Play Standalone",
                            &format!(
                                "Launch {} in a clean Standalone Game Window (zero Editor UI)",
                                meta.title
                            ),
                        )
                        .clicked()
                        {
                            launch_standalone = Some(meta.kind);
                        }
                    });
                });
            }
        });
    }

    if let Some(kind) = launch_editor {
        state
            .pending_commands
            .push(StudioCommand::LaunchShowcase(kind));
        state.push_event_log(format!(
            "[showcase] Opening {} in Editor",
            kind.short_label()
        ));
        state.status_message =
            format!("Opening Showcase in Editor: {}...", kind.short_label());
        should_close = true;
    } else if let Some(kind) = launch_standalone {
        state
            .pending_commands
            .push(StudioCommand::LaunchStandaloneWindow(Some(kind)));
        state.status_message = format!(
            "Launching {} in Standalone Game Window...",
            kind.short_label()
        );
        should_close = true;
    }

    ui.add_space(4.0);
    collapsible_section(
        ui,
        "world_hub_legacy_templates",
        "Legacy .mcstudio.json Templates",
        Some(("3", PillTone::Neutral)),
        false,
        |ui| {
            ui.spacing_mut().item_spacing.y = 5.0;
            for (title, desc, rel_path) in [
                (
                    "Mini-RPG: Ruins of Eldergrove",
                    "Classic script & dialogue RPG scene template",
                    "examples/experiences/mini_rpg.mcstudio.json",
                ),
                (
                    "Narrative: Whispering Cave",
                    "Branching NarrativeCraft / Ink story template",
                    "examples/experiences/narrative_cave.mcstudio.json",
                ),
                (
                    "Arcade: Subway Dash",
                    "Legacy 3-lane arcade runner scene template",
                    "examples/experiences/subway_surfer_mc.mcstudio.json",
                ),
            ] {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(title)
                            .strong()
                            .size(11.5)
                            .color(theme::TEXT_PRIMARY),
                    );
                    ui.label(RichText::new(desc).size(11.0).color(theme::TEXT_MUTED));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if styled_button(ui, "Open", ButtonRole::Secondary).clicked() {
                            state
                                .pending_commands
                                .push(StudioCommand::LoadExperience(PathBuf::from(rel_path)));
                            state.status_message = format!("Loading template {title}...");
                            should_close = true;
                        }
                    });
                });
            }
        },
    );

    should_close
}

fn draw_primary_play_button(
    ui: &mut egui::Ui,
    label: &str,
    tooltip: &str,
) -> egui::Response {
    let font = FontId::proportional(11.5);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font, Color32::WHITE);
    let icon_size = 10.0f32;
    let pad_x = 9.0f32;
    let gap = 5.0f32;
    let desired = Vec2::new(pad_x * 2.0 + icon_size + gap + galley.size().x, 24.0);
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());

    if ui.is_rect_visible(rect) {
        let hovered = resp.hovered();
        let fill = if hovered {
            Color32::from_rgb(48, 108, 44)
        } else {
            theme::ACCENT_GREEN_SOLID_BG
        };
        let painter = ui.painter();
        painter.rect(
            rect,
            CornerRadius::same(theme::CORNER_RADIUS_U8),
            fill,
            Stroke::new(1.0, theme::ACCENT_GREEN),
            StrokeKind::Inside,
        );
        let icon_rect = Rect::from_center_size(
            Pos2::new(rect.left() + pad_x + icon_size * 0.5, rect.center().y),
            Vec2::splat(icon_size),
        );
        paint_play(
            painter,
            icon_rect,
            if hovered {
                Color32::WHITE
            } else {
                theme::ACCENT_GREEN_BRIGHT
            },
        );
        painter.galley(
            Pos2::new(
                rect.left() + pad_x + icon_size + gap,
                rect.center().y - galley.size().y * 0.5,
            ),
            galley,
            Color32::WHITE,
        );
    }

    resp.on_hover_text(tooltip)
}

/// Tab 1: Deduplicated list of Horizon worlds (`saves/`) with Studio/Vanilla/Active pills
/// and Open / Refresh / Close Active World controls.
fn draw_my_worlds_tab(
    state: &mut StudioState,
    worlds: &[DeduplicatedWorldEntry],
    ui: &mut egui::Ui,
) -> bool {
    let mut should_close = false;
    ui.spacing_mut().item_spacing.y = 8.0;

    // Header actions bar
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(format!(
                "{} Horizon world{} discovered in saves/",
                worlds.len(),
                if worlds.len() == 1 { "" } else { "s" }
            ))
            .size(12.0)
            .color(theme::TEXT_SECONDARY),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            if (state.telemetry.in_world || state.world_projects.active_project().is_some())
                && styled_button(ui, "Close Active World", ButtonRole::Danger)
                    .on_hover_text("Unload the currently active Horizon world")
                    .clicked()
            {
                state.pending_commands.push(StudioCommand::CloseWorld);
                state.status_message = "Closing active Horizon world...".to_string();
                should_close = true;
            }
            if styled_button(ui, "Refresh", ButtonRole::Secondary)
                .on_hover_text("Rescan Horizon saves/ folder for worlds")
                .clicked()
            {
                state
                    .pending_commands
                    .push(StudioCommand::RefreshWorldProjects);
                state.status_message = "Refreshing Horizon saves/ world list...".to_string();
            }
        });
    });

    if worlds.is_empty() {
        if empty_state_card(
            ui,
            "No Horizon Worlds Found",
            "Create a fresh Minecraft 26.3 world or import an existing .mca save folder to begin building.",
            Some("Create New World"),
        ) {
            state.world_hub_tab = 2;
        }
        return should_close;
    }

    let mut open_project_id: Option<String> = None;

    for entry in worlds {
        let proj = &entry.project;
        let mut frame = card_frame();
        if entry.is_active {
            frame = frame.stroke(Stroke::new(1.2, theme::ACCENT_GREEN));
        }

        frame.show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 3.0;
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        ui.label(
                            RichText::new(&proj.display_name)
                                .strong()
                                .size(13.0)
                                .color(if entry.is_active {
                                    Color32::WHITE
                                } else {
                                    theme::TEXT_PRIMARY
                                }),
                        );
                        if entry.is_active {
                            let _ = status_pill(ui, "Active", PillTone::Success);
                        }
                        if proj.has_studio_dir {
                            let _ = status_pill(ui, "Studio", PillTone::Success);
                        } else {
                            let _ = status_pill(ui, "Vanilla", PillTone::Neutral);
                        }
                        if entry.is_showcase_folder {
                            let _ = status_pill(ui, "Showcase", PillTone::Info);
                        }
                    });
                    ui.label(
                        RichText::new(format!(
                            "saves/{} · {}",
                            proj.folder_name,
                            proj.template.subtitle()
                        ))
                        .size(11.0)
                        .color(theme::TEXT_MUTED),
                    );
                });

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let role = if entry.is_active {
                        ButtonRole::Ghost
                    } else {
                        ButtonRole::Secondary
                    };
                    let btn_label = if entry.is_active { "Reopen" } else { "Open" };
                    if styled_button(ui, btn_label, role)
                        .on_hover_text(format!("Open world '{}'", proj.display_name))
                        .clicked()
                    {
                        open_project_id = Some(proj.id.clone());
                    }
                });
            });
        });
    }

    if let Some(id) = open_project_id {
        state
            .pending_commands
            .push(StudioCommand::OpenWorldProject(id.clone()));
        state.status_message = format!("Opening Horizon world '{id}'...");
        should_close = true;
    }

    should_close
}

/// Tab 2: New World creation & `.mca` World Import form reusing `state.new_world_draft`.
fn draw_new_world_tab(state: &mut StudioState, ui: &mut egui::Ui) -> bool {
    let mut should_close = false;
    ui.spacing_mut().item_spacing.y = 10.0;

    // Template selector card
    card_frame().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 6.0;

        ui.label(
            RichText::new("World Template")
                .strong()
                .size(12.5)
                .color(theme::TEXT_PRIMARY),
        );

        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
            for kind in WorldTemplateKind::ALL {
                let selected = state.new_world_draft.template_kind == kind;
                let btn = egui::Button::new(
                    RichText::new(kind.label())
                        .size(11.5)
                        .strong()
                        .color(if selected {
                            Color32::WHITE
                        } else {
                            theme::TEXT_SECONDARY
                        }),
                )
                .fill(if selected {
                    theme::ACCENT_GREEN_SOLID_BG
                } else {
                    theme::BG_VOID
                })
                .stroke(Stroke::new(
                    1.0,
                    if selected {
                        theme::ACCENT_GREEN
                    } else {
                        theme::BORDER_SUBTLE
                    },
                ))
                .corner_radius(CornerRadius::same(theme::CHIP_RADIUS_U8));
                if ui.add(btn).clicked() {
                    state.new_world_draft.template_kind = kind;
                }
            }
        });

        ui.label(
            RichText::new(state.new_world_draft.template_kind.description())
                .size(11.5)
                .color(theme::TEXT_SECONDARY),
        );
    });

    // Form fields card
    let is_import = state.new_world_draft.template_kind == WorldTemplateKind::McaImport;
    card_frame().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 8.0;

        if is_import {
            ui.label(
                RichText::new("Import Existing Minecraft Save or .mca Region")
                    .strong()
                    .size(12.5)
                    .color(theme::TEXT_PRIMARY),
            );
            ui.label(
                RichText::new(
                    "Enter the path to an existing Minecraft save directory (containing level.dat / region/) or a .mca region file.",
                )
                .size(11.5)
                .color(theme::TEXT_SECONDARY),
            );
            ui.add_sized(
                Vec2::new(ui.available_width(), 26.0),
                egui::TextEdit::singleline(&mut state.new_world_draft.mca_path)
                    .hint_text("C:/path/to/saves/my_world or r.0.0.mca..."),
            );
        } else {
            ui.columns(2, |cols| {
                // Left Column: Name & Seed
                cols[0].spacing_mut().item_spacing.y = 6.0;
                cols[0].label(
                    RichText::new("World Name")
                        .strong()
                        .size(12.0)
                        .color(theme::TEXT_PRIMARY),
                );
                cols[0].add_sized(
                    Vec2::new(cols[0].available_width(), 26.0),
                    egui::TextEdit::singleline(&mut state.new_world_draft.display_name)
                        .hint_text("My Studio World"),
                );
                let folder_preview = sanitize_folder_name(&state.new_world_draft.display_name);
                cols[0].label(
                    RichText::new(format!("Folder: saves/{folder_preview}"))
                        .monospace()
                        .size(10.5)
                        .color(theme::TEXT_MUTED),
                );

                cols[0].add_space(4.0);
                cols[0].label(
                    RichText::new("World Seed")
                        .strong()
                        .size(12.0)
                        .color(theme::TEXT_PRIMARY),
                );
                cols[0].horizontal(|ui| {
                    let edit_w = (ui.available_width() - 86.0).max(80.0);
                    ui.add_sized(
                        Vec2::new(edit_w, 24.0),
                        egui::TextEdit::singleline(&mut state.new_world_draft.seed_input)
                            .hint_text("Number or text seed..."),
                    );
                    if styled_button(ui, "Randomize", ButtonRole::Secondary).clicked() {
                        state.new_world_draft.randomize_seed();
                    }
                });
                let resolved = state.new_world_draft.resolved_seed();
                cols[0].label(
                    RichText::new(format!("Resolved seed: {resolved}"))
                        .monospace()
                        .size(10.5)
                        .color(theme::TEXT_MUTED),
                );

                // Right Column: Template Options & Studio Flags
                cols[1].spacing_mut().item_spacing.y = 6.0;
                cols[1].label(
                    RichText::new("Generation & Studio Staging")
                        .strong()
                        .size(12.0)
                        .color(theme::TEXT_PRIMARY),
                );

                match state.new_world_draft.template_kind {
                    WorldTemplateKind::VanillaOverworld => {
                        cols[1].checkbox(
                            &mut state.new_world_draft.structures,
                            "Generate Structures (villages, temples, caves)",
                        );
                    }
                    WorldTemplateKind::Superflat => {
                        cols[1].label(
                            RichText::new("Superflat Strata Preset")
                                .size(11.0)
                                .color(theme::TEXT_SECONDARY),
                        );
                        cols[1].add_sized(
                            Vec2::new(cols[1].available_width(), 24.0),
                            egui::TextEdit::singleline(
                                &mut state.new_world_draft.superflat_preset,
                            )
                            .hint_text(DEFAULT_SUPERFLAT_PRESET),
                        );
                        cols[1].checkbox(
                            &mut state.new_world_draft.structures,
                            "Generate Structures",
                        );
                    }
                    WorldTemplateKind::EmptyVoid => {
                        cols[1].checkbox(
                            &mut state.new_world_draft.starter_platform,
                            "Place Starter Platform at (0, 64, 0)",
                        );
                    }
                    WorldTemplateKind::FloatingIslands => {
                        cols[1].checkbox(
                            &mut state.new_world_draft.single_island_in_void,
                            "Single Studio Sky-Island in Void",
                        );
                    }
                    WorldTemplateKind::McaImport => {}
                }

                cols[1].separator();
                cols[1].checkbox(
                    &mut state.new_world_draft.creative,
                    "Creative Mode (with Horizon commands enabled)",
                );
                cols[1].checkbox(
                    &mut state.new_world_draft.freeze_time_and_weather,
                    "Freeze Daylight & Weather (Studio Staging)",
                );
            });
        }
    });

    // Bottom CTA bar
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        if is_import {
            let can_import = !state.new_world_draft.mca_path.trim().is_empty();
            if ui
                .add_enabled_ui(can_import, |ui| {
                    styled_button(ui, "Import & Open World", ButtonRole::Primary)
                })
                .inner
                .clicked()
            {
                let path = PathBuf::from(state.new_world_draft.mca_path.trim());
                state.status_message = format!("Importing .mca world from {}...", path.display());
                state
                    .pending_commands
                    .push(StudioCommand::ImportMcaWorld(path));
                should_close = true;
            }
            if styled_button(ui, "Back to World Templates", ButtonRole::Secondary).clicked() {
                state.new_world_draft.template_kind = WorldTemplateKind::VanillaOverworld;
            }
        } else {
            if styled_button(ui, "Create & Open World", ButtonRole::Primary).clicked() {
                let project = state.new_world_draft.build_project();
                let name = project.display_name.clone();
                state
                    .pending_commands
                    .push(StudioCommand::CreateWorldProject(project));
                state.status_message = format!("Creating Horizon world '{name}'...");
                should_close = true;
            }
            if styled_button(ui, "Import .mca World...", ButtonRole::Secondary)
                .on_hover_text("Switch to importing an existing Minecraft save or .mca file")
                .clicked()
            {
                state.new_world_draft.template_kind = WorldTemplateKind::McaImport;
            }
        }
    });

    should_close
}

#[cfg(test)]
mod tests {
    use super::*;
    use studio_world::WorldTemplate;

    #[test]
    fn deduplicated_worlds_collapses_duplicate_folders_and_tags_showcases() {
        let mut state = StudioState::default();
        state.world_projects.projects = vec![
            WorldProject {
                id: "my_realm".into(),
                folder_name: "my_realm".into(),
                display_name: "My Realm".into(),
                template: WorldTemplate::default(),
                creative: true,
                freeze_time_and_weather: true,
                has_studio_dir: true,
            },
            WorldProject {
                id: "my_realm_dup".into(),
                folder_name: "MY_REALM".into(),
                display_name: "My Realm (Duplicate)".into(),
                template: WorldTemplate::default(),
                creative: true,
                freeze_time_and_weather: true,
                has_studio_dir: false,
            },
            WorldProject {
                id: "emerald_vale_rpg".into(),
                folder_name: "emerald_vale_rpg".into(),
                display_name: "Emerald Vale RPG".into(),
                template: WorldTemplate::default(),
                creative: true,
                freeze_time_and_weather: true,
                has_studio_dir: true,
            },
        ];
        state.world_projects.active = 0;

        let dedup = deduplicated_worlds(&state);
        assert_eq!(dedup.len(), 2);
        assert_eq!(dedup[0].project.folder_name, "my_realm");
        assert!(dedup[0].is_active);
        assert!(!dedup[0].is_showcase_folder);
        assert_eq!(dedup[1].project.folder_name, "emerald_vale_rpg");
        assert!(dedup[1].is_showcase_folder);

        // Verify all 12 flagship showcases including BlockSims, MCBOX Survivors, Pine Hollow, The Sign in the Dark & Minecraft Dungeons are present
        assert_eq!(FLAGSHIP_SHOWCASES.len(), 12);
        let sims_card = FLAGSHIP_SHOWCASES
            .iter()
            .find(|c| c.kind == StudioShowcaseKind::BlockSims)
            .expect("BlockSims flagship showcase card must exist");
        assert_eq!(sims_card.title, "BlockSims — Suburban Life");
        assert_eq!(sims_card.genre, "Life Sim");
        let survivors_card = FLAGSHIP_SHOWCASES
            .iter()
            .find(|c| c.kind == StudioShowcaseKind::MinecraftSurvivors)
            .expect("MCBOX Survivors flagship showcase card must exist");
        assert_eq!(survivors_card.title, "MCBOX Survivors");
        assert_eq!(survivors_card.genre, "Overworld Horde");
        let horror_card = FLAGSHIP_SHOWCASES
            .iter()
            .find(|c| c.kind == StudioShowcaseKind::ForestHorror)
            .expect("Pine Hollow flagship horror showcase card must exist");
        assert_eq!(horror_card.title, "Pine Hollow");
        assert_eq!(horror_card.genre, "1st-Person Horror");
        let cave_card = FLAGSHIP_SHOWCASES
            .iter()
            .find(|c| c.kind == StudioShowcaseKind::CaveFallShort)
            .expect("The Sign in the Dark flagship showcase card must exist");
        assert_eq!(cave_card.title, "The Sign in the Dark");
        assert_eq!(cave_card.genre, "3D Cinema Short");
        let dungeons_card = FLAGSHIP_SHOWCASES
            .iter()
            .find(|c| c.kind == StudioShowcaseKind::MinecraftDungeons)
            .expect("Minecraft Dungeons flagship showcase card must exist");
        assert_eq!(dungeons_card.title, "Minecraft Dungeons");
        assert_eq!(dungeons_card.genre, "Isometric ARPG");
    }

    #[test]
    fn headless_world_hub_renders_all_three_tabs_and_dismisses_on_escape() {
        let ctx = egui::Context::default();
        theme::apply_theme(&ctx);
        let mut state = StudioState::default();
        state.world_projects.projects.push(WorldProject::new(
            "Castle Sandbox",
            WorldTemplate::Superflat {
                seed: 1234,
                preset: DEFAULT_SUPERFLAT_PRESET.to_string(),
                structures: false,
            },
        ));
        state.world_projects.active = 0;

        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 760.0));
        let raw = egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        };

        // Render Tab 0 (Showcases), Tab 1 (My Worlds), Tab 2 (New World + McaImport)
        for tab in [0u8, 1, 2] {
            state.open_world_hub(tab);
            let mut out = ctx.run_ui(raw.clone(), |ui| {
                draw_world_hub(&mut state, ui.ctx());
            });
            out.textures_delta.clear();
            assert!(state.world_hub_open);
        }

        // Also render Tab 2 in McaImport mode and Tab 1 empty state
        state.new_world_draft.template_kind = WorldTemplateKind::McaImport;
        state.open_world_hub(2);
        let mut out = ctx.run_ui(raw.clone(), |ui| {
            draw_world_hub(&mut state, ui.ctx());
        });
        out.textures_delta.clear();

        state.world_projects.projects.clear();
        state.open_world_hub(1);
        let mut out = ctx.run_ui(raw, |ui| {
            draw_world_hub(&mut state, ui.ctx());
        });
        out.textures_delta.clear();

        // Escape dismisses modal cleanly
        let esc_raw = egui::RawInput {
            screen_rect: Some(screen),
            events: vec![egui::Event::Key {
                key: Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
            ..Default::default()
        };
        let mut out = ctx.run_ui(esc_raw, |ui| {
            draw_world_hub(&mut state, ui.ctx());
        });
        out.textures_delta.clear();
        assert!(!state.world_hub_open);
    }
}
