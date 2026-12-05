//! Reusable, renderer-agnostic `egui 0.38` UI panels and HUD overlays for `studio-gameplay`.

pub mod behaviors_panel;
pub mod hud;
pub mod inventory_screen;
pub mod rules_panel;

pub use behaviors_panel::{BehaviorsPanelState, behaviors_panel};
pub use hud::hud;
pub use inventory_screen::{InventoryScreenResponse, InventoryScreenState, inventory_screen};
pub use rules_panel::rules_panel;

use crate::inventory::ItemStack;
use egui::{Align2, Color32, FontId, Painter, Pos2, Rect, Shape, Stroke};

/// Host-provided icon lookup returning `(egui::TextureId, uv_rect)` for a block/item ID.
pub type IconLookup<'a> = &'a dyn Fn(&str) -> Option<(egui::TextureId, Rect)>;

/// Optional custom fallback icon painter called when [`IconLookup`] returns `None`.
pub type FallbackIconPainter<'a> = &'a dyn Fn(&Painter, Rect, &ItemStack);

pub(crate) const ACCENT_GREEN: Color32 = Color32::from_rgb(91, 194, 54);

/// Draws a deterministic vector-painted miniature isometric block icon when no atlas texture exists.
pub fn draw_fallback_item_icon(painter: &Painter, rect: Rect, stack: &ItemStack) {
    let base = color_from_item_id(&stack.id);
    let top_col = shade(base, 1.18);
    let left_col = shade(base, 0.85);
    let right_col = shade(base, 0.62);

    let cx = rect.center().x;
    let cy = rect.center().y;
    let r = (rect.width().min(rect.height()) * 0.38).max(4.0);
    let dx = r * 0.866;
    let dy = r * 0.48;

    let top = Pos2::new(cx, cy - r * 0.92);
    let mid = Pos2::new(cx, cy + r * 0.04);
    let bot = Pos2::new(cx, cy + r * 0.98);
    let left_top = Pos2::new(cx - dx, cy - dy);
    let right_top = Pos2::new(cx + dx, cy - dy);
    let left_bot = Pos2::new(cx - dx, cy + dy);
    let right_bot = Pos2::new(cx + dx, cy + dy);

    let outline = Stroke::new(0.9, Color32::from_black_alpha(150));

    // Top face
    painter.add(Shape::convex_polygon(
        vec![top, right_top, mid, left_top],
        top_col,
        outline,
    ));
    // Left face
    painter.add(Shape::convex_polygon(
        vec![left_top, mid, bot, left_bot],
        left_col,
        outline,
    ));
    // Right face
    painter.add(Shape::convex_polygon(
        vec![mid, right_top, right_bot, bot],
        right_col,
        outline,
    ));

    // Crisp 2-letter monogram so visually similar blocks stay distinguishable
    let bare = stack.id.split(':').next_back().unwrap_or(&stack.id);
    let tag: String = bare
        .split('_')
        .filter_map(|w| w.chars().next())
        .take(2)
        .collect::<String>()
        .to_uppercase();
    if !tag.is_empty() && rect.width() >= 22.0 {
        painter.text(
            Pos2::new(cx + 0.7, cy + 0.7),
            Align2::CENTER_CENTER,
            &tag,
            FontId::monospace((rect.width() * 0.27).clamp(8.0, 12.0)),
            Color32::from_black_alpha(180),
        );
        painter.text(
            Pos2::new(cx, cy),
            Align2::CENTER_CENTER,
            tag,
            FontId::monospace((rect.width() * 0.27).clamp(8.0, 12.0)),
            Color32::from_rgb(245, 247, 250),
        );
    }
}

pub(crate) fn draw_item_icon(
    painter: &Painter,
    rect: Rect,
    stack: &ItemStack,
    icons: IconLookup<'_>,
    fallback: Option<FallbackIconPainter<'_>>,
) {
    if let Some((tex_id, uv)) = icons(&stack.id) {
        painter.image(tex_id, rect, uv, Color32::WHITE);
    } else if let Some(custom_fb) = fallback {
        custom_fb(painter, rect, stack);
    } else {
        draw_fallback_item_icon(painter, rect, stack);
    }
}

pub(crate) fn draw_stack_count(painter: &Painter, slot_rect: Rect, count: u32) {
    if count <= 1 {
        return;
    }
    let text = count.to_string();
    let font = FontId::monospace((slot_rect.width() * 0.27).clamp(9.0, 13.0));
    let pos = Pos2::new(slot_rect.right() - 3.0, slot_rect.bottom() - 2.0);
    painter.text(
        Pos2::new(pos.x + 1.0, pos.y + 1.0),
        Align2::RIGHT_BOTTOM,
        &text,
        font.clone(),
        Color32::from_black_alpha(220),
    );
    painter.text(pos, Align2::RIGHT_BOTTOM, text, font, Color32::WHITE);
}

fn color_from_item_id(id: &str) -> Color32 {
    let bare = id.split(':').next_back().unwrap_or(id);
    if bare.contains("grass") {
        return Color32::from_rgb(104, 174, 72);
    }
    if bare.contains("oak") || bare.contains("wood") || bare.contains("plank") || bare.contains("log")
    {
        return Color32::from_rgb(176, 134, 82);
    }
    if bare.contains("stone") || bare.contains("cobble") {
        return Color32::from_rgb(138, 142, 150);
    }
    if bare.contains("glass") || bare.contains("ice") {
        return Color32::from_rgb(152, 206, 232);
    }
    if bare.contains("lantern") || bare.contains("torch") || bare.contains("glow") {
        return Color32::from_rgb(240, 186, 66);
    }
    if bare.contains("diamond") {
        return Color32::from_rgb(76, 218, 224);
    }
    if bare.contains("gold") {
        return Color32::from_rgb(238, 198, 62);
    }
    if bare.contains("redstone") || bare.contains("brick") {
        return Color32::from_rgb(194, 72, 62);
    }
    if bare.contains("bread") || bare.contains("sand") {
        return Color32::from_rgb(212, 172, 98);
    }

    // Deterministic FNV-1a tint for arbitrary block/item IDs
    let mut hash: u32 = 2166136261;
    for b in id.bytes() {
        hash ^= b as u32;
        hash = hash.wrapping_mul(16777619);
    }
    let r = 85 + (hash & 0x7F) as u8;
    let g = 85 + ((hash >> 8) & 0x7F) as u8;
    let b = 85 + ((hash >> 16) & 0x7F) as u8;
    Color32::from_rgb(r, g, b)
}

fn shade(c: Color32, factor: f32) -> Color32 {
    Color32::from_rgb(
        ((c.r() as f32 * factor).clamp(0.0, 255.0)) as u8,
        ((c.g() as f32 * factor).clamp(0.0, 255.0)) as u8,
        ((c.b() as f32 * factor).clamp(0.0, 255.0)) as u8,
    )
}
