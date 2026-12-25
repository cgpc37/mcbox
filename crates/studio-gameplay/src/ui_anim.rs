//! **MCBOX Reactive UI Animation Engine** (`#![forbid(unsafe_code)]`).
//!
//! Reusable state-driven animation system for all MCBOX UI Studio documents (`ui_designer.rs`)
//! and playable experiences (such as **MCBOX Survivors** Level-Up cards, Chest reveals, HUD pulses,
//! and custom game menus).
//!
//! Supports declarative [`UiReactionConfig`] presets (`Enter`, `Hover`, `Press`, `Selected`, `Exit`),
//! smooth spring / overshoot easing curves (`EaseOutBack`, `EaseOutElastic`, `EaseOutBounce`,
//! damped spring), 3D-illusion horizontal card flips (`scale.x`), diagonal glossy sheen sweeps,
//! and live per-widget state tracking via [`UiReactiveAnimator`].

#![forbid(unsafe_code)]

use egui::{Color32, CornerRadius, Painter, Pos2, Rect, Shape, Vec2, pos2, vec2};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Mathematical easing curves for reactive UI motion.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum UiEasing {
    Linear,
    #[default]
    EaseOutCubic,
    EaseInOutCubic,
    EaseOutBack,
    EaseOutElastic,
    EaseOutBounce,
}

impl UiEasing {
    pub const ALL: [Self; 6] = [
        Self::Linear,
        Self::EaseOutCubic,
        Self::EaseInOutCubic,
        Self::EaseOutBack,
        Self::EaseOutElastic,
        Self::EaseOutBounce,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Linear => "Linear",
            Self::EaseOutCubic => "Ease Out Cubic",
            Self::EaseInOutCubic => "Ease In-Out Cubic",
            Self::EaseOutBack => "Ease Out Back (Overshoot)",
            Self::EaseOutElastic => "Ease Out Elastic",
            Self::EaseOutBounce => "Ease Out Bounce",
        }
    }

    /// Evaluates the easing curve for normalized `t` in `[0.0, 1.0]`.
    pub fn eval(self, t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        match self {
            Self::Linear => t,
            Self::EaseOutCubic => {
                let u = 1.0 - t;
                1.0 - u * u * u
            }
            Self::EaseInOutCubic => {
                if t < 0.5 {
                    4.0 * t * t * t
                } else {
                    let f = -2.0 * t + 2.0;
                    1.0 - (f * f * f) * 0.5
                }
            }
            Self::EaseOutBack => {
                const C1: f32 = 1.70158;
                const C3: f32 = C1 + 1.0;
                let u = t - 1.0;
                1.0 + C3 * u * u * u + C1 * u * u
            }
            Self::EaseOutElastic => {
                if t <= 0.0 {
                    0.0
                } else if t >= 1.0 {
                    1.0
                } else {
                    let c4 = std::f32::consts::TAU / 3.0;
                    2.0_f32.powf(-10.0 * t) * ((t * 10.0 - 0.75) * c4).sin() + 1.0
                }
            }
            Self::EaseOutBounce => {
                const N1: f32 = 7.5625;
                const D1: f32 = 2.75;
                if t < 1.0 / D1 {
                    N1 * t * t
                } else if t < 2.0 / D1 {
                    let x = t - 1.5 / D1;
                    N1 * x * x + 0.75
                } else if t < 2.5 / D1 {
                    let x = t - 2.25 / D1;
                    N1 * x * x + 0.9375
                } else {
                    let x = t - 2.625 / D1;
                    N1 * x * x + 0.984375
                }
            }
        }
    }
}

/// High-level authorable entrance/exit motion preset selectable in MCBOX UI Studio.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum UiMotionPreset {
    #[default]
    None,
    FadePop,
    SlideUpSpring,
    CardFlipStagger,
    BouncePunch,
    SlideLeftBanner,
    GlowPulse,
}

