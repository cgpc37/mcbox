//! Reusable Studio UI kit widgets: Blender 4.2 matte buttons, icon buttons, calm matte status tags,
//! flat collapsible sections, overflow-proof Blender numeric progress sliders, empty states,
//! and unified search filter bars.

use crate::icons::{
    paint_chevron_down, paint_chevron_right, paint_close_x, paint_search,
};
use crate::tokens::{
    ACCENT_BLUE, ACCENT_GREEN, AMBER, BG_ELEVATED, BG_HOVER, BG_OVERLAY_PILL, BG_SURFACE, BG_VOID,
    BORDER_STRONG, BORDER_SUBTLE, CHIP_RADIUS_U8, CORNER_RADIUS_U8, CYAN, DANGER_RED,
    DANGER_RED_FILL, TEXT_MUTED, TEXT_PRIMARY, TEXT_SECONDARY,
};
use egui::{
    Align, Align2, Color32, CornerRadius, CursorIcon, FontId, Frame, Layout, Margin, Pos2, Rect,
    Response, RichText, Sense, Stroke, StrokeKind, Ui, Vec2,
};
use std::collections::hash_map::DefaultHasher;
use std::hash::Hasher;
use std::ops::RangeInclusive;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonRole {
    /// Blender 4.2 steel-blue primary CTA (`ACCENT_BLUE` fill + crisp highlight border).
    Primary,
    /// `BG_ELEVATED` + `BORDER_SUBTLE`.
    Secondary,
    /// Transparent idle, `BG_HOVER` on hover.
    Ghost,
    /// `DANGER_RED` accent / destructive CTA.
    Danger,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PillTone {
    Neutral,
    Success,
    Warn,
    Danger,
    Info,
}

/// Returns `(fill, border, dot_color, text_color)` for calm Blender-style matte status tags.
fn pill_style(tone: PillTone) -> (Color32, Color32, Color32, Color32) {
    let matte_bg = Color32::from_rgb(53, 53, 53); // #353535 calm matte tag surface
    match tone {
        PillTone::Neutral => (matte_bg, BORDER_SUBTLE, TEXT_MUTED, TEXT_SECONDARY),
        PillTone::Success => (matte_bg, BORDER_SUBTLE, ACCENT_GREEN, TEXT_PRIMARY),
        PillTone::Warn => (
            Color32::from_rgb(58, 50, 34),
            Color32::from_rgb(108, 88, 46),
            AMBER,
            Color32::from_rgb(236, 206, 138),
        ),
        PillTone::Danger => (
            Color32::from_rgb(62, 38, 38),
            Color32::from_rgb(122, 58, 58),
            DANGER_RED,
            Color32::from_rgb(242, 168, 168),
        ),
        PillTone::Info => (matte_bg, BORDER_SUBTLE, ACCENT_BLUE, TEXT_PRIMARY),
    }
}

/// Subtle matte section card container (`BG_SURFACE`, 1px `BORDER_SUBTLE`, 3px radius, 8px margin).
pub fn card_frame() -> Frame {
    Frame::new()
        .fill(BG_SURFACE)
        .stroke(Stroke::new(1.0, BORDER_SUBTLE))
        .corner_radius(CornerRadius::same(CORNER_RADIUS_U8))
        .inner_margin(Margin::same(8))
}

/// Floating translucent viewport overlay container (`BG_OVERLAY_PILL`, 1px `BORDER_STRONG`, 3px radius).
pub fn overlay_pill_frame() -> Frame {
    Frame::new()
        .fill(BG_OVERLAY_PILL)
        .stroke(Stroke::new(1.0, BORDER_STRONG))
        .corner_radius(CornerRadius::same(CORNER_RADIUS_U8))
        .inner_margin(Margin::same(6))
}

/// Styled button matching the 4-tier Blender 4.2 Studio button hierarchy.
pub fn styled_button(ui: &mut Ui, label: &str, role: ButtonRole) -> Response {
    let (fill, stroke, text_color, strong) = match role {
        ButtonRole::Primary => (
            ACCENT_BLUE,
            Stroke::new(1.0, Color32::from_rgb(106, 148, 212)),
            Color32::WHITE,
            true,
        ),
        ButtonRole::Secondary => (
            BG_ELEVATED,
            Stroke::new(1.0, BORDER_SUBTLE),
            TEXT_PRIMARY,
            false,
        ),
        ButtonRole::Ghost => (Color32::TRANSPARENT, Stroke::NONE, TEXT_SECONDARY, false),
        ButtonRole::Danger => (
            DANGER_RED_FILL,
            Stroke::new(1.0, DANGER_RED),
            Color32::WHITE,
            true,
        ),
    };

    let mut text = RichText::new(label).size(11.5).color(text_color);
    if strong {
        text = text.strong();
    }

    let btn = egui::Button::new(text)
        .fill(fill)
        .stroke(stroke)
        .corner_radius(CornerRadius::same(CORNER_RADIUS_U8));

    ui.add(btn)
}

/// Square `size × size` vector-icon button (zero Unicode/tofu dependency).
pub fn icon_button(
    ui: &mut Ui,
    size: f32,
    active: bool,
    enabled: bool,
    tooltip: &str,
    paint: impl FnOnce(&egui::Painter, Rect, Color32),
) -> Response {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, mut response) = ui.allocate_exact_size(Vec2::splat(size.max(16.0)), sense);

    if ui.is_rect_visible(rect) {
        let hovered = enabled && response.hovered();
        let (fill, stroke, icon_color) = if !enabled {
            (
                Color32::TRANSPARENT,
                Stroke::new(1.0, Color32::from_rgba_unmultiplied(48, 48, 48, 120)),
                Color32::from_rgba_unmultiplied(122, 122, 122, 130),
            )
        } else if active {
            (
                ACCENT_BLUE,
                Stroke::new(1.0, Color32::from_rgb(112, 156, 220)),
                Color32::WHITE,
            )
        } else if hovered {
            (BG_HOVER, Stroke::new(1.0, BORDER_STRONG), Color32::WHITE)
        } else {
            (
                BG_ELEVATED,
                Stroke::new(1.0, BORDER_SUBTLE),
                TEXT_SECONDARY,
            )
        };

        let painter = ui.painter();
        painter.rect(
            rect,
            CornerRadius::same(CHIP_RADIUS_U8),
            fill,
            stroke,
            StrokeKind::Inside,
        );

        let pad = (rect.width() * 0.20).clamp(2.5, 5.0);
        paint(painter, rect.shrink(pad), icon_color);
    }

    if !tooltip.is_empty() {
        response = response.on_hover_text(tooltip);
    }
    response
}

