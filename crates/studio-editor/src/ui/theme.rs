//! Unified Blender 4.2 matte graphite theme wrapper re-exporting `studio_ui_kit` tokens, icons,
//! and responsive widgets alongside calibrated `egui_dock 0.23` styling.

pub use studio_ui_kit::*;

use egui::{Color32, CornerRadius, Margin, Stroke, Style};

/// Applies the cohesive Blender 4.2 matte graphite MC Rust Studio theme to `ctx`. Call once at startup.
pub fn apply_theme(ctx: &egui::Context) {
    studio_ui_kit::apply_studio_theme(ctx);
}

/// Builds a matching Blender 4.2 matte graphite `egui_dock::Style` with a `BG_VOID` (`#181818`)
/// tab bar, `BG_PANEL` (`#282828`) active tab highlighted by `ACCENT_BLUE` (`#4772B3`),
/// and crisp `1px BORDER_SUBTLE` separators.
pub fn dock_style(egui_style: &Style) -> egui_dock::Style {
    let mut s = egui_dock::Style::from_egui(egui_style);
    s.dock_area_padding = Some(Margin::same(0));
    s.main_surface_border_stroke = Stroke::new(1.0, BORDER_SUBTLE);
    s.main_surface_border_rounding = CornerRadius::same(0);

    s.separator.width = 2.0;
    s.separator.extra_interact_width = 4.0;
    s.separator.color_idle = BG_VOID;
    s.separator.color_hovered = ACCENT_BLUE;
    s.separator.color_dragged = Color32::from_rgb(112, 156, 220);

    s.tab_bar.height = 24.0;
    s.tab_bar.bg_fill = BG_VOID;
    s.tab_bar.hline_color = BORDER_SUBTLE;
    s.tab_bar.corner_radius = CornerRadius::same(0);

    let tab_round = CornerRadius {
        nw: CORNER_RADIUS_U8,
        ne: CORNER_RADIUS_U8,
        sw: 0,
        se: 0,
    };

    s.tab.spacing = 2.0;
    s.tab.hline_below_active_tab_name = false;

    s.tab.active.bg_fill = BG_PANEL;
    s.tab.active.outline_color = ACCENT_BLUE;
    s.tab.active.text_color = TEXT_PRIMARY;
    s.tab.active.corner_radius = tab_round;

    s.tab.focused.bg_fill = BG_PANEL;
    s.tab.focused.outline_color = Color32::from_rgb(106, 148, 212);
    s.tab.focused.text_color = Color32::WHITE;
    s.tab.focused.corner_radius = tab_round;

    s.tab.inactive.bg_fill = Color32::from_rgb(31, 31, 31);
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

    s.overlay.selection_color = ACCENT_BLUE_FILL;
    s.buttons.close_tab_color = TEXT_MUTED;
    s.buttons.close_tab_active_color = TEXT_PRIMARY;
    s.buttons.close_tab_bg_fill = BG_HOVER;

    s
}
