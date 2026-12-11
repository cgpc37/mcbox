//! Unity Spark-inspired clean AI/ACP Chat Panel for MC Rust Studio.
//!
//! Renders the calm dark left pane (`CHAT | TWEAKS`), collapsible ACP Agent &
//! External RPC/MCP Bridge drawer, editorial conversation feed with tool badges
//! and screenshot strips, collapsible steel-blue Task Plan card, and rounded
//! prompt composer with 1-click starter chips.
//!
//! Strictly uses pure ASCII text and custom painted `egui::Painter` vector shapes
//! (zero tofu-prone Unicode symbols).

#![forbid(unsafe_code)]

use crate::acp_chat::{
    AcpAgentPreset, AcpChatState, AcpConnectionStatus, AcpUiAction, AiChatSubTab, ChatMessage,
    ChatRole, ChatScreenshotThumb, ChatTaskItem, ChatToolBadge,
};
use egui::{
    Align, Align2, Color32, CornerRadius, FontId, Frame, Key, KeyboardShortcut, Layout, Margin,
    Modifiers, Painter, Pos2, Rect, Response, RichText, ScrollArea, Sense, Shape, Stroke,
    StrokeKind, TextEdit, Ui, Vec2,
};
use std::time::Duration;
use studio_ui_kit::{
    ACCENT_BLUE, AMBER, DANGER_RED, paint_chevron_down, paint_chevron_right, paint_close_x,
    paint_play, paint_stop,
};

// Unity Spark-inspired calm dark palette
const SPARK_BG_BASE: Color32 = Color32::from_rgb(24, 25, 29); // #18191D
const SPARK_BG_CARD: Color32 = Color32::from_rgb(31, 33, 38); // #1F2126
const SPARK_BG_COMPOSER: Color32 = Color32::from_rgb(34, 36, 42); // #22242A
const SPARK_BG_ELEVATED: Color32 = Color32::from_rgb(38, 40, 48); // #262830
const SPARK_BG_HOVER: Color32 = Color32::from_rgb(47, 50, 60); // #2F323C
const SPARK_BG_USER_MSG: Color32 = Color32::from_rgb(37, 40, 49); // #252831

const SPARK_BORDER: Color32 = Color32::from_rgb(42, 45, 53); // #2A2D35
const SPARK_BORDER_COMPOSER: Color32 = Color32::from_rgb(51, 54, 66); // #333642
const SPARK_BORDER_STRONG: Color32 = Color32::from_rgb(70, 75, 92); // #464B5C

const SPARK_ACCENT_BLUE: Color32 = ACCENT_BLUE; // #4772B3
const SPARK_ACCENT_BLUE_BRIGHT: Color32 = Color32::from_rgb(106, 148, 212);
const SPARK_ACCENT_BLUE_TINT: Color32 = Color32::from_rgb(32, 43, 62);
const SPARK_EMERALD: Color32 = Color32::from_rgb(76, 184, 114);
const SPARK_EMERALD_BG: Color32 = Color32::from_rgb(25, 44, 33);
const SPARK_DANGER_BG: Color32 = Color32::from_rgb(56, 28, 30);

const SPARK_TEXT_PRIMARY: Color32 = Color32::from_rgb(232, 234, 240);
const SPARK_TEXT_SECONDARY: Color32 = Color32::from_rgb(174, 179, 190);
const SPARK_TEXT_MUTED: Color32 = Color32::from_rgb(118, 123, 136);

const STARTER_CHIPS: [(&str, &str); 4] = [
    (
        "Cave Fall Short",
        "Create a dramatic vertical 9:16 Minecraft cave fall cinematic short with volumetric fog, falling Steve animation, and warm rim lighting.",
    ),
    (
        "Add Spotlight",
        "Add a dramatic volumetric spotlight aimed at the center stage with warm 3200K tone and soft falloff.",
    ),
    (
        "Spawn Steve",
        "Spawn an animated Steve actor at the stage center with a hero idle keyframe.",
    ),
    (
        "Night Mood",
        "Switch the scene lighting to moody midnight atmosphere with deep ambient shadows and warm lantern glow.",
    ),
];

/// Renders the full Unity Spark-inspired AI Chat & Tweaks left pane.
///
/// Emits declarative [`AcpUiAction`] commands into `chat.pending_actions` for
/// the engine host to drain via [`AcpChatState::take_actions`].
pub fn draw_ai_chat_panel(
    ui: &mut egui::Ui,
    chat: &mut AcpChatState,
    project_name: &str,
    tweaks_body: impl FnOnce(&mut egui::Ui),
) {
    // 1. Top minimal sub-tab bar + optional ACP drawer + Chat header strip
    egui::Panel::top("ai_chat_panel_top_chrome")
        .resizable(false)
        .show_separator_line(false)
        .frame(
            Frame::new()
                .fill(SPARK_BG_BASE)
                .stroke(Stroke::NONE)
                .inner_margin(Margin::ZERO),
        )
        .show(ui, |ui| {
            draw_top_subtab_bar(ui, chat);
            if chat.connect_drawer_open {
                draw_acp_connection_drawer(ui, chat);
            }
            if chat.sub_tab == AiChatSubTab::Chat {
                draw_chat_header_strip(ui, chat, project_name);
            }
        });

    match chat.sub_tab {
        AiChatSubTab::Tweaks => {
            egui::CentralPanel::default()
                .frame(
                    Frame::new()
                        .fill(SPARK_BG_BASE)
                        .stroke(Stroke::NONE)
                        .inner_margin(Margin::same(10)),
                )
                .show(ui, |ui| {
                    ScrollArea::vertical()
                        .id_salt("ai_chat_tweaks_scroll")
                        .auto_shrink([false, false])
                        .show(ui, tweaks_body);
                });
        }
        AiChatSubTab::Chat => {
            let plan_list_max_h = (ui.available_height() * 0.22).clamp(52.0, 132.0);

            // 2. Bottom-anchored Collapsible Task Plan Card + Rounded Composer Card
            egui::Panel::bottom("ai_chat_panel_bottom_dock")
                .resizable(false)
                .show_separator_line(false)
                .frame(
                    Frame::new()
                        .fill(SPARK_BG_BASE)
                        .stroke(Stroke::NONE)
                        .inner_margin(Margin {
                            left: 10,
                            right: 10,
                            top: 6,
                            bottom: 10,
                        }),
                )
                .show(ui, |ui| {
                    if !chat.tasks.is_empty() {
                        draw_task_plan_card(ui, chat, plan_list_max_h);
                        ui.add_space(8.0);
                    }
                    draw_composer_card(ui, chat);
                });

            // 3. Scrollable Conversation Feed filling remaining middle space
            egui::CentralPanel::default()
                .frame(
                    Frame::new()
                        .fill(SPARK_BG_BASE)
                        .stroke(Stroke::NONE)
                        .inner_margin(Margin {
                            left: 12,
                            right: 12,
                            top: 8,
                            bottom: 6,
                        }),
                )
                .show(ui, |ui| {
                    draw_conversation_feed(ui, chat);
                });
        }
    }
}

fn status_dot_color(chat: &AcpChatState) -> Color32 {
    match &chat.status {
        AcpConnectionStatus::Error(_) => DANGER_RED,
        AcpConnectionStatus::Starting => AMBER,
        AcpConnectionStatus::Connected { .. } | AcpConnectionStatus::LocalReady => SPARK_EMERALD,
        AcpConnectionStatus::Disconnected => {
            if chat.bridge_listening {
                SPARK_EMERALD
            } else {
                SPARK_TEXT_MUTED
            }
        }
    }
}

fn draw_top_subtab_bar(ui: &mut Ui, chat: &mut AcpChatState) {
    let bar_h = 34.0;
    let width = ui.available_width().max(120.0);
    let (bar_rect, _) = ui.allocate_exact_size(Vec2::new(width, bar_h), Sense::hover());

    ui.painter().rect_filled(bar_rect, CornerRadius::ZERO, SPARK_BG_BASE);

    let inner = Rect::from_min_max(
        Pos2::new(bar_rect.left() + 12.0, bar_rect.top()),
        Pos2::new(bar_rect.right() - 10.0, bar_rect.bottom()),
    );

    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(inner)
            .layout(Layout::left_to_right(Align::Center)),
        |ui| {
            ui.spacing_mut().item_spacing.x = 14.0;

            if draw_minimal_subtab(ui, "CHAT", chat.sub_tab == AiChatSubTab::Chat, bar_rect.bottom())
            {
                chat.sub_tab = AiChatSubTab::Chat;
            }
            if draw_minimal_subtab(
                ui,
                "TWEAKS",
                chat.sub_tab == AiChatSubTab::Tweaks,
                bar_rect.bottom(),
            ) {
                chat.sub_tab = AiChatSubTab::Tweaks;
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let dot_color = status_dot_color(chat);
                let pill_label = format!("ACP :{}", chat.bridge_port);
                let resp = draw_acp_toggle_pill(
                    ui,
                    &pill_label,
                    dot_color,
                    chat.connect_drawer_open,
                    matches!(chat.status, AcpConnectionStatus::Starting),
                );
                let tooltip = format!(
                    "ACP Agent & Bridge (127.0.0.1:{})\nStatus: {}\nClick to configure external agents or copy MCP config",
                    chat.bridge_port,
                    chat.status.short_label()
                );
                if resp.on_hover_text(tooltip).clicked() {
                    chat.connect_drawer_open = !chat.connect_drawer_open;
                }
            });
        },
    );

    // Crisp 1px bottom hairline
    ui.painter().line_segment(
        [
            Pos2::new(bar_rect.left(), bar_rect.bottom() - 0.5),
            Pos2::new(bar_rect.right(), bar_rect.bottom() - 0.5),
        ],
        Stroke::new(1.0, SPARK_BORDER),
    );
}

