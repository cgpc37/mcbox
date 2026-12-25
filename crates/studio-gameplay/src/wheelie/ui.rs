//! Sleek curved top balance gauge, pause overlay, checkpoint toast, and reactive victory card
//! for **MCBOX Wheelie — Sky Balance**, faithfully matching the reference video aesthetic while
//! powered by MCBOX's [`UiReactiveAnimator`] spring & sheen engine!

use super::engine::{WheelieEngine, format_wheelie_time};
use super::types::{WheeliePhase, WheelieUiAction};
use crate::ui_anim::{UiReactionConfig, UiReactiveAnimator, paint_sheen_sweep};
use egui::{
    Align2, Color32, CornerRadius, FontId, Id, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui,
    pos2, vec2,
};

const NAVY_FILL: Color32 = Color32::from_rgba_premultiplied(15, 29, 51, 240);
const NAVY_RIM: Color32 = Color32::from_rgba_premultiplied(54, 86, 130, 210);
const NAVY_SHADOW: Color32 = Color32::from_rgba_premultiplied(5, 11, 22, 115);
const GOLD_BTN: Color32 = Color32::from_rgb(245, 179, 53);
const GOLD_BTN_HOVER: Color32 = Color32::from_rgb(255, 198, 76);
const NEEDLE_RED: Color32 = Color32::from_rgb(246, 74, 58);

/// Draws the entire live HUD + transient checkpoint banner + Pause overlay + Victory card
/// for **MCBOX Wheelie — Sky Balance**.
pub fn draw_wheelie_hud_overlay(
    ui: &mut Ui,
    rect: Rect,
    engine: &WheelieEngine,
) -> WheelieUiAction {
    let mut action = WheelieUiAction::None;
    let time_s = ui.ctx().input(|i| i.time) as f32;

    // 1. Top-Center Curved Navy Balance Gauge Bar (Timer • Curved Tick Scale & Red Needle • km/h)
    paint_curved_top_gauge(ui, rect, engine);

    // 2. Top-Right Minimal Pause Button (`||`)
    if engine.phase != WheeliePhase::Victory {
        let pause_size = vec2(36.0, 36.0);
        let pause_rect = Rect::from_min_size(
            pos2(rect.right() - 18.0 - pause_size.x, rect.top() + 14.0),
            pause_size,
        );
        let pause_resp = ui.interact(
            pause_rect,
            Id::unique("wheelie_pause_btn"),
            Sense::click(),
        );
        let p = ui.painter();
        let bg_alpha = if pause_resp.hovered() { 165 } else { 75 };
        p.rect_filled(
            pause_rect,
            CornerRadius::same(10),
            Color32::from_rgba_unmultiplied(16, 30, 52, bg_alpha),
        );
        let bar_col = Color32::from_rgba_unmultiplied(245, 250, 255, 235);
        let cx = pause_rect.center().x;
        let cy = pause_rect.center().y;
        p.rect_filled(
            Rect::from_center_size(pos2(cx - 4.5, cy), vec2(3.4, 14.0)),
            CornerRadius::same(1),
            bar_col,
        );
        p.rect_filled(
            Rect::from_center_size(pos2(cx + 4.5, cy), vec2(3.4, 14.0)),
            CornerRadius::same(1),
            bar_col,
        );
        if pause_resp.clicked() {
            action = WheelieUiAction::TogglePause;
        }
    }

    // 3. Subtle transient controls hint on Start Dock (fades away as soon as player rolls!)
    if engine.phase == WheeliePhase::Ready {
        let p = ui.painter();
        let hint_text = "W / S  Roll    •    A / D  Balance & Turn    •    Space  Jump    •    R  Checkpoint";
        let pill_w = (rect.width() * 0.56).clamp(380.0, 620.0);
        let pill_rect = Rect::from_center_size(
            pos2(rect.center().x, rect.bottom() - 34.0),
            vec2(pill_w, 34.0),
        );
        p.rect_filled(
            pill_rect,
            CornerRadius::same(17),
            Color32::from_rgba_unmultiplied(15, 29, 51, 200),
        );
        p.rect_stroke(
            pill_rect,
            CornerRadius::same(17),
            Stroke::new(1.0, Color32::from_rgba_unmultiplied(115, 160, 220, 120)),
            StrokeKind::Inside,
        );
        p.text(
            pill_rect.center(),
            Align2::CENTER_CENTER,
            hint_text,
            FontId::proportional(13.5),
            Color32::from_rgb(236, 244, 255),
        );
    }

    // 4. Checkpoint Toast Banner (spring animated pop-in)
    if let Some(cp_label) = &engine.checkpoint_banner_text
        && engine.checkpoint_banner_timer > 0.0
    {
        let alpha_t = (engine.checkpoint_banner_timer / 0.45).min(1.0);
        let enter_t = ((2.4 - engine.checkpoint_banner_timer) / 0.25).clamp(0.0, 1.0);
        let y_off = (1.0 - enter_t) * -14.0;
        let banner_rect = Rect::from_center_size(
            pos2(rect.center().x, rect.top() + 94.0 + y_off),
            vec2(220.0, 32.0),
        );
        let a = (alpha_t * 235.0) as u8;
        let p = ui.painter();
        p.rect_filled(
            banner_rect,
            CornerRadius::same(16),
            Color32::from_rgba_unmultiplied(18, 36, 64, a),
        );
        p.rect_stroke(
            banner_rect,
            CornerRadius::same(16),
            Stroke::new(1.2, Color32::from_rgba_unmultiplied(245, 185, 62, a)),
            StrokeKind::Inside,
        );
        p.text(
            banner_rect.center(),
            Align2::CENTER_CENTER,
            format!("★  {cp_label}"),
            FontId::proportional(13.5),
            Color32::from_rgba_unmultiplied(255, 228, 130, a),
        );
    }

    // 5. Victory Results Card ("You made it across" — left-aligned matching 00:34!)
    if engine.phase == WheeliePhase::Victory {
        let v_action = draw_victory_card(ui, rect, engine, time_s);
        if v_action != WheelieUiAction::None {
            action = v_action;
        }
    }

    // 6. Pause Modal Overlay
    if engine.phase == WheeliePhase::Paused {
        let p_action = draw_pause_modal(ui, rect, engine);
        if p_action != WheelieUiAction::None {
            action = p_action;
        }
    }

    action
}

