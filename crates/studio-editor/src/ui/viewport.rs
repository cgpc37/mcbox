//! Interactive 3D Viewport panel: GPU offscreen texture, Play Mode HUD/Inventory/Look/Break/Place,
//! Voxel tools with full BlockState placement, 3D Bone Gizmos/OBB picking, Orbit/Pan/Zoom +
//! First-Person fly, Floating Overlays, Subtitles & Polished Narrative Dialogue Box.

use super::theme;
use super::viewport_overlays::draw_viewport_overlays;
use super::workspace::Workspace;
use super::{StudioState};
use crate::gizmo::{draw_and_interact_gizmos, screen_to_world_ray};
use crate::viewport_renderer::director_view_proj;
use egui::{Align2, Area, Color32, CornerRadius, FontId, Id, Order, Pos2, Rect, RichText, Sense, Stroke, Vec2};
use studio_gameplay::{hud, inventory_screen};
use studio_logic::DialogueView;

pub fn draw_viewport(state: &mut StudioState, ui: &mut egui::Ui, viewport_tex: egui::TextureId) {
    let avail = ui.available_size();
    let ppp = ui.ctx().pixels_per_point();
    let px_w = (avail.x * ppp).round().max(64.0) as u32;
    let px_h = (avail.y * ppp).round().max(64.0) as u32;
    state.viewport_desired_size = [px_w, px_h];

    let (rect, response) = ui.allocate_exact_size(avail, Sense::click_and_drag());
    ui.painter().image(
        viewport_tex,
        rect,
        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
        Color32::WHITE,
    );

    // Draw floating viewport overlays on the Foreground layer and check pointer consumption
    let overlay = draw_viewport_overlays(state, ui, rect);

    state.viewport_hover_ray = None;

    let dialogue_open = state.has_open_dialogue();
    let in_play = state.play_session.is_some();

    if in_play {
        // Draw authentic Minecraft-style Play Mode HUD (crosshair, hearts, hunger, air, hotbar)
        if rect.width() >= 420.0 && rect.height() >= 200.0 {
            let icons_map = &state.block_icons;
            let icon_lookup = |id: &str| -> Option<(egui::TextureId, Rect)> {
                let bare = id.split('[').next().unwrap_or(id);
                icons_map
                    .get(id)
                    .or_else(|| icons_map.get(bare))
                    .copied()
            };
            hud(
                ui.painter(),
                rect,
                &state.player_stats,
                &state.inventory,
                &icon_lookup,
            );
        }

        // Draw nearby NPC interaction hint below crosshair when facing an NPC within 3 blocks
        if !dialogue_open
            && !state.inventory_open
            && let Some((_, npc_name)) = state
                .play_session
                .as_ref()
                .and_then(|s| s.nearby_npc.as_ref())
        {
            draw_interact_prompt(ui.painter(), rect, npc_name);
        }

        // Pause look & block interaction while inventory or dialogue is open
        if !overlay.consumed_pointer
            && !overlay.hovered_overlay
            && !dialogue_open
            && !state.inventory_open
        {
            if response.dragged_by(egui::PointerButton::Primary)
                || response.dragged_by(egui::PointerButton::Secondary)
            {
                let d = response.drag_delta();
                state.pending_player_input.look_dx += d.x;
                state.pending_player_input.look_dy += d.y;
            } else if response.clicked_by(egui::PointerButton::Primary) {
                state.pending_play_break = true;
            } else if response.clicked_by(egui::PointerButton::Secondary) {
                state.pending_play_place = true;
            }

            if response.hovered() {
                let scroll = ui.input(|i| i.smooth_scroll_delta.y);
                if scroll.abs() > 1.0 {
                    if scroll > 0.0 {
                        state.inventory.select_prev();
                    } else {
                        state.inventory.select_next();
                    }
                }
            }
        }

        // Minecraft-style 9x3 + hotbar Inventory modal (toggled with E)
        if state.inventory_open {
            let icons_map = state.block_icons.clone();
            let icon_lookup = |id: &str| -> Option<(egui::TextureId, Rect)> {
                let bare = id.split('[').next().unwrap_or(id);
                icons_map
                    .get(id)
                    .or_else(|| icons_map.get(bare))
                    .copied()
            };
            let inv_resp = inventory_screen(
                ui.ctx(),
                &mut state.inventory,
                &mut state.inventory_screen_state,
                &icon_lookup,
                None,
            );
            if inv_resp.changed {
                state
                    .logic_runtime
                    .set_inventory_snapshot(state.inventory.to_count_map());
            }
            if inv_resp.closed {
                state.inventory_open = false;
            }
        }
    } else if state.voxel.enabled && !dialogue_open {
        let aspect = (rect.width() / rect.height().max(1.0)).max(0.1);
        let view_proj = if state.use_director_camera {
            let pose = state.sequence.camera.sample(state.sequence.current_time);
            director_view_proj(pose, aspect)
        } else {
            state.editor_camera.view_proj(aspect)
        };

        if !overlay.hovered_overlay
            && let Some(hover_pos) = response.hover_pos()
        {
            state.viewport_hover_ray = Some(screen_to_world_ray(view_proj, rect, hover_pos));
        }

        // Left-click applies the active voxel tool (while dragging orbits/looks)
        if !overlay.consumed_pointer
            && !overlay.hovered_overlay
            && response.clicked_by(egui::PointerButton::Primary)
            && let Some(hit) = state.voxel.hovered
        {
            let (alt, shift) = ui.input(|i| (i.modifiers.alt, i.modifiers.shift));
            state.apply_voxel_tool_at_hit(hit, shift, alt);
        }

        if !overlay.consumed_pointer && !overlay.hovered_overlay && !state.use_director_camera {
            handle_camera_navigation(state, ui, &response);
        }
    } else {
        // Interactive 3D Gizmos (Translate arrows, Rotate rings, IK handles, OBB click-to-pick)
        let gizmo_consumed = if !overlay.consumed_pointer
            && !overlay.hovered_overlay
            && !dialogue_open
            && matches!(state.workspace, Workspace::Animate | Workspace::Build)
        {
            draw_and_interact_gizmos(state, ui, rect, &response)
        } else {
            false
        };

        if !gizmo_consumed
            && !overlay.consumed_pointer
            && !overlay.hovered_overlay
            && !state.use_director_camera
            && !dialogue_open
        {
            handle_camera_navigation(state, ui, &response);
        }
    }

    // Active subtitle banner (from LogicEffect::ShowSubtitle or BehaviorAction::ShowMessage)
    if !dialogue_open
        && let Some((subtitle, _)) = &state.active_subtitle
    {
        draw_subtitle_banner(ui.painter(), rect, subtitle, in_play);
    }

    // Polished Interactive Narrative Dialogue Overlay (studio-logic DialogueView first, legacy fallback)
    if let Some(view) = state.active_logic_dialogue.clone() {
        draw_logic_dialogue_overlay(state, ui, rect, &view, in_play);
    } else if let Some(node_idx) = state.active_dialogue_node
        && let Some(node) = state.sequence.trigger.dialogue.get(node_idx).cloned()
    {
        draw_legacy_dialogue_overlay(state, ui, rect, &node, in_play);
    }
}