fn draw_minimal_subtab(ui: &mut Ui, label: &str, active: bool, bar_bottom: f32) -> bool {
    let font = FontId::proportional(11.0);
    let text_col = if active {
        SPARK_TEXT_PRIMARY
    } else {
        SPARK_TEXT_MUTED
    };
    let galley = ui.painter().layout_no_wrap(label.to_owned(), font, text_col);
    let desired = Vec2::new(galley.size().x + 6.0, 28.0);
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());

    if ui.is_rect_visible(rect) {
        let fg = if active {
            SPARK_TEXT_PRIMARY
        } else if resp.hovered() {
            SPARK_TEXT_SECONDARY
        } else {
            SPARK_TEXT_MUTED
        };
        let painter = ui.painter();
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            label,
            FontId::proportional(11.0),
            fg,
        );
        if active {
            painter.line_segment(
                [
                    Pos2::new(rect.left(), bar_bottom - 1.5),
                    Pos2::new(rect.right(), bar_bottom - 1.5),
                ],
                Stroke::new(2.0, SPARK_ACCENT_BLUE_BRIGHT),
            );
        }
    }

    resp.clicked()
}

fn draw_acp_toggle_pill(
    ui: &mut Ui,
    label: &str,
    dot_color: Color32,
    open: bool,
    pulsing: bool,
) -> Response {
    let font = FontId::monospace(10.5);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font, SPARK_TEXT_PRIMARY);
    let dot_d = 6.0;
    let chev_w = 8.0;
    let pad_x = 7.0;
    let gap = 5.0;
    let desired = Vec2::new(
        pad_x * 2.0 + dot_d + gap + galley.size().x + gap + chev_w,
        22.0,
    );
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());

    if pulsing {
        ui.ctx().request_repaint_after(Duration::from_millis(60));
    }

    if ui.is_rect_visible(rect) {
        let hovered = resp.hovered();
        let (fill, border) = if open {
            (SPARK_ACCENT_BLUE_TINT, SPARK_ACCENT_BLUE)
        } else if hovered {
            (SPARK_BG_HOVER, SPARK_BORDER_STRONG)
        } else {
            (SPARK_BG_CARD, SPARK_BORDER_COMPOSER)
        };

        let painter = ui.painter();
        painter.rect(
            rect,
            CornerRadius::same(11),
            fill,
            Stroke::new(1.0, border),
            StrokeKind::Inside,
        );

        let dot_center = Pos2::new(rect.left() + pad_x + dot_d * 0.5, rect.center().y);
        let dot_alpha = if pulsing {
            let t = ui.input(|i| i.time) as f32;
            let wave = (t * 5.0).sin() * 0.35 + 0.65;
            (wave * 255.0).clamp(90.0, 255.0) as u8
        } else {
            255
        };
        let animated_dot = Color32::from_rgba_unmultiplied(
            dot_color.r(),
            dot_color.g(),
            dot_color.b(),
            dot_alpha,
        );
        paint_status_dot(painter, dot_center, dot_d * 0.5, animated_dot, true);

        let text_pos = Pos2::new(
            rect.left() + pad_x + dot_d + gap,
            rect.center().y - galley.size().y * 0.5,
        );
        let fg = if open || hovered {
            SPARK_TEXT_PRIMARY
        } else {
            SPARK_TEXT_SECONDARY
        };
        painter.galley(text_pos, galley, fg);

        let chev_rect = Rect::from_center_size(
            Pos2::new(rect.right() - pad_x - chev_w * 0.5, rect.center().y),
            Vec2::splat(chev_w),
        );
        if open {
            paint_chevron_down(painter, chev_rect, SPARK_ACCENT_BLUE_BRIGHT);
        } else {
            paint_chevron_right(painter, chev_rect, SPARK_TEXT_MUTED);
        }
    }

    resp
}

fn draw_acp_connection_drawer(ui: &mut Ui, chat: &mut AcpChatState) {
    Frame::new()
        .fill(SPARK_BG_BASE)
        .inner_margin(Margin {
            left: 10,
            right: 10,
            top: 8,
            bottom: 4,
        })
        .show(ui, |ui| {
            Frame::new()
                .fill(SPARK_BG_CARD)
                .stroke(Stroke::new(1.0, SPARK_BORDER))
                .corner_radius(CornerRadius::same(7))
                .inner_margin(Margin::same(10))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width().max(120.0));
                    ui.spacing_mut().item_spacing.y = 7.0;

                    // Drawer header
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("ACP Agent & External Bridge")
                                .size(11.5)
                                .strong()
                                .color(SPARK_TEXT_PRIMARY),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let (x_rect, x_resp) =
                                ui.allocate_exact_size(Vec2::splat(16.0), Sense::click());
                            if ui.is_rect_visible(x_rect) {
                                let col = if x_resp.hovered() {
                                    SPARK_TEXT_PRIMARY
                                } else {
                                    SPARK_TEXT_MUTED
                                };
                                paint_close_x(ui.painter(), x_rect.shrink(3.0), col);
                            }
                            if x_resp.on_hover_text("Close ACP drawer").clicked() {
                                chat.connect_drawer_open = false;
                            }
                        });
                    });

                    // Agent Preset selector
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Agent Preset")
                                .size(11.0)
                                .color(SPARK_TEXT_SECONDARY),
                        );
                        let combo_w = (ui.available_width() - 4.0).max(110.0);
                        egui::ComboBox::from_id_salt("ai_chat_acp_preset_combo")
                            .width(combo_w)
                            .selected_text(
                                RichText::new(chat.preset.label())
                                    .size(11.5)
                                    .color(SPARK_TEXT_PRIMARY),
                            )
                            .show_ui(ui, |ui| {
                                for preset in AcpAgentPreset::ALL {
                                    let selected = chat.preset == preset;
                                    if ui
                                        .selectable_label(selected, preset.label())
                                        .clicked()
                                        && !selected
                                    {
                                        chat.select_preset(preset);
                                    }
                                }
                            });
                    });

                    // Command + Args inputs for external ACP presets
                    if chat.preset != AcpAgentPreset::LocalDirector {
                        draw_drawer_input_row(
                            ui,
                            "Command",
                            &mut chat.custom_command,
                            "e.g. claude-code-acp",
                        );
                        draw_drawer_input_row(
                            ui,
                            "Args",
                            &mut chat.custom_args,
                            "e.g. --acp",
                        );
                    }

                    // Connect / Disconnect controls
                    ui.horizontal_wrapped(|ui| {
                        let is_connected_or_starting = chat.status.is_connected()
                            || matches!(chat.status, AcpConnectionStatus::Starting);

                        if is_connected_or_starting {
                            if draw_action_button(
                                ui,
                                "Disconnect",
                                SPARK_DANGER_BG,
                                DANGER_RED,
                                Color32::WHITE,
                                true,
                                Some(paint_stop),
                            )
                            .clicked()
                            {
                                chat.pending_actions.push(AcpUiAction::DisconnectAgent);
                            }
                            ui.label(
                                RichText::new(chat.status.short_label())
                                    .size(11.0)
                                    .color(SPARK_TEXT_SECONDARY),
                            );
                        } else if chat.preset != AcpAgentPreset::LocalDirector {
                            let can_connect = !chat.custom_command.trim().is_empty();
                            let fill = if can_connect {
                                SPARK_ACCENT_BLUE
                            } else {
                                SPARK_BG_ELEVATED
                            };
                            let border = if can_connect {
                                SPARK_ACCENT_BLUE_BRIGHT
                            } else {
                                SPARK_BORDER_COMPOSER
                            };
                            let fg = if can_connect {
                                Color32::WHITE
                            } else {
                                SPARK_TEXT_MUTED
                            };

                            if draw_action_button(
                                ui,
                                "Connect ACP",
                                fill,
                                border,
                                fg,
                                can_connect,
                                Some(paint_play),
                            )
                            .clicked()
                            {
                                chat.pending_actions.push(AcpUiAction::ConnectAgent {
                                    preset: chat.preset,
                                    command: chat.custom_command.trim().to_string(),
                                    args: chat.custom_args.trim().to_string(),
                                });
                            }

                            if !can_connect {
                                ui.label(
                                    RichText::new("Enter an ACP binary command")
                                        .size(10.5)
                                        .color(SPARK_TEXT_MUTED),
                                );
                            }
                        } else {
                            let (dot_rect, _) =
                                ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
                            paint_status_dot(
                                ui.painter(),
                                dot_rect.center(),
                                3.0,
                                SPARK_EMERALD,
                                false,
                            );
                            ui.label(
                                RichText::new("Built-in Local Studio Director active")
                                    .size(11.0)
                                    .color(SPARK_TEXT_SECONDARY),
                            );
                        }
                    });

                    if let AcpConnectionStatus::Error(err) = &chat.status {
                        Frame::new()
                            .fill(SPARK_DANGER_BG)
                            .stroke(Stroke::new(1.0, DANGER_RED))
                            .corner_radius(CornerRadius::same(4))
                            .inner_margin(Margin::symmetric(8, 5))
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new(format!("ACP Error: {err}"))
                                        .size(10.5)
                                        .color(Color32::from_rgb(245, 186, 186)),
                                );
                            });
                    }

                    // Hairline separator
                    let (sep_rect, _) = ui.allocate_exact_size(
                        Vec2::new(ui.available_width().max(40.0), 1.0),
                        Sense::hover(),
                    );
                    ui.painter().line_segment(
                        [sep_rect.left_center(), sep_rect.right_center()],
                        Stroke::new(1.0, SPARK_BORDER),
                    );

                    // Live External RPC/MCP Bridge status + Copy MCP Config button
                    ui.horizontal_wrapped(|ui| {
                        let (dot_rect, _) =
                            ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
                        let bridge_col = if chat.bridge_listening {
                            SPARK_EMERALD
                        } else {
                            AMBER
                        };
                        paint_status_dot(ui.painter(), dot_rect.center(), 3.0, bridge_col, false);

                        let bridge_label =
                            format!("Live RPC/MCP Bridge: 127.0.0.1:{}", chat.bridge_port);
                        ui.label(
                            RichText::new(bridge_label)
                                .size(10.5)
                                .monospace()
                                .color(SPARK_TEXT_SECONDARY),
                        );
                    });

                    let copied_id = ui.make_persistent_id("ai_chat_mcp_copied_time");
                    let now = ui.input(|i| i.time);
                    let recently_copied = ui
                        .ctx()
                        .data(|d| d.get_temp::<f64>(copied_id))
                        .is_some_and(|t| (now - t) < 2.0);
                    if recently_copied {
                        ui.ctx().request_repaint_after(Duration::from_millis(120));
                    }

                    let copy_label = if recently_copied {
                        "Copied MCP Config"
                    } else {
                        "Copy MCP Config"
                    };
                    let copy_border = if recently_copied {
                        SPARK_EMERALD
                    } else {
                        SPARK_BORDER_COMPOSER
                    };
                    let copy_fill = if recently_copied {
                        SPARK_EMERALD_BG
                    } else {
                        SPARK_BG_ELEVATED
                    };

                    if draw_action_button(
                        ui,
                        copy_label,
                        copy_fill,
                        copy_border,
                        SPARK_TEXT_PRIMARY,
                        true,
                        Some(paint_copy_icon),
                    )
                    .on_hover_text(
                        "Copy JSON MCP config snippet for T3 Code, Antigravity, Claude Code, Codex, or Zed",
                    )
                    .clicked()
                    {
                        ui.ctx().copy_text(chat.mcp_config_snippet());
                        ui.ctx().data_mut(|d| d.insert_temp(copied_id, now));
                    }
                });
        });
}

