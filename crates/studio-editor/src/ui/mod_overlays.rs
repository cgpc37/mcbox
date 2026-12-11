//! Fase 3 — Interactive Play-Mode Mod BlockEntity Overlays & Mod Subsystems WASM Porting Modal.
//!
//! Renders clean, matte-graphite Minecraft-styled modals for:
//! - Storage containers (9 / 18 / 27-slot interactive grid: fridge, freezer, drawers, cabinets, crates, mailboxes)
//! - Cooking & processing appliances (stove, microwave, toaster, frying pan, grill, freezer) driven by real JAR recipes
//! - Electricity generators (fuel gauge, power ON/OFF, refuel, powered devices in radius)
//! - Retro Furniture OS smart-home computer terminal (remote toggle for nearby room devices)
//! - Mod Subsystems & Horizon API `0.2` WASM Scaffolder modal

use super::theme;
use super::{StudioCommand, StudioState};
use egui::{Align2, Color32, CornerRadius, Frame, Margin, RichText, Stroke, Vec2};

/// Lightweight item stack view rendered inside a Play Mode mod container or appliance slot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModOverlayItemView {
    pub item_id: String,
    pub display_name: String,
    pub count: u8,
}

/// Real custom recipe parsed from the imported mod `.jar` for live appliance cooking.
#[derive(Clone, Debug, PartialEq)]
pub struct ModApplianceRecipeView {
    pub id: String,
    pub appliance_kind: String,
    pub ingredients_label: String,
    pub result_id: String,
    pub result_name: String,
    pub duration_s: f32,
}

/// Nearby interactive modded device discovered in the world for Generator / Computer panels.
#[derive(Clone, Debug, PartialEq)]
pub struct ModSmartDeviceView {
    pub cell: [i32; 3],
    pub block_id: String,
    pub label: String,
    pub is_on: bool,
    pub distance_m: f32,
}

/// Active Play Mode interactive modal opened by clicking a modded functional block.
#[derive(Clone, Debug, PartialEq)]
pub enum ActiveModOverlay {
    Container {
        cell: [i32; 3],
        block_id: String,
        title: String,
        slot_count: usize,
        slots: Vec<Option<ModOverlayItemView>>,
    },
    Appliance {
        cell: [i32; 3],
        block_id: String,
        title: String,
        appliance_kind: String,
        powered: bool,
        active_recipe_label: Option<String>,
        progress_01: f32,
        remaining_s: f32,
        ready_output: Option<ModOverlayItemView>,
        recipes: Vec<ModApplianceRecipeView>,
    },
    Generator {
        cell: [i32; 3],
        block_id: String,
        title: String,
        active: bool,
        fuel_percent: f32,
        radius_blocks: i32,
        powered_devices: Vec<ModSmartDeviceView>,
    },
    Computer {
        cell: [i32; 3],
        block_id: String,
        title: String,
        devices: Vec<ModSmartDeviceView>,
        mail_count: usize,
    },
}

impl ActiveModOverlay {
    pub fn cell(&self) -> [i32; 3] {
        match self {
            Self::Container { cell, .. }
            | Self::Appliance { cell, .. }
            | Self::Generator { cell, .. }
            | Self::Computer { cell, .. } => *cell,
        }
    }
}

/// Subsystem row rendered in the Mod Subsystems & WASM Porting modal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModSubsystemRowView {
    pub kind_id: String,
    pub title: String,
    pub status_label: String,
    pub blocks: usize,
    pub block_entities: usize,
    pub screens: usize,
    pub recipes: usize,
    pub capabilities: Vec<String>,
}

/// Imported mod subsystem porting overview rendered in the Mod Subsystems modal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModSubsystemPlanView {
    pub mod_id: String,
    pub name: String,
    pub version: String,
    pub loader: String,
    pub total_blocks: usize,
    pub total_java_classes: usize,
    pub total_custom_recipes: usize,
    pub cooking_recipes_count: usize,
    pub wasm_project_dir: Option<String>,
    pub subsystems: Vec<ModSubsystemRowView>,
}

