//! Authentic video-faithful **MCBOX Survivors — Overworld Horde** `egui 0.38` UI overlays.
//!
//! Renders sharp rectangular Minecraft pixel-beveled HUD panels, classic hearts/absorption/armor/
//! hunger/XP/hotbar sprites, top-down Overworld biome minimap, 3-card rarity Level-Up draft modal,
//! Treasure Chest loot reveal, world-projected enemy HP bars, `[E] Open chest` tooltip, floating
//! damage numbers, Title Menu, Pause modal, and Game Over breakdown.
//!
//! Every sprite first queries [`SurvivorsTextureAtlas::get`] (runtime Minecraft 26.3 HUD/item
//! textures + Nano Banana 3 custom icons) and falls back to crisp pixel-style vector icons so
//! headless tests and unloaded packs remain razor-sharp.

#![forbid(unsafe_code)]

use super::types::{
    ArmorSlot, ArmorTier, CardRarity, OverworldTileKind, SURVIVORS_ARENA_HALF_EXTENT,
    SURVIVORS_HERO_SKINS, SurvivorEnemyKind, SurvivorsEngine, SurvivorsPhase,
    SurvivorsTextureAtlas, SurvivorsUiAction, UpgradeCard,
};
use crate::ui_anim::{
    UiAnimPhase, UiEasing, UiMotionPreset, UiReactionConfig, UiReactiveAnimator, UiTransform2D,
    paint_select_burst, paint_sheen_sweep,
};
use egui::{
    Align2, Color32, CornerRadius, FontId, Id, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui,
    Vec2 as EguiVec2, pos2, vec2,
};
use glam::{Mat4, Vec3};

// ── Per-Context Reactive Animation Bank for Survivors Overlays ───────────────

const SURVIVORS_UI_ANIM_KEY: &str = "mcbox_survivors_reactive_ui_anim";

#[derive(Clone, Debug, Default)]
struct SurvivorsOverlayAnimBank {
    animator: UiReactiveAnimator,
    last_levelup_sig: Option<(u32, Vec<String>)>,
    last_levelup_anim_t: f32,
    last_chest_sig: Option<(String, u32, String)>,
    last_chest_anim_t: f32,
    chest_ray_time: f32,
    last_announcement_sig: Option<String>,
    banner_age_s: f32,
}

impl SurvivorsOverlayAnimBank {
    fn id() -> Id {
        Id::unique(SURVIVORS_UI_ANIM_KEY)
    }

    fn take(ctx: &egui::Context) -> Self {
        ctx.data_mut(|d| std::mem::take(d.get_temp_mut_or_default::<Self>(Self::id())))
    }

    fn store(ctx: &egui::Context, state: Self) {
        ctx.data_mut(|d| d.insert_temp(Self::id(), state));
    }
}

#[inline]
fn mul_alpha(c: Color32, alpha: f32) -> Color32 {
    let a = (f32::from(c.a()) * alpha.clamp(0.0, 1.0)).round() as u8;
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), a)
}

#[inline]
fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let inv = 1.0 - t;
    Color32::from_rgba_unmultiplied(
        (f32::from(a.r()) * inv + f32::from(b.r()) * t).round() as u8,
        (f32::from(a.g()) * inv + f32::from(b.g()) * t).round() as u8,
        (f32::from(a.b()) * inv + f32::from(b.b()) * t).round() as u8,
        (f32::from(a.a()) * inv + f32::from(b.a()) * t).round() as u8,
    )
}

// ── Minecraft Pixel-UI Palette ───────────────────────────────────────────────

const MC_BLACK: Color32 = Color32::from_rgb(10, 11, 15);
const MC_PANEL_BG: Color32 = Color32::from_rgba_premultiplied(18, 20, 26, 236);
const MC_SLOT_BG: Color32 = Color32::from_rgba_premultiplied(22, 24, 31, 224);
const MC_BEVEL_LIGHT: Color32 = Color32::from_rgb(112, 118, 134);
const MC_BEVEL_DARK: Color32 = Color32::from_rgb(28, 31, 40);
const MC_GOLD: Color32 = Color32::from_rgb(255, 204, 51);
const MC_EMERALD: Color32 = Color32::from_rgb(52, 224, 104);
const MC_XP_LIME: Color32 = Color32::from_rgb(128, 255, 32);
const MC_CRIMSON: Color32 = Color32::from_rgb(236, 46, 54);
const MC_BOSS_MAGENTA: Color32 = Color32::from_rgb(216, 43, 255);
const MC_TEXT_MUTED: Color32 = Color32::from_rgb(184, 192, 208);

const UV_FULL: Rect = Rect {
    min: Pos2 { x: 0.0, y: 0.0 },
    max: Pos2 { x: 1.0, y: 1.0 },
};

#[derive(Clone, Copy)]
struct CardPalette {
    top_fill: Color32,
    bottom_fill: Color32,
    inner_light: Color32,
    inner_dark: Color32,
    stat_after: Color32,
}

fn card_palette(rarity: CardRarity) -> CardPalette {
    match rarity {
        CardRarity::Common => CardPalette {
            top_fill: Color32::from_rgb(36, 184, 88),
            bottom_fill: Color32::from_rgb(22, 138, 66),
            inner_light: Color32::from_rgb(102, 236, 142),
            inner_dark: Color32::from_rgb(11, 78, 36),
            stat_after: Color32::from_rgb(124, 255, 92),
        },
        CardRarity::Rare => CardPalette {
            top_fill: Color32::from_rgb(40, 128, 240),
            bottom_fill: Color32::from_rgb(24, 92, 196),
            inner_light: Color32::from_rgb(108, 182, 255),
            inner_dark: Color32::from_rgb(12, 48, 114),
            stat_after: Color32::from_rgb(120, 255, 110),
        },
        CardRarity::Epic => CardPalette {
            top_fill: Color32::from_rgb(138, 56, 245),
            bottom_fill: Color32::from_rgb(91, 30, 194),
            inner_light: Color32::from_rgb(190, 128, 255),
            inner_dark: Color32::from_rgb(48, 14, 112),
            stat_after: Color32::from_rgb(142, 255, 108),
        },
        CardRarity::Legendary => CardPalette {
            top_fill: Color32::from_rgb(229, 154, 24),
            bottom_fill: Color32::from_rgb(181, 110, 8),
            inner_light: Color32::from_rgb(255, 220, 96),
            inner_dark: Color32::from_rgb(96, 54, 4),
            stat_after: Color32::from_rgb(255, 224, 72),
        },
        CardRarity::WeaponSwap => CardPalette {
            top_fill: Color32::from_rgb(107, 116, 130),
            bottom_fill: Color32::from_rgb(74, 82, 96),
            inner_light: Color32::from_rgb(166, 178, 194),
            inner_dark: Color32::from_rgb(38, 43, 52),
            stat_after: Color32::from_rgb(124, 255, 92),
        },
    }
}

fn ui_scale(rect: Rect) -> f32 {
    (rect.width() / 1280.0)
        .min(rect.height() / 720.0)
        .clamp(0.70, 1.25)
}

fn format_mm_ss(seconds: f32) -> String {
    let total = seconds.max(0.0).floor() as u32;
    let mins = total / 60;
    let secs = total % 60;
    format!("{mins:02}:{secs:02}")
}

fn format_damage(dmg: f64) -> String {
    if dmg >= 1_000_000.0 {
        format!("{:.2}M", dmg / 1_000_000.0)
    } else if dmg >= 10_000.0 {
        format!("{:.1}k", dmg / 1_000.0)
    } else if dmg >= 1_000.0 {
        format!("{:.2}k", dmg / 1_000.0)
    } else {
        format!("{:.0}", dmg.max(0.0))
    }
}

fn project_world_to_screen(vp_mat: Mat4, rect: Rect, world: Vec3) -> Option<Pos2> {
    let clip = vp_mat * world.extend(1.0);
    if clip.w <= 1e-4 {
        return None;
    }
    let ndc = clip.truncate() / clip.w;
    if ndc.z < -1.0 || ndc.z > 1.05 {
        return None;
    }
    let x = rect.left() + (ndc.x * 0.5 + 0.5) * rect.width();
    let y = rect.top() + (0.5 - ndc.y * 0.5) * rect.height();
    Some(pos2(x, y))
}

// ── Crisp Pixel Typography & Framing Primitives ──────────────────────────────

fn paint_pixel_text(
    painter: &egui::Painter,
    pos: Pos2,
    align: Align2,
    text: impl Into<String>,
    font: FontId,
    color: Color32,
) {
    let text = text.into();
    let shadow_alpha = ((color.a() as f32) * 0.90).round().clamp(0.0, 255.0) as u8;
    painter.text(
        pos + vec2(1.6, 1.6),
        align,
        &text,
        font.clone(),
        Color32::from_rgba_unmultiplied(0, 0, 0, shadow_alpha),
    );
    painter.text(pos, align, text, font, color);
}

fn paint_outlined_text(
    painter: &egui::Painter,
    pos: Pos2,
    align: Align2,
    text: impl Into<String>,
    font: FontId,
    color: Color32,
) {
    let text = text.into();
    let outline_alpha = ((color.a() as f32) * 0.94).round().clamp(0.0, 255.0) as u8;
    let outline = Color32::from_rgba_unmultiplied(8, 8, 12, outline_alpha);
    for (dx, dy) in [
        (-1.5, 0.0),
        (1.5, 0.0),
        (0.0, -1.5),
        (0.0, 1.5),
        (2.0, 2.0),
    ] {
        painter.text(pos + vec2(dx, dy), align, &text, font.clone(), outline);
    }
    painter.text(pos, align, text, font, color);
}

fn paint_heavy_outlined_text(
    painter: &egui::Painter,
    pos: Pos2,
    align: Align2,
    text: impl Into<String>,
    font: FontId,
    color: Color32,
    thickness: f32,
) {
    let text = text.into();
    let d = thickness.clamp(1.2, 3.0);
    let outline_alpha = ((color.a() as f32) * 0.96).round().clamp(0.0, 255.0) as u8;
    let outline = Color32::from_rgba_unmultiplied(6, 6, 10, outline_alpha);
    // Shape each galley ONCE (5x faster than 10x painter.text calls under dense hordes!)
    let outline_galley = painter.layout_no_wrap(text.clone(), font.clone(), outline);
    let fg_galley = painter.layout_no_wrap(text, font, color);
    let base = align.anchor_size(pos, fg_galley.size()).min;
    for (dx, dy) in [(-d, -d), (d, -d), (-d, d), (d, d), (d * 0.8, d * 1.15)] {
        painter.galley(base + vec2(dx, dy), outline_galley.clone(), outline);
    }
    painter.galley(base, fg_galley, color);
}

fn paint_wrapped_centered_text(
    painter: &egui::Painter,
    top_center: Pos2,
    wrap_width: f32,
    text: &str,
    font: FontId,
    color: Color32,
) -> f32 {
    let shadow_alpha = ((color.a() as f32) * 0.84).round().clamp(0.0, 255.0) as u8;
    let shadow_galley = painter.layout(
        text.to_string(),
        font.clone(),
        Color32::from_rgba_unmultiplied(0, 0, 0, shadow_alpha),
        wrap_width.max(40.0),
    );
    let galley = painter.layout(text.to_string(), font, color, wrap_width.max(40.0));
    let sz = galley.size();
    let base_pos = pos2(top_center.x - sz.x * 0.5, top_center.y);
    painter.galley(base_pos + vec2(1.2, 1.2), shadow_galley, Color32::BLACK);
    painter.galley(base_pos, galley, color);
    sz.y
}

fn paint_mc_bevel_panel(
    painter: &egui::Painter,
    rect: Rect,
    fill: Color32,
    light_bevel: Color32,
    dark_bevel: Color32,
    outer_border: Color32,
) {
    painter.rect_filled(rect, CornerRadius::ZERO, fill);
    let inner = rect.shrink(2.0);
    // Top & Left light highlight bevel
    painter.line_segment(
        [inner.left_top(), inner.right_top()],
        Stroke::new(2.0, light_bevel),
    );
    painter.line_segment(
        [inner.left_top(), inner.left_bottom()],
        Stroke::new(2.0, light_bevel),
    );
    // Bottom & Right dark shadow bevel
    painter.line_segment(
        [inner.left_bottom(), inner.right_bottom()],
        Stroke::new(2.0, dark_bevel),
    );
    painter.line_segment(
        [inner.right_top(), inner.right_bottom()],
        Stroke::new(2.0, dark_bevel),
    );
    // Crisp 2px outer dark pixel border
    painter.rect_stroke(
        rect,
        CornerRadius::ZERO,
        Stroke::new(2.0, outer_border),
        StrokeKind::Inside,
    );
}

fn paint_mc_recessed_slot(
    painter: &egui::Painter,
    rect: Rect,
    fill: Color32,
    accent_border: Option<Color32>,
) {
    painter.rect_filled(rect, CornerRadius::ZERO, fill);
    let inner = rect.shrink(1.0);
    // Recessed slots invert bevels: dark top-left, lighter bottom-right (classic MC inventory!)
    painter.line_segment(
        [inner.left_top(), inner.right_top()],
        Stroke::new(1.5, Color32::from_rgb(10, 11, 15)),
    );
    painter.line_segment(
        [inner.left_top(), inner.left_bottom()],
        Stroke::new(1.5, Color32::from_rgb(10, 11, 15)),
    );
    painter.line_segment(
        [inner.left_bottom(), inner.right_bottom()],
        Stroke::new(1.5, Color32::from_rgb(76, 82, 96)),
    );
    painter.line_segment(
        [inner.right_top(), inner.right_bottom()],
        Stroke::new(1.5, Color32::from_rgb(76, 82, 96)),
    );
    painter.rect_stroke(
        rect,
        CornerRadius::ZERO,
        Stroke::new(1.5, accent_border.unwrap_or(MC_BLACK)),
        StrokeKind::Inside,
    );
}

fn paint_keycap_badge(
    painter: &egui::Painter,
    center: Pos2,
    size: EguiVec2,
    label: &str,
    accent: Option<Color32>,
) {
    paint_keycap_badge_alpha(painter, center, size, label, accent, 1.0);
}