/// Calm Blender-style matte status tag (`#353535` surface + subtle 5px semantic dot + crisp text).
pub fn status_pill(ui: &mut Ui, text: &str, tone: PillTone) -> Response {
    let (fill, border, dot_col, fg) = pill_style(tone);
    let font = FontId::proportional(10.5);
    let galley = ui.painter().layout_no_wrap(text.to_owned(), font, fg);
    let dot_d = 5.0f32;
    let dot_gap = 5.0f32;
    let pad_x = 6.0f32;
    let pad_y = 2.5f32;
    let desired = Vec2::new(
        pad_x * 2.0 + dot_d + dot_gap + galley.size().x,
        galley.size().y.max(dot_d) + pad_y * 2.0,
    );
    let (rect, response) = ui.allocate_exact_size(desired, Sense::hover());

    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        painter.rect(
            rect,
            CornerRadius::same(CHIP_RADIUS_U8),
            fill,
            Stroke::new(1.0, border),
            StrokeKind::Inside,
        );
        let dot_center = Pos2::new(rect.left() + pad_x + dot_d * 0.5, rect.center().y);
        painter.circle_filled(dot_center, dot_d * 0.5, dot_col);

        let text_pos = Pos2::new(
            rect.left() + pad_x + dot_d + dot_gap,
            rect.center().y - galley.size().y * 0.5,
        );
        painter.galley(text_pos, galley, fg);
    }

    response
}