/// Renders the active Play Mode modded block overlay (Container / Appliance / Generator / Computer).
pub fn draw_active_mod_overlay(state: &mut StudioState, ctx: &egui::Context) {
    let Some(overlay) = state.active_mod_overlay.clone() else {
        return;
    };

    let (title, accent, width) = match &overlay {
        ActiveModOverlay::Container { title, .. } => (
            format!("{title}  ·  Storage"),
            Color32::from_rgb(235, 168, 52),
            500.0,
        ),
        ActiveModOverlay::Appliance { title, .. } => (
            format!("{title}  ·  Appliance"),
            Color32::from_rgb(240, 122, 54),
            520.0,
        ),
        ActiveModOverlay::Generator { title, .. } => (
            format!("{title}  ·  Power Grid"),
            theme::CYAN,
            490.0,
        ),
        ActiveModOverlay::Computer { title, .. } => (
            format!("{title}  ·  Furniture OS Terminal"),
            theme::ACCENT_GREEN,
            520.0,
        ),
    };

    let mut keep_open = true;
    let frame = Frame::new()
        .fill(Color32::from_rgba_unmultiplied(24, 26, 32, 246))
        .stroke(Stroke::new(1.5, accent))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(14));

    egui::Window::new(RichText::new(title).strong().color(theme::TEXT_PRIMARY))
        .id(egui::Id::unique("studio_active_mod_overlay_window"))
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        .collapsible(false)
        .resizable(false)
        .default_width(width)
        .min_width(width)
        .max_width(width)
        .frame(frame)
        .open(&mut keep_open)
        .show(ctx, |ui| {
            match overlay {
                ActiveModOverlay::Container {
                    cell,
                    block_id,
                    slot_count,
                    slots,
                    ..
                } => {
                    ui.horizontal(|ui| {
                        ui.small(
                            RichText::new(format!(
                                "{block_id} @ ({}, {}, {}) · {slot_count} slots",
                                cell[0], cell[1], cell[2]
                            ))
                            .color(theme::TEXT_MUTED),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("Close [Esc]").clicked() {
                                state.pending_commands.push(StudioCommand::CloseModOverlay);
                            }
                        });
                    });
                    ui.add_space(8.0);

                    let cols = 9usize;
                    let rows = slot_count.div_ceil(cols);
                    egui::Grid::new("mod_container_slot_grid")
                        .spacing(Vec2::new(5.0, 5.0))
                        .show(ui, |ui| {
                            for r in 0..rows {
                                for c in 0..cols {
                                    let idx = r * cols + c;
                                    if idx >= slot_count {
                                        break;
                                    }
                                    let stack = slots.get(idx).and_then(Option::as_ref);
                                    let (label, fill, border, tooltip) = if let Some(item) = stack {
                                        let short = shorten_slot_label(&item.display_name);
                                        (
                                            format!("{short}\nx{}", item.count),
                                            Color32::from_rgb(44, 49, 60),
                                            accent,
                                            format!(
                                                "{} ({}) × {}\nClick to take into player inventory",
                                                item.display_name, item.item_id, item.count
                                            ),
                                        )
                                    } else {
                                        (
                                            String::new(),
                                            Color32::from_rgb(30, 33, 40),
                                            theme::BORDER_SUBTLE,
                                            "Empty slot".to_owned(),
                                        )
                                    };
                                    let btn = egui::Button::new(
                                        RichText::new(label).size(9.5).color(theme::TEXT_PRIMARY),
                                    )
                                    .min_size(Vec2::new(47.0, 44.0))
                                    .fill(fill)
                                    .stroke(Stroke::new(1.0, border))
                                    .corner_radius(CornerRadius::same(4));
                                    if ui.add(btn).on_hover_text(tooltip).clicked()
                                        && stack.is_some()
                                    {
                                        state.pending_commands.push(
                                            StudioCommand::ModContainerTakeSlot { cell, slot: idx },
                                        );
                                    }
                                }
                                ui.end_row();
                            }
                        });

                    ui.add_space(10.0);
                    ui.separator();
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.small(RichText::new("Quick Stock:").color(theme::TEXT_MUTED));
                        for (label, item_id, count) in [
                            ("+ Potato", "minecraft:potato", 4u8),
                            ("+ Bread", "minecraft:bread", 4u8),
                            ("+ Beef", "minecraft:beef", 4u8),
                            ("+ Coal", "minecraft:coal", 8u8),
                            ("+ Packed Ice", "minecraft:packed_ice", 4u8),
                        ] {
                            if ui.small_button(label).clicked() {
                                state.pending_commands.push(
                                    StudioCommand::ModContainerAddSample {
                                        cell,
                                        item_id: item_id.to_owned(),
                                        count,
                                    },
                                );
                            }
                        }
                    });
                }

                ActiveModOverlay::Appliance {
                    cell,
                    block_id,
                    appliance_kind,
                    powered,
                    active_recipe_label,
                    progress_01,
                    remaining_s,
                    ready_output,
                    recipes,
                    ..
                } => {
                    ui.horizontal(|ui| {
                        let power_color = if powered {
                            theme::ACCENT_GREEN
                        } else {
                            theme::AMBER
                        };
                        let power_txt = if powered {
                            "[POWERED]"
                        } else {
                            "[STANDBY] Place Generator for full grid"
                        };
                        ui.small(RichText::new(power_txt).strong().color(power_color));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("Close [Esc]").clicked() {
                                state.pending_commands.push(StudioCommand::CloseModOverlay);
                            }
                        });
                    });
                    ui.small(
                        RichText::new(format!(
                            "{block_id} · family: {appliance_kind} · {} real JAR recipe(s)",
                            recipes.len()
                        ))
                        .color(theme::TEXT_MUTED),
                    );
                    ui.add_space(8.0);

                    // Active progress or ready output box
                    Frame::group(ui.style())
                        .fill(Color32::from_rgb(31, 35, 44))
                        .stroke(Stroke::new(1.0, theme::BORDER_SUBTLE))
                        .corner_radius(CornerRadius::same(6))
                        .inner_margin(Margin::same(10))
                        .show(ui, |ui| {
                            if let Some(out) = ready_output {
                                ui.horizontal(|ui| {
                                    ui.strong(
                                        RichText::new(format!(
                                            "Ready: {} × {}",
                                            out.display_name, out.count
                                        ))
                                        .color(theme::ACCENT_GREEN),
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if ui
                                                .add(
                                                    egui::Button::new(
                                                        RichText::new("Collect Output")
                                                            .strong()
                                                            .color(Color32::WHITE),
                                                    )
                                                    .fill(theme::ACCENT_GREEN),
                                                )
                                                .clicked()
                                            {
                                                state.pending_commands.push(
                                                    StudioCommand::ModApplianceCollectOutput {
                                                        cell,
                                                    },
                                                );
                                            }
                                        },
                                    );
                                });
                            } else if let Some(label) = active_recipe_label {
                                ui.label(
                                    RichText::new(format!(
                                        "Cooking: {label} ({:.1}s left)",
                                        remaining_s.max(0.0)
                                    ))
                                    .strong()
                                    .color(accent),
                                );
                                ui.add_space(4.0);
                                ui.add(
                                    egui::ProgressBar::new(progress_01.clamp(0.0, 1.0))
                                        .fill(accent)
                                        .show_percentage(),
                                );
                            } else {
                                ui.small(
                                    RichText::new(
                                        "Idle — choose a recipe below to start live cooking.",
                                    )
                                    .color(theme::TEXT_MUTED),
                                );
                            }
                        });

                    ui.add_space(8.0);
                    ui.strong("Real Recipes from Imported JAR");
                    ui.add_space(4.0);
                    egui::ScrollArea::vertical()
                        .max_height(210.0)
                        .show(ui, |ui| {
                            if recipes.is_empty() {
                                ui.small(
                                    RichText::new(
                                        "No specific recipes matched this appliance kind in the JAR.",
                                    )
                                    .color(theme::TEXT_MUTED),
                                );
                            }
                            for rec in recipes {
                                Frame::group(ui.style())
                                    .fill(Color32::from_rgb(29, 32, 40))
                                    .stroke(Stroke::new(1.0, theme::BORDER_SUBTLE))
                                    .corner_radius(CornerRadius::same(5))
                                    .inner_margin(Margin::symmetric(8, 6))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            ui.vertical(|ui| {
                                                ui.label(
                                                    RichText::new(&rec.result_name)
                                                        .strong()
                                                        .color(theme::TEXT_PRIMARY),
                                                );
                                                ui.small(
                                                    RichText::new(format!(
                                                        "{} -> {} ({:.1}s)",
                                                        rec.ingredients_label,
                                                        rec.result_id,
                                                        rec.duration_s
                                                    ))
                                                    .color(theme::TEXT_MUTED),
                                                );
                                            });
                                            ui.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |ui| {
                                                    if ui
                                                        .add(
                                                            egui::Button::new(
                                                                RichText::new("Cook")
                                                                    .strong()
                                                                    .color(Color32::WHITE),
                                                            )
                                                            .fill(accent),
                                                        )
                                                        .clicked()
                                                    {
                                                        state.pending_commands.push(
                                                            StudioCommand::ModApplianceStartCook {
                                                                cell,
                                                                recipe_id: rec.id.clone(),
                                                            },
                                                        );
                                                    }
                                                },
                                            );
                                        });
                                    });
                                ui.add_space(4.0);
                            }
                        });
                }

                ActiveModOverlay::Generator {
                    cell,
                    block_id,
                    active,
                    fuel_percent,
                    radius_blocks,
                    powered_devices,
                    ..
                } => {
                    ui.horizontal(|ui| {
                        ui.small(
                            RichText::new(format!(
                                "{block_id} @ ({}, {}, {}) · {radius_blocks}-block grid",
                                cell[0], cell[1], cell[2]
                            ))
                            .color(theme::TEXT_MUTED),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("Close [Esc]").clicked() {
                                state.pending_commands.push(StudioCommand::CloseModOverlay);
                            }
                        });
                    });
                    ui.add_space(8.0);

                    ui.horizontal(|ui| {
                        let status_text = if active { "ONLINE" } else { "OFFLINE" };
                        let status_color = if active {
                            theme::ACCENT_GREEN
                        } else {
                            theme::TEXT_MUTED
                        };
                        ui.strong(RichText::new(format!("Status: {status_text}")).color(status_color));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .add(
                                    egui::Button::new(if active {
                                        "Power OFF"
                                    } else {
                                        "Power ON"
                                    })
                                    .fill(if active {
                                        Color32::from_rgb(165, 62, 62)
                                    } else {
                                        theme::ACCENT_GREEN
                                    }),
                                )
                                .clicked()
                            {
                                state.pending_commands.push(
                                    StudioCommand::ModGeneratorSetActive {
                                        cell,
                                        active: !active,
                                    },
                                );
                            }
                            if ui.button("+ Refuel (Coal)").clicked() {
                                state
                                    .pending_commands
                                    .push(StudioCommand::ModGeneratorRefuel { cell });
                            }
                        });
                    });
                    ui.add_space(6.0);
                    ui.add(
                        egui::ProgressBar::new((fuel_percent / 100.0).clamp(0.0, 1.0))
                            .fill(accent)
                            .text(format!("Fuel Reserve: {:.0}%", fuel_percent.clamp(0.0, 100.0))),
                    );

                    ui.add_space(10.0);
                    ui.strong(format!(
                        "Devices in Power Radius ({})",
                        powered_devices.len()
                    ));
                    ui.add_space(4.0);
                    egui::ScrollArea::vertical()
                        .max_height(185.0)
                        .show(ui, |ui| {
                            if powered_devices.is_empty() {
                                ui.small(
                                    RichText::new(
                                        "Place lamps, TVs, computers, stoves, or fans within 16 blocks.",
                                    )
                                    .color(theme::TEXT_MUTED),
                                );
                            }
                            for dev in powered_devices {
                                ui.horizontal(|ui| {
                                    let dot = if dev.is_on { "[ON]" } else { "[OFF]" };
                                    let col = if dev.is_on {
                                        theme::ACCENT_GREEN
                                    } else {
                                        theme::TEXT_MUTED
                                    };
                                    ui.label(RichText::new(dot).monospace().small().color(col));
                                    ui.label(&dev.label);
                                    ui.small(
                                        RichText::new(format!("{:.1}m", dev.distance_m))
                                            .color(theme::TEXT_MUTED),
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if ui
                                                .small_button(if dev.is_on {
                                                    "Turn Off"
                                                } else {
                                                    "Turn On"
                                                })
                                                .clicked()
                                            {
                                                state.pending_commands.push(
                                                    StudioCommand::ModSmartHomeToggleDevice {
                                                        cell: dev.cell,
                                                    },
                                                );
                                            }
                                        },
                                    );
                                });
                            }
                        });
                }

                ActiveModOverlay::Computer {
                    cell,
                    block_id,
                    devices,
                    mail_count,
                    ..
                } => {
                    ui.horizontal(|ui| {
                        ui.small(
                            RichText::new(format!(
                                "FURNITURE_OS v3.0 · @ ({}, {}, {}) · Mailbox: {mail_count}",
                                cell[0], cell[1], cell[2]
                            ))
                            .monospace()
                            .color(theme::ACCENT_GREEN),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("Log Off [Esc]").clicked() {
                                state.pending_commands.push(StudioCommand::CloseModOverlay);
                            }
                        });
                    });
                    ui.small(RichText::new(block_id).color(theme::TEXT_MUTED));
                    ui.add_space(8.0);
                    ui.strong(format!(
                        "Connected Room Devices ({} discovered)",
                        devices.len()
                    ));
                    ui.add_space(4.0);
                    egui::ScrollArea::vertical()
                        .max_height(235.0)
                        .show(ui, |ui| {
                            if devices.is_empty() {
                                ui.small(
                                    RichText::new(
                                        "No smart furniture devices detected within 18 blocks.",
                                    )
                                    .color(theme::TEXT_MUTED),
                                );
                            }
                            for dev in devices {
                                Frame::group(ui.style())
                                    .fill(Color32::from_rgb(27, 34, 30))
                                    .stroke(Stroke::new(1.0, Color32::from_rgb(48, 76, 58)))
                                    .corner_radius(CornerRadius::same(5))
                                    .inner_margin(Margin::symmetric(8, 5))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            let badge_color = if dev.is_on {
                                                theme::ACCENT_GREEN
                                            } else {
                                                theme::TEXT_MUTED
                                            };
                                            ui.label(
                                                RichText::new(if dev.is_on { "[ON]" } else { "[OFF]" })
                                                    .monospace()
                                                    .strong()
                                                    .color(badge_color),
                                            );
                                            ui.label(
                                                RichText::new(&dev.label)
                                                    .color(theme::TEXT_PRIMARY),
                                            );
                                            ui.small(
                                                RichText::new(format!(
                                                    "({}, {}, {}) · {:.1}m",
                                                    dev.cell[0],
                                                    dev.cell[1],
                                                    dev.cell[2],
                                                    dev.distance_m
                                                ))
                                                .color(theme::TEXT_MUTED),
                                            );
                                            ui.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |ui| {
                                                    if ui.small_button("Toggle").clicked() {
                                                        state.pending_commands.push(
                                                            StudioCommand::ModSmartHomeToggleDevice {
                                                                cell: dev.cell,
                                                            },
                                                        );
                                                    }
                                                },
                                            );
                                        });
                                    });
                                ui.add_space(4.0);
                            }
                        });
                }
            }
        });

    if !keep_open {
        state.pending_commands.push(StudioCommand::CloseModOverlay);
    }
}