fn draw_drawer_input_row(ui: &mut Ui, label: &str, value: &mut String, hint: &str) {
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(
            Vec2::new(62.0, 22.0),
            Layout::left_to_right(Align::Center),
            |ui| {
                ui.label(RichText::new(label).size(11.0).color(SPARK_TEXT_SECONDARY));
            },
        );
        let field_w = (ui.available_width() - 2.0).max(80.0);
        Frame::new()
            .fill(SPARK_BG_BASE)
            .stroke(Stroke::new(1.0, SPARK_BORDER_COMPOSER))
            .corner_radius(CornerRadius::same(4))
            .inner_margin(Margin::symmetric(6, 3))
            .show(ui, |ui| {
                ui.add(
                    TextEdit::singleline(value)
                        .desired_width((field_w - 14.0).max(60.0))
                        .frame(Frame::NONE)
                        .font(FontId::monospace(11.0))
                        .hint_text(RichText::new(hint).size(10.5).color(SPARK_TEXT_MUTED)),
                );
            });
    });
}

fn draw_action_button(
    ui: &mut Ui,
    label: &str,
    fill: Color32,
    border: Color32,
    fg: Color32,
    enabled: bool,
    icon: Option<fn(&Painter, Rect, Color32)>,
) -> Response {
    let font = FontId::proportional(11.0);
    let galley = ui.painter().layout_no_wrap(label.to_owned(), font, fg);
    let icon_w = if icon.is_some() { 11.0 } else { 0.0 };
    let icon_gap = if icon.is_some() { 5.0 } else { 0.0 };
    let pad_x = 9.0;
    let desired = Vec2::new(pad_x * 2.0 + icon_w + icon_gap + galley.size().x, 24.0);
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(desired, sense);

    if ui.is_rect_visible(rect) {
        let hovered = enabled && resp.hovered();
        let bg = if hovered {
            lighten_color(fill, 12)
        } else {
            fill
        };
        let painter = ui.painter();
        painter.rect(
            rect,
            CornerRadius::same(5),
            bg,
            Stroke::new(1.0, border),
            StrokeKind::Inside,
        );
        let mut cursor_x = rect.left() + pad_x;
        if let Some(paint_fn) = icon {
            let icon_rect = Rect::from_center_size(
                Pos2::new(cursor_x + icon_w * 0.5, rect.center().y),
                Vec2::splat(icon_w),
            );
            paint_fn(painter, icon_rect, fg);
            cursor_x += icon_w + icon_gap;
        }
        let text_pos = Pos2::new(cursor_x, rect.center().y - galley.size().y * 0.5);
        painter.galley(text_pos, galley, fg);
    }

    resp
}

fn draw_chat_header_strip(ui: &mut Ui, chat: &mut AcpChatState, project_name: &str) {
    let title = if project_name.trim().is_empty() {
        "MC Rust Studio Scene"
    } else {
        project_name.trim()
    };

    let strip_h = 34.0;
    let width = ui.available_width().max(120.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, strip_h), Sense::hover());

    let inner = Rect::from_min_max(
        Pos2::new(rect.left() + 12.0, rect.top()),
        Pos2::new(rect.right() - 10.0, rect.bottom()),
    );

    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(inner)
            .layout(Layout::right_to_left(Align::Center)),
        |ui| {
            ui.spacing_mut().item_spacing.x = 6.0;

            // Ghost Clear button
            let clear_btn = egui::Button::new(
                RichText::new("Clear")
                    .size(10.5)
                    .color(SPARK_TEXT_MUTED),
            )
            .fill(Color32::TRANSPARENT)
            .stroke(Stroke::new(1.0, SPARK_BORDER))
            .corner_radius(CornerRadius::same(4));
            if ui
                .add(clear_btn)
                .on_hover_text("Clear chat messages and active plan")
                .clicked()
            {
                chat.pending_actions.push(AcpUiAction::ClearConversation);
            }

            // Live status pill
            let status_text = chat.status.short_label();
            let dot_col = status_dot_color(chat);
            draw_compact_status_pill(ui, &status_text, dot_col);

            // Project title occupying remaining left space with clean truncation
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.add(
                    egui::Label::new(
                        RichText::new(title)
                            .size(12.5)
                            .strong()
                            .color(SPARK_TEXT_PRIMARY),
                    )
                    .truncate(),
                );
            });
        },
    );

    ui.painter().line_segment(
        [
            Pos2::new(rect.left(), rect.bottom() - 0.5),
            Pos2::new(rect.right(), rect.bottom() - 0.5),
        ],
        Stroke::new(1.0, SPARK_BORDER),
    );
}

fn draw_compact_status_pill(ui: &mut Ui, label: &str, dot_color: Color32) {
    let font = FontId::proportional(10.0);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font, SPARK_TEXT_SECONDARY);
    let dot_d = 5.0;
    let pad_x = 6.0;
    let gap = 4.5;
    let desired = Vec2::new(pad_x * 2.0 + dot_d + gap + galley.size().x, 20.0);
    let (rect, _) = ui.allocate_exact_size(desired, Sense::hover());

    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        painter.rect(
            rect,
            CornerRadius::same(10),
            SPARK_BG_CARD,
            Stroke::new(1.0, SPARK_BORDER),
            StrokeKind::Inside,
        );
        paint_status_dot(
            painter,
            Pos2::new(rect.left() + pad_x + dot_d * 0.5, rect.center().y),
            dot_d * 0.5,
            dot_color,
            false,
        );
        painter.galley(
            Pos2::new(
                rect.left() + pad_x + dot_d + gap,
                rect.center().y - galley.size().y * 0.5,
            ),
            galley,
            SPARK_TEXT_SECONDARY,
        );
    }
}