fn draw_interact_prompt(painter: &egui::Painter, rect: Rect, npc_name: &str) {
    let text = format!("[E / Right-Click] Talk to {npc_name}");
    let font = FontId::proportional(12.0);
    let galley = painter.layout_no_wrap(text, font, theme::TEXT_PRIMARY);
    let size = Vec2::new(galley.size().x + 20.0, galley.size().y + 10.0);
    let pill = Rect::from_center_size(Pos2::new(rect.center().x, rect.center().y + 30.0), size);
    painter.rect_filled(pill, 6.0, theme::BG_OVERLAY_PILL);
    painter.rect_stroke(
        pill,
        6.0,
        Stroke::new(1.0, theme::ACCENT_GREEN),
        egui::StrokeKind::Inside,
    );
    painter.galley(
        Pos2::new(pill.left() + 10.0, pill.center().y - galley.size().y * 0.5),
        galley,
        theme::TEXT_PRIMARY,
    );
}

fn draw_subtitle_banner(painter: &egui::Painter, rect: Rect, text: &str, in_play: bool) {
    let max_w = (rect.width() - 48.0).clamp(180.0, 620.0);
    let font = FontId::proportional(13.0);
    let galley = painter.layout(text.to_string(), font, Color32::WHITE, max_w - 24.0);
    let size = Vec2::new(galley.size().x + 24.0, galley.size().y + 12.0);
    let bottom_y = if in_play {
        (rect.bottom() - 122.0).max(rect.top() + 56.0)
    } else {
        (rect.bottom() - 78.0).max(rect.top() + 56.0)
    };
    let pill = Rect::from_center_size(Pos2::new(rect.center().x, bottom_y - size.y * 0.5), size);
    painter.rect_filled(pill, 6.0, Color32::from_rgba_unmultiplied(16, 18, 24, 220));
    painter.rect_stroke(
        pill,
        6.0,
        Stroke::new(1.0, theme::BORDER_STRONG),
        egui::StrokeKind::Inside,
    );
    painter.galley(
        Pos2::new(pill.left() + 12.0, pill.top() + 6.0),
        galley,
        Color32::WHITE,
    );
}

