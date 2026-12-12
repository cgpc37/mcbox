//! Shared authentic Minecraft 26.3 / mod bitmap pixel font renderer for in-game UI overlays.
//!
//! Renders glyphs directly from legally extracted local Minecraft / mod font atlas textures
//! (`ascii.png`, `accented.png`, `nonlatin_european.png`, etc.) with crisp Minecraft drop shadows,
//! alignment helpers, and automatic monospace fallback when running headlessly in unit tests.

use egui::{Align2, Color32, FontId, Pos2, Rect, TextureId, pos2, vec2};
use std::collections::BTreeMap;

/// A single pixel-art glyph entry measured directly from a Minecraft/mod bitmap font PNG.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BitmapGlyph {
    pub tex_id: TextureId,
    pub uv: Rect,
    /// Logical cell render width in Minecraft pixels (typically `8.0`).
    pub width_px: f32,
    /// Logical cell render height in Minecraft pixels (`8.0` for `ascii.png`, `12.0` for `accented.png`).
    pub height_px: f32,
    /// Baseline ascent in Minecraft pixels (`7.0` for `ascii.png`, `10.0` for `accented.png`).
    pub ascent_px: f32,
    /// Exact Minecraft proportional horizontal advance in pixels (rightmost opaque pixel + 1px gap).
    pub advance_px: f32,
}

/// Runtime Minecraft-compatible bitmap pixel font loaded from `assets/minecraft/font/include/default.json`
/// or a mod's `assets/<ns>/font/*.json`.
#[derive(Clone, Debug, Default)]
pub struct NativeBitmapFont {
    pub glyphs: BTreeMap<char, BitmapGlyph>,
    pub space_advance_px: f32,
}

impl NativeBitmapFont {
    pub fn new() -> Self {
        Self {
            glyphs: BTreeMap::new(),
            space_advance_px: 4.0,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.glyphs.is_empty()
    }

    pub fn lookup<'a>(
        &'a self,
        ch: char,
        mod_override: Option<&'a NativeBitmapFont>,
    ) -> Option<&'a BitmapGlyph> {
        if let Some(ov) = mod_override
            && let Some(g) = ov.glyphs.get(&ch)
        {
            return Some(g);
        }
        self.glyphs.get(&ch)
    }

    /// Measures `text` width in Minecraft logical pixels (`1.0` = 1 pixel at `1x` GUI scale).
    pub fn measure_px(&self, text: &str, mod_override: Option<&NativeBitmapFont>) -> f32 {
        let space = mod_override
            .filter(|m| m.space_advance_px > 0.0)
            .map_or(self.space_advance_px.max(4.0), |m| m.space_advance_px);
        let mut w = 0.0f32;
        for ch in text.chars() {
            if ch == ' ' {
                w += space;
            } else if let Some(g) = self.lookup(ch, mod_override) {
                w += g.advance_px;
            } else {
                w += 6.0;
            }
        }
        w
    }

    /// Draws `text` in authentic pixel-art Minecraft bitmap glyphs at `pos` with `pixel_scale`.
    /// When `shadow == true`, uses vanilla Minecraft's exact `(rgb >> 2)` 1px offset drop shadow.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &self,
        painter: &egui::Painter,
        pos: Pos2,
        pixel_scale: f32,
        text: &str,
        color: Color32,
        shadow: bool,
        mod_override: Option<&NativeBitmapFont>,
    ) -> f32 {
        if shadow {
            let shadow_col = Color32::from_rgba_unmultiplied(
                color.r() / 4,
                color.g() / 4,
                color.b() / 4,
                color.a(),
            );
            self.draw_pass(
                painter,
                pos + vec2(pixel_scale, pixel_scale),
                pixel_scale,
                text,
                shadow_col,
                mod_override,
            );
        }
        self.draw_pass(painter, pos, pixel_scale, text, color, mod_override)
    }

    /// Draws `text` with a crisp dark drop shadow suited for floating box-free HUD text over bright
    /// or dark 3D backgrounds, honoring `align`. Returns the drawn `(width, height)` in screen pts.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_aligned(
        &self,
        painter: &egui::Painter,
        anchor: Pos2,
        align: Align2,
        pixel_scale: f32,
        text: &str,
        color: Color32,
        crisp_dark_shadow: bool,
    ) -> egui::Vec2 {
        let w = self.measure_px(text, None) * pixel_scale;
        let h = 8.0 * pixel_scale;
        let x = match align.x() {
            egui::Align::LEFT => anchor.x,
            egui::Align::Center => anchor.x - w * 0.5,
            egui::Align::RIGHT => anchor.x - w,
        };
        let y = match align.y() {
            egui::Align::TOP => anchor.y,
            egui::Align::Center => anchor.y - h * 0.5,
            egui::Align::BOTTOM => anchor.y - h,
        };
        let origin = pos2(x.round(), y.round());
        if crisp_dark_shadow {
            let sh = Color32::from_rgba_unmultiplied(6, 6, 10, ((color.a() as f32) * 0.96) as u8);
            let soft = Color32::from_rgba_unmultiplied(6, 6, 10, ((color.a() as f32) * 0.45) as u8);
            let s = pixel_scale.max(1.0);
            self.draw_pass(painter, origin + vec2(0.0, s), pixel_scale, text, soft, None);
            self.draw_pass(painter, origin + vec2(s, s), pixel_scale, text, sh, None);
            self.draw_pass(painter, origin, pixel_scale, text, color, None);
        } else {
            self.draw(painter, origin, pixel_scale, text, color, true, None);
        }
        vec2(w, h)
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_pass(
        &self,
        painter: &egui::Painter,
        pos: Pos2,
        pixel_scale: f32,
        text: &str,
        color: Color32,
        mod_override: Option<&NativeBitmapFont>,
    ) -> f32 {
        let space = mod_override
            .filter(|m| m.space_advance_px > 0.0)
            .map_or(self.space_advance_px.max(4.0), |m| m.space_advance_px);
        let mut cursor_x = 0.0f32;
        for ch in text.chars() {
            if ch == ' ' {
                cursor_x += space;
                continue;
            }
            if let Some(g) = self.lookup(ch, mod_override) {
                // Align baseline identically to Minecraft (`7.0 - ascent_px`) so `accented.png`
                // (`height=12, ascent=10`) aligns dead-level with `ascii.png` (`height=8, ascent=7`)!
                let y_off = (7.0 - g.ascent_px) * pixel_scale;
                let dst = Rect::from_min_size(
                    pos2(
                        (pos.x + cursor_x * pixel_scale).round(),
                        (pos.y + y_off).round(),
                    ),
                    vec2(g.width_px * pixel_scale, g.height_px * pixel_scale),
                );
                painter.image(g.tex_id, dst, g.uv, color);
                cursor_x += g.advance_px;
            } else {
                // Rare glyph missing from bitmap sheets: clean fallback
                painter.text(
                    pos2(pos.x + cursor_x * pixel_scale, pos.y),
                    Align2::LEFT_TOP,
                    ch.to_string(),
                    FontId::monospace((7.5 * pixel_scale).clamp(10.0, 28.0)),
                    color,
                );
                cursor_x += 6.0;
            }
        }
        cursor_x * pixel_scale
    }
}