fn draw_conversation_feed(ui: &mut Ui, chat: &AcpChatState) {
    ScrollArea::vertical()
        .id_salt("ai_chat_conversation_feed")
        .auto_shrink([false, false])
        .stick_to_bottom(true)
        .show(ui, |ui| {
            ui.set_width(ui.available_width().max(120.0));
            ui.spacing_mut().item_spacing.y = 12.0;

            if chat.messages.is_empty() && !chat.busy && chat.streaming_buffer.is_empty() {
                ui.add_space(28.0);
                ui.vertical_centered(|ui| {
                    ui.label(
                        RichText::new("Studio AI Chat")
                            .size(13.0)
                            .strong()
                            .color(SPARK_TEXT_PRIMARY),
                    );
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(
                            "Describe a Minecraft scene, camera shot, or lighting mood below.",
                        )
                        .size(11.5)
                        .color(SPARK_TEXT_MUTED),
                    );
                });
                return;
            }

            for msg in &chat.messages {
                draw_chat_message(ui, msg);
            }

            if chat.busy || !chat.streaming_buffer.is_empty() {
                draw_live_streaming_block(ui, chat);
            }

            ui.add_space(4.0);
        });
}

fn draw_chat_message(ui: &mut Ui, msg: &ChatMessage) {
    match msg.role {
        ChatRole::User => draw_user_message(ui, msg),
        ChatRole::Assistant => draw_assistant_message(ui, msg),
        ChatRole::System => draw_system_message(ui, msg),
        ChatRole::Tool => draw_tool_role_message(ui, msg),
    }
}

fn draw_user_message(ui: &mut Ui, msg: &ChatMessage) {
    let indent = if ui.available_width() > 260.0 { 16.0 } else { 0.0 };
    ui.horizontal(|ui| {
        if indent > 0.0 {
            ui.add_space(indent);
        }
        Frame::new()
            .fill(SPARK_BG_USER_MSG)
            .stroke(Stroke::new(1.0, SPARK_BORDER_COMPOSER))
            .corner_radius(CornerRadius::same(7))
            .inner_margin(Margin::symmetric(10, 8))
            .show(ui, |ui| {
                ui.set_width((ui.available_width()).max(90.0));
                ui.spacing_mut().item_spacing.y = 4.0;
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("You")
                            .size(10.5)
                            .strong()
                            .color(SPARK_ACCENT_BLUE_BRIGHT),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(
                            RichText::new(&msg.timestamp)
                                .size(10.0)
                                .color(SPARK_TEXT_MUTED),
                        );
                    });
                });
                ui.label(
                    RichText::new(&msg.text)
                        .size(12.0)
                        .color(SPARK_TEXT_PRIMARY),
                );
            });
    });
}

fn draw_assistant_message(ui: &mut Ui, msg: &ChatMessage) {
    // Borderless Unity Spark editorial layout directly on #18191D
    ui.vertical(|ui| {
        ui.set_width(ui.available_width().max(100.0));
        ui.spacing_mut().item_spacing.y = 5.0;

        if !msg.text.trim().is_empty() {
            draw_editorial_markdown_lines(ui, &msg.text);
        }

        if !msg.tools.is_empty() {
            ui.add_space(2.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(5.0, 4.0);
                for badge in &msg.tools {
                    draw_tool_badge(ui, badge);
                }
            });
        }

        if !msg.screenshots.is_empty() {
            ui.add_space(3.0);
            draw_screenshot_strip(ui, &msg.screenshots);
        }

        if !msg.timestamp.is_empty() {
            ui.add_space(1.0);
            ui.label(
                RichText::new(&msg.timestamp)
                    .size(10.0)
                    .color(SPARK_TEXT_MUTED),
            );
        }
    });
}

fn draw_editorial_markdown_lines(ui: &mut Ui, text: &str) {
    for raw_line in text.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            ui.add_space(4.0);
            continue;
        }

        if let Some(bullet_body) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
        {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.add_space(4.0);
                let (dot_rect, _) =
                    ui.allocate_exact_size(Vec2::new(6.0, 14.0), Sense::hover());
                ui.painter().circle_filled(
                    Pos2::new(dot_rect.center().x, dot_rect.top() + 7.0),
                    2.0,
                    SPARK_TEXT_SECONDARY,
                );
                let body_w = (ui.available_width() - 4.0).max(60.0);
                ui.vertical(|ui| {
                    ui.set_width(body_w);
                    draw_prefixed_body_text(ui, bullet_body, body_w);
                });
            });
        } else {
            let body_w = (ui.available_width() - 2.0).max(60.0);
            draw_prefixed_body_text(ui, trimmed, body_w);
        }
    }
}

fn draw_prefixed_body_text(ui: &mut Ui, line: &str, max_width: f32) {
    // Highlight clean "Label: description" lead-ins without relying on Unicode markdown fonts
    if let Some((prefix, rest)) = line.split_once(": ")
        && !prefix.is_empty()
        && prefix.len() <= 28
        && !prefix.contains("http")
        && !prefix.starts_with('[')
    {
        let mut job = egui::text::LayoutJob::default();
        job.wrap.max_width = max_width.max(60.0);
        job.append(
            &format!("{prefix}: "),
            0.0,
            egui::TextFormat {
                font_id: FontId::proportional(12.0),
                color: SPARK_TEXT_PRIMARY,
                ..Default::default()
            },
        );
        job.append(
            rest,
            0.0,
            egui::TextFormat {
                font_id: FontId::proportional(12.0),
                color: SPARK_TEXT_SECONDARY,
                ..Default::default()
            },
        );
        ui.add(egui::Label::new(job).wrap());
    } else {
        ui.add(
            egui::Label::new(RichText::new(line).size(12.0).color(SPARK_TEXT_PRIMARY)).wrap(),
        );
    }
}

fn draw_tool_badge(ui: &mut Ui, badge: &ChatToolBadge) {
    let prefix = if badge.success { "[OK]" } else { "[ERR]" };
    let full_text = if badge.summary.trim().is_empty() {
        format!("{prefix} {}", badge.name)
    } else {
        format!("{prefix} {}: {}", badge.name, badge.summary)
    };
    let display_text = truncate_display(&full_text, 46);

    let (accent, border, fg) = if badge.success {
        (SPARK_EMERALD, SPARK_BORDER_COMPOSER, SPARK_TEXT_SECONDARY)
    } else {
        (
            DANGER_RED,
            Color32::from_rgb(112, 52, 56),
            Color32::from_rgb(240, 178, 178),
        )
    };

    let font = FontId::monospace(10.5);
    let galley = ui.painter().layout_no_wrap(display_text, font, fg);
    let icon_d = 9.0;
    let pad_x = 6.0;
    let gap = 4.5;
    let max_w = ui.available_width().max(90.0);
    let desired_w = (pad_x * 2.0 + icon_d + gap + galley.size().x).min(max_w);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(desired_w, 20.0), Sense::hover());

    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        painter.rect(
            rect,
            CornerRadius::same(4),
            SPARK_BG_CARD,
            Stroke::new(1.0, border),
            StrokeKind::Inside,
        );
        let icon_rect = Rect::from_center_size(
            Pos2::new(rect.left() + pad_x + icon_d * 0.5, rect.center().y),
            Vec2::splat(icon_d),
        );
        if badge.success {
            paint_check_mark(painter, icon_rect, accent);
        } else {
            paint_close_x(painter, icon_rect, accent);
        }

        let text_left = rect.left() + pad_x + icon_d + gap;
        let clip = Rect::from_min_max(
            Pos2::new(text_left, rect.top()),
            Pos2::new((rect.right() - 4.0).max(text_left), rect.bottom()),
        );
        painter.with_clip_rect(clip).galley(
            Pos2::new(text_left, rect.center().y - galley.size().y * 0.5),
            galley,
            fg,
        );
    }

    let _ = resp.on_hover_text(full_text);
}