/// Paints the signature **curved dark-navy balance bar** at top-center (`0:01.4 | [ticks+red needle] | 38 km/h`),
/// with smooth curved arc ribbon geometry matching the reference video!
fn paint_curved_top_gauge(ui: &Ui, rect: Rect, engine: &WheelieEngine) {
    let p = ui.painter();
    let scale = (rect.width() / 1280.0).clamp(0.76, 1.25);

    // Geometry of the curved arc ribbon: center sits high above the top edge so the bottom
    // arc bows gracefully downward by ~16px at center!
    let arc_r = 760.0 * scale;
    let half_span_rad: f32 = 0.205; // ~23.5° total arc (~312px wide at 1280p)
    let band_half_h = 20.0 * scale;
    let top_y = rect.top() + 34.0 * scale;
    let arc_center = pos2(rect.center().x, top_y - arc_r + band_half_h * 0.3);

    let sample_arc = |frac: f32, r_offset: f32| -> Pos2 {
        // frac in [-1.0 .. +1.0]: -1 = left wing, 0 = bottom center, +1 = right wing
        let theta = std::f32::consts::FRAC_PI_2 - frac * half_span_rad;
        let r = arc_r + r_offset;
        pos2(arc_center.x + r * theta.cos(), arc_center.y + r * theta.sin())
    };

    // Helper: draws a smooth curved stadium ribbon using non-overlapping convex quads +
    // exact semicircular cap fans (zero double-alpha overlap seams!).
    let paint_curved_ribbon = |r_in: f32, r_out: f32, y_shift: f32, fill: Color32, border: Option<Stroke>| {
        let n_seg = 28usize;
        let cap_r = 0.5 * (r_out - r_in);
        let r_mid = 0.5 * (r_in + r_out);
        let left_cap = {
            let mut c = sample_arc(-1.0, r_mid);
            c.y += y_shift;
            c
        };
        let right_cap = {
            let mut c = sample_arc(1.0, r_mid);
            c.y += y_shift;
            c
        };

        let mut outer_pts = Vec::with_capacity(n_seg + 1);
        let mut inner_pts = Vec::with_capacity(n_seg + 1);
        for i in 0..=n_seg {
            let f = -1.0 + 2.0 * (i as f32 / n_seg as f32);
            let mut po = sample_arc(f, r_out);
            let mut pi = sample_arc(f, r_in);
            po.y += y_shift;
            pi.y += y_shift;
            outer_pts.push(po);
            inner_pts.push(pi);
        }

        // Right semicircular fan (convex, non-overlapping with ribbon body!)
        let right_theta = std::f32::consts::FRAC_PI_2 - half_span_rad;
        let r_rad = vec2(right_theta.cos(), right_theta.sin());
        let r_tan = vec2(right_theta.sin(), -right_theta.cos());
        let mut right_arc = Vec::with_capacity(11);
        right_arc.push(outer_pts[n_seg]);
        for i in 1..10 {
            let a = std::f32::consts::FRAC_PI_2 - (i as f32 / 10.0) * std::f32::consts::PI;
            let off = r_rad * (a.sin() * cap_r) + r_tan * (a.cos() * cap_r);
            right_arc.push(pos2(right_cap.x + off.x, right_cap.y + off.y));
        }
        right_arc.push(inner_pts[n_seg]);
        p.add(Shape::convex_polygon(right_arc.clone(), fill, Stroke::NONE));

        // Left semicircular fan (convex, non-overlapping with ribbon body!)
        let left_theta = std::f32::consts::FRAC_PI_2 + half_span_rad;
        let l_rad = vec2(left_theta.cos(), left_theta.sin());
        let l_tan = vec2(-left_theta.sin(), left_theta.cos());
        let mut left_arc = Vec::with_capacity(11);
        left_arc.push(inner_pts[0]);
        for i in 1..10 {
            let a = -std::f32::consts::FRAC_PI_2 + (i as f32 / 10.0) * std::f32::consts::PI;
            let off = l_rad * (a.sin() * cap_r) + l_tan * (a.cos() * cap_r);
            left_arc.push(pos2(left_cap.x + off.x, left_cap.y + off.y));
        }
        left_arc.push(outer_pts[0]);
        p.add(Shape::convex_polygon(left_arc.clone(), fill, Stroke::NONE));

        // Curved body quads
        for i in 0..n_seg {
            p.add(Shape::convex_polygon(
                vec![outer_pts[i], outer_pts[i + 1], inner_pts[i + 1], inner_pts[i]],
                fill,
                Stroke::NONE,
            ));
        }

        if let Some(stroke) = border {
            let mut outline = Vec::with_capacity(n_seg * 2 + 20);
            outline.extend_from_slice(&outer_pts);
            outline.extend_from_slice(&right_arc[1..right_arc.len() - 1]);
            for &pt in inner_pts.iter().rev() {
                outline.push(pt);
            }
            outline.extend_from_slice(&left_arc[1..left_arc.len() - 1]);
            p.add(Shape::closed_line(outline, stroke));
        }
    };

    // Subtle soft drop shadow beneath curved gauge
    paint_curved_ribbon(
        -band_half_h,
        band_half_h + 1.5 * scale,
        4.0 * scale,
        NAVY_SHADOW,
        None,
    );

    // Main curved navy pill with crisp subtle outer border
    paint_curved_ribbon(
        -band_half_h,
        band_half_h,
        0.0,
        NAVY_FILL,
        Some(Stroke::new(1.5 * scale, NAVY_RIM)),
    );

    // Center curved radial tick scale (`frac in [-0.46 .. +0.46]`)
    let tick_count: i32 = 24; // -12..=+12
    for i in -12i32..=12 {
        let frac = (i as f32 / (tick_count as f32 * 0.5)) * 0.45;
        let is_center = i == 0;
        let is_major = i % 4 == 0;
        let is_danger = i.abs() >= 10;
        let len = if is_center {
            13.5 * scale
        } else if is_major {
            9.5 * scale
        } else {
            5.8 * scale
        };
        let p_bot = sample_arc(frac, band_half_h - 4.0 * scale);
        let p_top = sample_arc(frac, band_half_h - 4.0 * scale - len);
        let col = if is_center {
            Color32::from_rgba_unmultiplied(255, 255, 255, 230)
        } else if is_danger {
            Color32::from_rgba_unmultiplied(245, 118, 96, 200)
        } else {
            Color32::from_rgba_unmultiplied(178, 202, 232, 165)
        };
        let width = if is_center {
            2.0 * scale
        } else if is_major {
            1.4 * scale
        } else {
            1.0 * scale
        };
        p.line_segment([p_bot, p_top], Stroke::new(width, col));
    }

    // Reactive Red Balance Needle gliding smoothly along the curved tick arc!
    let needle_norm = engine.balance_needle_norm();
    let needle_frac = needle_norm * 0.45;
    let n_bot = sample_arc(needle_frac, band_half_h - 3.0 * scale);
    let n_tip = sample_arc(needle_frac, -band_half_h + 6.5 * scale);
    // Warm danger halo glow when leaning near tip-over limit
    if engine.wobble_intensity > 0.45 {
        let glow_a = ((engine.wobble_intensity - 0.45) * 240.0).clamp(0.0, 150.0) as u8;
        p.line_segment(
            [n_bot, n_tip],
            Stroke::new(
                7.5 * scale,
                Color32::from_rgba_unmultiplied(255, 86, 58, glow_a),
            ),
        );
    }
    p.line_segment([n_bot, n_tip], Stroke::new(3.2 * scale, NEEDLE_RED));
    p.circle_filled(n_bot, 3.2 * scale, NEEDLE_RED);

    // Left wing: crisp tabular timer (`0:01.4`)
    let display_time = engine.final_time_s.unwrap_or(engine.run_time_s);
    let timer_pos = sample_arc(-0.74, -0.5 * scale);
    p.text(
        timer_pos,
        Align2::CENTER_CENTER,
        format_wheelie_time(display_time),
        FontId::monospace(16.0 * scale),
        Color32::from_rgb(248, 251, 255),
    );

    // Right wing: live speed readout (`35 km/h`)
    let speed_pos = sample_arc(0.74, -0.5 * scale);
    let kmh = engine.speed_kmh().round() as i32;
    p.text(
        speed_pos,
        Align2::CENTER_CENTER,
        format!("{kmh} km/h"),
        FontId::proportional(14.5 * scale),
        Color32::from_rgb(232, 241, 255),
    );
}