fn draw_logic_dialogue_overlay(
    state: &mut StudioState,
    ui: &egui::Ui,
    rect: Rect,
    view: &DialogueView,
    in_play: bool,
) {
    let box_w = (rect.width() - 48.0).clamp(280.0, 580.0);
    let choice_rows = view.choices.len().max(1);
    let est_h = 104.0 + choice_rows as f32 * 30.0;
    // Place cleanly above the Play Mode HUD hotbar+vitals (116px) so zero overlap occurs
    let bottom_margin = if in_play { 122.0 } else { 18.0 };
    let y = (rect.bottom() - est_h - bottom_margin).clamp(
        rect.top() + 12.0,
        (rect.bottom() - 120.0).max(rect.top() + 12.0),
    );
    let box_pos = Pos2::new(rect.center().x - box_w * 0.5, y);

    let mut chosen_idx: Option<usize> = None;
    let mut dismissed = false;

    Area::new(Id::unique("studio_logic_dialogue_overlay"))
        .order(Order::Foreground)
        .fixed_pos(box_pos)
        .show(ui.ctx(), |ui| {
            egui::Frame::new()
                .fill(Color32::from_rgba_unmultiplied(18, 21, 27, 244))
                .stroke(Stroke::new(1.5, theme::ACCENT_GREEN))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(egui::Margin::same(12))
                .show(ui, |ui| {
                    ui.set_width(box_w - 24.0);

                    // Top row: Pixel-art skin face portrait + Speaker name + Body text + close button
                    ui.horizontal_top(|ui| {
                        let (portrait_rect, _) =
                            ui.allocate_exact_size(Vec2::splat(48.0), Sense::hover());
                        draw_skin_face_portrait(
                            ui.painter(),
                            portrait_rect,
                            &view.portrait_skin,
                            &view.speaker,
                        );
                        ui.add_space(6.0);

                        ui.vertical(|ui| {
                            ui.horizontal(|ui| {
                                let speaker_title = if view.speaker.trim().is_empty() {
                                    "Narrator"
                                } else {
                                    view.speaker.as_str()
                                };
                                ui.label(
                                    RichText::new(speaker_title)
                                        .strong()
                                        .size(14.0)
                                        .color(theme::ACCENT_GREEN_BRIGHT),
                                );
                                if !view.portrait_skin.is_empty() {
                                    ui.label(
                                        RichText::new(format!("({})", view.portrait_skin))
                                            .small()
                                            .color(theme::TEXT_MUTED),
                                    );
                                }
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if ui
                                            .small_button("x")
                                            .on_hover_text("Dismiss dialogue")
                                            .clicked()
                                        {
                                            dismissed = true;
                                        }
                                    },
                                );
                            });
                            ui.add_space(3.0);
                            ui.label(
                                RichText::new(&view.text)
                                    .size(13.0)
                                    .color(theme::TEXT_PRIMARY),
                            );
                        });
                    });

                    ui.add_space(10.0);

                    // Numbered choices (keys 1..N or click)
                    if view.choices.is_empty() {
                        let btn = egui::Button::new(
                            RichText::new("[1] Continue").color(Color32::WHITE).size(12.5),
                        )
                        .fill(theme::ACCENT_GREEN_SOLID_BG)
                        .stroke(Stroke::new(1.0, theme::ACCENT_GREEN))
                        .min_size(Vec2::new(ui.available_width(), 26.0));
                        if ui.add(btn).clicked() {
                            chosen_idx = Some(0);
                        }
                    } else {
                        for (idx, choice_text) in view.choices.iter().enumerate() {
                            let label = format!("[{}]  {}", idx + 1, choice_text);
                            let btn = egui::Button::new(
                                RichText::new(label)
                                    .size(12.5)
                                    .color(theme::TEXT_PRIMARY),
                            )
                            .fill(theme::BG_SURFACE)
                            .stroke(Stroke::new(1.0, theme::BORDER_STRONG))
                            .corner_radius(CornerRadius::same(5))
                            .min_size(Vec2::new(ui.available_width(), 26.0));
                            if ui.add(btn).clicked() {
                                chosen_idx = Some(idx);
                            }
                            ui.add_space(2.0);
                        }
                        ui.small(
                            RichText::new(format!(
                                "Press 1-{} or click a response",
                                view.choices.len().min(9)
                            ))
                            .color(theme::TEXT_MUTED),
                        );
                    }
                });
        });

    if let Some(idx) = chosen_idx {
        state.choose_logic_dialogue(idx);
    } else if dismissed {
        state.active_logic_dialogue = None;
    }
}

