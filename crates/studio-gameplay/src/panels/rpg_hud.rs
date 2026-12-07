//! Authentic **Minecraft Pixel-Art GUI** RPG HUD painters and interactive overlays:
//! - Crisp `CornerRadius::ZERO` everywhere, 2px dark outlines, 3D pixel bevels, corner rivets,
//!   recessed Minecraft inventory slots, notched Bossbar/XP stat bars, Advancement-style toasts,
//!   classic dark-purple `#100010` / `#5000FF` tooltips, and 2px hard drop-shadow monospace text.

use crate::rpg::items::{Inventory, ItemDef, ItemUse, ShopDef};
use crate::rpg::quests::HudQuestLine;
use crate::rpg::session::RpgProject;
use crate::rpg::stats::{StatBlock, StatHud};
use egui::{Align2, Color32, CornerRadius, FontId, Painter, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};

// ── Minecraft Pixel-Art Palette ───────────────────────────────────────────────
const OUTLINE_DARK: Color32 = Color32::from_rgb(16, 12, 10);
const TEXT_SHADOW: Color32 = Color32::from_rgb(22, 16, 12);
const GOLD_BRIGHT: Color32 = Color32::from_rgb(252, 212, 68);
const GOLD_DIM: Color32 = Color32::from_rgb(194, 148, 38);
const EMERALD_BRIGHT: Color32 = Color32::from_rgb(86, 224, 104);
const AQUA_BRIGHT: Color32 = Color32::from_rgb(96, 232, 238);
const PARCHMENT_CREAM: Color32 = Color32::from_rgb(242, 234, 212);
const MUTED_STONE: Color32 = Color32::from_rgb(174, 178, 186);
const WOOD_BASE: Color32 = Color32::from_rgb(76, 52, 32);
const WOOD_HI: Color32 = Color32::from_rgb(142, 102, 64);
const WOOD_LO: Color32 = Color32::from_rgb(42, 26, 16);
const STONE_BASE: Color32 = Color32::from_rgb(44, 44, 50);
const STONE_HI: Color32 = Color32::from_rgb(98, 98, 108);
const STONE_LO: Color32 = Color32::from_rgb(22, 22, 26);
const SLOT_BG: Color32 = Color32::from_rgb(56, 52, 50);
const SLOT_SHADOW: Color32 = Color32::from_rgb(26, 22, 20);
const SLOT_HIGHLIGHT: Color32 = Color32::from_rgb(154, 148, 140);

// ── 1. Stat Bars & Counters HUD (Top-Left) ───────────────────────────────────

