//! Fase 3 — 1:1 Native Mod GUI Renderer, Native Minecraft/Mod Bitmap Font Engine &
//! Mod Subsystems WASM Porting Modal.
//!
//! Renders authentic Minecraft / mod container screens using the **exact original `.png` GUI
//! texture sheets, pixel-art item sprites, and native bitmap fonts (`ascii.png`, `accented.png`,
//! `nonlatin_european.png`, plus any mod `assets/<ns>/font/*.json`)** extracted strictly at
//! runtime from the user's locally cached mod `.jar` and legally prepared Minecraft 26.3
//! resources.
//!
//! Zero copyrighted assets are ever bundled in this repository.

use super::theme;
use super::{StudioCommand, StudioState};
use egui::{
    Align2, Color32, CornerRadius, FontFamily, FontId, Frame, Margin, Pos2, Rect, RichText, Sense,
    Stroke, StrokeKind, TextureId, Vec2, pos2, vec2,
};
use std::collections::BTreeMap;

/// Custom egui `FontFamily::Name` registered when the user loads a `.ttf` / `.otf` file
/// for in-game UI text.
pub const CUSTOM_INGAME_FONT_FAMILY: &str = "studio_ingame_custom";

/// User-configurable font mode for all in-game Minecraft & mod UI screens and prompts.
///
/// Defaults to [`Self::ModNativeDefault`], which uses the mod's own native font from
/// `assets/<ns>/font/*.json` (when present) and falls back seamlessly to the user's legal
/// Minecraft 26.3 default bitmap pixel font — 1:1 matching original Minecraft mod rendering.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum InGameUiFontMode {
    /// Default: mod's native font (from `assets/<ns>/font/*.json`) + Minecraft 26.3 default bitmap font.
    #[default]
    ModNativeDefault,
    /// Always use the authentic Minecraft 26.3 default bitmap pixel font.
    MinecraftDefault,
    /// Smooth MC Rust Studio vector UI font (optional creator preference).
    StudioClean,
    /// User-supplied `.ttf` / `.otf` custom font file.
    CustomTtf,
}

impl InGameUiFontMode {
    pub const ALL: [Self; 4] = [
        Self::ModNativeDefault,
        Self::MinecraftDefault,
        Self::StudioClean,
        Self::CustomTtf,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::ModNativeDefault => "Mod Native / Minecraft Default",
            Self::MinecraftDefault => "Minecraft Default Pixel Font",
            Self::StudioClean => "Studio Smooth UI Font",
            Self::CustomTtf => "Custom Font (.ttf / .otf)",
        }
    }

    pub fn uses_bitmap_font(self) -> bool {
        matches!(self, Self::ModNativeDefault | Self::MinecraftDefault)
    }
}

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
                    FontId::proportional((7.5 * pixel_scale).clamp(10.0, 24.0)),
                    color,
                );
                cursor_x += 6.0;
            }
        }
        cursor_x * pixel_scale
    }
}

/// Draws in-game UI text honoring the active [`InGameUiFontMode`]:
/// - `ModNativeDefault` / `MinecraftDefault` -> pixel-art Minecraft/mod bitmap font
/// - `StudioClean` -> smooth Studio proportional vector font
/// - `CustomTtf` -> user-loaded `.ttf` / `.otf` font family
#[allow(clippy::too_many_arguments)]
pub fn draw_in_game_text(
    painter: &egui::Painter,
    pos: Pos2,
    pixel_scale: f32,
    text: &str,
    color: Color32,
    shadow: bool,
    mode: InGameUiFontMode,
    mc_font: &NativeBitmapFont,
    mod_font: Option<&NativeBitmapFont>,
) -> f32 {
    if mode.uses_bitmap_font() && !mc_font.is_empty() {
        let ov = if mode == InGameUiFontMode::ModNativeDefault {
            mod_font
        } else {
            None
        };
        return mc_font.draw(painter, pos, pixel_scale, text, color, shadow, ov);
    }

    let family = match mode {
        InGameUiFontMode::CustomTtf => FontFamily::Name(CUSTOM_INGAME_FONT_FAMILY.into()),
        _ => FontFamily::Proportional,
    };
    let font_id = FontId::new((8.0 * pixel_scale).clamp(10.0, 26.0), family);
    if shadow {
        let shadow_col = Color32::from_rgba_unmultiplied(
            color.r() / 4,
            color.g() / 4,
            color.b() / 4,
            color.a(),
        );
        painter.text(
            pos + vec2(pixel_scale * 0.75, pixel_scale * 0.75),
            Align2::LEFT_TOP,
            text,
            font_id.clone(),
            shadow_col,
        );
    }
    let galley = painter.text(pos, Align2::LEFT_TOP, text, font_id, color);
    galley.width()
}

/// Measures width of `text` in screen points for the active [`InGameUiFontMode`].
pub fn measure_in_game_text_w(
    painter: &egui::Painter,
    pixel_scale: f32,
    text: &str,
    mode: InGameUiFontMode,
    mc_font: &NativeBitmapFont,
    mod_font: Option<&NativeBitmapFont>,
) -> f32 {
    if mode.uses_bitmap_font() && !mc_font.is_empty() {
        let ov = if mode == InGameUiFontMode::ModNativeDefault {
            mod_font
        } else {
            None
        };
        return mc_font.measure_px(text, ov) * pixel_scale;
    }
    let family = match mode {
        InGameUiFontMode::CustomTtf => FontFamily::Name(CUSTOM_INGAME_FONT_FAMILY.into()),
        _ => FontFamily::Proportional,
    };
    let font_id = FontId::new((8.0 * pixel_scale).clamp(10.0, 26.0), family);
    painter
        .layout_no_wrap(text.to_owned(), font_id, Color32::WHITE)
        .size()
        .x
}

