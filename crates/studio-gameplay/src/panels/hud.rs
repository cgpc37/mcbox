//! Vector-drawn Minecraft-style play-mode HUD (crosshair, hearts, hunger, air bubbles, hotbar).
//!
//! Draws entirely with `egui::Painter` primitives so no external sprite assets are required.

use crate::inventory::{HOTBAR_SIZE, Inventory};
use crate::panels::{ACCENT_GREEN, IconLookup, draw_item_icon, draw_stack_count};
use crate::stats::{MAX_AIR, PlayerStats};
use egui::{Align2, Color32, CornerRadius, FontId, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, Vec2};

/// Draws the full Minecraft-style HUD (crosshair, hearts, hunger, air, and 9-slot hotbar)
/// inside `rect` using `painter`.
pub fn hud(
    painter: &Painter,
    rect: Rect,
    stats: &PlayerStats,
    inventory: &Inventory,
    icons: IconLookup<'_>,
) {
    draw_crosshair(painter, rect.center());

    let slot_size = 40.0;
    let slot_gap = 4.0;
    let bar_w = HOTBAR_SIZE as f32 * slot_size + (HOTBAR_SIZE - 1) as f32 * slot_gap + 10.0;
    let bar_h = slot_size + 10.0;
    let bar_rect = Rect::from_min_size(
        Pos2::new(rect.center().x - bar_w * 0.5, rect.bottom() - bar_h - 14.0),
        Vec2::new(bar_w, bar_h),
    );

    // Hotbar container
    painter.rect_filled(
        bar_rect,
        CornerRadius::same(6),
        Color32::from_rgba_unmultiplied(18, 20, 25, 215),
    );
    painter.rect_stroke(
        bar_rect,
        CornerRadius::same(6),
        Stroke::new(1.2, Color32::from_rgb(64, 70, 84)),
        StrokeKind::Inside,
    );

    for slot_idx in 0..HOTBAR_SIZE {
        let sx = bar_rect.left() + 5.0 + slot_idx as f32 * (slot_size + slot_gap);
        let sy = bar_rect.top() + 5.0;
        let slot_rect = Rect::from_min_size(Pos2::new(sx, sy), Vec2::splat(slot_size));
        let is_selected = inventory.selected_hotbar == slot_idx;

        painter.rect_filled(
            slot_rect,
            CornerRadius::same(3),
            if is_selected {
                Color32::from_rgba_unmultiplied(54, 66, 52, 230)
            } else {
                Color32::from_rgba_unmultiplied(28, 31, 38, 210)
            },
        );
        painter.rect_stroke(
            slot_rect,
            CornerRadius::same(3),
            if is_selected {
                Stroke::new(2.2, ACCENT_GREEN)
            } else {
                Stroke::new(1.0, Color32::from_rgb(56, 61, 74))
            },
            StrokeKind::Inside,
        );

        painter.text(
            Pos2::new(slot_rect.left() + 3.0, slot_rect.top() + 2.0),
            Align2::LEFT_TOP,
            format!("{}", slot_idx + 1),
            FontId::monospace(8.5),
            Color32::from_rgb(138, 146, 162),
        );

        if let Some(stack) = &inventory.slots[slot_idx] {
            draw_item_icon(painter, slot_rect.shrink(6.0), stack, icons, None);
            draw_stack_count(painter, slot_rect, stack.count);
        }
    }

    // Vitals row directly above hotbar
    let vitals_y = bar_rect.top() - 16.0;
    let icon_step = 15.0;

    // Left: 10 Hearts (each = 2.0 HP)
    let hearts_x0 = bar_rect.left() + 10.0;
    for i in 0..10 {
        let hp_for_heart = stats.health - (i as f32 * 2.0);
        let fill = if hp_for_heart >= 1.5 {
            IconFill::Full
        } else if hp_for_heart >= 0.5 {
            IconFill::Half
        } else {
            IconFill::Empty
        };
        draw_heart(
            painter,
            Pos2::new(hearts_x0 + i as f32 * icon_step, vitals_y),
            6.2,
            fill,
        );
    }

    // Right: 10 Hunger drumsticks (filling right-to-left like vanilla Minecraft)
    let hunger_right = bar_rect.right() - 10.0;
    for i in 0..10 {
        let hunger_for_shank = stats.hunger - (i as f32 * 2.0);
        let fill = if hunger_for_shank >= 1.5 {
            IconFill::Full
        } else if hunger_for_shank >= 0.5 {
            IconFill::Half
        } else {
            IconFill::Empty
        };
        let cx = hunger_right - i as f32 * icon_step;
        draw_drumstick(painter, Pos2::new(cx, vitals_y), 5.8, fill);
    }

    // Underwater air bubbles above hunger row when submerged
    if stats.air < MAX_AIR - 0.05 {
        let air_y = vitals_y - 16.0;
        for i in 0..10 {
            let cx = hunger_right - i as f32 * icon_step;
            let bubble_val = stats.air - i as f32;
            if bubble_val > 0.0 {
                let r = if bubble_val >= 0.6 { 4.8 } else { 3.4 };
                painter.circle_filled(
                    Pos2::new(cx, air_y),
                    r,
                    Color32::from_rgba_unmultiplied(78, 186, 252, 200),
                );
                painter.circle_stroke(
                    Pos2::new(cx, air_y),
                    r,
                    Stroke::new(1.1, Color32::from_rgb(24, 92, 168)),
                );
                painter.circle_filled(
                    Pos2::new(cx - r * 0.32, air_y - r * 0.32),
                    1.3,
                    Color32::from_rgba_unmultiplied(255, 255, 255, 220),
                );
            }
        }
    }

    // Selected hotbar item title floating gently above vitals
    if let Some(stack) = inventory.selected_item() {
        let title = stack.display_name();
        let label_pos = Pos2::new(bar_rect.center().x, vitals_y - 22.0);
        let font = FontId::proportional(12.5);
        painter.text(
            label_pos + Vec2::new(1.0, 1.0),
            Align2::CENTER_CENTER,
            &title,
            font.clone(),
            Color32::from_black_alpha(200),
        );
        painter.text(label_pos, Align2::CENTER_CENTER, title, font, Color32::WHITE);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum IconFill {
    Empty,
    Half,
    Full,
}

fn draw_crosshair(painter: &Painter, center: Pos2) {
    let arm = 7.5;
    let dark = Stroke::new(3.0, Color32::from_black_alpha(175));
    let light = Stroke::new(1.5, Color32::from_rgba_unmultiplied(248, 250, 255, 230));
    let h = [
        Pos2::new(center.x - arm, center.y),
        Pos2::new(center.x + arm, center.y),
    ];
    let v = [
        Pos2::new(center.x, center.y - arm),
        Pos2::new(center.x, center.y + arm),
    ];
    painter.line_segment(h, dark);
    painter.line_segment(v, dark);
    painter.line_segment(h, light);
    painter.line_segment(v, light);
}

fn draw_heart(painter: &Painter, c: Pos2, s: f32, fill: IconFill) {
    let outline_col = Color32::from_rgb(24, 10, 12);
    let empty_col = Color32::from_rgb(44, 34, 38);
    let red_col = Color32::from_rgb(228, 42, 46);
    let glint_col = Color32::from_rgb(255, 164, 164);

    // Split heart into left and right convex halves so Full, Half, and Empty are all crisp polygons.
    let left_half = vec![
        Pos2::new(c.x, c.y - s * 0.35),
        Pos2::new(c.x - s * 0.45, c.y - s * 0.85),
        Pos2::new(c.x - s * 0.95, c.y - s * 0.35),
        Pos2::new(c.x - s * 0.85, c.y + s * 0.25),
        Pos2::new(c.x, c.y + s * 0.95),
    ];
    let right_half = vec![
        Pos2::new(c.x, c.y - s * 0.35),
        Pos2::new(c.x, c.y + s * 0.95),
        Pos2::new(c.x + s * 0.85, c.y + s * 0.25),
        Pos2::new(c.x + s * 0.95, c.y - s * 0.35),
        Pos2::new(c.x + s * 0.45, c.y - s * 0.85),
    ];

    let left_col = match fill {
        IconFill::Full | IconFill::Half => red_col,
        IconFill::Empty => empty_col,
    };
    let right_col = match fill {
        IconFill::Full => red_col,
        IconFill::Half | IconFill::Empty => empty_col,
    };

    painter.add(Shape::convex_polygon(left_half, left_col, Stroke::NONE));
    painter.add(Shape::convex_polygon(right_half, right_col, Stroke::NONE));

    // Crisp outer perimeter stroke
    let outline_pts = vec![
        Pos2::new(c.x, c.y - s * 0.35),
        Pos2::new(c.x - s * 0.45, c.y - s * 0.85),
        Pos2::new(c.x - s * 0.95, c.y - s * 0.35),
        Pos2::new(c.x - s * 0.85, c.y + s * 0.25),
        Pos2::new(c.x, c.y + s * 0.95),
        Pos2::new(c.x + s * 0.85, c.y + s * 0.25),
        Pos2::new(c.x + s * 0.95, c.y - s * 0.35),
        Pos2::new(c.x + s * 0.45, c.y - s * 0.85),
    ];
    painter.add(Shape::closed_line(outline_pts, Stroke::new(1.15, outline_col)));

    if fill != IconFill::Empty {
        painter.circle_filled(
            Pos2::new(c.x - s * 0.44, c.y - s * 0.32),
            (s * 0.19).max(1.0),
            glint_col,
        );
    }
}

fn draw_drumstick(painter: &Painter, c: Pos2, s: f32, fill: IconFill) {
    let outline_col = Color32::from_rgb(28, 18, 12);
    let empty_col = Color32::from_rgb(48, 40, 34);
    let meat_col = Color32::from_rgb(198, 118, 52);
    let meat_hi = Color32::from_rgb(232, 166, 98);
    let bone_col = Color32::from_rgb(232, 224, 206);

    // Bone handle pointing bottom-right
    let bone_end = Pos2::new(c.x + s * 0.78, c.y + s * 0.66);
    painter.line_segment(
        [Pos2::new(c.x + s * 0.1, c.y + s * 0.1), bone_end],
        Stroke::new(3.4, outline_col),
    );
    painter.line_segment(
        [Pos2::new(c.x + s * 0.1, c.y + s * 0.1), bone_end],
        Stroke::new(1.8, if fill == IconFill::Empty { empty_col } else { bone_col }),
    );
    painter.circle_filled(
        bone_end,
        1.7,
        if fill == IconFill::Empty { empty_col } else { bone_col },
    );

    // Meat bulb top-left
    let bulb = Pos2::new(c.x - s * 0.22, c.y - s * 0.18);
    let r = s * 0.62;
    let body_col = match fill {
        IconFill::Full => meat_col,
        IconFill::Half => Color32::from_rgb(142, 86, 44),
        IconFill::Empty => empty_col,
    };
    painter.circle_filled(bulb, r, body_col);
    painter.circle_stroke(bulb, r, Stroke::new(1.15, outline_col));

    if fill == IconFill::Full {
        painter.circle_filled(Pos2::new(bulb.x - r * 0.28, bulb.y - r * 0.28), r * 0.28, meat_hi);
    } else if fill == IconFill::Half {
        // Visually distinguish half-shank with a diagonal inner highlight crescent
        painter.circle_filled(Pos2::new(bulb.x - r * 0.22, bulb.y - r * 0.2), r * 0.35, meat_col);
    }
}