/// Paints notched Minecraft pixel-art stat bars (`StatHud::Bar`) and crisp pixel counters
/// (`StatHud::Counter`) anchored at the top-left of `rect`, plus active status-effect badges.
pub fn draw_stat_bars_hud(
    painter: &Painter,
    rect: Rect,
    project: &RpgProject,
    stats: &StatBlock,
) {
    let painter = painter.with_clip_rect(rect);
    let bars: Vec<_> = project
        .stats
        .iter()
        .filter(|s| s.hud == StatHud::Bar)
        .collect();
    let counters: Vec<_> = project
        .stats
        .iter()
        .filter(|s| s.hud == StatHud::Counter)
        .collect();

    if bars.is_empty() && counters.is_empty() && stats.effects.is_empty() {
        return;
    }

    let scale: f32 = if rect.width() < 960.0 { 0.82 } else { 1.0 };
    let margin = (14.0 * scale).floor();
    let panel_w = (248.0 * scale).min((rect.width() - margin * 2.0).max((160.0 * scale).floor()));
    let bar_row_h = (28.0 * scale).round();
    let counter_h = if counters.is_empty() {
        0.0
    } else {
        (30.0 * scale).round()
    };
    let fx_h = if stats.effects.is_empty() {
        0.0
    } else {
        (26.0 * scale).round()
    };
    let pad = (10.0 * scale).round();
    let sec_gap = (4.0 * scale).round();
    let panel_h = pad * 2.0
        + bars.len() as f32 * bar_row_h
        + if !bars.is_empty() && !counters.is_empty() {
            sec_gap
        } else {
            0.0
        }
        + counter_h
        + if !stats.effects.is_empty() {
            sec_gap + fx_h
        } else {
            0.0
        };

    let panel_rect = Rect::from_min_size(
        Pos2::new((rect.left() + margin).floor(), (rect.top() + margin).floor()),
        Vec2::new(panel_w.floor(), panel_h.floor()),
    );
    draw_mc_stone_panel(&painter, panel_rect);

    let mut cursor_y = panel_rect.top() + pad;
    let inner_x = panel_rect.left() + pad;
    let inner_w = panel_rect.width() - pad * 2.0;
    let track_h = (11.0 * scale).round().max(8.0);
    let track_y_off = (13.0 * scale).floor();
    let strip_h = if scale < 1.0 { 1.0 } else { 2.0 };
    let notch_w = if scale < 1.0 { 1.0 } else { 2.0 };

    // Notched pixel stat bars
    for def in &bars {
        let cur = stats.get(&def.id);
        let eff_max = stats.effective_max(&project.stats, &def.id).max(def.min + 1e-6);
        let frac = ((cur - def.min) / (eff_max - def.min)).clamp(0.0, 1.0) as f32;
        let fill_col = Color32::from_rgb(def.color_rgb[0], def.color_rgb[1], def.color_rgb[2]);
        let label = if def.display_name.is_empty() {
            def.id.as_str()
        } else {
            def.display_name.as_str()
        };

        // Tiny pixel stat glyph + label + numeric ratio
        paint_pixel_stat_glyph(
            &painter,
            Pos2::new(inner_x + 6.0 * scale, cursor_y + 6.0 * scale),
            &def.id,
            fill_col,
            scale,
        );
        draw_pixel_shadow_text(
            &painter,
            Pos2::new(inner_x + 16.0 * scale, cursor_y + 6.0 * scale),
            Align2::LEFT_CENTER,
            label,
            FontId::monospace(10.5 * scale),
            PARCHMENT_CREAM,
        );
        draw_pixel_shadow_text(
            &painter,
            Pos2::new(inner_x + inner_w, cursor_y + 6.0 * scale),
            Align2::RIGHT_CENTER,
            &format!("{:.0}/{:.0}", cur.round(), eff_max.round()),
            FontId::monospace(10.5 * scale),
            Color32::WHITE,
        );

        let track = Rect::from_min_size(
            Pos2::new(inner_x, (cursor_y + track_y_off).floor()),
            Vec2::new(inner_w, track_h),
        );
        draw_mc_slot(&painter, track, Color32::from_rgb(20, 18, 20));
        let bar_inner = track.shrink(2.0);
        let fill_w = (bar_inner.width() * frac).floor();
        if fill_w >= 1.0 {
            let fill_rect =
                Rect::from_min_size(bar_inner.min, Vec2::new(fill_w, bar_inner.height()));
            painter.rect_filled(fill_rect, CornerRadius::ZERO, fill_col);
            // Crisp bright specular pixel highlight along top edge of bar
            let hi = brighten(fill_col, 48);
            painter.rect_filled(
                Rect::from_min_size(bar_inner.min, Vec2::new(fill_w, strip_h)),
                CornerRadius::ZERO,
                hi,
            );
            // Dark bottom shading strip
            let lo = darken(fill_col, 45);
            painter.rect_filled(
                Rect::from_min_size(
                    Pos2::new(bar_inner.left(), bar_inner.bottom() - strip_h),
                    Vec2::new(fill_w, strip_h),
                ),
                CornerRadius::ZERO,
                lo,
            );
        }

        // 10 classic Minecraft Bossbar/XP notch ticks
        for n in 1..10 {
            let nx = (bar_inner.left() + bar_inner.width() * (n as f32 / 10.0)).floor();
            painter.rect_filled(
                Rect::from_min_size(
                    Pos2::new(nx, bar_inner.top()),
                    Vec2::new(notch_w, bar_inner.height()),
                ),
                CornerRadius::ZERO,
                Color32::from_rgba_unmultiplied(14, 12, 16, 175),
            );
        }

        cursor_y += bar_row_h;
    }

    // Crisp pixel counters (Gold / Level / XP)
    if !counters.is_empty() {
        if !bars.is_empty() {
            cursor_y += sec_gap;
        }
        let gap = (4.0 * scale).round().max(2.0);
        let col_w = ((inner_w - gap * (counters.len().saturating_sub(1) as f32))
            / counters.len() as f32)
            .floor()
            .max((54.0 * scale).floor());
        let badge_h = (26.0 * scale).round();
        for (i, def) in counters.iter().enumerate() {
            let cx = (inner_x + i as f32 * (col_w + gap)).floor();
            let badge_rect = Rect::from_min_size(
                Pos2::new(cx, cursor_y.floor()),
                Vec2::new(col_w, badge_h),
            );
            draw_mc_slot(&painter, badge_rect, Color32::from_rgb(30, 28, 34));
            let accent = Color32::from_rgb(def.color_rgb[0], def.color_rgb[1], def.color_rgb[2]);
            let val = stats.get(&def.id).round() as i64;
            let short = if def.display_name.is_empty() {
                def.id.as_str()
            } else {
                def.display_name.as_str()
            };
            paint_pixel_stat_glyph(
                &painter,
                Pos2::new(badge_rect.left() + 9.0 * scale, badge_rect.center().y),
                &def.id,
                accent,
                scale,
            );
            draw_pixel_shadow_text(
                &painter,
                Pos2::new(
                    badge_rect.left() + 18.0 * scale,
                    badge_rect.top() + (8.0 * scale).round(),
                ),
                Align2::LEFT_CENTER,
                short,
                FontId::monospace(8.5 * scale),
                MUTED_STONE,
            );
            draw_pixel_shadow_text(
                &painter,
                Pos2::new(
                    badge_rect.left() + 18.0 * scale,
                    badge_rect.bottom() - (8.0 * scale).round(),
                ),
                Align2::LEFT_CENTER,
                &format!("{val}"),
                FontId::monospace(11.0 * scale),
                accent,
            );
        }
        cursor_y += counter_h;
    }

    // Active status-effect pixel pills
    if !stats.effects.is_empty() {
        cursor_y += sec_gap;
        let mut fx_x = inner_x;
        let fx_pill_h = (20.0 * scale).round();
        for fx in &stats.effects {
            let label = format!(
                "{} {:.0}s",
                if fx.display_name.is_empty() {
                    fx.id.as_str()
                } else {
                    fx.display_name.as_str()
                },
                fx.remaining_s.ceil()
            );
            let w = (label.len() as f32 * 6.5 * scale + 12.0 * scale)
                .clamp(52.0 * scale, inner_w);
            if fx_x + w > panel_rect.right() - pad + 1.0 {
                break;
            }
            let r = Rect::from_min_size(
                Pos2::new(fx_x.floor(), cursor_y.floor()),
                Vec2::new(w, fx_pill_h),
            );
            draw_mc_slot(&painter, r, Color32::from_rgb(42, 34, 58));
            painter.rect_stroke(
                r,
                CornerRadius::ZERO,
                Stroke::new(1.0, AQUA_BRIGHT),
                StrokeKind::Inside,
            );
            draw_pixel_shadow_text(
                &painter,
                r.center(),
                Align2::CENTER_CENTER,
                &label,
                FontId::monospace(9.5 * scale),
                Color32::WHITE,
            );
            fx_x += w + sec_gap;
        }
    }
}

// ── 2. Quest Tracker HUD (Top-Right) ─────────────────────────────────────────