fn draw_screenshot_strip(ui: &mut Ui, shots: &[ChatScreenshotThumb]) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 5.0;

        // "Screenshots - N" header with painted camera icon
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 5.0;
            let (cam_rect, _) = ui.allocate_exact_size(Vec2::splat(12.0), Sense::hover());
            paint_camera_icon(ui.painter(), cam_rect, SPARK_TEXT_MUTED);
            ui.label(
                RichText::new(format!("Screenshots - {}", shots.len()))
                    .size(10.5)
                    .color(SPARK_TEXT_MUTED),
            );
        });

        let visible_count = shots.len().min(4);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(6.0, 4.0);
            for (idx, thumb) in shots.iter().take(visible_count).enumerate() {
                draw_screenshot_tile(ui, idx + 1, thumb);
            }
            if shots.len() > visible_count {
                ui.label(
                    RichText::new(format!("+{} more", shots.len() - visible_count))
                        .size(10.5)
                        .color(SPARK_TEXT_MUTED),
                );
            }
        });
    });
}

fn draw_screenshot_tile(ui: &mut Ui, index: usize, thumb: &ChatScreenshotThumb) {
    let tile_size = Vec2::new(56.0, 40.0);
    let (rect, resp) = ui.allocate_exact_size(tile_size, Sense::hover());

    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let border = if resp.hovered() {
            SPARK_ACCENT_BLUE_BRIGHT
        } else {
            SPARK_BORDER_COMPOSER
        };
        painter.rect(
            rect,
            CornerRadius::same(4),
            SPARK_BG_CARD,
            Stroke::new(1.0, border),
            StrokeKind::Inside,
        );

        let inner = rect.shrink(1.5);
        if let Some(tex_id) = thumb.texture_id {
            painter.image(
                tex_id,
                inner,
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                Color32::WHITE,
            );
        } else {
            let icon_rect = Rect::from_center_size(
                Pos2::new(rect.center().x, rect.center().y - 3.0),
                Vec2::splat(14.0),
            );
            paint_camera_icon(painter, icon_rect, SPARK_TEXT_MUTED);

            let caption = if thumb.label.trim().is_empty() {
                "Shot".to_string()
            } else {
                truncate_display(thumb.label.trim(), 8)
            };
            painter.with_clip_rect(inner).text(
                Pos2::new(rect.center().x, rect.bottom() - 4.0),
                Align2::CENTER_BOTTOM,
                caption,
                FontId::proportional(8.5),
                SPARK_TEXT_MUTED,
            );
        }

        // Top-left numbered corner pill (Unity Spark screenshot badge)
        let badge_rect = Rect::from_min_size(
            Pos2::new(rect.left() + 3.0, rect.top() + 3.0),
            Vec2::new(13.0, 12.0),
        );
        painter.rect_filled(
            badge_rect,
            CornerRadius::same(2),
            Color32::from_rgba_premultiplied(16, 17, 21, 210),
        );
        painter.text(
            badge_rect.center(),
            Align2::CENTER_CENTER,
            format!("{index}"),
            FontId::monospace(8.5),
            SPARK_TEXT_PRIMARY,
        );
    }

    let hover = if thumb.label.trim().is_empty() {
        thumb.path.clone()
    } else {
        format!("{}\n{}", thumb.label, thumb.path)
    };
    let _ = resp.on_hover_text(hover);
}

fn draw_system_message(ui: &mut Ui, msg: &ChatMessage) {
    let width = ui.available_width().max(100.0);
    let inner = Frame::new()
        .fill(Color32::from_rgb(27, 29, 35))
        .corner_radius(CornerRadius::same(4))
        .inner_margin(Margin {
            left: 10,
            right: 8,
            top: 5,
            bottom: 5,
        })
        .show(ui, |ui| {
            ui.set_width((width - 18.0).max(80.0));
            ui.label(
                RichText::new(&msg.text)
                    .size(11.0)
                    .color(SPARK_TEXT_SECONDARY),
            );
        });

    let rect = inner.response.rect;
    let bar = Rect::from_min_max(rect.left_top(), Pos2::new(rect.left() + 2.5, rect.bottom()));
    ui.painter()
        .rect_filled(bar, CornerRadius::same(1), SPARK_ACCENT_BLUE);
}

fn draw_tool_role_message(ui: &mut Ui, msg: &ChatMessage) {
    Frame::new()
        .fill(SPARK_BG_CARD)
        .stroke(Stroke::new(1.0, SPARK_BORDER))
        .corner_radius(CornerRadius::same(5))
        .inner_margin(Margin::symmetric(8, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width().max(90.0));
            ui.label(
                RichText::new("[TOOL]")
                    .size(10.0)
                    .monospace()
                    .color(SPARK_ACCENT_BLUE_BRIGHT),
            );
            ui.label(
                RichText::new(&msg.text)
                    .size(11.0)
                    .monospace()
                    .color(SPARK_TEXT_SECONDARY),
            );
        });
}

fn draw_live_streaming_block(ui: &mut Ui, chat: &AcpChatState) {
    ui.ctx().request_repaint_after(Duration::from_millis(50));
    let t = ui.input(|i| i.time) as f32;
    let pulse = (t * 4.5).sin() * 0.5 + 0.5;

    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 5.0;

        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let (dot_rect, _) = ui.allocate_exact_size(Vec2::splat(12.0), Sense::hover());
            let r = 2.6 + pulse * 1.4;
            let alpha = (130.0 + pulse * 125.0) as u8;
            let glow = Color32::from_rgba_unmultiplied(
                SPARK_ACCENT_BLUE_BRIGHT.r(),
                SPARK_ACCENT_BLUE_BRIGHT.g(),
                SPARK_ACCENT_BLUE_BRIGHT.b(),
                (alpha / 3).max(30),
            );
            ui.painter().circle_filled(dot_rect.center(), r + 2.2, glow);
            ui.painter().circle_filled(
                dot_rect.center(),
                r,
                Color32::from_rgba_unmultiplied(
                    SPARK_ACCENT_BLUE_BRIGHT.r(),
                    SPARK_ACCENT_BLUE_BRIGHT.g(),
                    SPARK_ACCENT_BLUE_BRIGHT.b(),
                    alpha,
                ),
            );

            let activity = if chat.last_activity_pill.trim().is_empty() {
                "Thinking..."
            } else {
                chat.last_activity_pill.trim()
            };
            ui.label(
                RichText::new(activity)
                    .size(11.0)
                    .color(SPARK_ACCENT_BLUE_BRIGHT),
            );
        });

        if !chat.streaming_buffer.is_empty() {
            let cursor = if chat.busy && pulse > 0.45 { " |" } else { "" };
            let live_text = format!("{}{cursor}", chat.streaming_buffer);
            draw_editorial_markdown_lines(ui, &live_text);
        }
    });
}

fn draw_task_plan_card(ui: &mut Ui, chat: &mut AcpChatState, list_max_height: f32) {
    let total = chat.tasks.len();
    let done = chat.completed_task_count();
    let any_in_progress = chat.tasks.iter().any(|t| t.in_progress && !t.done);
    if any_in_progress {
        ui.ctx().request_repaint_after(Duration::from_millis(65));
    }

    let frac = if total == 0 {
        0.0
    } else {
        (done as f32 / total as f32).clamp(0.0, 1.0)
    };
    let all_done = total > 0 && done == total;
    let plan_title = if chat.task_plan_title.trim().is_empty() {
        "Active Task Plan"
    } else {
        chat.task_plan_title.trim()
    };

    Frame::new()
        .fill(SPARK_BG_CARD)
        .stroke(Stroke::new(1.0, SPARK_BORDER))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width().max(120.0));
            ui.spacing_mut().item_spacing.y = 6.0;

            // Clickable header row
            let header_w = ui.available_width().max(100.0);
            let (header_rect, header_resp) =
                ui.allocate_exact_size(Vec2::new(header_w, 22.0), Sense::click());
            if header_resp.clicked() {
                chat.plan_expanded = !chat.plan_expanded;
            }

            if ui.is_rect_visible(header_rect) {
                let painter = ui.painter();

                let check_rect = Rect::from_center_size(
                    Pos2::new(header_rect.left() + 7.0, header_rect.center().y),
                    Vec2::splat(11.0),
                );
                let check_col = if all_done {
                    SPARK_EMERALD
                } else {
                    SPARK_ACCENT_BLUE_BRIGHT
                };
                paint_check_mark(painter, check_rect, check_col);

                // Right-side collapse chevron + "X of Y tasks"
                let chev_rect = Rect::from_center_size(
                    Pos2::new(header_rect.right() - 7.0, header_rect.center().y),
                    Vec2::splat(10.0),
                );
                let chev_col = if header_resp.hovered() {
                    SPARK_TEXT_PRIMARY
                } else {
                    SPARK_TEXT_MUTED
                };
                if chat.plan_expanded {
                    paint_chevron_down(painter, chev_rect, chev_col);
                } else {
                    paint_chevron_right(painter, chev_rect, chev_col);
                }

                let count_label = format!("{done} of {total} tasks");
                let count_galley = painter.layout_no_wrap(
                    count_label,
                    FontId::proportional(10.5),
                    SPARK_TEXT_MUTED,
                );
                let count_x = (chev_rect.left() - 8.0 - count_galley.size().x)
                    .max(header_rect.left() + 40.0);
                painter.galley(
                    Pos2::new(
                        count_x,
                        header_rect.center().y - count_galley.size().y * 0.5,
                    ),
                    count_galley,
                    SPARK_TEXT_MUTED,
                );

                // Clipped title on the left
                let title_left = header_rect.left() + 20.0;
                let title_right = (count_x - 8.0).max(title_left);
                let clip = Rect::from_min_max(
                    Pos2::new(title_left, header_rect.top()),
                    Pos2::new(title_right, header_rect.bottom()),
                );
                painter.with_clip_rect(clip).text(
                    Pos2::new(title_left, header_rect.center().y),
                    Align2::LEFT_CENTER,
                    plan_title,
                    FontId::proportional(12.0),
                    SPARK_TEXT_PRIMARY,
                );
            }

            // Crisp 3px steel-blue progress bar
            let bar_w = ui.available_width().max(80.0);
            let (bar_rect, _) = ui.allocate_exact_size(Vec2::new(bar_w, 3.0), Sense::hover());
            if ui.is_rect_visible(bar_rect) {
                let painter = ui.painter();
                painter.rect_filled(
                    bar_rect,
                    CornerRadius::same(2),
                    Color32::from_rgb(43, 47, 58),
                );
                if frac > 0.001 {
                    let fill_rect = Rect::from_min_size(
                        bar_rect.min,
                        Vec2::new((bar_rect.width() * frac).max(3.0), bar_rect.height()),
                    );
                    let fill_col = if all_done {
                        SPARK_EMERALD
                    } else {
                        SPARK_ACCENT_BLUE
                    };
                    painter.rect_filled(fill_rect, CornerRadius::same(2), fill_col);
                }
            }

            // Expanded task checklist
            if chat.plan_expanded {
                let t = ui.input(|i| i.time) as f32;
                let pulse = (t * 4.5).sin() * 0.5 + 0.5;
                ScrollArea::vertical()
                    .id_salt("ai_chat_task_plan_rows")
                    .max_height(list_max_height)
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 4.5;
                        for task in &chat.tasks {
                            draw_task_row(ui, task, pulse);
                        }
                    });
            }
        });
}

