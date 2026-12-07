//! Reusable `egui` authoring panel for in-project scenes/regions, spawn points, and portals.

use crate::regions::{Portal, SceneDef, SceneRegistry, SceneRules, SpawnPoint};
use egui::{
    Align, Color32, CornerRadius, Id, Layout, Margin, Rect, RichText, ScrollArea, Sense, Stroke,
    StrokeKind, Ui, Vec2,
};
use studio_ui_kit::icons::{paint_close_x, paint_star_dot};
use studio_ui_kit::tokens::{
    ACCENT_GREEN, ACCENT_GREEN_SOLID_BG, AMBER, AXIS_X, AXIS_Y, AXIS_Z, BG_HOVER, BG_SURFACE,
    BG_VOID, BORDER_STRONG, BORDER_SUBTLE, CHIP_RADIUS_U8, TEXT_MUTED, TEXT_PRIMARY,
    TEXT_SECONDARY,
};
use studio_ui_kit::widgets::{
    ButtonRole, PillTone, card_frame, collapsible_section, empty_state_card, icon_button,
    property_row, status_pill, styled_button,
};

/// Action emitted by [`regions_panel`] when the creator creates an element at the player's
/// position or tests a scene transition.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RegionsPanelAction {
    AddSceneHere,
    AddSpawnHere,
    AddPortalHere,
    TestLoadScene { scene: String, spawn: String },
}

