//! Live editor panel for customizing an experience's Main Menu, HUD layout,
//! Player Controller Mode, autonomous NPC behaviors & waypoints, and World Interactions.

use crate::controller_modes::PlayerControllerMode;
use crate::menu_hud::{ExperienceUiConfig, MenuButtonAction, MenuButtonDef, MenuStyle};
use crate::npc_ai::{InteractionKind, NpcAgentState, NpcBehaviorKind, NpcWorldState, WorldInteraction};
use egui::{RichText, Sense, Ui, Vec2};
use glam::Vec3;
use studio_ui_kit::{
    ACCENT_GREEN_BRIGHT, ButtonRole, PillTone, TEXT_MUTED, TEXT_PRIMARY, TEXT_SECONDARY,
    card_frame, collapsible_section, empty_state_card, icon_button, paint_close_x, property_row,
    property_slider, styled_button,
};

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
        ui.label(
            RichText::new("Experience UI & NPCs")
                .strong()
                .size(12.5)
                .color(TEXT_PRIMARY),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let role = if *preview_menu {
                ButtonRole::Primary
            } else {
                ButtonRole::Secondary
            };
            let label = if *preview_menu {
                "Previewing Menu"
            } else {
                "Preview Menu"
            };
            if styled_button(ui, label, role).clicked() {
                *preview_menu = !*preview_menu;
            }
            if *preview_menu {
                let (dot_rect, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
                ui.painter()
                    .circle_filled(dot_rect.center(), 3.5, ACCENT_GREEN_BRIGHT);
            }
        });
    });
    ui.add_space(4.0);
    ui.separator();
    ui.add_space(4.0);

    egui::ScrollArea::vertical()
        .id_salt("studio_gameplay_ui_menu_editor_scroll")
        .show(ui, |ui| {
            // ── 1. Player Controller Mode ────────────────────────────────────
            collapsible_section(
                ui,
                "exp_section_controller_mode",
                "Player Controller Mode",
                Some((cfg.player_mode.label(), PillTone::Info)),
                true,
                |ui| {
                    property_row(ui, "Mode", Some(cfg.player_mode.description()), |ui, w| {
                        egui::ComboBox::from_id_salt("exp_player_controller_mode")
                            .selected_text(cfg.player_mode.label())
                            .width(w)
                            .truncate()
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
                    });
                    ui.label(
                        RichText::new(cfg.player_mode.description())
                            .small()
                            .color(TEXT_SECONDARY),
                    );

                    if cfg.player_mode == PlayerControllerMode::LaneRunner3D {
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new("Lane Runner 3D Settings")
                                .small()
                                .strong()
                                .color(TEXT_PRIMARY),
                        );
                        changed |= property_slider(
                            ui,
                            "Lane Spacing",
                            &mut cfg.lane_runner.lane_spacing,
                            1.0..=6.0,
                            " blk",
                            None,
                        )
                        .changed();
                        changed |= property_slider(
                            ui,
                            "Base Speed",
                            &mut cfg.lane_runner.base_speed,
                            2.0..=40.0,
                            "",
                            None,
                        )
                        .changed();
                        changed |= property_slider(
                            ui,
                            "Max Speed",
                            &mut cfg.lane_runner.max_speed,
                            4.0..=60.0,
                            "",
                            None,
                        )
                        .changed();
                        changed |= property_slider(
                            ui,
                            "Accel / sec",
                            &mut cfg.lane_runner.accel_per_sec,
                            0.0..=10.0,
                            "",
                            None,
                        )
                        .changed();
                        changed |= property_slider(
                            ui,
                            "Jump Velocity",
                            &mut cfg.lane_runner.jump_velocity,
                            3.0..=25.0,
                            "",
                            None,
                        )
                        .changed();
                        changed |= property_slider(
                            ui,
                            "Slide Secs",
                            &mut cfg.lane_runner.slide_duration,
                            0.2..=2.5,
                            " s",
                            None,
                        )
                        .changed();
                        property_row(ui, "Start Z", None, |ui, _| {
                            changed |= ui
                                .add(egui::DragValue::new(&mut cfg.lane_runner.start_z).speed(0.5))
                                .changed();
                        });
                    }
                },
            );

            ui.add_space(4.0);

            // ── 2. Main Menu Configuration ───────────────────────────────────
            let menu_badge = if cfg.main_menu.enabled {
                ("Enabled", PillTone::Success)
            } else {
                ("Off", PillTone::Neutral)
            };
            collapsible_section(
                ui,
                "exp_section_main_menu",
                "Main Menu",
                Some(menu_badge),
                true,
                |ui| {
                    changed |= ui
                        .checkbox(&mut cfg.main_menu.enabled, "Show Main Menu on Launch")
                        .changed();

                    property_row(ui, "Theme", None, |ui, w| {
                        egui::ComboBox::from_id_salt("exp_main_menu_theme")
                            .selected_text(cfg.main_menu.theme.label())
                            .width(w)
                            .truncate()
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

                    property_row(ui, "Title", None, |ui, w| {
                        changed |= ui
                            .add(
                                egui::TextEdit::singleline(&mut cfg.main_menu.title)
                                    .desired_width(w),
                            )
                            .changed();
                    });
                    property_row(ui, "Subtitle", None, |ui, w| {
                        changed |= ui
                            .add(
                                egui::TextEdit::singleline(&mut cfg.main_menu.subtitle)
                                    .desired_width(w),
                            )
                            .changed();
                    });

                    property_row(ui, "Cam Pos", None, |ui, _| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 3.0;
                            for (axis, prefix) in [(0, "X "), (1, "Y "), (2, "Z ")] {
                                changed |= ui
                                    .add(
                                        egui::DragValue::new(
                                            &mut cfg.main_menu.bg_camera_pos[axis],
                                        )
                                        .prefix(prefix)
                                        .speed(0.2),
                                    )
                                    .changed();
                            }
                        });
                    });
                    property_row(ui, "Cam Aim", None, |ui, _| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 3.0;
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
                    });

                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Menu Buttons")
                                .small()
                                .strong()
                                .color(TEXT_PRIMARY),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if styled_button(ui, "+ Button", ButtonRole::Secondary).clicked() {
                                cfg.main_menu.buttons.push(MenuButtonDef {
                                    label: "Custom Action".to_string(),
                                    action: MenuButtonAction::FireLogicEvent(
                                        "on_menu_action".into(),
                                    ),
                                });
                                changed = true;
                            }
                        });
                    });
                    ui.add_space(2.0);

                    let mut remove_btn: Option<usize> = None;
                    for (idx, btn) in cfg.main_menu.buttons.iter_mut().enumerate() {
                        ui.push_id(("menu_btn_edit", idx), |ui| {
                            card_frame().show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    let label_w = (ui.available_width() - 26.0).max(52.0);
                                    changed |= ui
                                        .add(
                                            egui::TextEdit::singleline(&mut btn.label)
                                                .desired_width(label_w)
                                                .hint_text("Button label"),
                                        )
                                        .changed();
                                    if icon_button(
                                        ui,
                                        20.0,
                                        false,
                                        true,
                                        "Delete menu button",
                                        paint_close_x,
                                    )
                                    .clicked()
                                    {
                                        remove_btn = Some(idx);
                                    }
                                });
                                ui.add_space(3.0);
                                property_row(ui, "Action", None, |ui, w| {
                                    egui::ComboBox::from_id_salt("action_combo")
                                        .selected_text(btn.action.label())
                                        .width(w)
                                        .truncate()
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
                                                    matches!(
                                                        btn.action,
                                                        MenuButtonAction::OpenOptions
                                                    ),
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
                                });
                                if let MenuButtonAction::FireLogicEvent(ev_name) = &mut btn.action {
                                    property_row(ui, "Event", None, |ui, w| {
                                        changed |= ui
                                            .add(
                                                egui::TextEdit::singleline(ev_name)
                                                    .desired_width(w),
                                            )
                                            .changed();
                                    });
                                }
                            });
                            ui.add_space(3.0);
                        });
                    }
                    if let Some(i) = remove_btn {
                        cfg.main_menu.buttons.remove(i);
                        changed = true;
                    }
                },
            );

            ui.add_space(4.0);

            // ── 3. Custom Studio HUD Overlays ────────────────────────────────
            collapsible_section(
                ui,
                "exp_section_custom_hud",
                "Custom Studio HUD Overlays",
                None,
                true,
                |ui| {
                    ui.horizontal_wrapped(|ui| {
                        changed |= ui
                            .checkbox(&mut cfg.hud.show_objective, "Objective Tracker")
                            .changed();
                        changed |= ui
                            .checkbox(&mut cfg.hud.show_score_counter, "Arcade Score / Coins")
                            .changed();
                    });
                    property_row(ui, "Objective", None, |ui, w| {
                        changed |= ui
                            .add(
                                egui::TextEdit::singleline(&mut cfg.hud.objective_text)
                                    .hint_text("Follow Chloe to the cave...")
                                    .desired_width(w),
                            )
                            .changed();
                    });
                    if cfg.hud.show_score_counter {
                        property_row(ui, "Score Label", None, |ui, w| {
                            changed |= ui
                                .add(
                                    egui::TextEdit::singleline(&mut cfg.hud.score_label)
                                        .desired_width(w),
                                )
                                .changed();
                        });
                    }
                },
            );

            ui.add_space(4.0);

            // ── 4. Autonomous NPC AI Behaviors (folded when empty) ───────────
            let agents_badge = format!("{}", npcs.agents.len());
            let agents_tone = if npcs.agents.is_empty() {
                PillTone::Neutral
            } else {
                PillTone::Info
            };
            collapsible_section(
                ui,
                "exp_section_npc_agents",
                "NPC AI Agents",
                Some((agents_badge.as_str(), agents_tone)),
                !npcs.agents.is_empty(),
                |ui| {
                    if npcs.agents.is_empty() {
                        if empty_state_card(
                            ui,
                            "No NPC AI Agents",
                            "Add autonomous waypoint, follow, or look-at NPC behaviors.",
                            Some("+ Add NPC Agent"),
                        ) {
                            npcs.agents.push(NpcAgentState::new(
                                "NPC_1".to_string(),
                                Vec3::new(0.0, 0.0, 4.0),
                                NpcBehaviorKind::LookAtPlayer,
                            ));
                            changed = true;
                        }
                    } else {
                        if styled_button(ui, "+ Add NPC Agent", ButtonRole::Secondary).clicked() {
                            let n = npcs.agents.len() + 1;
                            npcs.agents.push(NpcAgentState::new(
                                format!("NPC_{n}"),
                                Vec3::new(0.0, 0.0, 4.0),
                                NpcBehaviorKind::LookAtPlayer,
                            ));
                            changed = true;
                        }
                        ui.add_space(4.0);
                    }

                    let mut delete_agent: Option<usize> = None;
                    for (idx, agent) in npcs.agents.iter_mut().enumerate() {
                        ui.push_id(("npc_agent_card", idx), |ui| {
                            card_frame().show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    let name_w = (ui.available_width() - 26.0).max(52.0);
                                    changed |= ui
                                        .add(
                                            egui::TextEdit::singleline(&mut agent.actor_name)
                                                .hint_text("Actor name")
                                                .desired_width(name_w),
                                        )
                                        .changed();
                                    if icon_button(
                                        ui,
                                        20.0,
                                        false,
                                        true,
                                        "Delete NPC agent",
                                        paint_close_x,
                                    )
                                    .clicked()
                                    {
                                        delete_agent = Some(idx);
                                    }
                                });
                                ui.add_space(3.0);

                                property_row(ui, "Pos", None, |ui, _| {
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 3.0;
                                        changed |= ui
                                            .add(
                                                egui::DragValue::new(&mut agent.pos.x)
                                                    .prefix("X ")
                                                    .speed(0.1),
                                            )
                                            .changed();
                                        changed |= ui
                                            .add(
                                                egui::DragValue::new(&mut agent.pos.y)
                                                    .prefix("Y ")
                                                    .speed(0.1),
                                            )
                                            .changed();
                                        changed |= ui
                                            .add(
                                                egui::DragValue::new(&mut agent.pos.z)
                                                    .prefix("Z ")
                                                    .speed(0.1),
                                            )
                                            .changed();
                                    });
                                });

                                property_row(ui, "Behavior", None, |ui, w| {
                                    egui::ComboBox::from_id_salt("npc_behavior_combo")
                                        .selected_text(agent.behavior.label())
                                        .width(w)
                                        .truncate()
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
                                                    matches!(
                                                        agent.behavior,
                                                        NpcBehaviorKind::LookAtPlayer
                                                    ),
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
                                                    agent.behavior =
                                                        NpcBehaviorKind::FollowPlayer {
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
                                                    agent.behavior =
                                                        NpcBehaviorKind::PatrolWaypoints {
                                                            points: vec![
                                                                agent.pos,
                                                                agent.pos
                                                                    + Vec3::new(4.0, 0.0, 0.0),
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
                                                    agent.behavior =
                                                        NpcBehaviorKind::LeadPlayerTo {
                                                            points: vec![
                                                                agent.pos
                                                                    + Vec3::new(0.0, 0.0, 8.0),
                                                            ],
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
                                        changed |= property_slider(
                                            ui,
                                            "Min Dist",
                                            min_dist,
                                            0.5..=20.0,
                                            " m",
                                            None,
                                        )
                                        .changed();
                                        changed |= property_slider(
                                            ui,
                                            "Speed",
                                            speed,
                                            0.5..=15.0,
                                            "",
                                            None,
                                        )
                                        .changed();
                                    }
                                    NpcBehaviorKind::PatrolWaypoints {
                                        points,
                                        speed,
                                        loop_path,
                                    } => {
                                        changed |= property_slider(
                                            ui,
                                            "Speed",
                                            speed,
                                            0.5..=15.0,
                                            "",
                                            None,
                                        )
                                        .changed();
                                        changed |= ui.checkbox(loop_path, "Loop Path").changed();
                                        changed |= edit_waypoints_list(ui, points);
                                    }
                                    NpcBehaviorKind::LeadPlayerTo {
                                        points,
                                        wait_dist,
                                        speed,
                                    } => {
                                        changed |= property_slider(
                                            ui,
                                            "Wait Dist",
                                            wait_dist,
                                            1.5..=25.0,
                                            " m",
                                            None,
                                        )
                                        .changed();
                                        changed |= property_slider(
                                            ui,
                                            "Speed",
                                            speed,
                                            0.5..=15.0,
                                            "",
                                            None,
                                        )
                                        .changed();
                                        changed |= edit_waypoints_list(ui, points);
                                    }
                                }
                            });
                            ui.add_space(3.0);
                        });
                    }
                    if let Some(i) = delete_agent {
                        npcs.agents.remove(i);
                        changed = true;
                    }
                },
            );

            ui.add_space(4.0);

            // ── 5. World Interactions (folded when empty) ────────────────────
            let inter_badge = format!("{}", npcs.interactions.len());
            let inter_tone = if npcs.interactions.is_empty() {
                PillTone::Neutral
            } else {
                PillTone::Info
            };
            collapsible_section(
                ui,
                "exp_section_world_interactions",
                "World Interactions",
                Some((inter_badge.as_str(), inter_tone)),
                !npcs.interactions.is_empty(),
                |ui| {
                    if npcs.interactions.is_empty() {
                        if empty_state_card(
                            ui,
                            "No World Interactions",
                            "Add proximity prompts, walk-in zones, or command triggers.",
                            Some("+ Add Interaction"),
                        ) {
                            npcs.interactions.push(WorldInteraction {
                                id: "interaction_1".to_string(),
                                label: "[E] Inspect".to_string(),
                                kind: InteractionKind::InspectPoint,
                                position: Vec3::ZERO,
                                radius: 3.0,
                                event_name: "inspect_1".to_string(),
                                one_shot: false,
                                triggered: false,
                                ..WorldInteraction::default()
                            });
                            changed = true;
                        }
                    } else {
                        ui.horizontal_wrapped(|ui| {
                            if styled_button(ui, "+ Interaction", ButtonRole::Secondary).clicked() {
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
                            if styled_button(ui, "Reset Triggered", ButtonRole::Ghost).clicked() {
                                npcs.reset_triggers();
                                changed = true;
                            }
                        });
                        ui.add_space(4.0);
                    }

                    let mut delete_inter: Option<usize> = None;
                    for (idx, inter) in npcs.interactions.iter_mut().enumerate() {
                        ui.push_id(("world_interaction_card", idx), |ui| {
                            card_frame().show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    let id_w = (ui.available_width() - 26.0).max(52.0);
                                    changed |= ui
                                        .add(
                                            egui::TextEdit::singleline(&mut inter.id)
                                                .hint_text("interaction_id")
                                                .desired_width(id_w),
                                        )
                                        .changed();
                                    if icon_button(
                                        ui,
                                        20.0,
                                        false,
                                        true,
                                        "Delete interaction",
                                        paint_close_x,
                                    )
                                    .clicked()
                                    {
                                        delete_inter = Some(idx);
                                    }
                                });
                                ui.add_space(3.0);

                                property_row(ui, "Label", None, |ui, w| {
                                    changed |= ui
                                        .add(
                                            egui::TextEdit::singleline(&mut inter.label)
                                                .desired_width(w),
                                        )
                                        .changed();
                                });
                                property_row(ui, "Kind", None, |ui, w| {
                                    egui::ComboBox::from_id_salt("interaction_kind_combo")
                                        .selected_text(inter.kind.label())
                                        .width(w)
                                        .truncate()
                                        .show_ui(ui, |ui| {
                                            if ui
                                                .selectable_label(
                                                    matches!(
                                                        inter.kind,
                                                        InteractionKind::NpcTalk { .. }
                                                    ),
                                                    "NPC Talk",
                                                )
                                                .clicked()
                                            {
                                                if !matches!(
                                                    inter.kind,
                                                    InteractionKind::NpcTalk { .. }
                                                ) {
                                                    inter.kind = InteractionKind::NpcTalk {
                                                        npc_name: "Chloe".to_string(),
                                                    };
                                                }
                                                changed = true;
                                            }
                                            if ui
                                                .selectable_label(
                                                    matches!(
                                                        inter.kind,
                                                        InteractionKind::InspectPoint
                                                    ),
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
                                                if !matches!(
                                                    inter.kind,
                                                    InteractionKind::PickupItem { .. }
                                                ) {
                                                    inter.kind = InteractionKind::PickupItem {
                                                        item_id: "minecraft:lantern".to_string(),
                                                        count: 1,
                                                    };
                                                }
                                                changed = true;
                                            }
                                            if ui
                                                .selectable_label(
                                                    matches!(
                                                        inter.kind,
                                                        InteractionKind::ZoneTrigger
                                                    ),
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
                                        property_row(ui, "NPC", None, |ui, w| {
                                            changed |= ui
                                                .add(
                                                    egui::TextEdit::singleline(npc_name)
                                                        .desired_width(w),
                                                )
                                                .changed();
                                        });
                                    }
                                    InteractionKind::PickupItem { item_id, count } => {
                                        property_row(ui, "Item", None, |ui, w| {
                                            ui.horizontal(|ui| {
                                                ui.spacing_mut().item_spacing.x = 4.0;
                                                let iw = (w - 48.0).max(48.0);
                                                changed |= ui
                                                    .add(
                                                        egui::TextEdit::singleline(item_id)
                                                            .desired_width(iw),
                                                    )
                                                    .changed();
                                                changed |= ui
                                                    .add(egui::DragValue::new(count).range(1..=64))
                                                    .changed();
                                            });
                                        });
                                    }
                                    InteractionKind::CommandTrigger { auto_trigger } => {
                                        changed |= ui
                                            .checkbox(auto_trigger, "Auto-Trigger on Enter")
                                            .changed();
                                    }
                                    InteractionKind::InspectPoint
                                    | InteractionKind::ZoneTrigger => {}
                                }

                                property_row(ui, "Pos", None, |ui, _| {
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 3.0;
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
                                });
                                changed |= property_slider(
                                    ui,
                                    "Radius",
                                    &mut inter.radius,
                                    0.5..=32.0,
                                    " m",
                                    None,
                                )
                                .changed();
                                changed |= ui.checkbox(&mut inter.one_shot, "One-Shot").changed();
                                property_row(ui, "Event", None, |ui, w| {
                                    changed |= ui
                                        .add(
                                            egui::TextEdit::singleline(&mut inter.event_name)
                                                .desired_width(w),
                                        )
                                        .changed();
                                });
                                property_row(ui, "MC Cmd", None, |ui, w| {
                                    changed |= ui
                                        .add(
                                            egui::TextEdit::singleline(&mut inter.mc_command)
                                                .hint_text("/time set midnight")
                                                .desired_width(w),
                                        )
                                        .changed();
                                });
                                property_row(ui, "Rhai", None, |ui, w| {
                                    changed |= ui
                                        .add(
                                            egui::TextEdit::singleline(&mut inter.rhai_snippet)
                                                .hint_text("Inline Rhai snippet...")
                                                .desired_width(w),
                                        )
                                        .changed();
                                });
                                property_row(ui, "Gizmo", None, |ui, _| {
                                    changed |= ui
                                        .color_edit_button_srgb(&mut inter.color_rgb)
                                        .changed();
                                });
                            });
                            ui.add_space(3.0);
                        });
                    }
                    if let Some(i) = delete_inter {
                        npcs.interactions.remove(i);
                        changed = true;
                    }
                },
            );
        });

    changed
}

fn edit_waypoints_list(ui: &mut Ui, points: &mut Vec<Vec3>) -> bool {
    let mut changed = false;
    let mut remove_idx: Option<usize> = None;
    for (idx, pt) in points.iter_mut().enumerate() {
        ui.push_id(("wp", idx), |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 3.0;
                ui.label(
                    RichText::new(format!("#{idx}"))
                        .monospace()
                        .small()
                        .color(TEXT_MUTED),
                );
                changed |= ui
                    .add(egui::DragValue::new(&mut pt.x).prefix("X ").speed(0.1))
                    .changed();
                changed |= ui
                    .add(egui::DragValue::new(&mut pt.y).prefix("Y ").speed(0.1))
                    .changed();
                changed |= ui
                    .add(egui::DragValue::new(&mut pt.z).prefix("Z ").speed(0.1))
                    .changed();
                if icon_button(ui, 18.0, false, true, "Remove waypoint", paint_close_x).clicked() {
                    remove_idx = Some(idx);
                }
            });
        });
    }
    if let Some(i) = remove_idx {
        points.remove(i);
        changed = true;
    }
    ui.add_space(2.0);
    if styled_button(ui, "+ Waypoint", ButtonRole::Ghost).clicked() {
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