/// Renders the Mod Subsystems & Horizon API `0.2` WASM Porting Assistant modal.
pub fn draw_mod_subsystems_modal(state: &mut StudioState, ctx: &egui::Context) {
    if !state.mod_subsystems_open {
        return;
    }

    let mut open = state.mod_subsystems_open;
    let frame = Frame::new()
        .fill(Color32::from_rgba_unmultiplied(26, 28, 34, 248))
        .stroke(Stroke::new(1.5, theme::ACCENT_BLUE))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(14));

    egui::Window::new(
        RichText::new("Java Mod Subsystems & Horizon WASM Porting (Fase 3)")
            .strong()
            .color(theme::TEXT_PRIMARY),
    )
    .id(egui::Id::unique("studio_mod_subsystems_modal"))
    .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
    .collapsible(false)
    .resizable(true)
    .default_size(Vec2::new(680.0, 480.0))
    .frame(frame)
    .open(&mut open)
    .show(ctx, |ui| {
        ui.horizontal(|ui| {
            ui.small(
                RichText::new(
                    "Cleanroom mod decomposition into live Studio Runtime & Horizon API 0.2 WASM crates.",
                )
                .color(theme::TEXT_MUTED),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button("Re-Analyze").clicked() {
                    state
                        .pending_commands
                        .push(StudioCommand::RefreshModSubsystems { mod_id: None });
                }
            });
        });
        ui.add_space(8.0);

        if state.mod_subsystem_plans.is_empty() {
            ui.centered_and_justified(|ui| {
                ui.label(
                    RichText::new(
                        "No imported Java mod subsystem plans loaded yet. Click '+ Import .jar' or 'Re-Analyze'.",
                    )
                    .color(theme::TEXT_MUTED),
                );
            });
            return;
        }

        let plans = state.mod_subsystem_plans.clone();
        egui::ScrollArea::vertical().show(ui, |ui| {
            for plan in plans {
                Frame::group(ui.style())
                    .fill(Color32::from_rgb(31, 34, 42))
                    .stroke(Stroke::new(1.0, theme::BORDER_STRONG))
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(Margin::same(10))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.strong(
                                RichText::new(format!("{} (v{} · {})", plan.name, plan.version, plan.loader))
                                    .color(theme::TEXT_PRIMARY),
                            );
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new("Scaffold Horizon WASM Crate")
                                                .strong()
                                                .color(Color32::WHITE),
                                        )
                                        .fill(theme::ACCENT_BLUE),
                                    )
                                    .clicked()
                                {
                                    state.pending_commands.push(StudioCommand::ScaffoldModWasm {
                                        mod_id: plan.mod_id.clone(),
                                        subsystems: vec![],
                                    });
                                }
                            });
                        });
                        ui.small(
                            RichText::new(format!(
                                "id: {} · {} blocks · {} Java classes audited · {} custom recipes ({} live cooking recipes)",
                                plan.mod_id,
                                plan.total_blocks,
                                plan.total_java_classes,
                                plan.total_custom_recipes,
                                plan.cooking_recipes_count
                            ))
                            .color(theme::TEXT_MUTED),
                        );
                        if let Some(dir) = &plan.wasm_project_dir {
                            ui.small(
                                RichText::new(format!("WASM Crate: {dir}"))
                                    .monospace()
                                    .color(theme::ACCENT_GREEN),
                            );
                        }
                        ui.add_space(6.0);

                        for row in &plan.subsystems {
                            let badge_color = match row.status_label.as_str() {
                                "WASM Compiled" => theme::ACCENT_GREEN,
                                "WASM Scaffolded" => theme::ACCENT_BLUE,
                                "Runtime Active" => Color32::from_rgb(66, 178, 120),
                                _ => theme::TEXT_MUTED,
                            };
                            Frame::group(ui.style())
                                .fill(Color32::from_rgb(25, 28, 35))
                                .stroke(Stroke::new(1.0, theme::BORDER_SUBTLE))
                                .corner_radius(CornerRadius::same(5))
                                .inner_margin(Margin::symmetric(8, 6))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.strong(&row.title);
                                        ui.label(
                                            RichText::new(format!("[{}]", row.status_label))
                                                .small()
                                                .strong()
                                                .color(badge_color),
                                        );
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                ui.small(
                                                    RichText::new(format!(
                                                        "{} blk · {} BE · {} UI · {} rec",
                                                        row.blocks,
                                                        row.block_entities,
                                                        row.screens,
                                                        row.recipes
                                                    ))
                                                    .color(theme::TEXT_MUTED),
                                                );
                                            },
                                        );
                                    });
                                    for cap in &row.capabilities {
                                        ui.small(
                                            RichText::new(format!("  • {cap}"))
                                                .color(theme::TEXT_SECONDARY),
                                        );
                                    }
                                });
                            ui.add_space(4.0);
                        }
                    });
                ui.add_space(8.0);
            }
        });
    });

    state.mod_subsystems_open = open;
}

