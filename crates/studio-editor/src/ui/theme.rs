//! Unified Studio dark charcoal theme (8px grid, 6px corners, Minecraft green `#5BC236` accent).

use egui::{Color32, CornerRadius, FontFamily, FontId, Margin, Stroke, Style, TextStyle, Visuals};

// Core charcoal palette
pub const BG_VOID: Color32 = Color32::from_rgb(20, 22, 26);
pub const BG_PANEL: Color32 = Color32::from_rgb(30, 33, 38);
pub const BG_SURFACE: Color32 = Color32::from_rgb(38, 42, 49);
pub const BG_ELEVATED: Color32 = Color32::from_rgb(48, 53, 62);
pub const BG_HOVER: Color32 = Color32::from_rgb(56, 62, 72);
pub const BG_ACTIVE: Color32 = Color32::from_rgb(44, 52, 46);
pub const BG_OVERLAY_PILL: Color32 = Color32::from_rgba_premultiplied(19, 22, 26, 224);

pub const BORDER_SUBTLE: Color32 = Color32::from_rgb(54, 60, 70);
pub const BORDER_STRONG: Color32 = Color32::from_rgb(76, 84, 96);

// Brand & semantic colors
pub const ACCENT_GREEN: Color32 = Color32::from_rgb(91, 194, 54); // #5BC236
pub const ACCENT_GREEN_BRIGHT: Color32 = Color32::from_rgb(118, 224, 80);
pub const ACCENT_GREEN_FILL: Color32 = Color32::from_rgba_premultiplied(17, 37, 10, 48);
pub const ACCENT_GREEN_SOLID_BG: Color32 = Color32::from_rgb(46, 98, 34);

pub const DANGER_RED: Color32 = Color32::from_rgb(232, 78, 78);
pub const DANGER_RED_FILL: Color32 = Color32::from_rgba_premultiplied(47, 16, 16, 52);
pub const AMBER: Color32 = Color32::from_rgb(245, 188, 66);
pub const CYAN: Color32 = Color32::from_rgb(82, 210, 232);
pub const RANGE_OUTSIDE_SHADE: Color32 = Color32::from_rgba_premultiplied(6, 8, 10, 138);
pub const RANGE_BRACKET_ORANGE: Color32 = Color32::from_rgb(236, 142, 48);

// Axis colors (Blender / reference gizmo)
pub const AXIS_X: Color32 = Color32::from_rgb(228, 78, 78);
pub const AXIS_Y: Color32 = Color32::from_rgb(91, 194, 54);
pub const AXIS_Z: Color32 = Color32::from_rgb(72, 138, 240);

// Text hierarchy
pub const TEXT_PRIMARY: Color32 = Color32::from_rgb(234, 238, 244);
pub const TEXT_SECONDARY: Color32 = Color32::from_rgb(172, 180, 192);
pub const TEXT_MUTED: Color32 = Color32::from_rgb(120, 128, 140);

// Grid & geometry tokens
pub const GRID_STEP: f32 = 8.0;
pub const CORNER_RADIUS_U8: u8 = 6;
pub const CORNER_RADIUS_F32: f32 = 6.0;

/// Applies the cohesive MC Rust Studio dark charcoal theme to `ctx`. Call once at startup.
pub fn apply_theme(ctx: &egui::Context) {
    ctx.set_theme(egui::Theme::Dark);
    let mut style: Style = (*ctx.style_of(egui::Theme::Dark)).clone();

    // Consistent typography: 1 heading size + 2 body sizes (Body/Button + Small) + Monospace
    style.text_styles = [
        (TextStyle::Heading, FontId::new(15.0, FontFamily::Proportional)),
        (TextStyle::Body, FontId::new(12.5, FontFamily::Proportional)),
        (TextStyle::Button, FontId::new(12.5, FontFamily::Proportional)),
        (TextStyle::Small, FontId::new(11.0, FontFamily::Proportional)),
        (
            TextStyle::Monospace,
            FontId::new(11.5, FontFamily::Monospace),
        ),
    ]
    .into();

    // 8px spacing grid
    style.spacing.item_spacing = egui::vec2(GRID_STEP, 6.0);
    style.spacing.button_padding = egui::vec2(8.0, 4.0);
    style.spacing.window_margin = Margin::same(GRID_STEP as i8);
    style.spacing.menu_margin = Margin::same(6);
    style.spacing.indent = 16.0;
    style.spacing.interact_size.y = 22.0;
    style.spacing.slider_width = 136.0;
    style.spacing.combo_width = 110.0;

    let mut v = Visuals::dark();
    v.dark_mode = true;
    v.override_text_color = Some(TEXT_PRIMARY);
    v.panel_fill = BG_PANEL;
    v.window_fill = BG_SURFACE;
    v.faint_bg_color = Color32::from_rgb(34, 38, 44);
    v.extreme_bg_color = BG_VOID;

    v.window_corner_radius = CornerRadius::same(CORNER_RADIUS_U8);
    v.menu_corner_radius = CornerRadius::same(CORNER_RADIUS_U8);
    v.window_stroke = Stroke::new(1.0, BORDER_SUBTLE);

    v.selection.bg_fill = ACCENT_GREEN_SOLID_BG;
    v.selection.stroke = Stroke::new(1.0, ACCENT_GREEN);
    v.hyperlink_color = ACCENT_GREEN_BRIGHT;
    v.warn_fg_color = AMBER;
    v.error_fg_color = DANGER_RED;

    let r = CornerRadius::same(CORNER_RADIUS_U8);

    v.widgets.noninteractive.bg_fill = BG_PANEL;
    v.widgets.noninteractive.weak_bg_fill = BG_PANEL;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, BORDER_SUBTLE);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, TEXT_SECONDARY);
    v.widgets.noninteractive.corner_radius = r;

    v.widgets.inactive.bg_fill = BG_SURFACE;
    v.widgets.inactive.weak_bg_fill = BG_SURFACE;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0, BORDER_SUBTLE);
    v.widgets.inactive.fg_stroke = Stroke::new(1.0, TEXT_PRIMARY);
    v.widgets.inactive.corner_radius = r;

    v.widgets.hovered.bg_fill = BG_HOVER;
    v.widgets.hovered.weak_bg_fill = BG_HOVER;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, ACCENT_GREEN);
    v.widgets.hovered.fg_stroke = Stroke::new(1.0, Color32::WHITE);
    v.widgets.hovered.corner_radius = r;

    v.widgets.active.bg_fill = BG_ACTIVE;
    v.widgets.active.weak_bg_fill = BG_ACTIVE;
    v.widgets.active.bg_stroke = Stroke::new(1.5, ACCENT_GREEN_BRIGHT);
    v.widgets.active.fg_stroke = Stroke::new(1.5, Color32::WHITE);
    v.widgets.active.corner_radius = r;

    v.widgets.open.bg_fill = BG_ELEVATED;
    v.widgets.open.weak_bg_fill = BG_ELEVATED;
    v.widgets.open.bg_stroke = Stroke::new(1.0, ACCENT_GREEN);
    v.widgets.open.fg_stroke = Stroke::new(1.0, Color32::WHITE);
    v.widgets.open.corner_radius = r;

    style.visuals = v;
    ctx.set_style_of(egui::Theme::Dark, style);
}