/// Draws the Play Mode crosshair interaction prompt (`[RMB / F] ...`) using the configured
/// in-game Minecraft/mod pixel font.
pub fn draw_native_interaction_prompt(
    state: &StudioState,
    painter: &egui::Painter,
    viewport_rect: Rect,
    prompt: &str,
) {
    let px_scale = 2.0f32;
    let text_w = measure_in_game_text_w(
        painter,
        px_scale,
        prompt,
        state.in_game_font_mode,
        &state.mc_default_bitmap_font,
        None,
    );
    let pad_x = 12.0;
    let pad_y = 6.0;
    let box_h = 8.0 * px_scale + pad_y * 2.0;
    let box_w = text_w + pad_x * 2.0;
    let center_x = viewport_rect.center().x;
    let bottom_y = viewport_rect.bottom() - 56.0;
    let pill = Rect::from_min_size(
        pos2((center_x - box_w * 0.5).round(), (bottom_y - box_h).round()),
        vec2(box_w, box_h),
    );
    painter.rect_filled(
        pill,
        CornerRadius::same(2),
        Color32::from_rgba_unmultiplied(16, 16, 20, 195),
    );
    painter.rect_stroke(
        pill,
        CornerRadius::same(2),
        Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 55)),
        StrokeKind::Inside,
    );
    draw_in_game_text(
        painter,
        pos2(pill.min.x + pad_x, pill.min.y + pad_y),
        px_scale,
        prompt,
        Color32::from_rgb(255, 255, 255),
        true,
        state.in_game_font_mode,
        &state.mc_default_bitmap_font,
        None,
    );
}

/// Lightweight item stack rendered inside a native mod container or appliance slot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModOverlayItemView {
    pub item_id: String,
    pub display_name: String,
    pub count: u8,
}

/// Real custom recipe parsed from the imported mod `.jar` for native appliance cooking.
#[derive(Clone, Debug, PartialEq)]
pub struct ModApplianceRecipeView {
    pub id: String,
    pub appliance_kind: String,
    pub ingredient_id: String,
    pub ingredients_label: String,
    pub result_id: String,
    pub result_name: String,
    pub duration_s: f32,
}

/// Nearby interactive modded device discovered in the world for Generator / Computer panels.
#[derive(Clone, Debug, PartialEq)]
pub struct ModSmartDeviceView {
    pub cell: [i32; 3],
    pub block_id: String,
    pub label: String,
    pub is_on: bool,
    pub distance_m: f32,
}

/// Active Play Mode native GUI screen opened by right-clicking a modded functional block.
#[derive(Clone, Debug, PartialEq)]
pub enum ActiveModOverlay {
    Container {
        cell: [i32; 3],
        block_id: String,
        title: String,
        slot_count: usize,
        slots: Vec<Option<ModOverlayItemView>>,
    },
    Appliance {
        cell: [i32; 3],
        block_id: String,
        title: String,
        appliance_kind: String,
        powered: bool,
        active_ingredient_id: Option<String>,
        active_recipe_label: Option<String>,
        progress_01: f32,
        remaining_s: f32,
        ready_output: Option<ModOverlayItemView>,
        recipes: Vec<ModApplianceRecipeView>,
    },
    Generator {
        cell: [i32; 3],
        block_id: String,
        title: String,
        active: bool,
        fuel_percent: f32,
        radius_blocks: i32,
        powered_devices: Vec<ModSmartDeviceView>,
    },
    Computer {
        cell: [i32; 3],
        block_id: String,
        title: String,
        devices: Vec<ModSmartDeviceView>,
        mail_count: usize,
    },
}

impl ActiveModOverlay {
    pub fn cell(&self) -> [i32; 3] {
        match self {
            Self::Container { cell, .. }
            | Self::Appliance { cell, .. }
            | Self::Generator { cell, .. }
            | Self::Computer { cell, .. } => *cell,
        }
    }

    pub fn mod_namespace(&self) -> &str {
        let block_id = match self {
            Self::Container { block_id, .. }
            | Self::Appliance { block_id, .. }
            | Self::Generator { block_id, .. }
            | Self::Computer { block_id, .. } => block_id.as_str(),
        };
        block_id
            .split_once(':')
            .map_or("minecraft", |(ns, _)| ns)
    }
}

/// Subsystem row rendered in the Editor-only Mod Subsystems & WASM Porting modal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModSubsystemRowView {
    pub kind_id: String,
    pub title: String,
    pub status_label: String,
    pub blocks: usize,
    pub block_entities: usize,
    pub screens: usize,
    pub recipes: usize,
    pub capabilities: Vec<String>,
}

/// Imported mod subsystem porting overview rendered in the Mod Subsystems modal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModSubsystemPlanView {
    pub mod_id: String,
    pub name: String,
    pub version: String,
    pub loader: String,
    pub total_blocks: usize,
    pub total_java_classes: usize,
    pub total_custom_recipes: usize,
    pub cooking_recipes_count: usize,
    pub wasm_project_dir: Option<String>,
    pub subsystems: Vec<ModSubsystemRowView>,
}

/// Pixel-art Minecraft GUI drawing context anchored at `origin` with crisp integer pixel `scale`.
struct NativeGuiCanvas<'a> {
    origin: Pos2,
    scale: f32,
    painter: egui::Painter,
    textures: &'a BTreeMap<String, (TextureId, [u32; 2])>,
    font_mode: InGameUiFontMode,
    mc_font: &'a NativeBitmapFont,
    mod_font: Option<&'a NativeBitmapFont>,
}