/// Draws the Scenes & Regions editor panel for `registry`.
///
/// Mutates `registry` directly for inline edits and quick "+ Here" buttons, returning an optional
/// [`RegionsPanelAction`] so the host editor can record undo history or execute test transitions.
pub fn regions_panel(
    ui: &mut Ui,
    registry: &mut SceneRegistry,
    player_pos: [f32; 3],
) -> Option<RegionsPanelAction> {
    let mut action: Option<RegionsPanelAction> = None;

    let sel_key = Id::unique("studio_world_regions_selected_scene");
    let mut selected_idx = ui
        .data(|d| d.get_temp::<usize>(sel_key))
        .unwrap_or(0);
    if !registry.scenes.is_empty() && selected_idx >= registry.scenes.len() {
        selected_idx = registry.scenes.len() - 1;
    }

    // Helper to insert a new scene centered at `player_pos`
    let add_scene_here = |registry: &mut SceneRegistry, selected_idx: &mut usize| {
        let idx = registry.scenes.len() + 1;
        let id = unique_scene_id(registry, &format!("scene_{idx}"));
        let new_scene = SceneDef {
            id: id.clone(),
            display_name: format!("Scene {idx}"),
            bounds_min: [
                player_pos[0] - 24.0,
                player_pos[1] - 12.0,
                player_pos[2] - 24.0,
            ],
            bounds_max: [
                player_pos[0] + 24.0,
                player_pos[1] + 24.0,
                player_pos[2] + 24.0,
            ],
            spawns: vec![SpawnPoint {
                id: "default".to_owned(),
                pos: player_pos,
                yaw: 0.0,
            }],
            portals: Vec::new(),
            rules: SceneRules::default(),
        };
        if registry.start_scene.is_empty() {
            registry.start_scene = id;
        }
        registry.scenes.push(new_scene);
        *selected_idx = registry.scenes.len() - 1;
    };

    // Header bar
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("Scenes & Regions")
                .strong()
                .size(13.5)
                .color(TEXT_PRIMARY),
        );
        ui.label(
            RichText::new(format!(
                "({:.1}, {:.1}, {:.1})",
                player_pos[0], player_pos[1], player_pos[2]
            ))
            .small()
            .monospace()
            .color(TEXT_MUTED),
        )
        .on_hover_text("Current player position");
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if styled_button(ui, "+ Scene Here", ButtonRole::Secondary).clicked() {
                add_scene_here(registry, &mut selected_idx);
                action = Some(RegionsPanelAction::AddSceneHere);
            }
        });
    });

    if registry.scenes.is_empty() {
        ui.add_space(6.0);
        if empty_state_card(
            ui,
            "No Scenes or Regions Yet",
            "Define in-project scenes around your player position with custom spawns, portals, and atmosphere rules.",
            Some("+ Create Scene Here"),
        ) {
            add_scene_here(registry, &mut selected_idx);
            action = Some(RegionsPanelAction::AddSceneHere);
        }
        ui.data_mut(|d| d.insert_temp(sel_key, selected_idx));
        return action;
    }

    // Start scene picker
    property_row(ui, "Start Scene", None, |ui, control_w| {
        let start_label = if registry.start_scene.is_empty() {
            "(none)"
        } else {
            registry.start_scene.as_str()
        };
        egui::ComboBox::from_id_salt("regions_start_scene_combo")
            .selected_text(start_label)
            .width((control_w - 4.0).max(90.0))
            .show_ui(ui, |ui| {
                if ui
                    .selectable_label(registry.start_scene.is_empty(), "(none)")
                    .clicked()
                {
                    registry.start_scene.clear();
                }
                for scene in &registry.scenes {
                    let label = if scene.display_name.is_empty() {
                        scene.id.clone()
                    } else {
                        format!("{} ({})", scene.display_name, scene.id)
                    };
                    if ui
                        .selectable_label(registry.start_scene == scene.id, label)
                        .clicked()
                    {
                        registry.start_scene = scene.id.clone();
                    }
                }
            });
    });

    ui.separator();

    // Scene tabs / chips strip (with painted vector star for Start Scene — zero tofu glyphs!)
    let mut delete_scene_idx: Option<usize> = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(5.0, 5.0);
        for (i, scene) in registry.scenes.iter().enumerate() {
            let title = if scene.display_name.is_empty() {
                scene.id.as_str()
            } else {
                scene.display_name.as_str()
            };
            let is_start = registry.start_scene == scene.id;
            let is_selected = selected_idx == i;
            if draw_scene_chip(ui, title, is_selected, is_start).clicked() {
                selected_idx = i;
            }
        }
    });

    ui.separator();

    ScrollArea::vertical()
        .id_salt("regions_panel_scroll")
        .show(ui, |ui| {
            let scene = &mut registry.scenes[selected_idx];
            let scene_id_snapshot = scene.id.clone();
            let is_start_scene = registry.start_scene == scene.id;

            // Basic metadata & bounds
            card_frame().show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Scene Definition")
                            .strong()
                            .color(TEXT_PRIMARY),
                    );
                    if is_start_scene {
                        status_pill(ui, "Start", PillTone::Warn);
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if styled_button(ui, "Delete", ButtonRole::Danger).clicked() {
                            delete_scene_idx = Some(selected_idx);
                        }
                        if styled_button(ui, "Test Load", ButtonRole::Secondary).clicked() {
                            let default_spawn = scene
                                .spawns
                                .first()
                                .map(|sp| sp.id.clone())
                                .unwrap_or_default();
                            action = Some(RegionsPanelAction::TestLoadScene {
                                scene: scene_id_snapshot.clone(),
                                spawn: default_spawn,
                            });
                        }
                    });
                });

                ui.add_space(4.0);
                property_row(ui, "ID", None, |ui, w| {
                    ui.add(egui::TextEdit::singleline(&mut scene.id).desired_width(w));
                });
                property_row(ui, "Name", None, |ui, w| {
                    ui.add(egui::TextEdit::singleline(&mut scene.display_name).desired_width(w));
                });

                ui.add_space(2.0);
                draw_axis_vec3(ui, "Min", &mut scene.bounds_min, 0.5);
                draw_axis_vec3(ui, "Max", &mut scene.bounds_max, 0.5);
            });

            ui.add_space(6.0);

            // Scene rules (collapsed by default when empty)
            let rule_count = usize::from(scene.rules.time_ticks.is_some())
                + usize::from(scene.rules.weather.is_some())
                + usize::from(scene.rules.music.is_some())
                + scene.rules.gamerules.len();
            let rule_badge_str = format!("{rule_count} active");
            let rule_badge = (rule_count > 0).then_some((rule_badge_str.as_str(), PillTone::Info));

            collapsible_section(
                ui,
                ("regions_scene_rules", &scene_id_snapshot),
                "Scene Rules",
                rule_badge,
                rule_count > 0,
                |ui| {
                    card_frame().show(ui, |ui| {
                        // Optional time_ticks
                        let mut has_time = scene.rules.time_ticks.is_some();
                        ui.horizontal(|ui| {
                            if ui.checkbox(&mut has_time, "Time").changed() {
                                scene.rules.time_ticks = if has_time { Some(6000) } else { None };
                            }
                            if let Some(ticks) = &mut scene.rules.time_ticks {
                                ui.add(egui::DragValue::new(ticks).speed(100).range(0..=24000));
                            }
                        });

                        // Optional weather
                        let mut has_weather = scene.rules.weather.is_some();
                        ui.horizontal(|ui| {
                            if ui.checkbox(&mut has_weather, "Weather").changed() {
                                scene.rules.weather =
                                    if has_weather { Some("clear".to_owned()) } else { None };
                            }
                            if let Some(weather) = &mut scene.rules.weather {
                                egui::ComboBox::from_id_salt("regions_weather_combo")
                                    .selected_text(weather.as_str())
                                    .width(100.0)
                                    .show_ui(ui, |ui| {
                                        for opt in ["clear", "rain", "thunder"] {
                                            if ui.selectable_label(weather == opt, opt).clicked() {
                                                *weather = opt.to_owned();
                                            }
                                        }
                                    });
                            }
                        });

                        // Optional music
                        let mut music_str = scene.rules.music.clone().unwrap_or_default();
                        property_row(ui, "Music", None, |ui, w| {
                            if ui
                                .add(
                                    egui::TextEdit::singleline(&mut music_str)
                                        .hint_text("optional track id")
                                        .desired_width(w),
                                )
                                .changed()
                            {
                                scene.rules.music = if music_str.trim().is_empty() {
                                    None
                                } else {
                                    Some(music_str)
                                };
                            }
                        });

                        // Gamerules list
                        let mut remove_rule: Option<String> = None;
                        for (rule, val) in &mut scene.rules.gamerules {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(rule.as_str())
                                        .monospace()
                                        .small()
                                        .color(TEXT_SECONDARY),
                                );
                                let val_w = (ui.available_width() - 28.0).max(48.0);
                                ui.add(egui::TextEdit::singleline(val).desired_width(val_w));
                                if icon_button(
                                    ui,
                                    20.0,
                                    false,
                                    true,
                                    "Remove gamerule",
                                    paint_close_x,
                                )
                                .clicked()
                                {
                                    remove_rule = Some(rule.clone());
                                }
                            });
                        }
                        if let Some(k) = remove_rule {
                            scene.rules.gamerules.remove(&k);
                        }
                        ui.add_space(2.0);
                        if styled_button(ui, "+ doMobSpawning=false", ButtonRole::Secondary)
                            .clicked()
                        {
                            scene
                                .rules
                                .gamerules
                                .insert("doMobSpawning".to_owned(), "false".to_owned());
                        }
                    });
                },
            );

            ui.add_space(6.0);

            // Spawn points (clean 2-line card per spawn)
            card_frame().show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!("Spawn Points ({})", scene.spawns.len()))
                            .strong()
                            .color(TEXT_PRIMARY),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if styled_button(ui, "+ Spawn Here", ButtonRole::Secondary).clicked() {
                            let next_id = format!("spawn_{}", scene.spawns.len() + 1);
                            scene.spawns.push(SpawnPoint {
                                id: next_id,
                                pos: player_pos,
                                yaw: 0.0,
                            });
                            action = Some(RegionsPanelAction::AddSpawnHere);
                        }
                    });
                });

                if scene.spawns.is_empty() {
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new("No spawn points yet. Click + Spawn Here to mark one.")
                            .small()
                            .color(TEXT_MUTED),
                    );
                } else {
                    ui.add_space(4.0);
                    let mut remove_spawn: Option<usize> = None;
                    for (i, sp) in scene.spawns.iter_mut().enumerate() {
                        ui.push_id(("spawn_card", i), |ui| {
                            card_frame()
                                .fill(BG_VOID)
                                .inner_margin(Margin::symmetric(8, 6))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    // Line 1: Spawn ID + Go + Delete
                                    ui.horizontal(|ui| {
                                        let id_w = (ui.available_width() - 68.0).max(72.0);
                                        ui.add(
                                            egui::TextEdit::singleline(&mut sp.id)
                                                .hint_text("spawn_id")
                                                .desired_width(id_w),
                                        );
                                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                            if icon_button(
                                                ui,
                                                20.0,
                                                false,
                                                true,
                                                "Delete spawn point",
                                                paint_close_x,
                                            )
                                            .clicked()
                                            {
                                                remove_spawn = Some(i);
                                            }
                                            if styled_button(ui, "Go", ButtonRole::Secondary)
                                                .on_hover_text("Test Load Spawn")
                                                .clicked()
                                            {
                                                action = Some(RegionsPanelAction::TestLoadScene {
                                                    scene: scene.id.clone(),
                                                    spawn: sp.id.clone(),
                                                });
                                            }
                                        });
                                    });
                                    // Line 2: Coordinates + Yaw
                                    ui.horizontal_wrapped(|ui| {
                                        ui.label(RichText::new("X").strong().small().color(AXIS_X));
                                        ui.add(
                                            egui::DragValue::new(&mut sp.pos[0])
                                                .speed(0.2)
                                                .max_decimals(1),
                                        );
                                        ui.label(RichText::new("Y").strong().small().color(AXIS_Y));
                                        ui.add(
                                            egui::DragValue::new(&mut sp.pos[1])
                                                .speed(0.2)
                                                .max_decimals(1),
                                        );
                                        ui.label(RichText::new("Z").strong().small().color(AXIS_Z));
                                        ui.add(
                                            egui::DragValue::new(&mut sp.pos[2])
                                                .speed(0.2)
                                                .max_decimals(1),
                                        );
                                        ui.label(
                                            RichText::new("Yaw").small().color(TEXT_MUTED),
                                        );
                                        ui.add(
                                            egui::DragValue::new(&mut sp.yaw)
                                                .speed(1.0)
                                                .suffix("°")
                                                .max_decimals(0),
                                        );
                                    });
                                });
                        });
                        ui.add_space(4.0);
                    }
                    if let Some(i) = remove_spawn {
                        scene.spawns.remove(i);
                    }
                }
            });

            ui.add_space(6.0);

            // Portals (structured multi-row card per portal — zero crushing)
            card_frame().show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!("Portals ({})", scene.portals.len()))
                            .strong()
                            .color(TEXT_PRIMARY),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if styled_button(ui, "+ Portal Here", ButtonRole::Secondary).clicked() {
                            let next_id = format!("portal_{}", scene.portals.len() + 1);
                            scene.portals.push(Portal {
                                id: next_id,
                                center: player_pos,
                                size: [2.5, 3.0, 2.5],
                                target_scene: scene.id.clone(),
                                target_spawn: "default".to_owned(),
                                fade_s: 0.6,
                            });
                            action = Some(RegionsPanelAction::AddPortalHere);
                        }
                    });
                });

                if scene.portals.is_empty() {
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new("No portals yet. Click + Portal Here to place a transition volume.")
                            .small()
                            .color(TEXT_MUTED),
                    );
                } else {
                    ui.add_space(4.0);
                    let mut remove_portal: Option<usize> = None;
                    for (i, portal) in scene.portals.iter_mut().enumerate() {
                        ui.push_id(("portal_card", i), |ui| {
                            card_frame()
                                .fill(BG_VOID)
                                .inner_margin(Margin::symmetric(8, 6))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    // Line 1: Portal ID + Test + Delete
                                    ui.horizontal(|ui| {
                                        let id_w = (ui.available_width() - 78.0).max(72.0);
                                        ui.add(
                                            egui::TextEdit::singleline(&mut portal.id)
                                                .hint_text("portal_id")
                                                .desired_width(id_w),
                                        );
                                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                            if icon_button(
                                                ui,
                                                20.0,
                                                false,
                                                true,
                                                "Delete portal",
                                                paint_close_x,
                                            )
                                            .clicked()
                                            {
                                                remove_portal = Some(i);
                                            }
                                            if styled_button(ui, "Test", ButtonRole::Secondary)
                                                .on_hover_text("Test portal transition")
                                                .clicked()
                                            {
                                                action = Some(RegionsPanelAction::TestLoadScene {
                                                    scene: portal.target_scene.clone(),
                                                    spawn: portal.target_spawn.clone(),
                                                });
                                            }
                                        });
                                    });

                                    // Line 2: Destination scene/spawn + fade duration
                                    ui.horizontal(|ui| {
                                        ui.label(RichText::new("To").small().color(TEXT_MUTED));
                                        let avail = (ui.available_width() - 78.0).max(96.0);
                                        let half = (avail * 0.5 - 6.0).max(42.0);
                                        ui.add(
                                            egui::TextEdit::singleline(&mut portal.target_scene)
                                                .hint_text("scene")
                                                .desired_width(half),
                                        );
                                        ui.label(RichText::new("/").small().color(TEXT_MUTED));
                                        ui.add(
                                            egui::TextEdit::singleline(&mut portal.target_spawn)
                                                .hint_text("spawn")
                                                .desired_width(half),
                                        );
                                        ui.add(
                                            egui::DragValue::new(&mut portal.fade_s)
                                                .prefix("Fade ")
                                                .suffix("s")
                                                .speed(0.05)
                                                .range(0.0..=5.0)
                                                .max_decimals(2),
                                        );
                                    });

                                    // Compact volume transform controls
                                    ui.horizontal_wrapped(|ui| {
                                        ui.label(RichText::new("Pos").small().color(TEXT_MUTED));
                                        ui.label(RichText::new("X").strong().small().color(AXIS_X));
                                        ui.add(
                                            egui::DragValue::new(&mut portal.center[0])
                                                .speed(0.2)
                                                .max_decimals(1),
                                        );
                                        ui.label(RichText::new("Y").strong().small().color(AXIS_Y));
                                        ui.add(
                                            egui::DragValue::new(&mut portal.center[1])
                                                .speed(0.2)
                                                .max_decimals(1),
                                        );
                                        ui.label(RichText::new("Z").strong().small().color(AXIS_Z));
                                        ui.add(
                                            egui::DragValue::new(&mut portal.center[2])
                                                .speed(0.2)
                                                .max_decimals(1),
                                        );
                                        ui.label(RichText::new("Size").small().color(TEXT_MUTED));
                                        ui.add(
                                            egui::DragValue::new(&mut portal.size[0])
                                                .prefix("W ")
                                                .speed(0.1)
                                                .range(0.2..=64.0)
                                                .max_decimals(1),
                                        );
                                        ui.add(
                                            egui::DragValue::new(&mut portal.size[1])
                                                .prefix("H ")
                                                .speed(0.1)
                                                .range(0.2..=64.0)
                                                .max_decimals(1),
                                        );
                                        ui.add(
                                            egui::DragValue::new(&mut portal.size[2])
                                                .prefix("D ")
                                                .speed(0.1)
                                                .range(0.2..=64.0)
                                                .max_decimals(1),
                                        );
                                    });
                                });
                        });
                        ui.add_space(4.0);
                    }
                    if let Some(i) = remove_portal {
                        scene.portals.remove(i);
                    }
                }
            });
        });

    if let Some(idx) = delete_scene_idx {
        let removed_id = registry.scenes.remove(idx).id;
        if registry.start_scene == removed_id {
            registry.start_scene = registry
                .scenes
                .first()
                .map(|s| s.id.clone())
                .unwrap_or_default();
        }
        selected_idx = selected_idx.saturating_sub(1);
    }

    ui.data_mut(|d| d.insert_temp(sel_key, selected_idx));
    action
}

