//! Live editor panel for customizing an experience's Main Menu, HUD layout,
//! Player Controller Mode, autonomous NPC behaviors & waypoints, and World Interactions.

use crate::controller_modes::PlayerControllerMode;
use crate::menu_hud::{ExperienceUiConfig, MenuButtonAction, MenuButtonDef, MenuStyle};
use crate::npc_ai::{InteractionKind, NpcAgentState, NpcBehaviorKind, NpcWorldState, WorldInteraction};
use crate::panels::ACCENT_GREEN;
use egui::{Color32, RichText, Ui};
use glam::Vec3;

/// Renders the modular Experience UI, Main Menu, HUD, Controller Mode, NPC AI, and Interaction editor.
///
/// Returns `true` if `cfg` or `npcs` was modified.
pub fn ui_menu_editor_panel(
    ui: &mut Ui,
    cfg: &mut ExperienceUiConfig,
    npcs: &mut NpcWorldState,
    preview_menu: &mut bool,
) -> bool {
    let mut changed = false;

    ui.horizontal_wrapped(|ui| {
        ui.strong("Experience UI & NPCs");
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let label = if *preview_menu {
                RichText::new("● Previewing Menu").strong().color(ACCENT_GREEN)
            } else {
                RichText::new("Preview Main Menu")
            };
            if ui.selectable_label(*preview_menu, label).clicked() {
                *preview_menu = !*preview_menu;
            }
        });
    });
    ui.separator();

    egui::ScrollArea::vertical()
        .id_salt("studio_gameplay_ui_menu_editor_scroll")
        .show(ui, |ui| {
            // ── 1. Player Controller Mode ────────────────────────────────────
            egui::CollapsingHeader::new(RichText::new("Player Controller Mode").strong())
                .default_open(true)
                .show(ui, |ui| {
                    egui::ComboBox::from_id_salt("exp_player_controller_mode")
                        .selected_text(cfg.player_mode.label())
                        .width((ui.available_width() - 8.0).max(150.0))
                        .show_ui(ui, |ui| {
                            for mode in PlayerControllerMode::ALL {
                                if ui
                                    .selectable_value(&mut cfg.player_mode, mode, mode.label())
                                    .changed()
                                {
                                    changed = true;
                                }
                            }
                        });
                    ui.label(
                        RichText::new(cfg.player_mode.description())
                            .small()
                            .color(Color32::from_rgb(160, 168, 184)),
                    );

                    if cfg.player_mode == PlayerControllerMode::LaneRunner3D {
                        ui.add_space(4.0);
                        ui.label(RichText::new("Lane Runner 3D Settings").small().strong());
                        egui::Grid::new("lane_runner_cfg_grid")
                            .num_columns(2)
                            .spacing([8.0, 4.0])
                            .show(ui, |ui| {
                                ui.label("Lane Spacing");
                                changed |= ui
                                    .add(
                                        egui::DragValue::new(&mut cfg.lane_runner.lane_spacing)
                                            .speed(0.1)
                                            .range(1.0..=6.0),
                                    )
                                    .changed();
                                ui.end_row();

                                ui.label("Base Speed");
                                changed |= ui
                                    .add(
                                        egui::DragValue::new(&mut cfg.lane_runner.base_speed)
                                            .speed(0.2)
                                            .range(2.0..=40.0),
                                    )
                                    .changed();
                                ui.end_row();

                                ui.label("Max Speed");
                                changed |= ui
                                    .add(
                                        egui::DragValue::new(&mut cfg.lane_runner.max_speed)
                                            .speed(0.2)
                                            .range(4.0..=60.0),
                                    )
                                    .changed();
                                ui.end_row();

                                ui.label("Accel / sec");
                                changed |= ui
                                    .add(
                                        egui::DragValue::new(&mut cfg.lane_runner.accel_per_sec)
                                            .speed(0.05)
                                            .range(0.0..=10.0),
                                    )
                                    .changed();
                                ui.end_row();

                                ui.label("Jump Velocity");
                                changed |= ui
                                    .add(
                                        egui::DragValue::new(&mut cfg.lane_runner.jump_velocity)
                                            .speed(0.2)
                                            .range(3.0..=25.0),
                                    )
                                    .changed();
                                ui.end_row();

                                ui.label("Slide Secs");
                                changed |= ui
                                    .add(
                                        egui::DragValue::new(&mut cfg.lane_runner.slide_duration)
                                            .speed(0.05)
                                            .range(0.2..=2.5),
                                    )
                                    .changed();
                                ui.end_row();

                                ui.label("Start Z");
                                changed |= ui
                                    .add(
                                        egui::DragValue::new(&mut cfg.lane_runner.start_z)
                                            .speed(0.5),
                                    )
                                    .changed();
                                ui.end_row();
                            });
                    }
                });

            ui.add_space(4.0);

            // ── 2. Main Menu Configuration ───────────────────────────────────
            egui::CollapsingHeader::new(RichText::new("Main Menu").strong())
                .default_open(true)
                .show(ui, |ui| {
                    changed |= ui
                        .checkbox(&mut cfg.main_menu.enabled, "Show Main Menu on Launch")
                        .changed();

                    ui.horizontal(|ui| {
                        ui.label("Theme");
                        egui::ComboBox::from_id_salt("exp_main_menu_theme")
                            .selected_text(cfg.main_menu.theme.label())
                            .show_ui(ui, |ui| {
                                for style in MenuStyle::ALL {
                                    if ui
                                        .selectable_value(
                                            &mut cfg.main_menu.theme,
                                            style,
                                            style.label(),
                                        )
                                        .changed()
                                    {
                                        changed = true;
                                    }
                                }
                            });
                    });

                    ui.horizontal(|ui| {
                        ui.label("Title");
                        changed |= ui
                            .add(
                                egui::TextEdit::singleline(&mut cfg.main_menu.title)
                                    .desired_width(f32::INFINITY),
                            )
                            .changed();
                    });
                    ui.horizontal(|ui| {
                        ui.label("Subtitle");
                        changed |= ui
                            .add(
                                egui::TextEdit::singleline(&mut cfg.main_menu.subtitle)
                                    .desired_width(f32::INFINITY),
                            )
                            .changed();
                    });

                    ui.horizontal(|ui| {
                        ui.label("Cam Pos");
                        for (axis, prefix) in [(0, "X "), (1, "Y "), (2, "Z ")] {
                            changed |= ui
                                .add(
                                    egui::DragValue::new(&mut cfg.main_menu.bg_camera_pos[axis])
                                        .prefix(prefix)
                                        .speed(0.2),
                                )
                                .changed();
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label("Cam Aim");
                        for (axis, prefix) in [(0, "X "), (1, "Y "), (2, "Z ")] {
                            changed |= ui
                                .add(
                                    egui::DragValue::new(
                                        &mut cfg.main_menu.bg_camera_target[axis],
                                    )
                                    .prefix(prefix)
                                    .speed(0.2),
                                )
                                .changed();
                        }
                    });

                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Buttons").small().strong());
                        if ui
                            .small_button(RichText::new("+ Button").color(ACCENT_GREEN))
                            .clicked()
                        {
                            cfg.main_menu.buttons.push(MenuButtonDef {
                                label: "Custom Action".to_string(),
                                action: MenuButtonAction::FireLogicEvent("on_menu_action".into()),
                            });
                            changed = true;
                        }
                    });

                    let mut remove_btn: Option<usize> = None;
                    for (idx, btn) in cfg.main_menu.buttons.iter_mut().enumerate() {
                        ui.push_id(("menu_btn_edit", idx), |ui| {
                            ui.horizontal(|ui| {
                                changed |= ui
                                    .add(
                                        egui::TextEdit::singleline(&mut btn.label)
                                            .desired_width(115.0)
                                            .hint_text("Label"),
                                    )
                                    .changed();
                                egui::ComboBox::from_id_salt("action_combo")
                                    .selected_text(btn.action.label())
                                    .width(105.0)
                                    .show_ui(ui, |ui| {
                                        if ui
                                            .selectable_label(
                                                matches!(
                                                    btn.action,
                                                    MenuButtonAction::StartExperience
                                                ),
                                                "Start Experience",
                                            )
                                            .clicked()
                                        {
                                            btn.action = MenuButtonAction::StartExperience;
                                            changed = true;
                                        }
                                        if ui
                                            .selectable_label(
                                                matches!(btn.action, MenuButtonAction::Resume),
                                                "Resume",
                                            )
                                            .clicked()
                                        {
                                            btn.action = MenuButtonAction::Resume;
                                            changed = true;
                                        }
                                        if ui
                                            .selectable_label(
                                                matches!(btn.action, MenuButtonAction::OpenOptions),
                                                "Open Options",
                                            )
                                            .clicked()
                                        {
                                            btn.action = MenuButtonAction::OpenOptions;
                                            changed = true;
                                        }
                                        if ui
                                            .selectable_label(
                                                matches!(
                                                    btn.action,
                                                    MenuButtonAction::FireLogicEvent(_)
                                                ),
                                                "Fire Logic Event",
                                            )
                                            .clicked()
                                        {
                                            if !matches!(
                                                btn.action,
                                                MenuButtonAction::FireLogicEvent(_)
                                            ) {
                                                btn.action = MenuButtonAction::FireLogicEvent(
                                                    "custom_event".into(),
                                                );
                                            }
                                            changed = true;
                                        }
                                        if ui
                                            .selectable_label(
                                                matches!(
                                                    btn.action,
                                                    MenuButtonAction::QuitToEditor
                                                ),
                                                "Quit to Editor",
                                            )
                                            .clicked()
                                        {
                                            btn.action = MenuButtonAction::QuitToEditor;
                                            changed = true;
                                        }
                                    });
                                if ui
                                    .small_button(
                                        RichText::new("×").color(Color32::from_rgb(235, 95, 95)),
                                    )
                                    .clicked()
                                {
                                    remove_btn = Some(idx);
                                }
                            });
                            if let MenuButtonAction::FireLogicEvent(ev_name) = &mut btn.action {
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new("  Event:").small().weak());
                                    changed |= ui
                                        .add(
                                            egui::TextEdit::singleline(ev_name)
                                                .desired_width(f32::INFINITY),
                                        )
                                        .changed();
                                });
                            }
                        });
                    }
                    if let Some(i) = remove_btn {
                        cfg.main_menu.buttons.remove(i);
                        changed = true;
                    }
                });

            ui.add_space(4.0);

            // ── 3. Custom Studio HUD Overlays ────────────────────────────────
            egui::CollapsingHeader::new(RichText::new("Custom Studio HUD Overlays").strong())
                .default_open(true)
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        changed |= ui
                            .checkbox(&mut cfg.hud.show_objective, "Objective Tracker")
                            .changed();
                        changed |= ui
                            .checkbox(&mut cfg.hud.show_score_counter, "Arcade Score / Coins HUD")
                            .changed();
                    });
                    ui.horizontal(|ui| {
                        ui.label("Objective");
                        changed |= ui
                            .add(
                                egui::TextEdit::singleline(&mut cfg.hud.objective_text)
                                    .hint_text("Follow Chloe to the cave...")
                                    .desired_width(f32::INFINITY),
                            )
                            .changed();
                    });
                    if cfg.hud.show_score_counter {
                        ui.horizontal(|ui| {
                            ui.label("Score Label");
                            changed |= ui
                                .add(
                                    egui::TextEdit::singleline(&mut cfg.hud.score_label)
                                        .desired_width(f32::INFINITY),
                                )
                                .changed();
                        });
                    }
                });

            ui.add_space(4.0);

            // ── 4. Autonomous NPC AI Behaviors ───────────────────────────────
            egui::CollapsingHeader::new(
                RichText::new(format!("NPC AI Agents ({})", npcs.agents.len())).strong(),
            )
            .default_open(true)
            .show(ui, |ui| {
                if ui
                    .small_button(RichText::new("+ Add NPC Agent").color(ACCENT_GREEN))
                    .clicked()
                {
                    let n = npcs.agents.len() + 1;
                    npcs.agents.push(NpcAgentState::new(
                        format!("NPC_{n}"),
                        Vec3::new(0.0, 0.0, 4.0),
                        NpcBehaviorKind::LookAtPlayer,
                    ));
                    changed = true;
                }

                let mut delete_agent: Option<usize> = None;
                for (idx, agent) in npcs.agents.iter_mut().enumerate() {
                    ui.push_id(("npc_agent_card", idx), |ui| {
                        ui.separator();
                        ui.horizontal(|ui| {
                            ui.label("Actor");
                            changed |= ui
                                .add(
                                    egui::TextEdit::singleline(&mut agent.actor_name)
                                        .desired_width(120.0),
                                )
                                .changed();
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui
                                        .small_button(
                                            RichText::new("×")
                                                .color(Color32::from_rgb(235, 95, 95)),
                                        )
                                        .clicked()
                                    {
                                        delete_agent = Some(idx);
                                    }
                                },
                            );
                        });

                        ui.horizontal(|ui| {
                            ui.label("Pos");
                            changed |= ui
                                .add(egui::DragValue::new(&mut agent.pos.x).prefix("X ").speed(0.1))
                                .changed();
                            changed |= ui
                                .add(egui::DragValue::new(&mut agent.pos.y).prefix("Y ").speed(0.1))
                                .changed();
                            changed |= ui
                                .add(egui::DragValue::new(&mut agent.pos.z).prefix("Z ").speed(0.1))
                                .changed();
                        });

                        ui.horizontal(|ui| {
                            ui.label("Behavior");
                            egui::ComboBox::from_id_salt("npc_behavior_combo")
                                .selected_text(agent.behavior.label())
                                .show_ui(ui, |ui| {
                                    if ui
                                        .selectable_label(
                                            matches!(agent.behavior, NpcBehaviorKind::Idle),
                                            "Idle",
                                        )
                                        .clicked()
                                    {
                                        agent.behavior = NpcBehaviorKind::Idle;
                                        changed = true;
                                    }
                                    if ui
                                        .selectable_label(
                                            matches!(agent.behavior, NpcBehaviorKind::LookAtPlayer),
                                            "Look at Player",
                                        )
                                        .clicked()
                                    {
                                        agent.behavior = NpcBehaviorKind::LookAtPlayer;
                                        changed = true;
                                    }
                                    if ui
                                        .selectable_label(
                                            matches!(
                                                agent.behavior,
                                                NpcBehaviorKind::FollowPlayer { .. }
                                            ),
                                            "Follow Player",
                                        )
                                        .clicked()
                                    {
                                        if !matches!(
                                            agent.behavior,
                                            NpcBehaviorKind::FollowPlayer { .. }
                                        ) {
                                            agent.behavior = NpcBehaviorKind::FollowPlayer {
                                                min_dist: 2.4,
                                                speed: 3.6,
                                            };
                                        }
                                        changed = true;
                                    }
                                    if ui
                                        .selectable_label(
                                            matches!(
                                                agent.behavior,
                                                NpcBehaviorKind::PatrolWaypoints { .. }
                                            ),
                                            "Patrol Waypoints",
                                        )
                                        .clicked()
                                    {
                                        if !matches!(
                                            agent.behavior,
                                            NpcBehaviorKind::PatrolWaypoints { .. }
                                        ) {
                                            agent.behavior = NpcBehaviorKind::PatrolWaypoints {
                                                points: vec![
                                                    agent.pos,
                                                    agent.pos + Vec3::new(4.0, 0.0, 0.0),
                                                ],
                                                speed: 3.2,
                                                loop_path: true,
                                            };
                                            agent.current_waypoint = 0;
                                        }
                                        changed = true;
                                    }
                                    if ui
                                        .selectable_label(
                                            matches!(
                                                agent.behavior,
                                                NpcBehaviorKind::LeadPlayerTo { .. }
                                            ),
                                            "Lead Player To",
                                        )
                                        .clicked()
                                    {
                                        if !matches!(
                                            agent.behavior,
                                            NpcBehaviorKind::LeadPlayerTo { .. }
                                        ) {
                                            agent.behavior = NpcBehaviorKind::LeadPlayerTo {
                                                points: vec![agent.pos + Vec3::new(0.0, 0.0, 8.0)],
                                                wait_dist: 6.5,
                                                speed: 3.8,
                                            };
                                            agent.current_waypoint = 0;
                                        }
                                        changed = true;
                                    }
                                });
                        });

                        match &mut agent.behavior {
                            NpcBehaviorKind::Idle | NpcBehaviorKind::LookAtPlayer => {}
                            NpcBehaviorKind::FollowPlayer { min_dist, speed } => {
                                ui.horizontal(|ui| {
                                    ui.label("Min Dist");
                                    changed |= ui
                                        .add(
                                            egui::DragValue::new(min_dist)
                                                .speed(0.1)
                                                .range(0.5..=20.0),
                                        )
                                        .changed();
                                    ui.label("Speed");
                                    changed |= ui
                                        .add(
                                            egui::DragValue::new(speed)
                                                .speed(0.1)
                                                .range(0.5..=15.0),
                                        )
                                        .changed();
                                });
                            }
                            NpcBehaviorKind::PatrolWaypoints {
                                points,
                                speed,
                                loop_path,
                            } => {
                                ui.horizontal(|ui| {
                                    ui.label("Speed");
                                    changed |= ui
                                        .add(
                                            egui::DragValue::new(speed)
                                                .speed(0.1)
                                                .range(0.5..=15.0),
                                        )
                                        .changed();
                                    changed |= ui.checkbox(loop_path, "Loop").changed();
                                });
                                changed |= edit_waypoints_list(ui, points);
                            }
                            NpcBehaviorKind::LeadPlayerTo {
                                points,
                                wait_dist,
                                speed,
                            } => {
                                ui.horizontal(|ui| {
                                    ui.label("Wait Dist");
                                    changed |= ui
                                        .add(
                                            egui::DragValue::new(wait_dist)
                                                .speed(0.2)
                                                .range(1.5..=25.0),
                                        )
                                        .changed();
                                    ui.label("Speed");
                                    changed |= ui
                                        .add(
                                            egui::DragValue::new(speed)
                                                .speed(0.1)
                                                .range(0.5..=15.0),
                                        )
                                        .changed();
                                });
                                changed |= edit_waypoints_list(ui, points);
                            }
                        }
                    });
                }
                if let Some(i) = delete_agent {
                    npcs.agents.remove(i);
                    changed = true;
                }
            });

            ui.add_space(4.0);

            // ── 5. World Interactions ────────────────────────────────────────
            egui::CollapsingHeader::new(
                RichText::new(format!("World Interactions ({})", npcs.interactions.len())).strong(),
            )
            .default_open(false)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    if ui
                        .small_button(RichText::new("+ Add Interaction").color(ACCENT_GREEN))
                        .clicked()
                    {
                        let n = npcs.interactions.len() + 1;
                        npcs.interactions.push(WorldInteraction {
                            id: format!("interaction_{n}"),
                            label: "[E] Inspect".to_string(),
                            kind: InteractionKind::InspectPoint,
                            position: Vec3::ZERO,
                            radius: 3.0,
                            event_name: format!("inspect_{n}"),
                            one_shot: false,
                            triggered: false,
                            ..WorldInteraction::default()
                        });
                        changed = true;
                    }
                    if ui.small_button("Reset Triggered").clicked() {
                        npcs.reset_triggers();
                        changed = true;
                    }
                });

                let mut delete_inter: Option<usize> = None;
                for (idx, inter) in npcs.interactions.iter_mut().enumerate() {
                    ui.push_id(("world_interaction_card", idx), |ui| {
                        ui.separator();
                        ui.horizontal(|ui| {
                            ui.label("ID");
                            changed |= ui
                                .add(egui::TextEdit::singleline(&mut inter.id).desired_width(110.0))
                                .changed();
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui
                                        .small_button(
                                            RichText::new("×")
                                                .color(Color32::from_rgb(235, 95, 95)),
                                        )
                                        .clicked()
                                    {
                                        delete_inter = Some(idx);
                                    }
                                },
                            );
                        });
                        ui.horizontal(|ui| {
                            ui.label("Label");
                            changed |= ui
                                .add(
                                    egui::TextEdit::singleline(&mut inter.label)
                                        .desired_width(f32::INFINITY),
                                )
                                .changed();
                        });
                        ui.horizontal(|ui| {
                            ui.label("Kind");
                            egui::ComboBox::from_id_salt("interaction_kind_combo")
                                .selected_text(inter.kind.label())
                                .show_ui(ui, |ui| {
                                    if ui
                                        .selectable_label(
                                            matches!(inter.kind, InteractionKind::NpcTalk { .. }),
                                            "NPC Talk",
                                        )
                                        .clicked()
                                    {
                                        if !matches!(inter.kind, InteractionKind::NpcTalk { .. }) {
                                            inter.kind = InteractionKind::NpcTalk {
                                                npc_name: "Chloe".to_string(),
                                            };
                                        }
                                        changed = true;
                                    }
                                    if ui
                                        .selectable_label(
                                            matches!(inter.kind, InteractionKind::InspectPoint),
                                            "Inspect Point",
                                        )
                                        .clicked()
                                    {
                                        inter.kind = InteractionKind::InspectPoint;
                                        changed = true;
                                    }
                                    if ui
                                        .selectable_label(
                                            matches!(
                                                inter.kind,
                                                InteractionKind::PickupItem { .. }
                                            ),
                                            "Pickup Item",
                                        )
                                        .clicked()
                                    {
                                        if !matches!(inter.kind, InteractionKind::PickupItem { .. })
                                        {
                                            inter.kind = InteractionKind::PickupItem {
                                                item_id: "minecraft:lantern".to_string(),
                                                count: 1,
                                            };
                                        }
                                        changed = true;
                                    }
                                    if ui
                                        .selectable_label(
                                            matches!(inter.kind, InteractionKind::ZoneTrigger),
                                            "Zone Trigger",
                                        )
                                        .clicked()
                                    {
                                        inter.kind = InteractionKind::ZoneTrigger;
                                        changed = true;
                                    }
                                    if ui
                                        .selectable_label(
                                            matches!(
                                                inter.kind,
                                                InteractionKind::CommandTrigger { .. }
                                            ),
                                            "Command Trigger",
                                        )
                                        .clicked()
                                    {
                                        if !matches!(
                                            inter.kind,
                                            InteractionKind::CommandTrigger { .. }
                                        ) {
                                            inter.kind = InteractionKind::CommandTrigger {
                                                auto_trigger: false,
                                            };
                                        }
                                        changed = true;
                                    }
                                });
                        });

                        match &mut inter.kind {
                            InteractionKind::NpcTalk { npc_name } => {
                                ui.horizontal(|ui| {
                                    ui.label("NPC");
                                    changed |= ui
                                        .add(
                                            egui::TextEdit::singleline(npc_name)
                                                .desired_width(f32::INFINITY),
                                        )
                                        .changed();
                                });
                            }
                            InteractionKind::PickupItem { item_id, count } => {
                                ui.horizontal(|ui| {
                                    ui.label("Item");
                                    changed |= ui
                                        .add(
                                            egui::TextEdit::singleline(item_id)
                                                .desired_width(120.0),
                                        )
                                        .changed();
                                    changed |= ui
                                        .add(egui::DragValue::new(count).range(1..=64))
                                        .changed();
                                });
                            }
                            InteractionKind::CommandTrigger { auto_trigger } => {
                                changed |= ui
                                    .checkbox(auto_trigger, "Auto-Trigger on Enter")
                                    .changed();
                            }
                            InteractionKind::InspectPoint | InteractionKind::ZoneTrigger => {}
                        }

                        ui.horizontal(|ui| {
                            ui.label("Pos");
                            changed |= ui
                                .add(
                                    egui::DragValue::new(&mut inter.position.x)
                                        .prefix("X ")
                                        .speed(0.1),
                                )
                                .changed();
                            changed |= ui
                                .add(
                                    egui::DragValue::new(&mut inter.position.y)
                                        .prefix("Y ")
                                        .speed(0.1),
                                )
                                .changed();
                            changed |= ui
                                .add(
                                    egui::DragValue::new(&mut inter.position.z)
                                        .prefix("Z ")
                                        .speed(0.1),
                                )
                                .changed();
                        });
                        ui.horizontal(|ui| {
                            ui.label("Radius");
                            changed |= ui
                                .add(
                                    egui::DragValue::new(&mut inter.radius)
                                        .speed(0.1)
                                        .range(0.5..=32.0),
                                )
                                .changed();
                            changed |= ui.checkbox(&mut inter.one_shot, "One-Shot").changed();
                        });
                        ui.horizontal(|ui| {
                            ui.label("Event");
                            changed |= ui
                                .add(
                                    egui::TextEdit::singleline(&mut inter.event_name)
                                        .desired_width(f32::INFINITY),
                                )
                                .changed();
                        });
                        ui.horizontal(|ui| {
                            ui.label("MC Cmd");
                            changed |= ui
                                .add(
                                    egui::TextEdit::singleline(&mut inter.mc_command)
                                        .hint_text("/time set midnight")
                                        .desired_width(f32::INFINITY),
                                )
                                .changed();
                        });
                        ui.horizontal(|ui| {
                            ui.label("Rhai");
                            changed |= ui
                                .add(
                                    egui::TextEdit::singleline(&mut inter.rhai_snippet)
                                        .hint_text("Inline Rhai snippet...")
                                        .desired_width(f32::INFINITY),
                                )
                                .changed();
                        });
                        ui.horizontal(|ui| {
                            ui.label("Gizmo");
                            changed |= ui.color_edit_button_srgb(&mut inter.color_rgb).changed();
                        });
                    });
                }
                if let Some(i) = delete_inter {
                    npcs.interactions.remove(i);
                    changed = true;
                }
            });
        });

    changed
}

fn edit_waypoints_list(ui: &mut Ui, points: &mut Vec<Vec3>) -> bool {
    let mut changed = false;
    let mut remove_idx: Option<usize> = None;
    for (idx, pt) in points.iter_mut().enumerate() {
        ui.push_id(("wp", idx), |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("#{idx}")).monospace().small());
                changed |= ui
                    .add(egui::DragValue::new(&mut pt.x).prefix("X ").speed(0.1))
                    .changed();
                changed |= ui
                    .add(egui::DragValue::new(&mut pt.y).prefix("Y ").speed(0.1))
                    .changed();
                changed |= ui
                    .add(egui::DragValue::new(&mut pt.z).prefix("Z ").speed(0.1))
                    .changed();
                if ui.small_button("×").clicked() {
                    remove_idx = Some(idx);
                }
            });
        });
    }
    if let Some(i) = remove_idx {
        points.remove(i);
        changed = true;
    }
    if ui.small_button("+ Waypoint").clicked() {
        let next = points
            .last()
            .copied()
            .map(|p| p + Vec3::new(0.0, 0.0, 4.0))
            .unwrap_or(Vec3::ZERO);
        points.push(next);
        changed = true;
    }
    changed
}