impl UiMotionPreset {
    pub const ALL: [Self; 7] = [
        Self::None,
        Self::FadePop,
        Self::SlideUpSpring,
        Self::CardFlipStagger,
        Self::BouncePunch,
        Self::SlideLeftBanner,
        Self::GlowPulse,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::None => "None (Static)",
            Self::FadePop => "Fade & Scale Pop",
            Self::SlideUpSpring => "Slide Up Spring",
            Self::CardFlipStagger => "3D Card Flip Stagger",
            Self::BouncePunch => "Bounce Punch",
            Self::SlideLeftBanner => "Slide-In Banner",
            Self::GlowPulse => "Breathing Glow Pulse",
        }
    }
}

/// Lifecycle phase of a reactive UI widget.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum UiAnimPhase {
    #[default]
    Entering,
    Idle,
    Hovered,
    Pressed,
    Selected,
    Exiting,
    Dismissed,
}

fn default_enter_duration() -> f32 {
    0.26
}
fn default_exit_duration() -> f32 {
    0.22
}
fn default_select_duration() -> f32 {
    0.28
}
fn default_hover_scale() -> f32 {
    1.0
}
fn default_press_scale() -> f32 {
    0.96
}
fn default_select_pop_scale() -> f32 {
    1.12
}

/// Serializable reactive animation settings attached to any [`crate::UiWidgetNode`] or game UI card.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct UiReactionConfig {
    pub enter_preset: UiMotionPreset,
    pub enter_easing: UiEasing,
    #[serde(default = "default_enter_duration")]
    pub enter_duration_s: f32,
    #[serde(default)]
    pub enter_delay_s: f32,
    #[serde(default = "default_hover_scale")]
    pub hover_scale: f32,
    #[serde(default)]
    pub hover_lift_px: f32,
    #[serde(default)]
    pub hover_sheen: bool,
    #[serde(default = "default_press_scale")]
    pub press_scale: f32,
    #[serde(default = "default_select_pop_scale")]
    pub select_pop_scale: f32,
    #[serde(default = "default_select_duration")]
    pub select_duration_s: f32,
    pub exit_preset: UiMotionPreset,
    #[serde(default = "default_exit_duration")]
    pub exit_duration_s: f32,
}

impl Default for UiReactionConfig {
    fn default() -> Self {
        Self {
            enter_preset: UiMotionPreset::None,
            enter_easing: UiEasing::EaseOutBack,
            enter_duration_s: default_enter_duration(),
            enter_delay_s: 0.0,
            hover_scale: default_hover_scale(),
            hover_lift_px: 0.0,
            hover_sheen: false,
            press_scale: default_press_scale(),
            select_pop_scale: default_select_pop_scale(),
            select_duration_s: default_select_duration(),
            exit_preset: UiMotionPreset::None,
            exit_duration_s: default_exit_duration(),
        }
    }
}

impl UiReactionConfig {
    /// Preset tailored for dynamic Megabonk / Survivors upgrade cards (staggered 3D flip-in,
    /// lifted glossy hover sheen, celebratory selection burst, soft shrink-drop exit).
    pub fn upgrade_card(stagger_idx: usize) -> Self {
        Self {
            enter_preset: UiMotionPreset::CardFlipStagger,
            enter_easing: UiEasing::EaseOutBack,
            enter_duration_s: 0.28,
            enter_delay_s: stagger_idx as f32 * 0.09,
            hover_scale: 1.075,
            hover_lift_px: 12.0,
            hover_sheen: true,
            press_scale: 0.96,
            select_pop_scale: 1.15,
            select_duration_s: 0.28,
            exit_preset: UiMotionPreset::SlideUpSpring,
            exit_duration_s: 0.22,
        }
    }