/// Blender Properties-style flat collapsible section bar with painted chevron, crisp title,
/// optional right-aligned matte status tag, and clean indented body without heavy nested borders.
pub fn collapsible_section<R>(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash,
    title: &str,
    badge: Option<(&str, PillTone)>,
    default_open: bool,
    add_body: impl FnOnce(&mut Ui) -> R,
) -> Option<R> {
    let mut hasher = DefaultHasher::new();
    id_salt.hash(&mut hasher);
    let id = ui.make_persistent_id(hasher.finish());
    let mut state =
        egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, default_open);

    let header_w = ui.available_width().max(80.0);
    let header_h = 23.0;
    let (rect, response) = ui.allocate_exact_size(Vec2::new(header_w, header_h), Sense::click());
    if response.clicked() {
        state.toggle(ui);
    }
    let is_open = state.is_open();

    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let hovered = response.hovered();
        let bg = if hovered { BG_HOVER } else { BG_SURFACE };

        painter.rect_filled(rect, CornerRadius::same(CHIP_RADIUS_U8), bg);
        // Crisp matte bottom hairline rather than heavy full-box nesting
        let hairline = if hovered { BORDER_STRONG } else { BORDER_SUBTLE };
        painter.line_segment(
            [
                Pos2::new(rect.left() + 2.0, rect.bottom() - 0.5),
                Pos2::new(rect.right() - 2.0, rect.bottom() - 0.5),
            ],
            Stroke::new(1.0, hairline),
        );

        let chevron_rect = Rect::from_center_size(
            Pos2::new(rect.left() + 11.0, rect.center().y),
            Vec2::splat(10.5),
        );
        let chevron_color = if hovered || is_open {
            TEXT_PRIMARY
        } else {
            TEXT_SECONDARY
        };
        if is_open {
            paint_chevron_down(painter, chevron_rect, chevron_color);
        } else {
            paint_chevron_right(painter, chevron_rect, chevron_color);
        }

        // Reserve right side for optional calm matte status tag
        let mut title_right_limit = rect.right() - 8.0;
        if let Some((badge_text, tone)) = badge {
            let (fill, pill_border, dot_col, fg) = pill_style(tone);
            let badge_galley =
                painter.layout_no_wrap(badge_text.to_owned(), FontId::proportional(10.0), fg);
            let dot_d = 4.5f32;
            let dot_gap = 4.0f32;
            let pill_size = Vec2::new(
                badge_galley.size().x + dot_d + dot_gap + 10.0,
                badge_galley.size().y + 4.0,
            );
            let pill_rect = Rect::from_min_size(
                Pos2::new(
                    rect.right() - 6.0 - pill_size.x,
                    rect.center().y - pill_size.y * 0.5,
                ),
                pill_size,
            );
            painter.rect(
                pill_rect,
                CornerRadius::same(CHIP_RADIUS_U8),
                fill,
                Stroke::new(1.0, pill_border),
                StrokeKind::Inside,
            );
            painter.circle_filled(
                Pos2::new(pill_rect.left() + 5.0 + dot_d * 0.5, pill_rect.center().y),
                dot_d * 0.5,
                dot_col,
            );
            painter.galley(
                Pos2::new(
                    pill_rect.left() + 5.0 + dot_d + dot_gap,
                    pill_rect.center().y - badge_galley.size().y * 0.5,
                ),
                badge_galley,
                fg,
            );
            title_right_limit = (pill_rect.left() - 6.0).max(rect.left() + 24.0);
        }

        let title_x = rect.left() + 22.0;
        let clip = Rect::from_min_max(
            Pos2::new(title_x, rect.top()),
            Pos2::new(title_right_limit.max(title_x), rect.bottom()),
        );
        painter.with_clip_rect(clip).text(
            Pos2::new(title_x, rect.center().y),
            Align2::LEFT_CENTER,
            title,
            FontId::proportional(11.5),
            TEXT_PRIMARY,
        );
    }

    let body_result = if is_open {
        let inner = Frame::new()
            .inner_margin(Margin {
                left: 6,
                right: 0,
                top: 4,
                bottom: 5,
            })
            .show(ui, |ui| add_body(ui))
            .inner;
        Some(inner)
    } else {
        None
    };

    state.store(ui.ctx());
    body_result
}

