//! Authentic *The Sims 4* frosted-white `egui 0.38` UI overlays & Reactive Radial Pie Menu
//! for **BlockSims — Suburban Life** (`#![forbid(unsafe_code)]`).
//!
//! Visual design follows the Nano Banana 3 frosted-white HUD mockup:
//! - Translucent pearl-white panels (`rgba(246, 250, 255, 232)`), soft sky-blue borders
//!   (`rgb(174, 206, 234)`), slate-navy typography (`rgb(36, 48, 66)`), vibrant Sims emerald
//!   accents (`rgb(42, 196, 94)`), subtle drop shadows, and rounded pill geometry.
//! - Driven by MCBOX's [`UiReactiveAnimator`] stored per `egui::Context` for smooth `EaseOutBack`
//!   Radial Pie Menu pop-in, hover lift/scale, and diagonal glossy sheen sweeps (`paint_sheen_sweep`).
//! - Queries runtime textures from [`SimsTextureAtlas`] (`sims:icon_sims_plumbob`,
//!   `sims:icon_need_*`, plus live hardware-rendered 3D Sim bust portraits
//!   `sims:portrait_active` and `sims:portrait_sim_*`) with crisp vector/voxel fallbacks so
//!   headless tests render cleanly without GPU.

#![forbid(unsafe_code)]

use super::types::{
    SimEmotion, SimNeedKind, SimQueuedAction, SimsEngine, SimsFloorView, SimsPieMenu,
    SimsTextureAtlas, SimsTimeSpeed, SimsUiAction, SimsWallMode,
};
use crate::ui_anim::{
    UiAnimPhase, UiEasing, UiMotionPreset, UiReactionConfig, UiReactiveAnimator, UiTransform2D,
    paint_sheen_sweep,
};
use egui::{
    Align2, Color32, CornerRadius, FontId, Id, Order, Painter, Pos2, Rect, Sense, Shape, Stroke,
    StrokeKind, Ui, pos2, vec2,
};
use glam::{Mat4, Vec3};

// ── Per-Context Reactive Animation Bank ──────────────────────────────────────

const SIMS_UI_ANIM_KEY: &str = "mcbox_sims_reactive_ui_anim";

type PieMenuSignature = (String, Option<u32>, Option<usize>, usize, i32, i32);

#[derive(Clone, Debug, Default)]
struct SimsOverlayAnimBank {
    animator: UiReactiveAnimator,
    last_pie_sig: Option<PieMenuSignature>,
    last_pie_open_t: f32,
}

impl SimsOverlayAnimBank {
    fn id() -> Id {
        Id::unique(SIMS_UI_ANIM_KEY)
    }

    fn take(ctx: &egui::Context) -> Self {
        ctx.data_mut(|d| std::mem::take(d.get_temp_mut_or_default::<Self>(Self::id())))
    }

    fn store(ctx: &egui::Context, state: Self) {
        ctx.data_mut(|d| d.insert_temp(Self::id(), state));
    }
}

// ── Authentic Sims 4 Frosted-White Palette ───────────────────────────────────

// Premultiplied frosted pearl-white constants matching unmultiplied rgba(246, 250, 255, 232) etc.
const SIMS_PANEL_BG_UNMULT: Color32 = Color32::from_rgba_premultiplied(224, 227, 232, 232);
const SIMS_PANEL_SOLID: Color32 = Color32::from_rgba_premultiplied(243, 245, 246, 246);
const SIMS_TILE_IDLE: Color32 = Color32::from_rgba_premultiplied(209, 215, 221, 224);
const SIMS_TILE_ACTIVE: Color32 = Color32::from_rgba_premultiplied(252, 252, 252, 252);
const SIMS_TILE_HOVER: Color32 = Color32::from_rgba_premultiplied(239, 246, 250, 250);
const SIMS_BORDER: Color32 = Color32::from_rgb(174, 206, 234);
const SIMS_BORDER_SOFT: Color32 = Color32::from_rgb(200, 220, 238);
const SIMS_SKY_ACCENT: Color32 = Color32::from_rgb(56, 152, 226);
const SIMS_SKY_LIGHT: Color32 = Color32::from_rgb(112, 186, 244);
const SIMS_SKY_PALE: Color32 = Color32::from_rgb(220, 238, 252);
const SIMS_TEXT: Color32 = Color32::from_rgb(36, 48, 66);
const SIMS_TEXT_MUTED: Color32 = Color32::from_rgb(94, 112, 136);
const SIMS_EMERALD: Color32 = Color32::from_rgb(42, 196, 94);
const SIMS_EMERALD_BRIGHT: Color32 = Color32::from_rgb(66, 218, 114);
const SIMS_EMERALD_DARK: Color32 = Color32::from_rgb(24, 152, 68);
const SIMS_TRACK_BG: Color32 = Color32::from_rgb(212, 224, 236);
const SIMS_DANGER_RED: Color32 = Color32::from_rgb(228, 48, 56);
const SIMS_WARN_AMBER: Color32 = Color32::from_rgb(238, 146, 36);
const SIMS_MID_LIME: Color32 = Color32::from_rgb(190, 206, 42);

const UV_FULL: Rect = Rect {
    min: Pos2 { x: 0.0, y: 0.0 },
    max: Pos2 { x: 1.0, y: 1.0 },
};

#[inline]
fn ui_scale(rect: Rect) -> f32 {
    (rect.width() / 1280.0)
        .min(rect.height() / 720.0)
        .clamp(0.70, 1.25)
}