    /// Preset for punchy Minecraft stone action buttons (`REROLL`, `SKIP`, `PLAY`).
    pub fn action_button() -> Self {
        Self {
            enter_preset: UiMotionPreset::SlideUpSpring,
            enter_easing: UiEasing::EaseOutBack,
            enter_duration_s: 0.22,
            enter_delay_s: 0.14,
            hover_scale: 1.045,
            hover_lift_px: 3.5,
            hover_sheen: true,
            press_scale: 0.94,
            select_pop_scale: 1.08,
            select_duration_s: 0.18,
            exit_preset: UiMotionPreset::FadePop,
            exit_duration_s: 0.16,
        }
    }

    /// Preset for dramatic center-screen boss/wave/chest announcements.
    pub fn banner_punch() -> Self {
        Self {
            enter_preset: UiMotionPreset::BouncePunch,
            enter_easing: UiEasing::EaseOutBack,
            enter_duration_s: 0.30,
            enter_delay_s: 0.0,
            hover_scale: 1.0,
            hover_lift_px: 0.0,
            hover_sheen: false,
            press_scale: 1.0,
            select_pop_scale: 1.10,
            select_duration_s: 0.24,
            exit_preset: UiMotionPreset::FadePop,
            exit_duration_s: 0.20,
        }
    }

    /// Returns `true` when any entrance, hover, or exit animation is enabled.
    pub fn is_animated(&self) -> bool {
        self.enter_preset != UiMotionPreset::None
            || self.exit_preset != UiMotionPreset::None
            || (self.hover_scale - 1.0).abs() > 0.005
            || self.hover_lift_px.abs() > 0.5
            || self.hover_sheen
    }
}

/// Evaluated 2D reactive transform for rendering an animated UI widget in a single frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UiTransform2D {
    pub offset: Vec2,
    /// Non-uniform scale `(sx, sy)` — `sx` smoothly drives 3D card-flip illusions!
    pub scale: Vec2,
    pub alpha: f32,
    /// `0.0..=1.0` highlight glow intensity (peaks on hover & selection).
    pub glow: f32,
    /// `-0.3..=1.3` diagonal glossy sheen position across the rect when active.
    pub sheen_t: f32,
    /// `0.0..=1.0` celebratory bright white/gold flash burst on selection.
    pub flash: f32,
    pub phase: UiAnimPhase,
}

impl Default for UiTransform2D {
    fn default() -> Self {
        Self {
            offset: Vec2::ZERO,
            scale: vec2(1.0, 1.0),
            alpha: 1.0,
            glow: 0.0,
            sheen_t: -1.0,
            flash: 0.0,
            phase: UiAnimPhase::Idle,
        }
    }
}

impl UiTransform2D {
    /// Applies `offset` and center-anchored `(scale.x, scale.y)` to `base`.
    pub fn apply_to_rect(self, base: Rect) -> Rect {
        let c = base.center() + self.offset;
        let sz = vec2(
            (base.width() * self.scale.x.max(0.02)).max(2.0),
            (base.height() * self.scale.y.max(0.02)).max(2.0),
        );
        Rect::from_center_size(c, sz)
    }

    /// Multiplies `color`'s alpha channel by `self.alpha` (`0.0..=1.0`).
    pub fn apply_alpha(self, color: Color32) -> Color32 {
        let a = (f32::from(color.a()) * self.alpha.clamp(0.0, 1.0)).round() as u8;
        Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), a)
    }
}

/// Per-widget stateful spring/phase tracker managed by [`UiReactiveAnimator`].
#[derive(Clone, Debug)]
pub struct UiWidgetAnimState {
    pub age_s: f32,
    pub hover_t: f32,
    pub press_t: f32,
    pub sheen_t: f32,
    pub was_hovered: bool,
    pub select_t: f32,
    pub exit_t: f32,
    pub pulse_t: f32,
    pub phase: UiAnimPhase,
}

impl Default for UiWidgetAnimState {
    fn default() -> Self {
        Self {
            age_s: 0.0,
            hover_t: 0.0,
            press_t: 0.0,
            sheen_t: -1.0,
            was_hovered: false,
            select_t: 0.0,
            exit_t: 0.0,
            pulse_t: 0.0,
            phase: UiAnimPhase::Entering,
        }
    }
}