/// Responsive 2-column property row: left-aligned truncated label (with hover tooltip if provided
/// or long), right-aligned control filling exact remaining width without horizontal overflow.
pub fn property_row<R>(
    ui: &mut Ui,
    label: &str,
    tooltip: Option<&str>,
    add_control: impl FnOnce(&mut Ui, f32) -> R,
) -> R {
    let total_w = ui.available_width().max(120.0);
    let gap = 6.0;
    let label_w = (total_w * 0.40)
        .clamp(58.0, 140.0)
        .min((total_w - 66.0).max(48.0));
    let control_w = (total_w - label_w - gap).max(56.0);
    let row_h = ui.spacing().interact_size.y.max(20.0);

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;

        ui.allocate_ui_with_layout(
            Vec2::new(label_w, row_h),
            Layout::left_to_right(Align::Center),
            |ui| {
                ui.set_max_width(label_w);
                let resp = ui.add(
                    egui::Label::new(RichText::new(label).size(11.5).color(TEXT_SECONDARY))
                        .truncate(),
                );
                if let Some(tip) = tooltip
                    && !tip.is_empty()
                {
                    let _ = resp.on_hover_text(format!("{label}\n{tip}"));
                } else if label.len() > 11 {
                    let _ = resp.on_hover_text(label);
                }
            },
        );

        ui.allocate_ui_with_layout(
            Vec2::new(control_w, row_h),
            Layout::left_to_right(Align::Center),
            |ui| {
                ui.set_max_width(control_w);
                add_control(ui, control_w)
            },
        )
        .inner
    })
    .inner
}

fn format_blender_slider_value<Num: egui::emath::Numeric>(
    cur: f64,
    span: f64,
    suffix: &str,
) -> String {
    if Num::INTEGRAL {
        format!("{:.0}{suffix}", cur.round())
    } else if span <= 10.0 {
        format!("{cur:.2}{suffix}")
    } else if span <= 250.0 {
        format!("{cur:.1}{suffix}")
    } else {
        format!("{cur:.0}{suffix}")
    }
}