/// Builds a matching dark charcoal `egui_dock::Style` with subtle separators and `#5BC236` accents.
pub fn dock_style(egui_style: &Style) -> egui_dock::Style {
    let mut s = egui_dock::Style::from_egui(egui_style);
    s.dock_area_padding = Some(Margin::same(0));
    s.main_surface_border_stroke = Stroke::new(1.0, BORDER_SUBTLE);
    s.main_surface_border_rounding = CornerRadius::same(0);

    s.separator.width = 2.0;
    s.separator.extra_interact_width = 4.0;
    s.separator.color_idle = BG_VOID;
    s.separator.color_hovered = ACCENT_GREEN;
    s.separator.color_dragged = ACCENT_GREEN_BRIGHT;

    s.tab_bar.height = 26.0;
    s.tab_bar.bg_fill = BG_VOID;
    s.tab_bar.hline_color = BORDER_SUBTLE;
    s.tab_bar.corner_radius = CornerRadius::same(0);

    let tab_round = CornerRadius {
        nw: 5,
        ne: 5,
        sw: 0,
        se: 0,
    };

    s.tab.spacing = 2.0;
    s.tab.hline_below_active_tab_name = false;

    s.tab.active.bg_fill = BG_PANEL;
    s.tab.active.outline_color = BORDER_SUBTLE;
    s.tab.active.text_color = TEXT_PRIMARY;
    s.tab.active.corner_radius = tab_round;

    s.tab.focused.bg_fill = BG_PANEL;
    s.tab.focused.outline_color = ACCENT_GREEN;
    s.tab.focused.text_color = Color32::WHITE;
    s.tab.focused.corner_radius = tab_round;

    s.tab.inactive.bg_fill = Color32::from_rgb(24, 27, 32);
    s.tab.inactive.outline_color = Color32::TRANSPARENT;
    s.tab.inactive.text_color = TEXT_MUTED;
    s.tab.inactive.corner_radius = tab_round;

    s.tab.hovered.bg_fill = BG_SURFACE;
    s.tab.hovered.outline_color = BORDER_STRONG;
    s.tab.hovered.text_color = TEXT_PRIMARY;
    s.tab.hovered.corner_radius = tab_round;

    s.tab.tab_body.bg_fill = BG_PANEL;
    s.tab.tab_body.stroke = Stroke::new(1.0, BORDER_SUBTLE);
    s.tab.tab_body.inner_margin = Margin::same(8);
    s.tab.tab_body.corner_radius = CornerRadius::same(0);

    s.overlay.selection_color = ACCENT_GREEN_FILL;
    s.buttons.close_tab_color = TEXT_MUTED;
    s.buttons.close_tab_active_color = TEXT_PRIMARY;
    s.buttons.close_tab_bg_fill = BG_HOVER;

    s
}

/// Helper to draw a subtle rounded section card container inside panels.
pub fn card_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(BG_SURFACE)
        .stroke(Stroke::new(1.0, BORDER_SUBTLE))
        .corner_radius(CornerRadius::same(CORNER_RADIUS_U8))
        .inner_margin(Margin::same(8))
}

/// Helper to draw a floating translucent overlay pill inside the viewport.
pub fn overlay_pill_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(BG_OVERLAY_PILL)
        .stroke(Stroke::new(1.0, BORDER_STRONG))
        .corner_radius(CornerRadius::same(CORNER_RADIUS_U8))
        .inner_margin(Margin::same(6))
}