/// Stateful per-widget reactive animation bank supporting simultaneous cards, buttons, HUD badges,
/// and UI Studio live canvas previews.
#[derive(Clone, Debug, Default)]
pub struct UiReactiveAnimator {
    pub states: BTreeMap<String, UiWidgetAnimState>,
}

impl UiReactiveAnimator {
    pub fn new() -> Self {
        Self::default()
    }

    /// Clears all tracked widget states (triggers fresh entrance animations next frame).
    pub fn reset_all(&mut self) {
        self.states.clear();
    }

    /// Resets widgets whose key starts with `prefix` (e.g. `"levelup_card_"` on Reroll).
    pub fn reset_prefix(&mut self, prefix: &str) {
        self.states.retain(|k, _| !k.starts_with(prefix));
    }

    /// Triggers a short celebratory HUD pulse (`pulse_t = 1.0`) on a counter or badge.
    pub fn trigger_pulse(&mut self, key: &str) {
        let st = self.states.entry(key.to_string()).or_default();
        st.pulse_t = 1.0;
    }

    /// Forces a widget into `Entering` from `age_s = 0.0` (used by UI Studio live preview).
    pub fn trigger_enter(&mut self, key: &str) {
        let st = self.states.entry(key.to_string()).or_default();
        st.age_s = 0.0;
        st.select_t = 0.0;
        st.exit_t = 0.0;
        st.phase = UiAnimPhase::Entering;
    }

    /// Forces a widget into `Selected` pop state (used by UI Studio preview & card pick).
    pub fn trigger_select(&mut self, key: &str) {
        let st = self.states.entry(key.to_string()).or_default();
        st.select_t = 0.001;
        st.exit_t = 0.0;
        st.phase = UiAnimPhase::Selected;
    }

    /// Forces a widget into `Exiting` state (used by UI Studio preview & sibling fade-out).
    pub fn trigger_exit(&mut self, key: &str) {
        let st = self.states.entry(key.to_string()).or_default();
        st.exit_t = 0.001;
        st.phase = UiAnimPhase::Exiting;
    }