/// Blender 4.2 flat rectangular numeric progress-bar slider:
/// full `#3D3D3D` track, `#4772B3` proportional progress fill, crisp left label + right value readout,
/// click-drag horizontally to scrub, `Shift`-drag for fine precision, and double-click to type an exact value.
fn property_slider_numeric<Num: egui::emath::Numeric>(
    ui: &mut Ui,
    label: &str,
    value: &mut Num,
    range: RangeInclusive<Num>,
    suffix: &str,
    tooltip: Option<&str>,
) -> Response {
    let min_f = range.start().to_f64();
    let max_f = range.end().to_f64();
    let (lo, hi) = if min_f <= max_f {
        (min_f, max_f)
    } else {
        (max_f, min_f)
    };
    let span = (hi - lo).max(1e-9);

    let total_w = ui.available_width().max(80.0);
    let row_h = ui.spacing().interact_size.y.max(20.0);
    let (rect, mut response) =
        ui.allocate_exact_size(Vec2::new(total_w, row_h), Sense::click_and_drag());

    let edit_buf_id = response.id.with("blender_slider_edit_buf");
    let drag_f64_id = response.id.with("blender_slider_drag_f64");
    let mut edit_buf: Option<String> = ui.ctx().data(|d| d.get_temp(edit_buf_id));

    if response.double_clicked() {
        let cur = value.to_f64();
        let initial = if Num::INTEGRAL {
            format!("{:.0}", cur.round())
        } else {
            format!("{cur:.3}")
                .trim_end_matches('0')
                .trim_end_matches('.')
                .to_owned()
        };
        edit_buf = Some(initial);
    }

    if let Some(mut buf) = edit_buf {
        let mut commit = false;
        let mut cancel = false;

        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(rect)
                .layout(Layout::left_to_right(Align::Center)),
            |ui| {
                let edit_resp = ui.add(
                    egui::TextEdit::singleline(&mut buf)
                        .desired_width(rect.width())
                        .font(FontId::monospace(11.5)),
                );
                if response.double_clicked() {
                    edit_resp.request_focus();
                }
                if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    cancel = true;
                } else if ui.input(|i| i.key_pressed(egui::Key::Enter)) || edit_resp.lost_focus() {
                    commit = true;
                }
            },
        );

        if cancel {
            ui.ctx().data_mut(|d| d.remove::<String>(edit_buf_id));
        } else if commit {
            if let Ok(parsed) = buf.trim().parse::<f64>() {
                let clamped = parsed.clamp(lo, hi);
                let final_v = if Num::INTEGRAL {
                    clamped.round()
                } else {
                    clamped
                };
                let next = Num::from_f64(final_v);
                if (next.to_f64() - value.to_f64()).abs() > 1e-12 {
                    *value = next;
                    response.mark_changed();
                }
            }
            ui.ctx().data_mut(|d| d.remove::<String>(edit_buf_id));
        } else {
            ui.ctx().data_mut(|d| d.insert_temp(edit_buf_id, buf));
        }
    } else {
        if response.hovered() || response.dragged() {
            ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
        }

        if response.drag_started() {
            ui.ctx()
                .data_mut(|d| d.insert_temp(drag_f64_id, value.to_f64()));
        }

        if response.dragged() {
            let (dx, shift_fine) = ui.input(|i| (i.pointer.delta().x, i.modifiers.shift));
            if dx.abs() > 0.0 {
                let sensitivity = if shift_fine { 0.15 } else { 1.0 };
                let prev_f = ui
                    .ctx()
                    .data(|d| d.get_temp::<f64>(drag_f64_id))
                    .unwrap_or_else(|| value.to_f64());
                let delta_val = (f64::from(dx) / f64::from(rect.width().max(24.0)))
                    * span
                    * sensitivity;
                let accum = (prev_f + delta_val).clamp(lo, hi);
                ui.ctx().data_mut(|d| d.insert_temp(drag_f64_id, accum));
                let snapped = if Num::INTEGRAL { accum.round() } else { accum };
                let next = Num::from_f64(snapped);
                if (next.to_f64() - value.to_f64()).abs() > 1e-12 {
                    *value = next;
                    response.mark_changed();
                }
            }
        } else if response.drag_stopped() {
            ui.ctx().data_mut(|d| d.remove::<f64>(drag_f64_id));
        }

        if ui.is_rect_visible(rect) {
            let painter = ui.painter();
            let hovered = response.hovered();
            let active = response.dragged();
            let cur = value.to_f64().clamp(lo, hi);
            let frac = ((cur - lo) / span).clamp(0.0, 1.0) as f32;

            let track_bg = if active {
                BG_HOVER
            } else if hovered {
                Color32::from_rgb(70, 70, 70)
            } else {
                BG_ELEVATED
            };
            let track_border = if active {
                Color32::from_rgb(112, 156, 220)
            } else if hovered {
                BORDER_STRONG
            } else {
                BORDER_SUBTLE
            };

            let r = CornerRadius::same(CORNER_RADIUS_U8);
            painter.rect(
                rect,
                r,
                track_bg,
                Stroke::new(1.0, track_border),
                StrokeKind::Inside,
            );

            // Proportional Blender steel-blue fill bar clipped strictly inside the track
            if frac > 0.001 {
                let inner = rect.shrink(1.0);
                let fill_w = (inner.width() * frac).clamp(0.0, inner.width());
                let fill_rect =
                    Rect::from_min_size(inner.min, Vec2::new(fill_w, inner.height().max(1.0)));
                let fill_col = if active {
                    Color32::from_rgb(86, 130, 198)
                } else if hovered {
                    Color32::from_rgb(78, 122, 188)
                } else {
                    ACCENT_BLUE
                };
                painter.with_clip_rect(inner).rect_filled(
                    fill_rect,
                    CornerRadius::same(CORNER_RADIUS_U8.saturating_sub(1)),
                    fill_col,
                );
            }

            // Right-aligned numeric value readout + left-aligned clipped label
            let val_text = format_blender_slider_value::<Num>(cur, span, suffix);
            let val_galley =
                painter.layout_no_wrap(val_text, FontId::monospace(11.0), TEXT_PRIMARY);
            let pad_x = 7.0f32;
            let val_x = (rect.right() - pad_x - val_galley.size().x).max(rect.left() + pad_x);
            let val_pos = Pos2::new(val_x, rect.center().y - val_galley.size().y * 0.5);

            let label_max_x = (val_x - 6.0).max(rect.left() + pad_x);
            if label_max_x > rect.left() + pad_x + 4.0 {
                let label_clip = Rect::from_min_max(
                    Pos2::new(rect.left() + pad_x, rect.top()),
                    Pos2::new(label_max_x, rect.bottom()),
                );
                let label_col = if active || hovered {
                    Color32::WHITE
                } else {
                    TEXT_PRIMARY
                };
                painter.with_clip_rect(label_clip).text(
                    Pos2::new(rect.left() + pad_x, rect.center().y),
                    Align2::LEFT_CENTER,
                    label,
                    FontId::proportional(11.5),
                    label_col,
                );
            }
            painter
                .with_clip_rect(rect.shrink(1.0))
                .galley(val_pos, val_galley, TEXT_PRIMARY);
        }
    }

    let hint_text = match tooltip {
        Some(tip) if !tip.is_empty() => {
            format!("{label}\n{tip}\nDrag to scrub · Shift+Drag fine · Double-click to type")
        }
        _ => format!("{label} — Drag to scrub · Shift+Drag fine · Double-click to type"),
    };
    response = response.on_hover_text(hint_text);
    response
}

