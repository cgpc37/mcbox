//! Unified MC Rust Studio design tokens (Blender 4.2 matte graphite industrial hierarchy).

use egui::{Color32, CornerRadius, FontFamily, FontId, Margin, Stroke, Style, TextStyle, Visuals};

// Core Blender 4.2 neutral matte graphite surfaces (zero blue/cyan SaaS tint)
pub const BG_VOID: Color32 = Color32::from_rgb(24, 24, 24); // #181818 top bar, tab well, status bar
pub const BG_PANEL: Color32 = Color32::from_rgb(40, 40, 40); // #282828 dock panel bodies
pub const BG_SURFACE: Color32 = Color32::from_rgb(48, 48, 48); // #303030 sub-sections, cards
pub const BG_ELEVATED: Color32 = Color32::from_rgb(61, 61, 61); // #3D3D3D widgets, inputs, inactive controls
pub const BG_HOVER: Color32 = Color32::from_rgb(76, 76, 76); // #4C4C4C hover surface
pub const BG_ACTIVE: Color32 = Color32::from_rgb(71, 114, 179); // #4772B3 Blender 4.2 steel-blue active/selected
pub const BG_PLAY_HEADER: Color32 = Color32::from_rgb(28, 46, 30); // Play-in-Editor viewport header tint
pub const BG_OVERLAY_PILL: Color32 = Color32::from_rgba_premultiplied(24, 24, 24, 232);

pub const BORDER_SUBTLE: Color32 = Color32::from_rgb(30, 30, 30); // #1E1E1E crisp matte hairline
pub const BORDER_STRONG: Color32 = Color32::from_rgb(82, 82, 82); // #525252 focus / modal border

// Primary selection & semantic accents
pub const ACCENT_BLUE: Color32 = Color32::from_rgb(71, 114, 179); // #4772B3 primary selection/active UI accent
pub const ACCENT_BLUE_FILL: Color32 = Color32::from_rgba_premultiplied(32, 52, 82, 110);

pub const ACCENT_GREEN: Color32 = Color32::from_rgb(78, 154, 71); // muted industrial green (Play & Y axis)
pub const ACCENT_GREEN_BRIGHT: Color32 = Color32::from_rgb(106, 186, 98);
pub const ACCENT_GREEN_FILL: Color32 = Color32::from_rgba_premultiplied(24, 46, 22, 84);
pub const ACCENT_GREEN_SOLID_BG: Color32 = Color32::from_rgb(48, 96, 46);

pub const DANGER_RED: Color32 = Color32::from_rgb(214, 78, 78);
pub const DANGER_RED_FILL: Color32 = Color32::from_rgba_premultiplied(54, 22, 22, 92);
pub const AMBER: Color32 = Color32::from_rgb(228, 176, 68);
pub const AMBER_FILL: Color32 = Color32::from_rgba_premultiplied(56, 44, 18, 92);
pub const CYAN: Color32 = Color32::from_rgb(92, 184, 206);
pub const CYAN_FILL: Color32 = Color32::from_rgba_premultiplied(22, 46, 54, 90);

pub const RANGE_OUTSIDE_SHADE: Color32 = Color32::from_rgba_premultiplied(10, 10, 10, 140);
pub const RANGE_BRACKET_ORANGE: Color32 = Color32::from_rgb(226, 138, 48);

// 3D Axis colors
pub const AXIS_X: Color32 = Color32::from_rgb(220, 78, 78);
pub const AXIS_Y: Color32 = ACCENT_GREEN;
pub const AXIS_Z: Color32 = ACCENT_BLUE;

// 3-tier neutral text contrast hierarchy
pub const TEXT_PRIMARY: Color32 = Color32::from_rgb(230, 230, 230);
pub const TEXT_SECONDARY: Color32 = Color32::from_rgb(172, 172, 172);
pub const TEXT_MUTED: Color32 = Color32::from_rgb(122, 122, 122);

// Spacing & precision geometry grid (Blender 4.2 crisp 3px rounding)
pub const GRID_STEP: f32 = 8.0;
pub const CORNER_RADIUS_U8: u8 = 3;
pub const CORNER_RADIUS_F32: f32 = 3.0;
pub const CHIP_RADIUS_U8: u8 = 3;