/// Paints a scene selector chip with an optional crisp vector star marker (zero tofu glyphs).
fn draw_scene_chip(ui: &mut Ui, title: &str, selected: bool, is_start: bool) -> egui::Response {
    let font = egui::FontId::proportional(11.5);
    let fg = if selected { Color32::WHITE } else { TEXT_PRIMARY };
    let galley = ui.painter().layout_no_wrap(title.to_owned(), font, fg);
    let star_w = if is_start { 14.0 } else { 0.0 };
    let pad = Vec2::new(8.0, 4.0);
    let desired = Vec2::new(galley.size().x + star_w + pad.x * 2.0, 22.0);
    let (rect, response) = ui.allocate_exact_size(desired, Sense::click());

    if ui.is_rect_visible(rect) {
        let (fill, stroke) = if selected {
            (ACCENT_GREEN_SOLID_BG, Stroke::new(1.2, ACCENT_GREEN))
        } else if response.hovered() {
            (BG_HOVER, Stroke::new(1.0, BORDER_STRONG))
        } else {
            (BG_SURFACE, Stroke::new(1.0, BORDER_SUBTLE))
        };
        let painter = ui.painter();
        painter.rect(
            rect,
            CornerRadius::same(CHIP_RADIUS_U8),
            fill,
            stroke,
            StrokeKind::Inside,
        );

        let mut text_x = rect.left() + pad.x;
        if is_start {
            let star_rect = Rect::from_center_size(
                egui::Pos2::new(rect.left() + pad.x + 5.0, rect.center().y),
                Vec2::splat(10.0),
            );
            paint_star_dot(painter, star_rect, AMBER);
            text_x += star_w;
        }
        painter.galley(
            egui::Pos2::new(text_x, rect.center().y - galley.size().y * 0.5),
            galley,
            fg,
        );
    }

    if is_start {
        response.on_hover_text("Start Scene")
    } else {
        response
    }
}