/// Draws the reactive left-side Victory Card (`"You made it across"`, bold timer, `Your best yet`,
/// `Falls`, and amber-gold `"Ride again"` button with [`UiReactiveAnimator`] spring + sheen!).
fn draw_victory_card(
    ui: &mut Ui,
    rect: Rect,
    engine: &WheelieEngine,
    time_s: f32,
) -> WheelieUiAction {
    let mut action = WheelieUiAction::None;
    let scale = (rect.width() / 1280.0).clamp(0.82, 1.25);

    // Retrieve/update persistent UiReactiveAnimator inside egui memory
    let anim_id = Id::unique("wheelie_victory_animator");
    let mut anim: UiReactiveAnimator = ui
        .ctx()
        .data_mut(|d| d.get_temp::<UiReactiveAnimator>(anim_id).unwrap_or_default());
    let dt = ui.ctx().input(|i| i.unstable_dt).clamp(0.001, 0.05);
    let card_cfg = UiReactionConfig::banner_punch();
    let card_xf = anim.step_widget("victory_card", dt, false, false, false, false, false, &card_cfg);

    let card_w = 278.0 * scale;
    let card_h = 264.0 * scale;
    let base_min = pos2(
        rect.left() + (rect.width() * 0.055).max(32.0),
        rect.center().y - card_h * 0.5 + card_xf.offset.y,
    );
    let card_rect = Rect::from_min_size(base_min, vec2(card_w, card_h));

    let p = ui.painter();
    let alpha = card_xf.alpha.clamp(0.0, 1.0);
    let mul_a = |c: Color32| {
        Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (c.a() as f32 * alpha) as u8)
    };

    // Soft drop shadow + dark navy rounded card matching reference 00:34
    p.rect_filled(
        card_rect.translate(vec2(0.0, 8.0 * scale)),
        CornerRadius::same((16.0 * scale) as u8),
        mul_a(Color32::from_rgba_unmultiplied(5, 11, 24, 130)),
    );
    p.rect_filled(
        card_rect,
        CornerRadius::same((16.0 * scale) as u8),
        mul_a(Color32::from_rgba_unmultiplied(17, 34, 59, 244)),
    );
    p.rect_stroke(
        card_rect,
        CornerRadius::same((16.0 * scale) as u8),
        Stroke::new(1.3 * scale, mul_a(Color32::from_rgba_unmultiplied(68, 102, 148, 175))),
        StrokeKind::Inside,
    );

    let pad = 24.0 * scale;
    let left_x = card_rect.left() + pad;
    let right_x = card_rect.right() - pad;

    // Header: "You made it across"
    p.text(
        pos2(left_x, card_rect.top() + 26.0 * scale),
        Align2::LEFT_TOP,
        "You made it across",
        FontId::proportional(15.5 * scale),
        mul_a(Color32::from_rgb(176, 198, 224)),
    );

    // Big bold completion time ("0:32.4")
    let final_t = engine.final_time_s.unwrap_or(engine.run_time_s);
    p.text(
        pos2(left_x, card_rect.top() + 50.0 * scale),
        Align2::LEFT_TOP,
        format_wheelie_time(final_t),
        FontId::monospace(42.0 * scale),
        mul_a(Color32::from_rgb(252, 254, 255)),
    );

    // Hairline divider
    let div_y = card_rect.top() + 112.0 * scale;
    p.line_segment(
        [pos2(left_x, div_y), pos2(right_x, div_y)],
        Stroke::new(1.0, mul_a(Color32::from_rgba_unmultiplied(92, 126, 172, 95))),
    );

    // Row 1: Your best yet
    let best_t = engine.config.best_time_s.unwrap_or(final_t);
    let row1_y = div_y + 18.0 * scale;
    p.text(
        pos2(left_x, row1_y),
        Align2::LEFT_CENTER,
        "Your best yet",
        FontId::proportional(13.5 * scale),
        mul_a(Color32::from_rgb(165, 188, 214)),
    );
    p.text(
        pos2(right_x, row1_y),
        Align2::RIGHT_CENTER,
        format_wheelie_time(best_t),
        FontId::monospace(14.5 * scale),
        mul_a(Color32::from_rgb(245, 250, 255)),
    );

    // Row 2: Falls ("none" or integer count — exact match to video 00:34!)
    let row2_y = row1_y + 26.0 * scale;
    let falls_str = if engine.falls == 0 {
        "none".to_string()
    } else {
        engine.falls.to_string()
    };
    p.text(
        pos2(left_x, row2_y),
        Align2::LEFT_CENTER,
        "Falls",
        FontId::proportional(13.5 * scale),
        mul_a(Color32::from_rgb(165, 188, 214)),
    );
    p.text(
        pos2(right_x, row2_y),
        Align2::RIGHT_CENTER,
        falls_str,
        FontId::proportional(14.5 * scale),
        mul_a(Color32::from_rgb(245, 250, 255)),
    );

    // Primary Amber-Gold Button: "Ride again" with hover lift & glossy sheen sweep!
    let btn_rect = Rect::from_min_max(
        pos2(left_x, card_rect.bottom() - pad - 44.0 * scale),
        pos2(right_x, card_rect.bottom() - pad),
    );
    let btn_resp = ui.interact(btn_rect, Id::unique("wheelie_ride_again_btn"), Sense::click());
    let btn_cfg = UiReactionConfig::action_button();
    let btn_xf = anim.step_widget(
        "ride_again_btn",
        dt,
        btn_resp.hovered(),
        btn_resp.is_pointer_button_down_on(),
        false,
        false,
        false,
        &btn_cfg,
    );
    let draw_btn = Rect::from_center_size(
        btn_rect.center() + vec2(0.0, btn_xf.offset.y),
        btn_rect.size() * btn_xf.scale.x,
    );
    let btn_fill = if btn_resp.hovered() {
        GOLD_BTN_HOVER
    } else {
        GOLD_BTN
    };
    let p = ui.painter();
    p.rect_filled(
        draw_btn,
        CornerRadius::same((10.0 * scale) as u8),
        mul_a(btn_fill),
    );
    // Subtle periodic glossy sheen sweep across the amber button
    let sheen_phase = (time_s * 0.55).fract();
    if sheen_phase < 0.35 {
        paint_sheen_sweep(p, draw_btn, sheen_phase / 0.35, 0.32 * alpha);
    }
    p.text(
        draw_btn.center(),
        Align2::CENTER_CENTER,
        "Ride again",
        FontId::proportional(16.5 * scale),
        mul_a(Color32::from_rgb(20, 32, 48)),
    );
    if btn_resp.clicked() {
        action = WheelieUiAction::RideAgain;
    }

    ui.ctx().data_mut(|d| d.insert_temp(anim_id, anim));
    action
}