fn draw_task_row(ui: &mut Ui, task: &ChatTaskItem, pulse: f32) {
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 7.0;
        let (icon_rect, _) = ui.allocate_exact_size(Vec2::new(13.0, 15.0), Sense::hover());
        let circle_rect = Rect::from_center_size(
            Pos2::new(icon_rect.center().x, icon_rect.top() + 7.5),
            Vec2::splat(12.0),
        );
        paint_task_circle(ui.painter(), circle_rect, task.done, task.in_progress, pulse);

        let mut text = RichText::new(&task.title).size(11.5);
        if task.done {
            text = text.color(SPARK_TEXT_MUTED).strikethrough();
        } else if task.in_progress {
            text = text.color(SPARK_TEXT_PRIMARY);
        } else {
            text = text.color(SPARK_TEXT_SECONDARY);
        }
        ui.label(text);
    });
}

fn draw_composer_card(ui: &mut Ui, chat: &mut AcpChatState) {
    Frame::new()
        .fill(SPARK_BG_COMPOSER)
        .stroke(Stroke::new(1.0, SPARK_BORDER_COMPOSER))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width().max(120.0));
            ui.spacing_mut().item_spacing.y = 7.0;

            // 1. Compact horizontal row of 1-click starter prompt chips
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(5.0, 4.0);
                for &(chip_label, chip_prompt) in &STARTER_CHIPS {
                    if draw_starter_chip(ui, chip_label, chip_prompt).clicked() {
                        if chat.busy {
                            chat.draft_prompt = chip_prompt.to_string();
                        } else {
                            chat.draft_prompt.clear();
                            chat.pending_actions
                                .push(AcpUiAction::SendPrompt(chip_prompt.to_string()));
                        }
                    }
                }
            });

            // 2. Multiline TextEdit (Enter sends, Shift+Enter inserts newline)
            let mut submit_now = false;
            ScrollArea::vertical()
                .id_salt("ai_chat_composer_text_scroll")
                .max_height(84.0)
                .show(ui, |ui| {
                    let edit_resp = ui.add(
                        TextEdit::multiline(&mut chat.draft_prompt)
                            .id_salt("ai_chat_composer_input")
                            .desired_rows(2)
                            .desired_width(f32::INFINITY)
                            .frame(Frame::NONE)
                            .font(FontId::proportional(12.0))
                            .hint_text(
                                RichText::new("Describe a scene, animation, or game...")
                                    .size(12.0)
                                    .color(SPARK_TEXT_MUTED),
                            )
                            .return_key(KeyboardShortcut::new(Modifiers::SHIFT, Key::Enter)),
                    );

                    if edit_resp.has_focus()
                        && !chat.busy
                        && ui.input_mut(|i| {
                            let enter_without_shift = !i.modifiers.shift
                                && i.events.iter().any(|ev| {
                                    matches!(
                                        ev,
                                        egui::Event::Key {
                                            key: Key::Enter,
                                            pressed: true,
                                            modifiers,
                                            ..
                                        } if !modifiers.shift
                                    )
                                });
                            if enter_without_shift {
                                i.consume_key(Modifiers::NONE, Key::Enter)
                            } else {
                                false
                            }
                        })
                    {
                        submit_now = true;
                    }
                });

            // 3. Composer footer bar: Camera + Agent pill (left), Send / Stop (right)
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;

                // Painted Camera Snapshot button
                let (cam_rect, cam_resp) =
                    ui.allocate_exact_size(Vec2::new(26.0, 24.0), Sense::click());
                if ui.is_rect_visible(cam_rect) {
                    let hovered = cam_resp.hovered();
                    let bg = if hovered {
                        SPARK_BG_HOVER
                    } else {
                        SPARK_BG_ELEVATED
                    };
                    let stroke = if hovered {
                        SPARK_BORDER_STRONG
                    } else {
                        SPARK_BORDER_COMPOSER
                    };
                    let fg = if hovered {
                        SPARK_TEXT_PRIMARY
                    } else {
                        SPARK_TEXT_SECONDARY
                    };
                    ui.painter().rect(
                        cam_rect,
                        CornerRadius::same(5),
                        bg,
                        Stroke::new(1.0, stroke),
                        StrokeKind::Inside,
                    );
                    paint_camera_icon(ui.painter(), cam_rect.shrink(5.5), fg);
                }
                if cam_resp
                    .on_hover_text("Capture 3D viewport snapshot into chat")
                    .clicked()
                {
                    chat.pending_actions
                        .push(AcpUiAction::CaptureViewportSnapshot);
                }

                // Active Agent / Mode pill (click opens ACP drawer)
                let mode_pill = draw_composer_mode_pill(
                    ui,
                    chat.preset.short_label(),
                    status_dot_color(chat),
                    chat.connect_drawer_open,
                );
                if mode_pill
                    .on_hover_text("Click to switch ACP agent preset or copy MCP bridge config")
                    .clicked()
                {
                    chat.connect_drawer_open = !chat.connect_drawer_open;
                }

                // Right-aligned Send or Stop CTA
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if chat.busy {
                        if draw_action_button(
                            ui,
                            "Stop",
                            Color32::from_rgb(138, 44, 48),
                            DANGER_RED,
                            Color32::WHITE,
                            true,
                            Some(paint_stop),
                        )
                        .on_hover_text("Cancel active agent generation")
                        .clicked()
                        {
                            chat.pending_actions.push(AcpUiAction::CancelPrompt);
                        }
                    } else {
                        let has_text = !chat.draft_prompt.trim().is_empty();
                        let fill = if has_text {
                            SPARK_ACCENT_BLUE
                        } else {
                            SPARK_BG_ELEVATED
                        };
                        let border = if has_text {
                            SPARK_ACCENT_BLUE_BRIGHT
                        } else {
                            SPARK_BORDER_COMPOSER
                        };
                        let fg = if has_text {
                            Color32::WHITE
                        } else {
                            SPARK_TEXT_MUTED
                        };
                        if draw_action_button(
                            ui,
                            "Send",
                            fill,
                            border,
                            fg,
                            has_text,
                            Some(paint_send_arrow),
                        )
                        .on_hover_text("Send prompt (Enter to send, Shift+Enter for new line)")
                        .clicked()
                        {
                            submit_now = true;
                        }
                    }
                });
            });

            if submit_now && !chat.busy {
                let prompt = chat.draft_prompt.trim().to_string();
                if !prompt.is_empty() {
                    chat.draft_prompt.clear();
                    chat.pending_actions.push(AcpUiAction::SendPrompt(prompt));
                }
            }
        });
}