fn draw_legacy_dialogue_overlay(
    state: &mut StudioState,
    ui: &egui::Ui,
    rect: Rect,
    node: &studio_timeline::DialogueNode,
    in_play: bool,
) {
    let box_w = (rect.width() - 48.0).clamp(260.0, 580.0);
    let bottom_margin = if in_play { 124.0 } else { 20.0 };
    let box_pos = Pos2::new(
        rect.center().x - box_w * 0.5,
        (rect.bottom() - 175.0 - bottom_margin).max(rect.top() + 48.0),
    );
    Area::new(Id::unique("narrative_dialogue_overlay"))
        .order(Order::Foreground)
        .fixed_pos(box_pos)
        .show(ui.ctx(), |ui| {
            egui::Frame::window(ui.style())
                .fill(Color32::from_rgba_unmultiplied(18, 21, 26, 242))
                .stroke(Stroke::new(1.5, theme::ACCENT_GREEN))
                .corner_radius(theme::CORNER_RADIUS_U8)
                .show(ui, |ui| {
                    ui.set_width(box_w);
                    ui.colored_label(theme::ACCENT_GREEN_BRIGHT, &node.speaker);
                    ui.add_space(4.0);
                    ui.label(&node.text);
                    ui.add_space(8.0);
                    for (idx, choice) in node.choices.iter().enumerate() {
                        if ui
                            .button(format!("[{}] {}", idx + 1, choice.text))
                            .clicked()
                        {
                            if let Some(act) = &choice.action {
                                state.apply_dialogue_action(act);
                            }
                            state.active_dialogue_node = choice.next_node;
                        }
                    }
                });
        });
}