/// Applies the unified Blender 4.2 matte graphite MC Rust Studio theme to `ctx`.
pub fn apply_studio_theme(ctx: &egui::Context) {
    ctx.set_theme(egui::Theme::Dark);
    let mut style: Style = (*ctx.style_of(egui::Theme::Dark)).clone();

    // Consistent typography: crisp heading + body/button + small + monospace
    style.text_styles = [
        (TextStyle::Heading, FontId::new(14.0, FontFamily::Proportional)),
        (TextStyle::Body, FontId::new(12.0, FontFamily::Proportional)),
        (TextStyle::Button, FontId::new(12.0, FontFamily::Proportional)),
        (TextStyle::Small, FontId::new(11.0, FontFamily::Proportional)),
        (TextStyle::Monospace, FontId::new(11.0, FontFamily::Monospace)),
    ]
    .into();

    // Calibrated spacing grid for dense multi-panel docks
    style.spacing.item_spacing = egui::vec2(6.0, 5.0);
    style.spacing.button_padding = egui::vec2(8.0, 4.0);
    style.spacing.window_margin = Margin::same(GRID_STEP as i8);
    style.spacing.menu_margin = Margin::same(6);
    style.spacing.indent = 16.0;
    style.spacing.interact_size.y = 22.0;
    style.spacing.slider_width = 120.0;
    style.spacing.combo_width = 110.0;

    let mut v = Visuals::dark();
    v.dark_mode = true;
    v.override_text_color = Some(TEXT_PRIMARY);
    v.panel_fill = BG_PANEL;
    v.window_fill = BG_SURFACE;
    v.faint_bg_color = Color32::from_rgb(44, 44, 44);
    v.extreme_bg_color = BG_VOID;

    v.window_corner_radius = CornerRadius::same(CORNER_RADIUS_U8);
    v.menu_corner_radius = CornerRadius::same(CORNER_RADIUS_U8);
    v.window_stroke = Stroke::new(1.0, BORDER_SUBTLE);

    v.selection.bg_fill = ACCENT_BLUE;
    v.selection.stroke = Stroke::new(1.0, Color32::from_rgb(112, 156, 220));
    v.hyperlink_color = Color32::from_rgb(112, 156, 220);
    v.warn_fg_color = AMBER;
    v.error_fg_color = DANGER_RED;

    let r = CornerRadius::same(CORNER_RADIUS_U8);
    let sel_stroke = Stroke::new(1.0, Color32::from_rgb(112, 156, 220));

    v.widgets.noninteractive.bg_fill = BG_PANEL;
    v.widgets.noninteractive.weak_bg_fill = BG_PANEL;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, BORDER_SUBTLE);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, TEXT_SECONDARY);
    v.widgets.noninteractive.corner_radius = r;

    v.widgets.inactive.bg_fill = BG_ELEVATED;
    v.widgets.inactive.weak_bg_fill = BG_ELEVATED;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0, BORDER_SUBTLE);
    v.widgets.inactive.fg_stroke = Stroke::new(1.0, TEXT_PRIMARY);
    v.widgets.inactive.corner_radius = r;

    v.widgets.hovered.bg_fill = BG_HOVER;
    v.widgets.hovered.weak_bg_fill = BG_HOVER;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, BORDER_STRONG);
    v.widgets.hovered.fg_stroke = Stroke::new(1.0, Color32::WHITE);
    v.widgets.hovered.corner_radius = r;

    v.widgets.active.bg_fill = BG_ACTIVE;
    v.widgets.active.weak_bg_fill = BG_ACTIVE;
    v.widgets.active.bg_stroke = sel_stroke;
    v.widgets.active.fg_stroke = Stroke::new(1.0, Color32::WHITE);
    v.widgets.active.corner_radius = r;

    v.widgets.open.bg_fill = BG_HOVER;
    v.widgets.open.weak_bg_fill = BG_HOVER;
    v.widgets.open.bg_stroke = Stroke::new(1.0, ACCENT_BLUE);
    v.widgets.open.fg_stroke = Stroke::new(1.0, Color32::WHITE);
    v.widgets.open.corner_radius = r;

    style.visuals = v;
    ctx.set_style_of(egui::Theme::Dark, style);
}