fn draw_starter_chip(ui: &mut Ui, label: &str, full_prompt: &str) -> Response {
    let font = FontId::proportional(10.5);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font, SPARK_TEXT_SECONDARY);
    let desired = Vec2::new(galley.size().x + 14.0, 20.0);
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());

    if ui.is_rect_visible(rect) {
        let hovered = resp.hovered();
        let bg = if hovered {
            SPARK_BG_HOVER
        } else {
            SPARK_BG_ELEVATED
        };
        let border = if hovered {
            SPARK_ACCENT_BLUE
        } else {
            SPARK_BORDER_COMPOSER
        };
        let fg = if hovered {
            SPARK_TEXT_PRIMARY
        } else {
            SPARK_TEXT_SECONDARY
        };

        let painter = ui.painter();
        painter.rect(
            rect,
            CornerRadius::same(10),
            bg,
            Stroke::new(1.0, border),
            StrokeKind::Inside,
        );
        painter.galley(
            Pos2::new(
                rect.center().x - galley.size().x * 0.5,
                rect.center().y - galley.size().y * 0.5,
            ),
            galley,
            fg,
        );
    }

    resp.on_hover_text(full_prompt)
}

fn draw_composer_mode_pill(
    ui: &mut Ui,
    label: &str,
    dot_color: Color32,
    drawer_open: bool,
) -> Response {
    let font = FontId::proportional(10.5);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font, SPARK_TEXT_SECONDARY);
    let dot_d = 5.5;
    let pad_x = 7.0;
    let gap = 5.0;
    let desired = Vec2::new(pad_x * 2.0 + dot_d + gap + galley.size().x, 24.0);
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());

    if ui.is_rect_visible(rect) {
        let hovered = resp.hovered();
        let (bg, border, fg) = if drawer_open {
            (SPARK_ACCENT_BLUE_TINT, SPARK_ACCENT_BLUE, SPARK_TEXT_PRIMARY)
        } else if hovered {
            (SPARK_BG_HOVER, SPARK_BORDER_STRONG, SPARK_TEXT_PRIMARY)
        } else {
            (SPARK_BG_ELEVATED, SPARK_BORDER_COMPOSER, SPARK_TEXT_SECONDARY)
        };
        let painter = ui.painter();
        painter.rect(
            rect,
            CornerRadius::same(5),
            bg,
            Stroke::new(1.0, border),
            StrokeKind::Inside,
        );
        paint_status_dot(
            painter,
            Pos2::new(rect.left() + pad_x + dot_d * 0.5, rect.center().y),
            dot_d * 0.5,
            dot_color,
            false,
        );
        painter.galley(
            Pos2::new(
                rect.left() + pad_x + dot_d + gap,
                rect.center().y - galley.size().y * 0.5,
            ),
            galley,
            fg,
        );
    }

    resp
}

// ============================================================================
// Pure egui::Painter vector icon primitives (zero Unicode / zero tofu)
// ============================================================================

#[inline]
fn pt(rect: Rect, nx: f32, ny: f32) -> Pos2 {
    Pos2::new(
        rect.left() + rect.width() * nx,
        rect.top() + rect.height() * ny,
    )
}

fn paint_status_dot(painter: &Painter, center: Pos2, radius: f32, color: Color32, halo: bool) {
    if halo {
        let ring = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 54);
        painter.circle_filled(center, radius + 2.0, ring);
    }
    painter.circle_filled(center, radius, color);
}

fn paint_check_mark(painter: &Painter, rect: Rect, color: Color32) {
    let w = (rect.width().min(rect.height()) * 0.14).clamp(1.25, 2.2);
    let stroke = Stroke::new(w, color);
    let a = pt(rect, 0.16, 0.52);
    let b = pt(rect, 0.42, 0.78);
    let c = pt(rect, 0.86, 0.24);
    painter.add(Shape::line(vec![a, b, c], stroke));
}

fn paint_task_circle(painter: &Painter, rect: Rect, done: bool, in_progress: bool, pulse: f32) {
    let center = rect.center();
    let r = (rect.width().min(rect.height()) * 0.44).max(3.5);

    if done {
        painter.circle_stroke(
            center,
            r,
            Stroke::new(1.2, Color32::from_rgb(74, 108, 160)),
        );
        paint_check_mark(painter, rect.shrink(2.2), SPARK_ACCENT_BLUE_BRIGHT);
    } else if in_progress {
        let halo_alpha = (50.0 + pulse * 70.0) as u8;
        painter.circle_filled(
            center,
            r + 1.2,
            Color32::from_rgba_unmultiplied(
                SPARK_ACCENT_BLUE_BRIGHT.r(),
                SPARK_ACCENT_BLUE_BRIGHT.g(),
                SPARK_ACCENT_BLUE_BRIGHT.b(),
                halo_alpha,
            ),
        );
        painter.circle_stroke(center, r, Stroke::new(1.3, SPARK_ACCENT_BLUE_BRIGHT));
        painter.circle_filled(center, (r * 0.48).max(1.8), SPARK_ACCENT_BLUE_BRIGHT);
    } else {
        painter.circle_stroke(center, r, Stroke::new(1.15, Color32::from_rgb(88, 94, 110)));
    }
}

fn paint_send_arrow(painter: &Painter, rect: Rect, color: Color32) {
    let w = (rect.width().min(rect.height()) * 0.14).clamp(1.3, 2.1);
    let stroke = Stroke::new(w, color);
    let top = pt(rect, 0.50, 0.16);
    let bot = pt(rect, 0.50, 0.84);
    painter.line_segment([bot, top], stroke);
    painter.line_segment([top, pt(rect, 0.22, 0.46)], stroke);
    painter.line_segment([top, pt(rect, 0.78, 0.46)], stroke);
}

fn paint_camera_icon(painter: &Painter, rect: Rect, color: Color32) {
    let w = (rect.width().min(rect.height()) * 0.11).clamp(1.1, 1.8);
    let stroke = Stroke::new(w, color);

    // Camera body
    let body = Rect::from_min_max(pt(rect, 0.10, 0.30), pt(rect, 0.90, 0.84));
    painter.rect_stroke(body, CornerRadius::same(2), stroke, StrokeKind::Inside);

    // Top viewfinder bump
    let bump = vec![
        pt(rect, 0.32, 0.30),
        pt(rect, 0.39, 0.16),
        pt(rect, 0.61, 0.16),
        pt(rect, 0.68, 0.30),
    ];
    painter.add(Shape::line(bump, stroke));

    // Lens ring
    let lens_c = pt(rect, 0.50, 0.57);
    let lens_r = (rect.width().min(rect.height()) * 0.17).max(1.8);
    painter.circle_stroke(lens_c, lens_r, stroke);
}

fn paint_copy_icon(painter: &Painter, rect: Rect, color: Color32) {
    let w = (rect.width().min(rect.height()) * 0.11).clamp(1.1, 1.7);
    let stroke = Stroke::new(w, color);
    let back = Rect::from_min_max(pt(rect, 0.14, 0.14), pt(rect, 0.66, 0.68));
    let front = Rect::from_min_max(pt(rect, 0.34, 0.32), pt(rect, 0.86, 0.86));
    painter.rect_stroke(back, CornerRadius::same(1), stroke, StrokeKind::Inside);
    painter.rect_filled(front, CornerRadius::same(1), SPARK_BG_ELEVATED);
    painter.rect_stroke(front, CornerRadius::same(1), stroke, StrokeKind::Inside);
}

fn lighten_color(col: Color32, delta: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(
        col.r().saturating_add(delta),
        col.g().saturating_add(delta),
        col.b().saturating_add(delta),
        col.a(),
    )
}