/// Renders a brief translucent bottom-center OSD pill (TV channel switch, room lightswitch,
/// appliance cooked output, etc.) when `state.mod_overlay_toast` is active.
pub fn draw_mod_overlay_toast(state: &StudioState, ctx: &egui::Context) {
    let Some((text, remaining)) = &state.mod_overlay_toast else {
        return;
    };
    if *remaining <= 0.0 || text.is_empty() {
        return;
    }
    let alpha = ((*remaining).clamp(0.0, 0.45) / 0.45 * 235.0) as u8;
    egui::Area::new(egui::Id::unique("studio_mod_overlay_toast"))
        .anchor(Align2::CENTER_BOTTOM, Vec2::new(0.0, -112.0))
        .interactable(false)
        .show(ctx, |ui| {
            Frame::NONE
                .fill(Color32::from_rgba_unmultiplied(18, 20, 26, alpha))
                .stroke(Stroke::new(
                    1.0,
                    Color32::from_rgba_unmultiplied(91, 194, 54, alpha),
                ))
                .corner_radius(CornerRadius::same(6))
                .inner_margin(Margin::symmetric(14, 7))
                .show(ui, |ui| {
                    ui.label(
                        RichText::new(text)
                            .strong()
                            .color(Color32::from_rgba_unmultiplied(240, 244, 248, alpha)),
                    );
                });
        });
}

fn shorten_slot_label(name: &str) -> String {
    let words: Vec<&str> = name.split_whitespace().collect();
    if words.len() >= 2 {
        let a = &words[0][..words[0].len().min(5)];
        let b = &words[1][..words[1].len().min(4)];
        format!("{a} {b}")
    } else if name.len() > 8 {
        format!("{}…", &name[..7])
    } else {
        name.to_owned()
    }
}