impl<'a> NativeGuiCanvas<'a> {
    fn rect_px(&self, x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect::from_min_size(
            pos2(self.origin.x + x * self.scale, self.origin.y + y * self.scale),
            vec2(w * self.scale, h * self.scale),
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn blit(&self, tex_key: &str, src_x: f32, src_y: f32, w: f32, h: f32, dst_x: f32, dst_y: f32) -> bool {
        let Some(&(tex_id, [tw, th])) = self.textures.get(tex_key) else {
            return false;
        };
        let fw = (tw.max(1)) as f32;
        let fh = (th.max(1)) as f32;
        let uv = Rect::from_min_max(
            pos2(src_x / fw, src_y / fh),
            pos2((src_x + w) / fw, (src_y + h) / fh),
        );
        let dst = self.rect_px(dst_x, dst_y, w, h);
        self.painter.image(tex_id, dst, uv, Color32::WHITE);
        true
    }

    fn draw_mc_title(&self, x: f32, y: f32, text: &str, color: Color32) {
        draw_in_game_text(
            &self.painter,
            pos2(self.origin.x + x * self.scale, self.origin.y + y * self.scale),
            self.scale,
            text,
            color,
            false,
            self.font_mode,
            self.mc_font,
            self.mod_font,
        );
    }

    fn draw_mc_small(&self, x: f32, y: f32, text: &str, rel_scale: f32, color: Color32, shadow: bool) {
        draw_in_game_text(
            &self.painter,
            pos2(self.origin.x + x * self.scale, self.origin.y + y * self.scale),
            self.scale * rel_scale,
            text,
            color,
            shadow,
            self.font_mode,
            self.mc_font,
            self.mod_font,
        );
    }

    /// Draws a pixel-art `16×16` item icon inside a slot (top-left of the `18×18` slot is `slot_x, slot_y`).
    #[allow(clippy::too_many_arguments)]
    fn draw_item_in_slot(
        &self,
        ui: &mut egui::Ui,
        id_salt: &str,
        slot_x: f32,
        slot_y: f32,
        slot_w: f32,
        slot_h: f32,
        item: Option<&ModOverlayItemView>,
        tooltip_hint: Option<&str>,
    ) -> egui::Response {
        let slot_rect = self.rect_px(slot_x, slot_y, slot_w, slot_h);
        let resp = ui.interact(slot_rect, ui.scope_id().with(id_salt), Sense::click());

        if let Some(stack) = item {
            let icon_w = 16.0;
            let icon_x = slot_x + (slot_w - icon_w) * 0.5;
            let icon_y = slot_y + (slot_h - icon_w) * 0.5;
            let icon_rect = self.rect_px(icon_x, icon_y, icon_w, icon_w);

            let key = format!("item:{}", stack.item_id);
            if let Some(&(tex_id, _)) = self.textures.get(&key) {
                self.painter.image(
                    tex_id,
                    icon_rect,
                    Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                    Color32::WHITE,
                );
            } else {
                self.painter.rect_filled(
                    icon_rect.shrink(self.scale),
                    CornerRadius::same(2),
                    Color32::from_rgb(108, 124, 148),
                );
                let abbr: String = stack
                    .display_name
                    .split_whitespace()
                    .filter_map(|w| w.chars().next())
                    .take(2)
                    .collect();
                let w = measure_in_game_text_w(
                    &self.painter,
                    self.scale * 0.85,
                    &abbr,
                    self.font_mode,
                    self.mc_font,
                    self.mod_font,
                );
                draw_in_game_text(
                    &self.painter,
                    pos2(
                        icon_rect.center().x - w * 0.5,
                        icon_rect.center().y - 4.0 * self.scale * 0.85,
                    ),
                    self.scale * 0.85,
                    &abbr,
                    Color32::WHITE,
                    true,
                    self.font_mode,
                    self.mc_font,
                    self.mod_font,
                );
            }

            if stack.count > 1 {
                let txt = stack.count.to_string();
                let count_w = measure_in_game_text_w(
                    &self.painter,
                    self.scale,
                    &txt,
                    self.font_mode,
                    self.mc_font,
                    self.mod_font,
                );
                // Authentic Minecraft bottom-right item stack count with 1px `(rgb >> 2)` drop shadow!
                let pos = pos2(
                    slot_rect.max.x - count_w - self.scale * 1.0,
                    slot_rect.max.y - 9.0 * self.scale,
                );
                draw_in_game_text(
                    &self.painter,
                    pos,
                    self.scale,
                    &txt,
                    Color32::WHITE,
                    true,
                    self.font_mode,
                    self.mc_font,
                    self.mod_font,
                );
            }
        }

        // Authentic Minecraft white translucent slot hover highlight!
        if resp.hovered() {
            let inner = self.rect_px(slot_x + 1.0, slot_y + 1.0, slot_w - 2.0, slot_h - 2.0);
            self.painter.rect_filled(
                inner,
                CornerRadius::ZERO,
                Color32::from_rgba_unmultiplied(255, 255, 255, 92),
            );
            if let Some(stack) = item {
                let mut tip = format!("{} ({})", stack.display_name, stack.item_id);
                if let Some(extra) = tooltip_hint {
                    tip.push('\n');
                    tip.push_str(extra);
                }
                draw_mc_hover_tooltip(
                    ui.ctx(),
                    &tip,
                    self.font_mode,
                    self.mc_font,
                    self.mod_font,
                );
            }
        }

        resp
    }
}

/// Draws an authentic Minecraft dark-purple bordered hover tooltip using the active in-game font.
fn draw_mc_hover_tooltip(
    ctx: &egui::Context,
    text: &str,
    mode: InGameUiFontMode,
    mc_font: &NativeBitmapFont,
    mod_font: Option<&NativeBitmapFont>,
) {
    let Some(ptr) = ctx.pointer_hover_pos() else {
        return;
    };
    let lines: Vec<&str> = text.lines().collect();
    if lines.is_empty() {
        return;
    }
    let px_scale = 2.0f32;
    egui::Area::new(egui::Id::unique("mc_native_slot_tooltip"))
        .order(egui::Order::Tooltip)
        .fixed_pos(ptr + vec2(14.0, -10.0))
        .interactable(false)
        .show(ctx, |ui| {
            let painter = ui.painter().clone();
            let max_w = lines
                .iter()
                .map(|l| measure_in_game_text_w(&painter, px_scale, l, mode, mc_font, mod_font))
                .fold(0.0f32, f32::max);
            let line_h = 10.0 * px_scale;
            let total_size = vec2(max_w + 16.0, (lines.len() as f32) * line_h + 10.0);
            let (rect, _) = ui.allocate_exact_size(total_size, Sense::hover());
            painter.rect_filled(
                rect,
                CornerRadius::same(2),
                Color32::from_rgba_unmultiplied(16, 0, 16, 240),
            );
            painter.rect_stroke(
                rect,
                CornerRadius::same(2),
                Stroke::new(2.0, Color32::from_rgb(80, 0, 255)),
                StrokeKind::Inside,
            );
            for (idx, line) in lines.iter().enumerate() {
                let col = if idx == 0 {
                    Color32::WHITE
                } else {
                    Color32::from_rgb(170, 170, 170)
                };
                draw_in_game_text(
                    &painter,
                    pos2(rect.min.x + 8.0, rect.min.y + 6.0 + (idx as f32) * line_h),
                    px_scale,
                    line,
                    col,
                    true,
                    mode,
                    mc_font,
                    mod_font,
                );
            }
        });
}

/// Renders the active Play Mode 1:1 native mod GUI screen (Container / Stove / Microwave / Freezer / Generator / Computer).
pub fn draw_active_mod_overlay(state: &mut StudioState, ctx: &egui::Context) {
    let Some(overlay) = state.active_mod_overlay.clone() else {
        return;
    };

    let screen = ctx.content_rect();
    let scale: f32 = if screen.width() >= 1100.0 && screen.height() >= 680.0 {
        3.0
    } else {
        2.0
    };

    let (gui_w_px, gui_h_px) = match &overlay {
        ActiveModOverlay::Container { slot_count, .. } => {
            let rows = (*slot_count).div_ceil(9).clamp(1, 3) as f32;
            (176.0, 17.0 + rows * 18.0 + 96.0)
        }
        ActiveModOverlay::Appliance { .. } | ActiveModOverlay::Generator { .. } => (176.0, 166.0),
        ActiveModOverlay::Computer { .. } => (256.0, 150.0),
    };

    let total_size = vec2(gui_w_px * scale, gui_h_px * scale);
    let origin = pos2(
        (screen.center().x - total_size.x * 0.5).round(),
        (screen.center().y - total_size.y * 0.5).round(),
    );
    let gui_rect = Rect::from_min_size(origin, total_size);

    // 1. Authentic Minecraft dimmed dark backdrop on Order::Middle (strictly below the GUI sheet
    // on Order::Foreground) so clicks inside `gui_rect` can NEVER be swallowed or close the modal!
    let mut clicked_outside = false;
    egui::Area::new(egui::Id::unique("mc_native_mod_gui_backdrop"))
        .order(egui::Order::Middle)
        .fixed_pos(screen.min)
        .default_size(screen.size())
        .show(ctx, |ui| {
            let resp = ui.allocate_rect(screen, Sense::click());
            ui.painter().rect_filled(
                screen,
                CornerRadius::ZERO,
                Color32::from_rgba_unmultiplied(0, 0, 0, 138),
            );
            if resp.clicked()
                && !ui
                    .ctx()
                    .pointer_interact_pos()
                    .is_some_and(|p| gui_rect.contains(p))
            {
                clicked_outside = true;
            }
        });

    let anim_t = state.mod_gui_anim_time_s;
    let textures = &state.native_mod_textures;
    let font_mode = state.in_game_font_mode;
    let mc_font = &state.mc_default_bitmap_font;
    let mod_ns = overlay.mod_namespace();
    let mod_font = state.mod_bitmap_fonts.get(mod_ns);
    let mut pending = Vec::new();

    egui::Area::new(egui::Id::unique("mc_native_mod_gui_sheet"))
        .order(egui::Order::Foreground)
        .fixed_pos(gui_rect.min)
        .default_size(gui_rect.size())
        .show(ctx, |ui| {
            let _ = ui.allocate_rect(gui_rect, Sense::hover());
            let painter = ui.painter().clone();
            let canvas = NativeGuiCanvas {
                origin,
                scale,
                painter,
                textures,
                font_mode,
                mc_font,
                mod_font,
            };

            match &overlay {
                ActiveModOverlay::Container {
                    cell,
                    title,
                    slot_count,
                    slots,
                    ..
                } => {
                    let rows = (*slot_count).div_ceil(9).clamp(1, 3);
                    let top_h = 17.0 + (rows as f32) * 18.0;

                    let ok_top = canvas.blit(
                        "minecraft:gui/container/generic_54",
                        0.0,
                        0.0,
                        176.0,
                        top_h,
                        0.0,
                        0.0,
                    );
                    let ok_bot = canvas.blit(
                        "minecraft:gui/container/generic_54",
                        0.0,
                        126.0,
                        176.0,
                        96.0,
                        0.0,
                        top_h,
                    );
                    if !ok_top || !ok_bot {
                        draw_vanilla_bevel_fallback(&canvas, 176.0, top_h + 96.0);
                    }

                    let mc_text = Color32::from_rgb(64, 64, 64);
                    canvas.draw_mc_title(8.0, 6.0, title, mc_text);
                    canvas.draw_mc_title(8.0, top_h + 3.0, "Inventory", mc_text);

                    for r in 0..rows {
                        for c in 0..9 {
                            let idx = r * 9 + c;
                            if idx >= *slot_count {
                                break;
                            }
                            let stack = slots.get(idx).and_then(Option::as_ref);
                            let resp = canvas.draw_item_in_slot(
                                ui,
                                &format!("cont_slot_{idx}"),
                                7.0 + (c as f32) * 18.0,
                                17.0 + (r as f32) * 18.0,
                                18.0,
                                18.0,
                                stack,
                                Some("Click to take into player inventory"),
                            );
                            if resp.clicked() && stack.is_some() {
                                pending.push(StudioCommand::ModContainerTakeSlot {
                                    cell: *cell,
                                    slot: idx,
                                });
                            }
                        }
                    }

                    let hotbar_y = top_h + 72.0;
                    let pantry = [
                        ("minecraft:potato", "Potato", 4u8),
                        ("minecraft:beef", "Raw Beef", 4u8),
                        ("minecraft:bread", "Bread", 4u8),
                        ("minecraft:apple", "Apple", 4u8),
                        ("minecraft:coal", "Coal", 8u8),
                        ("minecraft:packed_ice", "Packed Ice", 4u8),
                        ("minecraft:milk_bucket", "Milk Bucket", 1u8),
                        ("minecraft:writable_book", "Book and Quill", 1u8),
                        ("minecraft:torch", "Torch", 4u8),
                    ];
                    for (c, (id, name, cnt)) in pantry.iter().enumerate() {
                        let sample = ModOverlayItemView {
                            item_id: (*id).to_owned(),
                            display_name: (*name).to_owned(),
                            count: *cnt,
                        };
                        let resp = canvas.draw_item_in_slot(
                            ui,
                            &format!("cont_inv_{c}"),
                            7.0 + (c as f32) * 18.0,
                            hotbar_y,
                            18.0,
                            18.0,
                            Some(&sample),
                            Some("Click to place into container"),
                        );
                        if resp.clicked() {
                            pending.push(StudioCommand::ModContainerAddSample {
                                cell: *cell,
                                item_id: (*id).to_owned(),
                                count: *cnt,
                            });
                        }
                    }
                }

                ActiveModOverlay::Appliance {
                    cell,
                    title,
                    appliance_kind,
                    powered,
                    active_ingredient_id,
                    progress_01,
                    ready_output,
                    recipes,
                    ..
                } => {
                    let sheet_key = match appliance_kind.as_str() {
                        "microwave" => "refurbished_furniture:gui/container/microwave",
                        "freezer" => "refurbished_furniture:gui/container/freezer",
                        _ => "refurbished_furniture:gui/container/stove",
                    };
                    if !canvas.blit(sheet_key, 0.0, 0.0, 176.0, 166.0, 0.0, 0.0) {
                        draw_vanilla_bevel_fallback(&canvas, 176.0, 166.0);
                    }
                    let mc_text = Color32::from_rgb(64, 64, 64);
                    canvas.draw_mc_title(8.0, 6.0, title, mc_text);
                    canvas.draw_mc_title(8.0, 72.0, "Inventory", mc_text);

                    let active_in_item = active_ingredient_id.as_ref().map(|id| ModOverlayItemView {
                        item_id: id.clone(),
                        display_name: pretty_name_short(id),
                        count: 1,
                    });

                    match appliance_kind.as_str() {
                        "microwave" => {
                            let _ = canvas.draw_item_in_slot(
                                ui,
                                "mw_in",
                                47.0,
                                34.0,
                                18.0,
                                18.0,
                                active_in_item.as_ref(),
                                Some("Heating in microwave"),
                            );
                            let fill_w = (24.0 * progress_01.clamp(0.0, 1.0)).round();
                            if fill_w > 0.0 {
                                canvas.blit(sheet_key, 176.0, 0.0, fill_w, 17.0, 71.0, 35.0);
                            }
                            let out_resp = canvas.draw_item_in_slot(
                                ui,
                                "mw_out",
                                103.0,
                                30.0,
                                26.0,
                                26.0,
                                ready_output.as_ref(),
                                Some("Click to take cooked item"),
                            );
                            if out_resp.clicked() && ready_output.is_some() {
                                pending.push(StudioCommand::ModApplianceCollectOutput { cell: *cell });
                            }
                        }
                        "freezer" => {
                            let _ = canvas.draw_item_in_slot(
                                ui,
                                "frz_in",
                                47.0,
                                34.0,
                                18.0,
                                18.0,
                                active_in_item.as_ref(),
                                Some("Solidifying in freezer"),
                            );
                            let fill_w = (24.0 * progress_01.clamp(0.0, 1.0)).round();
                            if fill_w > 0.0 {
                                canvas.blit(sheet_key, 176.0, 0.0, fill_w, 17.0, 71.0, 35.0);
                            }
                            let out_resp = canvas.draw_item_in_slot(
                                ui,
                                "frz_out",
                                103.0,
                                30.0,
                                26.0,
                                26.0,
                                ready_output.as_ref(),
                                Some("Click to take frozen item"),
                            );
                            if out_resp.clicked() && ready_output.is_some() {
                                pending.push(StudioCommand::ModApplianceCollectOutput { cell: *cell });
                            }
                        }
                        _ => {
                            let fan_frame = if *powered || active_in_item.is_some() {
                                ((anim_t * 10.0) as usize) % 3
                            } else {
                                0
                            };
                            let fan_v = 16.0 + (fan_frame as f32) * 40.0;
                            canvas.blit(sheet_key, 176.0, fan_v, 40.0, 40.0, 32.0, 23.0);

                            let _ = canvas.draw_item_in_slot(
                                ui,
                                "stove_in_0",
                                84.0,
                                17.0,
                                18.0,
                                18.0,
                                active_in_item.as_ref(),
                                Some("Baking in oven"),
                            );
                            let _ = canvas.draw_item_in_slot(
                                ui,
                                "stove_in_1",
                                102.0,
                                17.0,
                                18.0,
                                18.0,
                                None,
                                None,
                            );
                            let _ = canvas.draw_item_in_slot(
                                ui,
                                "stove_in_2",
                                120.0,
                                17.0,
                                18.0,
                                18.0,
                                None,
                                None,
                            );

                            let fill_h = (16.0 * progress_01.clamp(0.0, 1.0)).round();
                            if fill_h > 0.0 {
                                canvas.blit(sheet_key, 190.0, 0.0, 17.0, fill_h, 85.0, 36.0);
                            }

                            let out_resp = canvas.draw_item_in_slot(
                                ui,
                                "stove_out_0",
                                84.0,
                                53.0,
                                18.0,
                                18.0,
                                ready_output.as_ref(),
                                Some("Click to collect baked item"),
                            );
                            if out_resp.clicked() && ready_output.is_some() {
                                pending.push(StudioCommand::ModApplianceCollectOutput { cell: *cell });
                            }
                            let _ = canvas.draw_item_in_slot(
                                ui,
                                "stove_out_1",
                                102.0,
                                53.0,
                                18.0,
                                18.0,
                                None,
                                None,
                            );
                            let _ = canvas.draw_item_in_slot(
                                ui,
                                "stove_out_2",
                                120.0,
                                53.0,
                                18.0,
                                18.0,
                                None,
                                None,
                            );
                        }
                    }

                    for (idx, rec) in recipes.iter().take(27).enumerate() {
                        let r = idx / 9;
                        let c = idx % 9;
                        let ing_stack = ModOverlayItemView {
                            item_id: rec.ingredient_id.clone(),
                            display_name: pretty_name_short(&rec.ingredient_id),
                            count: 1,
                        };
                        let hint = format!(
                            "Click to cook -> {} ({:.1}s)",
                            rec.result_name, rec.duration_s
                        );
                        let resp = canvas.draw_item_in_slot(
                            ui,
                            &format!("app_rec_{idx}"),
                            7.0 + (c as f32) * 18.0,
                            83.0 + (r as f32) * 18.0,
                            18.0,
                            18.0,
                            Some(&ing_stack),
                            Some(&hint),
                        );
                        if resp.clicked() {
                            pending.push(StudioCommand::ModApplianceStartCook {
                                cell: *cell,
                                recipe_id: rec.id.clone(),
                            });
                        }
                    }
                }

                ActiveModOverlay::Generator {
                    cell,
                    title,
                    active,
                    fuel_percent,
                    powered_devices,
                    ..
                } => {
                    let sheet_key = "refurbished_furniture:gui/container/electricity_generator";
                    if !canvas.blit(sheet_key, 0.0, 0.0, 176.0, 166.0, 0.0, 0.0) {
                        draw_vanilla_bevel_fallback(&canvas, 176.0, 166.0);
                    }
                    let mc_text = Color32::from_rgb(64, 64, 64);
                    canvas.draw_mc_title(8.0, 6.0, title, mc_text);
                    canvas.draw_mc_title(8.0, 72.0, "Inventory", mc_text);

                    let fuel_item = (*fuel_percent > 0.5).then(|| ModOverlayItemView {
                        item_id: "minecraft:coal".to_owned(),
                        display_name: "Coal".to_owned(),
                        count: ((fuel_percent / 12.5).ceil() as u8).clamp(1, 8),
                    });
                    let fuel_slot_resp = canvas.draw_item_in_slot(
                        ui,
                        "gen_fuel",
                        25.0,
                        41.0,
                        18.0,
                        18.0,
                        fuel_item.as_ref(),
                        Some("Generator Fuel Reserve — Click Coal below to refuel"),
                    );
                    if fuel_slot_resp.clicked() && *fuel_percent < 99.5 {
                        pending.push(StudioCommand::ModGeneratorRefuel { cell: *cell });
                    }

                    let has_fuel = *fuel_percent > 0.5;
                    if *active && has_fuel {
                        let frac = (*fuel_percent / 100.0).clamp(0.0, 1.0);
                        let h = (14.0 * frac).ceil().clamp(1.0, 14.0);
                        let src_y = 14.0 - h;
                        canvas.blit(sheet_key, 176.0, src_y, 14.0, h, 27.0, 24.0 + src_y);
                    }

                    let (status_txt, status_col) = if !has_fuel {
                        ("No Fuel", Color32::from_rgb(245, 178, 66))
                    } else if *active {
                        ("Powered", Color32::from_rgb(112, 230, 82))
                    } else {
                        ("Stopped", Color32::from_rgb(232, 82, 82))
                    };
                    canvas.draw_mc_small(64.0, 28.0, status_txt, 1.0, status_col, true);
                    canvas.draw_mc_small(
                        64.0,
                        47.0,
                        &format!("Nodes: {}/16 {:.0}%", powered_devices.len(), fuel_percent),
                        0.85,
                        Color32::from_rgb(220, 224, 230),
                        true,
                    );

                    // Authentic 3-state `widgets.png` toggle switch (0=Red OFF, 12=Green ON, 24=Orange No Fuel)
                    let sw_x = 124.0;
                    let sw_y = 26.0;
                    let sw_v = if !has_fuel {
                        24.0
                    } else if *active {
                        12.0
                    } else {
                        0.0
                    };
                    let sw_rect = canvas.rect_px(sw_x, sw_y, 22.0, 12.0);
                    if !canvas.blit(
                        "refurbished_furniture:gui/widgets",
                        0.0,
                        sw_v,
                        22.0,
                        12.0,
                        sw_x,
                        sw_y,
                    ) {
                        canvas
                            .painter
                            .rect_filled(sw_rect, CornerRadius::same(2), status_col);
                    }
                    let sw_resp = ui
                        .interact(sw_rect, ui.scope_id().with("gen_native_switch"), Sense::click())
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    if sw_resp.hovered() {
                        canvas.painter.rect_stroke(
                            sw_rect.expand(scale * 0.5),
                            CornerRadius::ZERO,
                            Stroke::new(scale * 0.65, Color32::from_rgba_unmultiplied(255, 255, 255, 210)),
                            StrokeKind::Outside,
                        );
                        draw_mc_hover_tooltip(
                            ui.ctx(),
                            if !has_fuel {
                                "Out of Fuel — Click Coal below to refuel"
                            } else if *active {
                                "Click to turn Generator OFF"
                            } else {
                                "Click to turn Generator ON"
                            },
                            font_mode,
                            mc_font,
                            mod_font,
                        );
                    }
                    if sw_resp.clicked() {
                        pending.push(StudioCommand::ModGeneratorSetActive {
                            cell: *cell,
                            active: !*active,
                        });
                    }

                    for (c, (id, name, cnt)) in [
                        ("minecraft:coal", "Coal", 8u8),
                        ("minecraft:charcoal", "Charcoal", 8u8),
                    ]
                    .iter()
                    .enumerate()
                    {
                        let fuel_stack = ModOverlayItemView {
                            item_id: (*id).to_owned(),
                            display_name: (*name).to_owned(),
                            count: *cnt,
                        };
                        let resp = canvas.draw_item_in_slot(
                            ui,
                            &format!("gen_inv_fuel_{c}"),
                            7.0 + (c as f32) * 18.0,
                            83.0,
                            18.0,
                            18.0,
                            Some(&fuel_stack),
                            Some("Click to add fuel to Generator (100%)"),
                        );
                        if resp.clicked() {
                            pending.push(StudioCommand::ModGeneratorRefuel { cell: *cell });
                        }
                    }
                }

                ActiveModOverlay::Computer {
                    devices,
                    mail_count,
                    ..
                } => {
                    if !canvas.blit(
                        "refurbished_furniture:gui/container/computer",
                        0.0,
                        0.0,
                        256.0,
                        150.0,
                        0.0,
                        0.0,
                    ) {
                        draw_vanilla_bevel_fallback(&canvas, 256.0, 150.0);
                    }

                    let desktop_rect = canvas.rect_px(10.0, 10.0, 236.0, 130.0);
                    canvas.painter.rect_filled(
                        desktop_rect,
                        CornerRadius::ZERO,
                        Color32::from_rgb(56, 118, 158),
                    );
                    let taskbar_rect = canvas.rect_px(10.0, 127.0, 236.0, 13.0);
                    canvas.painter.rect_filled(
                        taskbar_rect,
                        CornerRadius::ZERO,
                        Color32::from_rgb(198, 198, 198),
                    );
                    canvas.painter.line_segment(
                        [taskbar_rect.left_top(), taskbar_rect.right_top()],
                        Stroke::new(scale * 0.8, Color32::WHITE),
                    );
                    canvas.draw_mc_small(
                        15.0,
                        130.0,
                        &format!("Home Control  |  Mailbox: {mail_count}"),
                        0.85,
                        Color32::from_rgb(48, 48, 48),
                        false,
                    );

                    for (idx, label) in ["Paddle", "Home", "Market", "Tools"].iter().enumerate() {
                        let iy = 16.0 + (idx as f32) * 26.0;
                        let icon_rect = canvas.rect_px(16.0, iy, 16.0, 16.0);
                        canvas.blit(
                            "refurbished_furniture:gui/program_icons",
                            (idx as f32) * 16.0,
                            0.0,
                            16.0,
                            16.0,
                            16.0,
                            iy,
                        );
                        canvas.draw_mc_small(12.0, iy + 17.5, label, 0.72, Color32::WHITE, true);
                        let _ = ui.interact(
                            icon_rect,
                            ui.scope_id().with(format!("pc_icon_{idx}")),
                            Sense::hover(),
                        );
                    }

                    let win_rect = canvas.rect_px(46.0, 16.0, 192.0, 106.0);
                    canvas.painter.rect_filled(
                        win_rect,
                        CornerRadius::ZERO,
                        Color32::from_rgb(198, 198, 198),
                    );
                    canvas.painter.rect_stroke(
                        win_rect,
                        CornerRadius::ZERO,
                        Stroke::new(scale, Color32::from_rgb(55, 55, 55)),
                        StrokeKind::Inside,
                    );
                    let bar_rect = canvas.rect_px(48.0, 18.0, 188.0, 13.0);
                    canvas.painter.rect_filled(
                        bar_rect,
                        CornerRadius::ZERO,
                        Color32::from_rgb(44, 88, 152),
                    );
                    canvas.draw_mc_small(
                        52.0,
                        21.0,
                        &format!("Home Control ({} devices)", devices.len()),
                        0.88,
                        Color32::WHITE,
                        true,
                    );
                    let close_rect = canvas.rect_px(224.0, 19.5, 10.0, 10.0);
                    canvas.painter.rect_filled(
                        close_rect,
                        CornerRadius::ZERO,
                        Color32::from_rgb(192, 62, 62),
                    );
                    canvas.draw_mc_small(226.5, 21.0, "X", 0.85, Color32::WHITE, false);
                    if ui
                        .interact(close_rect, ui.scope_id().with("pc_win_close"), Sense::click())
                        .clicked()
                    {
                        pending.push(StudioCommand::CloseModOverlay);
                    }

                    let list_rect = canvas.rect_px(50.0, 34.0, 184.0, 84.0);
                    canvas.painter.rect_filled(
                        list_rect,
                        CornerRadius::ZERO,
                        Color32::from_rgb(139, 139, 139),
                    );
                    for (idx, dev) in devices.iter().take(5).enumerate() {
                        let ry = 36.0 + (idx as f32) * 16.0;
                        let row_rect = canvas.rect_px(52.0, ry, 180.0, 14.5);
                        canvas.painter.rect_filled(
                            row_rect,
                            CornerRadius::ZERO,
                            Color32::from_rgb(168, 168, 168),
                        );
                        canvas.draw_mc_small(
                            55.0,
                            ry + 3.5,
                            &format!("{} ({:.0}m)", dev.label, dev.distance_m),
                            0.88,
                            Color32::from_rgb(38, 38, 38),
                            false,
                        );
                        let sw_x = 207.0;
                        let sw_y = ry + 1.2;
                        let sw_v = if dev.is_on { 12.0 } else { 0.0 };
                        let sw_rect = canvas.rect_px(sw_x, sw_y, 22.0, 12.0);
                        canvas.blit(
                            "refurbished_furniture:gui/widgets",
                            0.0,
                            sw_v,
                            22.0,
                            12.0,
                            sw_x,
                            sw_y,
                        );
                        let resp = ui.interact(
                            sw_rect,
                            ui.scope_id().with(format!("pc_dev_sw_{idx}")),
                            Sense::click(),
                        );
                        if resp.clicked() {
                            pending.push(StudioCommand::ModSmartHomeToggleDevice { cell: dev.cell });
                        }
                    }
                }
            }
        });

    if clicked_outside {
        pending.push(StudioCommand::CloseModOverlay);
    }
    state.pending_commands.extend(pending);
}

fn draw_vanilla_bevel_fallback(canvas: &NativeGuiCanvas<'_>, w: f32, h: f32) {
    let r = canvas.rect_px(0.0, 0.0, w, h);
    canvas
        .painter
        .rect_filled(r, CornerRadius::same(3), Color32::from_rgb(198, 198, 198));
    canvas.painter.rect_stroke(
        r,
        CornerRadius::same(3),
        Stroke::new(canvas.scale, Color32::from_rgb(55, 55, 55)),
        StrokeKind::Inside,
    );
}

fn pretty_name_short(id: &str) -> String {
    let bare = id.split('[').next().unwrap_or(id);
    let stem = bare.split_once(':').map_or(bare, |(_, p)| p);
    stem.split(['_', '/', '-'])
        .filter(|s| !s.is_empty())
        .map(|w| {
            let mut ch = w.chars();
            match ch.next() {
                Some(f) => format!("{}{}", f.to_ascii_uppercase(), ch.as_str()),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Renders the Editor-only Mod Subsystems & Horizon API `0.2` WASM Porting Assistant modal.
pub fn draw_mod_subsystems_modal(state: &mut StudioState, ctx: &egui::Context) {
    if !state.mod_subsystems_open {
        return;
    }

    let mut open = state.mod_subsystems_open;
    let frame = Frame::new()
        .fill(Color32::from_rgba_unmultiplied(26, 28, 34, 248))
        .stroke(Stroke::new(1.5, theme::ACCENT_BLUE))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(14));

    egui::Window::new(
        RichText::new("Java Mod Subsystems & Horizon WASM Porting (Fase 3)")
            .strong()
            .color(theme::TEXT_PRIMARY),
    )
    .id(egui::Id::unique("studio_mod_subsystems_modal"))
    .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
    .collapsible(false)
    .resizable(true)
    .default_size(Vec2::new(680.0, 500.0))
    .frame(frame)
    .open(&mut open)
    .show(ctx, |ui| {
        ui.horizontal(|ui| {
            ui.small(
                RichText::new(
                    "Cleanroom mod decomposition into live Studio Runtime & Horizon API 0.2 WASM crates.",
                )
                .color(theme::TEXT_MUTED),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button("Re-Analyze").clicked() {
                    state
                        .pending_commands
                        .push(StudioCommand::RefreshModSubsystems { mod_id: None });
                }
            });
        });

        // Configurable In-Game Font strip (defaults to Mod Native / Minecraft Default pixel font!)
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.small(RichText::new("In-Game UI Font:").strong().color(theme::TEXT_PRIMARY));
            egui::ComboBox::from_id_salt("mod_subsystems_ingame_font_combo")
                .selected_text(match state.in_game_font_mode {
                    InGameUiFontMode::CustomTtf => state
                        .custom_in_game_font_name
                        .as_deref()
                        .unwrap_or("Custom Font (.ttf / .otf)"),
                    other => other.label(),
                })
                .show_ui(ui, |ui| {
                    for mode in InGameUiFontMode::ALL {
                        if mode == InGameUiFontMode::CustomTtf
                            && state.custom_in_game_font_name.is_none()
                        {
                            continue;
                        }
                        ui.selectable_value(&mut state.in_game_font_mode, mode, mode.label());
                    }
                });
            if ui.small_button("Load .ttf/.otf...").clicked() {
                state.pending_commands.push(StudioCommand::BrowseInGameFontFile);
            }
        });
        ui.add_space(8.0);

        if state.mod_subsystem_plans.is_empty() {
            ui.centered_and_justified(|ui| {
                ui.label(
                    RichText::new(
                        "No imported Java mod subsystem plans loaded yet. Click '+ Import .jar' or 'Re-Analyze'.",
                    )
                    .color(theme::TEXT_MUTED),
                );
            });
            return;
        }

        let plans = state.mod_subsystem_plans.clone();
        egui::ScrollArea::vertical().show(ui, |ui| {
            for plan in plans {
                Frame::group(ui.style())
                    .fill(Color32::from_rgb(31, 34, 42))
                    .stroke(Stroke::new(1.0, theme::BORDER_STRONG))
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(Margin::same(10))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.strong(
                                RichText::new(format!(
                                    "{} (v{} · {})",
                                    plan.name, plan.version, plan.loader
                                ))
                                .color(theme::TEXT_PRIMARY),
                            );
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new("Scaffold Horizon WASM Crate")
                                                .strong()
                                                .color(Color32::WHITE),
                                        )
                                        .fill(theme::ACCENT_BLUE),
                                    )
                                    .clicked()
                                {
                                    state.pending_commands.push(StudioCommand::ScaffoldModWasm {
                                        mod_id: plan.mod_id.clone(),
                                        subsystems: vec![],
                                    });
                                }
                            });
                        });
                        ui.small(
                            RichText::new(format!(
                                "id: {} · {} blocks · {} Java classes audited · {} custom recipes ({} live cooking recipes)",
                                plan.mod_id,
                                plan.total_blocks,
                                plan.total_java_classes,
                                plan.total_custom_recipes,
                                plan.cooking_recipes_count
                            ))
                            .color(theme::TEXT_MUTED),
                        );
                        if let Some(dir) = &plan.wasm_project_dir {
                            ui.small(
                                RichText::new(format!("WASM Crate: {dir}"))
                                    .monospace()
                                    .color(theme::ACCENT_GREEN),
                            );
                        }
                        ui.add_space(6.0);

                        for row in &plan.subsystems {
                            let badge_color = match row.status_label.as_str() {
                                "WASM Compiled" => theme::ACCENT_GREEN,
                                "WASM Scaffolded" => theme::ACCENT_BLUE,
                                "Runtime Active" => Color32::from_rgb(66, 178, 120),
                                _ => theme::TEXT_MUTED,
                            };
                            Frame::group(ui.style())
                                .fill(Color32::from_rgb(25, 28, 35))
                                .stroke(Stroke::new(1.0, theme::BORDER_SUBTLE))
                                .corner_radius(CornerRadius::same(5))
                                .inner_margin(Margin::symmetric(8, 6))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.strong(&row.title);
                                        ui.label(
                                            RichText::new(format!("[{}]", row.status_label))
                                                .small()
                                                .strong()
                                                .color(badge_color),
                                        );
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                ui.small(
                                                    RichText::new(format!(
                                                        "{} blk · {} BE · {} UI · {} rec",
                                                        row.blocks,
                                                        row.block_entities,
                                                        row.screens,
                                                        row.recipes
                                                    ))
                                                    .color(theme::TEXT_MUTED),
                                                );
                                            },
                                        );
                                    });
                                    for cap in &row.capabilities {
                                        ui.small(
                                            RichText::new(format!("  • {cap}"))
                                                .color(theme::TEXT_SECONDARY),
                                        );
                                    }
                                });
                            ui.add_space(4.0);
                        }
                    });
                ui.add_space(8.0);
            }
        });
    });

    state.mod_subsystems_open = open;
}