    /// Evaluates & advances one reactive UI widget for this frame, returning its [`UiTransform2D`].
    #[allow(clippy::too_many_arguments)]
    pub fn step_widget(
        &mut self,
        key: &str,
        dt: f32,
        hovered: bool,
        pressed: bool,
        selected: bool,
        exiting: bool,
        sibling_focused: bool,
        cfg: &UiReactionConfig,
    ) -> UiTransform2D {
        let dt = dt.clamp(0.0, 0.08);
        let st = self.states.entry(key.to_string()).or_default();
        st.age_s += dt;
        st.pulse_t = (st.pulse_t - dt * 3.8).max(0.0);

        // Smooth hover & press spring interpolation
        let hover_target = if hovered && !exiting { 1.0 } else { 0.0 };
        let press_target = if pressed && !exiting { 1.0 } else { 0.0 };
        let h_rate = (dt * 16.0).min(1.0);
        st.hover_t += (hover_target - st.hover_t) * h_rate;
        st.press_t += (press_target - st.press_t) * (dt * 22.0).min(1.0);

        if hovered && !st.was_hovered && cfg.hover_sheen {
            st.sheen_t = -0.25;
        }
        st.was_hovered = hovered;
        if st.sheen_t >= -0.3 && st.sheen_t <= 1.35 {
            st.sheen_t += dt * 2.6;
        } else {
            st.sheen_t = -1.0;
        }

        if selected {
            st.select_t = (st.select_t + dt).min(cfg.select_duration_s.max(0.05));
            st.phase = UiAnimPhase::Selected;
        } else if exiting {
            st.exit_t = (st.exit_t + dt).min(cfg.exit_duration_s.max(0.05));
            st.phase = if st.exit_t >= cfg.exit_duration_s.max(0.05) {
                UiAnimPhase::Dismissed
            } else {
                UiAnimPhase::Exiting
            };
        } else if st.age_s < cfg.enter_delay_s + cfg.enter_duration_s
            && cfg.enter_preset != UiMotionPreset::None
        {
            st.phase = UiAnimPhase::Entering;
        } else if pressed {
            st.phase = UiAnimPhase::Pressed;
        } else if hovered {
            st.phase = UiAnimPhase::Hovered;
        } else {
            st.phase = UiAnimPhase::Idle;
        }

        // 1. Base entrance transform
        let mut offset = Vec2::ZERO;
        let mut scale = vec2(1.0, 1.0);
        let mut alpha = 1.0_f32;
        let mut glow = 0.0_f32;
        let mut flash = 0.0_f32;

        if cfg.enter_preset != UiMotionPreset::None {
            let local_t = ((st.age_s - cfg.enter_delay_s) / cfg.enter_duration_s.max(0.02))
                .clamp(0.0, 1.0);
            if st.age_s < cfg.enter_delay_s {
                alpha = 0.0;
                scale = vec2(0.15, 0.72);
                offset.y = 26.0;
            } else if local_t < 1.0 {
                let e = cfg.enter_easing.eval(local_t);
                match cfg.enter_preset {
                    UiMotionPreset::None => {}
                    UiMotionPreset::FadePop => {
                        alpha = local_t.clamp(0.0, 1.0);
                        let sc = 0.72 + 0.28 * e;
                        scale = vec2(sc, sc);
                    }
                    UiMotionPreset::SlideUpSpring => {
                        alpha = (local_t * 2.2).clamp(0.0, 1.0);
                        offset.y = (1.0 - e) * 32.0;
                        let sc = 0.90 + 0.10 * e;
                        scale = vec2(sc, sc);
                    }
                    UiMotionPreset::CardFlipStagger => {
                        // Iconic Megabonk / Survivors 3D horizontal flip-in + spring bounce!
                        alpha = (local_t * 2.8).clamp(0.0, 1.0);
                        let flip_x = (0.12 + 0.88 * UiEasing::EaseOutCubic.eval(local_t)).clamp(0.08, 1.08);
                        let pop_y = 0.78 + 0.22 * e;
                        scale = vec2(flip_x * (0.92 + 0.08 * e), pop_y);
                        offset.y = (1.0 - e) * 28.0;
                        glow = (1.0 - local_t) * 0.45;
                    }
                    UiMotionPreset::BouncePunch => {
                        alpha = (local_t * 3.0).clamp(0.0, 1.0);
                        let b = UiEasing::EaseOutBounce.eval(local_t);
                        let sc = 0.55 + 0.45 * b;
                        scale = vec2(sc, sc);
                    }
                    UiMotionPreset::SlideLeftBanner => {
                        alpha = (local_t * 2.5).clamp(0.0, 1.0);
                        offset.x = -(1.0 - e) * 64.0;
                    }
                    UiMotionPreset::GlowPulse => {
                        alpha = local_t.clamp(0.0, 1.0);
                        glow = 0.35 + 0.35 * (st.age_s * 4.5).sin().abs();
                    }
                }
            } else if cfg.enter_preset == UiMotionPreset::GlowPulse {
                glow = 0.25 + 0.35 * (st.age_s * 4.2).sin().abs();
            }
        }

        // 2. Hover, press & sibling-dim reactions (when alive and not exiting)
        if !selected && !exiting && alpha > 0.05 {
            let hover_sc = 1.0 + (cfg.hover_scale - 1.0) * st.hover_t;
            let press_sc = 1.0 + (cfg.press_scale - 1.0) * st.press_t;
            let sibling_sc = if sibling_focused && !hovered { 0.965 } else { 1.0 };
            let combined = hover_sc * press_sc * sibling_sc;
            scale.x *= combined;
            scale.y *= combined;
            offset.y -= cfg.hover_lift_px * st.hover_t;
            glow = glow.max(st.hover_t * 0.85);
            if sibling_focused && !hovered {
                alpha *= 0.84;
            }
        }

        // 3. HUD counter pop pulse
        if st.pulse_t > 0.001 {
            let p_sc = 1.0 + st.pulse_t * 0.24;
            scale.x *= p_sc;
            scale.y *= p_sc;
            glow = glow.max(st.pulse_t * 0.7);
        }

        // 4. Celebratory selection confirmation burst!
        if selected {
            let sel_n = (st.select_t / cfg.select_duration_s.max(0.05)).clamp(0.0, 1.0);
            let pop = UiEasing::EaseOutBack.eval((sel_n * 1.4).min(1.0));
            let sc = 1.0 + (cfg.select_pop_scale - 1.0) * pop;
            scale = vec2(sc, sc);
            offset.y -= 14.0 * pop;
            glow = 1.0;
            flash = (1.0 - sel_n * 1.35).clamp(0.0, 1.0);
            alpha = if sel_n > 0.78 {
                (1.0 - (sel_n - 0.78) / 0.22).clamp(0.0, 1.0)
            } else {
                1.0
            };
        }

        // 5. Smooth exit / unselected sibling drop-out!
        if exiting {
            let ex_n = (st.exit_t / cfg.exit_duration_s.max(0.05)).clamp(0.0, 1.0);
            let e = UiEasing::EaseOutCubic.eval(ex_n);
            alpha *= (1.0 - e).clamp(0.0, 1.0);
            let shrink = 1.0 - 0.18 * e;
            scale.x *= shrink;
            scale.y *= shrink;
            offset.y += 24.0 * e;
        }

        UiTransform2D {
            offset,
            scale,
            alpha: alpha.clamp(0.0, 1.0),
            glow: glow.clamp(0.0, 1.0),
            sheen_t: st.sheen_t,
            flash,
            phase: st.phase,
        }
    }
}