/// Paints a crisp 8x8 Minecraft-style character face portrait matching `skin_name`
/// (with deterministic palette fallback so every NPC has an expressive face badge).
fn draw_skin_face_portrait(painter: &egui::Painter, rect: Rect, skin: &str, speaker: &str) {
    let s = skin.trim().to_ascii_lowercase();
    let (skin_col, hair_col, eye_col, accent_col) = match s.as_str() {
        "kai" | "guardian" => (
            Color32::from_rgb(232, 192, 148),
            Color32::from_rgb(218, 178, 92), // golden blond hair (matches Kai skin in courtyard)
            Color32::from_rgb(48, 86, 128),
            Color32::from_rgb(174, 58, 62),
        ),
        "steve" => (
            Color32::from_rgb(198, 150, 114),
            Color32::from_rgb(62, 42, 26),
            Color32::from_rgb(64, 58, 134),
            Color32::from_rgb(38, 154, 174),
        ),
        "alex" => (
            Color32::from_rgb(236, 192, 156),
            Color32::from_rgb(196, 104, 42),
            Color32::from_rgb(76, 134, 54),
            Color32::from_rgb(92, 144, 62),
        ),
        _ => (
            Color32::from_rgb(212, 170, 132),
            Color32::from_rgb(72, 62, 54),
            Color32::from_rgb(56, 112, 164),
            theme::ACCENT_GREEN,
        ),
    };

    // Frame backdrop
    painter.rect_filled(rect, CornerRadius::same(6), Color32::from_rgb(28, 32, 40));

    let inner = rect.shrink(4.0);
    let px = inner.width() / 8.0;
    let py = inner.height() / 8.0;
    let cell = |x: i32, y: i32, w: i32, h: i32| {
        Rect::from_min_size(
            Pos2::new(inner.left() + x as f32 * px, inner.top() + y as f32 * py),
            Vec2::new(w as f32 * px, h as f32 * py),
        )
    };

    // Base face (8x8)
    painter.rect_filled(cell(0, 0, 8, 8), CornerRadius::ZERO, skin_col);
    // Hair crown + sideburns
    painter.rect_filled(cell(0, 0, 8, 2), CornerRadius::ZERO, hair_col);
    painter.rect_filled(cell(0, 2, 1, 2), CornerRadius::ZERO, hair_col);
    painter.rect_filled(cell(7, 2, 1, 2), CornerRadius::ZERO, hair_col);
    // Eyes (white sclera + colored iris)
    painter.rect_filled(cell(1, 4, 2, 1), CornerRadius::ZERO, Color32::WHITE);
    painter.rect_filled(cell(2, 4, 1, 1), CornerRadius::ZERO, eye_col);
    painter.rect_filled(cell(5, 4, 2, 1), CornerRadius::ZERO, Color32::WHITE);
    painter.rect_filled(cell(5, 4, 1, 1), CornerRadius::ZERO, eye_col);
    // Nose / mouth subtle detail
    painter.rect_filled(
        cell(3, 5, 2, 1),
        CornerRadius::ZERO,
        Color32::from_rgba_unmultiplied(120, 74, 52, 110),
    );
    painter.rect_filled(
        cell(3, 6, 2, 1),
        CornerRadius::ZERO,
        Color32::from_rgba_unmultiplied(100, 56, 42, 175),
    );

    // Subtle colored border tying to character role
    painter.rect_stroke(
        rect,
        CornerRadius::same(6),
        Stroke::new(1.5, accent_col),
        egui::StrokeKind::Inside,
    );

    // If speaker has no skin name and non-empty title, overlay crisp corner badge
    if s.is_empty() && !speaker.is_empty() {
        let initial: String = speaker.chars().take(1).collect::<String>().to_uppercase();
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            initial,
            FontId::proportional(18.0),
            Color32::WHITE,
        );
    }
}

fn handle_camera_navigation(state: &mut StudioState, ui: &egui::Ui, response: &egui::Response) {
    if state.first_person_camera {
        if response.dragged_by(egui::PointerButton::Primary)
            || response.dragged_by(egui::PointerButton::Secondary)
        {
            let d = response.drag_delta();
            state.editor_camera.first_person_look(d.x, d.y);
        }
        if response.hovered() {
            let scroll = ui.input(|i| i.smooth_scroll_delta.y);
            if scroll.abs() > 1.0 {
                if state.workspace == Workspace::Build || state.workspace == Workspace::Playtest {
                    state.cycle_hotbar_slot(if scroll > 0.0 { -1 } else { 1 });
                } else {
                    state.editor_camera.zoom(scroll * 0.012);
                }
            }
        }
        return;
    }

    if response.dragged_by(egui::PointerButton::Primary)
        || response.dragged_by(egui::PointerButton::Middle)
    {
        let delta = response.drag_delta();
        if ui.input(|i| i.modifiers.shift) {
            state.editor_camera.pan(delta.x, delta.y);
        } else {
            state.editor_camera.orbit(delta.x, delta.y);
        }
    } else if response.dragged_by(egui::PointerButton::Secondary) {
        let delta = response.drag_delta();
        state.editor_camera.pan(delta.x, delta.y);
    }

    if response.hovered() {
        let (scroll, alt_or_ctrl) =
            ui.input(|i| (i.smooth_scroll_delta.y, i.modifiers.alt || i.modifiers.ctrl));
        if scroll.abs() > 0.01 {
            // In Build/Playtest: Alt+Wheel (or Ctrl+Wheel) cycles hotbar; normal Wheel zooms orbit camera.
            if alt_or_ctrl
                && (state.workspace == Workspace::Build || state.workspace == Workspace::Playtest)
            {
                if scroll.abs() > 1.0 {
                    state.cycle_hotbar_slot(if scroll > 0.0 { -1 } else { 1 });
                }
            } else {
                state.editor_camera.zoom(scroll * 0.012);
            }
        }
    }
}