/// Paints a Minecraft Oak/Stone quest scroll panel top-right with crisp pixel checkboxes
/// and `current/target` objective progress counters.
pub fn draw_quest_tracker_hud(painter: &Painter, rect: Rect, lines: &[HudQuestLine]) {
    if lines.is_empty() {
        return;
    }
    let painter = painter.with_clip_rect(rect);
    let scale: f32 = if rect.width() < 960.0 { 0.82 } else { 1.0 };
    let margin = (14.0 * scale).floor();
    let panel_w = (272.0 * scale).min((rect.width() - margin * 2.0).max((180.0 * scale).floor()));

    // Calculate total height grouped by quest_id
    let mut header_count = 0usize;
    let mut prev_qid: Option<&str> = None;
    for line in lines {
        if prev_qid != Some(line.quest_id.as_str()) {
            header_count += 1;
            prev_qid = Some(line.quest_id.as_str());
        }
    }
    let title_bar_h = (24.0 * scale).round();
    let quest_hdr_h = (22.0 * scale).round();
    let obj_row_h = (20.0 * scale).round();
    let pad = (10.0 * scale).round();
    let panel_h = (pad * 2.0
        + title_bar_h
        + header_count as f32 * quest_hdr_h
        + lines.len() as f32 * obj_row_h)
        .min(rect.height() - margin * 2.0);

    let panel_rect = Rect::from_min_size(
        Pos2::new(
            (rect.right() - panel_w - margin).floor(),
            (rect.top() + margin).floor(),
        ),
        Vec2::new(panel_w.floor(), panel_h.floor()),
    );
    draw_mc_wood_panel(&painter, panel_rect, true);

    // Header banner inside scroll panel
    let hdr_y = (panel_rect.top() + 16.0 * scale).floor();
    paint_pixel_scroll_icon(
        &painter,
        Pos2::new(panel_rect.left() + 18.0 * scale, hdr_y),
        scale,
    );
    draw_pixel_shadow_text(
        &painter,
        Pos2::new(panel_rect.left() + 30.0 * scale, hdr_y),
        Align2::LEFT_CENTER,
        "ACTIVE QUESTS",
        FontId::monospace(11.5 * scale),
        GOLD_BRIGHT,
    );

    // Pixel divider line
    let div_pad = (8.0 * scale).floor();
    painter.rect_filled(
        Rect::from_min_size(
            Pos2::new(
                panel_rect.left() + div_pad,
                panel_rect.top() + (27.0 * scale).floor(),
            ),
            Vec2::new(
                panel_rect.width() - div_pad * 2.0,
                (2.0 * scale).round().max(1.0),
            ),
        ),
        CornerRadius::ZERO,
        GOLD_DIM,
    );

    let mut y = panel_rect.top() + (34.0 * scale).floor();
    let mut last_qid: Option<&str> = None;
    let cb_size = (10.0 * scale).round().max(8.0);
    let side_pad = (12.0 * scale).floor();
    let bottom_guard = (6.0 * scale).floor();

    for line in lines {
        if y + obj_row_h > panel_rect.bottom() - bottom_guard {
            break;
        }
        if last_qid != Some(line.quest_id.as_str()) {
            last_qid = Some(line.quest_id.as_str());
            draw_pixel_shadow_text(
                &painter,
                Pos2::new(panel_rect.left() + side_pad, (y + 8.0 * scale).floor()),
                Align2::LEFT_CENTER,
                &line.quest_title,
                FontId::monospace(11.5 * scale),
                Color32::from_rgb(255, 240, 176),
            );
            y += quest_hdr_h;
        }

        if y + obj_row_h > panel_rect.bottom() - bottom_guard {
            break;
        }

        // Crisp pixel checkbox
        let cb = Rect::from_min_size(
            Pos2::new(
                (panel_rect.left() + 14.0 * scale).floor(),
                (y + 3.0 * scale).floor(),
            ),
            Vec2::splat(cb_size),
        );
        draw_mc_slot(&painter, cb, Color32::from_rgb(34, 24, 18));
        if line.completed {
            painter.rect_filled(cb.shrink(2.0), CornerRadius::ZERO, EMERALD_BRIGHT);
        } else {
            let dot_inset = if scale < 1.0 { 2.0 } else { 3.0 };
            painter.rect_filled(cb.shrink(dot_inset), CornerRadius::ZERO, GOLD_BRIGHT);
        }

        // Objective text
        let label = if line.optional {
            format!("{} (Opt)", line.objective_text)
        } else {
            line.objective_text.clone()
        };
        let text_col = if line.completed {
            EMERALD_BRIGHT
        } else if line.optional {
            MUTED_STONE
        } else {
            PARCHMENT_CREAM
        };
        draw_pixel_shadow_text(
            &painter,
            Pos2::new(cb.right() + (6.0 * scale).round(), cb.center().y),
            Align2::LEFT_CENTER,
            &truncate_chars(&label, 24),
            FontId::monospace(10.0 * scale),
            text_col,
        );

        // Progress counter on right
        let count_str = format!("{}/{}", line.current, line.target);
        draw_pixel_shadow_text(
            &painter,
            Pos2::new(panel_rect.right() - side_pad, cb.center().y),
            Align2::RIGHT_CENTER,
            &count_str,
            FontId::monospace(10.0 * scale),
            if line.completed {
                EMERALD_BRIGHT
            } else {
                GOLD_BRIGHT
            },
        );

        y += obj_row_h;
    }
}

// ── 3. Minecraft Advancement-Style Toast Notifications (Top-Center) ──────────

/// Paints stacked Minecraft Advancement-style dark stone pixel toasts top-center.
/// Each tuple is `(message, remaining_seconds)`.
pub fn draw_toasts(painter: &Painter, rect: Rect, toasts: &[(String, f32)]) {
    if toasts.is_empty() {
        return;
    }
    let painter = painter.with_clip_rect(rect);
    let compact_viewport = rect.width() < 960.0;
    let toast_w = if compact_viewport {
        272.0f32.min((rect.width() - 32.0).max(180.0))
    } else {
        340.0f32.min((rect.width() - 32.0).max(200.0))
    };
    let toast_h = 46.0;
    let gap = 8.0;
    // On docked viewports (<960px wide), stack toasts cleanly under the top-right Quest Tracker
    // so they never overlap the Stat Bars or Active Quests panel!
    let (toast_x, mut y) = if compact_viewport {
        (
            (rect.right() - toast_w - 14.0).floor(),
            (rect.top() + 146.0).floor(),
        )
    } else {
        (
            (rect.center().x - toast_w * 0.5).floor(),
            (rect.top() + 14.0).floor(),
        )
    };

    for (msg, remaining_s) in toasts.iter().take(4) {
        if *remaining_s <= 0.0 {
            continue;
        }
        let alpha_scale = (*remaining_s / 0.35).clamp(0.25, 1.0);
        let alpha = (alpha_scale * 255.0) as u8;
        let toast_rect = Rect::from_min_size(
            Pos2::new(toast_x, y),
            Vec2::new(toast_w.floor(), toast_h),
        );

        let accent = if msg.starts_with("Level Up") || msg.starts_with("Quest Complete") {
            GOLD_BRIGHT
        } else if msg.starts_with("Quest Started") {
            AQUA_BRIGHT
        } else {
            EMERALD_BRIGHT
        };
        draw_mc_advancement_toast(&painter, toast_rect, with_alpha(accent, alpha), alpha);

        // Recessed pixel trophy/star icon slot on left
        let icon_slot = Rect::from_min_size(
            Pos2::new(toast_rect.left() + 8.0, toast_rect.center().y - 15.0),
            Vec2::splat(30.0),
        );
        draw_mc_slot(&painter, icon_slot, Color32::from_rgba_unmultiplied(36, 40, 50, alpha));
        paint_pixel_star(&painter, icon_slot.center(), 2.0, with_alpha(accent, alpha));

        let (kicker, body) = if let Some((head, tail)) = msg.split_once(':') {
            (head.trim(), tail.trim())
        } else if msg.starts_with("Level Up") {
            ("ADVANCEMENT!", msg.as_str())
        } else {
            ("RPG NOTICE", msg.as_str())
        };

        draw_pixel_shadow_text(
            &painter,
            Pos2::new(icon_slot.right() + 10.0, toast_rect.top() + 14.0),
            Align2::LEFT_CENTER,
            &truncate_chars(kicker, 30),
            FontId::monospace(10.5),
            with_alpha(accent, alpha),
        );
        draw_pixel_shadow_text(
            &painter,
            Pos2::new(icon_slot.right() + 10.0, toast_rect.bottom() - 14.0),
            Align2::LEFT_CENTER,
            &truncate_chars(body, 34),
            FontId::monospace(11.5),
            with_alpha(Color32::WHITE, alpha),
        );

        y += toast_h + gap;
    }
}