/// Paints a crisp diagonal glossy sheen stripe sweeping across `rect` when `sheen_t` is in
/// `[-0.25, 1.25]` (zero texture required; clipped cleanly inside `rect`).
pub fn paint_sheen_sweep(painter: &Painter, rect: Rect, sheen_t: f32, alpha: f32) {
    if !(-0.25..=1.25).contains(&sheen_t) || alpha <= 0.02 || !rect.is_positive() {
        return;
    }
    let w = rect.width();
    let h = rect.height();
    let x_center = rect.min.x + sheen_t * (w + h * 0.45) - h * 0.22;
    let band = (w * 0.16).clamp(14.0, 34.0);
    let skew = h * 0.35;

    let clip_painter = painter.with_clip_rect(rect);
    let pts: Vec<Pos2> = vec![
        pos2(x_center - band * 0.5 + skew, rect.min.y),
        pos2(x_center + band * 0.5 + skew, rect.min.y),
        pos2(x_center + band * 0.5 - skew, rect.max.y),
        pos2(x_center - band * 0.5 - skew, rect.max.y),
    ];
    let sheen_alpha = (alpha * 72.0).clamp(0.0, 110.0) as u8;
    clip_painter.add(Shape::convex_polygon(
        pts,
        Color32::from_rgba_unmultiplied(255, 255, 255, sheen_alpha),
        egui::Stroke::NONE,
    ));
}