fn draw_pause_modal(ui: &mut Ui, rect: Rect, engine: &WheelieEngine) -> WheelieUiAction {
    let mut action = WheelieUiAction::None;
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::ZERO, Color32::from_rgba_unmultiplied(6, 14, 28, 155));

    let modal_rect = Rect::from_center_size(rect.center(), vec2(320.0, 290.0));
    p.rect_filled(modal_rect, CornerRadius::same(16), NAVY_FILL);
    p.rect_stroke(
        modal_rect,
        CornerRadius::same(16),
        Stroke::new(1.5, NAVY_RIM),
        StrokeKind::Inside,
    );
    p.text(
        pos2(modal_rect.center().x, modal_rect.top() + 34.0),
        Align2::CENTER_CENTER,
        "WHEELIE — SKY BALANCE",
        FontId::proportional(18.0),
        Color32::from_rgb(245, 250, 255),
    );
    p.text(
        pos2(modal_rect.center().x, modal_rect.top() + 58.0),
        Align2::CENTER_CENTER,
        format!(
            "Rider: {}  •  Falls: {}",
            engine.config.rider_skin.to_uppercase(),
            engine.falls
        ),
        FontId::proportional(12.5),
        Color32::from_rgb(172, 198, 228),
    );

    let buttons: [(&str, WheelieUiAction, bool); 4] = [
        ("Resume Ride", WheelieUiAction::Resume, true),
        ("Respawn at Checkpoint", WheelieUiAction::RespawnCheckpoint, false),
        ("Restart Course", WheelieUiAction::RideAgain, false),
        ("Switch Rider (Steve / Alex)", WheelieUiAction::SwitchSkin, false),
    ];

    for (idx, (label, act, primary)) in buttons.into_iter().enumerate() {
        let y = modal_rect.top() + 92.0 + idx as f32 * 46.0;
        let b_rect = Rect::from_center_size(pos2(modal_rect.center().x, y), vec2(256.0, 36.0));
        let resp = ui.interact(
            b_rect,
            Id::unique(("wheelie_pause_opt", idx)),
            Sense::click(),
        );
        let bg = if primary {
            if resp.hovered() { GOLD_BTN_HOVER } else { GOLD_BTN }
        } else if resp.hovered() {
            Color32::from_rgb(42, 68, 108)
        } else {
            Color32::from_rgb(28, 48, 78)
        };
        let fg = if primary {
            Color32::from_rgb(18, 30, 48)
        } else {
            Color32::from_rgb(236, 244, 255)
        };
        let p = ui.painter();
        p.rect_filled(b_rect, CornerRadius::same(9), bg);
        p.text(b_rect.center(), Align2::CENTER_CENTER, label, FontId::proportional(14.0), fg);
        if resp.clicked() {
            action = act;
        }
    }

    action
}