// ── 4. Minecraft Recessed Inventory Grid Overlay ─────────────────────────────

/// Renders an interactive classic recessed Minecraft inventory grid with procedural pixel item
/// icons, stack counts, dark-purple Minecraft tooltips, and click-to-Use returning `Some(item_id)`.
pub fn draw_inventory_overlay(
    ui: &mut Ui,
    rect: Rect,
    project: &RpgProject,
    inventory: &Inventory,
) -> Option<String> {
    let painter = ui.painter().with_clip_rect(rect);

    // Subtle dark backdrop over viewport
    painter.rect_filled(
        rect,
        CornerRadius::ZERO,
        Color32::from_rgba_unmultiplied(10, 10, 14, 136),
    );

    let cols = 9usize;
    let total_slots = inventory.capacity.max(9);
    let rows = total_slots.div_ceil(cols).clamp(1, 6);
    let slot_sz = 42.0;
    let gap = 4.0;
    let pad = 14.0;
    let header_h = 30.0;
    let footer_h = 22.0;

    let grid_w = cols as f32 * slot_sz + (cols - 1) as f32 * gap;
    let grid_h = rows as f32 * slot_sz + (rows - 1) as f32 * gap;
    let panel_w = (grid_w + pad * 2.0).min(rect.width() - 24.0);
    let panel_h = (header_h + grid_h + footer_h + pad * 2.0).min(rect.height() - 24.0);

    let panel_rect = Rect::from_center_size(
        Pos2::new(rect.center().x.floor(), rect.center().y.floor()),
        Vec2::new(panel_w.floor(), panel_h.floor()),
    );
    draw_mc_stone_panel(&painter, panel_rect);

    draw_pixel_shadow_text(
        &painter,
        Pos2::new(panel_rect.left() + pad, panel_rect.top() + 18.0),
        Align2::LEFT_CENTER,
        "INVENTORY",
        FontId::monospace(14.0),
        GOLD_BRIGHT,
    );
    draw_pixel_shadow_text(
        &painter,
        Pos2::new(panel_rect.right() - pad, panel_rect.top() + 18.0),
        Align2::RIGHT_CENTER,
        &format!("{}/{} SLOTS", inventory.slots.len(), inventory.capacity),
        FontId::monospace(10.5),
        MUTED_STONE,
    );

    let grid_origin = Pos2::new(
        (panel_rect.center().x - grid_w * 0.5).floor(),
        (panel_rect.top() + pad + header_h).floor(),
    );

    let mut used_item: Option<String> = None;
    let mut hovered_tooltip: Option<(Pos2, Vec<(String, Color32)>)> = None;

    for slot_idx in 0..total_slots.min(cols * rows) {
        let col = slot_idx % cols;
        let row = slot_idx / cols;
        let slot_rect = Rect::from_min_size(
            Pos2::new(
                grid_origin.x + col as f32 * (slot_sz + gap),
                grid_origin.y + row as f32 * (slot_sz + gap),
            ),
            Vec2::splat(slot_sz),
        );

        let resp = ui.interact(
            slot_rect,
            ui.scope_id().with(("rpg_inv_slot", slot_idx)),
            Sense::click(),
        );

        draw_mc_slot(&painter, slot_rect, SLOT_BG);

        if let Some(stack) = inventory.slots.get(slot_idx) {
            let def = project.item(&stack.item);
            let icon_mc = def.map(|d| d.icon_mc_item.as_str()).unwrap_or("");
            paint_pixel_item_icon(&painter, slot_rect.center(), icon_mc, &stack.item);

            // Stack count bottom-right with hard 2px shadow
            if stack.count > 1 {
                draw_pixel_shadow_text(
                    &painter,
                    Pos2::new(slot_rect.right() - 4.0, slot_rect.bottom() - 4.0),
                    Align2::RIGHT_BOTTOM,
                    &stack.count.to_string(),
                    FontId::monospace(11.0),
                    Color32::WHITE,
                );
            }

            if resp.hovered() {
                painter.rect_filled(
                    slot_rect.shrink(2.0),
                    CornerRadius::ZERO,
                    Color32::from_rgba_unmultiplied(255, 255, 255, 76),
                );
                let tooltip_lines = build_item_tooltip(stack.item.as_str(), stack.count, def);
                let anchor = resp
                    .hover_pos()
                    .unwrap_or(Pos2::new(slot_rect.right() + 6.0, slot_rect.top()));
                hovered_tooltip = Some((anchor + Vec2::new(12.0, 6.0), tooltip_lines));
            }

            if resp.clicked() {
                used_item = Some(stack.item.clone());
            }
        } else if resp.hovered() {
            painter.rect_filled(
                slot_rect.shrink(2.0),
                CornerRadius::ZERO,
                Color32::from_rgba_unmultiplied(255, 255, 255, 36),
            );
        }
    }

    draw_pixel_shadow_text(
        &painter,
        Pos2::new(panel_rect.center().x, panel_rect.bottom() - 12.0),
        Align2::CENTER_CENTER,
        "Click an item slot to Use  |  Hover for details",
        FontId::monospace(10.0),
        MUTED_STONE,
    );

    if let Some((anchor, lines)) = hovered_tooltip {
        draw_mc_tooltip(&painter, anchor, rect, &lines);
    }

    used_item
}

// ── 5. Minecraft Villager-Trading Pixel-Art Shop Overlay ─────────────────────