/// Renders a brief translucent bottom-center OSD pill (TV channel name, lightswitch, etc.)
/// using the active in-game Minecraft/mod pixel font.
pub fn draw_mod_overlay_toast(state: &StudioState, ctx: &egui::Context) {
    if state.active_mod_overlay.is_some() {
        return;
    }
    let Some((text, remaining)) = &state.mod_overlay_toast else {
        return;
    };
    if *remaining <= 0.0 || text.is_empty() {
        return;
    }
    let alpha = ((*remaining).clamp(0.0, 0.45) / 0.45 * 235.0) as u8;
    let px_scale = 2.0f32;
    egui::Area::new(egui::Id::unique("studio_mod_overlay_toast"))
        .anchor(Align2::CENTER_BOTTOM, Vec2::new(0.0, -112.0))
        .interactable(false)
        .show(ctx, |ui| {
            let painter = ui.painter().clone();
            let text_w = measure_in_game_text_w(
                &painter,
                px_scale,
                text,
                state.in_game_font_mode,
                &state.mc_default_bitmap_font,
                None,
            );
            let pad_x = 14.0;
            let pad_y = 7.0;
            let (rect, _) = ui.allocate_exact_size(
                vec2(text_w + pad_x * 2.0, 8.0 * px_scale + pad_y * 2.0),
                Sense::hover(),
            );
            painter.rect_filled(
                rect,
                CornerRadius::same(3),
                Color32::from_rgba_unmultiplied(18, 20, 26, alpha),
            );
            painter.rect_stroke(
                rect,
                CornerRadius::same(3),
                Stroke::new(
                    1.0,
                    Color32::from_rgba_unmultiplied(91, 194, 54, alpha),
                ),
                StrokeKind::Inside,
            );
            draw_in_game_text(
                &painter,
                pos2(rect.min.x + pad_x, rect.min.y + pad_y),
                px_scale,
                text,
                Color32::from_rgba_unmultiplied(245, 248, 252, alpha),
                true,
                state.in_game_font_mode,
                &state.mc_default_bitmap_font,
                None,
            );
        });
}