fn draw_axis_vec3(ui: &mut Ui, label: &str, v: &mut [f32; 3], speed: f64) {
    ui.horizontal_wrapped(|ui| {
        ui.add_sized(
            Vec2::new(34.0, 18.0),
            egui::Label::new(RichText::new(label).small().color(TEXT_SECONDARY)),
        );
        ui.label(RichText::new("X").strong().small().color(AXIS_X));
        ui.add(egui::DragValue::new(&mut v[0]).speed(speed).max_decimals(1));
        ui.label(RichText::new("Y").strong().small().color(AXIS_Y));
        ui.add(egui::DragValue::new(&mut v[1]).speed(speed).max_decimals(1));
        ui.label(RichText::new("Z").strong().small().color(AXIS_Z));
        ui.add(egui::DragValue::new(&mut v[2]).speed(speed).max_decimals(1));
    });
}

fn unique_scene_id(registry: &SceneRegistry, base: &str) -> String {
    if registry.scene(base).is_none() {
        return base.to_owned();
    }
    for n in 2..=999 {
        let candidate = format!("{base}_{n}");
        if registry.scene(&candidate).is_none() {
            return candidate;
        }
    }
    format!("{base}_new")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_regions_panel_renders_empty_state_card_cleanly() {
        let ctx = egui::Context::default();
        let mut reg = SceneRegistry::default();
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                Vec2::new(280.0, 540.0),
            )),
            ..Default::default()
        };
        let mut out = ctx.run_ui(raw, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                assert!(regions_panel(ui, &mut reg, [0.0, 64.0, 0.0]).is_none());
            });
        });
        out.textures_delta.clear();
    }
}