/// Draws floating Minecraft-styled pixel text using `mc_font` when loaded from the user's legal
/// Minecraft 26.3 resources, or a crisp shadowed monospace fallback in headless tests.
#[allow(clippy::too_many_arguments)]
pub fn draw_minecraft_text(
    painter: &egui::Painter,
    anchor: Pos2,
    align: Align2,
    pixel_scale: f32,
    text: &str,
    color: Color32,
    mc_font: Option<&NativeBitmapFont>,
) -> egui::Vec2 {
    if let Some(font) = mc_font
        && !font.is_empty()
    {
        return font.draw_aligned(painter, anchor, align, pixel_scale, text, color, true);
    }
    let font_id = FontId::monospace((8.5 * pixel_scale).clamp(10.0, 48.0));
    let shadow_off = vec2(pixel_scale.max(1.0), pixel_scale.max(1.0));
    let shadow_col = Color32::from_rgba_unmultiplied(8, 8, 12, ((color.a() as f32) * 0.90) as u8);
    painter.text(anchor + shadow_off, align, text, font_id.clone(), shadow_col);
    let galley = painter.text(anchor, align, text, font_id, color);
    galley.size()
}

/// Measures width of `text` rendered with [`draw_minecraft_text`].
pub fn measure_minecraft_text_w(
    painter: &egui::Painter,
    pixel_scale: f32,
    text: &str,
    mc_font: Option<&NativeBitmapFont>,
) -> f32 {
    if let Some(font) = mc_font
        && !font.is_empty()
    {
        return font.measure_px(text, None) * pixel_scale;
    }
    let font_id = FontId::monospace((8.5 * pixel_scale).clamp(10.0, 48.0));
    painter
        .layout_no_wrap(text.to_owned(), font_id, Color32::WHITE)
        .size()
        .x
}