/// Renders a Minecraft villager-trading-inspired pixel-art shop overlay with Buy buttons,
/// owned counts, remaining stock badges, and live currency balance.
/// Returns `Some(offer_idx)` when the player clicks an affordable in-stock Buy button.
pub fn draw_shop_overlay(
    ui: &mut Ui,
    rect: Rect,
    shop: &ShopDef,
    project: &RpgProject,
    inventory: &Inventory,
    stats: &StatBlock,
) -> Option<usize> {
    let painter = ui.painter().with_clip_rect(rect);

    painter.rect_filled(
        rect,
        CornerRadius::ZERO,
        Color32::from_rgba_unmultiplied(10, 10, 14, 142),
    );

    let panel_w = 468.0f32.min((rect.width() - 28.0).max(280.0));
    let row_h = 52.0;
    let max_rows = shop.offers.len().clamp(1, 6);
    let header_h = 42.0;
    let footer_h = 24.0;
    let pad = 14.0;
    let panel_h = (header_h + max_rows as f32 * (row_h + 6.0) + footer_h + pad * 2.0)
        .min(rect.height() - 24.0);

    let panel_rect = Rect::from_center_size(
        Pos2::new(rect.center().x.floor(), rect.center().y.floor()),
        Vec2::new(panel_w.floor(), panel_h.floor()),
    );
    draw_mc_wood_panel(&painter, panel_rect, true);

    let currency_balance = stats.get(&shop.currency_stat).max(0.0).floor() as u32;
    let currency_name = project
        .stat(&shop.currency_stat)
        .map(|s| s.display_name.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or(shop.currency_stat.as_str());

    let shop_title = if shop.display_name.is_empty() {
        shop.id.as_str()
    } else {
        shop.display_name.as_str()
    };

    // Header: Merchant name + Gold balance plaque
    draw_pixel_shadow_text(
        &painter,
        Pos2::new(panel_rect.left() + pad, panel_rect.top() + 24.0),
        Align2::LEFT_CENTER,
        &truncate_chars(shop_title, 26),
        FontId::monospace(14.5),
        GOLD_BRIGHT,
    );

    let bal_rect = Rect::from_min_size(
        Pos2::new(panel_rect.right() - pad - 124.0, panel_rect.top() + 11.0),
        Vec2::new(124.0, 26.0),
    );
    draw_mc_slot(&painter, bal_rect, Color32::from_rgb(38, 28, 20));
    paint_pixel_coin(
        &painter,
        Pos2::new(bal_rect.left() + 14.0, bal_rect.center().y),
        2.0,
    );
    draw_pixel_shadow_text(
        &painter,
        Pos2::new(bal_rect.right() - 8.0, bal_rect.center().y),
        Align2::RIGHT_CENTER,
        &format!("{currency_balance} {}", truncate_chars(currency_name, 6)),
        FontId::monospace(11.5),
        GOLD_BRIGHT,
    );

    painter.rect_filled(
        Rect::from_min_size(
            Pos2::new(panel_rect.left() + pad, panel_rect.top() + header_h + 2.0),
            Vec2::new(panel_rect.width() - pad * 2.0, 2.0),
        ),
        CornerRadius::ZERO,
        GOLD_DIM,
    );

    let mut bought_idx: Option<usize> = None;
    let mut y = (panel_rect.top() + header_h + 10.0).floor();

    if shop.offers.is_empty() {
        draw_pixel_shadow_text(
            &painter,
            panel_rect.center(),
            Align2::CENTER_CENTER,
            "No items currently for sale.",
            FontId::monospace(12.0),
            PARCHMENT_CREAM,
        );
    }

    for (offer_idx, offer) in shop.offers.iter().enumerate() {
        if y + row_h > panel_rect.bottom() - footer_h {
            break;
        }
        let row_rect = Rect::from_min_size(
            Pos2::new((panel_rect.left() + pad).floor(), y),
            Vec2::new((panel_rect.width() - pad * 2.0).floor(), row_h),
        );
        draw_mc_slot(&painter, row_rect, Color32::from_rgb(54, 40, 28));

        let item_def = project.item(&offer.item);
        let item_name = item_def
            .map(|d| d.display_name.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(offer.item.as_str());
        let icon_mc = item_def.map(|d| d.icon_mc_item.as_str()).unwrap_or("");

        // Recessed item slot
        let icon_slot = Rect::from_min_size(
            Pos2::new(row_rect.left() + 8.0, row_rect.center().y - 19.0),
            Vec2::splat(38.0),
        );
        draw_mc_slot(&painter, icon_slot, SLOT_BG);
        paint_pixel_item_icon(&painter, icon_slot.center(), icon_mc, &offer.item);

        let owned = inventory.count(&offer.item);
        let stock_text = match offer.stock {
            Some(0) => "SOLD OUT".to_string(),
            Some(n) => format!("Stock: {n}"),
            None => "Stock: Inf".to_string(),
        };

        draw_pixel_shadow_text(
            &painter,
            Pos2::new(icon_slot.right() + 10.0, row_rect.top() + 17.0),
            Align2::LEFT_CENTER,
            &truncate_chars(item_name, 22),
            FontId::monospace(12.0),
            PARCHMENT_CREAM,
        );
        draw_pixel_shadow_text(
            &painter,
            Pos2::new(icon_slot.right() + 10.0, row_rect.bottom() - 14.0),
            Align2::LEFT_CENTER,
            &format!("Owned: {owned}  |  {stock_text}"),
            FontId::monospace(9.5),
            MUTED_STONE,
        );

        let in_stock = offer.stock != Some(0);
        let can_afford = currency_balance >= offer.buy_price;
        let can_buy = in_stock && can_afford;

        // Pixel Buy Button
        let btn_w = 104.0;
        let btn_h = 34.0;
        let btn_rect = Rect::from_min_size(
            Pos2::new(row_rect.right() - btn_w - 8.0, row_rect.center().y - btn_h * 0.5),
            Vec2::new(btn_w, btn_h),
        );
        let resp = ui.interact(
            btn_rect,
            ui.scope_id().with(("rpg_shop_buy_btn", &shop.id, offer_idx)),
            Sense::click(),
        );
        let label = if !in_stock {
            "OUT".to_string()
        } else {
            format!("BUY {}G", offer.buy_price)
        };
        let palette = if can_buy {
            BevelPalette {
                base: Color32::from_rgb(56, 148, 64),
                hi: Color32::from_rgb(112, 212, 118),
                lo: Color32::from_rgb(30, 86, 36),
                text: Color32::WHITE,
            }
        } else {
            BevelPalette {
                base: Color32::from_rgb(76, 72, 72),
                hi: Color32::from_rgb(104, 100, 100),
                lo: Color32::from_rgb(44, 40, 40),
                text: Color32::from_rgb(168, 152, 152),
            }
        };
        draw_mc_bevel_button(
            &painter,
            btn_rect,
            &label,
            FontId::monospace(11.5),
            can_buy && resp.hovered(),
            palette,
        );
        if can_buy && resp.clicked() {
            bought_idx = Some(offer_idx);
        }

        y += row_h + 6.0;
    }

    draw_pixel_shadow_text(
        &painter,
        Pos2::new(panel_rect.center().x, panel_rect.bottom() - 12.0),
        Align2::CENTER_CENTER,
        "Minecraft Merchant Exchange  |  Click BUY to purchase",
        FontId::monospace(9.5),
        Color32::from_rgb(224, 206, 172),
    );

    bought_idx
}

// ── Minecraft Pixel-Art Primitive Helpers ────────────────────────────────────

fn draw_mc_wood_panel(painter: &Painter, rect: Rect, gold_trim: bool) {
    painter.rect_filled(rect.expand(2.0), CornerRadius::ZERO, OUTLINE_DARK);
    painter.rect_filled(rect, CornerRadius::ZERO, WOOD_BASE);
    let mut py = rect.top() + 16.0;
    while py < rect.bottom() - 6.0 {
        painter.rect_filled(
            Rect::from_min_size(
                Pos2::new(rect.left() + 4.0, py),
                Vec2::new(rect.width() - 8.0, 2.0),
            ),
            CornerRadius::ZERO,
            Color32::from_rgba_unmultiplied(40, 24, 14, 130),
        );
        py += 16.0;
    }
    let hi = if gold_trim {
        Color32::from_rgb(232, 186, 78)
    } else {
        WOOD_HI
    };
    draw_3d_bevel(painter, rect, hi, WOOD_LO, 3.0);
    let rivet = if gold_trim { GOLD_BRIGHT } else { WOOD_LO };
    for (rx, ry) in [
        (rect.left() + 5.0, rect.top() + 5.0),
        (rect.right() - 8.0, rect.top() + 5.0),
        (rect.left() + 5.0, rect.bottom() - 8.0),
        (rect.right() - 8.0, rect.bottom() - 8.0),
    ] {
        painter.rect_filled(
            Rect::from_min_size(Pos2::new(rx, ry), Vec2::splat(3.0)),
            CornerRadius::ZERO,
            rivet,
        );
    }
}

fn draw_mc_stone_panel(painter: &Painter, rect: Rect) {
    painter.rect_filled(rect.expand(2.0), CornerRadius::ZERO, OUTLINE_DARK);
    painter.rect_filled(rect, CornerRadius::ZERO, STONE_BASE);
    draw_3d_bevel(painter, rect, STONE_HI, STONE_LO, 3.0);
    for (rx, ry) in [
        (rect.left() + 5.0, rect.top() + 5.0),
        (rect.right() - 8.0, rect.top() + 5.0),
        (rect.left() + 5.0, rect.bottom() - 8.0),
        (rect.right() - 8.0, rect.bottom() - 8.0),
    ] {
        painter.rect_filled(
            Rect::from_min_size(Pos2::new(rx, ry), Vec2::splat(3.0)),
            CornerRadius::ZERO,
            Color32::from_rgb(76, 78, 88),
        );
    }
}

fn draw_mc_advancement_toast(painter: &Painter, rect: Rect, accent: Color32, alpha: u8) {
    painter.rect_filled(
        rect.expand(2.0),
        CornerRadius::ZERO,
        Color32::from_rgba_unmultiplied(14, 14, 16, alpha),
    );
    painter.rect_filled(
        rect,
        CornerRadius::ZERO,
        Color32::from_rgba_unmultiplied(38, 38, 42, alpha),
    );
    draw_3d_bevel(
        painter,
        rect,
        Color32::from_rgba_unmultiplied(88, 88, 96, alpha),
        Color32::from_rgba_unmultiplied(20, 20, 24, alpha),
        2.0,
    );
    painter.rect_stroke(
        rect.shrink(2.0),
        CornerRadius::ZERO,
        Stroke::new(2.0, accent),
        StrokeKind::Inside,
    );
}

fn draw_mc_slot(painter: &Painter, rect: Rect, fill: Color32) {
    painter.rect_filled(rect, CornerRadius::ZERO, fill);
    draw_3d_bevel(painter, rect, SLOT_SHADOW, SLOT_HIGHLIGHT, 2.0);
}

fn draw_3d_bevel(painter: &Painter, rect: Rect, top_left: Color32, bottom_right: Color32, t: f32) {
    painter.rect_filled(
        Rect::from_min_size(rect.min, Vec2::new(rect.width(), t)),
        CornerRadius::ZERO,
        top_left,
    );
    painter.rect_filled(
        Rect::from_min_size(rect.min, Vec2::new(t, rect.height())),
        CornerRadius::ZERO,
        top_left,
    );
    painter.rect_filled(
        Rect::from_min_size(
            Pos2::new(rect.left(), rect.bottom() - t),
            Vec2::new(rect.width(), t),
        ),
        CornerRadius::ZERO,
        bottom_right,
    );
    painter.rect_filled(
        Rect::from_min_size(
            Pos2::new(rect.right() - t, rect.top()),
            Vec2::new(t, rect.height()),
        ),
        CornerRadius::ZERO,
        bottom_right,
    );
}

#[derive(Clone, Copy)]
struct BevelPalette {
    base: Color32,
    hi: Color32,
    lo: Color32,
    text: Color32,
}

fn draw_mc_bevel_button(
    painter: &Painter,
    rect: Rect,
    label: &str,
    font: FontId,
    hovered: bool,
    palette: BevelPalette,
) {
    let outline = if hovered { Color32::WHITE } else { OUTLINE_DARK };
    painter.rect_filled(rect.expand(2.0), CornerRadius::ZERO, outline);
    let fill = if hovered {
        brighten(palette.base, 18)
    } else {
        palette.base
    };
    painter.rect_filled(rect, CornerRadius::ZERO, fill);
    draw_3d_bevel(painter, rect, palette.hi, palette.lo, 2.0);
    draw_pixel_shadow_text(
        painter,
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        font,
        if hovered {
            Color32::from_rgb(255, 255, 176)
        } else {
            palette.text
        },
    );
}

fn draw_pixel_shadow_text(
    painter: &Painter,
    pos: Pos2,
    align: Align2,
    text: &str,
    font: FontId,
    color: Color32,
) {
    let p = Pos2::new(pos.x.floor(), pos.y.floor());
    painter.text(
        p + Vec2::new(2.0, 2.0),
        align,
        text,
        font.clone(),
        Color32::from_rgba_unmultiplied(TEXT_SHADOW.r(), TEXT_SHADOW.g(), TEXT_SHADOW.b(), color.a()),
    );
    painter.text(p, align, text, font, color);
}

fn draw_mc_tooltip(
    painter: &Painter,
    anchor: Pos2,
    bounds: Rect,
    lines: &[(String, Color32)],
) {
    if lines.is_empty() {
        return;
    }
    let max_chars = lines.iter().map(|(s, _)| s.chars().count()).max().unwrap_or(10);
    let tip_w = ((max_chars as f32 * 6.8) + 20.0).clamp(132.0, 280.0);
    let tip_h = lines.len() as f32 * 16.0 + 14.0;
    let x = anchor.x.min(bounds.right() - tip_w - 8.0).max(bounds.left() + 8.0);
    let y = anchor.y.min(bounds.bottom() - tip_h - 8.0).max(bounds.top() + 8.0);
    let tip_rect = Rect::from_min_size(Pos2::new(x.floor(), y.floor()), Vec2::new(tip_w.floor(), tip_h.floor()));

    // Classic Minecraft dark-purple tooltip frame (#100010 core + #5000FF inner stroke)
    painter.rect_filled(
        tip_rect.expand(2.0),
        CornerRadius::ZERO,
        Color32::from_rgba_unmultiplied(16, 0, 16, 240),
    );
    painter.rect_filled(
        tip_rect,
        CornerRadius::ZERO,
        Color32::from_rgba_unmultiplied(18, 4, 24, 244),
    );
    painter.rect_stroke(
        tip_rect,
        CornerRadius::ZERO,
        Stroke::new(2.0, Color32::from_rgb(80, 0, 255)),
        StrokeKind::Inside,
    );

    let mut ly = tip_rect.top() + 13.0;
    for (i, (text, col)) in lines.iter().enumerate() {
        let size = if i == 0 { 11.5 } else { 10.0 };
        draw_pixel_shadow_text(
            painter,
            Pos2::new(tip_rect.left() + 9.0, ly),
            Align2::LEFT_CENTER,
            text,
            FontId::monospace(size),
            *col,
        );
        ly += 16.0;
    }
}

fn build_item_tooltip(item_id: &str, count: u32, def: Option<&ItemDef>) -> Vec<(String, Color32)> {
    let mut lines = Vec::new();
    let title = def
        .map(|d| d.display_name.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or(item_id);
    lines.push((format!("{title} (x{count})"), GOLD_BRIGHT));
    if let Some(d) = def {
        match &d.on_use {
            ItemUse::None => {}
            ItemUse::ModifyStat { stat, delta } => {
                lines.push((format!("Use: {stat} {delta:+.0}"), EMERALD_BRIGHT));
            }
            ItemUse::ApplyEffect(fx) => {
                lines.push((format!("Use: Grants {fx}"), AQUA_BRIGHT));
            }
            ItemUse::EmitEvent(ev) => {
                lines.push((format!("Use: Event '{ev}'"), AQUA_BRIGHT));
            }
            ItemUse::RunRhai(script) => {
                lines.push((format!("Use: Script '{script}'"), AQUA_BRIGHT));
            }
        }
        if !d.tags.is_empty() {
            lines.push((format!("Tags: {}", d.tags.join(", ")), MUTED_STONE));
        }
        lines.push((format!("Value: {} G", d.value), PARCHMENT_CREAM));
        if d.on_use != ItemUse::None {
            lines.push(("[Click to Use]".to_string(), Color32::from_rgb(174, 244, 174)));
        }
    }
    lines
}

// ── Miniature Procedural Pixel-Art Sprites (Pure Rects, Zero Curves) ─────────

fn px(painter: &Painter, origin: Pos2, box4: [f32; 4], s: f32, col: Color32) {
    let [gx, gy, w, h] = box4;
    painter.rect_filled(
        Rect::from_min_size(
            Pos2::new((origin.x + gx * s).floor(), (origin.y + gy * s).floor()),
            Vec2::new((w * s).max(1.0), (h * s).max(1.0)),
        ),
        CornerRadius::ZERO,
        col,
    );
}

fn paint_pixel_coin(painter: &Painter, center: Pos2, s: f32) {
    let o = center - Vec2::splat(3.5 * s);
    px(painter, o, [2.0, 0.0, 3.0, 7.0], s, GOLD_DIM);
    px(painter, o, [0.0, 2.0, 7.0, 3.0], s, GOLD_DIM);
    px(painter, o, [1.0, 1.0, 5.0, 5.0], s, GOLD_BRIGHT);
    px(
        painter,
        o,
        [2.0, 2.0, 2.0, 2.0],
        s,
        Color32::from_rgb(255, 248, 196),
    );
}

fn paint_pixel_star(painter: &Painter, center: Pos2, s: f32, col: Color32) {
    let o = center - Vec2::splat(4.0 * s);
    px(painter, o, [3.0, 0.0, 2.0, 8.0], s, col);
    px(painter, o, [0.0, 3.0, 8.0, 2.0], s, col);
    px(painter, o, [2.0, 2.0, 4.0, 4.0], s, brighten(col, 42));
    px(painter, o, [3.0, 3.0, 2.0, 2.0], s, Color32::WHITE);
}

fn paint_pixel_scroll_icon(painter: &Painter, center: Pos2, scale: f32) {
    let s = 2.0 * scale;
    let o = center - Vec2::splat(3.5 * s);
    px(painter, o, [1.0, 0.0, 5.0, 7.0], s, PARCHMENT_CREAM);
    px(painter, o, [0.0, 0.0, 7.0, 1.0], s, GOLD_DIM);
    px(painter, o, [0.0, 6.0, 7.0, 1.0], s, GOLD_DIM);
    px(painter, o, [2.0, 2.0, 3.0, 1.0], s, WOOD_LO);
    px(painter, o, [2.0, 4.0, 2.0, 1.0], s, WOOD_LO);
}

fn paint_pixel_stat_glyph(
    painter: &Painter,
    center: Pos2,
    stat_id: &str,
    col: Color32,
    scale: f32,
) {
    let s = 1.6 * scale;
    let o = center - Vec2::splat(3.0 * s);
    match stat_id {
        "hp" | "health" => {
            // Classic pixel heart
            px(painter, o, [1.0, 0.0, 2.0, 2.0], s, col);
            px(painter, o, [4.0, 0.0, 2.0, 2.0], s, col);
            px(painter, o, [0.0, 1.0, 7.0, 2.0], s, col);
            px(painter, o, [1.0, 3.0, 5.0, 1.0], s, col);
            px(painter, o, [2.0, 4.0, 3.0, 1.0], s, col);
            px(painter, o, [3.0, 5.0, 1.0, 1.0], s, col);
            px(painter, o, [1.0, 1.0, 1.0, 1.0], s, Color32::WHITE);
        }
        "gold" | "coins" => {
            paint_pixel_coin(painter, center, 1.5 * scale);
        }
        "xp" | "level" => {
            paint_pixel_star(painter, center, 1.25 * scale, col);
        }
        _ => {
            // Crisp faceted pixel diamond glyph
            px(painter, o, [2.0, 0.0, 2.0, 6.0], s, col);
            px(painter, o, [0.0, 2.0, 6.0, 2.0], s, col);
            px(painter, o, [1.0, 1.0, 4.0, 4.0], s, brighten(col, 30));
            px(painter, o, [2.0, 2.0, 1.0, 1.0], s, Color32::WHITE);
        }
    }
}

fn paint_pixel_item_icon(painter: &Painter, center: Pos2, icon_mc: &str, item_id: &str) {
    let s = 3.0;
    let o = center - Vec2::splat(4.0 * s);
    let key = if !icon_mc.is_empty() { icon_mc } else { item_id };

    if key.contains("potion") || key.contains("bottle") || key.contains("elixir") {
        let liq = if key.contains("mana") || key.contains("honey") {
            Color32::from_rgb(66, 152, 242)
        } else {
            Color32::from_rgb(228, 56, 72)
        };
        px(painter, o, [3.0, 0.0, 2.0, 1.0], s, Color32::from_rgb(154, 108, 64));
        px(painter, o, [2.0, 1.0, 4.0, 1.0], s, Color32::from_rgb(200, 224, 232));
        px(painter, o, [3.0, 2.0, 2.0, 1.0], s, Color32::from_rgb(176, 206, 220));
        px(painter, o, [1.0, 3.0, 6.0, 4.0], s, liq);
        px(painter, o, [2.0, 7.0, 4.0, 1.0], s, darken(liq, 40));
        px(painter, o, [2.0, 4.0, 1.0, 2.0], s, Color32::WHITE);
    } else if key.contains("sword") {
        let blade = Color32::from_rgb(206, 218, 228);
        for step in 0..5 {
            let f = step as f32;
            px(painter, o, [6.0 - f, 1.0 + f, 1.5, 1.5], s, blade);
        }
        px(painter, o, [1.0, 4.0, 4.0, 1.0], s, GOLD_BRIGHT);
        px(painter, o, [1.0, 6.0, 2.0, 2.0], s, Color32::from_rgb(122, 78, 42));
    } else if key.contains("bow") {
        let oak = Color32::from_rgb(162, 112, 62);
        px(painter, o, [2.0, 1.0, 2.0, 1.0], s, oak);
        px(painter, o, [4.0, 2.0, 2.0, 1.0], s, oak);
        px(painter, o, [5.0, 3.0, 1.0, 3.0], s, oak);
        px(painter, o, [3.0, 6.0, 2.0, 1.0], s, oak);
        px(painter, o, [1.0, 2.0, 1.0, 5.0], s, Color32::from_rgb(232, 232, 232));
    } else if key.contains("star") || key.contains("relic") {
        paint_pixel_star(painter, center, s, GOLD_BRIGHT);
    } else if key.contains("emerald") || key.contains("key") {
        px(painter, o, [2.0, 1.0, 4.0, 6.0], s, EMERALD_BRIGHT);
        px(painter, o, [1.0, 2.0, 6.0, 4.0], s, Color32::from_rgb(42, 168, 72));
        px(painter, o, [2.0, 2.0, 4.0, 4.0], s, EMERALD_BRIGHT);
        px(painter, o, [2.0, 2.0, 2.0, 2.0], s, Color32::from_rgb(188, 255, 198));
    } else if key.contains("bone") || key.contains("fang") {
        let bone = Color32::from_rgb(232, 228, 212);
        px(painter, o, [1.0, 5.0, 2.0, 2.0], s, bone);
        px(painter, o, [5.0, 1.0, 2.0, 2.0], s, bone);
        px(painter, o, [2.0, 4.0, 2.0, 2.0], s, bone);
        px(painter, o, [4.0, 2.0, 2.0, 2.0], s, bone);
    } else if key.contains("stew") || key.contains("bowl") || key.contains("food") {
        px(painter, o, [1.0, 4.0, 6.0, 3.0], s, Color32::from_rgb(138, 92, 52));
        px(painter, o, [2.0, 6.0, 4.0, 1.0], s, WOOD_LO);
        px(painter, o, [2.0, 3.0, 4.0, 2.0], s, Color32::from_rgb(212, 118, 62));
        px(painter, o, [3.0, 3.0, 1.0, 1.0], s, Color32::from_rgb(246, 224, 152));
    } else {
        // Generic Minecraft pixel crate/item block
        px(painter, o, [1.0, 1.0, 6.0, 6.0], s, Color32::from_rgb(122, 148, 178));
        px(painter, o, [1.0, 1.0, 6.0, 2.0], s, Color32::from_rgb(168, 196, 224));
        px(painter, o, [2.0, 3.0, 4.0, 3.0], s, Color32::from_rgb(92, 114, 142));
    }
}

fn brighten(c: Color32, amt: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(
        c.r().saturating_add(amt),
        c.g().saturating_add(amt),
        c.b().saturating_add(amt),
        c.a(),
    )
}

fn darken(c: Color32, amt: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(
        c.r().saturating_sub(amt),
        c.g().saturating_sub(amt),
        c.b().saturating_sub(amt),
        c.a(),
    )
}

fn with_alpha(c: Color32, a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), a)
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    let mut out: String = text.chars().take(max_chars).collect();
    if text.chars().count() > max_chars && max_chars > 2 {
        out.pop();
        out.push('…');
    }
    out
}

#[cfg(test)]
mod responsive_hud_tests {
    use super::*;
    use crate::rpg::RpgSession;

    #[test]
    fn rpg_hud_scales_compactly_in_docked_play_viewport_and_full_in_standalone() {
        let ctx = egui::Context::default();
        let project = RpgProject::starter_fantasy();
        let session = RpgSession::new(&project);
        let lines = session.quests.tracked_hud_lines(&project.quests);
        assert!(!lines.is_empty());

        let measure_max_shape_bounds = |w: f32, h: f32| -> (f32, f32) {
            let raw = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(w, h))),
                ..Default::default()
            };
            let mut out = ctx.run_ui(raw, |ui| {
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(ui, |ui| {
                        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(w, h));
                        draw_stat_bars_hud(ui.painter(), rect, &project, &session.player);
                        draw_quest_tracker_hud(ui.painter(), rect, &lines);
                    });
            });
            let mut left_hud_max_x = 0.0f32;
            let mut right_hud_min_x = w;
            for clipped in &out.shapes {
                let b = clipped.shape.visual_bounding_rect();
                if b.center().x < w * 0.5 {
                    left_hud_max_x = left_hud_max_x.max(b.right());
                } else {
                    right_hud_min_x = right_hud_min_x.min(b.left());
                }
            }
            out.textures_delta.clear();
            (left_hud_max_x, w - right_hud_min_x)
        };

        let (docked_left_span, docked_right_span) = measure_max_shape_bounds(800.0, 460.0);
        let (full_left_span, full_right_span) = measure_max_shape_bounds(1280.0, 720.0);

        assert!(
            docked_left_span < full_left_span,
            "docked stat bars HUD ({docked_left_span}) must be more compact than standalone ({full_left_span})"
        );
        assert!(
            docked_right_span < full_right_span,
            "docked quest tracker HUD ({docked_right_span}) must be more compact than standalone ({full_right_span})"
        );
    }
}