fn paint_keycap_badge_alpha(
    painter: &egui::Painter,
    center: Pos2,
    size: EguiVec2,
    label: &str,
    accent: Option<Color32>,
    alpha: f32,
) {
    if alpha <= 0.02 {
        return;
    }
    let r = Rect::from_center_size(center, size);
    paint_mc_bevel_panel(
        painter,
        r,
        mul_alpha(Color32::from_rgb(26, 28, 36), alpha),
        mul_alpha(accent.unwrap_or(Color32::from_rgb(136, 142, 160)), alpha),
        mul_alpha(Color32::from_rgb(14, 15, 20), alpha),
        mul_alpha(MC_BLACK, alpha),
    );
    let font_sz = (size.y * 0.56).clamp(8.5, 13.5);
    paint_pixel_text(
        painter,
        r.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::monospace(font_sz),
        mul_alpha(Color32::WHITE, alpha),
    );
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum McButtonStyle {
    Emerald,
    Stone,
    Disabled,
}

fn paint_mc_button(
    ui: &mut Ui,
    painter: &egui::Painter,
    rect: Rect,
    id_salt: &str,
    label: &str,
    key_prefix: Option<&str>,
    style: McButtonStyle,
) -> egui::Response {
    let enabled = style != McButtonStyle::Disabled;
    let emerald_cta = style == McButtonStyle::Emerald;
    let resp = ui.interact(
        rect,
        ui.scope_id().with(id_salt),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let pressed = enabled && resp.is_pointer_button_down_on();
    let hovered = enabled && resp.hovered();
    let draw_rect = if pressed {
        rect.translate(vec2(0.0, 1.5))
    } else {
        rect
    };

    let (fill, light, dark, outer, text_col) = if !enabled {
        (
            Color32::from_rgb(38, 41, 49),
            Color32::from_rgb(56, 60, 70),
            Color32::from_rgb(24, 26, 32),
            Color32::from_rgb(16, 18, 22),
            Color32::from_rgb(122, 128, 140),
        )
    } else if emerald_cta {
        if hovered {
            (
                Color32::from_rgb(46, 192, 82),
                Color32::from_rgb(132, 248, 156),
                Color32::from_rgb(20, 108, 42),
                Color32::WHITE,
                Color32::WHITE,
            )
        } else {
            (
                Color32::from_rgb(34, 164, 68),
                Color32::from_rgb(102, 232, 128),
                Color32::from_rgb(16, 86, 34),
                MC_BLACK,
                Color32::WHITE,
            )
        }
    } else if hovered {
        (
            Color32::from_rgb(84, 92, 108),
            Color32::from_rgb(164, 174, 194),
            Color32::from_rgb(42, 46, 56),
            Color32::WHITE,
            Color32::WHITE,
        )
    } else {
        (
            Color32::from_rgb(62, 68, 82),
            Color32::from_rgb(116, 124, 142),
            Color32::from_rgb(34, 38, 46),
            MC_BLACK,
            Color32::from_rgb(240, 244, 250),
        )
    };

    paint_mc_bevel_panel(painter, draw_rect, fill, light, dark, outer);

    let font_sz = (draw_rect.height() * 0.40).clamp(11.0, 18.0);
    if let Some(key) = key_prefix {
        let kb_w = (key.len() as f32 * 7.5 + 10.0).max(22.0);
        let kb_h = (draw_rect.height() * 0.62).clamp(18.0, 24.0);
        let kb_center = pos2(draw_rect.min.x + kb_w * 0.5 + 8.0, draw_rect.center().y);
        paint_keycap_badge(painter, kb_center, vec2(kb_w, kb_h), key, None);
        let text_cx = (draw_rect.min.x + kb_w + 14.0 + draw_rect.max.x) * 0.5;
        paint_pixel_text(
            painter,
            pos2(text_cx, draw_rect.center().y),
            Align2::CENTER_CENTER,
            label,
            FontId::proportional(font_sz),
            text_col,
        );
    } else {
        paint_pixel_text(
            painter,
            draw_rect.center(),
            Align2::CENTER_CENTER,
            label,
            FontId::proportional(font_sz),
            text_col,
        );
    }
    resp
}

#[allow(clippy::too_many_arguments)]
fn paint_mc_button_transformed(
    painter: &egui::Painter,
    draw_rect: Rect,
    label: &str,
    key_prefix: Option<&str>,
    style: McButtonStyle,
    hovered: bool,
    tr: UiTransform2D,
) {
    if tr.alpha <= 0.02 || !draw_rect.is_positive() {
        return;
    }
    let enabled = style != McButtonStyle::Disabled;
    let emerald_cta = style == McButtonStyle::Emerald;
    let is_hov = enabled && hovered;

    let (fill, light, dark, outer, text_col) = if !enabled {
        (
            Color32::from_rgb(38, 41, 49),
            Color32::from_rgb(56, 60, 70),
            Color32::from_rgb(24, 26, 32),
            Color32::from_rgb(16, 18, 22),
            Color32::from_rgb(122, 128, 140),
        )
    } else if emerald_cta {
        if is_hov {
            (
                Color32::from_rgb(46, 198, 86),
                Color32::from_rgb(142, 252, 164),
                Color32::from_rgb(20, 108, 42),
                Color32::WHITE,
                Color32::WHITE,
            )
        } else {
            (
                Color32::from_rgb(34, 164, 68),
                Color32::from_rgb(102, 232, 128),
                Color32::from_rgb(16, 86, 34),
                MC_BLACK,
                Color32::WHITE,
            )
        }
    } else if is_hov {
        (
            Color32::from_rgb(88, 96, 114),
            Color32::from_rgb(174, 184, 206),
            Color32::from_rgb(42, 46, 56),
            Color32::WHITE,
            Color32::WHITE,
        )
    } else {
        (
            Color32::from_rgb(62, 68, 82),
            Color32::from_rgb(116, 124, 142),
            Color32::from_rgb(34, 38, 46),
            MC_BLACK,
            Color32::from_rgb(240, 244, 250),
        )
    };

    if tr.glow > 0.05 && enabled {
        let glow_col = if emerald_cta {
            Color32::from_rgba_unmultiplied(110, 255, 148, (tr.glow * tr.alpha * 130.0) as u8)
        } else {
            Color32::from_rgba_unmultiplied(255, 240, 186, (tr.glow * tr.alpha * 110.0) as u8)
        };
        painter.rect_stroke(
            draw_rect.expand(2.0),
            CornerRadius::ZERO,
            Stroke::new(2.0, glow_col),
            StrokeKind::Outside,
        );
    }

    paint_mc_bevel_panel(
        painter,
        draw_rect,
        tr.apply_alpha(fill),
        tr.apply_alpha(light),
        tr.apply_alpha(dark),
        tr.apply_alpha(outer),
    );

    if tr.sheen_t >= -0.25 && tr.sheen_t <= 1.25 && enabled {
        paint_sheen_sweep(painter, draw_rect, tr.sheen_t, tr.alpha);
    }

    let font_sz = (draw_rect.height() * 0.40).clamp(10.5, 18.5);
    if let Some(key) = key_prefix {
        let kb_w = (key.len() as f32 * 7.5 + 10.0).max(22.0);
        let kb_h = (draw_rect.height() * 0.62).clamp(17.0, 24.0);
        let kb_center = pos2(draw_rect.min.x + kb_w * 0.5 + 8.0, draw_rect.center().y);
        paint_keycap_badge_alpha(
            painter,
            kb_center,
            vec2(kb_w, kb_h),
            key,
            if is_hov { Some(MC_GOLD) } else { None },
            tr.alpha,
        );
        let text_cx = (draw_rect.min.x + kb_w + 14.0 + draw_rect.max.x) * 0.5;
        paint_pixel_text(
            painter,
            pos2(text_cx, draw_rect.center().y),
            Align2::CENTER_CENTER,
            label,
            FontId::proportional(font_sz),
            tr.apply_alpha(text_col),
        );
    } else {
        paint_pixel_text(
            painter,
            draw_rect.center(),
            Align2::CENTER_CENTER,
            label,
            FontId::proportional(font_sz),
            tr.apply_alpha(text_col),
        );
    }
}

// ── Sprite Rendering & Crisp Pixel-Vector Fallbacks ──────────────────────────

fn paint_sprite_clipped(
    painter: &egui::Painter,
    atlas: &SurvivorsTextureAtlas,
    key: &str,
    rect: Rect,
    frac_x: f32,
    tint: Color32,
) -> bool {
    let Some(tex) = atlas.get(key) else {
        return false;
    };
    let f = frac_x.clamp(0.0, 1.0);
    if f <= 0.001 {
        return true;
    }
    let clipped_rect = Rect::from_min_size(rect.min, vec2(rect.width() * f, rect.height()));
    let uv = Rect::from_min_max(Pos2::ZERO, pos2(f, 1.0));
    painter.image(tex, clipped_rect, uv, tint);
    true
}

/// Draws a sprite from `atlas.get(key)` if loaded, otherwise renders a crisp recognizable
/// Minecraft pixel-art vector fallback keyed to that exact icon!
fn paint_icon_or_fallback(
    painter: &egui::Painter,
    atlas: &SurvivorsTextureAtlas,
    key: &str,
    rect: Rect,
    tint: Color32,
) {
    if let Some(tex) = atlas.get(key) {
        painter.image(tex, rect, UV_FULL, tint);
        return;
    }
    paint_vector_icon_fallback(painter, key, rect, tint);
}

fn px_rect(base: Rect, gx: f32, gy: f32, gw: f32, gh: f32) -> Rect {
    let sx = base.width() / 16.0;
    let sy = base.height() / 16.0;
    Rect::from_min_size(
        pos2(base.min.x + gx * sx, base.min.y + gy * sy),
        vec2(gw * sx, gh * sy),
    )
}

fn paint_px(painter: &egui::Painter, base: Rect, gx: f32, gy: f32, gw: f32, gh: f32, col: Color32) {
    painter.rect_filled(px_rect(base, gx, gy, gw, gh), CornerRadius::ZERO, col);
}

fn paint_vector_icon_fallback(painter: &egui::Painter, key: &str, r: Rect, tint: Color32) {
    let alpha_mul = |c: Color32| -> Color32 {
        let a = ((c.a() as f32) * (tint.a() as f32 / 255.0))
            .round()
            .clamp(0.0, 255.0) as u8;
        Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), a)
    };

    match key {
        "item:minecraft:diamond_sword" => {
            // Diagonal diamond blade + brown grip + gold guard
            for i in 0..8 {
                let x = 13.0 - i as f32;
                let y = 1.0 + i as f32;
                paint_px(painter, r, x, y, 2.2, 2.2, alpha_mul(Color32::from_rgb(48, 224, 232)));
                paint_px(painter, r, x + 0.3, y, 1.0, 1.0, alpha_mul(Color32::from_rgb(166, 252, 255)));
            }
            paint_px(painter, r, 4.0, 8.0, 4.0, 1.8, alpha_mul(Color32::from_rgb(38, 128, 138)));
            paint_px(painter, r, 5.8, 8.0, 1.8, 4.0, alpha_mul(Color32::from_rgb(38, 128, 138)));
            paint_px(painter, r, 2.0, 11.5, 3.0, 2.6, alpha_mul(Color32::from_rgb(132, 86, 46)));
            paint_px(painter, r, 1.2, 12.6, 2.0, 2.0, alpha_mul(Color32::from_rgb(56, 210, 222)));
        }
        "item:minecraft:mace" => {
            // Heavy Core head + breezy cyan trim + dark oak shaft
            paint_px(painter, r, 7.0, 2.0, 7.0, 6.0, alpha_mul(Color32::from_rgb(92, 98, 112)));
            paint_px(painter, r, 8.0, 3.0, 5.0, 4.0, alpha_mul(Color32::from_rgb(138, 146, 164)));
            paint_px(painter, r, 9.5, 4.0, 2.0, 2.0, alpha_mul(Color32::from_rgb(142, 240, 255)));
            for i in 0..5 {
                paint_px(
                    painter,
                    r,
                    6.0 - i as f32,
                    8.0 + i as f32,
                    2.0,
                    2.0,
                    alpha_mul(Color32::from_rgb(156, 116, 72)),
                );
            }
        }
        "item:minecraft:wind_charge" => {
            let c = r.center();
            let rad = r.width().min(r.height()) * 0.36;
            painter.circle_filled(c, rad, alpha_mul(Color32::from_rgb(206, 238, 252)));
            painter.circle_stroke(
                c,
                rad,
                Stroke::new(2.0, alpha_mul(Color32::from_rgb(112, 178, 222))),
            );
            painter.circle_filled(
                c + vec2(-rad * 0.25, -rad * 0.22),
                rad * 0.36,
                alpha_mul(Color32::WHITE),
            );
            painter.circle_stroke(
                c,
                rad * 0.62,
                Stroke::new(1.5, alpha_mul(Color32::from_rgb(150, 214, 248))),
            );
        }
        "item:minecraft:iron_pickaxe" => {
            paint_px(painter, r, 4.0, 2.0, 8.5, 2.4, alpha_mul(Color32::from_rgb(212, 220, 232)));
            paint_px(painter, r, 11.2, 3.4, 2.4, 7.6, alpha_mul(Color32::from_rgb(184, 194, 210)));
            paint_px(painter, r, 10.0, 2.2, 3.4, 3.4, alpha_mul(Color32::WHITE));
            for i in 0..6 {
                paint_px(
                    painter,
                    r,
                    9.0 - i as f32 * 1.2,
                    5.0 + i as f32 * 1.3,
                    2.0,
                    2.0,
                    alpha_mul(Color32::from_rgb(138, 92, 48)),
                );
            }
        }
        "item:minecraft:bow" => {
            let wood = alpha_mul(Color32::from_rgb(164, 110, 56));
            let string = alpha_mul(Color32::from_rgb(228, 232, 242));
            paint_px(painter, r, 4.0, 2.0, 4.0, 1.8, wood);
            paint_px(painter, r, 8.0, 3.0, 3.0, 2.0, wood);
            paint_px(painter, r, 10.5, 5.0, 2.2, 5.5, wood);
            paint_px(painter, r, 8.0, 10.5, 3.0, 2.0, wood);
            paint_px(painter, r, 4.0, 12.2, 4.0, 1.8, wood);
            painter.line_segment(
                [px_rect(r, 4.5, 3.0, 1.0, 1.0).center(), px_rect(r, 4.5, 13.0, 1.0, 1.0).center()],
                Stroke::new(1.4, string),
            );
            painter.line_segment(
                [px_rect(r, 2.5, 8.0, 1.0, 1.0).center(), px_rect(r, 13.5, 8.0, 1.0, 1.0).center()],
                Stroke::new(1.8, alpha_mul(Color32::from_rgb(245, 224, 168))),
            );
        }
        "item:minecraft:blaze_powder" => {
            paint_px(painter, r, 5.0, 3.0, 6.0, 10.0, alpha_mul(Color32::from_rgb(255, 138, 24)));
            paint_px(painter, r, 3.0, 6.0, 10.0, 5.0, alpha_mul(Color32::from_rgb(255, 178, 36)));
            paint_px(painter, r, 6.0, 5.0, 4.0, 6.0, alpha_mul(Color32::from_rgb(255, 238, 92)));
            paint_px(painter, r, 7.0, 2.0, 2.0, 2.0, alpha_mul(Color32::from_rgb(255, 88, 22)));
        }
        "item:minecraft:sweet_berries" => {
            paint_px(painter, r, 4.0, 2.0, 8.0, 4.0, alpha_mul(Color32::from_rgb(48, 152, 54)));
            paint_px(painter, r, 3.0, 6.0, 4.5, 4.5, alpha_mul(Color32::from_rgb(218, 32, 54)));
            paint_px(painter, r, 8.5, 6.0, 4.5, 4.5, alpha_mul(Color32::from_rgb(198, 24, 48)));
            paint_px(painter, r, 5.8, 9.5, 4.5, 4.5, alpha_mul(Color32::from_rgb(236, 46, 68)));
        }
        "item:minecraft:enchanted_book" => {
            paint_px(painter, r, 2.5, 3.0, 11.0, 10.5, alpha_mul(Color32::from_rgb(118, 52, 186)));
            paint_px(painter, r, 3.5, 4.0, 9.0, 8.5, alpha_mul(Color32::from_rgb(164, 88, 242)));
            paint_px(painter, r, 6.8, 3.0, 2.4, 10.5, alpha_mul(MC_GOLD));
            paint_px(painter, r, 4.0, 5.5, 2.0, 2.0, alpha_mul(Color32::from_rgb(245, 212, 255)));
        }
        "item:minecraft:feather" => {
            for i in 0..7 {
                paint_px(
                    painter,
                    r,
                    11.5 - i as f32 * 1.3,
                    2.0 + i as f32 * 1.5,
                    3.2,
                    2.2,
                    alpha_mul(Color32::from_rgb(242, 244, 248)),
                );
            }
            paint_px(painter, r, 2.0, 12.0, 2.4, 2.4, alpha_mul(Color32::from_rgb(168, 174, 188)));
        }
        "item:minecraft:golden_apple" => {
            paint_px(painter, r, 7.2, 1.8, 1.8, 2.6, alpha_mul(Color32::from_rgb(122, 74, 34)));
            paint_px(painter, r, 9.0, 2.0, 2.5, 1.8, alpha_mul(Color32::from_rgb(66, 192, 62)));
            paint_px(painter, r, 3.2, 4.2, 9.6, 8.6, alpha_mul(Color32::from_rgb(246, 192, 34)));
            paint_px(painter, r, 4.4, 12.2, 7.2, 2.0, alpha_mul(Color32::from_rgb(206, 146, 18)));
            paint_px(painter, r, 5.0, 5.6, 2.4, 2.4, alpha_mul(Color32::from_rgb(255, 248, 168)));
        }
        "item:minecraft:golden_carrot" => {
            paint_px(painter, r, 9.5, 2.0, 4.5, 4.0, alpha_mul(Color32::from_rgb(56, 192, 64)));
            for i in 0..6 {
                let sz = (5.0 - i as f32 * 0.55).max(1.8);
                paint_px(
                    painter,
                    r,
                    8.5 - i as f32 * 1.2,
                    5.0 + i as f32 * 1.4,
                    sz,
                    sz,
                    alpha_mul(Color32::from_rgb(248, 186, 32)),
                );
            }
        }
        "item:minecraft:emerald" => {
            let c = r.center();
            let rx = r.width() * 0.34;
            let ry = r.height() * 0.44;
            let poly = vec![
                pos2(c.x, c.y - ry),
                pos2(c.x + rx, c.y - ry * 0.38),
                pos2(c.x + rx, c.y + ry * 0.38),
                pos2(c.x, c.y + ry),
                pos2(c.x - rx, c.y + ry * 0.38),
                pos2(c.x - rx, c.y - ry * 0.38),
            ];
            painter.add(Shape::convex_polygon(
                poly,
                alpha_mul(Color32::from_rgb(28, 214, 92)),
                Stroke::new(1.5, alpha_mul(Color32::from_rgb(10, 68, 28))),
            ));
            paint_px(painter, r, 6.2, 4.5, 3.2, 4.6, alpha_mul(Color32::from_rgb(142, 255, 174)));
        }
        "item:minecraft:totem_of_undying" => {
            let gold = alpha_mul(Color32::from_rgb(246, 204, 52));
            let gold_dark = alpha_mul(Color32::from_rgb(176, 128, 20));
            let eye = alpha_mul(Color32::from_rgb(46, 232, 92));
            paint_px(painter, r, 4.5, 2.0, 7.0, 5.2, gold);
            paint_px(painter, r, 1.5, 5.6, 13.0, 3.2, gold);
            paint_px(painter, r, 5.0, 8.4, 6.0, 5.6, gold_dark);
            paint_px(painter, r, 5.8, 8.8, 4.4, 4.4, gold);
            paint_px(painter, r, 5.6, 3.6, 1.6, 1.6, eye);
            paint_px(painter, r, 8.8, 3.6, 1.6, 1.6, eye);
        }
        "item:minecraft:ender_pearl" => {
            let c = r.center();
            let rad = r.width().min(r.height()) * 0.38;
            painter.circle_filled(c, rad, alpha_mul(Color32::from_rgb(14, 72, 68)));
            painter.circle_filled(c, rad * 0.68, alpha_mul(Color32::from_rgb(32, 162, 148)));
            painter.circle_filled(
                c + vec2(-rad * 0.22, -rad * 0.22),
                rad * 0.28,
                alpha_mul(Color32::from_rgb(148, 255, 232)),
            );
            painter.circle_stroke(c, rad, Stroke::new(1.4, alpha_mul(MC_BLACK)));
        }
        "item:minecraft:clock_00" => {
            let c = r.center();
            let rad = r.width().min(r.height()) * 0.42;
            painter.circle_filled(c, rad, alpha_mul(MC_GOLD));
            painter.circle_filled(c, rad * 0.72, alpha_mul(Color32::from_rgb(76, 152, 238)));
            painter.circle_filled(
                pos2(c.x, c.y - rad * 0.26),
                rad * 0.26,
                alpha_mul(Color32::from_rgb(255, 240, 112)),
            );
            painter.circle_stroke(c, rad, Stroke::new(1.5, alpha_mul(Color32::from_rgb(92, 58, 12))));
        }
        "survivors:icon_giant_glove" => {
            paint_px(painter, r, 3.0, 2.5, 10.0, 8.2, alpha_mul(Color32::from_rgb(218, 42, 46)));
            paint_px(painter, r, 1.8, 6.0, 3.2, 4.2, alpha_mul(Color32::from_rgb(186, 28, 34)));
            paint_px(painter, r, 4.5, 4.0, 7.0, 2.2, alpha_mul(Color32::from_rgb(255, 118, 112)));
            paint_px(painter, r, 4.2, 10.8, 7.6, 3.2, alpha_mul(MC_GOLD));
        }
        "survivors:icon_card_deck" => {
            paint_px(painter, r, 2.0, 4.0, 6.2, 9.2, alpha_mul(Color32::from_rgb(218, 224, 236)));
            paint_px(painter, r, 5.0, 2.5, 6.6, 9.8, alpha_mul(Color32::WHITE));
            paint_px(painter, r, 8.2, 4.2, 6.0, 9.0, alpha_mul(Color32::from_rgb(245, 228, 178)));
            paint_px(painter, r, 7.2, 6.0, 2.4, 2.4, alpha_mul(MC_CRIMSON));
            paint_px(painter, r, 10.2, 7.4, 2.2, 2.2, alpha_mul(Color32::from_rgb(44, 122, 240)));
        }
        "survivors:icon_abyss_chains" => {
            let col = alpha_mul(Color32::from_rgb(174, 86, 255));
            let hi = alpha_mul(Color32::from_rgb(228, 186, 255));
            painter.rect_stroke(px_rect(r, 2.2, 2.2, 6.2, 6.2), CornerRadius::ZERO, Stroke::new(2.2, col), StrokeKind::Inside);
            painter.rect_stroke(px_rect(r, 7.2, 7.2, 6.4, 6.4), CornerRadius::ZERO, Stroke::new(2.2, col), StrokeKind::Inside);
            paint_px(painter, r, 6.2, 6.2, 3.4, 3.4, hi);
        }
        "survivors:icon_crit_blade" => {
            for i in 0..7 {
                paint_px(
                    painter,
                    r,
                    12.0 - i as f32 * 1.4,
                    2.0 + i as f32 * 1.4,
                    2.6,
                    2.6,
                    alpha_mul(Color32::from_rgb(255, 86, 72)),
                );
            }
            paint_px(painter, r, 5.5, 5.5, 5.0, 1.8, alpha_mul(MC_GOLD));
            paint_px(painter, r, 7.2, 3.8, 1.8, 5.0, alpha_mul(MC_GOLD));
        }
        "survivors:icon_jump_boost" => {
            paint_px(painter, r, 4.5, 9.0, 7.5, 4.8, alpha_mul(Color32::from_rgb(76, 228, 118)));
            paint_px(painter, r, 4.5, 6.2, 4.2, 4.0, alpha_mul(Color32::from_rgb(48, 182, 86)));
            paint_px(painter, r, 6.5, 2.0, 3.0, 2.0, alpha_mul(Color32::from_rgb(168, 255, 188)));
            paint_px(painter, r, 5.0, 4.0, 6.0, 1.6, alpha_mul(Color32::from_rgb(168, 255, 188)));
        }
        "survivors:icon_defense_shield" => {
            let c = r.center();
            let w = r.width() * 0.36;
            let h = r.height() * 0.42;
            let poly = vec![
                pos2(c.x - w, c.y - h),
                pos2(c.x + w, c.y - h),
                pos2(c.x + w, c.y + h * 0.15),
                pos2(c.x, c.y + h),
                pos2(c.x - w, c.y + h * 0.15),
            ];
            painter.add(Shape::convex_polygon(
                poly,
                alpha_mul(Color32::from_rgb(92, 178, 232)),
                Stroke::new(2.0, alpha_mul(Color32::from_rgb(218, 226, 240))),
            ));
            paint_px(painter, r, 7.2, 4.2, 1.6, 7.2, alpha_mul(Color32::WHITE));
            paint_px(painter, r, 5.0, 6.5, 6.0, 1.6, alpha_mul(Color32::WHITE));
        }
        "survivors:icon_attack_speed" => {
            paint_px(painter, r, 7.5, 1.5, 4.5, 5.0, alpha_mul(Color32::from_rgb(255, 226, 62)));
            paint_px(painter, r, 4.5, 6.0, 7.0, 3.0, alpha_mul(Color32::from_rgb(255, 192, 34)));
            paint_px(painter, r, 5.0, 9.0, 4.5, 5.2, alpha_mul(Color32::from_rgb(255, 238, 128)));
        }
        "survivors:icon_magnet_xp" => {
            paint_px(painter, r, 3.0, 3.0, 2.8, 8.8, alpha_mul(MC_CRIMSON));
            paint_px(painter, r, 10.2, 3.0, 2.8, 8.8, alpha_mul(MC_CRIMSON));
            paint_px(painter, r, 3.0, 10.0, 10.0, 3.0, alpha_mul(MC_CRIMSON));
            paint_px(painter, r, 3.0, 2.6, 2.8, 2.4, alpha_mul(Color32::from_rgb(220, 228, 238)));
            paint_px(painter, r, 10.2, 2.6, 2.8, 2.4, alpha_mul(Color32::from_rgb(220, 228, 238)));
            paint_px(painter, r, 6.8, 4.8, 2.4, 2.4, alpha_mul(MC_XP_LIME));
        }
        "survivors:icon_skull_kills" => {
            paint_px(painter, r, 3.0, 2.2, 10.0, 9.2, alpha_mul(Color32::from_rgb(232, 236, 244)));
            paint_px(painter, r, 4.6, 11.0, 6.8, 2.6, alpha_mul(Color32::from_rgb(206, 212, 224)));
            paint_px(painter, r, 4.8, 5.8, 2.2, 2.2, alpha_mul(MC_BLACK));
            paint_px(painter, r, 9.0, 5.8, 2.2, 2.2, alpha_mul(MC_BLACK));
            paint_px(painter, r, 7.2, 8.6, 1.6, 1.4, alpha_mul(Color32::from_rgb(76, 82, 92)));
        }
        k if k.contains("helmet") => {
            let c = armor_key_color(k, tint);
            paint_px(painter, r, 3.0, 3.2, 10.0, 5.0, c);
            paint_px(painter, r, 3.0, 8.0, 3.0, 4.2, c);
            paint_px(painter, r, 10.0, 8.0, 3.0, 4.2, c);
            paint_px(painter, r, 4.5, 4.4, 4.5, 1.8, alpha_mul(Color32::from_rgba_unmultiplied(255, 255, 255, 110)));
        }
        k if k.contains("chestplate") => {
            let c = armor_key_color(k, tint);
            paint_px(painter, r, 2.2, 2.6, 11.6, 4.4, c);
            paint_px(painter, r, 4.0, 6.6, 8.0, 6.8, c);
            paint_px(painter, r, 6.2, 2.6, 3.6, 2.2, alpha_mul(MC_SLOT_BG));
        }
        k if k.contains("leggings") => {
            let c = armor_key_color(k, tint);
            paint_px(painter, r, 3.6, 2.6, 8.8, 3.6, c);
            paint_px(painter, r, 3.6, 6.0, 3.8, 7.8, c);
            paint_px(painter, r, 8.6, 6.0, 3.8, 7.8, c);
        }
        k if k.contains("boots") => {
            let c = armor_key_color(k, tint);
            paint_px(painter, r, 2.2, 6.8, 4.6, 6.4, c);
            paint_px(painter, r, 9.2, 6.8, 4.6, 6.4, c);
            paint_px(painter, r, 1.8, 10.6, 5.2, 2.6, c);
            paint_px(painter, r, 9.0, 10.6, 5.2, 2.6, c);
        }
        "survivors:chest_icon" => {
            paint_px(painter, r, 2.2, 3.2, 11.6, 9.8, alpha_mul(Color32::from_rgb(164, 104, 44)));
            paint_px(painter, r, 2.2, 7.2, 11.6, 1.6, alpha_mul(MC_BLACK));
            paint_px(painter, r, 6.8, 6.6, 2.4, 3.4, alpha_mul(MC_GOLD));
            painter.rect_stroke(px_rect(r, 2.2, 3.2, 11.6, 9.8), CornerRadius::ZERO, Stroke::new(1.5, alpha_mul(MC_BLACK)), StrokeKind::Inside);
        }
        _ => {
            // Crisp fallback diamond emblem
            paint_px(painter, r, 4.0, 4.0, 8.0, 8.0, alpha_mul(MC_GOLD));
            paint_px(painter, r, 6.0, 6.0, 4.0, 4.0, alpha_mul(Color32::WHITE));
        }
    }
}

fn armor_key_color(key: &str, tint: Color32) -> Color32 {
    let base = if key.contains("diamond") {
        Color32::from_rgb(64, 226, 236)
    } else if key.contains("golden") {
        Color32::from_rgb(248, 206, 68)
    } else if key.contains("netherite") {
        Color32::from_rgb(112, 92, 116)
    } else if tint != Color32::WHITE {
        tint
    } else {
        Color32::from_rgb(212, 220, 232)
    };
    let a = ((base.a() as f32) * (tint.a() as f32 / 255.0))
        .round()
        .clamp(0.0, 255.0) as u8;
    Color32::from_rgba_unmultiplied(base.r(), base.g(), base.b(), a)
}

/// Crisp 8x8 blocky Minecraft face portrait for the 6 playable Survivors heroes.
fn paint_hero_face(painter: &egui::Painter, rect: Rect, skin_id: &str) {
    let (hair, skin, eye, shirt) = match skin_id {
        "steve" => (
            Color32::from_rgb(66, 44, 26),
            Color32::from_rgb(198, 148, 114),
            Color32::from_rgb(72, 56, 152),
            Color32::from_rgb(44, 168, 184),
        ),
        "alex" => (
            Color32::from_rgb(212, 116, 48),
            Color32::from_rgb(234, 190, 156),
            Color32::from_rgb(62, 146, 62),
            Color32::from_rgb(92, 168, 64),
        ),
        "kai" => (
            Color32::from_rgb(42, 34, 48),
            Color32::from_rgb(220, 174, 136),
            Color32::from_rgb(56, 128, 212),
            Color32::from_rgb(172, 182, 196),
        ),
        "ari" => (
            Color32::from_rgb(186, 62, 36),
            Color32::from_rgb(216, 168, 128),
            Color32::from_rgb(232, 124, 34),
            Color32::from_rgb(212, 86, 42),
        ),
        "noor" => (
            Color32::from_rgb(38, 28, 32),
            Color32::from_rgb(168, 114, 82),
            Color32::from_rgb(174, 84, 245),
            Color32::from_rgb(122, 56, 186),
        ),
        _ => (
            // zuri
            Color32::from_rgb(34, 24, 22),
            Color32::from_rgb(138, 86, 56),
            Color32::from_rgb(42, 196, 98),
            Color32::from_rgb(224, 172, 48),
        ),
    };
    painter.rect_filled(rect, CornerRadius::ZERO, skin);
    let cell = rect.width() / 8.0;
    let put = |cx: f32, cy: f32, cw: f32, ch: f32, col: Color32| {
        painter.rect_filled(
            Rect::from_min_size(
                pos2(rect.min.x + cx * cell, rect.min.y + cy * cell),
                vec2(cw * cell, ch * cell),
            ),
            CornerRadius::ZERO,
            col,
        );
    };
    put(0.0, 0.0, 8.0, 2.2, hair);
    put(0.0, 2.0, 1.0, 1.2, hair);
    put(7.0, 2.0, 1.0, 1.2, hair);
    // Eyes (white sclera + colored pupil)
    put(1.0, 4.0, 1.0, 1.0, Color32::WHITE);
    put(2.0, 4.0, 1.0, 1.0, eye);
    put(5.0, 4.0, 1.0, 1.0, eye);
    put(6.0, 4.0, 1.0, 1.0, Color32::WHITE);
    // Mouth & collar hint
    put(3.0, 5.5, 2.0, 1.0, Color32::from_rgb(128, 76, 58));
    put(0.0, 7.0, 8.0, 1.0, shirt);
    painter.rect_stroke(rect, CornerRadius::ZERO, Stroke::new(1.5, MC_BLACK), StrokeKind::Inside);
}

// ── Classic Minecraft HUD Sprite Icons (Hearts, Armor, Food, XP, Boss Bar) ───

fn paint_mc_heart(
    painter: &egui::Painter,
    atlas: &SurvivorsTextureAtlas,
    rect: Rect,
    state: u8, // 0 = empty, 1 = half, 2 = full
    absorbing: bool,
    flash_white: bool,
) {
    let bg_tint = if flash_white {
        Color32::from_rgb(255, 232, 232)
    } else {
        Color32::WHITE
    };
    let drew_bg = atlas.get("hud:heart_container").is_some();
    if let Some(tex) = atlas.get("hud:heart_container") {
        painter.image(tex, rect, UV_FULL, bg_tint);
    }

    let fg_key = match (absorbing, state) {
        (false, 2) => Some("hud:heart_full"),
        (false, 1) => Some("hud:heart_half"),
        (true, 2) => Some("hud:heart_absorbing_full"),
        (true, 1) => Some("hud:heart_absorbing_half"),
        _ => None,
    };

    if let Some(key) = fg_key
        && let Some(tex) = atlas.get(key)
    {
        painter.image(tex, rect, UV_FULL, Color32::WHITE);
        return;
    }
    if drew_bg && state == 0 {
        return;
    }

    // Crisp 9x9 Minecraft pixel-heart vector fallback
    let outline = if flash_white { Color32::WHITE } else { MC_BLACK };
    let container = Color32::from_rgb(44, 18, 22);
    let fill = if absorbing {
        Color32::from_rgb(248, 206, 40)
    } else {
        Color32::from_rgb(228, 32, 44)
    };
    let glint = if absorbing {
        Color32::from_rgb(255, 250, 186)
    } else {
        Color32::from_rgb(255, 168, 168)
    };

    // Outline silhouette
    paint_px(painter, rect, 2.0, 2.0, 5.0, 5.0, outline);
    paint_px(painter, rect, 9.0, 2.0, 5.0, 5.0, outline);
    paint_px(painter, rect, 1.0, 4.0, 14.0, 4.5, outline);
    paint_px(painter, rect, 3.0, 8.0, 10.0, 3.0, outline);
    paint_px(painter, rect, 5.0, 11.0, 6.0, 2.2, outline);
    paint_px(painter, rect, 7.0, 13.0, 2.0, 1.6, outline);

    // Interior empty dark heart
    paint_px(painter, rect, 3.0, 3.4, 3.6, 3.6, container);
    paint_px(painter, rect, 9.4, 3.4, 3.6, 3.6, container);
    paint_px(painter, rect, 2.4, 5.0, 11.2, 3.0, container);
    paint_px(painter, rect, 4.2, 8.0, 7.6, 2.4, container);
    paint_px(painter, rect, 6.0, 10.4, 4.0, 2.0, container);

    if state >= 1 {
        // Left half
        paint_px(painter, rect, 3.0, 3.4, 3.6, 3.6, fill);
        paint_px(painter, rect, 2.4, 5.0, 5.6, 3.0, fill);
        paint_px(painter, rect, 4.2, 8.0, 3.8, 2.4, fill);
        paint_px(painter, rect, 6.0, 10.4, 2.0, 2.0, fill);
        paint_px(painter, rect, 3.4, 4.2, 1.8, 1.8, glint);
    }
    if state >= 2 {
        // Right half
        paint_px(painter, rect, 9.4, 3.4, 3.6, 3.6, fill);
        paint_px(painter, rect, 8.0, 5.0, 5.6, 3.0, fill);
        paint_px(painter, rect, 8.0, 8.0, 3.8, 2.4, fill);
        paint_px(painter, rect, 8.0, 10.4, 2.0, 2.0, fill);
    }
}