/// Paints a crisp celebratory white/gold selection flash overlay & radiating corner sparkles.
pub fn paint_select_burst(painter: &Painter, rect: Rect, flash: f32, time_s: f32) {
    if flash <= 0.01 || !rect.is_positive() {
        return;
    }
    let fa = (flash * 165.0).clamp(0.0, 210.0) as u8;
    painter.rect_filled(
        rect,
        CornerRadius::ZERO,
        Color32::from_rgba_unmultiplied(255, 250, 210, fa),
    );
    let progress = 1.0 - flash;
    let cx = rect.center().x;
    let cy = rect.center().y;
    let rx = rect.width() * 0.56;
    let ry = rect.height() * 0.54;
    for i in 0..12 {
        let ang = (i as f32 / 12.0) * std::f32::consts::TAU + time_s * 1.4;
        let dist = 0.85 + progress * 0.45;
        let px = cx + ang.cos() * rx * dist;
        let py = cy + ang.sin() * ry * dist;
        let sz = (5.0 * flash + 2.0).max(2.0);
        let col = if i % 2 == 0 {
            Color32::from_rgba_unmultiplied(255, 232, 92, (flash * 245.0) as u8)
        } else {
            Color32::from_rgba_unmultiplied(255, 255, 255, (flash * 235.0) as u8)
        };
        painter.rect_filled(
            Rect::from_center_size(pos2(px, py), vec2(sz, sz)),
            CornerRadius::ZERO,
            col,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn easings_satisfy_endpoints_and_overshoot() {
        for easing in UiEasing::ALL {
            assert!(easing.eval(0.0).abs() < 1e-4, "{easing:?} at 0");
            assert!((easing.eval(1.0) - 1.0).abs() < 1e-4, "{easing:?} at 1");
        }
        assert!(UiEasing::EaseOutBack.eval(0.65) > 1.0, "EaseOutBack overshoots");
    }

    #[test]
    fn card_stagger_enter_hover_select_and_exit_lifecycle() {
        let mut anim = UiReactiveAnimator::new();
        let cfg = UiReactionConfig::upgrade_card(1); // 0.09s stagger delay

        // Before delay: hidden & narrow flip
        let t0 = anim.step_widget("card_1", 0.02, false, false, false, false, false, &cfg);
        assert_eq!(t0.alpha, 0.0);
        assert_eq!(t0.phase, UiAnimPhase::Entering);

        // Mid flip-in (step twice so dt clamp of 0.08 advances cleanly past 0.09s delay)
        let _ = anim.step_widget("card_1", 0.07, false, false, false, false, false, &cfg);
        let t_mid = anim.step_widget("card_1", 0.07, false, false, false, false, false, &cfg);
        assert!(t_mid.alpha > 0.3, "expected alpha > 0.3, got {}", t_mid.alpha);
        assert!(t_mid.scale.x > 0.15 && t_mid.scale.x <= 1.15);

        // Fully entered + hovered
        let mut t_hov = UiTransform2D::default();
        for _ in 0..12 {
            t_hov = anim.step_widget("card_1", 0.04, true, false, false, false, false, &cfg);
        }
        assert_eq!(t_hov.phase, UiAnimPhase::Hovered);
        assert!(t_hov.scale.x > 1.04, "hover scales up: {}", t_hov.scale.x);
        assert!(t_hov.offset.y < -6.0, "hover lifts upward: {}", t_hov.offset.y);

        // Selected burst
        let t_sel = anim.step_widget("card_1", 0.08, false, false, true, false, false, &cfg);
        assert_eq!(t_sel.phase, UiAnimPhase::Selected);
        assert!(t_sel.scale.x > 1.05);
        assert!(t_sel.flash > 0.2);

        // Sibling exit (step in 0.06s increments matching real frame dt)
        let mut t_ex = UiTransform2D::default();
        for _ in 0..3 {
            t_ex = anim.step_widget("card_2", 0.06, false, false, false, true, false, &cfg);
        }
        assert!(t_ex.alpha < 0.4, "expected alpha < 0.4, got {}", t_ex.alpha);
        assert!(t_ex.offset.y > 10.0, "expected drop > 10, got {}", t_ex.offset.y);
    }

    #[test]
    fn reaction_config_serde_backwards_compatible_default() {
        let empty = serde_json::json!({});
        let cfg: UiReactionConfig = serde_json::from_value(empty).expect("default deserialize");
        assert_eq!(cfg, UiReactionConfig::default());
        assert!(!cfg.is_animated());
        assert!(UiReactionConfig::upgrade_card(0).is_animated());
    }
}