fn truncate_display(text: &str, max_chars: usize) -> String {
    let mut chars = text.chars();
    let collected: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        let trimmed: String = collected
            .chars()
            .take(max_chars.saturating_sub(3))
            .collect();
        format!("{trimmed}...")
    } else {
        collected
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, PointerButton, RawInput};

    fn run_panel_frame(
        ctx: &egui::Context,
        size: Vec2,
        events: Vec<Event>,
        chat: &mut AcpChatState,
        project_name: &str,
        tweaks_called: &mut bool,
    ) -> egui::FullOutput {
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
            events,
            ..Default::default()
        };
        let mut out = ctx.run_ui(raw, |ui| {
            draw_ai_chat_panel(ui, chat, project_name, |ui| {
                *tweaks_called = true;
                ui.label("Tweaks inspector content");
            });
        });
        out.textures_delta.clear();
        out
    }

    #[test]
    fn renders_cleanly_in_chat_drawer_streaming_and_tweaks_modes() {
        let ctx = egui::Context::default();
        studio_ui_kit::apply_studio_theme(&ctx);

        let mut chat = AcpChatState::default();
        chat.push_user_message("Build a whispering cave stage");
        chat.record_tool_call("set_blocks", "142 blocks", true);
        chat.record_tool_call("spawn_light", "missing anchor", false);
        chat.record_screenshot("shots/cave_01.png", "Cave 01");
        chat.record_screenshot("shots/cave_02.png", "Cave 02");
        if let Some(msg) = chat.messages.last_mut()
            && let Some(first) = msg.screenshots.first_mut()
        {
            first.texture_id = Some(egui::TextureId::Managed(42));
        }
        chat.push_assistant_message(
            "Built the cave mouth and added lanterns.\n\n- Floor: mossy cobblestone path\n- Lighting: warm 2800K sconce",
            Vec::new(),
        );
        chat.push_system_note("Live bridge listening on 127.0.0.1:47321");
        chat.busy = true;
        chat.streaming_buffer = "Adjusting camera focal length...".to_string();
        chat.connect_drawer_open = true;
        chat.select_preset(AcpAgentPreset::ClaudeCode);
        chat.status = AcpConnectionStatus::Error("binary not found".to_string());

        let mut tweaks_called = false;
        let out_chat = run_panel_frame(
            &ctx,
            Vec2::new(340.0, 760.0),
            Vec::new(),
            &mut chat,
            "Whispering Cave Short",
            &mut tweaks_called,
        );
        assert!(!out_chat.shapes.is_empty());
        assert!(!tweaks_called);

        // Narrow dock sanity pass with collapsed task plan
        chat.plan_expanded = false;
        chat.busy = false;
        chat.streaming_buffer.clear();
        let out_narrow = run_panel_frame(
            &ctx,
            Vec2::new(260.0, 560.0),
            Vec::new(),
            &mut chat,
            "Very Long Minecraft Cinematic Project Title That Truncates",
            &mut tweaks_called,
        );
        assert!(!out_narrow.shapes.is_empty());

        // Tweaks sub-tab invokes tweaks_body closure
        chat.sub_tab = AiChatSubTab::Tweaks;
        let out_tweaks = run_panel_frame(
            &ctx,
            Vec2::new(340.0, 760.0),
            Vec::new(),
            &mut chat,
            "Whispering Cave Short",
            &mut tweaks_called,
        );
        assert!(!out_tweaks.shapes.is_empty());
        assert!(tweaks_called);
    }

    #[test]
    fn starter_chips_and_vector_icons_are_pure_ascii_and_emit_shapes() {
        for &(label, prompt) in &STARTER_CHIPS {
            assert!(label.is_ascii(), "chip label must be pure ASCII: {label}");
            assert!(prompt.is_ascii(), "chip prompt must be pure ASCII: {prompt}");
        }

        let ctx = egui::Context::default();
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(240.0, 120.0))),
            ..Default::default()
        };
        let mut out = ctx.run_ui(raw, |ui| {
            let p = ui.painter();
            let r = |x: f32| Rect::from_min_size(Pos2::new(x, 12.0), Vec2::splat(18.0));
            paint_check_mark(p, r(10.0), SPARK_EMERALD);
            paint_task_circle(p, r(34.0), true, false, 0.5);
            paint_task_circle(p, r(58.0), false, true, 0.8);
            paint_task_circle(p, r(82.0), false, false, 0.0);
            paint_send_arrow(p, r(106.0), Color32::WHITE);
            paint_camera_icon(p, r(130.0), SPARK_TEXT_SECONDARY);
            paint_copy_icon(p, r(154.0), SPARK_TEXT_SECONDARY);
            paint_status_dot(p, Pos2::new(186.0, 21.0), 3.0, SPARK_EMERALD, true);
        });
        assert!(!out.shapes.is_empty());
        out.textures_delta.clear();
    }

    fn click_events(pos: Pos2) -> (Vec<Event>, Vec<Event>) {
        (
            vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed: true,
                    modifiers: Modifiers::NONE,
                },
            ],
            vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed: false,
                    modifiers: Modifiers::NONE,
                },
            ],
        )
    }

    #[test]
    fn enter_in_focused_composer_sends_prompt_and_shift_enter_inserts_newline() {
        let ctx = egui::Context::default();
        studio_ui_kit::apply_studio_theme(&ctx);

        let mut chat = AcpChatState::default();
        chat.draft_prompt = "Add warm lanterns around the shrine".to_string();
        let size = Vec2::new(360.0, 720.0);
        let mut tweaks_called = false;

        // Warm up 2 frames so Panel::bottom settles its exact height & hit-test rects
        for _ in 0..2 {
            let _ = run_panel_frame(&ctx, size, Vec::new(), &mut chat, "Shrine", &mut tweaks_called);
        }

        // Click inside the composer multiline input area to focus it
        let click_pos = Pos2::new(140.0, size.y - 68.0);
        let (down, up) = click_events(click_pos);
        let _ = run_panel_frame(&ctx, size, down, &mut chat, "Shrine", &mut tweaks_called);
        let _ = run_panel_frame(&ctx, size, up, &mut chat, "Shrine", &mut tweaks_called);

        // Shift+Enter inserts a newline and does NOT send
        let _ = run_panel_frame(
            &ctx,
            size,
            vec![Event::Key {
                key: Key::Enter,
                physical_key: Some(Key::Enter),
                pressed: true,
                repeat: false,
                modifiers: Modifiers::SHIFT,
            }],
            &mut chat,
            "Shrine",
            &mut tweaks_called,
        );
        assert!(chat.pending_actions.is_empty());
        assert!(
            chat.draft_prompt.contains('\n'),
            "Shift+Enter should insert a newline into draft_prompt, got: {:?}",
            chat.draft_prompt
        );
        let expected_prompt = chat.draft_prompt.trim().to_string();

        // Plain Enter sends the prompt and clears draft_prompt
        let _ = run_panel_frame(
            &ctx,
            size,
            vec![Event::Key {
                key: Key::Enter,
                physical_key: Some(Key::Enter),
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
            &mut chat,
            "Shrine",
            &mut tweaks_called,
        );

        let actions = chat.take_actions();
        assert_eq!(actions, vec![AcpUiAction::SendPrompt(expected_prompt)]);
        assert!(chat.draft_prompt.is_empty());
    }

    #[test]
    fn interactive_clicks_toggle_subtabs_drawer_and_emit_actions() {
        let ctx = egui::Context::default();
        studio_ui_kit::apply_studio_theme(&ctx);

        let mut chat = AcpChatState::default();
        let size = Vec2::new(360.0, 720.0);
        let mut tweaks_called = false;

        // Warm up 2 frames
        for _ in 0..2 {
            let _ = run_panel_frame(&ctx, size, Vec::new(), &mut chat, "Demo", &mut tweaks_called);
        }

        // Click the ACP :47321 pill in the top-right corner of the tab bar
        let acp_pill_pos = Pos2::new(size.x - 45.0, 17.0);
        let (down, up) = click_events(acp_pill_pos);
        let _ = run_panel_frame(&ctx, size, down, &mut chat, "Demo", &mut tweaks_called);
        let _ = run_panel_frame(&ctx, size, up, &mut chat, "Demo", &mut tweaks_called);
        assert!(chat.connect_drawer_open, "clicking ACP pill should open drawer");

        // Click TWEAKS tab near top-left
        let tweaks_pos = Pos2::new(78.0, 17.0);
        let (down, up) = click_events(tweaks_pos);
        let _ = run_panel_frame(&ctx, size, down, &mut chat, "Demo", &mut tweaks_called);
        let _ = run_panel_frame(&ctx, size, up, &mut chat, "Demo", &mut tweaks_called);
        assert_eq!(chat.sub_tab, AiChatSubTab::Tweaks);
        assert!(tweaks_called);

        // Switch back to CHAT and click Camera Snapshot button in bottom-left of composer
        chat.sub_tab = AiChatSubTab::Chat;
        chat.connect_drawer_open = false;
        for _ in 0..2 {
            let _ = run_panel_frame(&ctx, size, Vec::new(), &mut chat, "Demo", &mut tweaks_called);
        }
        let cam_pos = Pos2::new(33.0, size.y - 30.0);
        let (down, up) = click_events(cam_pos);
        let _ = run_panel_frame(&ctx, size, down, &mut chat, "Demo", &mut tweaks_called);
        let _ = run_panel_frame(&ctx, size, up, &mut chat, "Demo", &mut tweaks_called);
        assert_eq!(chat.take_actions(), vec![AcpUiAction::CaptureViewportSnapshot]);

        // While busy, clicking Stop in bottom-right emits CancelPrompt
        chat.busy = true;
        for _ in 0..2 {
            let _ = run_panel_frame(&ctx, size, Vec::new(), &mut chat, "Demo", &mut tweaks_called);
        }
        let stop_pos = Pos2::new(size.x - 44.0, size.y - 30.0);
        let (down, up) = click_events(stop_pos);
        let _ = run_panel_frame(&ctx, size, down, &mut chat, "Demo", &mut tweaks_called);
        let _ = run_panel_frame(&ctx, size, up, &mut chat, "Demo", &mut tweaks_called);
        assert_eq!(chat.take_actions(), vec![AcpUiAction::CancelPrompt]);
    }
}