fn paint_mc_armor_pip(
    painter: &egui::Painter,
    atlas: &SurvivorsTextureAtlas,
    rect: Rect,
    state: u8, // 0 = empty, 1 = half, 2 = full
) {
    let key = match state {
        2 => "hud:armor_full",
        1 => "hud:armor_half",
        _ => "hud:armor_empty",
    };
    if let Some(tex) = atlas.get(key) {
        painter.image(tex, rect, UV_FULL, Color32::WHITE);
        return;
    }

    // Crisp Minecraft chestplate pip fallback
    let empty_col = Color32::from_rgb(56, 62, 74);
    let full_col = Color32::from_rgb(206, 214, 228);
    paint_px(painter, rect, 1.5, 2.0, 13.0, 5.0, MC_BLACK);
    paint_px(painter, rect, 3.5, 6.5, 9.0, 7.5, MC_BLACK);
    paint_px(painter, rect, 2.5, 3.0, 11.0, 3.5, empty_col);
    paint_px(painter, rect, 4.5, 6.5, 7.0, 6.0, empty_col);
    if state >= 1 {
        paint_px(painter, rect, 2.5, 3.0, 5.5, 3.5, full_col);
        paint_px(painter, rect, 4.5, 6.5, 3.5, 6.0, full_col);
    }
    if state >= 2 {
        paint_px(painter, rect, 8.0, 3.0, 5.5, 3.5, full_col);
        paint_px(painter, rect, 8.0, 6.5, 3.5, 6.0, full_col);
    }
}

fn paint_mc_food_pip(
    painter: &egui::Painter,
    atlas: &SurvivorsTextureAtlas,
    rect: Rect,
    state: u8, // 0 = empty, 1 = half, 2 = full
) {
    let key = match state {
        2 => "hud:food_full",
        1 => "hud:food_half",
        _ => "hud:food_empty",
    };
    if let Some(tex) = atlas.get(key) {
        painter.image(tex, rect, UV_FULL, Color32::WHITE);
        return;
    }

    // Crisp Minecraft drumstick fallback
    let bone = Color32::from_rgb(232, 224, 206);
    let meat_empty = Color32::from_rgb(66, 46, 38);
    let meat = Color32::from_rgb(198, 108, 48);
    let meat_hi = Color32::from_rgb(236, 152, 82);
    paint_px(painter, rect, 2.0, 2.0, 9.0, 9.0, MC_BLACK);
    paint_px(painter, rect, 10.0, 9.5, 4.2, 4.2, bone);
    paint_px(painter, rect, 3.0, 3.0, 7.0, 7.0, meat_empty);
    if state >= 1 {
        paint_px(painter, rect, 3.0, 3.0, 3.8, 7.0, meat);
        paint_px(painter, rect, 3.8, 3.8, 2.0, 2.0, meat_hi);
    }
    if state >= 2 {
        paint_px(painter, rect, 6.6, 3.0, 3.4, 7.0, meat);
    }
}

fn paint_mc_xp_bar(
    painter: &egui::Painter,
    atlas: &SurvivorsTextureAtlas,
    rect: Rect,
    frac: f32,
) {
    let f = frac.clamp(0.0, 1.0);
    let bg_ok = paint_sprite_clipped(painter, atlas, "hud:xp_bg", rect, 1.0, Color32::WHITE);
    let fg_ok = paint_sprite_clipped(painter, atlas, "hud:xp_progress", rect, f, Color32::WHITE);
    if bg_ok && fg_ok {
        return;
    }

    // Crisp authentic Minecraft 18-segment green XP bar fallback
    painter.rect_filled(rect, CornerRadius::ZERO, Color32::from_rgb(22, 30, 18));
    if f > 0.001 {
        let fill_r = Rect::from_min_size(rect.min, vec2(rect.width() * f, rect.height()));
        painter.rect_filled(fill_r, CornerRadius::ZERO, Color32::from_rgb(104, 222, 42));
        painter.rect_filled(
            Rect::from_min_size(fill_r.min, vec2(fill_r.width(), (fill_r.height() * 0.35).max(1.5))),
            CornerRadius::ZERO,
            Color32::from_rgb(164, 255, 92),
        );
    }
    // Classic Minecraft notch dividers
    for i in 1..18 {
        let x = rect.min.x + (i as f32 / 18.0) * rect.width();
        painter.line_segment(
            [pos2(x, rect.min.y + 1.0), pos2(x, rect.max.y - 1.0)],
            Stroke::new(1.0, Color32::from_rgba_unmultiplied(10, 14, 10, 130)),
        );
    }
    painter.rect_stroke(rect, CornerRadius::ZERO, Stroke::new(1.5, MC_BLACK), StrokeKind::Inside);
}

fn paint_mc_boss_bar(
    painter: &egui::Painter,
    atlas: &SurvivorsTextureAtlas,
    rect: Rect,
    frac: f32,
) {
    let f = frac.clamp(0.0, 1.0);
    let bg_ok = paint_sprite_clipped(painter, atlas, "hud:boss_pink_bg", rect, 1.0, Color32::WHITE);
    let fg_ok =
        paint_sprite_clipped(painter, atlas, "hud:boss_pink_progress", rect, f, Color32::WHITE);
    if bg_ok && fg_ok {
        return;
    }

    painter.rect_filled(rect, CornerRadius::ZERO, Color32::from_rgb(44, 14, 54));
    if f > 0.001 {
        let fill_r = Rect::from_min_size(rect.min, vec2(rect.width() * f, rect.height()));
        painter.rect_filled(fill_r, CornerRadius::ZERO, MC_BOSS_MAGENTA);
        painter.rect_filled(
            Rect::from_min_size(fill_r.min, vec2(fill_r.width(), (fill_r.height() * 0.35).max(2.0))),
            CornerRadius::ZERO,
            Color32::from_rgb(246, 138, 255),
        );
    }
    for i in 1..10 {
        let x = rect.min.x + (i as f32 / 10.0) * rect.width();
        painter.line_segment(
            [pos2(x, rect.min.y + 1.0), pos2(x, rect.max.y - 1.0)],
            Stroke::new(1.0, Color32::from_rgba_unmultiplied(18, 8, 24, 150)),
        );
    }
    painter.rect_stroke(rect, CornerRadius::ZERO, Stroke::new(1.8, MC_BLACK), StrokeKind::Inside);
}

// ── Live Square Top-Down Overworld Biome Minimap ─────────────────────────────

fn minimap_tile_color(kind: OverworldTileKind, checker: bool) -> Color32 {
    match kind {
        OverworldTileKind::Grass => {
            if checker {
                Color32::from_rgb(92, 168, 62)
            } else {
                Color32::from_rgb(84, 156, 56)
            }
        }
        OverworldTileKind::ForestTree => Color32::from_rgb(42, 98, 40),
        OverworldTileKind::CherryGrove => {
            if checker {
                Color32::from_rgb(242, 156, 194)
            } else {
                Color32::from_rgb(228, 136, 178)
            }
        }
        OverworldTileKind::Water => {
            if checker {
                Color32::from_rgb(56, 152, 232)
            } else {
                Color32::from_rgb(48, 138, 218)
            }
        }
        OverworldTileKind::Sand => Color32::from_rgb(224, 206, 142),
        OverworldTileKind::DirtPath => Color32::from_rgb(180, 140, 84),
        OverworldTileKind::StoneShrine => Color32::from_rgb(156, 164, 178),
        OverworldTileKind::Campfire => Color32::from_rgb(255, 128, 26),
    }
}

fn paint_survivors_minimap(
    painter: &egui::Painter,
    map_rect: Rect,
    eng: &SurvivorsEngine,
    s: f32,
) {
    paint_mc_bevel_panel(
        painter,
        map_rect.expand(3.0),
        Color32::from_rgb(16, 18, 24),
        Color32::from_rgb(94, 102, 118),
        Color32::from_rgb(24, 27, 34),
        MC_BLACK,
    );

    let size = eng.minimap_size;
    if size > 0 && eng.minimap_grid.len() >= size * size {
        let cell_w = map_rect.width() / size as f32;
        let cell_h = map_rect.height() / size as f32;
        // Merge horizontal runs of identical tiles per row for crisp 120 FPS performance
        for row in 0..size {
            let row_offset = row * size;
            let y0 = map_rect.min.y + row as f32 * cell_h;
            let y1 = map_rect.min.y + (row + 1) as f32 * cell_h + 0.35;
            let mut col = 0;
            while col < size {
                let tile = eng.minimap_grid[row_offset + col];
                let start_col = col;
                col += 1;
                while col < size && eng.minimap_grid[row_offset + col] == tile {
                    col += 1;
                }
                let x0 = map_rect.min.x + start_col as f32 * cell_w;
                let x1 = map_rect.min.x + col as f32 * cell_w + 0.35;
                let col_rgb = minimap_tile_color(tile, (row + start_col) % 2 == 0);
                painter.rect_filled(
                    Rect::from_min_max(pos2(x0, y0), pos2(x1, y1)),
                    CornerRadius::ZERO,
                    col_rgb,
                );
            }
        }
    } else {
        painter.rect_filled(map_rect, CornerRadius::ZERO, Color32::from_rgb(84, 156, 56));
    }

    let ox = eng.origin.x as f32;
    let oz = eng.origin.z as f32;
    let span = (SURVIVORS_ARENA_HALF_EXTENT as f32 * 2.0).max(1.0);
    let to_map = |wx: f32, wz: f32| -> Pos2 {
        let nx = ((wx - ox) / span + 0.5).clamp(0.03, 0.97);
        let nz = ((wz - oz) / span + 0.5).clamp(0.03, 0.97);
        pos2(
            map_rect.min.x + nx * map_rect.width(),
            map_rect.min.y + nz * map_rect.height(),
        )
    };

    // Unopened Treasure Chests — bright gold diamonds
    for chest in &eng.chests {
        if chest.opened {
            continue;
        }
        let p = to_map(chest.pos.x, chest.pos.z);
        let r = 3.6 * s;
        let dia = vec![
            pos2(p.x, p.y - r),
            pos2(p.x + r, p.y),
            pos2(p.x, p.y + r),
            pos2(p.x - r, p.y),
        ];
        painter.add(Shape::convex_polygon(
            dia,
            MC_GOLD,
            Stroke::new(1.0, MC_BLACK),
        ));
    }

    // Enemies — red dots + bright pulsing purple star for Champions
    for enemy in &eng.enemies {
        if !enemy.alive {
            continue;
        }
        let p = to_map(enemy.pos.x, enemy.pos.z);
        if enemy.kind.is_champion() {
            let pulse = (5.0 + (eng.elapsed_s * 5.5).sin() * 1.0) * s;
            let outer = vec![
                pos2(p.x, p.y - pulse),
                pos2(p.x + pulse, p.y),
                pos2(p.x, p.y + pulse),
                pos2(p.x - pulse, p.y),
            ];
            painter.add(Shape::convex_polygon(
                outer,
                MC_BOSS_MAGENTA,
                Stroke::new(1.4, Color32::WHITE),
            ));
            let diag = pulse * 0.72;
            painter.line_segment(
                [pos2(p.x - diag, p.y - diag), pos2(p.x + diag, p.y + diag)],
                Stroke::new(1.4, Color32::WHITE),
            );
            painter.line_segment(
                [pos2(p.x + diag, p.y - diag), pos2(p.x - diag, p.y + diag)],
                Stroke::new(1.4, Color32::WHITE),
            );
        } else {
            painter.circle_filled(p, (2.1 * s).max(1.5), Color32::from_rgb(240, 48, 48));
        }
    }

    // Companion Fox — cyan dot
    if eng.fox.active {
        let fp = to_map(eng.fox.pos.x, eng.fox.pos.z);
        painter.circle_filled(fp, 2.8 * s, Color32::from_rgb(56, 238, 255));
        painter.circle_stroke(fp, 2.8 * s, Stroke::new(1.0, MC_BLACK));
    }

    // Player — crisp white directional arrow
    let pp = to_map(eng.player_pos.x, eng.player_pos.z);
    let yaw_rad = eng.player_yaw_deg.to_radians();
    let fwd = vec2(-yaw_rad.sin(), yaw_rad.cos());
    let right = vec2(fwd.y, -fwd.x);
    let tip = pp + fwd * (5.8 * s);
    let left_tail = pp - fwd * (3.6 * s) - right * (3.8 * s);
    let right_tail = pp - fwd * (3.6 * s) + right * (3.8 * s);
    painter.add(Shape::convex_polygon(
        vec![tip, right_tail, left_tail],
        Color32::WHITE,
        Stroke::new(1.3, MC_BLACK),
    ));

    // Crisp N / E / S / W compass letters on borders
    let cfont = FontId::monospace((9.5 * s).clamp(8.0, 11.5));
    paint_outlined_text(
        painter,
        pos2(map_rect.center().x, map_rect.min.y + 1.0),
        Align2::CENTER_CENTER,
        "N",
        cfont.clone(),
        Color32::from_rgb(255, 224, 96),
    );
    paint_outlined_text(
        painter,
        pos2(map_rect.center().x, map_rect.max.y - 1.0),
        Align2::CENTER_CENTER,
        "S",
        cfont.clone(),
        Color32::WHITE,
    );
    paint_outlined_text(
        painter,
        pos2(map_rect.max.x - 1.0, map_rect.center().y),
        Align2::CENTER_CENTER,
        "E",
        cfont.clone(),
        Color32::WHITE,
    );
    paint_outlined_text(
        painter,
        pos2(map_rect.min.x + 1.0, map_rect.center().y),
        Align2::CENTER_CENTER,
        "W",
        cfont,
        Color32::WHITE,
    );
}

// ── Totem of Undying Center-Screen Pop Animation ─────────────────────────────

fn paint_totem_pop_animation(
    painter: &egui::Painter,
    rect: Rect,
    eng: &SurvivorsEngine,
    atlas: &SurvivorsTextureAtlas,
    s: f32,
) {
    let t = (1.0 - (eng.totem_pop_timer / 1.45).clamp(0.0, 1.0)).clamp(0.0, 1.0);
    let pop_scale = if t < 0.22 {
        0.35 + (t / 0.22) * 1.05
    } else if t < 0.45 {
        1.40 - ((t - 0.22) / 0.23) * 0.32
    } else {
        1.08 - ((t - 0.45) / 0.55) * 0.16
    };
    let alpha_f = if t > 0.72 {
        (1.0 - (t - 0.72) / 0.28).clamp(0.0, 1.0)
    } else {
        1.0
    };
    let alpha = (alpha_f * 255.0).round() as u8;
    let center = rect.center();

    // Subtle golden-emerald pixel flash ring
    if t < 0.35 {
        let flash_a = ((1.0 - t / 0.35) * 72.0).round() as u8;
        painter.rect_filled(
            rect,
            CornerRadius::ZERO,
            Color32::from_rgba_unmultiplied(255, 224, 92, flash_a),
        );
    }

    // 16 radiating green & golden pixel sparkles
    for i in 0..16 {
        let angle = (i as f32 / 16.0) * std::f32::consts::TAU + t * 2.1;
        let dist = (38.0 + t * 150.0 + ((i % 3) as f32) * 16.0) * s;
        let p = center + vec2(angle.cos() * dist, angle.sin() * dist);
        let sz = ((10.0 - t * 4.5) * s).max(3.0);
        let col = if i % 2 == 0 {
            Color32::from_rgba_unmultiplied(76, 255, 108, alpha)
        } else {
            Color32::from_rgba_unmultiplied(255, 218, 64, alpha)
        };
        let spark_r = Rect::from_center_size(p, vec2(sz, sz));
        painter.rect_filled(spark_r, CornerRadius::ZERO, col);
        painter.rect_stroke(
            spark_r,
            CornerRadius::ZERO,
            Stroke::new(1.0, Color32::from_rgba_unmultiplied(12, 16, 12, alpha)),
            StrokeKind::Inside,
        );
    }

    // Animated bobbing/scaling Totem of Undying sprite
    let wobble_x = (t * 20.0).sin() * 8.0 * (1.0 - t) * s;
    let wobble_y = -(t * 14.0).sin().abs() * 10.0 * (1.0 - t) * s;
    let side = 136.0 * s * pop_scale;
    let totem_rect = Rect::from_center_size(center + vec2(wobble_x, wobble_y), vec2(side, side));
    paint_icon_or_fallback(
        painter,
        atlas,
        "item:minecraft:totem_of_undying",
        totem_rect,
        Color32::from_rgba_unmultiplied(255, 255, 255, alpha),
    );

    paint_outlined_text(
        painter,
        pos2(center.x, totem_rect.max.y + 14.0 * s),
        Align2::CENTER_CENTER,
        "TOTEM OF UNDYING!",
        FontId::proportional((20.0 * s).clamp(14.0, 24.0)),
        Color32::from_rgba_unmultiplied(255, 220, 68, alpha),
    );
}

// ── Shared Reactive Rarity Upgrade Card Painter (Level-Up & Chest Reveal) ────