/// Blender-style flat rectangular f32 numeric progress slider (NEVER clips in 260px docks).
pub fn property_slider(
    ui: &mut Ui,
    label: &str,
    value: &mut f32,
    range: RangeInclusive<f32>,
    suffix: &str,
    tooltip: Option<&str>,
) -> Response {
    property_slider_numeric(ui, label, value, range, suffix, tooltip)
}

/// Blender-style flat rectangular f64 numeric progress slider variant.
pub fn property_slider_f64(
    ui: &mut Ui,
    label: &str,
    value: &mut f64,
    range: RangeInclusive<f64>,
    suffix: &str,
    tooltip: Option<&str>,
) -> Response {
    property_slider_numeric(ui, label, value, range, suffix, tooltip)
}

/// Blender-style flat rectangular u32 integer numeric progress slider variant.
pub fn property_slider_u32(
    ui: &mut Ui,
    label: &str,
    value: &mut u32,
    range: RangeInclusive<u32>,
    suffix: &str,
    tooltip: Option<&str>,
) -> Response {
    property_slider_numeric(ui, label, value, range, suffix, tooltip)
}

/// Blender-style flat rectangular i32 integer numeric progress slider variant.
pub fn property_slider_i32(
    ui: &mut Ui,
    label: &str,
    value: &mut i32,
    range: RangeInclusive<i32>,
    suffix: &str,
    tooltip: Option<&str>,
) -> Response {
    property_slider_numeric(ui, label, value, range, suffix, tooltip)
}

/// Calm empty-state card with title, concise body guidance, and optional primary CTA button.
/// Returns `true` when the optional CTA button is clicked.
pub fn empty_state_card(
    ui: &mut Ui,
    title: &str,
    body: &str,
    primary_cta: Option<&str>,
) -> bool {
    let mut clicked = false;
    card_frame().show(ui, |ui| {
        ui.set_width(ui.available_width().max(120.0));
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 5.0;
            ui.label(RichText::new(title).strong().size(12.5).color(TEXT_PRIMARY));
            ui.label(RichText::new(body).size(11.5).color(TEXT_SECONDARY));
            if let Some(cta) = primary_cta {
                ui.add_space(2.0);
                if styled_button(ui, cta, ButtonRole::Primary).clicked() {
                    clicked = true;
                }
            }
        });
    });
    clicked
}

/// Unified search input bar with painted magnifying-glass icon and inline vector `×` clear button.
/// Returns `true` if the query text changed.
pub fn search_filter_bar(ui: &mut Ui, query: &mut String, hint: &str) -> bool {
    let mut changed = false;
    let total_w = ui.available_width().max(90.0);

    Frame::new()
        .fill(BG_VOID)
        .stroke(Stroke::new(1.0, BORDER_SUBTLE))
        .corner_radius(CornerRadius::same(CORNER_RADIUS_U8))
        .inner_margin(Margin::symmetric(6, 3))
        .show(ui, |ui| {
            ui.set_width((total_w - 14.0).max(76.0));
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;

                let (icon_rect, _) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
                paint_search(ui.painter(), icon_rect, TEXT_MUTED);

                let clear_reserve = if query.is_empty() { 0.0 } else { 20.0 };
                let edit_w = (ui.available_width() - clear_reserve).max(40.0);
                let resp = ui.add(
                    egui::TextEdit::singleline(query)
                        .hint_text(RichText::new(hint).size(11.5).color(TEXT_MUTED))
                        .frame(Frame::NONE)
                        .desired_width(edit_w),
                );
                if resp.changed() {
                    changed = true;
                }

                if !query.is_empty() {
                    let (x_rect, x_resp) =
                        ui.allocate_exact_size(Vec2::splat(15.0), Sense::click());
                    let x_col = if x_resp.hovered() {
                        TEXT_PRIMARY
                    } else {
                        TEXT_MUTED
                    };
                    paint_close_x(ui.painter(), x_rect.shrink(2.0), x_col);
                    if x_resp.on_hover_text("Clear search").clicked() {
                        query.clear();
                        changed = true;
                    }
                }
            });
        });

    let _ = CYAN;
    changed
}