#[inline]
fn mul_alpha(c: Color32, alpha: f32) -> Color32 {
    c.gamma_multiply(alpha.clamp(0.0, 1.0))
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

#[inline]
fn radius_u8(v: f32) -> CornerRadius {
    CornerRadius::same(v.round().clamp(0.0, 255.0) as u8)
}

fn format_simoleons(amount: u32) -> String {
    let raw = amount.to_string();
    let mut out = String::with_capacity(raw.len() + 4);
    out.push_str("§ ");
    let len = raw.len();
    for (idx, ch) in raw.chars().enumerate() {
        if idx > 0 && (len - idx).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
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

// ── Reactive Motion Presets ──────────────────────────────────────────────────

fn sims_button_reaction() -> UiReactionConfig {
    UiReactionConfig {
        enter_preset: UiMotionPreset::None,
        enter_easing: UiEasing::EaseOutCubic,
        enter_duration_s: 0.16,
        enter_delay_s: 0.0,
        hover_scale: 1.05,
        hover_lift_px: 1.8,
        hover_sheen: true,
        press_scale: 0.95,
        select_pop_scale: 1.08,
        select_duration_s: 0.16,
        exit_preset: UiMotionPreset::None,
        exit_duration_s: 0.14,
    }
}

fn sims_cta_reaction() -> UiReactionConfig {
    UiReactionConfig {
        enter_preset: UiMotionPreset::FadePop,
        enter_easing: UiEasing::EaseOutBack,
        enter_duration_s: 0.28,
        enter_delay_s: 0.05,
        hover_scale: 1.055,
        hover_lift_px: 2.5,
        hover_sheen: true,
        press_scale: 0.96,
        select_pop_scale: 1.10,
        select_duration_s: 0.20,
        exit_preset: UiMotionPreset::FadePop,
        exit_duration_s: 0.16,
    }
}

fn sims_pie_petal_reaction(idx: usize) -> UiReactionConfig {
    UiReactionConfig {
        enter_preset: UiMotionPreset::FadePop,
        enter_easing: UiEasing::EaseOutBack,
        enter_duration_s: 0.24,
        enter_delay_s: idx as f32 * 0.032,
        hover_scale: 1.07,
        hover_lift_px: 3.5,
        hover_sheen: true,
        press_scale: 0.95,
        select_pop_scale: 1.10,
        select_duration_s: 0.18,
        exit_preset: UiMotionPreset::FadePop,
        exit_duration_s: 0.14,
    }
}

fn widget_is_busy(bank: &SimsOverlayAnimBank, key: &str, tr: UiTransform2D) -> bool {
    if matches!(
        tr.phase,
        UiAnimPhase::Entering | UiAnimPhase::Hovered | UiAnimPhase::Pressed | UiAnimPhase::Selected
    ) {
        return true;
    }
    bank.animator.states.get(key).is_some_and(|st| {
        st.hover_t > 0.005
            || st.press_t > 0.005
            || st.pulse_t > 0.005
            || (st.sheen_t >= -0.25 && st.sheen_t <= 1.25)
    })
}

// ── Frosted Panel & Shadow Painters ──────────────────────────────────────────

fn paint_frosted_panel(
    painter: &Painter,
    rect: Rect,
    rounding: CornerRadius,
    fill: Color32,
    border: Color32,
    border_width: f32,
    alpha: f32,
) {
    if !rect.is_positive() || alpha <= 0.01 {
        return;
    }
    // Layered cool-slate drop shadow for crisp float above sunlit grass & floors
    let shadow_outer = rect.translate(vec2(0.0, 3.5)).expand(1.5);
    painter.rect_filled(
        shadow_outer,
        rounding,
        Color32::from_rgba_unmultiplied(18, 34, 58, (30.0 * alpha) as u8),
    );
    let shadow_inner = rect.translate(vec2(0.0, 1.5)).expand(0.5);
    painter.rect_filled(
        shadow_inner,
        rounding,
        Color32::from_rgba_unmultiplied(18, 34, 58, (36.0 * alpha) as u8),
    );

    // Pearl-white frosted card body
    painter.rect_filled(rect, rounding, mul_alpha(fill, alpha));

    // Delicate top-edge pearl glass sheen line
    let top_glow = Rect::from_min_max(
        pos2(rect.min.x + 3.0, rect.min.y + 1.0),
        pos2(rect.max.x - 3.0, (rect.min.y + rect.height() * 0.34).min(rect.max.y)),
    );
    if top_glow.is_positive() {
        painter.rect_filled(
            top_glow,
            rounding,
            Color32::from_rgba_unmultiplied(255, 255, 255, (64.0 * alpha) as u8),
        );
    }

    // Crisp sky-blue rounded frame
    if border_width > 0.0 {
        painter.rect_stroke(
            rect,
            rounding,
            Stroke::new(border_width, mul_alpha(border, alpha)),
            StrokeKind::Inside,
        );
    }
}

fn need_bar_color(value: f32, time_s: f32) -> (Color32, bool) {
    if value >= 60.0 {
        (SIMS_EMERALD, false)
    } else if value >= 35.0 {
        let t = ((value - 35.0) / 25.0).clamp(0.0, 1.0);
        (lerp_color(SIMS_MID_LIME, SIMS_EMERALD, t), false)
    } else if value >= 18.0 {
        let t = ((value - 18.0) / 17.0).clamp(0.0, 1.0);
        (lerp_color(SIMS_WARN_AMBER, SIMS_MID_LIME, t), false)
    } else {
        let pulse = 0.5 + 0.5 * (time_s * 6.5).sin();
        let col = lerp_color(SIMS_DANGER_RED, Color32::from_rgb(255, 102, 92), pulse * 0.55);
        (col, true)
    }
}

// ── Icon Atlas + Vector Fallbacks ────────────────────────────────────────────

fn paint_sims_icon(
    painter: &Painter,
    atlas: &SimsTextureAtlas,
    key: &str,
    rect: Rect,
    alpha: f32,
) {
    if !rect.is_positive() || alpha <= 0.01 {
        return;
    }
    let tint = Color32::from_rgba_unmultiplied(255, 255, 255, (255.0 * alpha.clamp(0.0, 1.0)) as u8);
    if let Some(tex) = atlas.get(key) {
        painter.image(tex, rect, UV_FULL, tint);
        return;
    }
    match key {
        "sims:icon_sims_plumbob" => paint_vector_plumbob(painter, rect, SIMS_EMERALD, alpha),
        "sims:icon_need_bladder" => paint_vector_bladder(painter, rect, alpha),
        "sims:icon_need_hunger" => paint_vector_hunger(painter, rect, alpha),
        "sims:icon_need_energy" => paint_vector_energy(painter, rect, alpha),
        "sims:icon_need_fun" => paint_vector_fun(painter, rect, alpha),
        "sims:icon_need_social" => paint_vector_social(painter, rect, alpha),
        "sims:icon_need_hygiene" => paint_vector_hygiene(painter, rect, alpha),
        _ => paint_vector_plumbob(painter, rect, SIMS_SKY_ACCENT, alpha),
    }
}

fn paint_vector_plumbob(painter: &Painter, rect: Rect, base: Color32, alpha: f32) {
    let c = rect.center();
    let rx = rect.width() * 0.34;
    let ry = rect.height() * 0.48;
    let top = pos2(c.x, c.y - ry);
    let bot = pos2(c.x, c.y + ry);
    let left = pos2(c.x - rx, c.y);
    let right = pos2(c.x + rx, c.y);
    let mid_l = pos2(c.x - rx * 0.32, c.y);
    let mid_r = pos2(c.x + rx * 0.32, c.y);

    let bright = mul_alpha(lerp_color(base, Color32::from_rgb(194, 255, 168), 0.48), alpha);
    let main_col = mul_alpha(base, alpha);
    let shade = mul_alpha(lerp_color(base, Color32::from_rgb(12, 84, 42), 0.44), alpha);
    let deep = mul_alpha(lerp_color(base, Color32::from_rgb(8, 56, 28), 0.62), alpha);
    let stroke = Stroke::new(1.1, mul_alpha(Color32::from_rgb(16, 98, 48), alpha));

    // Upper facets
    painter.add(Shape::convex_polygon(vec![top, mid_l, left], bright, Stroke::NONE));
    painter.add(Shape::convex_polygon(vec![top, mid_r, mid_l], main_col, Stroke::NONE));
    painter.add(Shape::convex_polygon(vec![top, right, mid_r], shade, Stroke::NONE));
    // Lower facets
    painter.add(Shape::convex_polygon(vec![left, mid_l, bot], main_col, Stroke::NONE));
    painter.add(Shape::convex_polygon(vec![mid_l, mid_r, bot], shade, Stroke::NONE));
    painter.add(Shape::convex_polygon(vec![mid_r, right, bot], deep, Stroke::NONE));
    // Crisp diamond perimeter
    painter.add(Shape::closed_line(vec![top, right, bot, left], stroke));
    // Specular glint
    painter.circle_filled(
        pos2(c.x - rx * 0.25, c.y - ry * 0.28),
        (rect.width() * 0.08).max(1.2),
        mul_alpha(Color32::from_rgba_unmultiplied(255, 255, 255, 210), alpha),
    );
}

fn paint_vector_bladder(painter: &Painter, rect: Rect, alpha: f32) {
    let w = rect.width();
    let h = rect.height();
    let p0 = rect.min;
    let body = mul_alpha(Color32::WHITE, alpha);
    let outline = Stroke::new(1.2, mul_alpha(SIMS_TEXT, alpha));
    // Tank
    let tank = Rect::from_min_size(pos2(p0.x + w * 0.16, p0.y + h * 0.16), vec2(w * 0.24, h * 0.40));
    painter.rect_filled(tank, CornerRadius::same(2), body);
    painter.rect_stroke(tank, CornerRadius::same(2), outline, StrokeKind::Inside);
    // Bowl
    let bowl = Rect::from_min_size(pos2(p0.x + w * 0.36, p0.y + h * 0.42), vec2(w * 0.48, h * 0.26));
    painter.rect_filled(bowl, CornerRadius::same(4), body);
    painter.rect_stroke(bowl, CornerRadius::same(4), outline, StrokeKind::Inside);
    // Pedestal
    let ped = Rect::from_min_size(pos2(p0.x + w * 0.38, p0.y + h * 0.65), vec2(w * 0.32, h * 0.20));
    painter.rect_filled(ped, CornerRadius::same(2), mul_alpha(SIMS_SKY_PALE, alpha));
    painter.rect_stroke(ped, CornerRadius::same(2), outline, StrokeKind::Inside);
}

fn paint_vector_hunger(painter: &Painter, rect: Rect, alpha: f32) {
    let c = rect.center();
    let r = rect.width().min(rect.height()) * 0.34;
    let stroke = Stroke::new(1.5, mul_alpha(Color32::WHITE, alpha));
    // Crisp crossed fork & knife
    painter.line_segment(
        [pos2(c.x - r * 0.68, c.y - r * 0.72), pos2(c.x + r * 0.68, c.y + r * 0.72)],
        stroke,
    );
    painter.line_segment(
        [pos2(c.x + r * 0.68, c.y - r * 0.72), pos2(c.x - r * 0.68, c.y + r * 0.72)],
        stroke,
    );
    painter.circle_stroke(c, r * 0.92, Stroke::new(1.1, mul_alpha(Color32::WHITE, alpha * 0.8)));
}

fn paint_vector_energy(painter: &Painter, rect: Rect, alpha: f32) {
    let c = rect.center();
    let rx = rect.width() * 0.28;
    let ry = rect.height() * 0.40;
    // Crisp lightning bolt
    let pts = [
        pos2(c.x + rx * 0.15, c.y - ry),
        pos2(c.x - rx * 0.75, c.y + ry * 0.08),
        pos2(c.x - rx * 0.05, c.y + ry * 0.08),
        pos2(c.x - rx * 0.22, c.y + ry),
        pos2(c.x + rx * 0.75, c.y - ry * 0.10),
        pos2(c.x + rx * 0.05, c.y - ry * 0.10),
    ];
    painter.add(Shape::convex_polygon(
        vec![pts[0], pts[1], pts[2], pts[5]],
        mul_alpha(Color32::WHITE, alpha),
        Stroke::NONE,
    ));
    painter.add(Shape::convex_polygon(
        vec![pts[2], pts[3], pts[4], pts[5]],
        mul_alpha(Color32::from_rgb(255, 248, 178), alpha),
        Stroke::NONE,
    ));
}

fn paint_vector_fun(painter: &Painter, rect: Rect, alpha: f32) {
    let c = rect.center();
    let r = rect.width().min(rect.height()) * 0.36;
    let white = mul_alpha(Color32::WHITE, alpha);
    painter.circle_stroke(c, r, Stroke::new(1.5, white));
    painter.circle_filled(pos2(c.x - r * 0.34, c.y - r * 0.22), (r * 0.14).max(1.0), white);
    painter.circle_filled(pos2(c.x + r * 0.34, c.y - r * 0.22), (r * 0.14).max(1.0), white);
    // Happy curved smile
    let smile = vec![
        pos2(c.x - r * 0.44, c.y + r * 0.12),
        pos2(c.x - r * 0.20, c.y + r * 0.38),
        pos2(c.x + r * 0.20, c.y + r * 0.38),
        pos2(c.x + r * 0.44, c.y + r * 0.12),
    ];
    painter.add(Shape::line(smile, Stroke::new(1.5, white)));
}

fn paint_vector_social(painter: &Painter, rect: Rect, alpha: f32) {
    let w = rect.width();
    let h = rect.height();
    let p0 = rect.min;
    let white = mul_alpha(Color32::WHITE, alpha);
    let r1 = Rect::from_min_size(pos2(p0.x + w * 0.14, p0.y + h * 0.20), vec2(w * 0.56, h * 0.40));
    painter.rect_filled(r1, CornerRadius::same(4), white);
    let r2 = Rect::from_min_size(pos2(p0.x + w * 0.32, p0.y + h * 0.44), vec2(w * 0.52, h * 0.34));
    painter.rect_filled(r2, CornerRadius::same(4), mul_alpha(SIMS_SKY_PALE, alpha));
    painter.rect_stroke(r2, CornerRadius::same(4), Stroke::new(1.0, mul_alpha(SIMS_TEXT, alpha)), StrokeKind::Inside);
}

fn paint_vector_hygiene(painter: &Painter, rect: Rect, alpha: f32) {
    let c = rect.center();
    let r = rect.width().min(rect.height()) * 0.28;
    let drop = vec![
        pos2(c.x, c.y - r * 1.35),
        pos2(c.x + r * 0.95, c.y + r * 0.25),
        pos2(c.x, c.y + r * 1.15),
        pos2(c.x - r * 0.95, c.y + r * 0.25),
    ];
    painter.add(Shape::convex_polygon(
        drop,
        mul_alpha(Color32::WHITE, alpha),
        Stroke::new(1.0, mul_alpha(SIMS_SKY_ACCENT, alpha)),
    ));
    painter.circle_filled(
        pos2(c.x + r * 0.9, c.y - r * 0.85),
        (r * 0.28).max(1.2),
        mul_alpha(Color32::from_rgb(228, 250, 255), alpha),
    );
}

fn paint_need_icon_badge(
    painter: &Painter,
    atlas: &SimsTextureAtlas,
    key: &str,
    center: Pos2,
    radius: f32,
    accent: Color32,
    alpha: f32,
) {
    let has_tex = atlas.get(key).is_some();
    let bg = if has_tex {
        mul_alpha(Color32::from_rgba_unmultiplied(238, 248, 255, 240), alpha)
    } else {
        mul_alpha(accent, alpha)
    };
    painter.circle_filled(center, radius, bg);
    painter.circle_stroke(
        center,
        radius,
        Stroke::new(1.2, mul_alpha(lerp_color(accent, Color32::WHITE, 0.35), alpha)),
    );
    let icon_rect = Rect::from_center_size(center, vec2(radius * 1.55, radius * 1.55));
    paint_sims_icon(painter, atlas, key, icon_rect, alpha);
}

// ── Miniature Isometric Wall-Mode Diagrams (Exact Mockup Style!) ─────────────

fn paint_wall_mode_diagram(
    painter: &Painter,
    rect: Rect,
    mode: SimsWallMode,
    active: bool,
    alpha: f32,
) {
    let c = rect.center();
    let w = rect.width() * 0.40;
    let h = rect.height() * 0.36;
    let stroke_col = mul_alpha(if active { SIMS_TEXT } else { Color32::from_rgb(76, 98, 126) }, alpha);
    let stroke = Stroke::new(1.3, stroke_col);
    let roof_col = mul_alpha(if active { SIMS_SKY_ACCENT } else { SIMS_SKY_LIGHT }, alpha);
    let wall_light = mul_alpha(Color32::from_rgb(236, 246, 255), alpha);
    let wall_shade = mul_alpha(Color32::from_rgb(194, 218, 242), alpha);
    let floor_col = mul_alpha(Color32::from_rgb(210, 229, 247), alpha);

    match mode {
        SimsWallMode::WallsUp => {
            // Cute isometric miniature house with pitched blue roof & door
            let apex = pos2(c.x, c.y - h * 1.05);
            let eave_l = pos2(c.x - w, c.y - h * 0.15);
            let eave_m = pos2(c.x, c.y + h * 0.18);
            let eave_r = pos2(c.x + w, c.y - h * 0.15);
            let base_l = pos2(c.x - w * 0.88, c.y + h * 0.72);
            let base_m = pos2(c.x, c.y + h * 1.02);
            let base_r = pos2(c.x + w * 0.88, c.y + h * 0.72);

            // Left & right walls
            painter.add(Shape::convex_polygon(
                vec![eave_l, eave_m, base_m, base_l],
                wall_light,
                stroke,
            ));
            painter.add(Shape::convex_polygon(
                vec![eave_m, eave_r, base_r, base_m],
                wall_shade,
                stroke,
            ));
            // Little doorway on left wall
            let door = Rect::from_min_max(
                pos2(c.x - w * 0.56, c.y + h * 0.35),
                pos2(c.x - w * 0.24, c.y + h * 0.82),
            );
            painter.rect_filled(door, CornerRadius::same(1), roof_col);
            // Pitched roof slopes
            painter.add(Shape::convex_polygon(
                vec![apex, eave_m, eave_l],
                lerp_color(roof_col, Color32::WHITE, 0.22),
                stroke,
            ));
            painter.add(Shape::convex_polygon(
                vec![apex, eave_r, eave_m],
                roof_col,
                stroke,
            ));
        }
        SimsWallMode::Cutaway => {
            // Classic Sims cutaway: two full back walls + low front walls showing open room
            let top_b = pos2(c.x, c.y - h * 0.92);
            let top_l = pos2(c.x - w, c.y - h * 0.35);
            let top_r = pos2(c.x + w, c.y - h * 0.35);
            let mid_b = pos2(c.x, c.y + h * 0.08);
            let mid_l = pos2(c.x - w, c.y + h * 0.55);
            let mid_r = pos2(c.x + w, c.y + h * 0.55);
            let bot_f = pos2(c.x, c.y + h * 1.02);
            let stub_f = pos2(c.x, c.y + h * 0.68);
            let stub_l = pos2(c.x - w, c.y + h * 0.24);
            let stub_r = pos2(c.x + w, c.y + h * 0.24);

            // Floor diamond
            painter.add(Shape::convex_polygon(
                vec![mid_b, mid_r, bot_f, mid_l],
                floor_col,
                Stroke::NONE,
            ));
            // Tall back-left & back-right walls
            painter.add(Shape::convex_polygon(
                vec![top_b, mid_b, mid_l, top_l],
                wall_light,
                stroke,
            ));
            painter.add(Shape::convex_polygon(
                vec![top_b, top_r, mid_r, mid_b],
                wall_shade,
                stroke,
            ));
            // Front low cutaway walls
            painter.add(Shape::convex_polygon(
                vec![stub_l, stub_f, bot_f, mid_l],
                mul_alpha(Color32::from_rgb(162, 204, 240), alpha),
                stroke,
            ));
            painter.add(Shape::convex_polygon(
                vec![stub_f, stub_r, mid_r, bot_f],
                roof_col,
                stroke,
            ));
        }
        SimsWallMode::WallsDown => {
            // Flat open isometric floorplan tray with sleek 1-block baseboards
            let back = pos2(c.x, c.y - h * 0.38);
            let left = pos2(c.x - w, c.y + h * 0.14);
            let right = pos2(c.x + w, c.y + h * 0.14);
            let front = pos2(c.x, c.y + h * 0.68);
            let lip = h * 0.26;

            painter.add(Shape::convex_polygon(
                vec![back, right, front, left],
                floor_col,
                stroke,
            ));
            // Low front-left & front-right baseboard lip
            painter.add(Shape::convex_polygon(
                vec![left, front, pos2(front.x, front.y + lip), pos2(left.x, left.y + lip)],
                wall_light,
                stroke,
            ));
            painter.add(Shape::convex_polygon(
                vec![front, right, pos2(right.x, right.y + lip), pos2(front.x, front.y + lip)],
                wall_shade,
                stroke,
            ));
            // Tiny interior room divider mark
            painter.line_segment(
                [pos2(c.x - w * 0.32, c.y - h * 0.04), pos2(c.x + w * 0.22, c.y + h * 0.26)],
                Stroke::new(1.2, mul_alpha(SIMS_SKY_ACCENT, alpha)),
            );
        }
    }
}

// ── Stylized Voxel Sim Head Portrait (Steve & Alex!) ─────────────────────────

fn paint_sim_voxel_portrait(
    painter: &Painter,
    rect: Rect,
    skin_name: &str,
    emotion: SimEmotion,
    mini: bool,
) {
    if !rect.is_positive() {
        return;
    }
    let is_alex = skin_name.eq_ignore_ascii_case("alex");

    // Soft studio blue backdrop (tinted slightly by emotion)
    let em_rgb = emotion.banner_rgb();
    let em_tint = Color32::from_rgb(em_rgb[0], em_rgb[1], em_rgb[2]);
    let bg_top = lerp_color(Color32::from_rgb(206, 232, 252), em_tint, 0.12);
    let bg_bot = Color32::from_rgb(236, 246, 255);
    painter.rect_filled(rect, CornerRadius::same(if mini { 6 } else { 8 }), bg_top);
    let lower_bg = Rect::from_min_max(pos2(rect.min.x, rect.center().y), rect.max);
    painter.rect_filled(lower_bg, CornerRadius::same(if mini { 4 } else { 6 }), bg_bot);

    let clip = painter.with_clip_rect(rect);
    let w = rect.width();
    let h = rect.height();
    let cx = rect.center().x;

    let (skin_col, skin_shade, hair_col, hair_hi, shirt_col, shirt_shade, eye_col) = if is_alex {
        (
            Color32::from_rgb(238, 198, 168),
            Color32::from_rgb(212, 166, 134),
            Color32::from_rgb(208, 108, 42),
            Color32::from_rgb(234, 138, 66),
            Color32::from_rgb(76, 168, 72),
            Color32::from_rgb(52, 132, 52),
            Color32::from_rgb(64, 148, 74),
        )
    } else {
        (
            Color32::from_rgb(204, 152, 114),
            Color32::from_rgb(174, 122, 86),
            Color32::from_rgb(76, 48, 28),
            Color32::from_rgb(104, 68, 42),
            Color32::from_rgb(44, 162, 174),
            Color32::from_rgb(30, 126, 140),
            Color32::from_rgb(70, 92, 168),
        )
    };

    // Shoulders & torso (Minecraft voxel style)
    let torso_w = w * 0.68;
    let torso_h = h * 0.34;
    let torso_r = Rect::from_min_size(
        pos2(cx - torso_w * 0.5, rect.max.y - torso_h + 2.0),
        vec2(torso_w, torso_h),
    );
    clip.rect_filled(torso_r, CornerRadius::same(2), shirt_col);
    // Sleeve shade strips
    clip.rect_filled(
        Rect::from_min_size(torso_r.min, vec2(torso_w * 0.16, torso_h)),
        CornerRadius::ZERO,
        shirt_shade,
    );
    clip.rect_filled(
        Rect::from_min_size(pos2(torso_r.max.x - torso_w * 0.16, torso_r.min.y), vec2(torso_w * 0.16, torso_h)),
        CornerRadius::ZERO,
        shirt_shade,
    );
    // Collar V-neck
    clip.rect_filled(
        Rect::from_center_size(pos2(cx, torso_r.min.y + torso_h * 0.14), vec2(torso_w * 0.26, torso_h * 0.24)),
        CornerRadius::ZERO,
        skin_shade,
    );

    // Blocky Minecraft Head
    let head_sz = (w * 0.54).min(h * 0.56);
    let head_r = Rect::from_center_size(
        pos2(cx, rect.min.y + h * 0.45),
        vec2(head_sz, head_sz),
    );
    // Subtle soft head shadow
    clip.rect_filled(
        head_r.translate(vec2(2.0, 2.5)),
        CornerRadius::same(2),
        Color32::from_rgba_unmultiplied(36, 56, 86, 36),
    );
    clip.rect_filled(head_r, CornerRadius::same(1), skin_col);
    // Right cheek subtle voxel shading
    clip.rect_filled(
        Rect::from_min_max(pos2(head_r.max.x - head_sz * 0.12, head_r.min.y), head_r.max),
        CornerRadius::ZERO,
        skin_shade,
    );

    // Hair crown + side bangs
    let px = head_sz / 8.0;
    clip.rect_filled(
        Rect::from_min_size(head_r.min, vec2(head_sz, px * 2.2)),
        CornerRadius::ZERO,
        hair_col,
    );
    clip.rect_filled(
        Rect::from_min_size(head_r.min, vec2(head_sz * 0.65, px * 1.1)),
        CornerRadius::ZERO,
        hair_hi,
    );
    // Side hair locks
    clip.rect_filled(
        Rect::from_min_size(pos2(head_r.min.x, head_r.min.y + px * 2.0), vec2(px * 1.1, px * 2.1)),
        CornerRadius::ZERO,
        hair_col,
    );
    clip.rect_filled(
        Rect::from_min_size(pos2(head_r.max.x - px * 1.1, head_r.min.y + px * 2.0), vec2(px * 1.1, px * 2.1)),
        CornerRadius::ZERO,
        hair_col,
    );
    if is_alex {
        // Alex's signature side ponytail/braid dropping over right shoulder
        clip.rect_filled(
            Rect::from_min_size(pos2(head_r.min.x - px * 0.3, head_r.min.y + px * 2.4), vec2(px * 1.5, px * 5.8)),
            CornerRadius::ZERO,
            hair_col,
        );
    }

    // Crisp voxel eyes
    let eye_y = head_r.min.y + px * 4.0;
    let eye_h = if emotion == SimEmotion::Sleepy { px * 0.55 } else { px * 1.05 };
    let l_eye = Rect::from_min_size(pos2(head_r.min.x + px * 1.1, eye_y), vec2(px * 2.0, eye_h));
    let r_eye = Rect::from_min_size(pos2(head_r.max.x - px * 3.1, eye_y), vec2(px * 2.0, eye_h));
    clip.rect_filled(l_eye, CornerRadius::ZERO, Color32::WHITE);
    clip.rect_filled(r_eye, CornerRadius::ZERO, Color32::WHITE);
    clip.rect_filled(
        Rect::from_min_size(pos2(l_eye.min.x + px * 0.9, eye_y), vec2(px * 1.1, eye_h)),
        CornerRadius::ZERO,
        eye_col,
    );
    clip.rect_filled(
        Rect::from_min_size(pos2(r_eye.min.x, eye_y), vec2(px * 1.1, eye_h)),
        CornerRadius::ZERO,
        eye_col,
    );

    // Nose pixel
    clip.rect_filled(
        Rect::from_min_size(pos2(head_r.min.x + px * 3.1, head_r.min.y + px * 5.0), vec2(px * 1.8, px * 0.9)),
        CornerRadius::ZERO,
        skin_shade,
    );

    // Mouth / smile (varies subtly with SimEmotion!)
    let mouth_y = head_r.min.y + px * 6.2;
    let mouth_col = match emotion {
        SimEmotion::Happy | SimEmotion::Playful | SimEmotion::Energized | SimEmotion::Inspired => {
            Color32::WHITE
        }
        SimEmotion::Uncomfortable | SimEmotion::Sleepy => Color32::from_rgb(138, 86, 64),
        SimEmotion::Fine => Color32::from_rgb(156, 102, 76),
    };
    let mouth_h = if matches!(emotion, SimEmotion::Happy | SimEmotion::Playful) {
        px * 1.05
    } else {
        px * 0.72
    };
    clip.rect_filled(
        Rect::from_min_size(pos2(head_r.min.x + px * 2.4, mouth_y), vec2(px * 3.2, mouth_h)),
        CornerRadius::same(1),
        mouth_col,
    );
}

// ── Vector Glyph Helpers (Clock, Play/Pause, Arrows, Target) ─────────────────

fn paint_clock_glyph(painter: &Painter, center: Pos2, radius: f32, color: Color32) {
    let stroke = Stroke::new(1.6, color);
    painter.circle_stroke(center, radius, stroke);
    painter.line_segment([center, pos2(center.x, center.y - radius * 0.62)], stroke);
    painter.line_segment([center, pos2(center.x + radius * 0.48, center.y + radius * 0.20)], stroke);
    painter.circle_filled(center, 1.3, color);
}

fn paint_speed_glyph(painter: &Painter, rect: Rect, speed: SimsTimeSpeed, color: Color32) {
    let c = rect.center();
    let h = rect.height() * 0.56;
    match speed {
        SimsTimeSpeed::Paused => {
            let bw = (rect.width() * 0.18).max(2.6);
            let gap = bw * 0.85;
            painter.rect_filled(
                Rect::from_center_size(pos2(c.x - gap, c.y), vec2(bw, h)),
                CornerRadius::same(1),
                color,
            );
            painter.rect_filled(
                Rect::from_center_size(pos2(c.x + gap, c.y), vec2(bw, h)),
                CornerRadius::same(1),
                color,
            );
        }
        SimsTimeSpeed::Normal1x => {
            let tw = h * 0.82;
            painter.add(Shape::convex_polygon(
                vec![
                    pos2(c.x - tw * 0.42, c.y - h * 0.5),
                    pos2(c.x + tw * 0.58, c.y),
                    pos2(c.x - tw * 0.42, c.y + h * 0.5),
                ],
                color,
                Stroke::NONE,
            ));
        }
        SimsTimeSpeed::Fast2x => {
            let tw = h * 0.65;
            for dx in [-tw * 0.46, tw * 0.36] {
                painter.add(Shape::convex_polygon(
                    vec![
                        pos2(c.x + dx - tw * 0.36, c.y - h * 0.46),
                        pos2(c.x + dx + tw * 0.46, c.y),
                        pos2(c.x + dx - tw * 0.36, c.y + h * 0.46),
                    ],
                    color,
                    Stroke::NONE,
                ));
            }
        }
        SimsTimeSpeed::Ultra3x => {
            let tw = h * 0.52;
            for dx in [-tw * 0.86, 0.0, tw * 0.86] {
                painter.add(Shape::convex_polygon(
                    vec![
                        pos2(c.x + dx - tw * 0.34, c.y - h * 0.42),
                        pos2(c.x + dx + tw * 0.42, c.y),
                        pos2(c.x + dx - tw * 0.34, c.y + h * 0.42),
                    ],
                    color,
                    Stroke::NONE,
                ));
            }
        }
    }
}

fn paint_chevron(painter: &Painter, center: Pos2, size: f32, up: bool, color: Color32) {
    let dir = if up { -1.0 } else { 1.0 };
    let pts = vec![
        pos2(center.x - size, center.y - dir * size * 0.42),
        pos2(center.x, center.y + dir * size * 0.48),
        pos2(center.x + size, center.y - dir * size * 0.42),
    ];
    painter.add(Shape::line(pts, Stroke::new(2.0, color)));
}

// ── Shared Layout Structs (Deterministic & Zero-Overlap!) ────────────────────

struct TitleCardLayout {
    card: Rect,
    play_btn: Rect,
}

fn compute_title_layout(rect: Rect) -> TitleCardLayout {
    let s = ui_scale(rect);
    let card_w = (684.0 * s).min((rect.width() - 32.0).max(280.0));
    let card_h = (194.0 * s).min((rect.height() * 0.40).max(156.0));
    let card = Rect::from_center_size(
        pos2(rect.center().x, rect.max.y - card_h * 0.5 - 20.0 * s),
        vec2(card_w, card_h),
    );
    let btn_w = (242.0 * s).min(card_w - 40.0 * s);
    let btn_h = (42.0 * s).clamp(32.0, 48.0);
    let play_btn = Rect::from_center_size(
        pos2(card.center().x, card.max.y - 16.0 * s - btn_h * 0.5),
        vec2(btn_w, btn_h),
    );
    TitleCardLayout { card, play_btn }
}

struct TopRightDockLayout {
    area_rect: Rect,
    main_card: Rect,
    floor_up: Rect,
    floor_down: Rect,
    floor_roof: Rect,
    floor_2f: Rect,
    floor_1f: Rect,
    wall_tiles: [Rect; 3],
    util_bar: Rect,
    rot_ccw: Rect,
    rot_cw: Rect,
    center_sim: Rect,
    simoleons_pill: Rect,
    help_btn: Rect,
}

fn compute_top_right_layout(rect: Rect) -> TopRightDockLayout {
    let s = ui_scale(rect);
    let pad = 14.0 * s;
    let dock_w = (296.0 * s).min((rect.width() * 0.36).max(244.0));
    let dock_h = (94.0 * s).clamp(78.0, 108.0);
    let main_card = Rect::from_min_size(
        pos2(rect.max.x - pad - dock_w, rect.min.y + pad),
        vec2(dock_w, dock_h),
    );

    let inner = main_card.shrink2(vec2(8.0 * s, 7.0 * s));
    let arrow_w = 22.0 * s;
    let arrow_gap = 4.0 * s;
    let arrow_h = (inner.height() - arrow_gap) * 0.5;
    let floor_up = Rect::from_min_size(inner.min, vec2(arrow_w, arrow_h));
    let floor_down = Rect::from_min_size(
        pos2(inner.min.x, floor_up.max.y + arrow_gap),
        vec2(arrow_w, arrow_h),
    );

    let pill_x = floor_up.max.x + 5.0 * s;
    let pill_w = 50.0 * s;
    let pill_gap = 3.5 * s;
    let pill_h = (inner.height() - pill_gap * 2.0) / 3.0;
    let floor_roof = Rect::from_min_size(pos2(pill_x, inner.min.y), vec2(pill_w, pill_h));
    let floor_2f = Rect::from_min_size(
        pos2(pill_x, floor_roof.max.y + pill_gap),
        vec2(pill_w, pill_h),
    );
    let floor_1f = Rect::from_min_size(
        pos2(pill_x, floor_2f.max.y + pill_gap),
        vec2(pill_w, pill_h),
    );

    let wall_x0 = floor_roof.max.x + 10.0 * s;
    let wall_gap = 5.0 * s;
    let wall_total = (inner.max.x - wall_x0).max(120.0);
    let tile_w = (wall_total - wall_gap * 2.0) / 3.0;
    let wall_tiles = [
        Rect::from_min_size(pos2(wall_x0, inner.min.y), vec2(tile_w, inner.height())),
        Rect::from_min_size(
            pos2(wall_x0 + tile_w + wall_gap, inner.min.y),
            vec2(tile_w, inner.height()),
        ),
        Rect::from_min_size(
            pos2(wall_x0 + (tile_w + wall_gap) * 2.0, inner.min.y),
            vec2(tile_w, inner.height()),
        ),
    ];

    let util_h = (32.0 * s).clamp(26.0, 38.0);
    let util_bar = Rect::from_min_size(
        pos2(main_card.min.x, main_card.max.y + 6.0 * s),
        vec2(dock_w, util_h),
    );
    let u_in = util_bar.shrink2(vec2(6.0 * s, 4.0 * s));
    let sq = u_in.height();
    let gap = 4.0 * s;
    let rot_ccw = Rect::from_min_size(u_in.min, vec2(sq, sq));
    let rot_cw = Rect::from_min_size(pos2(rot_ccw.max.x + gap, u_in.min.y), vec2(sq, sq));
    let help_btn = Rect::from_min_size(pos2(u_in.max.x - sq, u_in.min.y), vec2(sq, sq));
    let center_w = (76.0 * s).min((u_in.width() - sq * 3.0 - gap * 4.0) * 0.48).max(52.0);
    let center_sim = Rect::from_min_size(pos2(rot_cw.max.x + gap, u_in.min.y), vec2(center_w, sq));
    let simoleons_pill = Rect::from_min_max(
        pos2(center_sim.max.x + gap, u_in.min.y),
        pos2((help_btn.min.x - gap).max(center_sim.max.x + gap + 36.0), u_in.max.y),
    );

    let area_rect = main_card.union(util_bar).expand(8.0);
    TopRightDockLayout {
        area_rect,
        main_card,
        floor_up,
        floor_down,
        floor_roof,
        floor_2f,
        floor_1f,
        wall_tiles,
        util_bar,
        rot_ccw,
        rot_cw,
        center_sim,
        simoleons_pill,
        help_btn,
    }
}

struct TimeConsoleLayout {
    bar: Rect,
    speed_btns: [Rect; 4],
}

fn compute_time_console_layout(rect: Rect) -> TimeConsoleLayout {
    let s = ui_scale(rect);
    let bar_w = (330.0 * s).min((rect.width() * 0.34).max(264.0));
    let bar_h = (46.0 * s).clamp(38.0, 54.0);
    let bar = Rect::from_center_size(
        pos2(rect.center().x, rect.max.y - 16.0 * s - bar_h * 0.5),
        vec2(bar_w, bar_h),
    );
    let btn_w = (35.0 * s).clamp(28.0, 42.0);
    let btn_h = (bar_h - 10.0 * s).max(24.0);
    let gap = 4.0 * s;
    let right_x = bar.max.x - 8.0 * s;
    let mut speed_btns = [Rect::NOTHING; 4];
    for (i, slot) in speed_btns.iter_mut().enumerate() {
        let rev = 3 - i;
        let x = right_x - (rev as f32 + 1.0) * btn_w - rev as f32 * gap;
        *slot = Rect::from_min_size(pos2(x, bar.center().y - btn_h * 0.5), vec2(btn_w, btn_h));
    }
    TimeConsoleLayout { bar, speed_btns }
}

struct NeedsPanelLayout {
    card: Rect,
    toggle_btn: Rect,
}

const PORTRAIT_BUST_POP_OUT_PX: f32 = 26.0;
const ACTION_QUEUE_BUST_HEADROOM_PX: f32 = 24.0;
const SWITCHER_BUST_POP_OUT_PX: f32 = 4.0;

struct BottomLeftSimLayout {
    portrait_rect: Rect,
    face_rect: Rect,
    name_bar_rect: Rect,
    banner_rect: Rect,
    bust_rect: Rect,
    bust_clip_rect: Rect,
    queue_start_y: f32,
    active_q_w: f32,
    active_q_h: f32,
    sub_q_w: f32,
    sub_q_h: f32,
    q_gap: f32,
    side_x: f32,
    max_side_x: f32,
    avail_side_w: f32,
    sw_w: f32,
    sw_h: f32,
    sw_gap: f32,
    sw_y: f32,
}

impl BottomLeftSimLayout {
    fn switcher_tile_rect(&self, idx: usize) -> Option<Rect> {
        let x = self.side_x + idx as f32 * (self.sw_w + self.sw_gap);
        if x + self.sw_w > self.max_side_x + 4.0 {
            return None;
        }
        Some(Rect::from_min_size(pos2(x, self.sw_y), vec2(self.sw_w, self.sw_h)))
    }

    #[cfg(test)]
    fn active_queue_rect(&self) -> Rect {
        Rect::from_min_size(
            pos2(
                self.portrait_rect.min.x,
                self.queue_start_y - self.q_gap - self.active_q_h,
            ),
            vec2(self.active_q_w, self.active_q_h),
        )
    }
}

fn compute_bottom_left_layout(rect: Rect, time_bar_min_x: f32) -> BottomLeftSimLayout {
    let s = ui_scale(rect);
    let pad = 16.0 * s;
    let portrait_w = (156.0 * s).clamp(128.0, 188.0);
    let portrait_h = (168.0 * s).clamp(138.0, 202.0);
    let portrait_rect = Rect::from_min_size(
        pos2(rect.min.x + pad, rect.max.y - pad - portrait_h),
        vec2(portrait_w, portrait_h),
    );

    let inner_p = portrait_rect.shrink(5.0 * s);
    let banner_h = (28.0 * s).clamp(24.0, 34.0);
    let name_bar_h = (19.0 * s).clamp(16.0, 23.0);
    let banner_rect = Rect::from_min_max(
        pos2(inner_p.min.x, inner_p.max.y - banner_h),
        inner_p.max,
    );
    let name_bar_rect = Rect::from_min_max(
        pos2(inner_p.min.x, banner_rect.min.y - 2.0 * s - name_bar_h),
        pos2(inner_p.max.x, banner_rect.min.y - 2.0 * s),
    );
    let face_rect = Rect::from_min_max(
        inner_p.min,
        pos2(inner_p.max.x, name_bar_rect.min.y - 2.0 * s),
    );

    // Tall 1:1 hero bust rect extending 26*s ABOVE the portrait card top border (Sims 2 silhouette!)
    // while tucking shoulders & waist cleanly behind the nameplate & Emotion Banner clip line.
    let bust_top_y = portrait_rect.min.y - PORTRAIT_BUST_POP_OUT_PX * s;
    let bust_bot_y = face_rect.max.y + 6.0 * s;
    let bust_size = (bust_bot_y - bust_top_y).max(72.0);
    let bust_cx = portrait_rect.center().x + 5.0 * s;
    let bust_rect = Rect::from_min_max(
        pos2(bust_cx - bust_size * 0.5, bust_top_y),
        pos2(bust_cx + bust_size * 0.5, bust_bot_y),
    );
    let bust_clip_rect = Rect::from_min_max(
        pos2(portrait_rect.min.x - 18.0 * s, bust_top_y - 10.0 * s),
        pos2(portrait_rect.max.x + 18.0 * s, face_rect.max.y),
    );

    // Vertical Action Queue starts 24*s above the portrait card top border so the popping-out
    // 3D bust head & raised hands never collide with the active Action Queue card!
    let active_q_w = (206.0 * s).min((rect.width() * 0.28).max(164.0));
    let active_q_h = (44.0 * s).clamp(36.0, 50.0);
    let sub_q_w = (178.0 * s).min(active_q_w);
    let sub_q_h = (30.0 * s).clamp(25.0, 35.0);
    let q_gap = 5.0 * s;
    let queue_start_y = portrait_rect.min.y - ACTION_QUEUE_BUST_HEADROOM_PX * s;

    let side_x = portrait_rect.max.x + 10.0 * s;
    let max_side_x = (time_bar_min_x - 10.0 * s).max(side_x + 80.0);
    let avail_side_w = (max_side_x - side_x).max(80.0);

    let sw_w = (62.0 * s).clamp(48.0, 74.0);
    let sw_h = (68.0 * s).clamp(54.0, 80.0);
    let sw_gap = 7.0 * s;
    let sw_y = portrait_rect.min.y;

    BottomLeftSimLayout {
        portrait_rect,
        face_rect,
        name_bar_rect,
        banner_rect,
        bust_rect,
        bust_clip_rect,
        queue_start_y,
        active_q_w,
        active_q_h,
        sub_q_w,
        sub_q_h,
        q_gap,
        side_x,
        max_side_x,
        avail_side_w,
        sw_w,
        sw_h,
        sw_gap,
        sw_y,
    }
}

/// Paints the frosted pearl-white portrait backdrop with a radiant emotion-tinted radial aura
/// (emerald for Happy, aqua for Inspired, lime for Energized, violet for Playful, and warm
/// amber/coral breathing pulse when Uncomfortable or any need is critically low).
fn paint_portrait_emotion_aura(
    painter: &Painter,
    face_rect: Rect,
    emotion: SimEmotion,
    lowest_need: f32,
    time_s: f32,
    s: f32,
) -> bool {
    if !face_rect.is_positive() {
        return false;
    }
    let em_rgb = emotion.banner_rgb();
    let base_em = Color32::from_rgb(em_rgb[0], em_rgb[1], em_rgb[2]);
    let stressed = emotion == SimEmotion::Uncomfortable || lowest_need < 25.0;
    let pulse = if stressed {
        0.5 + 0.5 * (time_s * 4.4).sin()
    } else {
        0.0
    };
    let aura_col = if stressed {
        lerp_color(
            Color32::from_rgb(238, 134, 48),
            Color32::from_rgb(242, 82, 66),
            0.25 + 0.55 * pulse,
        )
    } else {
        base_em
    };

    let face_round = CornerRadius {
        nw: (9.0 * s).round().clamp(4.0, 14.0) as u8,
        ne: (9.0 * s).round().clamp(4.0, 14.0) as u8,
        sw: 4,
        se: 4,
    };

    // Soft pearl-sky base softly tinted by the active emotion
    let bg_base = lerp_color(Color32::from_rgb(236, 246, 255), aura_col, 0.12 + 0.06 * pulse);
    painter.rect_filled(face_rect, face_round, bg_base);

    // Subtle upper pearl glass highlight band
    let upper_sheen = Rect::from_min_max(
        face_rect.min,
        pos2(face_rect.max.x, face_rect.min.y + face_rect.height() * 0.42),
    );
    painter.rect_filled(
        upper_sheen,
        CornerRadius {
            nw: face_round.nw,
            ne: face_round.ne,
            sw: 0,
            se: 0,
        },
        Color32::from_rgba_unmultiplied(255, 255, 255, 86),
    );

    // Multi-ring studio radial aura centered behind the 3D Sim chest & shoulders
    let aura_clip = painter.with_clip_rect(face_rect);
    let aura_c = pos2(face_rect.center().x + 5.0 * s, face_rect.center().y + 4.0 * s);
    let max_r = (face_rect.height() * 0.54).min(face_rect.width() * 0.44);
    let boost = 0.06 * pulse;
    aura_clip.circle_filled(aura_c, max_r, mul_alpha(aura_col, 0.13 + boost));
    aura_clip.circle_filled(aura_c, max_r * 0.78, mul_alpha(aura_col, 0.18 + boost));
    aura_clip.circle_filled(aura_c, max_r * 0.56, mul_alpha(aura_col, 0.21 + boost * 0.5));
    aura_clip.circle_filled(
        pos2(aura_c.x, aura_c.y - 3.0 * s),
        max_r * 0.36,
        Color32::from_rgba_unmultiplied(255, 255, 255, 78),
    );

    // Delicate bottom emotion anchor glow strip right above the nameplate
    let bottom_glow = Rect::from_min_max(
        pos2(face_rect.min.x, (face_rect.max.y - 22.0 * s).max(face_rect.min.y)),
        face_rect.max,
    );
    painter.rect_filled(
        bottom_glow,
        CornerRadius {
            nw: 0,
            ne: 0,
            sw: face_round.sw,
            se: face_round.se,
        },
        mul_alpha(aura_col, 0.12 + 0.06 * pulse),
    );

    // Crisp inner glass frame
    painter.rect_stroke(
        face_rect,
        face_round,
        Stroke::new(
            1.0,
            if stressed {
                lerp_color(SIMS_BORDER_SOFT, aura_col, 0.45 + 0.30 * pulse)
            } else {
                lerp_color(SIMS_BORDER_SOFT, aura_col, 0.25)
            },
        ),
        StrokeKind::Inside,
    );

    stressed
}

/// Paints a sleek frosted *The Sims 2*-inspired vertical mood thermometer & bottom mood gem bulb
/// tucked cleanly along the bottom-left edge of the portrait window.
/// Returns `(right_clearance_x, needs_repaint)`.
fn paint_sims2_mood_thermometer(
    painter: &Painter,
    face_rect: Rect,
    avg_need: f32,
    lowest_need: f32,
    time_s: f32,
    s: f32,
) -> (f32, bool) {
    let thermo_x = face_rect.min.x + 10.5 * s;
    let bulb_r = (5.2 * s).clamp(4.0, 6.6);
    let bulb_c = pos2(thermo_x, face_rect.max.y - 10.5 * s);
    let stem_w = (5.2 * s).clamp(4.2, 6.6);
    let stem_top = (face_rect.min.y + 12.0 * s).min(bulb_c.y - 22.0 * s);
    let stem_rect = Rect::from_min_max(
        pos2(thermo_x - stem_w * 0.5, stem_top),
        pos2(thermo_x + stem_w * 0.5, bulb_c.y),
    );

    let effective_score = if lowest_need < 18.0 {
        avg_need.min(lowest_need + 6.0)
    } else {
        avg_need
    };
    let (mood_col, pulsing) = need_bar_color(effective_score, time_s);
    let fill_frac = (avg_need / 100.0).clamp(0.06, 1.0);
    let stem_round = radius_u8(stem_w * 0.5);

    // Frosted glass thermometer stem
    painter.rect_filled(
        stem_rect.expand(0.8),
        stem_round,
        Color32::from_rgba_unmultiplied(248, 252, 255, 224),
    );
    painter.rect_filled(stem_rect, stem_round, mul_alpha(SIMS_TRACK_BG, 0.92));

    // Mercury mood column rising from bottom bulb
    let fill_h = (stem_rect.height() * fill_frac).clamp(4.0, stem_rect.height());
    let fill_rect = Rect::from_min_max(
        pos2(stem_rect.min.x + 0.8, stem_rect.max.y - fill_h),
        pos2(stem_rect.max.x - 0.8, stem_rect.max.y),
    );
    painter.rect_filled(fill_rect, stem_round, mood_col);
    // Specular vertical glass glint inside stem
    let glint = Rect::from_min_max(
        pos2(stem_rect.min.x + 1.0, stem_rect.min.y + 2.0),
        pos2(stem_rect.min.x + (stem_w * 0.34).max(1.2), stem_rect.max.y - 2.0),
    );
    painter.rect_filled(glint, CornerRadius::same(1), Color32::from_rgba_unmultiplied(255, 255, 255, 110));

    // Subtle glass graduation ticks at 25% / 50% / 75%
    for frac in [0.25_f32, 0.50, 0.75] {
        let ty = stem_rect.max.y - stem_rect.height() * frac;
        painter.line_segment(
            [pos2(stem_rect.min.x + 0.5, ty), pos2(stem_rect.center().x, ty)],
            Stroke::new(0.9, Color32::from_rgba_unmultiplied(255, 255, 255, 160)),
        );
    }
    painter.rect_stroke(
        stem_rect,
        stem_round,
        Stroke::new(1.0, SIMS_BORDER),
        StrokeKind::Inside,
    );

    // Glowing Mood Gem Bulb at bottom
    painter.circle_filled(bulb_c, bulb_r + 2.2 * s, mul_alpha(mood_col, if pulsing { 0.42 } else { 0.24 }));
    painter.circle_filled(bulb_c, bulb_r, mood_col);
    painter.circle_stroke(
        bulb_c,
        bulb_r,
        Stroke::new(1.2, Color32::from_rgba_unmultiplied(250, 253, 255, 240)),
    );
    painter.circle_filled(
        pos2(bulb_c.x - bulb_r * 0.28, bulb_c.y - bulb_r * 0.28),
        (bulb_r * 0.30).max(1.2),
        Color32::from_rgba_unmultiplied(255, 255, 255, 215),
    );

    (thermo_x + bulb_r + 4.5 * s, pulsing)
}

/// Paints the sleek frosted live activity pill (e.g. `"Reading Book"`, `"Sipping Espresso"`)
/// tucked neatly just above the bottom edge of `face_rect` when the Sim is busy.
fn paint_portrait_activity_pill(
    painter: &Painter,
    face_rect: Rect,
    left_clearance_x: f32,
    label: &str,
    accent: Color32,
    s: f32,
) {
    let avail_left = left_clearance_x.max(face_rect.min.x + 4.0 * s);
    let avail_right = face_rect.max.x - 4.0 * s;
    let max_w = (avail_right - avail_left).max(48.0);
    let mut font_sz = (9.4 * s).clamp(7.8, 11.2);
    let mut font = FontId::proportional(font_sz);
    let mut text_w = painter
        .layout_no_wrap(label.to_string(), font.clone(), SIMS_TEXT)
        .size()
        .x;
    if text_w + 18.0 * s > max_w {
        font_sz = (font_sz * ((max_w - 18.0 * s).max(24.0) / text_w.max(1.0))).clamp(7.2, font_sz);
        font = FontId::proportional(font_sz);
        text_w = painter
            .layout_no_wrap(label.to_string(), font.clone(), SIMS_TEXT)
            .size()
            .x;
    }
    let pill_w = (text_w + 18.0 * s).clamp(52.0 * s, max_w);
    let pill_h = (17.5 * s).clamp(14.5, 21.0);
    let pill_cx = (avail_left + avail_right) * 0.5;
    let pill_rect = Rect::from_center_size(
        pos2(pill_cx, face_rect.max.y - 3.0 * s - pill_h * 0.5),
        vec2(pill_w, pill_h),
    );
    let round = radius_u8(pill_h * 0.5);

    painter.rect_filled(
        pill_rect.translate(vec2(0.0, 1.2)),
        round,
        Color32::from_rgba_unmultiplied(18, 34, 58, 40),
    );
    painter.rect_filled(
        pill_rect,
        round,
        Color32::from_rgba_unmultiplied(248, 252, 255, 236),
    );
    painter.rect_stroke(
        pill_rect,
        round,
        Stroke::new(1.1, lerp_color(SIMS_BORDER, accent, 0.55)),
        StrokeKind::Inside,
    );

    let dot_c = pos2(pill_rect.min.x + 7.5 * s, pill_rect.center().y);
    painter.circle_filled(dot_c, 2.8 * s, accent);
    let text_clip = painter.with_clip_rect(pill_rect.shrink2(vec2(3.0, 0.0)));
    text_clip.text(
        pos2(dot_c.x + 5.5 * s, pill_rect.center().y),
        Align2::LEFT_CENTER,
        label,
        font,
        SIMS_TEXT,
    );
}

fn compute_needs_layout(rect: Rect, open: bool) -> NeedsPanelLayout {
    let s = ui_scale(rect);
    let pad = 16.0 * s;
    if open {
        let card_w = (312.0 * s).min((rect.width() * 0.30).max(248.0));
        let card_h = (154.0 * s).clamp(132.0, 178.0);
        let card = Rect::from_min_size(
            pos2(rect.max.x - pad - card_w, rect.max.y - pad - card_h),
            vec2(card_w, card_h),
        );
        let btn_sz = 22.0 * s;
        let toggle_btn = Rect::from_min_size(
            pos2(card.max.x - 10.0 * s - btn_sz, card.min.y + 7.0 * s),
            vec2(btn_sz, btn_sz),
        );
        NeedsPanelLayout { card, toggle_btn }
    } else {
        let card_w = (138.0 * s).clamp(112.0, 162.0);
        let card_h = (40.0 * s).clamp(34.0, 46.0);
        let card = Rect::from_min_size(
            pos2(rect.max.x - pad - card_w, rect.max.y - pad - card_h),
            vec2(card_w, card_h),
        );
        let btn_sz = 24.0 * s;
        let toggle_btn = Rect::from_min_size(
            pos2(card.max.x - 8.0 * s - btn_sz, card.center().y - btn_sz * 0.5),
            vec2(btn_sz, btn_sz),
        );
        NeedsPanelLayout { card, toggle_btn }
    }
}

struct PieMenuLayout {
    anchor: Pos2,
    hub_radius: f32,
    petal_rects: Vec<Rect>,
}

fn compute_pie_menu_layout(
    rect: Rect,
    pie: &SimsPieMenu,
    painter: Option<&Painter>,
) -> PieMenuLayout {
    let s = ui_scale(rect);
    let margin = (110.0 * s).min(rect.width() * 0.35).min(rect.height() * 0.35);
    let safe_min = pos2(
        (rect.min.x + margin).min(rect.center().x),
        (rect.min.y + margin).min(rect.center().y),
    );
    let safe_max = pos2(
        (rect.max.x - margin).max(rect.center().x),
        (rect.max.y - margin).max(rect.center().y),
    );
    let anchor = pos2(
        pie.screen_anchor.x.clamp(safe_min.x, safe_max.x),
        pie.screen_anchor.y.clamp(safe_min.y, safe_max.y),
    );

    let hub_radius = (39.0 * s).clamp(30.0, 48.0);
    let n = pie.options.len();
    let orbit_r = if n <= 3 { 104.0 * s } else { 112.0 * s };
    let pill_h = (34.0 * s).clamp(28.0, 40.0);
    let font = FontId::proportional((12.5 * s).clamp(10.5, 15.0));

    let mut petal_rects = Vec::with_capacity(n);
    for (i, opt) in pie.options.iter().enumerate() {
        // Symmetric radial distribution that ALWAYS keeps 12 o'clock clear for the center hub title pill
        let angle = match n {
            0 | 1 => std::f32::consts::FRAC_PI_2,
            2 => {
                if i == 0 {
                    165.0_f32.to_radians()
                } else {
                    15.0_f32.to_radians()
                }
            }
            3 => match i {
                0 => -162.0_f32.to_radians(),
                1 => -18.0_f32.to_radians(),
                _ => 90.0_f32.to_radians(),
            },
            _ => {
                -std::f32::consts::FRAC_PI_2
                    + ((i as f32 + 0.5) / n as f32) * std::f32::consts::TAU
            }
        };

        let text_w = if let Some(p) = painter {
            p.layout_no_wrap(opt.label.clone(), font.clone(), SIMS_TEXT)
                .size()
                .x
        } else {
            opt.label.len() as f32 * 7.2 * s
        };
        let pill_w = (text_w + 48.0 * s).clamp(116.0 * s, 214.0 * s);
        let dir = vec2(angle.cos(), angle.sin());
        // Horizontal spread slightly wider so left/right pills clear the circular hub cleanly
        let radial_offset = vec2(dir.x * (orbit_r + pill_w * 0.20), dir.y * orbit_r);
        let raw_center = anchor + radial_offset;
        let clamp_min_x = rect.min.x + 8.0 + pill_w * 0.5;
        let clamp_max_x = (rect.max.x - 8.0 - pill_w * 0.5).max(clamp_min_x);
        let clamp_min_y = rect.min.y + 8.0 + pill_h * 0.5;
        let clamp_max_y = (rect.max.y - 8.0 - pill_h * 0.5).max(clamp_min_y);
        let center = pos2(
            raw_center.x.clamp(clamp_min_x, clamp_max_x),
            raw_center.y.clamp(clamp_min_y, clamp_max_y),
        );
        petal_rects.push(Rect::from_center_size(center, vec2(pill_w, pill_h)));
    }

    PieMenuLayout {
        anchor,
        hub_radius,
        petal_rects,
    }
}

// ═════════════════════════════════════════════════════════════════════════════
// 1. TITLE OVERLAY (NON-BLOCKING BOTTOM-CENTER FROSTED WELCOME CARD)
// ═════════════════════════════════════════════════════════════════════════════

pub fn draw_sims_title_overlay(
    ui: &mut Ui,
    rect: Rect,
    eng: &SimsEngine,
    atlas: &SimsTextureAtlas,
) -> SimsUiAction {
    let mut action = SimsUiAction::None;
    let s = ui_scale(rect);
    let dt = ui.input(|i| i.stable_dt.max(1.0 / 120.0)).min(0.05);
    let layout = compute_title_layout(rect);
    let area_rect = layout.card.expand(12.0);

    egui::Area::new(ui.scope_id().with("sims_title_welcome_card"))
        .order(Order::Foreground)
        .fixed_pos(area_rect.min)
        .movable(false)
        .constrain(false)
        .show(ui.ctx(), |ui| {
            ui.set_clip_rect(area_rect);
            let _ = ui.allocate_space(area_rect.size());
            let painter = ui.painter_at(area_rect);

            let card = layout.card;
            paint_frosted_panel(
                &painter,
                card,
                radius_u8(14.0 * s),
                SIMS_PANEL_BG_UNMULT,
                SIMS_BORDER,
                1.6,
                1.0,
            );

            // Crisp Sims emerald-to-sky top highlight accent bar
            let accent_bar = Rect::from_min_size(
                pos2(card.min.x + 18.0 * s, card.min.y + 1.5),
                vec2(card.width() - 36.0 * s, 3.0 * s),
            );
            painter.rect_filled(accent_bar, CornerRadius::same(2), SIMS_EMERALD);

            // Header row: Floating Emerald Plumbob + Title + Subtitle
            let bob = (eng.elapsed_real_s * 2.8).sin() * 2.5 * s;
            let plumbob_sz = 38.0 * s;
            let plumbob_rect = Rect::from_center_size(
                pos2(card.min.x + 36.0 * s, card.min.y + 38.0 * s + bob),
                vec2(plumbob_sz, plumbob_sz),
            );
            paint_sims_icon(&painter, atlas, "sims:icon_sims_plumbob", plumbob_rect, 1.0);

            let title_x = plumbob_rect.max.x + 12.0 * s;
            painter.text(
                pos2(title_x, card.min.y + 28.0 * s),
                Align2::LEFT_CENTER,
                "BLOCKSIMS — SUBURBAN LIFE",
                FontId::proportional((21.5 * s).clamp(15.0, 26.0)),
                SIMS_TEXT,
            );
            painter.text(
                pos2(title_x, card.min.y + 50.0 * s),
                Align2::LEFT_CENTER,
                "2-Story Suburban Home · Free Isometric Camera · Cutaway Walls · Needs & Pie Menu",
                FontId::proportional((11.2 * s).clamp(9.0, 13.5)),
                SIMS_TEXT_MUTED,
            );

            // Household funds pill at top-right of card
            let fund_str = format_simoleons(eng.simoleons);
            let fund_r = Rect::from_min_size(
                pos2(card.max.x - 94.0 * s, card.min.y + 18.0 * s),
                vec2(78.0 * s, 24.0 * s),
            );
            painter.rect_filled(
                fund_r,
                radius_u8(12.0 * s),
                Color32::from_rgba_unmultiplied(226, 248, 232, 236),
            );
            painter.rect_stroke(
                fund_r,
                radius_u8(12.0 * s),
                Stroke::new(1.1, SIMS_EMERALD),
                StrokeKind::Inside,
            );
            painter.text(
                fund_r.center(),
                Align2::CENTER_CENTER,
                fund_str,
                FontId::proportional((11.5 * s).clamp(9.5, 13.5)),
                SIMS_EMERALD_DARK,
            );

            // Crisp quick-controls strip
            let ctrl_rect = Rect::from_min_max(
                pos2(card.min.x + 16.0 * s, card.min.y + 72.0 * s),
                pos2(card.max.x - 16.0 * s, card.min.y + 102.0 * s),
            );
            painter.rect_filled(
                ctrl_rect,
                radius_u8(9.0 * s),
                Color32::from_rgba_unmultiplied(226, 240, 252, 220),
            );
            painter.rect_stroke(
                ctrl_rect,
                radius_u8(9.0 * s),
                Stroke::new(1.0, SIMS_BORDER_SOFT),
                StrokeKind::Inside,
            );
            painter.text(
                ctrl_rect.center(),
                Align2::CENTER_CENTER,
                "WASD Pan · RMB Rotate · Scroll Zoom · Click Floor/Furniture for Pie Menu · PgUp/PgDn Floor · Home/End Walls",
                FontId::proportional((10.2 * s).clamp(8.5, 12.2)),
                SIMS_TEXT,
            );

            // Bright Emerald Sims-style PLAY HOUSEHOLD pill button with UiReactiveAnimator!
            let resp = ui.interact(
                layout.play_btn,
                ui.scope_id().with("sims_play_household_btn"),
                Sense::click(),
            );
            let mut bank = SimsOverlayAnimBank::take(ui.ctx());
            let cfg = sims_cta_reaction();
            let tr = bank.animator.step_widget(
                "sims_title_play",
                dt,
                resp.hovered(),
                resp.is_pointer_button_down_on(),
                false,
                false,
                false,
                &cfg,
            );
            let animating = widget_is_busy(&bank, "sims_title_play", tr);
            SimsOverlayAnimBank::store(ui.ctx(), bank);

            let anim_btn = tr.apply_to_rect(layout.play_btn);
            let btn_round = radius_u8(anim_btn.height() * 0.5);
            let btn_fill = if resp.hovered() {
                SIMS_EMERALD_BRIGHT
            } else {
                SIMS_EMERALD
            };
            // Soft emerald drop shadow
            painter.rect_filled(
                anim_btn.translate(vec2(0.0, 3.0)),
                btn_round,
                Color32::from_rgba_unmultiplied(20, 124, 54, 72),
            );
            painter.rect_filled(anim_btn, btn_round, btn_fill);
            // Glossy top bevel highlight
            let gloss = Rect::from_min_max(
                pos2(anim_btn.min.x + 6.0, anim_btn.min.y + 2.0),
                pos2(anim_btn.max.x - 6.0, anim_btn.center().y),
            );
            painter.rect_filled(
                gloss,
                btn_round,
                Color32::from_rgba_unmultiplied(255, 255, 255, 48),
            );
            painter.rect_stroke(
                anim_btn,
                btn_round,
                Stroke::new(1.6, Color32::from_rgb(202, 252, 214)),
                StrokeKind::Inside,
            );
            paint_sheen_sweep(&painter, anim_btn, tr.sheen_t, 1.0);

            // Mini white play triangle + bold label
            let icon_r = Rect::from_center_size(
                pos2(anim_btn.min.x + 30.0 * s, anim_btn.center().y),
                vec2(16.0 * s, 16.0 * s),
            );
            paint_speed_glyph(&painter, icon_r, SimsTimeSpeed::Normal1x, Color32::WHITE);
            painter.text(
                pos2(anim_btn.center().x + 8.0 * s, anim_btn.center().y),
                Align2::CENTER_CENTER,
                "PLAY HOUSEHOLD",
                FontId::proportional((14.5 * s).clamp(11.5, 17.5)),
                Color32::WHITE,
            );

            if resp.clicked() {
                action = SimsUiAction::StartDemo;
            }
            if animating || eng.elapsed_real_s >= 0.0 {
                ui.ctx().request_repaint();
            }
        });

    action
}

// ═════════════════════════════════════════════════════════════════════════════
// 2. MAIN SIMS 4 FROSTED HUD OVERLAY (NON-BLOCKING CORNERS)
// ═════════════════════════════════════════════════════════════════════════════

pub fn draw_sims_hud_overlay(
    ui: &mut Ui,
    rect: Rect,
    eng: &SimsEngine,
    atlas: &SimsTextureAtlas,
) -> SimsUiAction {
    let mut action = SimsUiAction::None;
    let s = ui_scale(rect);
    let dt = ui.input(|i| i.stable_dt.max(1.0 / 120.0)).min(0.05);
    let mut needs_repaint = false;

    let mut bank = SimsOverlayAnimBank::take(ui.ctx());
    let btn_cfg = sims_button_reaction();

    // ── A. Top-Right Control Dock (Floor Level + Wall Cutaway + Camera & §) ──
    {
        let tr_lay = compute_top_right_layout(rect);
        egui::Area::new(ui.scope_id().with("sims_hud_top_right_dock"))
            .order(Order::Middle)
            .fixed_pos(tr_lay.area_rect.min)
            .movable(false)
            .constrain(false)
            .show(ui.ctx(), |ui| {
                ui.set_clip_rect(tr_lay.area_rect);
                let _ = ui.allocate_space(tr_lay.area_rect.size());
                let painter = ui.painter_at(tr_lay.area_rect);

                paint_frosted_panel(
                    &painter,
                    tr_lay.main_card,
                    radius_u8(14.0 * s),
                    SIMS_PANEL_BG_UNMULT,
                    SIMS_BORDER,
                    1.4,
                    1.0,
                );

                // Floor Up / Down arrow buttons
                let floor_arrows = [
                    ("sims_floor_up", tr_lay.floor_up, true, SimsUiAction::FloorUp),
                    ("sims_floor_dn", tr_lay.floor_down, false, SimsUiAction::FloorDown),
                ];
                for (key, r, is_up, act) in floor_arrows {
                    let resp = ui.interact(r, ui.scope_id().with(key), Sense::click());
                    let tr = bank.animator.step_widget(
                        key,
                        dt,
                        resp.hovered(),
                        resp.is_pointer_button_down_on(),
                        false,
                        false,
                        false,
                        &btn_cfg,
                    );
                    if widget_is_busy(&bank, key, tr) {
                        needs_repaint = true;
                    }
                    let ar = tr.apply_to_rect(r);
                    let fill = if resp.hovered() {
                        SIMS_TILE_ACTIVE
                    } else {
                        SIMS_TILE_IDLE
                    };
                    painter.rect_filled(ar, radius_u8(6.0 * s), fill);
                    painter.rect_stroke(
                        ar,
                        radius_u8(6.0 * s),
                        Stroke::new(1.0, if resp.hovered() { SIMS_SKY_ACCENT } else { SIMS_BORDER_SOFT }),
                        StrokeKind::Inside,
                    );
                    paint_sheen_sweep(&painter, ar, tr.sheen_t, 0.85);
                    paint_chevron(
                        &painter,
                        ar.center(),
                        4.2 * s,
                        is_up,
                        if resp.hovered() { SIMS_SKY_ACCENT } else { SIMS_TEXT },
                    );
                    if resp.clicked() {
                        action = act;
                    }
                }

                // Floor Level Pills: ROOF / 2F / 1F
                let floor_pills = [
                    ("sims_fl_roof", tr_lay.floor_roof, SimsFloorView::Roof, "ROOF"),
                    ("sims_fl_2f", tr_lay.floor_2f, SimsFloorView::Floor2, "2F"),
                    ("sims_fl_1f", tr_lay.floor_1f, SimsFloorView::Floor1, "1F"),
                ];
                for (key, r, fl, label) in floor_pills {
                    let active = eng.floor_view == fl;
                    let resp = ui.interact(r, ui.scope_id().with(key), Sense::click());
                    let tr = bank.animator.step_widget(
                        key,
                        dt,
                        resp.hovered(),
                        resp.is_pointer_button_down_on(),
                        false,
                        false,
                        false,
                        &btn_cfg,
                    );
                    if widget_is_busy(&bank, key, tr) {
                        needs_repaint = true;
                    }
                    let ar = tr.apply_to_rect(r);
                    let fill = if active {
                        SIMS_SKY_ACCENT
                    } else if resp.hovered() {
                        SIMS_TILE_ACTIVE
                    } else {
                        SIMS_TILE_IDLE
                    };
                    painter.rect_filled(ar, radius_u8(7.0 * s), fill);
                    painter.rect_stroke(
                        ar,
                        radius_u8(7.0 * s),
                        Stroke::new(
                            if active { 1.3 } else { 1.0 },
                            if active { SIMS_EMERALD_BRIGHT } else { SIMS_BORDER_SOFT },
                        ),
                        StrokeKind::Inside,
                    );
                    paint_sheen_sweep(&painter, ar, tr.sheen_t, 0.9);
                    painter.text(
                        ar.center(),
                        Align2::CENTER_CENTER,
                        label,
                        FontId::proportional((10.5 * s).clamp(8.5, 12.5)),
                        if active { Color32::WHITE } else { SIMS_TEXT },
                    );
                    if resp.clicked() {
                        action = SimsUiAction::SetFloorView(fl);
                    }
                }

                // Subtle vertical divider between Floor Column & Wall Cutaway Selector
                let div_x = tr_lay.floor_roof.max.x + 5.0 * s;
                painter.line_segment(
                    [
                        pos2(div_x, tr_lay.main_card.min.y + 10.0 * s),
                        pos2(div_x, tr_lay.main_card.max.y - 10.0 * s),
                    ],
                    Stroke::new(1.0, SIMS_BORDER_SOFT),
                );

                // 3 Iconic Wall Cutaway Mode Tiles
                for (idx, &mode) in SimsWallMode::ALL.iter().enumerate() {
                    let r = tr_lay.wall_tiles[idx];
                    let active = eng.wall_mode == mode;
                    let key = format!("sims_wall_mode_{idx}");
                    let resp = ui.interact(r, ui.scope_id().with(&key), Sense::click());
                    let tr = bank.animator.step_widget(
                        &key,
                        dt,
                        resp.hovered(),
                        resp.is_pointer_button_down_on(),
                        false,
                        false,
                        false,
                        &btn_cfg,
                    );
                    if widget_is_busy(&bank, &key, tr) {
                        needs_repaint = true;
                    }
                    let ar = tr.apply_to_rect(r);
                    let fill = if active {
                        SIMS_TILE_ACTIVE
                    } else if resp.hovered() {
                        SIMS_TILE_HOVER
                    } else {
                        SIMS_TILE_IDLE
                    };
                    let border_col = if active {
                        SIMS_EMERALD
                    } else if resp.hovered() {
                        SIMS_SKY_ACCENT
                    } else {
                        SIMS_BORDER_SOFT
                    };
                    painter.rect_filled(ar, radius_u8(10.0 * s), fill);
                    painter.rect_stroke(
                        ar,
                        radius_u8(10.0 * s),
                        Stroke::new(if active { 1.8 } else { 1.0 }, border_col),
                        StrokeKind::Inside,
                    );
                    if active {
                        let cap = Rect::from_min_size(
                            pos2(ar.min.x + 8.0 * s, ar.min.y + 1.5),
                            vec2((ar.width() - 16.0 * s).max(4.0), 2.8 * s),
                        );
                        painter.rect_filled(cap, CornerRadius::same(2), SIMS_EMERALD);
                    }
                    paint_sheen_sweep(&painter, ar, tr.sheen_t, 0.9);

                    let diagram_r = Rect::from_min_max(
                        pos2(ar.min.x + 6.0 * s, ar.min.y + 7.0 * s),
                        pos2(ar.max.x - 6.0 * s, ar.max.y - 20.0 * s),
                    );
                    paint_wall_mode_diagram(&painter, diagram_r, mode, active, 1.0);
                    painter.text(
                        pos2(ar.center().x, ar.max.y - 10.0 * s),
                        Align2::CENTER_CENTER,
                        mode.label(),
                        FontId::proportional((9.5 * s).clamp(8.0, 11.2)),
                        if active { SIMS_TEXT } else { SIMS_TEXT_MUTED },
                    );
                    if resp.clicked() {
                        action = SimsUiAction::SetWallMode(mode);
                    }
                }

                // Camera & Utility Row right below main dock
                paint_frosted_panel(
                    &painter,
                    tr_lay.util_bar,
                    radius_u8(11.0 * s),
                    SIMS_PANEL_BG_UNMULT,
                    SIMS_BORDER,
                    1.3,
                    1.0,
                );

                let cam_btns = [
                    ("sims_rot_ccw", tr_lay.rot_ccw, "⟲", SimsUiAction::RotateCameraStep(-1)),
                    ("sims_rot_cw", tr_lay.rot_cw, "⟳", SimsUiAction::RotateCameraStep(1)),
                    (
                        "sims_center_sim",
                        tr_lay.center_sim,
                        "⌖ Center",
                        SimsUiAction::CenterCameraOnSim(eng.selected_sim_idx),
                    ),
                ];
                for (key, r, lbl, act) in cam_btns {
                    let resp = ui.interact(r, ui.scope_id().with(key), Sense::click());
                    let tr = bank.animator.step_widget(
                        key,
                        dt,
                        resp.hovered(),
                        resp.is_pointer_button_down_on(),
                        false,
                        false,
                        false,
                        &btn_cfg,
                    );
                    if widget_is_busy(&bank, key, tr) {
                        needs_repaint = true;
                    }
                    let ar = tr.apply_to_rect(r);
                    painter.rect_filled(
                        ar,
                        radius_u8(7.0 * s),
                        if resp.hovered() { SIMS_TILE_ACTIVE } else { SIMS_TILE_IDLE },
                    );
                    painter.rect_stroke(
                        ar,
                        radius_u8(7.0 * s),
                        Stroke::new(1.0, if resp.hovered() { SIMS_SKY_ACCENT } else { SIMS_BORDER_SOFT }),
                        StrokeKind::Inside,
                    );
                    paint_sheen_sweep(&painter, ar, tr.sheen_t, 0.85);
                    painter.text(
                        ar.center(),
                        Align2::CENTER_CENTER,
                        lbl,
                        FontId::proportional((10.5 * s).clamp(8.5, 12.5)),
                        if resp.hovered() { SIMS_SKY_ACCENT } else { SIMS_TEXT },
                    );
                    if resp.clicked() {
                        action = act;
                    }
                }

                // Green § Simoleons Pill
                painter.rect_filled(
                    tr_lay.simoleons_pill,
                    radius_u8(8.0 * s),
                    Color32::from_rgba_unmultiplied(222, 248, 230, 242),
                );
                painter.rect_stroke(
                    tr_lay.simoleons_pill,
                    radius_u8(8.0 * s),
                    Stroke::new(1.1, SIMS_EMERALD),
                    StrokeKind::Inside,
                );
                painter.text(
                    tr_lay.simoleons_pill.center(),
                    Align2::CENTER_CENTER,
                    format_simoleons(eng.simoleons),
                    FontId::proportional((11.0 * s).clamp(9.0, 13.0)),
                    SIMS_EMERALD_DARK,
                );

                // `?` Controls Help button
                let help_resp = ui.interact(
                    tr_lay.help_btn,
                    ui.scope_id().with("sims_help_btn"),
                    Sense::click(),
                );
                let help_tr = bank.animator.step_widget(
                    "sims_help_btn",
                    dt,
                    help_resp.hovered(),
                    help_resp.is_pointer_button_down_on(),
                    false,
                    false,
                    false,
                    &btn_cfg,
                );
                if widget_is_busy(&bank, "sims_help_btn", help_tr) {
                    needs_repaint = true;
                }
                let h_r = help_tr.apply_to_rect(tr_lay.help_btn);
                let help_active = eng.controls_help_open;
                painter.rect_filled(
                    h_r,
                    radius_u8(h_r.height() * 0.5),
                    if help_active {
                        SIMS_SKY_ACCENT
                    } else if help_resp.hovered() {
                        SIMS_TILE_ACTIVE
                    } else {
                        SIMS_TILE_IDLE
                    },
                );
                painter.rect_stroke(
                    h_r,
                    radius_u8(h_r.height() * 0.5),
                    Stroke::new(1.1, if help_active { SIMS_EMERALD } else { SIMS_BORDER }),
                    StrokeKind::Inside,
                );
                painter.text(
                    h_r.center(),
                    Align2::CENTER_CENTER,
                    "?",
                    FontId::proportional((12.0 * s).clamp(10.0, 14.0)),
                    if help_active { Color32::WHITE } else { SIMS_TEXT },
                );
                if help_resp.clicked() {
                    action = SimsUiAction::ToggleControlsHelp;
                }
            });
    }

    // ── B. Bottom-Center Time & Speed Console ────────────────────────────────
    let time_lay = compute_time_console_layout(rect);
    {
        let area_rect = time_lay.bar.expand(8.0);
        egui::Area::new(ui.scope_id().with("sims_hud_time_console"))
            .order(Order::Middle)
            .fixed_pos(area_rect.min)
            .movable(false)
            .constrain(false)
            .show(ui.ctx(), |ui| {
                ui.set_clip_rect(area_rect);
                let _ = ui.allocate_space(area_rect.size());
                let painter = ui.painter_at(area_rect);

                paint_frosted_panel(
                    &painter,
                    time_lay.bar,
                    radius_u8(14.0 * s),
                    SIMS_PANEL_BG_UNMULT,
                    SIMS_BORDER,
                    1.5,
                    1.0,
                );

                // Clock icon + bold MON 9:15 AM
                let clock_c = pos2(time_lay.bar.min.x + 22.0 * s, time_lay.bar.center().y);
                paint_clock_glyph(&painter, clock_c, 8.5 * s, SIMS_TEXT_MUTED);
                let clock_text = eng.format_sim_clock();
                painter.text(
                    pos2(clock_c.x + 15.0 * s, time_lay.bar.center().y),
                    Align2::LEFT_CENTER,
                    clock_text,
                    FontId::proportional((13.5 * s).clamp(11.0, 16.5)),
                    SIMS_TEXT,
                );

                // Vertical divider before speed controls
                let div_x = time_lay.speed_btns[0].min.x - 7.0 * s;
                painter.line_segment(
                    [
                        pos2(div_x, time_lay.bar.min.y + 9.0 * s),
                        pos2(div_x, time_lay.bar.max.y - 9.0 * s),
                    ],
                    Stroke::new(1.0, SIMS_BORDER_SOFT),
                );

                let speeds = [
                    (SimsTimeSpeed::Paused, ""),
                    (SimsTimeSpeed::Normal1x, "1x"),
                    (SimsTimeSpeed::Fast2x, "2x"),
                    (SimsTimeSpeed::Ultra3x, "3x"),
                ];
                for (i, (spd, sub_lbl)) in speeds.into_iter().enumerate() {
                    let r = time_lay.speed_btns[i];
                    let active = eng.speed == spd;
                    let key = format!("sims_spd_{i}");
                    let resp = ui.interact(r, ui.scope_id().with(&key), Sense::click());
                    let tr = bank.animator.step_widget(
                        &key,
                        dt,
                        resp.hovered(),
                        resp.is_pointer_button_down_on(),
                        false,
                        false,
                        false,
                        &btn_cfg,
                    );
                    if widget_is_busy(&bank, &key, tr) {
                        needs_repaint = true;
                    }
                    let ar = tr.apply_to_rect(r);
                    let fill = if active {
                        if spd == SimsTimeSpeed::Paused {
                            Color32::from_rgb(255, 240, 214)
                        } else {
                            SIMS_TILE_ACTIVE
                        }
                    } else if resp.hovered() {
                        SIMS_TILE_HOVER
                    } else {
                        SIMS_TILE_IDLE
                    };
                    let border = if active {
                        if spd == SimsTimeSpeed::Paused {
                            SIMS_WARN_AMBER
                        } else {
                            SIMS_EMERALD
                        }
                    } else if resp.hovered() {
                        SIMS_SKY_ACCENT
                    } else {
                        SIMS_BORDER_SOFT
                    };
                    painter.rect_filled(ar, radius_u8(9.0 * s), fill);
                    painter.rect_stroke(
                        ar,
                        radius_u8(9.0 * s),
                        Stroke::new(if active { 1.8 } else { 1.0 }, border),
                        StrokeKind::Inside,
                    );
                    paint_sheen_sweep(&painter, ar, tr.sheen_t, 0.9);

                    let glyph_col = if active {
                        if spd == SimsTimeSpeed::Paused {
                            SIMS_WARN_AMBER
                        } else {
                            SIMS_SKY_ACCENT
                        }
                    } else {
                        SIMS_TEXT_MUTED
                    };
                    if sub_lbl.is_empty() {
                        paint_speed_glyph(&painter, ar.shrink(7.0 * s), spd, glyph_col);
                    } else {
                        let glyph_r = Rect::from_min_max(
                            pos2(ar.min.x + 4.0 * s, ar.min.y + 3.0 * s),
                            pos2(ar.max.x - 4.0 * s, ar.center().y + 3.0 * s),
                        );
                        paint_speed_glyph(&painter, glyph_r, spd, glyph_col);
                        painter.text(
                            pos2(ar.center().x, ar.max.y - 7.5 * s),
                            Align2::CENTER_CENTER,
                            sub_lbl,
                            FontId::proportional((9.0 * s).clamp(7.5, 10.5)),
                            if active { SIMS_TEXT } else { SIMS_TEXT_MUTED },
                        );
                    }
                    if resp.clicked() {
                        action = SimsUiAction::SetSpeed(spd);
                    }
                }
            });
    }

    // ── C. Bottom-Left Sim Portrait, Emotion, Moodlets, Household Switcher & Action Queue ──
    if let Some(active_sim) = eng
        .sims
        .get(eng.selected_sim_idx)
        .or_else(|| eng.sims.first())
    {
        let bl = compute_bottom_left_layout(rect, time_lay.bar.min.x);
        let portrait_rect = bl.portrait_rect;

        // Compute queue stack height starting 24*s ABOVE the portrait card (clean headroom for 3D bust!)
        let visible_queue: Vec<&SimQueuedAction> = active_sim.queue.iter().take(6).collect();
        let mut q_top_y = bl.queue_start_y;
        let mut queue_rects: Vec<(Rect, &SimQueuedAction, bool)> = Vec::with_capacity(visible_queue.len());
        for (qi, qa) in visible_queue.iter().enumerate() {
            let is_cur = qi == 0;
            let h = if is_cur { bl.active_q_h } else { bl.sub_q_h };
            let w = if is_cur { bl.active_q_w } else { bl.sub_q_w };
            q_top_y -= bl.q_gap + h;
            let qr = Rect::from_min_size(pos2(portrait_rect.min.x, q_top_y), vec2(w, h));
            queue_rects.push((qr, qa, is_cur));
        }

        // Expand Area bounds generously around pop-out 3D bust headroom & raised hands so nothing clips!
        let cluster_bounds = Rect::from_min_max(
            pos2(
                (portrait_rect.min.x - 18.0 * s).min(bl.bust_clip_rect.min.x),
                q_top_y
                    .min(bl.bust_clip_rect.min.y)
                    .min(bl.sw_y - SWITCHER_BUST_POP_OUT_PX * s - 6.0 * s)
                    - 8.0,
            ),
            pos2(
                (bl.side_x + bl.avail_side_w)
                    .max(portrait_rect.min.x + bl.active_q_w)
                    .max(bl.bust_clip_rect.max.x)
                    + 8.0,
                portrait_rect.max.y + 8.0,
            ),
        );

        egui::Area::new(ui.scope_id().with("sims_hud_bottom_left_sim"))
            .order(Order::Middle)
            .fixed_pos(cluster_bounds.min)
            .movable(false)
            .constrain(false)
            .show(ui.ctx(), |ui| {
                ui.set_clip_rect(cluster_bounds);
                let _ = ui.allocate_space(cluster_bounds.size());
                let painter = ui.painter_at(cluster_bounds);

                // 1. Vertical Action Queue rising cleanly above the popping-out 3D bust headroom
                for (qi, (qr, qa, is_cur)) in queue_rects.iter().enumerate() {
                    let cancel_sz = (18.0 * s).clamp(15.0, 22.0);
                    let cancel_r = Rect::from_center_size(
                        pos2(qr.max.x - 13.0 * s, qr.center().y),
                        vec2(cancel_sz, cancel_sz),
                    );
                    let tile_resp = ui.interact(
                        *qr,
                        ui.scope_id().with(("sims_queue_tile", qa.id)),
                        Sense::hover(),
                    );
                    let cancel_resp = ui.interact(
                        cancel_r,
                        ui.scope_id().with(("sims_queue_cancel", qa.id)),
                        Sense::click(),
                    );

                    paint_frosted_panel(
                        &painter,
                        *qr,
                        radius_u8(10.0 * s),
                        if *is_cur { SIMS_PANEL_SOLID } else { SIMS_PANEL_BG_UNMULT },
                        if *is_cur { SIMS_EMERALD } else { SIMS_BORDER },
                        if *is_cur { 1.6 } else { 1.1 },
                        1.0,
                    );

                    // Action icon badge
                    let icon_rad = if *is_cur { 13.0 * s } else { 9.5 * s };
                    let icon_c = pos2(qr.min.x + 10.0 * s + icon_rad, qr.center().y);
                    paint_need_icon_badge(
                        &painter,
                        atlas,
                        qa.kind.icon_key(),
                        icon_c,
                        icon_rad,
                        if *is_cur { SIMS_EMERALD } else { SIMS_SKY_ACCENT },
                        1.0,
                    );

                    // Label + live green progress bar on top active tile
                    let text_x = icon_c.x + icon_rad + 8.0 * s;
                    if *is_cur {
                        painter.text(
                            pos2(text_x, qr.min.y + 13.5 * s),
                            Align2::LEFT_CENTER,
                            &qa.label,
                            FontId::proportional((11.5 * s).clamp(9.5, 13.5)),
                            SIMS_TEXT,
                        );
                        let prog_r = Rect::from_min_max(
                            pos2(text_x, qr.max.y - 14.0 * s),
                            pos2((cancel_r.min.x - 7.0 * s).max(text_x + 20.0), qr.max.y - 7.0 * s),
                        );
                        painter.rect_filled(prog_r, radius_u8(3.5 * s), SIMS_TRACK_BG);
                        let frac = if qa.arrived {
                            (qa.elapsed_s / qa.duration_s.max(0.01)).clamp(0.0, 1.0)
                        } else {
                            // Walking indicator pulse
                            needs_repaint = true;
                            0.18 + 0.12 * (eng.elapsed_real_s * 4.0).sin().abs()
                        };
                        let fill_w = (prog_r.width() * frac).max(4.0);
                        let fill_r = Rect::from_min_size(prog_r.min, vec2(fill_w, prog_r.height()));
                        painter.rect_filled(
                            fill_r,
                            radius_u8(3.5 * s),
                            if qa.arrived { SIMS_EMERALD } else { SIMS_SKY_ACCENT },
                        );
                    } else {
                        painter.text(
                            pos2(text_x, qr.center().y),
                            Align2::LEFT_CENTER,
                            &qa.label,
                            FontId::proportional((10.5 * s).clamp(8.5, 12.2)),
                            SIMS_TEXT,
                        );
                    }

                    // Clickable `×` cancel badge
                    let show_cancel_hi = cancel_resp.hovered() || tile_resp.hovered() || qi == 0;
                    let cancel_bg = if cancel_resp.hovered() {
                        SIMS_DANGER_RED
                    } else if show_cancel_hi {
                        Color32::from_rgba_unmultiplied(238, 242, 248, 224)
                    } else {
                        Color32::from_rgba_unmultiplied(238, 242, 248, 150)
                    };
                    painter.circle_filled(cancel_r.center(), cancel_sz * 0.5, cancel_bg);
                    painter.circle_stroke(
                        cancel_r.center(),
                        cancel_sz * 0.5,
                        Stroke::new(
                            1.0,
                            if cancel_resp.hovered() { SIMS_DANGER_RED } else { SIMS_BORDER },
                        ),
                    );
                    painter.text(
                        cancel_r.center(),
                        Align2::CENTER_CENTER,
                        "×",
                        FontId::proportional((12.0 * s).clamp(10.0, 14.0)),
                        if cancel_resp.hovered() { Color32::WHITE } else { SIMS_TEXT_MUTED },
                    );
                    if cancel_resp.clicked() {
                        action = SimsUiAction::CancelQueuedAction(qa.id);
                    }
                }

                // 2. Main Sim Portrait Card + Live 3D Pop-Out Bust + Sims 2 Thermometer + Emotion Banner
                let port_resp = ui.interact(
                    portrait_rect,
                    ui.scope_id().with("sims_active_portrait"),
                    Sense::click(),
                );
                let em_rgb = active_sim.emotion.banner_rgb();
                let em_col = Color32::from_rgb(em_rgb[0], em_rgb[1], em_rgb[2]);
                let avg_need = active_sim.needs.average();
                let lowest_need = active_sim.needs.lowest().1;

                paint_frosted_panel(
                    &painter,
                    portrait_rect,
                    radius_u8(14.0 * s),
                    SIMS_PANEL_SOLID,
                    if port_resp.hovered() {
                        SIMS_EMERALD
                    } else if active_sim.emotion == SimEmotion::Uncomfortable || lowest_need < 25.0
                    {
                        lerp_color(SIMS_BORDER, SIMS_WARN_AMBER, 0.55)
                    } else {
                        SIMS_BORDER
                    },
                    if port_resp.hovered() { 1.8 } else { 1.5 },
                    1.0,
                );

                // Radiant emotion-tinted radial aura backdrop inside portrait window
                if paint_portrait_emotion_aura(
                    &painter,
                    bl.face_rect,
                    active_sim.emotion,
                    lowest_need,
                    eng.elapsed_real_s,
                    s,
                ) {
                    needs_repaint = true;
                }

                // Live hardware-rendered 3D upper-body bust popping 26*s ABOVE the card frame!
                if let Some(bust_tex) = atlas.get("sims:portrait_active") {
                    let bust_painter = painter.with_clip_rect(bl.bust_clip_rect);
                    bust_painter.image(bust_tex, bl.bust_rect, UV_FULL, Color32::WHITE);
                } else {
                    // Graceful headless / non-GPU fallback
                    paint_sim_voxel_portrait(
                        &painter,
                        bl.face_rect,
                        &active_sim.skin_name,
                        active_sim.emotion,
                        false,
                    );
                }

                // Classic Sims 2-inspired vertical mood thermometer & gem bulb along left edge
                let (thermo_right_x, thermo_pulsing) = paint_sims2_mood_thermometer(
                    &painter,
                    bl.face_rect,
                    avg_need,
                    lowest_need,
                    eng.elapsed_real_s,
                    s,
                );
                if thermo_pulsing {
                    needs_repaint = true;
                }

                // Sleek frosted Live Activity Pill tucked cleanly just above the nameplate/banner when busy
                if let Some(activity_lbl) = active_sim.pose.portrait_activity_label() {
                    paint_portrait_activity_pill(
                        &painter,
                        bl.face_rect,
                        thermo_right_x,
                        activity_lbl,
                        em_col,
                        s,
                    );
                }

                // Sleek Name + Floor nameplate strip cleanly UNDER the bust (never obscures 3D face!)
                let name_round = radius_u8(6.0 * s);
                painter.rect_filled(
                    bl.name_bar_rect,
                    name_round,
                    Color32::from_rgba_unmultiplied(238, 246, 255, 240),
                );
                painter.rect_stroke(
                    bl.name_bar_rect,
                    name_round,
                    Stroke::new(1.0, SIMS_BORDER_SOFT),
                    StrokeKind::Inside,
                );
                painter.circle_filled(
                    pos2(bl.name_bar_rect.min.x + 8.5 * s, bl.name_bar_rect.center().y),
                    3.2 * s,
                    em_col,
                );
                painter.text(
                    pos2(bl.name_bar_rect.min.x + 15.5 * s, bl.name_bar_rect.center().y),
                    Align2::LEFT_CENTER,
                    &active_sim.name,
                    FontId::proportional((10.8 * s).clamp(8.8, 13.0)),
                    SIMS_TEXT,
                );
                let fl_pill = Rect::from_min_size(
                    pos2(
                        bl.name_bar_rect.max.x - 26.0 * s,
                        bl.name_bar_rect.center().y - 7.5 * s,
                    ),
                    vec2(23.5 * s, 15.0 * s),
                );
                painter.rect_filled(
                    fl_pill,
                    radius_u8(7.5 * s),
                    Color32::from_rgba_unmultiplied(56, 152, 226, 232),
                );
                painter.text(
                    fl_pill.center(),
                    Align2::CENTER_CENTER,
                    format!("{}F", active_sim.floor.max(1)),
                    FontId::proportional((9.2 * s).clamp(7.8, 10.8)),
                    Color32::WHITE,
                );

                // Vibrant Bottom Emotion Banner
                let banner_r = bl.banner_rect;
                let banner_round = CornerRadius {
                    nw: 4,
                    ne: 4,
                    sw: (10.0 * s).round().clamp(4.0, 14.0) as u8,
                    se: (10.0 * s).round().clamp(4.0, 14.0) as u8,
                };
                painter.rect_filled(banner_r, banner_round, em_col);
                let gloss_b = Rect::from_min_max(
                    banner_r.min,
                    pos2(banner_r.max.x, banner_r.center().y),
                );
                painter.rect_filled(
                    gloss_b,
                    CornerRadius { nw: 4, ne: 4, sw: 0, se: 0 },
                    Color32::from_rgba_unmultiplied(255, 255, 255, 42),
                );
                let em_label = active_sim.emotion.label();
                let em_font_sz = if em_label.len() > 10 {
                    (11.0 * s).clamp(9.0, 13.2)
                } else {
                    (12.6 * s).clamp(10.0, 15.0)
                };
                painter.text(
                    banner_r.center(),
                    Align2::CENTER_CENTER,
                    em_label,
                    FontId::proportional(em_font_sz),
                    Color32::WHITE,
                );

                if port_resp.clicked() {
                    action = SimsUiAction::CenterCameraOnSim(eng.selected_sim_idx);
                }

                // 3. Household Switcher Row beside top of Portrait Card (with Live 3D Member Busts!)
                for (i, sim) in eng.sims.iter().enumerate() {
                    let Some(tile_r) = bl.switcher_tile_rect(i) else {
                        break;
                    };
                    let selected = i == eng.selected_sim_idx;
                    let key = format!("sims_household_{i}");
                    let resp = ui.interact(tile_r, ui.scope_id().with(&key), Sense::click());
                    let tr = bank.animator.step_widget(
                        &key,
                        dt,
                        resp.hovered(),
                        resp.is_pointer_button_down_on(),
                        false,
                        false,
                        false,
                        &btn_cfg,
                    );
                    if widget_is_busy(&bank, &key, tr) {
                        needs_repaint = true;
                    }
                    let ar = tr.apply_to_rect(tile_r);
                    paint_frosted_panel(
                        &painter,
                        ar,
                        radius_u8(10.0 * s),
                        if selected { SIMS_PANEL_SOLID } else { SIMS_PANEL_BG_UNMULT },
                        if selected {
                            SIMS_EMERALD
                        } else if resp.hovered() {
                            SIMS_SKY_ACCENT
                        } else {
                            SIMS_BORDER
                        },
                        if selected { 1.8 } else { 1.1 },
                        1.0,
                    );
                    let mini_face = Rect::from_min_max(
                        pos2(ar.min.x + 4.0 * s, ar.min.y + 4.0 * s),
                        pos2(ar.max.x - 4.0 * s, ar.max.y - 18.0 * s),
                    );
                    let member_tex_key = format!("sims:portrait_sim_{i}");
                    if let Some(member_tex) = atlas.get(&member_tex_key) {
                        let sim_em_rgb = sim.emotion.banner_rgb();
                        let sim_em_col = Color32::from_rgb(sim_em_rgb[0], sim_em_rgb[1], sim_em_rgb[2]);
                        let mini_round = radius_u8(7.0 * s);
                        // Soft frosted emotion-tinted tile backdrop
                        painter.rect_filled(
                            mini_face,
                            mini_round,
                            lerp_color(Color32::from_rgb(234, 245, 255), sim_em_col, 0.14),
                        );
                        // Soft luminous emotion halo ring behind the 3D member bust
                        let halo_c = pos2(mini_face.center().x, mini_face.center().y + 1.5 * s);
                        let halo_r = mini_face.width().min(mini_face.height()) * 0.42;
                        painter.circle_filled(
                            halo_c,
                            halo_r * 1.12,
                            mul_alpha(sim_em_col, if selected { 0.24 } else { 0.16 }),
                        );
                        painter.circle_filled(
                            halo_c,
                            halo_r * 0.68,
                            Color32::from_rgba_unmultiplied(255, 255, 255, 86),
                        );
                        painter.circle_stroke(
                            halo_c,
                            halo_r,
                            Stroke::new(
                                if selected { 1.8 * s } else { 1.3 * s },
                                mul_alpha(sim_em_col, if selected { 0.82 } else { 0.52 }),
                            ),
                        );
                        // Live 3D head-and-shoulders bust overflowing top edge by 4*s for depth!
                        let mini_bust_top = ar.min.y - SWITCHER_BUST_POP_OUT_PX * s;
                        let mini_bust_bot = mini_face.max.y + 2.0 * s;
                        let mini_bust_sz = (mini_bust_bot - mini_bust_top).max(24.0);
                        let mini_bust_rect = Rect::from_min_max(
                            pos2(ar.center().x - mini_bust_sz * 0.5, mini_bust_top),
                            pos2(ar.center().x + mini_bust_sz * 0.5, mini_bust_bot),
                        );
                        let mini_clip = Rect::from_min_max(
                            pos2(ar.min.x - 4.0 * s, mini_bust_top - 4.0 * s),
                            pos2(ar.max.x + 4.0 * s, mini_face.max.y),
                        );
                        let mini_painter = painter.with_clip_rect(mini_clip);
                        mini_painter.image(member_tex, mini_bust_rect, UV_FULL, Color32::WHITE);
                    } else {
                        paint_sim_voxel_portrait(
                            &painter,
                            mini_face,
                            &sim.skin_name,
                            sim.emotion,
                            true,
                        );
                    }

                    painter.text(
                        pos2(ar.center().x, ar.max.y - 9.5 * s),
                        Align2::CENTER_CENTER,
                        &sim.name,
                        FontId::proportional((10.0 * s).clamp(8.5, 11.8)),
                        if selected { SIMS_EMERALD_DARK } else { SIMS_TEXT },
                    );
                    if selected {
                        // Iconic Emerald Plumbob badge crowning the active household Sim
                        let pb = Rect::from_center_size(
                            pos2(ar.max.x - 6.5 * s, ar.min.y + 5.5 * s),
                            vec2(16.0 * s, 16.0 * s),
                        );
                        paint_sims_icon(&painter, atlas, "sims:icon_sims_plumbob", pb, 1.0);
                    }
                    paint_sheen_sweep(&painter, ar, tr.sheen_t, 0.85);
                    if resp.double_clicked() {
                        action = SimsUiAction::CenterCameraOnSim(i);
                    } else if resp.clicked() {
                        action = SimsUiAction::SelectSim(i);
                    }
                }

                // 4. Active Sim Moodlet Chips below Household Switcher Row
                let mut chip_x = bl.side_x;
                let mut chip_y = bl.sw_y + bl.sw_h + 8.0 * s;
                let chip_h = (25.0 * s).clamp(21.0, 29.0);
                let chip_font = FontId::proportional((10.2 * s).clamp(8.5, 12.0));
                for moodlet in active_sim.moodlets.iter().take(4) {
                    let chip_text = format!("{} +{}", moodlet.title, moodlet.strength);
                    let text_w = painter
                        .layout_no_wrap(chip_text.clone(), chip_font.clone(), SIMS_TEXT)
                        .size()
                        .x;
                    let chip_w = (text_w + 24.0 * s).min(bl.avail_side_w);
                    if chip_x + chip_w > bl.max_side_x && chip_x > bl.side_x + 1.0 {
                        chip_x = bl.side_x;
                        chip_y += chip_h + 5.0 * s;
                    }
                    if chip_y + chip_h > portrait_rect.max.y + 4.0 {
                        break;
                    }
                    let cr = Rect::from_min_size(pos2(chip_x, chip_y), vec2(chip_w, chip_h));
                    let m_rgb = moodlet.emotion.banner_rgb();
                    let m_col = Color32::from_rgb(m_rgb[0], m_rgb[1], m_rgb[2]);
                    paint_frosted_panel(
                        &painter,
                        cr,
                        radius_u8(9.0 * s),
                        SIMS_PANEL_BG_UNMULT,
                        lerp_color(SIMS_BORDER, m_col, 0.45),
                        1.2,
                        1.0,
                    );
                    painter.circle_filled(
                        pos2(cr.min.x + 10.0 * s, cr.center().y),
                        4.2 * s,
                        m_col,
                    );
                    painter.text(
                        pos2(cr.min.x + 19.0 * s, cr.center().y),
                        Align2::LEFT_CENTER,
                        chip_text,
                        chip_font.clone(),
                        SIMS_TEXT,
                    );
                    chip_x += chip_w + 6.0 * s;
                }
            });
    }

    // ── D. Bottom-Right Needs Panel (6 Classic Sims Bars + Collapse Toggle) ──
    {
        let needs_lay = compute_needs_layout(rect, eng.needs_panel_open);
        let area_rect = needs_lay.card.expand(8.0);
        egui::Area::new(ui.scope_id().with("sims_hud_needs_panel"))
            .order(Order::Middle)
            .fixed_pos(area_rect.min)
            .movable(false)
            .constrain(false)
            .show(ui.ctx(), |ui| {
                ui.set_clip_rect(area_rect);
                let _ = ui.allocate_space(area_rect.size());
                let painter = ui.painter_at(area_rect);

                paint_frosted_panel(
                    &painter,
                    needs_lay.card,
                    radius_u8(14.0 * s),
                    SIMS_PANEL_BG_UNMULT,
                    SIMS_BORDER,
                    1.5,
                    1.0,
                );

                let active_sim = eng
                    .sims
                    .get(eng.selected_sim_idx)
                    .or_else(|| eng.sims.first());

                // Collapse / Expand Toggle Button
                let tog_resp = ui.interact(
                    needs_lay.toggle_btn,
                    ui.scope_id().with("sims_needs_toggle"),
                    Sense::click(),
                );
                painter.rect_filled(
                    needs_lay.toggle_btn,
                    radius_u8(6.0 * s),
                    if tog_resp.hovered() { SIMS_TILE_ACTIVE } else { SIMS_TILE_IDLE },
                );
                painter.rect_stroke(
                    needs_lay.toggle_btn,
                    radius_u8(6.0 * s),
                    Stroke::new(1.0, if tog_resp.hovered() { SIMS_SKY_ACCENT } else { SIMS_BORDER }),
                    StrokeKind::Inside,
                );
                paint_chevron(
                    &painter,
                    needs_lay.toggle_btn.center(),
                    4.0 * s,
                    !eng.needs_panel_open,
                    SIMS_TEXT,
                );
                if tog_resp.clicked() {
                    action = SimsUiAction::ToggleNeedsPanel;
                }

                if eng.needs_panel_open {
                    // Header: NEEDS + subtle Sim name
                    painter.text(
                        pos2(needs_lay.card.min.x + 12.0 * s, needs_lay.card.min.y + 17.5 * s),
                        Align2::LEFT_CENTER,
                        "NEEDS",
                        FontId::proportional((13.0 * s).clamp(10.5, 15.5)),
                        SIMS_TEXT,
                    );
                    if let Some(sim) = active_sim {
                        painter.text(
                            pos2(needs_lay.card.min.x + 66.0 * s, needs_lay.card.min.y + 17.5 * s),
                            Align2::LEFT_CENTER,
                            format!("· {}", sim.name),
                            FontId::proportional((10.5 * s).clamp(8.5, 12.5)),
                            SIMS_TEXT_MUTED,
                        );
                    }
                    let div_y = needs_lay.card.min.y + 32.0 * s;
                    painter.line_segment(
                        [
                            pos2(needs_lay.card.min.x + 10.0 * s, div_y),
                            pos2(needs_lay.card.max.x - 10.0 * s, div_y),
                        ],
                        Stroke::new(1.0, SIMS_BORDER_SOFT),
                    );

                    // 2 columns × 3 rows matching mockup:
                    // Row 0: Bladder | Fun
                    // Row 1: Hunger  | Social
                    // Row 2: Energy  | Hygiene
                    const NEEDS_GRID: [(SimNeedKind, usize, usize); 6] = [
                        (SimNeedKind::Bladder, 0, 0),
                        (SimNeedKind::Fun, 1, 0),
                        (SimNeedKind::Hunger, 0, 1),
                        (SimNeedKind::Social, 1, 1),
                        (SimNeedKind::Energy, 0, 2),
                        (SimNeedKind::Hygiene, 1, 2),
                    ];
                    let grid_r = Rect::from_min_max(
                        pos2(needs_lay.card.min.x + 12.0 * s, div_y + 7.0 * s),
                        pos2(needs_lay.card.max.x - 12.0 * s, needs_lay.card.max.y - 9.0 * s),
                    );
                    let col_gap = 14.0 * s;
                    let row_gap = 5.0 * s;
                    let col_w = (grid_r.width() - col_gap) * 0.5;
                    let row_h = (grid_r.height() - row_gap * 2.0) / 3.0;

                    for (kind, col, row) in NEEDS_GRID {
                        let val = active_sim.map_or(75.0, |sim| sim.needs.get(kind));
                        let cell = Rect::from_min_size(
                            pos2(
                                grid_r.min.x + col as f32 * (col_w + col_gap),
                                grid_r.min.y + row as f32 * (row_h + row_gap),
                            ),
                            vec2(col_w, row_h),
                        );
                        let (bar_col, pulsing) = need_bar_color(val, eng.elapsed_real_s);
                        if pulsing {
                            needs_repaint = true;
                        }

                        // Label top-left
                        painter.text(
                            pos2(cell.min.x, cell.min.y + 6.5 * s),
                            Align2::LEFT_CENTER,
                            kind.label(),
                            FontId::proportional((11.0 * s).clamp(9.0, 13.0)),
                            if pulsing { SIMS_DANGER_RED } else { SIMS_TEXT },
                        );

                        // Icon badge + rounded progress bar on bottom half of cell
                        let icon_r = (9.0 * s).clamp(7.5, 11.0);
                        let icon_c = pos2(cell.min.x + icon_r, cell.max.y - icon_r);
                        paint_need_icon_badge(
                            &painter,
                            atlas,
                            kind.icon_key(),
                            icon_c,
                            icon_r,
                            bar_col,
                            1.0,
                        );

                        let bar_h = (10.5 * s).clamp(8.0, 13.0);
                        let bar_rect = Rect::from_min_max(
                            pos2(icon_c.x + icon_r + 6.0 * s, icon_c.y - bar_h * 0.5),
                            pos2(cell.max.x, icon_c.y + bar_h * 0.5),
                        );
                        let bar_round = radius_u8(bar_h * 0.5);
                        painter.rect_filled(bar_rect, bar_round, SIMS_TRACK_BG);
                        let frac = (val / 100.0).clamp(0.0, 1.0);
                        let fill_w = (bar_rect.width() * frac).max(if frac > 0.01 { bar_h * 0.8 } else { 0.0 });
                        if fill_w > 0.5 {
                            let fill_rect = Rect::from_min_size(
                                bar_rect.min,
                                vec2(fill_w.min(bar_rect.width()), bar_rect.height()),
                            );
                            if pulsing {
                                painter.rect_filled(
                                    fill_rect.expand(1.5),
                                    bar_round,
                                    Color32::from_rgba_unmultiplied(238, 48, 56, 72),
                                );
                            }
                            painter.rect_filled(fill_rect, bar_round, bar_col);
                            // Soft glossy top sheen on the need bar
                            let sheen_r = Rect::from_min_size(
                                pos2(fill_rect.min.x + 2.0, fill_rect.min.y + 1.0),
                                vec2((fill_rect.width() - 4.0).max(1.0), bar_h * 0.36),
                            );
                            painter.rect_filled(
                                sheen_r,
                                bar_round,
                                Color32::from_rgba_unmultiplied(255, 255, 255, 76),
                            );
                        }
                    }
                } else {
                    // Collapsed compact NEEDS pill
                    let lowest_val = active_sim.map_or(75.0, |sim| sim.needs.lowest().1);
                    let (dot_col, pulsing) = need_bar_color(lowest_val, eng.elapsed_real_s);
                    if pulsing {
                        needs_repaint = true;
                    }
                    painter.circle_filled(
                        pos2(needs_lay.card.min.x + 18.0 * s, needs_lay.card.center().y),
                        5.5 * s,
                        dot_col,
                    );
                    painter.text(
                        pos2(needs_lay.card.min.x + 31.0 * s, needs_lay.card.center().y),
                        Align2::LEFT_CENTER,
                        "NEEDS",
                        FontId::proportional((12.5 * s).clamp(10.0, 14.5)),
                        SIMS_TEXT,
                    );
                }
            });
    }

    // ── E. Top-Center Toast Banner (Non-Blocking) ────────────────────────────
    if let Some((msg, remaining)) = &eng.toast_banner
        && *remaining > 0.01
    {
        let alpha = (*remaining / 0.45).clamp(0.0, 1.0);
        if *remaining < 0.50 {
            needs_repaint = true;
        }
        let painter = ui.painter_at(rect);
        let font = FontId::proportional((12.5 * s).clamp(10.0, 15.0));
        let tw = painter.layout_no_wrap(msg.clone(), font.clone(), SIMS_TEXT).size().x;
        let toast_w = (tw + 54.0 * s).clamp(160.0 * s, rect.width() * 0.56);
        let toast_h = (34.0 * s).clamp(28.0, 40.0);
        let toast_r = Rect::from_center_size(
            pos2(rect.center().x, rect.min.y + 18.0 * s + toast_h * 0.5),
            vec2(toast_w, toast_h),
        );
        paint_frosted_panel(
            &painter,
            toast_r,
            radius_u8(toast_h * 0.5),
            SIMS_PANEL_SOLID,
            SIMS_EMERALD,
            1.4,
            alpha,
        );
        let icon_r = Rect::from_center_size(
            pos2(toast_r.min.x + 19.0 * s, toast_r.center().y),
            vec2(18.0 * s, 18.0 * s),
        );
        paint_sims_icon(&painter, atlas, "sims:icon_sims_plumbob", icon_r, alpha);
        painter.text(
            pos2(toast_r.min.x + 34.0 * s, toast_r.center().y),
            Align2::LEFT_CENTER,
            msg,
            font,
            mul_alpha(SIMS_TEXT, alpha),
        );
    }

    // ── F. Optional Controls Help Modal Card ─────────────────────────────────
    if eng.controls_help_open {
        let help_w = (448.0 * s).min(rect.width() - 32.0);
        let help_h = (272.0 * s).min(rect.height() - 60.0);
        let help_rect = Rect::from_center_size(rect.center(), vec2(help_w, help_h));
        let area_r = help_rect.expand(10.0);
        egui::Area::new(ui.scope_id().with("sims_controls_help_modal"))
            .order(Order::Foreground)
            .fixed_pos(area_r.min)
            .movable(false)
            .constrain(false)
            .show(ui.ctx(), |ui| {
                ui.set_clip_rect(area_r);
                let _ = ui.allocate_space(area_r.size());
                let painter = ui.painter_at(area_r);

                paint_frosted_panel(
                    &painter,
                    help_rect,
                    radius_u8(14.0 * s),
                    SIMS_PANEL_SOLID,
                    SIMS_SKY_ACCENT,
                    1.8,
                    1.0,
                );

                painter.text(
                    pos2(help_rect.min.x + 18.0 * s, help_rect.min.y + 22.0 * s),
                    Align2::LEFT_CENTER,
                    "BLOCKSIMS CONTROLS",
                    FontId::proportional((15.0 * s).clamp(12.0, 18.0)),
                    SIMS_TEXT,
                );

                let close_r = Rect::from_center_size(
                    pos2(help_rect.max.x - 22.0 * s, help_rect.min.y + 22.0 * s),
                    vec2(24.0 * s, 24.0 * s),
                );
                let close_resp = ui.interact(
                    close_r,
                    ui.scope_id().with("sims_help_close"),
                    Sense::click(),
                );
                painter.circle_filled(
                    close_r.center(),
                    12.0 * s,
                    if close_resp.hovered() { SIMS_DANGER_RED } else { SIMS_TILE_IDLE },
                );
                painter.text(
                    close_r.center(),
                    Align2::CENTER_CENTER,
                    "×",
                    FontId::proportional((14.0 * s).clamp(11.0, 16.0)),
                    if close_resp.hovered() { Color32::WHITE } else { SIMS_TEXT },
                );
                if close_resp.clicked() {
                    action = SimsUiAction::ToggleControlsHelp;
                }

                let rows: &[(&str, &str)] = &[
                    ("WASD / Arrows / MMB", "Free Pan Isometric Camera"),
                    ("RMB Drag / Q & E", "Orbit Camera 360° & Tilt"),
                    ("Scroll Wheel", "Smooth Zoom In / Out"),
                    ("Left-Click World", "Open Contextual Pie Menu"),
                    ("PageUp / PageDown", "Switch Floor (1F / 2F / Roof)"),
                    ("Home / End", "Walls Up / Cutaway / Walls Down"),
                    ("Space / Portrait", "Glide Camera to Active Sim"),
                    ("Tab", "Switch Household Sim (Steve / Alex)"),
                    ("0 / 1 / 2 / 3", "Pause / 1× / 2× / 3× Speed"),
                ];
                let mut y = help_rect.min.y + 48.0 * s;
                let row_step = ((help_rect.height() - 100.0 * s) / rows.len() as f32).clamp(16.0, 22.0);
                for (k, desc) in rows {
                    painter.text(
                        pos2(help_rect.min.x + 20.0 * s, y),
                        Align2::LEFT_CENTER,
                        *k,
                        FontId::monospace((10.5 * s).clamp(8.5, 12.5)),
                        SIMS_SKY_ACCENT,
                    );
                    painter.text(
                        pos2(help_rect.min.x + 178.0 * s, y),
                        Align2::LEFT_CENTER,
                        *desc,
                        FontId::proportional((11.0 * s).clamp(9.0, 13.0)),
                        SIMS_TEXT,
                    );
                    y += row_step;
                }

                let ok_r = Rect::from_center_size(
                    pos2(help_rect.center().x, help_rect.max.y - 24.0 * s),
                    vec2(126.0 * s, 30.0 * s),
                );
                let ok_resp = ui.interact(ok_r, ui.scope_id().with("sims_help_ok"), Sense::click());
                painter.rect_filled(
                    ok_r,
                    radius_u8(15.0 * s),
                    if ok_resp.hovered() { SIMS_EMERALD_BRIGHT } else { SIMS_EMERALD },
                );
                painter.text(
                    ok_r.center(),
                    Align2::CENTER_CENTER,
                    "GOT IT",
                    FontId::proportional((12.0 * s).clamp(10.0, 14.0)),
                    Color32::WHITE,
                );
                if ok_resp.clicked() {
                    action = SimsUiAction::ToggleControlsHelp;
                }
            });
    }

    SimsOverlayAnimBank::store(ui.ctx(), bank);
    if needs_repaint {
        ui.ctx().request_repaint();
    }

    action
}

// ═════════════════════════════════════════════════════════════════════════════
// 3. REACTIVE RADIAL PIE MENU OVERLAY (`UiReactiveAnimator` + EaseOutBack)
// ═════════════════════════════════════════════════════════════════════════════

pub fn draw_sims_pie_menu_overlay(
    ui: &mut Ui,
    rect: Rect,
    eng: &SimsEngine,
    atlas: &SimsTextureAtlas,
) -> SimsUiAction {
    let Some(pie) = &eng.pie_menu else {
        return SimsUiAction::None;
    };

    let mut action = SimsUiAction::None;
    let s = ui_scale(rect);
    let dt = ui.input(|i| i.stable_dt.max(1.0 / 120.0)).min(0.05);

    egui::Area::new(ui.scope_id().with("sims_radial_pie_menu"))
        .order(Order::Foreground)
        .fixed_pos(rect.min)
        .movable(false)
        .constrain(false)
        .show(ui.ctx(), |ui| {
            ui.set_clip_rect(rect);
            let _ = ui.allocate_space(rect.size());
            let painter = ui.painter_at(rect);

            let layout = compute_pie_menu_layout(rect, pie, Some(&painter));

            // Manage fresh spring-pop animation reset whenever Pie Menu opens on a new target
            let mut bank = SimsOverlayAnimBank::take(ui.ctx());
            let sig: PieMenuSignature = (
                pie.title.clone(),
                pie.target_object_id,
                pie.target_sim_idx,
                pie.options.len(),
                pie.screen_anchor.x.round() as i32,
                pie.screen_anchor.y.round() as i32,
            );
            let sig_changed = bank.last_pie_sig.as_ref() != Some(&sig);
            let fresh_open = pie.open_anim_t < 0.04 && bank.last_pie_open_t >= 0.04;
            if sig_changed || fresh_open {
                let first_mount = bank.last_pie_sig.is_none();
                bank.animator.reset_prefix("sims_pie_");
                // Snapshot / headless test parity: if open_anim_t is already settled on first mount,
                // start settled so screenshots & direct click tests hit final petal positions!
                if first_mount && pie.open_anim_t >= 0.35 {
                    let hub_st = bank.animator.states.entry("sims_pie_hub".to_string()).or_default();
                    hub_st.age_s = pie.open_anim_t;
                    hub_st.phase = UiAnimPhase::Idle;
                    for i in 0..pie.options.len() {
                        let st = bank
                            .animator
                            .states
                            .entry(format!("sims_pie_petal_{i}"))
                            .or_default();
                        st.age_s = pie.open_anim_t + 0.25;
                        st.phase = UiAnimPhase::Idle;
                    }
                }
                bank.last_pie_sig = Some(sig);
            }
            bank.last_pie_open_t = pie.open_anim_t;

            // Register backdrop click FIRST so petal buttons registered AFTER take hit-test priority!
            let backdrop_resp = ui.interact(
                rect,
                ui.scope_id().with("sims_pie_backdrop"),
                Sense::click(),
            );

            // Register stable hit-test rects for all radial petals
            let mut petal_resps: Vec<egui::Response> = Vec::with_capacity(pie.options.len());
            let mut clicked_petal: Option<usize> = None;
            for (i, &petal_rect) in layout.petal_rects.iter().enumerate() {
                let resp = ui.interact(
                    petal_rect,
                    ui.scope_id().with(("sims_pie_petal", i)),
                    Sense::click(),
                );
                if resp.clicked() {
                    clicked_petal = Some(i);
                }
                petal_resps.push(resp);
            }

            let any_hovered = petal_resps.iter().any(egui::Response::hovered);
            let mut animating = false;

            // Step center hub spring animation
            let hub_cfg = UiReactionConfig {
                enter_preset: UiMotionPreset::FadePop,
                enter_easing: UiEasing::EaseOutBack,
                enter_duration_s: 0.22,
                ..UiReactionConfig::default()
            };
            let hub_tr = bank.animator.step_widget(
                "sims_pie_hub",
                dt,
                false,
                false,
                false,
                false,
                false,
                &hub_cfg,
            );
            if widget_is_busy(&bank, "sims_pie_hub", hub_tr) {
                animating = true;
            }
            let hub_age_t = bank
                .animator
                .states
                .get("sims_pie_hub")
                .map_or(1.0, |st| (st.age_s / 0.22).clamp(0.0, 1.0));
            let pop_e = UiEasing::EaseOutBack.eval(hub_age_t).clamp(0.0, 1.15);

            // Step all petals via UiReactiveAnimator & compute animated rects
            let mut draw_petals: Vec<(usize, Rect, UiTransform2D, bool)> =
                Vec::with_capacity(pie.options.len());
            for (i, (&base_rect, resp)) in layout.petal_rects.iter().zip(&petal_resps).enumerate() {
                let key = format!("sims_pie_petal_{i}");
                let cfg = sims_pie_petal_reaction(i);
                let hovered = resp.hovered();
                let pressed = resp.is_pointer_button_down_on();
                let mut tr = bank.animator.step_widget(
                    &key,
                    dt,
                    hovered,
                    pressed,
                    false,
                    false,
                    any_hovered,
                    &cfg,
                );
                if widget_is_busy(&bank, &key, tr) {
                    animating = true;
                }
                tr.offset *= s;

                // Spring out smoothly from center hub along the radial spoke!
                let radial_vec = base_rect.center() - layout.anchor;
                let slide_frac = (0.28 + 0.72 * pop_e).clamp(0.28, 1.08);
                let popped_center = layout.anchor + radial_vec * slide_frac;
                let popped_base = Rect::from_center_size(popped_center, base_rect.size());
                let anim_rect = tr.apply_to_rect(popped_base);
                draw_petals.push((i, anim_rect, tr, hovered));
            }

            // 1. Subtle white/sky-blue radial spoke lines connecting Center Hub -> each Petal
            for (_, anim_rect, tr, hovered) in &draw_petals {
                if tr.alpha <= 0.04 {
                    continue;
                }
                let spoke_col = if *hovered {
                    mul_alpha(SIMS_EMERALD, tr.alpha * 0.92)
                } else {
                    mul_alpha(Color32::from_rgba_unmultiplied(244, 250, 255, 224), tr.alpha)
                };
                // Soft shadow spoke
                painter.line_segment(
                    [
                        layout.anchor + vec2(0.0, 1.5),
                        anim_rect.center() + vec2(0.0, 1.5),
                    ],
                    Stroke::new(3.0 * s, mul_alpha(Color32::from_rgba_unmultiplied(28, 48, 76, 48), tr.alpha)),
                );
                painter.line_segment(
                    [layout.anchor, anim_rect.center()],
                    Stroke::new(if *hovered { 2.4 * s } else { 2.0 * s }, spoke_col),
                );
            }

            // 2. Frosted Circular Center Hub (icon + title + room subtitle)
            let hub_r = (layout.hub_radius * (0.55 + 0.45 * pop_e)).max(12.0);
            let hub_alpha = hub_tr.alpha.clamp(0.0, 1.0);
            // Soft hub drop shadow
            painter.circle_filled(
                layout.anchor + vec2(0.0, 3.5 * s),
                hub_r + 2.0 * s,
                Color32::from_rgba_unmultiplied(18, 34, 58, (48.0 * hub_alpha) as u8),
            );
            // Frosted outer glass ring
            painter.circle_filled(
                layout.anchor,
                hub_r,
                mul_alpha(Color32::from_rgba_unmultiplied(244, 250, 255, 226), hub_alpha),
            );
            // Subtle inner pearl highlight
            painter.circle_filled(
                layout.anchor - vec2(0.0, hub_r * 0.14),
                hub_r * 0.80,
                mul_alpha(Color32::from_rgba_unmultiplied(255, 255, 255, 110), hub_alpha),
            );
            painter.circle_stroke(
                layout.anchor,
                hub_r,
                Stroke::new(2.0 * s, mul_alpha(Color32::WHITE, hub_alpha)),
            );
            painter.circle_stroke(
                layout.anchor,
                hub_r + 1.0,
                Stroke::new(1.2, mul_alpha(SIMS_BORDER, hub_alpha)),
            );

            // Center hub icon
            let hub_icon_r = Rect::from_center_size(
                layout.anchor - vec2(0.0, 3.0 * s),
                vec2(hub_r * 0.96, hub_r * 0.96),
            );
            paint_sims_icon(&painter, atlas, &pie.center_icon_key, hub_icon_r, hub_alpha);

            // Object title & room subtitle pill neatly tucked just above the circular hub
            let title_font = FontId::proportional((11.5 * s).clamp(9.5, 13.5));
            let sub_font = FontId::proportional((9.5 * s).clamp(8.0, 11.2));
            let title_w = painter
                .layout_no_wrap(pie.title.clone(), title_font.clone(), SIMS_TEXT)
                .size()
                .x;
            let sub_w = if pie.subtitle.is_empty() {
                0.0
            } else {
                painter
                    .layout_no_wrap(pie.subtitle.clone(), sub_font.clone(), SIMS_TEXT_MUTED)
                    .size()
                    .x
            };
            let cap_w = (title_w.max(sub_w) + 22.0 * s).clamp(88.0 * s, 196.0 * s);
            let cap_h = if pie.subtitle.is_empty() { 22.0 * s } else { 32.0 * s };
            let cap_rect = Rect::from_center_size(
                pos2(layout.anchor.x, layout.anchor.y - hub_r - cap_h * 0.5 - 6.0 * s),
                vec2(cap_w, cap_h),
            );
            paint_frosted_panel(
                &painter,
                cap_rect,
                radius_u8(10.0 * s),
                SIMS_PANEL_SOLID,
                SIMS_BORDER,
                1.2,
                hub_alpha,
            );
            if pie.subtitle.is_empty() {
                painter.text(
                    cap_rect.center(),
                    Align2::CENTER_CENTER,
                    &pie.title,
                    title_font,
                    mul_alpha(SIMS_TEXT, hub_alpha),
                );
            } else {
                painter.text(
                    pos2(cap_rect.center().x, cap_rect.min.y + 10.5 * s),
                    Align2::CENTER_CENTER,
                    &pie.title,
                    title_font,
                    mul_alpha(SIMS_TEXT, hub_alpha),
                );
                painter.text(
                    pos2(cap_rect.center().x, cap_rect.max.y - 9.0 * s),
                    Align2::CENTER_CENTER,
                    &pie.subtitle,
                    sub_font,
                    mul_alpha(SIMS_TEXT_MUTED, hub_alpha),
                );
            }

            // 3. Draw Radial Option Pills (hovered pill painted last so it floats cleanly on top!)
            draw_petals.sort_by_key(|(i, _, _, hov)| (usize::from(*hov), *i));
            let label_font = FontId::proportional((12.5 * s).clamp(10.5, 15.0));
            for (i, anim_rect, tr, hovered) in draw_petals {
                if tr.alpha <= 0.02 {
                    continue;
                }
                let opt = &pie.options[i];
                let pill_round = radius_u8(anim_rect.height() * 0.5);
                let fill = if hovered {
                    SIMS_TILE_ACTIVE
                } else {
                    SIMS_PANEL_BG_UNMULT
                };
                let border = if hovered {
                    SIMS_EMERALD
                } else {
                    SIMS_BORDER
                };
                paint_frosted_panel(
                    &painter,
                    anim_rect,
                    pill_round,
                    fill,
                    border,
                    if hovered { 2.0 } else { 1.3 },
                    tr.alpha,
                );
                paint_sheen_sweep(&painter, anim_rect, tr.sheen_t, tr.alpha);

                let icon_rad = (11.0 * s).clamp(9.0, 13.5);
                let icon_c = pos2(anim_rect.min.x + 8.0 * s + icon_rad, anim_rect.center().y);
                let accent = if hovered { SIMS_EMERALD } else { SIMS_SKY_ACCENT };
                paint_need_icon_badge(
                    &painter,
                    atlas,
                    &opt.icon_key,
                    icon_c,
                    icon_rad,
                    accent,
                    tr.alpha,
                );

                painter.text(
                    pos2(icon_c.x + icon_rad + 8.0 * s, anim_rect.center().y),
                    Align2::LEFT_CENTER,
                    &opt.label,
                    label_font.clone(),
                    mul_alpha(SIMS_TEXT, tr.alpha),
                );

                // Tiny emerald need-boost indicator dot on right end when action replenishes a Need
                if opt.need_hint.is_some() {
                    painter.circle_filled(
                        pos2(anim_rect.max.x - 10.0 * s, anim_rect.center().y),
                        3.2 * s,
                        mul_alpha(SIMS_EMERALD, tr.alpha),
                    );
                }
            }

            if let Some(i) = clicked_petal {
                action = SimsUiAction::PickPieOption(i);
            } else if backdrop_resp.clicked() {
                let in_hub = backdrop_resp
                    .interact_pointer_pos()
                    .is_some_and(|p| p.distance(layout.anchor) <= layout.hub_radius + 4.0);
                if !in_hub {
                    action = SimsUiAction::ClosePieMenu;
                }
            }

            SimsOverlayAnimBank::store(ui.ctx(), bank);
            if animating {
                ui.ctx().request_repaint();
            }
        });

    action
}

// ═════════════════════════════════════════════════════════════════════════════
// 4. WORLD-PROJECTED TOOLTIPS, SPEECH BUBBLES & FLOATING TEXT PARTICLES
// ═════════════════════════════════════════════════════════════════════════════

pub fn draw_sims_world_labels(ui: &mut Ui, rect: Rect, eng: &SimsEngine, vp_mat: Mat4) {
    let painter = ui.painter_at(rect);
    let s = ui_scale(rect);
    let max_floor = eng.floor_view.max_visible_floor();

    // ── A. Floating World Text Particles ("Zzz", "♥", "+Fun", "+Hygiene") ────
    for p in &eng.particles {
        let Some(text) = &p.text else {
            continue;
        };
        if p.duration <= 1e-4 || p.age < 0.0 || p.age >= p.duration {
            continue;
        }
        let Some(screen) = project_world_to_screen(vp_mat, rect, p.pos) else {
            continue;
        };
        if !rect.expand(40.0).contains(screen) {
            continue;
        }
        let t = (p.age / p.duration).clamp(0.0, 1.0);
        let fade_in = (t / 0.16).clamp(0.0, 1.0);
        let fade_out = ((1.0 - t) / 0.35).clamp(0.0, 1.0);
        let alpha = fade_in.min(fade_out);
        let rise_px = -t * 20.0 * s;
        let pos = pos2(screen.x, screen.y + rise_px);
        let font_sz = (13.0 * s * p.size.clamp(0.75, 1.8)).clamp(10.0, 24.0);
        let font = FontId::proportional(font_sz);
        let base_col = Color32::from_rgba_unmultiplied(
            p.color[0],
            p.color[1],
            p.color[2],
            (f32::from(p.color[3]) * alpha) as u8,
        );
        // Clean halo outline so bright & pastel glyphs read crisply over any wall or grass
        let halo = Color32::from_rgba_unmultiplied(24, 36, 54, (195.0 * alpha) as u8);
        for (dx, dy) in [(-1.2, 0.0), (1.2, 0.0), (0.0, -1.2), (0.0, 1.2)] {
            painter.text(pos + vec2(dx, dy), Align2::CENTER_CENTER, text, font.clone(), halo);
        }
        painter.text(pos, Align2::CENTER_CENTER, text, font, base_col);
    }

    // ── B. Active Sim Comic Speech Bubbles ───────────────────────────────────
    let bubble_font = FontId::proportional((11.5 * s).clamp(9.5, 14.0));
    for sim in &eng.sims {
        if sim.floor > max_floor {
            continue;
        }
        let Some((speech, remaining)) = &sim.speech_bubble else {
            continue;
        };
        if *remaining <= 0.01 || speech.is_empty() {
            continue;
        }
        let Some(head_pos) = project_world_to_screen(vp_mat, rect, sim.pos + Vec3::Y * 2.35) else {
            continue;
        };
        let alpha = (*remaining / 0.35).clamp(0.0, 1.0);
        let tw = painter
            .layout_no_wrap(speech.clone(), bubble_font.clone(), SIMS_TEXT)
            .size()
            .x;
        let bw = (tw + 24.0 * s).clamp(72.0 * s, 240.0 * s);
        let bh = (28.0 * s).clamp(22.0, 34.0);
        let cx = head_pos
            .x
            .clamp(rect.min.x + bw * 0.5 + 10.0, (rect.max.x - bw * 0.5 - 10.0).max(rect.min.x + bw * 0.5 + 10.0));
        let by = (head_pos.y - bh * 0.5 - 12.0 * s)
            .clamp(rect.min.y + bh * 0.5 + 10.0, rect.max.y - bh * 0.5 - 10.0);
        let br = Rect::from_center_size(pos2(cx, by), vec2(bw, bh));

        paint_frosted_panel(
            &painter,
            br,
            radius_u8(12.0 * s),
            Color32::from_rgba_unmultiplied(255, 255, 255, 246),
            SIMS_BORDER,
            1.3,
            alpha,
        );
        // Cute downward comic speech tail
        let tail = vec![
            pos2(cx - 5.5 * s, br.max.y - 1.0),
            pos2(cx + 5.5 * s, br.max.y - 1.0),
            pos2(cx, br.max.y + 7.5 * s),
        ];
        painter.add(Shape::convex_polygon(
            tail,
            mul_alpha(Color32::from_rgba_unmultiplied(255, 255, 255, 246), alpha),
            Stroke::new(1.1, mul_alpha(SIMS_BORDER, alpha)),
        ));
        painter.text(
            br.center(),
            Align2::CENTER_CENTER,
            speech,
            bubble_font.clone(),
            mul_alpha(SIMS_TEXT, alpha),
        );
    }

    // ── C. Hovered Object or Hovered Sim Frosted Tooltip Pill ────────────────
    if eng.pie_menu.is_some() {
        return;
    }
    let tooltip_info: Option<(Vec3, String, &'static str)> = if let Some(obj_id) =
        eng.hovered_object_id
    {
        eng.objects
            .iter()
            .find(|o| o.id == obj_id && o.floor <= max_floor)
            .map(|obj| {
                let top_y = obj.kind.pick_half_extents().y * 2.0 + 0.42;
                (
                    obj.pos + Vec3::Y * top_y,
                    format!("{} · {}", obj.label, obj.room),
                    "Click to interact",
                )
            })
    } else if let Some(sim_idx) = eng.hovered_sim_idx {
        eng.sims
            .get(sim_idx)
            .filter(|sim| sim.floor <= max_floor)
            .map(|sim| {
                (
                    sim.pos + Vec3::Y * 2.38,
                    format!("{} · {}", sim.name, sim.emotion.label()),
                    "Click for Social Pie Menu",
                )
            })
    } else {
        None
    };

    if let Some((world_pos, line1, line2)) = tooltip_info
        && let Some(screen) = project_world_to_screen(vp_mat, rect, world_pos)
        && rect.expand(24.0).contains(screen)
    {
        let f1 = FontId::proportional((12.0 * s).clamp(10.0, 14.5));
        let f2 = FontId::proportional((9.8 * s).clamp(8.2, 11.8));
        let w1 = painter.layout_no_wrap(line1.clone(), f1.clone(), SIMS_TEXT).size().x;
        let w2 = painter.layout_no_wrap(line2.to_string(), f2.clone(), SIMS_EMERALD_DARK).size().x;
        let pw = (w1.max(w2) + 26.0 * s).clamp(124.0 * s, 290.0 * s);
        let ph = (38.0 * s).clamp(32.0, 44.0);
        let cx = screen
            .x
            .clamp(rect.min.x + pw * 0.5 + 8.0, (rect.max.x - pw * 0.5 - 8.0).max(rect.min.x + pw * 0.5 + 8.0));
        let cy = (screen.y - ph * 0.5 - 10.0 * s)
            .clamp(rect.min.y + ph * 0.5 + 8.0, rect.max.y - ph * 0.5 - 8.0);
        let pill = Rect::from_center_size(pos2(cx, cy), vec2(pw, ph));

        paint_frosted_panel(
            &painter,
            pill,
            radius_u8(11.0 * s),
            SIMS_PANEL_SOLID,
            SIMS_SKY_ACCENT,
            1.4,
            1.0,
        );
        // Subtle pointer chevron toward hovered object
        let ptr = vec![
            pos2(cx - 5.0 * s, pill.max.y - 1.0),
            pos2(cx + 5.0 * s, pill.max.y - 1.0),
            pos2(cx, pill.max.y + 6.0 * s),
        ];
        painter.add(Shape::convex_polygon(
            ptr,
            SIMS_PANEL_SOLID,
            Stroke::new(1.1, SIMS_SKY_ACCENT),
        ));
        painter.text(
            pos2(pill.center().x, pill.min.y + 13.0 * s),
            Align2::CENTER_CENTER,
            line1,
            f1,
            SIMS_TEXT,
        );
        painter.text(
            pos2(pill.center().x, pill.max.y - 10.5 * s),
            Align2::CENTER_CENTER,
            line2,
            f2,
            SIMS_EMERALD_DARK,
        );
    }
}

// ═════════════════════════════════════════════════════════════════════════════
// HEADLESS EGUI UNIT TESTS
// ═════════════════════════════════════════════════════════════════════════════

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sims::types::{
        SimActionPhase, SimCharacter, SimMoodlet, SimNeeds, SimPoseKind, SimsActionKind,
        SimsConfig, SimsObject, SimsPieOption, SimsPropKind, SimsWorldParticle,
    };
    use glam::IVec3;
    use std::collections::BTreeMap;

    fn sample_sims_engine() -> SimsEngine {
        SimsEngine {
            origin: IVec3::new(0, 64, 0),
            config: SimsConfig::default(),
            started: true,
            next_id: 40,
            cam_focus: Vec3::new(0.0, 65.8, 0.0),
            cam_target_focus: Vec3::new(0.0, 65.8, 0.0),
            cam_yaw_deg: -135.0,
            cam_yaw_smooth: -135.0,
            cam_pitch_deg: 38.0,
            cam_pitch_smooth: 38.0,
            cam_distance: 18.0,
            cam_distance_smooth: 18.0,
            floor_view: SimsFloorView::Floor1,
            wall_mode: SimsWallMode::Cutaway,
            applied_cutaway_key: (SimsFloorView::Floor1, SimsWallMode::Cutaway, 0),
            house_blueprint: Vec::new(),
            active_visible_blocks: BTreeMap::new(),
            sim_time_minutes: 9.0 * 60.0 + 15.0,
            sim_day_index: 0,
            speed: SimsTimeSpeed::Normal1x,
            simoleons: 2_450,
            selected_sim_idx: 0,
            sims: vec![
                SimCharacter {
                    id: 1,
                    name: "Steve".to_string(),
                    skin_name: "steve".to_string(),
                    bio: "Aspiring Suburban Architect".to_string(),
                    pos: Vec3::new(2.0, 65.0, -2.0),
                    yaw_deg: 0.0,
                    floor: 1,
                    walk_cycle: 0.0,
                    pose: SimPoseKind::Idle,
                    transition_blend: 0.0,
                    transition_exiting: false,
                    social_partner_idx: None,
                    social_speaking: false,
                    privacy_mosaic: false,
                    needs: SimNeeds {
                        bladder: 82.0,
                        hunger: 52.0,
                        energy: 28.0,
                        fun: 74.0,
                        social: 66.0,
                        hygiene: 14.0, // Critical red pulsing test!
                    },
                    emotion: SimEmotion::Happy,
                    moodlets: vec![
                        SimMoodlet {
                            title: "Fresh Shower".to_string(),
                            emotion: SimEmotion::Happy,
                            strength: 2,
                            remaining_s: 120.0,
                        },
                        SimMoodlet {
                            title: "Home-Cooked".to_string(),
                            emotion: SimEmotion::Inspired,
                            strength: 1,
                            remaining_s: 90.0,
                        },
                    ],
                    path: Vec::new(),
                    queue: vec![
                        SimQueuedAction {
                            id: 101,
                            kind: SimsActionKind::GrabQuickMeal,
                            label: "Grab Quick Meal".to_string(),
                            approach_pos: Vec3::new(4.5, 65.0, -5.2),
                            target_pos: Vec3::new(4.5, 65.0, -6.0),
                            target_floor: 1,
                            target_object_id: Some(10),
                            target_sim_idx: None,
                            duration_s: 6.0,
                            elapsed_s: 2.8,
                            phase: SimActionPhase::Performing,
                            phase_t: 1.0,
                            phase_duration_s: 0.55,
                            arrived: true,
                            jog: false,
                        },
                        SimQueuedAction {
                            id: 102,
                            kind: SimsActionKind::WatchTv,
                            label: "Watch Comedy TV".to_string(),
                            approach_pos: Vec3::new(-4.4, 65.0, -2.0),
                            target_pos: Vec3::new(-5.0, 65.0, 1.0),
                            target_floor: 1,
                            target_object_id: Some(11),
                            target_sim_idx: None,
                            duration_s: 10.0,
                            elapsed_s: 0.0,
                            phase: SimActionPhase::Approaching,
                            phase_t: 0.0,
                            phase_duration_s: 0.0,
                            arrived: false,
                            jog: false,
                        },
                    ],
                    speech_bubble: Some(("Yum, grilled cheese!".to_string(), 3.0)),
                    autonomy_cooldown: 4.0,
                },
                SimCharacter {
                    id: 2,
                    name: "Alex".to_string(),
                    skin_name: "alex".to_string(),
                    bio: "Master Chef & Gamer".to_string(),
                    pos: Vec3::new(-4.0, 65.0, 1.0),
                    yaw_deg: 180.0,
                    floor: 1,
                    walk_cycle: 0.0,
                    pose: SimPoseKind::Sitting,
                    transition_blend: 1.0,
                    transition_exiting: false,
                    social_partner_idx: None,
                    social_speaking: false,
                    privacy_mosaic: false,
                    needs: SimNeeds::default(),
                    emotion: SimEmotion::Inspired,
                    moodlets: Vec::new(),
                    path: Vec::new(),
                    queue: Vec::new(),
                    speech_bubble: None,
                    autonomy_cooldown: 6.0,
                },
            ],
            objects: vec![SimsObject {
                id: 10,
                kind: SimsPropKind::Fridge,
                label: "Refrigerator".to_string(),
                floor: 1,
                room: "Kitchen".to_string(),
                pos: Vec3::new(4.5, 65.0, -6.5),
                yaw_deg: 0.0,
                approach_pos: Vec3::new(4.5, 65.0, -5.5),
                interact_pos: Vec3::new(4.5, 65.0, -5.5),
                interact_yaw_deg: 180.0,
                active_visual: false,
                active_timer: 0.0,
            }],
            hovered_object_id: Some(10),
            hovered_sim_idx: None,
            pie_menu: Some(SimsPieMenu {
                screen_anchor: pos2(640.0, 360.0),
                world_pos: Vec3::new(4.5, 65.0, -6.5),
                target_floor: 1,
                title: "Refrigerator".to_string(),
                subtitle: "Kitchen".to_string(),
                center_icon_key: "sims:icon_need_hunger".to_string(),
                target_object_id: Some(10),
                target_sim_idx: None,
                options: vec![
                    SimsPieOption {
                        label: "Grab Quick Meal".to_string(),
                        icon_key: "sims:icon_need_hunger".to_string(),
                        action: SimsActionKind::GrabQuickMeal,
                        need_hint: Some(SimNeedKind::Hunger),
                    },
                    SimsPieOption {
                        label: "Cook Grilled Cheese".to_string(),
                        icon_key: "sims:icon_need_hunger".to_string(),
                        action: SimsActionKind::CookGourmetDinner,
                        need_hint: Some(SimNeedKind::Hunger),
                    },
                    SimsPieOption {
                        label: "Walk Here".to_string(),
                        icon_key: "sims:icon_sims_plumbob".to_string(),
                        action: SimsActionKind::WalkHere,
                        need_hint: None,
                    },
                ],
                open_anim_t: 1.0,
            }),
            walk_marker: Some((Vec3::new(1.0, 65.0, 1.0), 0.3)),
            particles: vec![
                SimsWorldParticle {
                    pos: Vec3::new(2.0, 67.2, -2.0),
                    vel: Vec3::new(0.0, 0.5, 0.0),
                    text: Some("Zzz".to_string()),
                    color: [110, 198, 255, 255],
                    size: 1.2,
                    age: 0.3,
                    duration: 1.6,
                },
                SimsWorldParticle {
                    pos: Vec3::new(-4.0, 67.0, 1.0),
                    vel: Vec3::new(0.0, 0.6, 0.0),
                    text: Some("+Fun".to_string()),
                    color: [42, 220, 108, 255],
                    size: 1.0,
                    age: 0.4,
                    duration: 1.5,
                },
            ],
            toast_banner: Some(("Switched to Cutaway Walls".to_string(), 2.2)),
            needs_panel_open: true,
            controls_help_open: false,
            elapsed_real_s: 1.25,
            ui_animator: UiReactiveAnimator::new(),
        }
    }

    fn simulate_click(
        ctx: &egui::Context,
        rect: Rect,
        click_pos: Pos2,
        mut draw: impl FnMut(&mut Ui) -> SimsUiAction,
    ) -> SimsUiAction {
        // Warm up 2 frames so egui::Area commits layout rects before pointer hit-testing
        for frame in 0..2 {
            let init_in = egui::RawInput {
                screen_rect: Some(rect),
                time: Some(frame as f64 * 0.05),
                ..Default::default()
            };
            let mut out = ctx.run_ui(init_in, |ui| {
                let _ = draw(ui);
            });
            out.textures_delta.clear();
        }

        let press_in = egui::RawInput {
            screen_rect: Some(rect),
            time: Some(0.15),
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

        let release_in = egui::RawInput {
            screen_rect: Some(rect),
            time: Some(0.20),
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
        let mut got = SimsUiAction::None;
        let mut out2 = ctx.run_ui(release_in, |ui| {
            got = draw(ui);
        });
        out2.textures_delta.clear();
        got
    }

    #[test]
    fn all_four_sims_overlays_render_cleanly_with_and_without_atlas() {
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 720.0));
        let view = Mat4::look_at_rh(Vec3::new(14.0, 78.0, 14.0), Vec3::new(0.0, 65.8, 0.0), Vec3::Y);
        let proj = Mat4::perspective_rh(42.0_f32.to_radians(), 1280.0 / 720.0, 0.1, 200.0);
        let vp_mat = proj * view;

        let mut eng = sample_sims_engine();
        let empty_atlas = SimsTextureAtlas::default();
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(rect),
                ..Default::default()
            },
            |ui| {
                let _ = draw_sims_title_overlay(ui, rect, &eng, &empty_atlas);
                let _ = draw_sims_hud_overlay(ui, rect, &eng, &empty_atlas);
                let _ = draw_sims_pie_menu_overlay(ui, rect, &eng, &empty_atlas);
                eng.pie_menu = None;
                draw_sims_world_labels(ui, rect, &eng, vp_mat);
            },
        );
        assert!(!out.shapes.is_empty());
        out.textures_delta.clear();

        // Also test populated Nano Banana 3 icon atlas + collapsed Needs + open Controls Help
        let mut atlas = SimsTextureAtlas::default();
        for (idx, k) in [
            "sims:icon_sims_plumbob",
            "sims:icon_need_bladder",
            "sims:icon_need_hunger",
            "sims:icon_need_energy",
            "sims:icon_need_fun",
            "sims:icon_need_social",
            "sims:icon_need_hygiene",
        ]
        .iter()
        .enumerate()
        {
            atlas.textures.insert(
                (*k).to_string(),
                (egui::TextureId::Managed(idx as u64 + 1), [64, 64]),
            );
        }
        let mut eng2 = sample_sims_engine();
        eng2.needs_panel_open = false;
        eng2.controls_help_open = true;
        let ctx2 = egui::Context::default();
        let mut out2 = ctx2.run_ui(
            egui::RawInput {
                screen_rect: Some(rect),
                ..Default::default()
            },
            |ui| {
                let _ = draw_sims_title_overlay(ui, rect, &eng2, &atlas);
                let _ = draw_sims_hud_overlay(ui, rect, &eng2, &atlas);
                let _ = draw_sims_pie_menu_overlay(ui, rect, &eng2, &atlas);
                draw_sims_world_labels(ui, rect, &eng2, vp_mat);
            },
        );
        assert!(!out2.shapes.is_empty());
        out2.textures_delta.clear();
    }

    #[test]
    fn title_play_button_emits_start_demo() {
        let ctx = egui::Context::default();
        let mut eng = sample_sims_engine();
        eng.started = false;
        let atlas = SimsTextureAtlas::default();
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 720.0));
        let layout = compute_title_layout(rect);

        let got = simulate_click(&ctx, rect, layout.play_btn.center(), |ui| {
            draw_sims_title_overlay(ui, rect, &eng, &atlas)
        });
        assert_eq!(got, SimsUiAction::StartDemo);
    }

    #[test]
    fn hud_floor_wall_camera_speed_and_needs_clicks_emit_exact_actions() {
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 720.0));
        let atlas = SimsTextureAtlas::default();
        let mut eng = sample_sims_engine();
        eng.pie_menu = None;
        let tr = compute_top_right_layout(rect);
        let tc = compute_time_console_layout(rect);
        let nl = compute_needs_layout(rect, true);

        let cases: &[(&str, Pos2, SimsUiAction)] = &[
            ("FloorUp", tr.floor_up.center(), SimsUiAction::FloorUp),
            ("FloorDown", tr.floor_down.center(), SimsUiAction::FloorDown),
            ("Roof", tr.floor_roof.center(), SimsUiAction::SetFloorView(SimsFloorView::Roof)),
            ("2F", tr.floor_2f.center(), SimsUiAction::SetFloorView(SimsFloorView::Floor2)),
            ("1F", tr.floor_1f.center(), SimsUiAction::SetFloorView(SimsFloorView::Floor1)),
            ("WallsUp", tr.wall_tiles[0].center(), SimsUiAction::SetWallMode(SimsWallMode::WallsUp)),
            ("Cutaway", tr.wall_tiles[1].center(), SimsUiAction::SetWallMode(SimsWallMode::Cutaway)),
            ("WallsDown", tr.wall_tiles[2].center(), SimsUiAction::SetWallMode(SimsWallMode::WallsDown)),
            ("RotateCCW", tr.rot_ccw.center(), SimsUiAction::RotateCameraStep(-1)),
            ("RotateCW", tr.rot_cw.center(), SimsUiAction::RotateCameraStep(1)),
            ("CenterSim", tr.center_sim.center(), SimsUiAction::CenterCameraOnSim(0)),
            ("HelpBtn", tr.help_btn.center(), SimsUiAction::ToggleControlsHelp),
            ("Pause", tc.speed_btns[0].center(), SimsUiAction::SetSpeed(SimsTimeSpeed::Paused)),
            ("1x", tc.speed_btns[1].center(), SimsUiAction::SetSpeed(SimsTimeSpeed::Normal1x)),
            ("2x", tc.speed_btns[2].center(), SimsUiAction::SetSpeed(SimsTimeSpeed::Fast2x)),
            ("3x", tc.speed_btns[3].center(), SimsUiAction::SetSpeed(SimsTimeSpeed::Ultra3x)),
            ("NeedsToggle", nl.toggle_btn.center(), SimsUiAction::ToggleNeedsPanel),
        ];

        for (label, pos, expected) in cases {
            let ctx = egui::Context::default();
            let got = simulate_click(&ctx, rect, *pos, |ui| {
                draw_sims_hud_overlay(ui, rect, &eng, &atlas)
            });
            assert_eq!(&got, expected, "HUD button `{label}` at {pos:?}");
        }
    }

    #[test]
    fn pie_menu_petal_pick_and_outside_dismiss_work_and_clamp_anchors() {
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 720.0));
        let atlas = SimsTextureAtlas::default();
        let eng = sample_sims_engine();
        let pie = eng.pie_menu.as_ref().expect("pie present");

        // Compute exact petal centers using the same deterministic layout
        let ctx_pick = egui::Context::default();
        let mut petal_centers = Vec::new();
        let mut out = ctx_pick.run_ui(
            egui::RawInput {
                screen_rect: Some(rect),
                ..Default::default()
            },
            |ui| {
                let lay = compute_pie_menu_layout(rect, pie, Some(ui.painter()));
                petal_centers = lay.petal_rects.iter().map(Rect::center).collect();
            },
        );
        out.textures_delta.clear();
        assert_eq!(petal_centers.len(), 3);

        for (idx, &center) in petal_centers.iter().enumerate() {
            let ctx = egui::Context::default();
            let got = simulate_click(&ctx, rect, center, |ui| {
                draw_sims_pie_menu_overlay(ui, rect, &eng, &atlas)
            });
            assert_eq!(got, SimsUiAction::PickPieOption(idx), "petal {idx}");
        }

        // Clicking far outside petals & center hub dismisses the Pie Menu
        let ctx_close = egui::Context::default();
        let dismissed = simulate_click(&ctx_close, rect, pos2(60.0, 60.0), |ui| {
            draw_sims_pie_menu_overlay(ui, rect, &eng, &atlas)
        });
        assert_eq!(dismissed, SimsUiAction::ClosePieMenu);

        // Edge anchor clamping keeps radial petals cleanly inside the viewport!
        let mut corner_pie = pie.clone();
        corner_pie.screen_anchor = pos2(4.0, 4.0);
        let lay_clamped = compute_pie_menu_layout(rect, &corner_pie, None);
        assert!(lay_clamped.anchor.x >= 109.0 && lay_clamped.anchor.y >= 109.0);
        for pr in &lay_clamped.petal_rects {
            assert!(pr.min.x >= rect.min.x && pr.min.y >= rect.min.y);
            assert!(pr.max.x <= rect.max.x && pr.max.y <= rect.max.y);
        }
    }

    #[test]
    fn hud_household_switcher_portrait_and_queue_cancel_emit_exact_actions() {
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 720.0));
        let s = ui_scale(rect);
        let atlas = SimsTextureAtlas::default();
        let mut eng = sample_sims_engine();
        eng.pie_menu = None;
        let tc = compute_time_console_layout(rect);
        let bl = compute_bottom_left_layout(rect, tc.bar.min.x);

        // Portrait card center -> CenterCameraOnSim(0)
        let ctx_port = egui::Context::default();
        let port_act = simulate_click(&ctx_port, rect, bl.portrait_rect.center(), |ui| {
            draw_sims_hud_overlay(ui, rect, &eng, &atlas)
        });
        assert_eq!(port_act, SimsUiAction::CenterCameraOnSim(0));

        // Second household tile (Alex, idx 1) -> SelectSim(1)
        let alex_tile = bl.switcher_tile_rect(1).expect("Alex switcher tile visible");
        let ctx_sw = egui::Context::default();
        let sw_act = simulate_click(&ctx_sw, rect, alex_tile.center(), |ui| {
            draw_sims_hud_overlay(ui, rect, &eng, &atlas)
        });
        assert_eq!(sw_act, SimsUiAction::SelectSim(1));

        // Active queue item (id 101) shifted up for 3D bust headroom: cancel `×` -> CancelQueuedAction(101)
        let active_qr = bl.active_queue_rect();
        assert!(
            active_qr.max.y < bl.bust_rect.min.y,
            "active queue bottom ({}) must clear popping-out 3D bust top ({})",
            active_qr.max.y,
            bl.bust_rect.min.y
        );
        let cancel_center = pos2(active_qr.max.x - 13.0 * s, active_qr.center().y);
        let ctx_q = egui::Context::default();
        let cancel_act = simulate_click(&ctx_q, rect, cancel_center, |ui| {
            draw_sims_hud_overlay(ui, rect, &eng, &atlas)
        });
        assert_eq!(cancel_act, SimsUiAction::CancelQueuedAction(101));
    }

    #[test]
    fn live_3d_bust_portrait_popout_activity_pill_and_switcher_render_cleanly() {
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 720.0));
        let s = ui_scale(rect);
        let tc = compute_time_console_layout(rect);
        let bl = compute_bottom_left_layout(rect, tc.bar.min.x);

        // Verify hero 3D bust extends 26*s above top border and clips cleanly above nameplate/banner
        assert!(
            ((bl.portrait_rect.min.y - bl.bust_rect.min.y) - 26.0 * s).abs() < 0.01,
            "bust top should extend 26*s above portrait card"
        );
        assert!(
            (bl.bust_clip_rect.max.y - bl.face_rect.max.y).abs() < 0.01
                && bl.face_rect.max.y < bl.name_bar_rect.min.y
                && bl.name_bar_rect.max.y < bl.banner_rect.min.y,
            "bust must clip cleanly above Name+Floor bar and Emotion Banner"
        );

        // Populate live 3D hardware bust textures in SimsTextureAtlas
        let mut atlas = SimsTextureAtlas::default();
        atlas.textures.insert(
            "sims:portrait_active".to_string(),
            (egui::TextureId::Managed(100), [256, 256]),
        );
        atlas.textures.insert(
            "sims:portrait_sim_0".to_string(),
            (egui::TextureId::Managed(101), [128, 128]),
        );
        atlas.textures.insert(
            "sims:portrait_sim_1".to_string(),
            (egui::TextureId::Managed(102), [128, 128]),
        );

        let mut eng = sample_sims_engine();
        eng.pie_menu = None;
        eng.sims[0].pose = SimPoseKind::ReadingBook;
        eng.sims[0].emotion = SimEmotion::Inspired;

        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(rect),
                ..Default::default()
            },
            |ui| {
                let _ = draw_sims_hud_overlay(ui, rect, &eng, &atlas);
            },
        );
        assert!(!out.shapes.is_empty());
        out.textures_delta.clear();

        // Also test stressed/Uncomfortable pulsing coral aura + DrinkingCoffee activity pill
        eng.sims[0].pose = SimPoseKind::DrinkingCoffee;
        eng.sims[0].emotion = SimEmotion::Uncomfortable;
        eng.sims[0].needs.energy = 12.0;
        let mut out2 = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(rect),
                ..Default::default()
            },
            |ui| {
                let _ = draw_sims_hud_overlay(ui, rect, &eng, &atlas);
            },
        );
        assert!(!out2.shapes.is_empty());
        out2.textures_delta.clear();
    }

    #[test]
    fn pie_menu_fresh_spring_pop_animates_smoothly_across_frames() {
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 720.0));
        let atlas = SimsTextureAtlas::default();
        let mut eng = sample_sims_engine();
        if let Some(pie) = &mut eng.pie_menu {
            pie.open_anim_t = 0.0;
        }
        let ctx = egui::Context::default();
        for frame in 0..8 {
            if let Some(pie) = &mut eng.pie_menu {
                pie.open_anim_t = frame as f32 * 0.05;
            }
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(rect),
                    time: Some(frame as f64 * 0.05),
                    events: vec![egui::Event::PointerMoved(pos2(640.0, 464.0))],
                    ..Default::default()
                },
                |ui| {
                    let act = draw_sims_pie_menu_overlay(ui, rect, &eng, &atlas);
                    assert_eq!(act, SimsUiAction::None);
                },
            );
            assert!(!out.shapes.is_empty());
            out.textures_delta.clear();
        }
    }

    #[test]
    fn format_simoleons_inserts_commas() {
        assert_eq!(format_simoleons(0), "§ 0");
        assert_eq!(format_simoleons(950), "§ 950");
        assert_eq!(format_simoleons(2_450), "§ 2,450");
        assert_eq!(format_simoleons(1_250_000), "§ 1,250,000");
    }
}