fn paint_chest_golden_rays(
    painter: &egui::Painter,
    center: Pos2,
    radius: f32,
    time_s: f32,
    alpha: f32,
) {
    if alpha <= 0.02 || radius <= 4.0 {
        return;
    }
    // Warm golden ambient halo behind the chest card
    painter.circle_filled(
        center,
        radius * 0.62,
        Color32::from_rgba_unmultiplied(255, 210, 72, (alpha * 42.0) as u8),
    );
    painter.circle_filled(
        center,
        radius * 0.38,
        Color32::from_rgba_unmultiplied(255, 240, 150, (alpha * 56.0) as u8),
    );

    // 12 rotating golden sunburst rays radiating cleanly from the chest card center
    let ray_count = 12usize;
    let rot_offset = time_s * 0.42;
    for i in 0..ray_count {
        let base_ang = (i as f32 / ray_count as f32) * std::f32::consts::TAU + rot_offset;
        let half_spread = if i % 2 == 0 { 0.13 } else { 0.085 };
        let pulse = 0.88 + 0.12 * (time_s * 3.2 + i as f32 * 0.9).sin();
        let len = radius * if i % 2 == 0 { 1.15 } else { 0.88 } * pulse;
        let p1 = center + vec2((base_ang - half_spread).cos() * len, (base_ang - half_spread).sin() * len);
        let p2 = center + vec2((base_ang + half_spread).cos() * len, (base_ang + half_spread).sin() * len);
        let ray_alpha = ((if i % 2 == 0 { 52.0 } else { 32.0 }) * alpha * pulse).clamp(0.0, 96.0) as u8;
        let col = if i % 2 == 0 {
            Color32::from_rgba_unmultiplied(255, 224, 96, ray_alpha)
        } else {
            Color32::from_rgba_unmultiplied(255, 248, 186, ray_alpha)
        };
        painter.add(Shape::convex_polygon(vec![center, p1, p2], col, Stroke::NONE));
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_upgrade_card_reactive(
    painter: &egui::Painter,
    draw_rect: Rect,
    card: &UpgradeCard,
    atlas: &SurvivorsTextureAtlas,
    highlighted: bool,
    tr: UiTransform2D,
    sparkle_phase: Option<f32>,
    burst_time_s: f32,
    s: f32,
) {
    if tr.alpha <= 0.02 || !draw_rect.is_positive() {
        return;
    }
    let pal = card_palette(card.rarity);
    let a = tr.alpha.clamp(0.0, 1.0);
    let sc = ((tr.scale.x.abs() + tr.scale.y.abs()) * 0.5).clamp(0.45, 1.35);
    let card_s = s * sc;

    // Glowing white/gold outer aura on hover & selection!
    if tr.glow > 0.04 {
        let g = tr.glow * a;
        painter.rect_stroke(
            draw_rect.expand(5.5 * s),
            CornerRadius::ZERO,
            Stroke::new(3.5, Color32::from_rgba_unmultiplied(255, 218, 84, (g * 92.0) as u8)),
            StrokeKind::Outside,
        );
        painter.rect_stroke(
            draw_rect.expand(2.5 * s),
            CornerRadius::ZERO,
            Stroke::new(2.2, Color32::from_rgba_unmultiplied(255, 250, 220, (g * 190.0) as u8)),
            StrokeKind::Outside,
        );
    }

    // Crisp drop shadow behind card (lifts farther away as card hovers higher!)
    let shadow_off = if highlighted {
        vec2(6.0 * s, 9.0 * s)
    } else {
        vec2(4.0 * s, 5.0 * s)
    };
    painter.rect_filled(
        draw_rect.translate(shadow_off),
        CornerRadius::ZERO,
        Color32::from_rgba_unmultiplied(0, 0, 0, (150.0 * a) as u8),
    );

    // Two-tone crisp pixel card body (upper highlight band + deeper lower band)
    let split_y = draw_rect.min.y + draw_rect.height() * 0.52;
    painter.rect_filled(
        Rect::from_min_max(draw_rect.min, pos2(draw_rect.max.x, split_y)),
        CornerRadius::ZERO,
        mul_alpha(pal.top_fill, a),
    );
    painter.rect_filled(
        Rect::from_min_max(pos2(draw_rect.min.x, split_y), draw_rect.max),
        CornerRadius::ZERO,
        mul_alpha(pal.bottom_fill, a),
    );

    // Inner bevel highlights
    let inner = draw_rect.shrink(3.0);
    if inner.is_positive() {
        painter.line_segment(
            [inner.left_top(), inner.right_top()],
            Stroke::new(2.5, mul_alpha(pal.inner_light, a)),
        );
        painter.line_segment(
            [inner.left_top(), inner.left_bottom()],
            Stroke::new(2.5, mul_alpha(pal.inner_light, a)),
        );
        painter.line_segment(
            [inner.left_bottom(), inner.right_bottom()],
            Stroke::new(2.5, mul_alpha(pal.inner_dark, a)),
        );
        painter.line_segment(
            [inner.right_top(), inner.right_bottom()],
            Stroke::new(2.5, mul_alpha(pal.inner_dark, a)),
        );
    }

    // Thick outer border (bright crisp white/gold when hovered or selected!)
    let outer_col = if tr.phase == UiAnimPhase::Selected {
        mul_alpha(MC_GOLD, a)
    } else if highlighted {
        mul_alpha(Color32::WHITE, a)
    } else {
        mul_alpha(MC_BLACK, a)
    };
    let outer_w = if highlighted || tr.phase == UiAnimPhase::Selected {
        3.5
    } else {
        2.5
    };
    painter.rect_stroke(
        draw_rect,
        CornerRadius::ZERO,
        Stroke::new(outer_w, outer_col),
        StrokeKind::Inside,
    );

    // Optional golden corner pixel sparkles (Chest Reward & Selected showcase)
    if let Some(phase) = sparkle_phase {
        for (idx, corner) in [
            draw_rect.left_top(),
            draw_rect.right_top(),
            draw_rect.left_bottom(),
            draw_rect.right_bottom(),
        ]
        .iter()
        .enumerate()
        {
            let pulse = (0.55 + 0.45 * (phase * 4.8 + idx as f32 * 1.4).sin()).clamp(0.2, 1.0);
            let sq = (8.0 * pulse * card_s).max(3.5);
            painter.rect_filled(
                Rect::from_center_size(*corner, vec2(sq, sq)),
                CornerRadius::ZERO,
                mul_alpha(MC_GOLD, a),
            );
        }
    }

    // During narrow 3D horizontal flip-in, still draw compressed icon cleanly and reveal text once width opens
    let icon_box_h = (84.0 * card_s).min(draw_rect.height() * 0.44);
    let icon_box_w = icon_box_h.min((draw_rect.width() - 12.0).max(8.0));
    let icon_box = Rect::from_center_size(
        pos2(draw_rect.center().x, draw_rect.min.y + 28.0 * card_s + icon_box_h * 0.5),
        vec2(icon_box_w, icon_box_h),
    );
    paint_mc_recessed_slot(
        painter,
        icon_box,
        Color32::from_rgba_unmultiplied(14, 16, 22, (192.0 * a) as u8),
        Some(mul_alpha(pal.inner_dark, a)),
    );
    let icon_rect = icon_box.shrink((4.0 * card_s).min(icon_box_w * 0.15).max(1.5));
    if icon_rect.is_positive() {
        paint_icon_or_fallback(
            painter,
            atlas,
            &card.icon_key,
            icon_rect,
            mul_alpha(Color32::WHITE, a),
        );
    }

    if tr.scale.x > 0.42 && draw_rect.width() > 64.0 {
        let pad = 10.0 * card_s;

        // Top row: Rarity label left, LV. N badge right
        paint_pixel_text(
            painter,
            pos2(draw_rect.min.x + pad, draw_rect.min.y + 13.0 * card_s),
            Align2::LEFT_CENTER,
            card.rarity.label(),
            FontId::monospace((10.0 * card_s).clamp(8.0, 12.5)),
            mul_alpha(Color32::from_rgb(248, 250, 255), a),
        );

        let lv_pill = Rect::from_min_size(
            pos2(draw_rect.max.x - pad - 48.0 * card_s, draw_rect.min.y + 6.0 * card_s),
            vec2(48.0 * card_s, 16.0 * card_s),
        );
        painter.rect_filled(
            lv_pill,
            CornerRadius::ZERO,
            Color32::from_rgba_unmultiplied(12, 14, 20, (215.0 * a) as u8),
        );
        painter.rect_stroke(
            lv_pill,
            CornerRadius::ZERO,
            Stroke::new(1.2, mul_alpha(MC_BLACK, a)),
            StrokeKind::Inside,
        );
        paint_pixel_text(
            painter,
            lv_pill.center(),
            Align2::CENTER_CENTER,
            format!("LV. {}", card.next_level),
            FontId::monospace((9.5 * card_s).clamp(7.5, 12.0)),
            mul_alpha(MC_GOLD, a),
        );

        // Bold uppercase card title
        let title_y = icon_box.max.y + 14.0 * card_s;
        paint_outlined_text(
            painter,
            pos2(draw_rect.center().x, title_y),
            Align2::CENTER_CENTER,
            card.title.to_uppercase(),
            FontId::proportional((15.0 * card_s).clamp(11.0, 19.5)),
            mul_alpha(Color32::WHITE, a),
        );

        // Short centered subtitle
        let sub_y = title_y + 11.0 * card_s;
        let stat_panel_h = ((card.stats.len().max(1) as f32 * 18.0 + 14.0) * card_s)
            .clamp(44.0 * card_s, draw_rect.height() * 0.34);
        let stat_rect = Rect::from_min_max(
            pos2(draw_rect.min.x + pad, draw_rect.max.y - pad - stat_panel_h),
            pos2(draw_rect.max.x - pad, draw_rect.max.y - pad),
        );
        if sub_y + 10.0 < stat_rect.min.y {
            let _ = paint_wrapped_centered_text(
                painter,
                pos2(draw_rect.center().x, sub_y),
                (draw_rect.width() - pad * 2.0).max(60.0),
                &card.subtitle,
                FontId::proportional((10.5 * card_s).clamp(8.5, 13.0)),
                mul_alpha(Color32::from_rgb(236, 242, 250), a),
            );
        }

        // Dark recessed stat-delta panel at bottom
        paint_mc_recessed_slot(
            painter,
            stat_rect,
            Color32::from_rgba_unmultiplied(14, 16, 22, (232.0 * a) as u8),
            Some(mul_alpha(MC_BLACK, a)),
        );
        let row_font = FontId::monospace((9.8 * card_s).clamp(7.8, 12.0));
        if card.stats.is_empty() {
            paint_pixel_text(
                painter,
                stat_rect.center(),
                Align2::CENTER_CENTER,
                "UPGRADE UNLOCKED",
                row_font,
                mul_alpha(pal.stat_after, a),
            );
        } else {
            let count = card.stats.len().min(4);
            let row_h = (stat_rect.height() - 8.0 * card_s) / count as f32;
            for (idx, delta) in card.stats.iter().take(count).enumerate() {
                let cy = stat_rect.min.y + 4.0 * card_s + row_h * (idx as f32 + 0.5);
                paint_pixel_text(
                    painter,
                    pos2(stat_rect.min.x + 6.0 * card_s, cy),
                    Align2::LEFT_CENTER,
                    delta.label.to_uppercase(),
                    row_font.clone(),
                    mul_alpha(MC_TEXT_MUTED, a),
                );
                let rx = stat_rect.max.x - 6.0 * card_s;
                let after_col = mul_alpha(pal.stat_after, a);
                if delta.before.is_empty() {
                    paint_pixel_text(
                        painter,
                        pos2(rx, cy),
                        Align2::RIGHT_CENTER,
                        &delta.after,
                        row_font.clone(),
                        after_col,
                    );
                } else {
                    let after_g = painter.layout_no_wrap(
                        delta.after.clone(),
                        row_font.clone(),
                        after_col,
                    );
                    let arrow_g = painter.layout_no_wrap(
                        " \u{2192} ".to_string(),
                        row_font.clone(),
                        mul_alpha(Color32::WHITE, a),
                    );
                    paint_pixel_text(
                        painter,
                        pos2(rx, cy),
                        Align2::RIGHT_CENTER,
                        &delta.after,
                        row_font.clone(),
                        after_col,
                    );
                    paint_pixel_text(
                        painter,
                        pos2(rx - after_g.size().x, cy),
                        Align2::RIGHT_CENTER,
                        " \u{2192} ",
                        row_font.clone(),
                        mul_alpha(Color32::WHITE, a),
                    );
                    paint_pixel_text(
                        painter,
                        pos2(rx - after_g.size().x - arrow_g.size().x, cy),
                        Align2::RIGHT_CENTER,
                        &delta.before,
                        row_font.clone(),
                        mul_alpha(Color32::from_rgb(162, 172, 190), a),
                    );
                }
            }
        }
    }

    // Diagonal glossy sheen sweep on hover or chest reveal!
    if tr.sheen_t >= -0.25 && tr.sheen_t <= 1.25 {
        paint_sheen_sweep(painter, draw_rect, tr.sheen_t, a);
    }

    // Celebratory bright white/gold flash burst + 12 radiating pixel sparkles on selection!
    if tr.flash > 0.01 {
        paint_select_burst(painter, draw_rect, tr.flash, burst_time_s);
    }
}

// ═════════════════════════════════════════════════════════════════════════════
// 1. TITLE MENU OVERLAY
// ═════════════════════════════════════════════════════════════════════════════

pub fn draw_survivors_title_overlay(
    ui: &mut Ui,
    rect: Rect,
    eng: &SurvivorsEngine,
    atlas: &SurvivorsTextureAtlas,
) -> SurvivorsUiAction {
    let mut action = SurvivorsUiAction::None;
    let s = ui_scale(rect);

    egui::Area::new(ui.scope_id().with("survivors_title_overlay"))
        .order(egui::Order::Foreground)
        .fixed_pos(rect.min)
        .movable(false)
        .constrain(false)
        .show(ui.ctx(), |ui| {
            ui.set_clip_rect(rect);
            let _ = ui.allocate_space(rect.size());
            let painter = ui.painter_at(rect);

            // Subtle dark edge framing bands so the sunlit Overworld camp stays alive behind the menu
            let top_h = (rect.height() * 0.24).clamp(96.0, 180.0);
            let bot_h = (rect.height() * 0.36).clamp(150.0, 260.0);
            painter.rect_filled(
                Rect::from_min_size(rect.min, vec2(rect.width(), top_h)),
                CornerRadius::ZERO,
                Color32::from_rgba_unmultiplied(8, 10, 14, 152),
            );
            painter.rect_filled(
                Rect::from_min_size(pos2(rect.min.x, rect.max.y - bot_h), vec2(rect.width(), bot_h)),
                CornerRadius::ZERO,
                Color32::from_rgba_unmultiplied(8, 10, 14, 184),
            );

            // ── Top-Center Title Emblem ──────────────────────────────────────
            let cx = rect.center().x;
            let badge_r = Rect::from_center_size(
                pos2(cx, rect.min.y + 28.0 * s),
                vec2(236.0 * s, 22.0 * s),
            );
            paint_mc_bevel_panel(
                &painter,
                badge_r,
                Color32::from_rgb(26, 30, 40),
                MC_EMERALD,
                MC_BEVEL_DARK,
                MC_BLACK,
            );
            paint_pixel_text(
                &painter,
                badge_r.center(),
                Align2::CENTER_CENTER,
                "MCBOX SURVIVORS — OVERWORLD HORDE",
                FontId::monospace((10.0 * s).clamp(8.5, 11.5)),
                MC_EMERALD,
            );

            paint_outlined_text(
                &painter,
                pos2(cx, rect.min.y + 68.0 * s),
                Align2::CENTER_CENTER,
                "MINECRAFT SURVIVORS",
                FontId::proportional((38.0 * s).clamp(24.0, 46.0)),
                MC_GOLD,
            );
            paint_pixel_text(
                &painter,
                pos2(cx, rect.min.y + 100.0 * s),
                Align2::CENTER_CENTER,
                "ENDLESS OVERWORLD WAVES · WIND-JUMP MACE SLAMS · CHAMPION BOSSES",
                FontId::monospace((10.5 * s).clamp(8.5, 12.5)),
                Color32::from_rgb(228, 234, 246),
            );

            // ── Bottom-Center Hero Roster + Difficulty + Play CTA Panel ──────
            let panel_w = (rect.width() - 36.0).clamp(320.0, 720.0 * s);
            let panel_h = (224.0 * s).min(rect.height() * 0.56).max(176.0);
            let panel_rect = Rect::from_center_size(
                pos2(cx, rect.max.y - panel_h * 0.5 - 16.0 * s),
                vec2(panel_w, panel_h),
            );
            paint_mc_bevel_panel(
                &painter,
                panel_rect,
                MC_PANEL_BG,
                MC_BEVEL_LIGHT,
                MC_BEVEL_DARK,
                MC_BLACK,
            );

            // Hero selector row (6 crisp portrait tiles)
            let hero_label_y = panel_rect.min.y + 16.0 * s;
            paint_pixel_text(
                &painter,
                pos2(panel_rect.min.x + 14.0 * s, hero_label_y),
                Align2::LEFT_CENTER,
                "SELECT HERO",
                FontId::monospace((10.5 * s).clamp(9.0, 12.0)),
                MC_GOLD,
            );

            let mut active_tagline = SURVIVORS_HERO_SKINS[0].2;
            let tile_gap = 8.0 * s;
            let row_w = panel_rect.width() - 28.0 * s;
            let tile_w = ((row_w - tile_gap * 5.0) / 6.0).max(42.0);
            let tile_h = (60.0 * s).min(panel_h * 0.30).max(44.0);
            let tile_y = hero_label_y + 12.0 * s;

            for (idx, (skin_id, display_name, tagline)) in SURVIVORS_HERO_SKINS.iter().enumerate() {
                let selected = eng.config.hero_skin.eq_ignore_ascii_case(skin_id);
                if selected {
                    active_tagline = tagline;
                }
                let tr = Rect::from_min_size(
                    pos2(panel_rect.min.x + 14.0 * s + idx as f32 * (tile_w + tile_gap), tile_y),
                    vec2(tile_w, tile_h),
                );
                let resp = ui.interact(tr, ui.scope_id().with(("title_hero", idx)), Sense::click());
                let accent = if selected {
                    MC_EMERALD
                } else if resp.hovered() {
                    Color32::WHITE
                } else {
                    MC_BEVEL_DARK
                };
                paint_mc_recessed_slot(
                    &painter,
                    tr,
                    if selected {
                        Color32::from_rgb(26, 56, 36)
                    } else {
                        MC_SLOT_BG
                    },
                    Some(accent),
                );
                let face_sz = (tile_h - 22.0 * s).clamp(20.0, 34.0);
                let face_r = Rect::from_center_size(
                    pos2(tr.center().x, tr.min.y + 6.0 * s + face_sz * 0.5),
                    vec2(face_sz, face_sz),
                );
                paint_hero_face(&painter, face_r, skin_id);
                paint_pixel_text(
                    &painter,
                    pos2(tr.center().x, tr.max.y - 8.5 * s),
                    Align2::CENTER_CENTER,
                    display_name.to_uppercase(),
                    FontId::monospace((9.5 * s).clamp(8.0, 11.0)),
                    if selected { MC_EMERALD } else { Color32::WHITE },
                );
                if resp.clicked() {
                    action = SurvivorsUiAction::SelectHeroSkin(idx);
                }
            }

            // Active Hero Tagline
            let tag_y = tile_y + tile_h + 13.0 * s;
            paint_pixel_text(
                &painter,
                pos2(panel_rect.center().x, tag_y),
                Align2::CENTER_CENTER,
                active_tagline,
                FontId::proportional((11.5 * s).clamp(9.5, 13.5)),
                Color32::from_rgb(220, 232, 245),
            );

            // Difficulty Toggle + Big Emerald PLAY SURVIVORS CTA
            let btn_y = tag_y + 14.0 * s;
            let btn_h = (42.0 * s).clamp(32.0, 48.0);
            let diff_w = (224.0 * s).min(row_w * 0.44);
            let play_w = (row_w - diff_w - 14.0 * s).max(160.0);
            let diff_rect = Rect::from_min_size(
                pos2(panel_rect.min.x + 14.0 * s, btn_y),
                vec2(diff_w, btn_h),
            );
            let play_rect = Rect::from_min_size(
                pos2(diff_rect.max.x + 14.0 * s, btn_y),
                vec2(play_w, btn_h),
            );

            let diff_label = format!("DIFFICULTY: {}", eng.config.difficulty.label().to_uppercase());
            if paint_mc_button(
                ui,
                &painter,
                diff_rect,
                "title_diff_btn",
                &diff_label,
                None,
                McButtonStyle::Stone,
            )
            .clicked()
            {
                action = SurvivorsUiAction::CycleDifficulty;
            }
            // Subtle difficulty accent pip on left of difficulty button
            let diff_col = match eng.config.difficulty {
                super::types::SurvivorsDifficulty::Normal => MC_EMERALD,
                super::types::SurvivorsDifficulty::Hardcore => MC_GOLD,
                super::types::SurvivorsDifficulty::Apocalypse => MC_CRIMSON,
            };
            painter.rect_filled(
                Rect::from_min_size(diff_rect.min + vec2(4.0, 4.0), vec2(5.0, diff_rect.height() - 8.0)),
                CornerRadius::ZERO,
                diff_col,
            );

            if paint_mc_button(
                ui,
                &painter,
                play_rect,
                "title_play_btn",
                "PLAY SURVIVORS",
                None,
                McButtonStyle::Emerald,
            )
            .clicked()
            {
                action = SurvivorsUiAction::StartRun;
            }
            // Crisp Diamond Sword emblem on left side of PLAY button
            let sw_sz = (btn_h * 0.62).clamp(18.0, 28.0);
            let sw_rect = Rect::from_center_size(
                pos2(play_rect.min.x + sw_sz * 0.8 + 8.0, play_rect.center().y),
                vec2(sw_sz, sw_sz),
            );
            paint_icon_or_fallback(
                &painter,
                atlas,
                "item:minecraft:diamond_sword",
                sw_rect,
                Color32::WHITE,
            );

            // Controls Legend Strip along bottom edge of panel
            let ctrl_rect = Rect::from_min_max(
                pos2(panel_rect.min.x + 14.0 * s, panel_rect.max.y - 26.0 * s),
                pos2(panel_rect.max.x - 14.0 * s, panel_rect.max.y - 8.0 * s),
            );
            painter.rect_filled(
                ctrl_rect,
                CornerRadius::ZERO,
                Color32::from_rgba_unmultiplied(10, 12, 16, 200),
            );
            paint_pixel_text(
                &painter,
                ctrl_rect.center(),
                Align2::CENTER_CENTER,
                "WASD Move  ·  Space Wind Jump/Slam  ·  Q Blink  ·  E Open Chest  ·  F Golden Apple  ·  1/2/3 Upgrade",
                FontId::monospace((9.2 * s).clamp(7.5, 11.0)),
                MC_TEXT_MUTED,
            );
        });

    action
}

// ═════════════════════════════════════════════════════════════════════════════
// 2. MAIN GAMEPLAY HUD OVERLAY
// ═════════════════════════════════════════════════════════════════════════════

pub fn draw_survivors_hud_overlay(
    ui: &mut Ui,
    rect: Rect,
    eng: &SurvivorsEngine,
    atlas: &SurvivorsTextureAtlas,
) -> SurvivorsUiAction {
    let mut action = SurvivorsUiAction::None;
    let painter = ui.painter_at(rect);
    let s = ui_scale(rect);

    // ── Low-HP & Damage Crimson Edge Vignette ────────────────────────────────
    let hp_frac = (eng.hp / eng.max_hp.max(1.0)).clamp(0.0, 1.0);
    if hp_frac < 0.35 || eng.hurt_flash > 0.01 {
        let low_pulse = if hp_frac < 0.35 {
            let sev = ((0.35 - hp_frac) / 0.35).clamp(0.0, 1.0);
            sev * (0.45 + 0.55 * (eng.elapsed_s * 6.5).sin().abs())
        } else {
            0.0
        };
        let intensity = low_pulse.max(eng.hurt_flash.clamp(0.0, 1.0));
        let layers = 4usize;
        let max_thick = (44.0 * s * (0.65 + intensity * 0.55)).min(rect.height() * 0.16);
        for i in 0..layers {
            let t = 1.0 - (i as f32 / layers as f32);
            let band = max_thick * (i as f32 + 1.0) / layers as f32;
            let band_prev = max_thick * (i as f32) / layers as f32;
            let thick = (band - band_prev).max(1.0);
            let a = (intensity * t * 92.0).round().clamp(0.0, 145.0) as u8;
            let col = Color32::from_rgba_unmultiplied(210, 18, 28, a);
            // Top
            painter.rect_filled(
                Rect::from_min_size(pos2(rect.min.x, rect.min.y + band_prev), vec2(rect.width(), thick)),
                CornerRadius::ZERO,
                col,
            );
            // Bottom
            painter.rect_filled(
                Rect::from_min_size(pos2(rect.min.x, rect.max.y - band), vec2(rect.width(), thick)),
                CornerRadius::ZERO,
                col,
            );
            // Left
            painter.rect_filled(
                Rect::from_min_size(pos2(rect.min.x + band_prev, rect.min.y + band), vec2(thick, (rect.height() - band * 2.0).max(0.0))),
                CornerRadius::ZERO,
                col,
            );
            // Right
            painter.rect_filled(
                Rect::from_min_size(pos2(rect.max.x - band, rect.min.y + band), vec2(thick, (rect.height() - band * 2.0).max(0.0))),
                CornerRadius::ZERO,
                col,
            );
        }
    }

    // ── Top-Left: Two Compact Rows of 30x30 Weapons & Passives Slots ─────────
    let slot_sz = (30.0 * s).clamp(24.0, 36.0);
    let slot_gap = 4.0 * s;
    let tl_x = rect.min.x + 14.0 * s;
    let tl_y = rect.min.y + 12.0 * s;

    // Row 1: Equipped Weapons
    let w_slots = eng.weapons.len().clamp(4, 8);
    for i in 0..w_slots {
        let sr = Rect::from_min_size(
            pos2(tl_x + i as f32 * (slot_sz + slot_gap), tl_y),
            vec2(slot_sz, slot_sz),
        );
        if let Some(weapon) = eng.weapons.get(i) {
            paint_mc_recessed_slot(&painter, sr, MC_SLOT_BG, Some(Color32::from_rgb(132, 140, 158)));
            paint_icon_or_fallback(
                &painter,
                atlas,
                weapon.kind.icon_key(),
                sr.shrink(3.0 * s),
                Color32::WHITE,
            );
            // Tiny bottom-right level badge (1..8)
            let lv_r = Rect::from_min_max(
                pos2(sr.max.x - 13.0 * s, sr.max.y - 12.0 * s),
                sr.max - vec2(1.0, 1.0),
            );
            painter.rect_filled(lv_r, CornerRadius::ZERO, Color32::from_rgba_unmultiplied(10, 11, 16, 224));
            paint_pixel_text(
                &painter,
                lv_r.center(),
                Align2::CENTER_CENTER,
                format!("{}", weapon.level),
                FontId::monospace((8.8 * s).clamp(7.5, 10.5)),
                MC_GOLD,
            );
        } else {
            paint_mc_recessed_slot(
                &painter,
                sr,
                Color32::from_rgba_unmultiplied(16, 18, 24, 130),
                Some(Color32::from_rgba_unmultiplied(54, 58, 70, 160)),
            );
        }
    }

    // Row 2: Equipped Passives
    let passives_list: Vec<_> = eng
        .passives
        .iter()
        .filter(|(_, lv)| **lv > 0)
        .collect();
    let p_slots = passives_list.len().clamp(4, 10);
    let row2_y = tl_y + slot_sz + 4.0 * s;
    for i in 0..p_slots {
        let sr = Rect::from_min_size(
            pos2(tl_x + i as f32 * (slot_sz + slot_gap), row2_y),
            vec2(slot_sz, slot_sz),
        );
        if let Some((kind, lv)) = passives_list.get(i) {
            paint_mc_recessed_slot(&painter, sr, MC_SLOT_BG, Some(Color32::from_rgb(92, 132, 112)));
            paint_icon_or_fallback(
                &painter,
                atlas,
                kind.icon_key(),
                sr.shrink(3.0 * s),
                Color32::WHITE,
            );
            let lv_r = Rect::from_min_max(
                pos2(sr.max.x - 13.0 * s, sr.max.y - 12.0 * s),
                sr.max - vec2(1.0, 1.0),
            );
            painter.rect_filled(lv_r, CornerRadius::ZERO, Color32::from_rgba_unmultiplied(10, 11, 16, 224));
            paint_pixel_text(
                &painter,
                lv_r.center(),
                Align2::CENTER_CENTER,
                format!("{lv}"),
                FontId::monospace((8.8 * s).clamp(7.5, 10.5)),
                Color32::from_rgb(122, 248, 174),
            );
        } else {
            paint_mc_recessed_slot(
                &painter,
                sr,
                Color32::from_rgba_unmultiplied(16, 18, 24, 110),
                Some(Color32::from_rgba_unmultiplied(50, 54, 66, 140)),
            );
        }
    }

    // ── Top-Center: Clock + MM:SS + WAVE N Pill + Champion Boss Bar + Banner ─
    let cx = rect.center().x;
    let tc_y = rect.min.y + 12.0 * s;
    let timer_pill_w = 186.0 * s;
    let timer_pill_h = 28.0 * s;
    let timer_rect = Rect::from_center_size(
        pos2(cx, tc_y + timer_pill_h * 0.5),
        vec2(timer_pill_w, timer_pill_h),
    );
    paint_mc_bevel_panel(
        &painter,
        timer_rect,
        Color32::from_rgba_unmultiplied(16, 18, 24, 218),
        Color32::from_rgb(92, 98, 116),
        MC_BEVEL_DARK,
        MC_BLACK,
    );

    let clock_r = Rect::from_center_size(
        pos2(timer_rect.min.x + 17.0 * s, timer_rect.center().y),
        vec2(18.0 * s, 18.0 * s),
    );
    paint_icon_or_fallback(&painter, atlas, "item:minecraft:clock_00", clock_r, Color32::WHITE);
    paint_pixel_text(
        &painter,
        pos2(clock_r.max.x + 8.0 * s, timer_rect.center().y),
        Align2::LEFT_CENTER,
        format_mm_ss(eng.elapsed_s),
        FontId::monospace((15.5 * s).clamp(12.0, 19.0)),
        Color32::WHITE,
    );

    let wave_pill = Rect::from_min_max(
        pos2(timer_rect.max.x - 74.0 * s, timer_rect.min.y + 4.0 * s),
        pos2(timer_rect.max.x - 5.0 * s, timer_rect.max.y - 4.0 * s),
    );
    painter.rect_filled(wave_pill, CornerRadius::ZERO, Color32::from_rgb(38, 30, 18));
    painter.rect_stroke(wave_pill, CornerRadius::ZERO, Stroke::new(1.2, MC_GOLD), StrokeKind::Inside);
    paint_pixel_text(
        &painter,
        wave_pill.center(),
        Align2::CENTER_CENTER,
        format!("WAVE {}", eng.wave_number),
        FontId::monospace((9.8 * s).clamp(8.0, 11.5)),
        MC_GOLD,
    );

    let mut next_center_y = timer_rect.max.y + 8.0 * s;

    // Active Champion Boss Bar (Classic Minecraft Magenta Boss Bar)
    if let Some(boss) = eng.active_champion() {
        let boss_w = (360.0 * s).min(rect.width() * 0.44).max(200.0);
        let title_y = next_center_y + 8.0 * s;
        paint_outlined_text(
            &painter,
            pos2(cx, title_y),
            Align2::CENTER_CENTER,
            format!(
                "{}   ({:.0}/{:.0})",
                boss.kind.display_name(),
                boss.hp.max(0.0),
                boss.max_hp.max(1.0)
            ),
            FontId::proportional((13.5 * s).clamp(10.5, 16.0)),
            Color32::from_rgb(248, 186, 255),
        );
        let bar_rect = Rect::from_center_size(
            pos2(cx, title_y + 16.0 * s),
            vec2(boss_w, (12.0 * s).clamp(9.0, 15.0)),
        );
        let frac = (boss.hp / boss.max_hp.max(1.0)).clamp(0.0, 1.0);
        paint_mc_boss_bar(&painter, atlas, bar_rect, frac);
        next_center_y = bar_rect.max.y + 10.0 * s;
    }

    // Dramatic Boss / Wave Announcement Banner with EaseOutBack entrance scale punch & smooth fade-out
    let mut hud_animating = false;
    {
        let dt = ui.input(|i| i.stable_dt.max(1.0 / 120.0)).min(0.05);
        let mut bank = SurvivorsOverlayAnimBank::take(ui.ctx());
        if eng.announcement_timer > 0.01 && !eng.announcement_title.is_empty() {
            if bank.last_announcement_sig.as_deref() != Some(eng.announcement_title.as_str()) {
                bank.last_announcement_sig = Some(eng.announcement_title.clone());
                bank.banner_age_s = 0.0;
            }
            bank.banner_age_s += dt;

            let enter_t = (bank.banner_age_s / 0.30).clamp(0.0, 1.0);
            let enter_ease = UiEasing::EaseOutBack.eval(enter_t);
            let banner_scale = (0.52 + 0.48 * enter_ease).clamp(0.45, 1.18);
            let enter_alpha = (enter_t * 3.0).clamp(0.0, 1.0);
            let exit_alpha = (eng.announcement_timer / 0.65).clamp(0.0, 1.0);
            let alpha = (enter_alpha * exit_alpha).clamp(0.0, 1.0);
            let a = (alpha * 255.0).round() as u8;
            let slide_y = (1.0 - enter_ease) * 14.0 * s;

            // Translucent expanding crimson-trimmed banner ribbon behind text
            let has_sub = !eng.announcement_subtitle.is_empty();
            let ribbon_w = (420.0 * s * enter_ease.clamp(0.25, 1.08)).min(rect.width() * 0.78);
            let ribbon_h = if has_sub { 54.0 * s } else { 34.0 * s };
            let ribbon_center = pos2(cx, next_center_y + ribbon_h * 0.5 + 2.0 * s + slide_y);
            let ribbon_rect = Rect::from_center_size(ribbon_center, vec2(ribbon_w, ribbon_h));
            painter.rect_filled(
                ribbon_rect,
                CornerRadius::ZERO,
                Color32::from_rgba_unmultiplied(18, 10, 14, (alpha * 172.0) as u8),
            );
            painter.line_segment(
                [ribbon_rect.left_top(), ribbon_rect.right_top()],
                Stroke::new(2.0, Color32::from_rgba_unmultiplied(255, 76, 62, (alpha * 225.0) as u8)),
            );
            painter.line_segment(
                [ribbon_rect.left_bottom(), ribbon_rect.right_bottom()],
                Stroke::new(1.5, Color32::from_rgba_unmultiplied(255, 204, 51, (alpha * 195.0) as u8)),
            );

            let title_y = if has_sub {
                ribbon_center.y - 10.0 * s
            } else {
                ribbon_center.y
            };
            paint_heavy_outlined_text(
                &painter,
                pos2(cx, title_y),
                Align2::CENTER_CENTER,
                &eng.announcement_title,
                FontId::proportional(((21.0 * s) * banner_scale).clamp(13.0, 30.0)),
                Color32::from_rgba_unmultiplied(255, 68, 56, a),
                1.8 * s,
            );
            if has_sub {
                paint_outlined_text(
                    &painter,
                    pos2(cx, ribbon_center.y + 13.0 * s),
                    Align2::CENTER_CENTER,
                    &eng.announcement_subtitle,
                    FontId::proportional(((12.5 * s) * banner_scale.min(1.06)).clamp(9.5, 17.0)),
                    Color32::from_rgba_unmultiplied(255, 232, 212, a),
                );
            }
            if enter_t < 1.0 || eng.announcement_timer <= 0.70 {
                hud_animating = true;
            }
        } else {
            bank.last_announcement_sig = None;
            bank.banner_age_s = 0.0;
        }
        SurvivorsOverlayAnimBank::store(ui.ctx(), bank);
    }

    // ── Top-Right: Kills + Emeralds + Pause || + Live Minimap + Buff Badges ──
    let kill_pulse = eng
        .ui_animator
        .states
        .get("hud_kills")
        .map_or(0.0, |st| st.pulse_t.clamp(0.0, 1.0));
    let emerald_pulse = eng
        .ui_animator
        .states
        .get("hud_emeralds")
        .map_or(0.0, |st| st.pulse_t.clamp(0.0, 1.0));
    let level_pulse = eng
        .ui_animator
        .states
        .get("hud_level")
        .map_or(0.0, |st| st.pulse_t.clamp(0.0, 1.0));
    if kill_pulse > 0.01 || emerald_pulse > 0.01 || level_pulse > 0.01 {
        hud_animating = true;
    }

    let tr_right = rect.max.x - 14.0 * s;
    let tr_top = rect.min.y + 12.0 * s;
    let pause_sz = vec2(28.0 * s, 26.0 * s);
    let pause_rect = Rect::from_min_size(pos2(tr_right - pause_sz.x, tr_top), pause_sz);

    let stats_w = (166.0 * s).min((rect.width() * 0.25).max(126.0));
    let stats_rect = Rect::from_min_size(
        pos2(pause_rect.min.x - 6.0 * s - stats_w, tr_top),
        vec2(stats_w, pause_sz.y),
    );
    let stats_highlight = kill_pulse.max(emerald_pulse);
    paint_mc_bevel_panel(
        &painter,
        stats_rect,
        Color32::from_rgba_unmultiplied(16, 18, 24, 218),
        lerp_color(Color32::from_rgb(92, 98, 116), MC_GOLD, stats_highlight * 0.75),
        MC_BEVEL_DARK,
        MC_BLACK,
    );

    let icon_sm = 16.0 * s;
    let skull_sz = icon_sm * (1.0 + kill_pulse * 0.22);
    let skull_r = Rect::from_center_size(
        pos2(stats_rect.min.x + 15.0 * s, stats_rect.center().y - kill_pulse * 1.5 * s),
        vec2(skull_sz, skull_sz),
    );
    paint_icon_or_fallback(
        &painter,
        atlas,
        "survivors:icon_skull_kills",
        skull_r,
        Color32::WHITE,
    );
    let kill_font_sz = ((12.5 * s) * (1.0 + kill_pulse * 0.28)).clamp(10.0, 19.5);
    paint_pixel_text(
        &painter,
        pos2(stats_rect.min.x + 28.0 * s, stats_rect.center().y - kill_pulse * 1.2 * s),
        Align2::LEFT_CENTER,
        format!("{}", eng.kills),
        FontId::monospace(kill_font_sz),
        lerp_color(Color32::WHITE, Color32::from_rgb(255, 224, 112), kill_pulse),
    );

    let mid_x = stats_rect.center().x + 4.0 * s;
    painter.line_segment(
        [
            pos2(mid_x - 6.0 * s, stats_rect.min.y + 5.0 * s),
            pos2(mid_x - 6.0 * s, stats_rect.max.y - 5.0 * s),
        ],
        Stroke::new(1.0, Color32::from_rgb(76, 82, 98)),
    );
    let em_sz = icon_sm * (1.0 + emerald_pulse * 0.24);
    let em_r = Rect::from_center_size(
        pos2(mid_x + 8.0 * s, stats_rect.center().y - emerald_pulse * 1.5 * s),
        vec2(em_sz, em_sz),
    );
    paint_icon_or_fallback(&painter, atlas, "item:minecraft:emerald", em_r, Color32::WHITE);
    let em_font_sz = ((12.5 * s) * (1.0 + emerald_pulse * 0.28)).clamp(10.0, 19.5);
    paint_pixel_text(
        &painter,
        pos2(mid_x + 21.0 * s, stats_rect.center().y - emerald_pulse * 1.2 * s),
        Align2::LEFT_CENTER,
        format!("{}", eng.emeralds),
        FontId::monospace(em_font_sz),
        lerp_color(MC_EMERALD, Color32::from_rgb(196, 255, 206), emerald_pulse),
    );

    // Clickable Pause `||` button ONLY interactive during Playing (stays under modals otherwise)
    if eng.phase == SurvivorsPhase::Playing {
        egui::Area::new(ui.scope_id().with("survivors_hud_pause_btn"))
            .order(egui::Order::Foreground)
            .fixed_pos(pause_rect.min)
            .movable(false)
            .constrain(false)
            .show(ui.ctx(), |ui| {
                ui.set_clip_rect(pause_rect.expand(2.0));
                let _ = ui.allocate_space(pause_rect.size());
                let p = ui.painter_at(pause_rect.expand(2.0));
                if paint_mc_button(
                    ui,
                    &p,
                    pause_rect,
                    "hud_pause",
                    "||",
                    None,
                    McButtonStyle::Stone,
                )
                .clicked()
                {
                    action = SurvivorsUiAction::TogglePause;
                }
            });
    } else {
        paint_mc_bevel_panel(
            &painter,
            pause_rect,
            Color32::from_rgb(56, 60, 74),
            MC_BEVEL_LIGHT,
            MC_BEVEL_DARK,
            MC_BLACK,
        );
        paint_pixel_text(
            &painter,
            pause_rect.center(),
            Align2::CENTER_CENTER,
            "||",
            FontId::monospace((11.5 * s).clamp(9.0, 14.0)),
            Color32::WHITE,
        );
    }

    // Live Square Top-Down Minimap (118x118 * s)
    let map_side = (118.0 * s).clamp(84.0, 148.0);
    let map_rect = Rect::from_min_size(
        pos2(tr_right - map_side, pause_rect.max.y + 8.0 * s),
        vec2(map_side, map_side),
    );
    paint_survivors_minimap(&painter, map_rect, eng, s);

    // Active Cooldown & Buff Badges directly below minimap
    let mut badge_y = map_rect.max.y + 8.0 * s;
    let mut badges: Vec<(&str, String, Color32)> = Vec::new();
    if eng.wind_charge_cooldown > 0.05 {
        badges.push((
            "item:minecraft:wind_charge",
            format!("{}s", eng.wind_charge_cooldown.ceil() as u32),
            Color32::from_rgb(138, 224, 255),
        ));
    }
    if eng.ender_pearl_cooldown > 0.05 {
        badges.push((
            "item:minecraft:ender_pearl",
            format!("{}s", eng.ender_pearl_cooldown.ceil() as u32),
            Color32::from_rgb(92, 232, 212),
        ));
    }
    if eng.heal_cooldown > 0.05 {
        badges.push((
            "item:minecraft:golden_apple",
            format!("{}s", eng.heal_cooldown.ceil() as u32),
            MC_GOLD,
        ));
    }
    if eng.absorption_hp > 0.1 {
        badges.push((
            "item:minecraft:golden_apple",
            format!("+{:.0} ABS", eng.absorption_hp),
            MC_GOLD,
        ));
    }
    if eng.hp_regen_per_s > 0.05 {
        badges.push((
            "item:minecraft:golden_carrot",
            format!("+{:.1}/s", eng.hp_regen_per_s),
            MC_EMERALD,
        ));
    }
    let badge_h = 22.0 * s;
    for (icon_key, label, text_col) in badges.into_iter().take(4) {
        let bw = 82.0 * s;
        let br = Rect::from_min_size(pos2(tr_right - bw, badge_y), vec2(bw, badge_h));
        paint_mc_recessed_slot(&painter, br, MC_SLOT_BG, Some(text_col));
        let ir = Rect::from_center_size(
            pos2(br.min.x + 12.0 * s, br.center().y),
            vec2(14.0 * s, 14.0 * s),
        );
        paint_icon_or_fallback(&painter, atlas, icon_key, ir, Color32::WHITE);
        paint_pixel_text(
            &painter,
            pos2(br.max.x - 6.0 * s, br.center().y),
            Align2::RIGHT_CENTER,
            label,
            FontId::monospace((10.0 * s).clamp(8.5, 12.0)),
            text_col,
        );
        badge_y += badge_h + 4.0 * s;
    }

    // ── Bottom-Left: Vertical 4-Slot Armor Paperdoll Column ──────────────────
    let arm_sz = (34.0 * s).clamp(26.0, 42.0);
    let arm_gap = 4.0 * s;
    let arm_x = rect.min.x + 14.0 * s;
    let arm_total_h = arm_sz * 4.0 + arm_gap * 3.0;
    let arm_y0 = rect.max.y - 14.0 * s - arm_total_h;

    for (idx, slot) in ArmorSlot::ALL.iter().enumerate() {
        let tier = eng.armor[idx];
        let [r, g, b] = tier.rgb();
        let tier_col = Color32::from_rgb(r, g, b);
        let sr = Rect::from_min_size(
            pos2(arm_x, arm_y0 + idx as f32 * (arm_sz + arm_gap)),
            vec2(arm_sz, arm_sz),
        );
        let fill = if tier == ArmorTier::None {
            Color32::from_rgba_unmultiplied(16, 18, 24, 175)
        } else {
            Color32::from_rgba_unmultiplied(
                (r as u16 / 4 + 14) as u8,
                (g as u16 / 4 + 14) as u8,
                (b as u16 / 4 + 18) as u8,
                228,
            )
        };
        paint_mc_recessed_slot(
            &painter,
            sr,
            fill,
            Some(if tier == ArmorTier::None {
                Color32::from_rgb(56, 60, 74)
            } else {
                tier_col
            }),
        );

        let icon_tint = if tier == ArmorTier::None {
            Color32::from_rgba_unmultiplied(110, 118, 134, 72)
        } else if tier == ArmorTier::Leather {
            Color32::from_rgb(192, 126, 76)
        } else if tier == ArmorTier::Gold && *slot != ArmorSlot::Helmet {
            Color32::from_rgb(248, 206, 68)
        } else if tier == ArmorTier::Netherite && *slot != ArmorSlot::Leggings {
            Color32::from_rgb(138, 114, 144)
        } else {
            Color32::WHITE
        };
        paint_icon_or_fallback(
            &painter,
            atlas,
            tier.icon_key(*slot),
            sr.shrink(4.0 * s),
            icon_tint,
        );

        if tier != ArmorTier::None {
            let tag = match tier {
                ArmorTier::Leather => "L",
                ArmorTier::Iron => "I",
                ArmorTier::Gold => "G",
                ArmorTier::Diamond => "D",
                ArmorTier::Netherite => "N",
                ArmorTier::None => "",
            };
            paint_pixel_text(
                &painter,
                pos2(sr.max.x - 3.0 * s, sr.max.y - 3.0 * s),
                Align2::RIGHT_BOTTOM,
                tag,
                FontId::monospace((8.5 * s).clamp(7.0, 10.5)),
                tier_col,
            );
        }
    }

    // ── Bottom-Center: Authentic Minecraft Armor + Hearts + Hunger + XP + Hotbar
    // Match vanilla Minecraft's exact 20px-per-slot + 1px border geometry (122x22 for 6 slots)
    let hb_count = 6usize;
    let hb_px = (2.0 * s).clamp(1.45, 2.5);
    let hb_slot_sz = 18.0 * hb_px;
    let hb_w = (hb_count as f32 * 20.0 + 2.0) * hb_px;
    let hb_h = 22.0 * hb_px;
    let hb_rect = Rect::from_center_size(
        pos2(cx, rect.max.y - 12.0 * s - hb_h * 0.5),
        vec2(hb_w, hb_h),
    );

    // Offhand Left Square (Totem of Undying) — slice 22x22 slot cleanly out of vanilla 29x24 sprite
    let offhand_rect = Rect::from_min_size(
        pos2(hb_rect.min.x - 10.0 * s - hb_h, hb_rect.min.y),
        vec2(hb_h, hb_h),
    );
    if let Some(&(tex, [tw, th])) = atlas.textures.get("hud:hotbar_offhand_left") {
        let uv = if tw == 29 && th == 24 {
            Rect::from_min_max(pos2(0.0, 1.0 / 24.0), pos2(22.0 / 29.0, 23.0 / 24.0))
        } else {
            UV_FULL
        };
        painter.image(tex, offhand_rect, uv, Color32::WHITE);
    } else {
        paint_mc_bevel_panel(
            &painter,
            offhand_rect,
            Color32::from_rgba_unmultiplied(24, 26, 34, 224),
            MC_BEVEL_LIGHT,
            MC_BEVEL_DARK,
            MC_BLACK,
        );
    }
    let totem_tint = if eng.totems > 0 {
        Color32::WHITE
    } else {
        Color32::from_rgba_unmultiplied(128, 128, 136, 90)
    };
    paint_icon_or_fallback(
        &painter,
        atlas,
        "item:minecraft:totem_of_undying",
        offhand_rect.shrink(3.5 * hb_px),
        totem_tint,
    );
    paint_pixel_text(
        &painter,
        pos2(offhand_rect.max.x - 3.5 * s, offhand_rect.max.y - 2.5 * s),
        Align2::RIGHT_BOTTOM,
        format!("{}", eng.totems),
        FontId::monospace((11.0 * s).clamp(9.0, 13.5)),
        if eng.totems > 0 { MC_GOLD } else { MC_TEXT_MUTED },
    );

    // Hotbar Chassis — pixel-slice exact 6 slots + right 1px cap from vanilla 182x22 hotbar sprite
    let has_native_hotbar = if let Some(&(tex, [tw, th])) = atlas.textures.get("hud:hotbar") {
        if tw >= 180 && th >= 20 {
            let left_w = hb_rect.width() - hb_px;
            let u_cut = (1.0 + hb_count as f32 * 20.0) / tw as f32;
            let u_cap = (tw as f32 - 1.0) / tw as f32;
            painter.image(
                tex,
                Rect::from_min_size(hb_rect.min, vec2(left_w, hb_rect.height())),
                Rect::from_min_max(Pos2::ZERO, pos2(u_cut.min(1.0), 1.0)),
                Color32::WHITE,
            );
            painter.image(
                tex,
                Rect::from_min_size(pos2(hb_rect.min.x + left_w, hb_rect.min.y), vec2(hb_px, hb_rect.height())),
                Rect::from_min_max(pos2(u_cap, 0.0), pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        } else {
            painter.image(tex, hb_rect, UV_FULL, Color32::WHITE);
        }
        true
    } else {
        paint_mc_bevel_panel(
            &painter,
            hb_rect,
            Color32::from_rgba_unmultiplied(24, 26, 34, 228),
            MC_BEVEL_LIGHT,
            MC_BEVEL_DARK,
            MC_BLACK,
        );
        false
    };

    let primary_weapon = eng.primary_weapon();
    let primary_lv = eng
        .weapons
        .iter()
        .find(|w| w.kind == primary_weapon)
        .map(|w| w.level)
        .unwrap_or(1);
    let nearby_chest = eng.nearest_unopened_chest(4.5).is_some();
    let unopened_chests = eng.chests.iter().filter(|c| !c.opened).count();

    let hotbar_items: [(&str, &str, String, f32, bool); 6] = [
        (
            "SPC",
            "item:minecraft:wind_charge",
            if eng.wind_charge_cooldown > 0.05 {
                format!("{}s", eng.wind_charge_cooldown.ceil() as u32)
            } else {
                format!("{}", eng.wind_charges)
            },
            (eng.wind_charge_cooldown / 4.0).clamp(0.0, 1.0),
            false,
        ),
        (
            "Q",
            "item:minecraft:ender_pearl",
            if eng.ender_pearl_cooldown > 0.05 {
                format!("{}s", eng.ender_pearl_cooldown.ceil() as u32)
            } else {
                "RDY".to_string()
            },
            (eng.ender_pearl_cooldown / 6.0).clamp(0.0, 1.0),
            false,
        ),
        (
            "AUTO",
            primary_weapon.icon_key(),
            format!("L{primary_lv}"),
            0.0,
            false,
        ),
        (
            "F",
            "item:minecraft:golden_apple",
            if eng.heal_cooldown > 0.05 {
                format!("{}s", eng.heal_cooldown.ceil() as u32)
            } else {
                format!("{}", eng.golden_apples)
            },
            (eng.heal_cooldown / 8.0).clamp(0.0, 1.0),
            false,
        ),
        (
            "E",
            "survivors:chest_icon",
            if nearby_chest {
                "OPEN".to_string()
            } else {
                format!("{unopened_chests}")
            },
            0.0,
            nearby_chest,
        ),
        (
            "R",
            "item:minecraft:enchanted_book",
            format!("{}", eng.rerolls_left),
            0.0,
            false,
        ),
    ];

    let selected_slot = eng.active_hotbar_slot.min(hb_count - 1);
    for (i, (key_lbl, icon_key, count_lbl, cd_frac, glow_gold)) in hotbar_items.iter().enumerate() {
        let slot_center = pos2(
            hb_rect.min.x + (11.0 + i as f32 * 20.0) * hb_px,
            hb_rect.center().y,
        );
        let sr = Rect::from_center_size(slot_center, vec2(hb_slot_sz, hb_slot_sz));
        if !has_native_hotbar {
            paint_mc_recessed_slot(
                &painter,
                sr,
                Color32::from_rgba_unmultiplied(18, 20, 26, 200),
                if *glow_gold { Some(MC_GOLD) } else { None },
            );
        } else if *glow_gold {
            painter.rect_stroke(
                sr,
                CornerRadius::ZERO,
                Stroke::new(2.0, MC_GOLD),
                StrokeKind::Inside,
            );
        }
        paint_icon_or_fallback(&painter, atlas, icon_key, sr.shrink(2.5 * hb_px), Color32::WHITE);

        // Cooldown dark sweep overlay
        if *cd_frac > 0.01 {
            let wipe_h = sr.height() * *cd_frac;
            painter.rect_filled(
                Rect::from_min_size(pos2(sr.min.x, sr.max.y - wipe_h), vec2(sr.width(), wipe_h)),
                CornerRadius::ZERO,
                Color32::from_rgba_unmultiplied(8, 10, 16, 155),
            );
        }

        // Top-left keybind micro tag
        paint_pixel_text(
            &painter,
            pos2(sr.min.x + 2.0 * s, sr.min.y + 1.0 * s),
            Align2::LEFT_TOP,
            *key_lbl,
            FontId::monospace((7.6 * s).clamp(6.8, 9.5)),
            Color32::from_rgb(206, 214, 232),
        );
        // Bottom-right count / cooldown
        paint_pixel_text(
            &painter,
            pos2(sr.max.x - 2.0 * s, sr.max.y - 1.0 * s),
            Align2::RIGHT_BOTTOM,
            count_lbl,
            FontId::monospace((9.2 * s).clamp(7.8, 11.5)),
            if *glow_gold { MC_GOLD } else { Color32::WHITE },
        );

        // Active hotbar selection highlight (24x23 in vanilla MC centered on slot)
        if i == selected_slot {
            let sel_r = Rect::from_center_size(slot_center, vec2(24.0 * hb_px, 23.0 * hb_px));
            if let Some(tex) = atlas.get("hud:hotbar_selection") {
                painter.image(tex, sel_r, UV_FULL, Color32::WHITE);
            } else {
                painter.rect_stroke(
                    sr.expand(2.0),
                    CornerRadius::ZERO,
                    Stroke::new(2.2, Color32::WHITE),
                    StrokeKind::Inside,
                );
            }
        }
    }

    // ── Minecraft XP Bar + Glowing Lime Level Number ─────────────────────────
    let hud_w = (336.0 * s).min(rect.width() - 120.0 * s).max(hb_w);
    let xp_h = (9.0 * s).clamp(7.0, 11.5);
    let xp_rect = Rect::from_center_size(
        pos2(cx, hb_rect.min.y - 6.0 * s - xp_h * 0.5),
        vec2(hud_w, xp_h),
    );
    let xp_frac = (eng.xp / eng.xp_to_next.max(1.0)).clamp(0.0, 1.0);
    paint_mc_xp_bar(&painter, atlas, xp_rect, xp_frac);

    // Classic glowing lime level number centered directly over XP bar (pops dynamically on level-up!)
    let lvl_font_sz = ((15.5 * s) * (1.0 + level_pulse * 0.38)).clamp(12.0, 26.0);
    let lvl_col = lerp_color(MC_XP_LIME, Color32::from_rgb(255, 248, 128), level_pulse);
    paint_heavy_outlined_text(
        &painter,
        pos2(cx, xp_rect.min.y - 3.5 * s - level_pulse * 4.5 * s),
        Align2::CENTER_CENTER,
        format!("{}", eng.level),
        FontId::monospace(lvl_font_sz),
        lvl_col,
        (1.6 + level_pulse * 0.7) * s,
    );

    // ── Hearts + Absorption Hearts (Left) & Hunger Drumsticks (Right) ────────
    let pip_sz = (13.0 * s).clamp(9.5, 16.0);
    let pip_step = pip_sz + 1.0 * s;
    let hearts_y = xp_rect.min.y - 5.0 * s - pip_sz;
    let total_heart_slots = ((eng.max_hp / 2.0).ceil() as usize).clamp(1, 20);
    let flash_white = eng.hurt_flash > 0.06;

    for i in 0..total_heart_slots {
        let row = i / 10;
        let col = i % 10;
        let hr = Rect::from_min_size(
            pos2(xp_rect.min.x + col as f32 * pip_step, hearts_y - row as f32 * (pip_sz + 2.0 * s)),
            vec2(pip_sz, pip_sz),
        );
        let full_thresh = (i as f32 + 1.0) * 2.0;
        let half_thresh = i as f32 * 2.0 + 0.5;
        let state = if eng.hp >= full_thresh - 0.05 {
            2
        } else if eng.hp >= half_thresh {
            1
        } else {
            0
        };
        paint_mc_heart(&painter, atlas, hr, state, false, flash_white);
    }

    // Golden Absorption Hearts stacked cleanly above red hearts
    let heart_rows = total_heart_slots.div_ceil(10);
    let mut upper_left_y = hearts_y - heart_rows as f32 * (pip_sz + 2.0 * s);
    if eng.absorption_hp > 0.05 {
        let abs_slots = ((eng.absorption_hp / 2.0).ceil() as usize).clamp(1, 10);
        for i in 0..abs_slots {
            let hr = Rect::from_min_size(
                pos2(xp_rect.min.x + i as f32 * pip_step, upper_left_y),
                vec2(pip_sz, pip_sz),
            );
            let full_thresh = (i as f32 + 1.0) * 2.0;
            let state = if eng.absorption_hp >= full_thresh - 0.05 {
                2
            } else {
                1
            };
            paint_mc_heart(&painter, atlas, hr, state, true, false);
        }
        upper_left_y -= pip_sz + 2.0 * s;
    }

    // Armor Row (10 icons above hearts/absorption on left!)
    let total_armor = eng.total_armor().clamp(0.0, 20.0);
    if total_armor > 0.05 || eng.armor.iter().any(|t| *t != ArmorTier::None) {
        for i in 0..10usize {
            let ar = Rect::from_min_size(
                pos2(xp_rect.min.x + i as f32 * pip_step, upper_left_y),
                vec2(pip_sz, pip_sz),
            );
            let full_thresh = (i as f32 + 1.0) * 2.0;
            let half_thresh = i as f32 * 2.0 + 0.5;
            let state = if total_armor >= full_thresh - 0.05 {
                2
            } else if total_armor >= half_thresh {
                1
            } else {
                0
            };
            paint_mc_armor_pip(&painter, atlas, ar, state);
        }
    }

    // Hunger / Stamina Drumsticks Row (10 icons right-to-left on right!)
    let hunger = eng.hunger.clamp(0.0, 20.0);
    for i in 0..10usize {
        let fr = Rect::from_min_size(
            pos2(xp_rect.max.x - pip_sz - i as f32 * pip_step, hearts_y),
            vec2(pip_sz, pip_sz),
        );
        let full_thresh = (i as f32 + 1.0) * 2.0;
        let half_thresh = i as f32 * 2.0 + 0.5;
        let state = if hunger >= full_thresh - 0.05 {
            2
        } else if hunger >= half_thresh {
            1
        } else {
            0
        };
        paint_mc_food_pip(&painter, atlas, fr, state);
    }

    // ── Center-Screen Totem of Undying Pop Animation ─────────────────────────
    if eng.totem_pop_timer > 0.01 {
        paint_totem_pop_animation(&painter, rect, eng, atlas, s);
        hud_animating = true;
    }

    if hud_animating {
        ui.ctx().request_repaint();
    }

    action
}

// ═════════════════════════════════════════════════════════════════════════════
// 3. LEVEL-UP 3-CARD MODAL OVERLAY (STAGGERED 3D FLIP + DYNAMIC HOVER + BURST)
// ═════════════════════════════════════════════════════════════════════════════

pub fn draw_survivors_levelup_overlay(
    ui: &mut Ui,
    rect: Rect,
    eng: &SurvivorsEngine,
    atlas: &SurvivorsTextureAtlas,
) -> SurvivorsUiAction {
    let mut action = SurvivorsUiAction::None;
    let s = ui_scale(rect);
    let dt = ui.input(|i| i.stable_dt.max(1.0 / 120.0)).min(0.05);

    egui::Area::new(ui.scope_id().with("survivors_levelup_modal"))
        .order(egui::Order::Foreground)
        .fixed_pos(rect.min)
        .movable(false)
        .constrain(false)
        .show(ui.ctx(), |ui| {
            ui.set_clip_rect(rect);
            let _ = ui.allocate_space(rect.size());
            let painter = ui.painter_at(rect);

            // Dark semi-transparent backdrop dimming the frozen horde
            painter.rect_filled(
                rect,
                CornerRadius::ZERO,
                Color32::from_rgba_unmultiplied(6, 7, 12, 192),
            );

            let cx = rect.center().x;
            let time_s = eng.elapsed_s + eng.menu_time_s + ui.input(|i| i.time as f32);

            let mut bank = SurvivorsOverlayAnimBank::take(ui.ctx());
            let sig = (
                eng.level,
                eng.levelup_choices
                    .iter()
                    .map(|c| c.id.clone())
                    .collect::<Vec<_>>(),
            );
            let sig_changed = bank.last_levelup_sig.as_ref() != Some(&sig);
            let fresh_reset = eng.levelup_anim_t < 0.04 && bank.last_levelup_anim_t >= 0.04;
            if sig_changed || fresh_reset {
                let first_load = bank.last_levelup_sig.is_none();
                bank.animator.reset_prefix("lvl_card_");
                bank.animator.reset_prefix("lvl_btn_");
                bank.animator.reset_prefix("lvl_header");
                // Instant snapshot / test parity: if already entered on first mount, seed settled age
                if first_load && eng.levelup_anim_t >= 0.45 {
                    for i in 0..3 {
                        let st = bank.animator.states.entry(format!("lvl_card_{i}")).or_default();
                        st.age_s = eng.levelup_anim_t;
                        st.phase = UiAnimPhase::Idle;
                    }
                    for k in ["lvl_btn_reroll", "lvl_btn_skip", "lvl_header"] {
                        let st = bank.animator.states.entry(k.to_string()).or_default();
                        st.age_s = eng.levelup_anim_t;
                        st.phase = UiAnimPhase::Idle;
                    }
                }
                bank.last_levelup_sig = Some(sig);
            }
            bank.last_levelup_anim_t = eng.levelup_anim_t;

            let mut any_animating = eng.levelup_selected_idx.is_some();

            // Card dimensions matching the video (~194x276 scaled responsively)
            let card_gap = (18.0 * s).min(rect.width() * 0.025);
            let card_w = (194.0 * s)
                .min((rect.width() - 48.0 - card_gap * 2.0) / 3.0)
                .max(132.0);
            let card_h = (276.0 * s).min(rect.height() * 0.56).max(194.0);
            let cards_count = eng.levelup_choices.len().clamp(1, 3);
            let total_cards_w =
                card_w * cards_count as f32 + card_gap * (cards_count.saturating_sub(1)) as f32;
            let cards_top = (rect.center().y - card_h * 0.46)
                .clamp(rect.min.y + 88.0 * s, rect.max.y - card_h - 68.0 * s);

            // Header: LEVEL UP! (white) + {level} (warm gold) with Banner Punch entrance
            let header_cfg = UiReactionConfig::banner_punch();
            let header_tr = bank.animator.step_widget(
                "lvl_header",
                dt,
                false,
                false,
                false,
                false,
                false,
                &header_cfg,
            );
            if header_tr.phase == UiAnimPhase::Entering {
                any_animating = true;
            }
            let header_y = (cards_top - 58.0 * s).max(rect.min.y + 26.0 * s);
            let header_sc = ((header_tr.scale.x + header_tr.scale.y) * 0.5).clamp(0.55, 1.25);
            let h_font = FontId::proportional((31.0 * s * header_sc).clamp(18.0, 44.0));
            let lvl_str = format!("{}", eng.level);
            let g_title = painter.layout_no_wrap(
                "LEVEL UP! ".to_string(),
                h_font.clone(),
                Color32::WHITE,
            );
            let g_lvl = painter.layout_no_wrap(lvl_str.clone(), h_font.clone(), MC_GOLD);
            let left_x = cx - (g_title.size().x + g_lvl.size().x) * 0.5;
            paint_outlined_text(
                &painter,
                pos2(left_x, header_y),
                Align2::LEFT_CENTER,
                "LEVEL UP! ",
                h_font.clone(),
                header_tr.apply_alpha(Color32::WHITE),
            );
            paint_outlined_text(
                &painter,
                pos2(left_x + g_title.size().x, header_y),
                Align2::LEFT_CENTER,
                lvl_str,
                h_font,
                header_tr.apply_alpha(MC_GOLD),
            );

            let sub_text = if eng.levelup_selected_idx.is_some() {
                "UPGRADE LOCKED IN!".to_string()
            } else if eng.pending_levelups > 1 {
                format!("CHOOSE AN UPGRADE  (+{} MORE)", eng.pending_levelups - 1)
            } else {
                "CHOOSE AN UPGRADE".to_string()
            };
            paint_pixel_text(
                &painter,
                pos2(cx, header_y + 24.0 * s),
                Align2::CENTER_CENTER,
                sub_text,
                FontId::monospace((11.5 * s).clamp(9.0, 14.0)),
                header_tr.apply_alpha(if eng.levelup_selected_idx.is_some() {
                    MC_GOLD
                } else {
                    Color32::from_rgb(220, 228, 242)
                }),
            );

            // Pass 1: Stable hit-test rects for all cards (prevents hover-lift edge oscillation!)
            let start_x = cx - total_cards_w * 0.5;
            let can_pick = eng.levelup_selected_idx.is_none();
            let mut card_slots: Vec<(usize, Rect, egui::Response)> = Vec::with_capacity(cards_count);
            for i in 0..eng.levelup_choices.len().min(3) {
                let base_rect = Rect::from_min_size(
                    pos2(start_x + i as f32 * (card_w + card_gap), cards_top),
                    vec2(card_w, card_h),
                );
                let resp = ui.interact(
                    base_rect,
                    ui.scope_id().with(("levelup_card", i)),
                    if can_pick { Sense::click() } else { Sense::hover() },
                );
                if can_pick && resp.clicked() {
                    action = SurvivorsUiAction::PickUpgradeCard(i);
                }
                card_slots.push((i, base_rect, resp));
            }

            let hovered_idx = if can_pick {
                card_slots
                    .iter()
                    .find(|(_, _, resp)| resp.hovered())
                    .map(|(i, _, _)| *i)
            } else {
                None
            };
            let any_hovered = hovered_idx.is_some();

            // Pass 2: Step reactive transforms for all 3 cards & sort so hovered/selected draws ON TOP!
            let mut draw_cards: Vec<(usize, Rect, UiTransform2D, bool, bool)> =
                Vec::with_capacity(card_slots.len());
            for (i, base_rect, resp) in &card_slots {
                let cfg = UiReactionConfig::upgrade_card(*i);
                let is_selected = eng.levelup_selected_idx == Some(*i);
                let is_exiting = eng.levelup_selected_idx.is_some_and(|sel| sel != *i);
                let is_hovered = can_pick && resp.hovered();
                let is_pressed = can_pick && resp.is_pointer_button_down_on();
                let key = format!("lvl_card_{i}");
                let mut tr = bank.animator.step_widget(
                    &key,
                    dt,
                    is_hovered,
                    is_pressed,
                    is_selected,
                    is_exiting,
                    any_hovered,
                    &cfg,
                );
                let state_busy = bank.animator.states.get(&key).is_some_and(|st| {
                    st.hover_t > 0.005
                        || st.press_t > 0.005
                        || (st.sheen_t >= -0.25 && st.sheen_t <= 1.25)
                });
                if matches!(
                    tr.phase,
                    UiAnimPhase::Entering
                        | UiAnimPhase::Hovered
                        | UiAnimPhase::Pressed
                        | UiAnimPhase::Selected
                        | UiAnimPhase::Exiting
                ) || tr.flash > 0.01
                    || state_busy
                {
                    any_animating = true;
                }
                tr.offset *= s;
                let anim_rect = tr.apply_to_rect(*base_rect);
                draw_cards.push((*i, anim_rect, tr, is_hovered, is_selected));
            }

            // Paint unselected / unhovered cards first, hovered / selected card last so it pops cleanly above siblings
            draw_cards.sort_by_key(|(i, _, _, hov, sel)| (usize::from(*sel) * 2 + usize::from(*hov), *i));
            for (i, anim_rect, tr, is_hovered, is_selected) in draw_cards {
                if tr.alpha <= 0.02 {
                    continue;
                }
                let card = &eng.levelup_choices[i];
                // Lift the floating [1] / [2] / [3] keycap badge together with the animated card!
                let key_accent = if is_selected || is_hovered {
                    Some(MC_GOLD)
                } else {
                    None
                };
                paint_keycap_badge_alpha(
                    &painter,
                    pos2(anim_rect.center().x, anim_rect.min.y - 17.0 * s),
                    vec2(26.0 * s, 22.0 * s),
                    &format!("{}", i + 1),
                    key_accent,
                    tr.alpha,
                );

                paint_upgrade_card_reactive(
                    &painter,
                    anim_rect,
                    card,
                    atlas,
                    is_hovered || is_selected,
                    tr,
                    if is_selected { Some(time_s) } else { None },
                    time_s,
                    s,
                );
            }

            // Bottom Row: Animated [R] REROLL & [X] SKIP Chunky Stone Buttons with Elevated Charge Badges
            let btn_w = (156.0 * s).min((rect.width() - 60.0) * 0.45);
            let btn_h = (36.0 * s).clamp(28.0, 42.0);
            let btn_gap = 22.0 * s;
            let btn_y = (cards_top + card_h + 28.0 * s).min(rect.max.y - btn_h - 12.0 * s);

            let reroll_rect = Rect::from_min_size(
                pos2(cx - btn_gap * 0.5 - btn_w, btn_y),
                vec2(btn_w, btn_h),
            );
            let skip_rect = Rect::from_min_size(
                pos2(cx + btn_gap * 0.5, btn_y),
                vec2(btn_w, btn_h),
            );

            let btns_exiting = eng.levelup_selected_idx.is_some();
            let btn_cfg = UiReactionConfig::action_button();

            // [R] REROLL button
            let rr_enabled = eng.rerolls_left > 0 && can_pick;
            let rr_resp = ui.interact(
                reroll_rect,
                ui.scope_id().with("lvl_reroll"),
                if rr_enabled { Sense::click() } else { Sense::hover() },
            );
            let mut rr_tr = bank.animator.step_widget(
                "lvl_btn_reroll",
                dt,
                rr_enabled && rr_resp.hovered(),
                rr_enabled && rr_resp.is_pointer_button_down_on(),
                false,
                btns_exiting,
                false,
                &btn_cfg,
            );
            rr_tr.offset *= s;
            let rr_draw = rr_tr.apply_to_rect(reroll_rect);
            if matches!(
                rr_tr.phase,
                UiAnimPhase::Entering | UiAnimPhase::Hovered | UiAnimPhase::Pressed | UiAnimPhase::Exiting
            ) || (rr_tr.sheen_t >= -0.25 && rr_tr.sheen_t <= 1.25)
            {
                any_animating = true;
            }
            if rr_tr.alpha > 0.02 {
                let rr_badge = Rect::from_center_size(
                    pos2(rr_draw.center().x, rr_draw.min.y - 16.0 * s),
                    vec2(28.0 * s, 16.0 * s),
                );
                paint_mc_bevel_panel(
                    &painter,
                    rr_badge,
                    rr_tr.apply_alpha(if eng.rerolls_left > 0 {
                        Color32::from_rgb(56, 44, 16)
                    } else {
                        Color32::from_rgb(28, 30, 36)
                    }),
                    rr_tr.apply_alpha(if eng.rerolls_left > 0 { MC_GOLD } else { MC_BEVEL_DARK }),
                    rr_tr.apply_alpha(MC_BLACK),
                    rr_tr.apply_alpha(MC_BLACK),
                );
                paint_pixel_text(
                    &painter,
                    rr_badge.center(),
                    Align2::CENTER_CENTER,
                    format!("{}", eng.rerolls_left),
                    FontId::monospace((9.5 * s).clamp(8.0, 11.0)),
                    rr_tr.apply_alpha(if eng.rerolls_left > 0 { MC_GOLD } else { MC_TEXT_MUTED }),
                );
                paint_mc_button_transformed(
                    &painter,
                    rr_draw,
                    "REROLL",
                    Some("R"),
                    if rr_enabled {
                        McButtonStyle::Stone
                    } else {
                        McButtonStyle::Disabled
                    },
                    rr_enabled && rr_resp.hovered(),
                    rr_tr,
                );
            }
            if rr_enabled && rr_resp.clicked() {
                action = SurvivorsUiAction::RerollCards;
            }

            // [X] SKIP button
            let sk_enabled = eng.skips_left > 0 && can_pick;
            let sk_resp = ui.interact(
                skip_rect,
                ui.scope_id().with("lvl_skip"),
                if sk_enabled { Sense::click() } else { Sense::hover() },
            );
            let mut sk_tr = bank.animator.step_widget(
                "lvl_btn_skip",
                dt,
                sk_enabled && sk_resp.hovered(),
                sk_enabled && sk_resp.is_pointer_button_down_on(),
                false,
                btns_exiting,
                false,
                &btn_cfg,
            );
            sk_tr.offset *= s;
            let sk_draw = sk_tr.apply_to_rect(skip_rect);
            if matches!(
                sk_tr.phase,
                UiAnimPhase::Entering | UiAnimPhase::Hovered | UiAnimPhase::Pressed | UiAnimPhase::Exiting
            ) || (sk_tr.sheen_t >= -0.25 && sk_tr.sheen_t <= 1.25)
            {
                any_animating = true;
            }
            if sk_tr.alpha > 0.02 {
                let sk_badge = Rect::from_center_size(
                    pos2(sk_draw.center().x, sk_draw.min.y - 16.0 * s),
                    vec2(28.0 * s, 16.0 * s),
                );
                paint_mc_bevel_panel(
                    &painter,
                    sk_badge,
                    sk_tr.apply_alpha(if eng.skips_left > 0 {
                        Color32::from_rgb(18, 48, 34)
                    } else {
                        Color32::from_rgb(28, 30, 36)
                    }),
                    sk_tr.apply_alpha(if eng.skips_left > 0 {
                        MC_EMERALD
                    } else {
                        MC_BEVEL_DARK
                    }),
                    sk_tr.apply_alpha(MC_BLACK),
                    sk_tr.apply_alpha(MC_BLACK),
                );
                paint_pixel_text(
                    &painter,
                    sk_badge.center(),
                    Align2::CENTER_CENTER,
                    format!("{}", eng.skips_left),
                    FontId::monospace((9.5 * s).clamp(8.0, 11.0)),
                    sk_tr.apply_alpha(if eng.skips_left > 0 {
                        MC_EMERALD
                    } else {
                        MC_TEXT_MUTED
                    }),
                );
                paint_mc_button_transformed(
                    &painter,
                    sk_draw,
                    "SKIP",
                    Some("X"),
                    if sk_enabled {
                        McButtonStyle::Stone
                    } else {
                        McButtonStyle::Disabled
                    },
                    sk_enabled && sk_resp.hovered(),
                    sk_tr,
                );
            }
            if sk_enabled && sk_resp.clicked() {
                action = SurvivorsUiAction::SkipCards;
            }

            SurvivorsOverlayAnimBank::store(ui.ctx(), bank);
            if any_animating {
                ui.ctx().request_repaint();
            }
        });

    action
}

// ═════════════════════════════════════════════════════════════════════════════
// 4. CHEST REWARD MODAL OVERLAY (ROTATING GOLDEN RAYS + SPRING POP + SHEEN)
// ═════════════════════════════════════════════════════════════════════════════

pub fn draw_survivors_chest_reward_overlay(
    ui: &mut Ui,
    rect: Rect,
    eng: &SurvivorsEngine,
    atlas: &SurvivorsTextureAtlas,
) -> SurvivorsUiAction {
    let mut action = SurvivorsUiAction::None;
    let s = ui_scale(rect);
    let dt = ui.input(|i| i.stable_dt.max(1.0 / 120.0)).min(0.05);

    egui::Area::new(ui.scope_id().with("survivors_chest_reward_modal"))
        .order(egui::Order::Foreground)
        .fixed_pos(rect.min)
        .movable(false)
        .constrain(false)
        .show(ui.ctx(), |ui| {
            ui.set_clip_rect(rect);
            let _ = ui.allocate_space(rect.size());
            let painter = ui.painter_at(rect);

            painter.rect_filled(
                rect,
                CornerRadius::ZERO,
                Color32::from_rgba_unmultiplied(8, 7, 14, 196),
            );

            let mut bank = SurvivorsOverlayAnimBank::take(ui.ctx());
            bank.chest_ray_time += dt;
            let chest_sig = (
                eng.chest_reward_title.clone(),
                eng.chest_reward_emeralds,
                eng.chest_reward_card
                    .as_ref()
                    .map(|c| c.id.clone())
                    .unwrap_or_default(),
            );
            let sig_changed = bank.last_chest_sig.as_ref() != Some(&chest_sig);
            let fresh_reset = eng.chest_anim_t < 0.04 && bank.last_chest_anim_t >= 0.04;
            if sig_changed || fresh_reset {
                let first_load = bank.last_chest_sig.is_none();
                bank.animator.reset_prefix("chest_");
                if first_load && eng.chest_anim_t >= 0.45 {
                    for k in ["chest_card", "chest_header", "chest_claim"] {
                        let st = bank.animator.states.entry(k.to_string()).or_default();
                        st.age_s = eng.chest_anim_t;
                        st.phase = UiAnimPhase::Idle;
                    }
                }
                bank.last_chest_sig = Some(chest_sig);
            }
            bank.last_chest_anim_t = eng.chest_anim_t;

            let time_s = eng.elapsed_s + eng.menu_time_s + bank.chest_ray_time;
            let cx = rect.center().x;
            let card_w = (224.0 * s).min(rect.width() * 0.56).max(168.0);
            let card_h = (304.0 * s).min(rect.height() * 0.56).max(204.0);
            let base_card_rect = Rect::from_center_size(
                pos2(cx, rect.center().y - 6.0 * s),
                vec2(card_w, card_h),
            );

            // Header with BouncePunch entrance
            let header_tr = bank.animator.step_widget(
                "chest_header",
                dt,
                false,
                false,
                false,
                false,
                false,
                &UiReactionConfig::banner_punch(),
            );
            let header_sc = ((header_tr.scale.x + header_tr.scale.y) * 0.5).clamp(0.6, 1.2);
            let header_y = (base_card_rect.min.y - 44.0 * s).max(rect.min.y + 24.0 * s);
            paint_outlined_text(
                &painter,
                pos2(cx, header_y),
                Align2::CENTER_CENTER,
                "TREASURE CHEST OPENED!",
                FontId::proportional((26.0 * s * header_sc).clamp(16.0, 36.0)),
                header_tr.apply_alpha(MC_GOLD),
            );
            if !eng.chest_reward_title.is_empty() {
                paint_pixel_text(
                    &painter,
                    pos2(cx, header_y + 22.0 * s),
                    Align2::CENTER_CENTER,
                    &eng.chest_reward_title,
                    FontId::monospace((11.0 * s).clamp(9.0, 13.0)),
                    header_tr.apply_alpha(Color32::from_rgb(230, 236, 246)),
                );
            }

            // Explosive CardFlipStagger + EaseOutBack spring pop + glossy sheen + golden rays!
            let card_resp = ui.interact(
                base_card_rect,
                ui.scope_id().with("chest_card"),
                Sense::click(),
            );
            let mut chest_cfg = UiReactionConfig::upgrade_card(0);
            chest_cfg.enter_preset = UiMotionPreset::CardFlipStagger;
            chest_cfg.enter_easing = UiEasing::EaseOutBack;
            chest_cfg.enter_duration_s = 0.34;
            chest_cfg.hover_scale = 1.06;
            chest_cfg.hover_lift_px = 10.0;
            chest_cfg.hover_sheen = true;

            let mut card_tr = bank.animator.step_widget(
                "chest_card",
                dt,
                card_resp.hovered(),
                card_resp.is_pointer_button_down_on(),
                false,
                false,
                false,
                &chest_cfg,
            );
            card_tr.offset *= s;

            // Periodic celebratory golden sheen sweep & reveal pop flash on fresh open!
            if let Some(st) = bank.animator.states.get("chest_card") {
                if st.age_s < 0.28 {
                    card_tr.flash = card_tr.flash.max((1.0 - st.age_s / 0.28) * 0.55);
                }
                if card_tr.sheen_t < -0.25 {
                    let cycle = (st.age_s % 2.4) / 0.72;
                    if cycle <= 1.25 {
                        card_tr.sheen_t = cycle - 0.15;
                    }
                }
            }
            card_tr.glow = card_tr.glow.max(0.45 + 0.25 * (time_s * 3.8).sin().abs());

            let anim_card_rect = card_tr.apply_to_rect(base_card_rect);

            // Rotating golden light rays radiating behind the revealed reward card!
            paint_chest_golden_rays(
                &painter,
                anim_card_rect.center(),
                card_h * 0.86,
                time_s,
                card_tr.alpha,
            );

            // Single Glowing Reward Card
            if let Some(card) = &eng.chest_reward_card {
                paint_upgrade_card_reactive(
                    &painter,
                    anim_card_rect,
                    card,
                    atlas,
                    card_resp.hovered(),
                    card_tr,
                    Some(time_s),
                    time_s,
                    s,
                );
                if card_resp.clicked() {
                    action = SurvivorsUiAction::DismissChestReward;
                }
            } else {
                paint_mc_bevel_panel(
                    &painter,
                    anim_card_rect,
                    card_tr.apply_alpha(MC_PANEL_BG),
                    card_tr.apply_alpha(MC_GOLD),
                    card_tr.apply_alpha(MC_BEVEL_DARK),
                    card_tr.apply_alpha(MC_BLACK),
                );
                paint_outlined_text(
                    &painter,
                    anim_card_rect.center(),
                    Align2::CENTER_CENTER,
                    "TREASURE FOUND!",
                    FontId::proportional(18.0 * s),
                    card_tr.apply_alpha(MC_GOLD),
                );
            }

            // Emerald bonus pill
            let mut next_y = base_card_rect.max.y + 12.0 * s;
            if eng.chest_reward_emeralds > 0 {
                let pill_rect = Rect::from_center_size(
                    pos2(cx, next_y + 12.0 * s),
                    vec2(174.0 * s, 24.0 * s),
                );
                paint_mc_bevel_panel(
                    &painter,
                    pill_rect,
                    card_tr.apply_alpha(Color32::from_rgb(16, 46, 28)),
                    card_tr.apply_alpha(MC_EMERALD),
                    card_tr.apply_alpha(MC_BLACK),
                    card_tr.apply_alpha(MC_BLACK),
                );
                let em_r = Rect::from_center_size(
                    pos2(pill_rect.min.x + 16.0 * s, pill_rect.center().y),
                    vec2(16.0 * s, 16.0 * s),
                );
                paint_icon_or_fallback(
                    &painter,
                    atlas,
                    "item:minecraft:emerald",
                    em_r,
                    card_tr.apply_alpha(Color32::WHITE),
                );
                paint_pixel_text(
                    &painter,
                    pos2(pill_rect.center().x + 8.0 * s, pill_rect.center().y),
                    Align2::CENTER_CENTER,
                    format!("+{} EMERALDS", eng.chest_reward_emeralds),
                    FontId::monospace((11.5 * s).clamp(9.5, 13.5)),
                    card_tr.apply_alpha(MC_EMERALD),
                );
                next_y = pill_rect.max.y + 10.0 * s;
            }

            // Animated [E] CLAIM & CONTINUE button
            let btn_w = (286.0 * s).min(rect.width() - 36.0);
            let btn_h = (40.0 * s).clamp(32.0, 46.0);
            let base_btn_rect = Rect::from_center_size(
                pos2(cx, (next_y + btn_h * 0.5).min(rect.max.y - btn_h * 0.5 - 12.0 * s)),
                vec2(btn_w, btn_h),
            );
            let claim_resp = ui.interact(
                base_btn_rect,
                ui.scope_id().with("chest_claim_btn"),
                Sense::click(),
            );
            let mut claim_tr = bank.animator.step_widget(
                "chest_claim",
                dt,
                claim_resp.hovered(),
                claim_resp.is_pointer_button_down_on(),
                false,
                false,
                false,
                &UiReactionConfig::action_button(),
            );
            claim_tr.offset *= s;
            let anim_btn_rect = claim_tr.apply_to_rect(base_btn_rect);
            paint_mc_button_transformed(
                &painter,
                anim_btn_rect,
                "CLAIM & CONTINUE",
                Some("E"),
                McButtonStyle::Emerald,
                claim_resp.hovered(),
                claim_tr,
            );
            if claim_resp.clicked() {
                action = SurvivorsUiAction::DismissChestReward;
            }

            SurvivorsOverlayAnimBank::store(ui.ctx(), bank);
            // Continuously animate rotating golden rays & card sparkles while Chest Reward is open
            ui.ctx().request_repaint();
        });

    action
}

// ═════════════════════════════════════════════════════════════════════════════
// 5. PAUSE OVERLAY
// ═════════════════════════════════════════════════════════════════════════════

pub fn draw_survivors_pause_overlay(
    ui: &mut Ui,
    rect: Rect,
    eng: &SurvivorsEngine,
) -> SurvivorsUiAction {
    let mut action = SurvivorsUiAction::None;
    let s = ui_scale(rect);

    egui::Area::new(ui.scope_id().with("survivors_pause_modal"))
        .order(egui::Order::Foreground)
        .fixed_pos(rect.min)
        .movable(false)
        .constrain(false)
        .show(ui.ctx(), |ui| {
            ui.set_clip_rect(rect);
            let _ = ui.allocate_space(rect.size());
            let painter = ui.painter_at(rect);

            painter.rect_filled(
                rect,
                CornerRadius::ZERO,
                Color32::from_rgba_unmultiplied(6, 8, 12, 186),
            );

            let modal_w = (360.0 * s).min(rect.width() - 28.0);
            let modal_h = (318.0 * s).min(rect.height() - 28.0);
            let modal_rect = Rect::from_center_size(rect.center(), vec2(modal_w, modal_h));
            paint_mc_bevel_panel(
                &painter,
                modal_rect,
                MC_PANEL_BG,
                MC_BEVEL_LIGHT,
                MC_BEVEL_DARK,
                MC_BLACK,
            );

            let cx = modal_rect.center().x;
            paint_outlined_text(
                &painter,
                pos2(cx, modal_rect.min.y + 30.0 * s),
                Align2::CENTER_CENTER,
                "PAUSED",
                FontId::proportional((28.0 * s).clamp(20.0, 34.0)),
                MC_GOLD,
            );
            paint_pixel_text(
                &painter,
                pos2(cx, modal_rect.min.y + 56.0 * s),
                Align2::CENTER_CENTER,
                format!(
                    "{}  ·  LV. {}  ·  WAVE {}  ·  {} KILLS",
                    format_mm_ss(eng.elapsed_s),
                    eng.level,
                    eng.wave_number,
                    eng.kills
                ),
                FontId::monospace((10.0 * s).clamp(8.5, 12.0)),
                MC_TEXT_MUTED,
            );

            // Compact live build stats box
            let stats_rect = Rect::from_min_size(
                pos2(modal_rect.min.x + 18.0 * s, modal_rect.min.y + 72.0 * s),
                vec2(modal_rect.width() - 36.0 * s, 68.0 * s),
            );
            paint_mc_recessed_slot(&painter, stats_rect, MC_SLOT_BG, Some(MC_BLACK));
            let sfont = FontId::monospace((9.8 * s).clamp(8.0, 11.5));
            paint_pixel_text(
                &painter,
                pos2(stats_rect.min.x + 10.0 * s, stats_rect.min.y + 15.0 * s),
                Align2::LEFT_CENTER,
                format!("DMG x{:.2}   SPD x{:.2}", eng.damage_mult, eng.attack_speed_mult),
                sfont.clone(),
                Color32::WHITE,
            );
            paint_pixel_text(
                &painter,
                pos2(stats_rect.min.x + 10.0 * s, stats_rect.min.y + 34.0 * s),
                Align2::LEFT_CENTER,
                format!(
                    "CRIT {:.0}% (x{:.1})   AREA x{:.2}",
                    eng.crit_chance * 100.0,
                    eng.crit_damage_mult,
                    eng.area_mult
                ),
                sfont.clone(),
                Color32::from_rgb(255, 212, 108),
            );
            paint_pixel_text(
                &painter,
                pos2(stats_rect.min.x + 10.0 * s, stats_rect.min.y + 53.0 * s),
                Align2::LEFT_CENTER,
                format!(
                    "ARMOR {:.1}   DR {:.0}%   EMERALDS {}",
                    eng.total_armor(),
                    eng.damage_reduction_pct * 100.0,
                    eng.emeralds
                ),
                sfont,
                MC_EMERALD,
            );

            // 3 Action Buttons
            let btn_w = modal_rect.width() - 44.0 * s;
            let btn_h = (38.0 * s).clamp(30.0, 44.0);
            let btn_gap = 10.0 * s;
            let y0 = stats_rect.max.y + 16.0 * s;

            let resume_r = Rect::from_center_size(pos2(cx, y0 + btn_h * 0.5), vec2(btn_w, btn_h));
            let restart_r = Rect::from_center_size(
                pos2(cx, resume_r.max.y + btn_gap + btn_h * 0.5),
                vec2(btn_w, btn_h),
            );
            let title_r = Rect::from_center_size(
                pos2(cx, restart_r.max.y + btn_gap + btn_h * 0.5),
                vec2(btn_w, btn_h),
            );

            if paint_mc_button(
                ui,
                &painter,
                resume_r,
                "pause_resume",
                "RESUME",
                Some("Esc"),
                McButtonStyle::Emerald,
            )
            .clicked()
            {
                action = SurvivorsUiAction::TogglePause;
            }
            if paint_mc_button(
                ui,
                &painter,
                restart_r,
                "pause_restart",
                "RESTART RUN",
                None,
                McButtonStyle::Stone,
            )
            .clicked()
            {
                action = SurvivorsUiAction::RestartRun;
            }
            if paint_mc_button(
                ui,
                &painter,
                title_r,
                "pause_title",
                "TITLE MENU",
                None,
                McButtonStyle::Stone,
            )
                .clicked()
            {
                action = SurvivorsUiAction::ExitToTitle;
            }
        });

    action
}

// ═════════════════════════════════════════════════════════════════════════════
// 6. GAME OVER SUMMARY OVERLAY
// ═════════════════════════════════════════════════════════════════════════════

pub fn draw_survivors_gameover_overlay(
    ui: &mut Ui,
    rect: Rect,
    eng: &SurvivorsEngine,
    atlas: &SurvivorsTextureAtlas,
) -> SurvivorsUiAction {
    let mut action = SurvivorsUiAction::None;
    let s = ui_scale(rect);

    egui::Area::new(ui.scope_id().with("survivors_gameover_modal"))
        .order(egui::Order::Foreground)
        .fixed_pos(rect.min)
        .movable(false)
        .constrain(false)
        .show(ui.ctx(), |ui| {
            ui.set_clip_rect(rect);
            let _ = ui.allocate_space(rect.size());
            let painter = ui.painter_at(rect);

            painter.rect_filled(
                rect,
                CornerRadius::ZERO,
                Color32::from_rgba_unmultiplied(18, 6, 10, 206),
            );

            let modal_w = (548.0 * s).min(rect.width() - 24.0);
            let modal_h = (446.0 * s).min(rect.height() - 24.0);
            let modal_rect = Rect::from_center_size(rect.center(), vec2(modal_w, modal_h));
            paint_mc_bevel_panel(
                &painter,
                modal_rect,
                MC_PANEL_BG,
                MC_CRIMSON,
                Color32::from_rgb(76, 16, 22),
                MC_BLACK,
            );

            let cx = modal_rect.center().x;
            paint_outlined_text(
                &painter,
                pos2(cx, modal_rect.min.y + 30.0 * s),
                Align2::CENTER_CENTER,
                "GAME OVER — OVERRUN!",
                FontId::proportional((26.0 * s).clamp(18.0, 32.0)),
                Color32::from_rgb(255, 76, 76),
            );
            paint_pixel_text(
                &painter,
                pos2(cx, modal_rect.min.y + 52.0 * s),
                Align2::CENTER_CENTER,
                format!(
                    "DIFFICULTY: {}  ·  HERO: {}",
                    eng.config.difficulty.label().to_uppercase(),
                    eng.config.hero_skin.to_uppercase()
                ),
                FontId::monospace((10.0 * s).clamp(8.5, 11.5)),
                MC_TEXT_MUTED,
            );

            // 6-Tile Run Summary Grid (2 rows x 3 columns)
            let pad = 16.0 * s;
            let grid_gap = 8.0 * s;
            let grid_w = modal_rect.width() - pad * 2.0;
            let cell_w = (grid_w - grid_gap * 2.0) / 3.0;
            let cell_h = (46.0 * s).clamp(34.0, 52.0);
            let grid_y0 = modal_rect.min.y + 66.0 * s;

            let summary_tiles = [
                ("TIME SURVIVED", format_mm_ss(eng.elapsed_s), Color32::WHITE),
                ("LEVEL", format!("LV. {}", eng.level), MC_XP_LIME),
                ("WAVE", format!("WAVE {}", eng.wave_number), MC_GOLD),
                ("MOBS SLAIN", format!("{}", eng.kills), Color32::from_rgb(255, 132, 132)),
                ("CHAMPIONS", format!("{}", eng.champions_defeated), Color32::from_rgb(232, 136, 255)),
                ("EMERALDS", format!("{}", eng.emeralds), MC_EMERALD),
            ];
            for (idx, (lbl, val, val_col)) in summary_tiles.iter().enumerate() {
                let row = idx / 3;
                let col = idx % 3;
                let cr = Rect::from_min_size(
                    pos2(
                        modal_rect.min.x + pad + col as f32 * (cell_w + grid_gap),
                        grid_y0 + row as f32 * (cell_h + grid_gap),
                    ),
                    vec2(cell_w, cell_h),
                );
                paint_mc_recessed_slot(&painter, cr, MC_SLOT_BG, Some(MC_BLACK));
                paint_pixel_text(
                    &painter,
                    pos2(cr.center().x, cr.min.y + 13.0 * s),
                    Align2::CENTER_CENTER,
                    *lbl,
                    FontId::monospace((8.6 * s).clamp(7.5, 10.0)),
                    MC_TEXT_MUTED,
                );
                paint_pixel_text(
                    &painter,
                    pos2(cr.center().x, cr.max.y - 14.0 * s),
                    Align2::CENTER_CENTER,
                    val,
                    FontId::proportional((15.5 * s).clamp(12.0, 18.5)),
                    *val_col,
                );
            }

            // Top Weapons Damage Breakdown
            let bd_top = grid_y0 + (cell_h + grid_gap) * 2.0 + 6.0 * s;
            let btn_h = (38.0 * s).clamp(30.0, 44.0);
            let bd_bot = modal_rect.max.y - pad - btn_h - 12.0 * s;
            let bd_rect = Rect::from_min_max(
                pos2(modal_rect.min.x + pad, bd_top),
                pos2(modal_rect.max.x - pad, bd_bot.max(bd_top + 60.0)),
            );
            paint_mc_recessed_slot(&painter, bd_rect, MC_SLOT_BG, Some(MC_BLACK));
            paint_pixel_text(
                &painter,
                pos2(bd_rect.min.x + 10.0 * s, bd_rect.min.y + 12.0 * s),
                Align2::LEFT_CENTER,
                "TOP WEAPONS DAMAGE BREAKDOWN",
                FontId::monospace((9.5 * s).clamp(8.0, 11.0)),
                MC_GOLD,
            );

            let mut sorted_weapons = eng.weapons.clone();
            sorted_weapons.sort_by(|a, b| {
                b.total_damage_dealt
                    .partial_cmp(&a.total_damage_dealt)
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
            let max_dmg = sorted_weapons
                .first()
                .map(|w| w.total_damage_dealt.max(1.0))
                .unwrap_or(1.0);

            let list_top = bd_rect.min.y + 24.0 * s;
            let avail_h = (bd_rect.max.y - list_top - 6.0 * s).max(20.0);
            let show_n = sorted_weapons.len().min(5);
            if show_n == 0 {
                paint_pixel_text(
                    &painter,
                    bd_rect.center(),
                    Align2::CENTER_CENTER,
                    "No weapon damage recorded.",
                    FontId::monospace(10.5 * s),
                    MC_TEXT_MUTED,
                );
            } else {
                let row_h = (avail_h / show_n as f32).min(26.0 * s);
                for (i, w) in sorted_weapons.iter().take(show_n).enumerate() {
                    let ry = list_top + i as f32 * row_h;
                    let cy = ry + row_h * 0.5;
                    let ir = Rect::from_center_size(
                        pos2(bd_rect.min.x + 18.0 * s, cy),
                        vec2((row_h - 4.0).clamp(14.0, 20.0), (row_h - 4.0).clamp(14.0, 20.0)),
                    );
                    paint_icon_or_fallback(&painter, atlas, w.kind.icon_key(), ir, Color32::WHITE);

                    paint_pixel_text(
                        &painter,
                        pos2(ir.max.x + 6.0 * s, cy),
                        Align2::LEFT_CENTER,
                        format!("{} LV.{}", w.kind.name(), w.level),
                        FontId::monospace((9.5 * s).clamp(8.0, 11.5)),
                        Color32::WHITE,
                    );

                    // Proportional horizontal damage bar
                    let bar_x0 = bd_rect.min.x + bd_rect.width() * 0.44;
                    let bar_x1 = bd_rect.max.x - 66.0 * s;
                    if bar_x1 > bar_x0 + 24.0 {
                        let bar_r = Rect::from_min_max(
                            pos2(bar_x0, cy - 4.5 * s),
                            pos2(bar_x1, cy + 4.5 * s),
                        );
                        painter.rect_filled(bar_r, CornerRadius::ZERO, Color32::from_rgb(28, 32, 42));
                        let frac = (w.total_damage_dealt / max_dmg).clamp(0.0, 1.0) as f32;
                        let fill_col = if i == 0 { MC_GOLD } else { MC_EMERALD };
                        painter.rect_filled(
                            Rect::from_min_size(bar_r.min, vec2(bar_r.width() * frac, bar_r.height())),
                            CornerRadius::ZERO,
                            fill_col,
                        );
                        painter.rect_stroke(bar_r, CornerRadius::ZERO, Stroke::new(1.0, MC_BLACK), StrokeKind::Inside);
                    }

                    paint_pixel_text(
                        &painter,
                        pos2(bd_rect.max.x - 8.0 * s, cy),
                        Align2::RIGHT_CENTER,
                        format_damage(w.total_damage_dealt),
                        FontId::monospace((10.0 * s).clamp(8.5, 12.0)),
                        if i == 0 { MC_GOLD } else { Color32::WHITE },
                    );
                }
            }

            // Bottom Action Buttons: PLAY AGAIN & TITLE MENU
            let btn_y = modal_rect.max.y - pad - btn_h;
            let btn_gap = 12.0 * s;
            let play_w = (grid_w - btn_gap) * 0.62;
            let title_w = (grid_w - btn_gap) * 0.38;
            let play_rect = Rect::from_min_size(pos2(modal_rect.min.x + pad, btn_y), vec2(play_w, btn_h));
            let title_rect = Rect::from_min_size(pos2(play_rect.max.x + btn_gap, btn_y), vec2(title_w, btn_h));

            if paint_mc_button(
                ui,
                &painter,
                play_rect,
                "go_play_again",
                "PLAY AGAIN",
                None,
                McButtonStyle::Emerald,
            )
            .clicked()
            {
                action = SurvivorsUiAction::RestartRun;
            }
            if paint_mc_button(
                ui,
                &painter,
                title_rect,
                "go_title",
                "TITLE MENU",
                None,
                McButtonStyle::Stone,
            )
                .clicked()
            {
                action = SurvivorsUiAction::ExitToTitle;
            }
        });

    action
}

// ═════════════════════════════════════════════════════════════════════════════
// 7. WORLD-PROJECTED BALLISTIC POP-PUNCH FLOATING DAMAGE & PICKUP NUMBERS
// ═════════════════════════════════════════════════════════════════════════════

pub fn draw_survivors_floating_numbers(
    ui: &mut Ui,
    rect: Rect,
    eng: &SurvivorsEngine,
    vp_mat: Mat4,
) {
    let painter = ui.painter_at(rect);
    let s = ui_scale(rect);

    // Render at most the 36 newest floating numbers for silky 120+ FPS during mega-slams
    let start_idx = eng.floating_numbers.len().saturating_sub(36);
    for (idx, num) in eng.floating_numbers[start_idx..].iter().enumerate() {
        let Some(screen) = project_world_to_screen(vp_mat, rect, num.pos) else {
            continue;
        };
        if !rect.contains(screen) {
            continue;
        }
        let life_frac = (num.age / num.duration.max(0.01)).clamp(0.0, 1.0);
        // Smooth fade-out strictly during the final 25% of lifetime!
        let fade = if life_frac > 0.75 {
            (1.0 - (life_frac - 0.75) / 0.25).clamp(0.0, 1.0)
        } else {
            1.0
        };
        let alpha = ((num.color[3] as f32) * fade).round().clamp(0.0, 255.0) as u8;
        if alpha < 8 {
            continue;
        }

        // Crisp EaseOutBack pop-punch on first 0.15s (1.58x -> 1.0x)!
        let punch = if num.age < 0.15 {
            let p = (num.age / 0.15).clamp(0.0, 1.0);
            (1.58 - 0.58 * UiEasing::EaseOutBack.eval(p)).clamp(0.92, 1.62)
        } else {
            1.0
        };

        let is_numeric_dmg = num
            .text
            .as_bytes()
            .first()
            .is_some_and(|b| b.is_ascii_digit());
        let is_tier2 = num.is_crit || num.tier >= 2;
        let is_tier1 = !is_tier2 && num.tier == 1;

        let (base_px, col, outline_thick, micro_shake, font_is_prop) = if is_tier2 {
            // HUGE fiery crimson-red (#FF3B28) with hot gold flash (#FFE85C) on first 0.10s!
            let flash_t = (1.0 - num.age / 0.10).clamp(0.0, 1.0);
            let c = lerp_color(
                Color32::from_rgba_unmultiplied(255, 59, 40, alpha),
                Color32::from_rgba_unmultiplied(255, 232, 92, alpha),
                flash_t,
            );
            let px = (24.0 + (num.scale - 1.0).max(0.0) * 6.5).clamp(24.0, 28.0);
            // Subtle +/-2px impact micro-shake on spawn (first 0.12s)
            let shake = if num.age < 0.12 {
                let damp = 1.0 - num.age / 0.12;
                let seed = idx as f32 * 1.7 + num.age * 78.0;
                vec2(seed.sin() * 2.0 * damp * s, (seed * 1.37).cos() * 2.0 * damp * s)
            } else {
                EguiVec2::ZERO
            };
            (px, c, 2.2 * s, shake, true)
        } else if is_tier1 {
            // Radiant amber-gold (#FFD23F), 19-22px
            let c = Color32::from_rgba_unmultiplied(255, 210, 63, alpha);
            let px = (19.0 + (num.scale - 1.0).max(0.0) * 5.0).clamp(19.0, 22.0);
            (px, c, 1.9 * s, EguiVec2::ZERO, true)
        } else if is_numeric_dmg {
            // Tier 0 normal hit: crisp bright white (#FFFFFF), 16-18px
            let c = Color32::from_rgba_unmultiplied(255, 255, 255, alpha);
            let px = (16.0 + (num.scale - 0.9).max(0.0) * 4.0).clamp(16.0, 18.0);
            (px, c, 1.7 * s, EguiVec2::ZERO, false)
        } else {
            // Non-numeric pickup / status callouts (+Emerald, +HP, TOTEM SAVED!, -hurt)
            let c = Color32::from_rgba_unmultiplied(num.color[0], num.color[1], num.color[2], alpha);
            let px = (14.5 * num.scale).clamp(12.5, 23.0);
            (px, c, 1.8 * s, EguiVec2::ZERO, true)
        };

        let font_sz = (base_px * s * punch).clamp(11.0, 44.0);
        let font = if font_is_prop {
            FontId::proportional(font_sz)
        } else {
            FontId::monospace(font_sz)
        };
        let draw_pos = screen + micro_shake;

        paint_heavy_outlined_text(
            &painter,
            draw_pos,
            Align2::CENTER_CENTER,
            &num.text,
            font,
            col,
            outline_thick,
        );
    }
}

// ═════════════════════════════════════════════════════════════════════════════
// 8. WORLD-PROJECTED ENEMY HP BARS & `[E] Open chest` TOOLTIP
// ═════════════════════════════════════════════════════════════════════════════

fn enemy_label_height(kind: SurvivorEnemyKind) -> f32 {
    match kind {
        SurvivorEnemyKind::WardenChampion => 3.25,
        SurvivorEnemyKind::RavagerChampion => 2.65,
        SurvivorEnemyKind::Enderman => 3.05,
        SurvivorEnemyKind::Spider => 1.15,
        _ => 2.18,
    }
}

pub fn draw_survivors_world_labels(
    ui: &mut Ui,
    rect: Rect,
    eng: &SurvivorsEngine,
    vp_mat: Mat4,
) {
    let painter = ui.painter_at(rect);
    let s = ui_scale(rect);

    // 1. Mini crisp HP bars above damaged alive enemies (magenta/purple bar for Champions; capped to 28 closest!)
    let mut drawn_bars = 0usize;
    for enemy in &eng.enemies {
        if !enemy.alive {
            continue;
        }
        let is_champ = enemy.kind.is_champion();
        let damaged = enemy.hp < enemy.max_hp - 0.05;
        if !damaged && !is_champ {
            continue;
        }
        if !is_champ && drawn_bars >= 28 {
            continue;
        }
        let max_dist = if is_champ { 56.0 } else { 24.0 };
        if enemy.pos.distance(eng.player_pos) > max_dist {
            continue;
        }
        if !is_champ {
            drawn_bars += 1;
        }
        let anchor = enemy.pos + Vec3::Y * enemy_label_height(enemy.kind);
        let Some(screen) = project_world_to_screen(vp_mat, rect, anchor) else {
            continue;
        };
        if !rect.contains(screen) {
            continue;
        }

        let bar_w = if is_champ { 64.0 * s } else { 38.0 * s };
        let bar_h = if is_champ { 7.0 * s } else { 5.0 * s };
        let bar_rect = Rect::from_center_size(screen, vec2(bar_w, bar_h));

        painter.rect_filled(
            bar_rect.expand(1.4),
            CornerRadius::ZERO,
            Color32::from_rgba_unmultiplied(10, 10, 14, 224),
        );
        painter.rect_filled(
            bar_rect,
            CornerRadius::ZERO,
            if is_champ {
                Color32::from_rgb(48, 16, 62)
            } else {
                Color32::from_rgb(56, 16, 22)
            },
        );
        let frac = (enemy.hp / enemy.max_hp.max(1.0)).clamp(0.0, 1.0);
        let fill_col = if enemy.hit_flash > 0.04 {
            Color32::from_rgb(255, 232, 232)
        } else if is_champ {
            MC_BOSS_MAGENTA
        } else {
            MC_CRIMSON
        };
        painter.rect_filled(
            Rect::from_min_size(bar_rect.min, vec2(bar_rect.width() * frac, bar_rect.height())),
            CornerRadius::ZERO,
            fill_col,
        );
        painter.rect_stroke(
            bar_rect.expand(1.0),
            CornerRadius::ZERO,
            Stroke::new(
                if is_champ { 1.4 } else { 1.0 },
                if is_champ { MC_GOLD } else { MC_BLACK },
            ),
            StrokeKind::Outside,
        );

        if is_champ {
            paint_outlined_text(
                &painter,
                pos2(screen.x, bar_rect.min.y - 8.5 * s),
                Align2::CENTER_CENTER,
                enemy.kind.display_name(),
                FontId::monospace((9.5 * s).clamp(8.0, 11.5)),
                Color32::from_rgb(246, 178, 255),
            );
        } else if enemy.fuse_timer > 0.05 {
            paint_outlined_text(
                &painter,
                pos2(screen.x, bar_rect.min.y - 8.5 * s),
                Align2::CENTER_CENTER,
                "!",
                FontId::proportional((12.0 * s).clamp(10.0, 15.0)),
                MC_GOLD,
            );
        } else if enemy.root_timer > 0.05 {
            paint_pixel_text(
                &painter,
                pos2(screen.x, bar_rect.min.y - 7.5 * s),
                Align2::CENTER_CENTER,
                "BOUND",
                FontId::monospace((7.8 * s).clamp(7.0, 9.5)),
                Color32::from_rgb(198, 134, 255),
            );
        }
    }

    // 2. Video-Faithful `[E] Open chest` Dark Minecraft Tooltip Pill over Nearest Chest (<= 4.5 blocks)
    if let Some(chest) = eng.nearest_unopened_chest(4.5)
        && let Some(raw_screen) = project_world_to_screen(vp_mat, rect, chest.pos + Vec3::Y * 1.45)
        && rect.expand(36.0).contains(raw_screen)
    {
        let pill_w = 128.0 * s;
        let pill_h = 28.0 * s;
        let clamped_center = pos2(
            raw_screen
                .x
                .clamp(rect.min.x + pill_w * 0.5 + 8.0, rect.max.x - pill_w * 0.5 - 8.0),
            raw_screen
                .y
                .clamp(rect.min.y + pill_h + 8.0, rect.max.y - pill_h - 8.0),
        );
        let pill_rect = Rect::from_center_size(clamped_center, vec2(pill_w, pill_h));
        let rarity_col = card_palette(chest.rarity).top_fill;

        paint_mc_bevel_panel(
            &painter,
            pill_rect,
            Color32::from_rgba_unmultiplied(16, 18, 24, 236),
            rarity_col,
            MC_BEVEL_DARK,
            MC_BLACK,
        );

        // Downward pixel pointer triangle underneath pill
        let tip_y = pill_rect.max.y + 6.0 * s;
        painter.add(Shape::convex_polygon(
            vec![
                pos2(pill_rect.center().x - 5.0 * s, pill_rect.max.y - 1.0),
                pos2(pill_rect.center().x + 5.0 * s, pill_rect.max.y - 1.0),
                pos2(pill_rect.center().x, tip_y),
            ],
            Color32::from_rgba_unmultiplied(16, 18, 24, 236),
            Stroke::new(1.2, MC_BLACK),
        ));

        // Crisp [E] keycap on left + `Open chest` label
        paint_keycap_badge(
            &painter,
            pos2(pill_rect.min.x + 17.0 * s, pill_rect.center().y),
            vec2(20.0 * s, 19.0 * s),
            "E",
            Some(MC_GOLD),
        );
        paint_pixel_text(
            &painter,
            pos2(pill_rect.min.x + 33.0 * s, pill_rect.center().y),
            Align2::LEFT_CENTER,
            "Open chest",
            FontId::proportional((12.0 * s).clamp(10.0, 14.5)),
            Color32::WHITE,
        );
    }
}

// ═════════════════════════════════════════════════════════════════════════════
// UNIT TESTS
// ═════════════════════════════════════════════════════════════════════════════

#[cfg(test)]
mod tests {
    use super::*;
    use crate::survivors::types::{
        CardStatDelta, OwnedWeapon, PassiveUpgradeKind, SurvivorEnemy, SurvivorFloatingNumber,
        SurvivorFoxState, SurvivorWeaponKind, SurvivorWorldChest, SurvivorsConfig,
        SurvivorsDifficulty, UpgradePayload,
    };
    use glam::IVec3;
    use std::collections::BTreeMap;

    fn sample_card(rarity: CardRarity, title: &str, icon: &str, payload: UpgradePayload) -> UpgradeCard {
        UpgradeCard {
            id: format!("card_{title}"),
            title: title.to_string(),
            subtitle: "Crisp upgrade card preview text.".to_string(),
            rarity,
            next_level: 2,
            icon_key: icon.to_string(),
            stats: vec![
                CardStatDelta {
                    label: "DAMAGE".to_string(),
                    before: "24.0".to_string(),
                    after: "33.5".to_string(),
                },
                CardStatDelta {
                    label: "SIZE".to_string(),
                    before: "1.0x".to_string(),
                    after: "1.25x".to_string(),
                },
            ],
            payload,
        }
    }

    fn sample_engine() -> SurvivorsEngine {
        let mut passives = BTreeMap::new();
        passives.insert(PassiveUpgradeKind::Sharpness, 2);
        passives.insert(PassiveUpgradeKind::Haste, 1);
        passives.insert(PassiveUpgradeKind::CriticalChance, 3);

        let minimap_size = 16usize;
        let minimap_grid = (0..minimap_size * minimap_size)
            .map(|i| match i % 8 {
                0 => OverworldTileKind::Grass,
                1 => OverworldTileKind::ForestTree,
                2 => OverworldTileKind::CherryGrove,
                3 => OverworldTileKind::Water,
                4 => OverworldTileKind::Sand,
                5 => OverworldTileKind::DirtPath,
                6 => OverworldTileKind::StoneShrine,
                _ => OverworldTileKind::Campfire,
            })
            .collect();

        SurvivorsEngine {
            origin: IVec3::new(0, 64, 0),
            config: SurvivorsConfig {
                difficulty: SurvivorsDifficulty::Normal,
                hero_skin: "steve".to_string(),
                xp_gain_mult: 1.0,
                spawn_rate_mult: 1.0,
            },
            phase: SurvivorsPhase::Playing,
            elapsed_s: 127.5,
            menu_time_s: 2.0,
            rng_state: 42,
            next_id: 100,
            player_pos: Vec3::new(0.5, 65.0, 0.5),
            player_vel: Vec3::ZERO,
            player_yaw_deg: 45.0,
            player_altitude: 0.0,
            player_vertical_vel: 0.0,
            player_peak_altitude: 0.0,
            player_on_ground: true,
            player_walk_cycle: 0.0,
            player_swing_timer: 0.0,
            player_swing_weapon: SurvivorWeaponKind::Sword,
            player_lean_pitch: 0.0,
            player_bank_roll: 0.0,
            player_squash_y: 1.0,
            player_move_speed_norm: 0.0,
            hitstop_timer: 0.0,
            aim_world_pos: None,
            cam_yaw_deg: -135.0,
            cam_pitch_deg: 30.0,
            cam_yaw_smooth: -135.0,
            cam_focus: Vec3::new(0.5, 65.0, 0.5),
            cam_distance_smooth: 8.6,
            cam_pitch_smooth: 30.0,
            camera_zoom: 1.0,
            screen_shake: 0.0,
            hp: 6.0, // Low HP triggers red vignette!
            max_hp: 20.0,
            absorption_hp: 4.0,
            hunger: 15.0,
            invuln_timer: 0.0,
            hurt_flash: 0.25,
            level: 7,
            xp: 48.0,
            xp_to_next: 100.0,
            kills: 142,
            champions_defeated: 1,
            emeralds: 64,
            totems: 1,
            totem_pop_timer: 0.9,
            golden_apples: 3,
            wind_charges: 5,
            wind_charge_cooldown: 2.3,
            ender_pearl_cooldown: 4.1,
            heal_cooldown: 0.0,
            rerolls_left: 2,
            skips_left: 3,
            damage_mult: 1.45,
            attack_speed_mult: 1.3,
            move_speed: 6.8,
            area_mult: 1.2,
            crit_chance: 0.25,
            crit_damage_mult: 2.1,
            flat_armor: 10.0,
            damage_reduction_pct: 0.15,
            hp_regen_per_s: 0.5,
            jump_bonus: 0.2,
            pickup_radius: 5.5,
            xp_bonus_mult: 1.15,
            luck_bonus: 0.1,
            weapons: vec![
                OwnedWeapon {
                    kind: SurvivorWeaponKind::Sword,
                    level: 4,
                    cooldown_remaining: 0.2,
                    total_damage_dealt: 12_450.0,
                },
                OwnedWeapon {
                    kind: SurvivorWeaponKind::Mace,
                    level: 3,
                    cooldown_remaining: 0.0,
                    total_damage_dealt: 8_220.0,
                },
                OwnedWeapon {
                    kind: SurvivorWeaponKind::GiantGlove,
                    level: 2,
                    cooldown_remaining: 0.0,
                    total_damage_dealt: 4_110.0,
                },
            ],
            passives,
            armor: [
                ArmorTier::Diamond,
                ArmorTier::Iron,
                ArmorTier::Netherite,
                ArmorTier::Gold,
            ],
            active_hotbar_slot: 0,
            blaze_orbit_angle: 0.0,
            fox: SurvivorFoxState {
                active: true,
                pos: Vec3::new(3.0, 65.0, -2.0),
                yaw_deg: 0.0,
                bite_cooldown: 0.0,
                horizon_entity_id: None,
            },
            levelup_choices: vec![
                sample_card(
                    CardRarity::Common,
                    "SWORD",
                    "item:minecraft:diamond_sword",
                    UpgradePayload::Weapon(SurvivorWeaponKind::Sword),
                ),
                sample_card(
                    CardRarity::Epic,
                    "GIANT GLOVE",
                    "survivors:icon_giant_glove",
                    UpgradePayload::Weapon(SurvivorWeaponKind::GiantGlove),
                ),
                sample_card(
                    CardRarity::Legendary,
                    "ABYSS CHAINS",
                    "survivors:icon_abyss_chains",
                    UpgradePayload::Weapon(SurvivorWeaponKind::AbyssChains),
                ),
            ],
            levelup_anim_t: 1.0,
            levelup_selected_idx: None,
            levelup_select_timer: 0.0,
            pending_levelups: 2,
            chest_reward_card: Some(sample_card(
                CardRarity::Rare,
                "CARD DECK",
                "survivors:icon_card_deck",
                UpgradePayload::Weapon(SurvivorWeaponKind::CardDeck),
            )),
            chest_reward_title: "Overworld Relic".to_string(),
            chest_reward_emeralds: 25,
            chest_anim_t: 1.0,
            ui_animator: UiReactiveAnimator::new(),
            wave_number: 4,
            spawn_accumulator: 0.0,
            chest_spawn_timer: 10.0,
            next_champion_time_s: 150.0,
            champion_count_spawned: 1,
            announcement_title: "A champion has appeared!".to_string(),
            announcement_subtitle: "The Warden rises from the deep! Keep quiet.".to_string(),
            announcement_timer: 2.5,
            enemies: vec![
                SurvivorEnemy {
                    id: 1,
                    kind: SurvivorEnemyKind::WardenChampion,
                    pos: Vec3::new(4.0, 65.0, -4.0),
                    vel: Vec3::ZERO,
                    yaw_deg: 0.0,
                    hp: 420.0,
                    max_hp: 600.0,
                    speed: 3.0,
                    contact_damage: 6.0,
                    xp_value: 200.0,
                    radius: 1.1,
                    attack_cooldown: 0.0,
                    hit_flash: 0.0,
                    knockback_y: 0.0,
                    knockback_vy: 0.0,
                    hurt_tilt_deg: 0.0,
                    squash: 1.0,
                    dying: false,
                    death_timer: 0.0,
                    root_timer: 0.0,
                    fuse_timer: 0.0,
                    alive: true,
                    horizon_entity_id: None,
                },
                SurvivorEnemy {
                    id: 2,
                    kind: SurvivorEnemyKind::Creeper,
                    pos: Vec3::new(-2.0, 65.0, -3.0),
                    vel: Vec3::ZERO,
                    yaw_deg: 0.0,
                    hp: 12.0,
                    max_hp: 25.0,
                    speed: 3.2,
                    contact_damage: 4.0,
                    xp_value: 15.0,
                    radius: 0.55,
                    attack_cooldown: 0.0,
                    hit_flash: 0.1,
                    knockback_y: 0.25,
                    knockback_vy: 3.0,
                    hurt_tilt_deg: 18.0,
                    squash: 0.85,
                    dying: false,
                    death_timer: 0.0,
                    root_timer: 0.5,
                    fuse_timer: 0.6,
                    alive: true,
                    horizon_entity_id: None,
                },
            ],
            orbs: Vec::new(),
            chests: vec![SurvivorWorldChest {
                id: 10,
                cell: IVec3::new(2, 65, 1),
                pos: Vec3::new(2.5, 65.0, 1.5),
                rarity: CardRarity::Epic,
                opened: false,
                open_anim: 0.0,
                spawn_age: 1.0,
            }],
            projectiles: Vec::new(),
            slashes: Vec::new(),
            shockwaves: Vec::new(),
            chains: Vec::new(),
            sparks: Vec::new(),
            floating_numbers: vec![
                SurvivorFloatingNumber {
                    pos: Vec3::new(2.0, 66.5, -2.0),
                    vel: Vec3::new(0.9, 5.5, -0.6),
                    text: "94!".to_string(),
                    color: [255, 59, 40, 255],
                    scale: 1.4,
                    is_crit: true,
                    tier: 2,
                    age: 0.06,
                    duration: 1.0,
                },
                SurvivorFloatingNumber {
                    pos: Vec3::new(0.4, 66.4, -1.8),
                    vel: Vec3::new(-0.4, 4.6, 0.4),
                    text: "58".to_string(),
                    color: [255, 210, 63, 255],
                    scale: 1.15,
                    is_crit: false,
                    tier: 1,
                    age: 0.14,
                    duration: 1.0,
                },
                SurvivorFloatingNumber {
                    pos: Vec3::new(-1.0, 66.2, -1.5),
                    vel: Vec3::new(-0.8, 4.2, 0.5),
                    text: "28".to_string(),
                    color: [255, 255, 255, 255],
                    scale: 1.0,
                    is_crit: false,
                    tier: 0,
                    age: 0.3,
                    duration: 1.0,
                },
            ],
            minimap_grid,
            minimap_size,
        }
    }

    #[test]
    fn all_eight_survivors_overlays_render_without_panicking() {
        let ctx = egui::Context::default();
        let eng = sample_engine();
        let atlas = SurvivorsTextureAtlas::default();
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 720.0));
        let view = Mat4::look_at_rh(Vec3::new(0.5, 80.0, 14.5), Vec3::new(0.5, 65.0, 0.5), Vec3::Y);
        let proj = Mat4::perspective_rh(50.0_f32.to_radians(), 1280.0 / 720.0, 0.1, 200.0);
        let vp_mat = proj * view;

        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            let _ = draw_survivors_title_overlay(ui, rect, &eng, &atlas);
            let _ = draw_survivors_hud_overlay(ui, rect, &eng, &atlas);
            let _ = draw_survivors_levelup_overlay(ui, rect, &eng, &atlas);
            let _ = draw_survivors_chest_reward_overlay(ui, rect, &eng, &atlas);
            let _ = draw_survivors_pause_overlay(ui, rect, &eng);
            let _ = draw_survivors_gameover_overlay(ui, rect, &eng, &atlas);
            draw_survivors_floating_numbers(ui, rect, &eng, vp_mat);
            draw_survivors_world_labels(ui, rect, &eng, vp_mat);
        });
        assert!(!out.shapes.is_empty());
        out.textures_delta.clear();
    }

    fn simulate_click(
        ctx: &egui::Context,
        rect: Rect,
        click_pos: Pos2,
        mut draw: impl FnMut(&mut Ui) -> SurvivorsUiAction,
    ) -> SurvivorsUiAction {
        // Warm up 2 frames so egui::Area finishes its sizing pass and commits hit-test rects
        for _ in 0..2 {
            let init_in = egui::RawInput {
                screen_rect: Some(rect),
                ..Default::default()
            };
            let mut out0 = ctx.run_ui(init_in, |ui| {
                let _ = draw(ui);
            });
            out0.textures_delta.clear();
        }

        // Press pass
        let press_in = egui::RawInput {
            screen_rect: Some(rect),
            events: vec![
                egui::Event::PointerMoved(click_pos),
                egui::Event::PointerButton {
                    pos: click_pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            ..Default::default()
        };
        let mut out1 = ctx.run_ui(press_in, |ui| {
            let _ = draw(ui);
        });
        out1.textures_delta.clear();

        // Release pass -> click!
        let release_in = egui::RawInput {
            screen_rect: Some(rect),
            events: vec![
                egui::Event::PointerMoved(click_pos),
                egui::Event::PointerButton {
                    pos: click_pos,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            ..Default::default()
        };
        let mut got = SurvivorsUiAction::None;
        let mut out2 = ctx.run_ui(release_in, |ui| {
            got = draw(ui);
        });
        out2.textures_delta.clear();
        got
    }

    #[test]
    fn levelup_card_click_returns_pick_upgrade_card_action() {
        let ctx = egui::Context::default();
        let mut eng = sample_engine();
        eng.phase = SurvivorsPhase::LevelUpChoice;
        let atlas = SurvivorsTextureAtlas::default();
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 720.0));

        // Center of the 1280x720 screen lands directly on the middle card (index 1)
        let got = simulate_click(&ctx, rect, rect.center(), |ui| {
            draw_survivors_levelup_overlay(ui, rect, &eng, &atlas)
        });
        assert_eq!(got, SurvivorsUiAction::PickUpgradeCard(1));
    }

    #[test]
    fn hud_pause_and_chest_claim_clicks_return_expected_actions() {
        let ctx = egui::Context::default();
        let eng = sample_engine();
        let atlas = SurvivorsTextureAtlas::default();
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 720.0));

        // Top-right pause button center (1280 - 14 - 14 = 1252, 12 + 13 = 25)
        let pause_pos = pos2(1252.0, 25.0);
        let pause_action = simulate_click(&ctx, rect, pause_pos, |ui| {
            draw_survivors_hud_overlay(ui, rect, &eng, &atlas)
        });
        assert_eq!(pause_action, SurvivorsUiAction::TogglePause);

        // Chest reward center card click dismisses reward
        let ctx2 = egui::Context::default();
        let mut chest_eng = sample_engine();
        chest_eng.phase = SurvivorsPhase::ChestReward;
        let chest_action = simulate_click(&ctx2, rect, rect.center(), |ui| {
            draw_survivors_chest_reward_overlay(ui, rect, &chest_eng, &atlas)
        });
        assert_eq!(chest_action, SurvivorsUiAction::DismissChestReward);
    }

    #[test]
    fn format_helpers_produce_clean_labels() {
        assert_eq!(format_mm_ss(0.0), "00:00");
        assert_eq!(format_mm_ss(65.9), "01:05");
        assert_eq!(format_mm_ss(600.0), "10:00");
        assert_eq!(format_damage(842.0), "842");
        assert_eq!(format_damage(12_450.0), "12.4k");
        assert_eq!(format_damage(2_350_000.0), "2.35M");
    }

    #[test]
    fn native_atlas_sprite_paths_render_cleanly() {
        let ctx = egui::Context::default();
        let eng = sample_engine();
        let mut atlas = SurvivorsTextureAtlas::default();
        let keys: &[(&str, [u32; 2])] = &[
            ("hud:heart_container", [9, 9]),
            ("hud:heart_full", [9, 9]),
            ("hud:heart_half", [9, 9]),
            ("hud:heart_absorbing_full", [9, 9]),
            ("hud:heart_absorbing_half", [9, 9]),
            ("hud:armor_empty", [9, 9]),
            ("hud:armor_full", [9, 9]),
            ("hud:armor_half", [9, 9]),
            ("hud:food_empty", [9, 9]),
            ("hud:food_full", [9, 9]),
            ("hud:food_half", [9, 9]),
            ("hud:xp_bg", [182, 5]),
            ("hud:xp_progress", [182, 5]),
            ("hud:hotbar", [182, 22]),
            ("hud:hotbar_offhand_left", [29, 24]),
            ("hud:hotbar_selection", [24, 23]),
            ("hud:boss_pink_bg", [182, 5]),
            ("hud:boss_pink_progress", [182, 5]),
            ("item:minecraft:diamond_sword", [16, 16]),
            ("item:minecraft:totem_of_undying", [16, 16]),
            ("survivors:icon_giant_glove", [64, 64]),
            ("survivors:icon_skull_kills", [64, 64]),
        ];
        for (idx, (k, dims)) in keys.iter().enumerate() {
            atlas
                .textures
                .insert((*k).to_string(), (egui::TextureId::Managed(idx as u64 + 1), *dims));
        }

        let rect = Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 720.0));
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            let _ = draw_survivors_title_overlay(ui, rect, &eng, &atlas);
            let _ = draw_survivors_hud_overlay(ui, rect, &eng, &atlas);
            let _ = draw_survivors_levelup_overlay(ui, rect, &eng, &atlas);
            let _ = draw_survivors_chest_reward_overlay(ui, rect, &eng, &atlas);
            let _ = draw_survivors_gameover_overlay(ui, rect, &eng, &atlas);
        });
        assert!(!out.shapes.is_empty());
        out.textures_delta.clear();
    }

    #[test]
    fn levelup_selected_burst_blocks_double_click_and_animates_siblings() {
        let ctx = egui::Context::default();
        let mut eng = sample_engine();
        eng.phase = SurvivorsPhase::LevelUpChoice;
        eng.levelup_selected_idx = Some(1);
        eng.levelup_select_timer = 0.12;
        let atlas = SurvivorsTextureAtlas::default();
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 720.0));

        // Clicking middle card while selection burst is active must NOT fire a second pick!
        let got = simulate_click(&ctx, rect, rect.center(), |ui| {
            draw_survivors_levelup_overlay(ui, rect, &eng, &atlas)
        });
        assert_eq!(got, SurvivorsUiAction::None);
    }

    #[test]
    fn levelup_fresh_stagger_flip_hover_reroll_and_hud_pulses_render_cleanly() {
        let ctx = egui::Context::default();
        let mut eng = sample_engine();
        eng.phase = SurvivorsPhase::LevelUpChoice;
        eng.levelup_anim_t = 0.0;
        eng.ui_animator.trigger_pulse("hud_kills");
        eng.ui_animator.trigger_pulse("hud_emeralds");
        eng.ui_animator.trigger_pulse("hud_level");
        let atlas = SurvivorsTextureAtlas::default();
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 720.0));
        let view = Mat4::look_at_rh(Vec3::new(0.5, 80.0, 14.5), Vec3::new(0.5, 65.0, 0.5), Vec3::Y);
        let proj = Mat4::perspective_rh(56.0_f32.to_radians(), 1280.0 / 720.0, 0.1, 200.0);
        let vp_mat = proj * view;

        // Step fresh stagger flip-in + hover on middle card + reroll reset
        for frame in 0..8 {
            if frame == 5 {
                // Simulate Reroll: brand new card IDs and levelup_anim_t reset to 0.0!
                eng.levelup_anim_t = 0.0;
                for (i, c) in eng.levelup_choices.iter_mut().enumerate() {
                    c.id = format!("rerolled_card_{i}");
                }
            } else {
                eng.levelup_anim_t += 0.05;
            }
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(rect),
                    time: Some(frame as f64 * 0.05),
                    events: vec![egui::Event::PointerMoved(rect.center())],
                    ..Default::default()
                },
                |ui| {
                    let _ = draw_survivors_hud_overlay(ui, rect, &eng, &atlas);
                    draw_survivors_floating_numbers(ui, rect, &eng, vp_mat);
                    let _ = draw_survivors_levelup_overlay(ui, rect, &eng, &atlas);
                },
            );
            assert!(!out.shapes.is_empty());
            out.textures_delta.clear();
        }
    }
}
