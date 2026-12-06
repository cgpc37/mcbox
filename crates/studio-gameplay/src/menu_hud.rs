//! Modular Main Menu, custom Studio HUD overlays (Objective Tracker & Arcade Score/Coins/Speed),
//! cinematic title cards, NarrativeCraft world-space typewriter speech bubbles,
//! and interaction prompts rendered over real Horizon (`horizon-client`).

use crate::controller_modes::{LaneRunnerConfig, PlayerControllerMode};
use crate::panels::ACCENT_GREEN;
use egui::{
    Align2, Color32, CornerRadius, FontId, Painter, Pos2, Rect, Sense, Shape, Stroke, StrokeKind,
    Ui, Vec2,
};
use glam::Vec3;
use serde::{Deserialize, Serialize};

/// Key used inside `Sequence.extensions` when persisting [`ExperienceUiConfig`].
pub const EXTENSION_KEY: &str = "ui_config";

/// Visual theme for the experience's Main Menu overlay.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum MenuStyle {
    #[default]
    VanillaMinecraft,
    CinematicDark,
    ArcadeNeon,
}

impl MenuStyle {
    pub const ALL: [Self; 3] = [Self::VanillaMinecraft, Self::CinematicDark, Self::ArcadeNeon];

    pub fn label(self) -> &'static str {
        match self {
            Self::VanillaMinecraft => "Vanilla Minecraft",
            Self::CinematicDark => "Cinematic Dark",
            Self::ArcadeNeon => "Arcade Neon",
        }
    }
}

/// Action dispatched when the player clicks a Main Menu button.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "value")]
pub enum MenuButtonAction {
    StartExperience,
    Resume,
    OpenOptions,
    FireLogicEvent(String),
    QuitToEditor,
}

impl MenuButtonAction {
    pub fn label(&self) -> &'static str {
        match self {
            Self::StartExperience => "Start Experience",
            Self::Resume => "Resume",
            Self::OpenOptions => "Open Options",
            Self::FireLogicEvent(_) => "Fire Logic Event",
            Self::QuitToEditor => "Quit to Editor",
        }
    }
}

/// Single customizable button in [`MainMenuConfig`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MenuButtonDef {
    pub label: String,
    pub action: MenuButtonAction,
}

fn default_menu_title() -> String {
    "MC RUST STUDIO".to_string()
}

fn default_bg_cam_pos() -> [f32; 3] {
    [12.0, 7.0, 14.0]
}

fn default_bg_cam_target() -> [f32; 3] {
    [0.0, 2.0, 0.0]
}

fn default_menu_buttons() -> Vec<MenuButtonDef> {
    vec![
        MenuButtonDef {
            label: "Play Experience".to_string(),
            action: MenuButtonAction::StartExperience,
        },
        MenuButtonDef {
            label: "Options".to_string(),
            action: MenuButtonAction::OpenOptions,
        },
        MenuButtonDef {
            label: "Quit to Editor".to_string(),
            action: MenuButtonAction::QuitToEditor,
        },
    ]
}

/// Customizable Main Menu configuration persisted per experience.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MainMenuConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "default_menu_title")]
    pub title: String,
    #[serde(default)]
    pub subtitle: String,
    #[serde(default = "default_bg_cam_pos")]
    pub bg_camera_pos: [f32; 3],
    #[serde(default = "default_bg_cam_target")]
    pub bg_camera_target: [f32; 3],
    #[serde(default)]
    pub theme: MenuStyle,
    #[serde(default = "default_menu_buttons")]
    pub buttons: Vec<MenuButtonDef>,
}

impl Default for MainMenuConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            title: default_menu_title(),
            subtitle: "Powered by Horizon & MC Rust Studio".to_string(),
            bg_camera_pos: default_bg_cam_pos(),
            bg_camera_target: default_bg_cam_target(),
            theme: MenuStyle::VanillaMinecraft,
            buttons: default_menu_buttons(),
        }
    }
}

fn default_true() -> bool {
    true
}

fn default_score_label() -> String {
    "SCORE".to_string()
}

/// Configuration for Studio custom HUD overlays (Objective Tracker + Arcade Score/Coins/Speed).
///
/// Vanilla Minecraft HUD layers (hotbar, hearts, hunger, crosshair, etc.) are painted natively
/// by Horizon and individually toggled through [`crate::overrides::EngineOverrides`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HudLayoutConfig {
    #[serde(default = "default_true")]
    pub show_objective: bool,
    #[serde(default)]
    pub show_score_counter: bool,
    #[serde(default)]
    pub objective_text: String,
    #[serde(default = "default_score_label")]
    pub score_label: String,
    #[serde(default)]
    pub score_value: u32,
    #[serde(default)]
    pub coins_value: u32,
    #[serde(default)]
    pub speed_value: f32,
}

impl Default for HudLayoutConfig {
    fn default() -> Self {
        Self {
            show_objective: true,
            show_score_counter: false,
            objective_text: String::new(),
            score_label: default_score_label(),
            score_value: 0,
            coins_value: 0,
            speed_value: 0.0,
        }
    }
}

/// Full-screen cinematic title card + screen fade state.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TitleCardState {
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub subtitle: String,
    #[serde(default)]
    pub remaining: f32,
    #[serde(default)]
    pub total: f32,
    #[serde(default)]
    pub fade_black: f32,
}

impl TitleCardState {
    pub fn show(title: impl Into<String>, subtitle: impl Into<String>, seconds: f32) -> Self {
        let dur = seconds.max(0.2);
        Self {
            title: title.into(),
            subtitle: subtitle.into(),
            remaining: dur,
            total: dur,
            fade_black: 0.0,
        }
    }

    pub fn step(&mut self, dt: f32) {
        let dt = dt.max(0.0);
        if self.remaining > 0.0 {
            self.remaining = (self.remaining - dt).max(0.0);
        }
    }

    pub fn is_active(&self) -> bool {
        self.remaining > 0.0 || self.fade_black > 0.001
    }
}

/// World-space NarrativeCraft typewriter speech bubble state.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SpeechBubbleState {
    pub speaker: String,
    pub full_text: String,
    #[serde(default)]
    pub revealed_chars: f32,
    #[serde(default = "default_chars_per_sec")]
    pub chars_per_sec: f32,
    #[serde(default)]
    pub world_pos: Vec3,
    #[serde(default)]
    pub remaining: f32,
    #[serde(default)]
    pub waiting_advance: bool,
}

fn default_chars_per_sec() -> f32 {
    36.0
}

impl Default for SpeechBubbleState {
    fn default() -> Self {
        Self::new("Chloe", "", Vec3::ZERO, 3.5)
    }
}

impl SpeechBubbleState {
    pub fn new(
        speaker: impl Into<String>,
        text: impl Into<String>,
        world_pos: Vec3,
        duration: f32,
    ) -> Self {
        Self {
            speaker: speaker.into(),
            full_text: text.into(),
            revealed_chars: 0.0,
            chars_per_sec: default_chars_per_sec(),
            world_pos,
            remaining: duration.max(0.5),
            waiting_advance: false,
        }
    }

    /// Advances the typewriter reveal by `dt` seconds.
    ///
    /// Returns `true` whenever at least one new character was revealed this tick so the host can
    /// play a subtle typewriter blip cue.
    pub fn step(&mut self, dt: f32) -> bool {
        let dt = dt.max(0.0);
        if dt <= 0.0 {
            return false;
        }
        let total = self.full_text.chars().count();
        let prev_shown = (self.revealed_chars.floor() as usize).min(total);
        if prev_shown < total {
            let speed = self.chars_per_sec.max(1.0);
            self.revealed_chars = (self.revealed_chars + speed * dt).min(total as f32);
            let now_shown = (self.revealed_chars.floor() as usize).min(total);
            if now_shown >= total {
                self.waiting_advance = true;
            }
            now_shown > prev_shown
        } else {
            self.waiting_advance = true;
            self.remaining = (self.remaining - dt).max(0.0);
            false
        }
    }

    /// Returns the currently revealed prefix of [`Self::full_text`] (Unicode-safe).
    pub fn visible_text(&self) -> String {
        let count = self.revealed_chars.floor().max(0.0) as usize;
        self.full_text.chars().take(count).collect()
    }

    /// Immediately reveals the entire speech bubble text.
    pub fn skip_reveal(&mut self) {
        self.revealed_chars = self.full_text.chars().count() as f32;
        self.waiting_advance = true;
    }

    pub fn is_fully_revealed(&self) -> bool {
        (self.revealed_chars.floor() as usize) >= self.full_text.chars().count()
    }

    pub fn is_expired(&self) -> bool {
        self.is_fully_revealed() && self.remaining <= 0.0
    }
}

/// Top-level modular UI & controller configuration persisted in `Sequence.extensions["ui_config"]`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ExperienceUiConfig {
    #[serde(default)]
    pub main_menu: MainMenuConfig,
    #[serde(default)]
    pub hud: HudLayoutConfig,
    #[serde(default)]
    pub player_mode: PlayerControllerMode,
    #[serde(default)]
    pub lane_runner: LaneRunnerConfig,
}

impl ExperienceUiConfig {
    /// Serializes this configuration to `serde_json::Value` for `Sequence.extensions["ui_config"]`.
    pub fn to_value(&self) -> serde_json::Value {
        serde_json::to_value(self).unwrap_or(serde_json::Value::Null)
    }

    /// Deserializes from `Sequence.extensions["ui_config"]`.
    pub fn from_value(value: &serde_json::Value) -> Result<Self, serde_json::Error> {
        serde_json::from_value(value.clone())
    }
}

/// Draws Studio's custom HUD overlays (NarrativeCraft top-left Objective Tracker and
/// Arcade Score / Coins / Speed counter) cleanly on top of real Horizon (`gui_render_post`).
pub fn draw_custom_hud_overlay(painter: &Painter, rect: Rect, layout: &HudLayoutConfig) {
    if layout.show_objective && !layout.objective_text.trim().is_empty() {
        draw_objective_tracker(painter, rect, &layout.objective_text);
    }

    if layout.show_score_counter {
        draw_arcade_score_hud(painter, rect, layout);
    }
}

fn draw_objective_tracker(painter: &Painter, rect: Rect, objective: &str) {
    let max_w = (rect.width() * 0.32).clamp(180.0, 320.0);
    let body_galley = painter.layout(
        objective.to_string(),
        FontId::proportional(13.5),
        Color32::WHITE,
        max_w - 26.0,
    );
    let box_w = (body_galley.size().x + 28.0).max(150.0);
    let box_h = body_galley.size().y + 30.0;
    let box_rect = Rect::from_min_size(
        Pos2::new(rect.left() + 16.0, rect.top() + 16.0),
        Vec2::new(box_w, box_h),
    );

    painter.rect_filled(
        box_rect,
        CornerRadius::same(4),
        Color32::from_rgba_unmultiplied(10, 12, 16, 205),
    );
    painter.rect_stroke(
        box_rect,
        CornerRadius::same(4),
        Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 36)),
        StrokeKind::Inside,
    );
    let bar = Rect::from_min_size(box_rect.min, Vec2::new(3.5, box_h));
    painter.rect_filled(
        bar,
        CornerRadius {
            nw: 4,
            sw: 4,
            ne: 0,
            se: 0,
        },
        ACCENT_GREEN,
    );

    painter.text(
        Pos2::new(box_rect.left() + 12.0, box_rect.top() + 6.0),
        Align2::LEFT_TOP,
        "OBJECTIVE",
        FontId::monospace(9.5),
        Color32::from_rgb(142, 224, 114),
    );
    painter.galley(
        Pos2::new(box_rect.left() + 12.0, box_rect.top() + 21.0),
        body_galley,
        Color32::WHITE,
    );
}

fn draw_arcade_score_hud(painter: &Painter, rect: Rect, layout: &HudLayoutConfig) {
    let score_label = if layout.score_label.trim().is_empty() {
        "SCORE"
    } else {
        layout.score_label.as_str()
    };
    let box_w = 196.0;
    let has_speed = layout.speed_value > 0.05;
    let box_h = if has_speed { 78.0 } else { 58.0 };
    let box_rect = Rect::from_min_size(
        Pos2::new(rect.right() - box_w - 16.0, rect.top() + 16.0),
        Vec2::new(box_w, box_h),
    );

    painter.rect_filled(
        box_rect,
        CornerRadius::same(8),
        Color32::from_rgba_unmultiplied(14, 16, 28, 215),
    );
    painter.rect_stroke(
        box_rect,
        CornerRadius::same(8),
        Stroke::new(1.4, Color32::from_rgb(84, 218, 255)),
        StrokeKind::Inside,
    );

    // Score row
    painter.text(
        Pos2::new(box_rect.left() + 12.0, box_rect.top() + 11.0),
        Align2::LEFT_TOP,
        score_label,
        FontId::monospace(10.5),
        Color32::from_rgb(138, 224, 255),
    );
    painter.text(
        Pos2::new(box_rect.right() - 12.0, box_rect.top() + 7.0),
        Align2::RIGHT_TOP,
        format!("{:06}", layout.score_value),
        FontId::monospace(18.0),
        Color32::WHITE,
    );

    // Coins row
    let coin_y = box_rect.top() + 38.0;
    painter.circle_filled(
        Pos2::new(box_rect.left() + 18.0, coin_y + 5.0),
        5.5,
        Color32::from_rgb(246, 200, 56),
    );
    painter.circle_stroke(
        Pos2::new(box_rect.left() + 18.0, coin_y + 5.0),
        5.5,
        Stroke::new(1.1, Color32::from_rgb(154, 108, 20)),
    );
    painter.text(
        Pos2::new(box_rect.left() + 29.0, coin_y),
        Align2::LEFT_TOP,
        "COINS",
        FontId::monospace(10.5),
        Color32::from_rgb(246, 210, 92),
    );
    painter.text(
        Pos2::new(box_rect.right() - 12.0, coin_y - 2.0),
        Align2::RIGHT_TOP,
        format!("{}", layout.coins_value),
        FontId::monospace(14.5),
        Color32::from_rgb(255, 228, 118),
    );

    if has_speed {
        let spd_y = box_rect.top() + 58.0;
        painter.text(
            Pos2::new(box_rect.left() + 12.0, spd_y),
            Align2::LEFT_TOP,
            "SPEED",
            FontId::monospace(9.5),
            Color32::from_rgb(168, 178, 198),
        );
        painter.text(
            Pos2::new(box_rect.right() - 12.0, spd_y),
            Align2::RIGHT_TOP,
            format!("{:.1} m/s", layout.speed_value),
            FontId::monospace(11.0),
            Color32::from_rgb(122, 242, 168),
        );
    }
}

/// Draws the interactive Main Menu overlay inside `rect`.
///
/// Returns `Some(MenuButtonAction)` on the frame a button is clicked.
pub fn draw_main_menu_overlay(
    ui: &mut Ui,
    rect: Rect,
    cfg: &MainMenuConfig,
) -> Option<MenuButtonAction> {
    let painter = ui.painter().with_clip_rect(rect);

    // 1. Backdrop tint / atmospheric scrim over live 3D camera
    let (scrim_top, scrim_bot, title_col, sub_col, accent_col) = match cfg.theme {
        MenuStyle::VanillaMinecraft => (
            Color32::from_rgba_unmultiplied(12, 16, 22, 140),
            Color32::from_rgba_unmultiplied(8, 10, 14, 185),
            Color32::from_rgb(245, 246, 248),
            Color32::from_rgb(255, 232, 76),
            Color32::from_rgb(91, 194, 54),
        ),
        MenuStyle::CinematicDark => (
            Color32::from_rgba_unmultiplied(6, 7, 10, 200),
            Color32::from_rgba_unmultiplied(4, 5, 8, 235),
            Color32::from_rgb(242, 238, 230),
            Color32::from_rgb(176, 174, 170),
            Color32::from_rgb(218, 186, 128),
        ),
        MenuStyle::ArcadeNeon => (
            Color32::from_rgba_unmultiplied(12, 10, 32, 175),
            Color32::from_rgba_unmultiplied(8, 6, 24, 215),
            Color32::from_rgb(92, 242, 255),
            Color32::from_rgb(255, 212, 68),
            Color32::from_rgb(255, 76, 196),
        ),
    };

    // Subtle 2-band vertical vignette
    let mid_y = rect.center().y;
    painter.rect_filled(
        Rect::from_min_max(rect.min, Pos2::new(rect.right(), mid_y)),
        CornerRadius::ZERO,
        scrim_top,
    );
    painter.rect_filled(
        Rect::from_min_max(Pos2::new(rect.left(), mid_y), rect.max),
        CornerRadius::ZERO,
        scrim_bot,
    );

    // 2. Title & subtitle block
    let title_y = rect.top() + (rect.height() * 0.24).clamp(56.0, 170.0);
    let title_size = (rect.width() * 0.044).clamp(24.0, 48.0);
    let title_font = match cfg.theme {
        MenuStyle::VanillaMinecraft => FontId::monospace(title_size),
        MenuStyle::CinematicDark | MenuStyle::ArcadeNeon => FontId::proportional(title_size),
    };
    let display_title = if cfg.title.trim().is_empty() {
        "MC RUST STUDIO".to_string()
    } else if cfg.theme == MenuStyle::CinematicDark {
        cfg.title.to_uppercase()
    } else {
        cfg.title.clone()
    };

    let shadow_off = match cfg.theme {
        MenuStyle::VanillaMinecraft => Vec2::new(3.0, 3.0),
        MenuStyle::CinematicDark => Vec2::new(0.0, 2.5),
        MenuStyle::ArcadeNeon => Vec2::new(2.0, 2.0),
    };
    if cfg.theme == MenuStyle::ArcadeNeon {
        painter.text(
            Pos2::new(rect.center().x, title_y) + Vec2::new(-1.5, 0.0),
            Align2::CENTER_CENTER,
            &display_title,
            title_font.clone(),
            Color32::from_rgba_unmultiplied(255, 64, 185, 160),
        );
    }
    painter.text(
        Pos2::new(rect.center().x, title_y) + shadow_off,
        Align2::CENTER_CENTER,
        &display_title,
        title_font.clone(),
        Color32::from_black_alpha(220),
    );
    painter.text(
        Pos2::new(rect.center().x, title_y),
        Align2::CENTER_CENTER,
        &display_title,
        title_font,
        title_col,
    );

    if cfg.theme == MenuStyle::CinematicDark {
        let half_rule = (rect.width() * 0.14).clamp(70.0, 180.0);
        let rule_y = title_y + title_size * 0.65;
        painter.line_segment(
            [
                Pos2::new(rect.center().x - half_rule, rule_y),
                Pos2::new(rect.center().x + half_rule, rule_y),
            ],
            Stroke::new(
                1.2,
                Color32::from_rgba_unmultiplied(accent_col.r(), accent_col.g(), accent_col.b(), 170),
            ),
        );
    }

    if !cfg.subtitle.trim().is_empty() {
        let sub_y = title_y + title_size * 0.92;
        let sub_font = FontId::proportional((title_size * 0.38).clamp(13.0, 19.0));
        painter.text(
            Pos2::new(rect.center().x + 1.5, sub_y + 1.5),
            Align2::CENTER_CENTER,
            &cfg.subtitle,
            sub_font.clone(),
            Color32::from_black_alpha(200),
        );
        painter.text(
            Pos2::new(rect.center().x, sub_y),
            Align2::CENTER_CENTER,
            &cfg.subtitle,
            sub_font,
            sub_col,
        );
    }

    // 3. Button column
    let btn_w = (rect.width() * 0.34).clamp(210.0, 340.0);
    let btn_h = match cfg.theme {
        MenuStyle::VanillaMinecraft => 38.0,
        MenuStyle::CinematicDark => 36.0,
        MenuStyle::ArcadeNeon => 42.0,
    };
    let btn_gap = 12.0;
    let total_h = cfg.buttons.len() as f32 * btn_h
        + cfg.buttons.len().saturating_sub(1) as f32 * btn_gap;
    let start_y = (rect.center().y - total_h * 0.32).max(title_y + title_size + 36.0);

    let mut triggered_action: Option<MenuButtonAction> = None;

    for (idx, btn) in cfg.buttons.iter().enumerate() {
        let by = start_y + idx as f32 * (btn_h + btn_gap);
        let btn_rect = Rect::from_min_size(
            Pos2::new(rect.center().x - btn_w * 0.5, by),
            Vec2::new(btn_w, btn_h),
        );
        let id = ui.scope_id().with(("main_menu_btn", idx, &btn.label));
        let resp = ui.interact(btn_rect, id, Sense::click());
        let hovered = resp.hovered();

        match cfg.theme {
            MenuStyle::VanillaMinecraft => {
                // Authentic beveled Minecraft stone button
                let fill = if hovered {
                    Color32::from_rgb(122, 134, 174)
                } else {
                    Color32::from_rgb(112, 112, 112)
                };
                let hi = if hovered {
                    Color32::from_rgb(174, 188, 230)
                } else {
                    Color32::from_rgb(168, 168, 168)
                };
                let lo = if hovered {
                    Color32::from_rgb(66, 74, 108)
                } else {
                    Color32::from_rgb(64, 64, 64)
                };
                painter.rect_filled(btn_rect, CornerRadius::ZERO, fill);
                painter.line_segment(
                    [
                        Pos2::new(btn_rect.left() + 1.5, btn_rect.top() + 1.5),
                        Pos2::new(btn_rect.right() - 1.5, btn_rect.top() + 1.5),
                    ],
                    Stroke::new(2.0, hi),
                );
                painter.line_segment(
                    [
                        Pos2::new(btn_rect.left() + 1.5, btn_rect.top() + 1.5),
                        Pos2::new(btn_rect.left() + 1.5, btn_rect.bottom() - 1.5),
                    ],
                    Stroke::new(2.0, hi),
                );
                painter.line_segment(
                    [
                        Pos2::new(btn_rect.left() + 1.5, btn_rect.bottom() - 1.5),
                        Pos2::new(btn_rect.right() - 1.5, btn_rect.bottom() - 1.5),
                    ],
                    Stroke::new(2.5, lo),
                );
                painter.line_segment(
                    [
                        Pos2::new(btn_rect.right() - 1.5, btn_rect.top() + 1.5),
                        Pos2::new(btn_rect.right() - 1.5, btn_rect.bottom() - 1.5),
                    ],
                    Stroke::new(2.5, lo),
                );
                painter.rect_stroke(
                    btn_rect,
                    CornerRadius::ZERO,
                    Stroke::new(
                        1.5,
                        if hovered {
                            Color32::WHITE
                        } else {
                            Color32::from_rgb(16, 16, 16)
                        },
                    ),
                    StrokeKind::Outside,
                );
                let text_col = if hovered {
                    Color32::from_rgb(255, 255, 160)
                } else {
                    Color32::from_rgb(242, 242, 242)
                };
                let font = FontId::monospace(15.0);
                painter.text(
                    btn_rect.center() + Vec2::new(1.5, 1.5),
                    Align2::CENTER_CENTER,
                    &btn.label,
                    font.clone(),
                    Color32::from_rgb(42, 42, 42),
                );
                painter.text(
                    btn_rect.center(),
                    Align2::CENTER_CENTER,
                    &btn.label,
                    font,
                    text_col,
                );
            }
            MenuStyle::CinematicDark => {
                let fill = if hovered {
                    Color32::from_rgba_unmultiplied(44, 42, 38, 225)
                } else {
                    Color32::from_rgba_unmultiplied(16, 17, 20, 200)
                };
                let stroke = if hovered {
                    Stroke::new(1.3, accent_col)
                } else {
                    Stroke::new(1.0, Color32::from_rgba_unmultiplied(120, 122, 130, 120))
                };
                painter.rect_filled(btn_rect, CornerRadius::same(3), fill);
                painter.rect_stroke(btn_rect, CornerRadius::same(3), stroke, StrokeKind::Inside);
                painter.text(
                    btn_rect.center(),
                    Align2::CENTER_CENTER,
                    btn.label.to_uppercase(),
                    FontId::proportional(14.0),
                    if hovered {
                        Color32::WHITE
                    } else {
                        Color32::from_rgb(218, 216, 212)
                    },
                );
            }
            MenuStyle::ArcadeNeon => {
                let fill = if hovered {
                    Color32::from_rgba_unmultiplied(36, 24, 78, 235)
                } else {
                    Color32::from_rgba_unmultiplied(18, 14, 46, 215)
                };
                let border_col = if hovered {
                    Color32::from_rgb(255, 212, 68)
                } else {
                    Color32::from_rgb(86, 232, 255)
                };
                if hovered {
                    painter.rect_stroke(
                        btn_rect.expand(2.0),
                        CornerRadius::same(8),
                        Stroke::new(3.0, Color32::from_rgba_unmultiplied(255, 76, 196, 110)),
                        StrokeKind::Outside,
                    );
                }
                painter.rect_filled(btn_rect, CornerRadius::same(7), fill);
                painter.rect_stroke(
                    btn_rect,
                    CornerRadius::same(7),
                    Stroke::new(1.8, border_col),
                    StrokeKind::Inside,
                );
                painter.text(
                    btn_rect.center(),
                    Align2::CENTER_CENTER,
                    &btn.label,
                    FontId::proportional(16.0),
                    if hovered {
                        Color32::from_rgb(255, 240, 140)
                    } else {
                        Color32::WHITE
                    },
                );
            }
        }

        if resp.clicked() {
            triggered_action = Some(btn.action.clone());
        }
    }

    triggered_action
}

/// Draws cinematic fade-to-black and centered chapter/title card overlays inside `rect`.
pub fn draw_title_card_overlay(ui: &mut Ui, rect: Rect, card: &TitleCardState) {
    let painter = ui.painter().with_clip_rect(rect);

    let black_alpha = (card.fade_black.clamp(0.0, 1.0) * 255.0).round() as u8;
    if black_alpha > 0 {
        painter.rect_filled(
            rect,
            CornerRadius::ZERO,
            Color32::from_rgba_unmultiplied(0, 0, 0, black_alpha),
        );
    }

    if card.remaining <= 0.0 || card.title.trim().is_empty() {
        return;
    }

    let total = card.total.max(0.2);
    let elapsed = (total - card.remaining).clamp(0.0, total);
    let fade_in = (elapsed / (total * 0.18).min(0.6)).clamp(0.0, 1.0);
    let fade_out = (card.remaining / (total * 0.24).min(0.8)).clamp(0.0, 1.0);
    let alpha = fade_in.min(fade_out);
    let a = (alpha * 255.0).round() as u8;
    if a == 0 {
        return;
    }

    let band_h = 112.0;
    let band = Rect::from_center_size(rect.center(), Vec2::new(rect.width(), band_h));
    painter.rect_filled(
        band,
        CornerRadius::ZERO,
        Color32::from_rgba_unmultiplied(6, 8, 12, (alpha * 155.0).round() as u8),
    );

    let title_font = FontId::proportional((rect.width() * 0.036).clamp(24.0, 42.0));
    let sub_font = FontId::proportional((rect.width() * 0.017).clamp(13.0, 20.0));
    let center = rect.center();
    let title_pos = Pos2::new(center.x, center.y - 12.0);

    painter.text(
        title_pos + Vec2::new(2.0, 2.0),
        Align2::CENTER_CENTER,
        &card.title,
        title_font.clone(),
        Color32::from_rgba_unmultiplied(0, 0, 0, (alpha * 210.0).round() as u8),
    );
    painter.text(
        title_pos,
        Align2::CENTER_CENTER,
        &card.title,
        title_font,
        Color32::from_rgba_unmultiplied(248, 246, 240, a),
    );

    let rule_w = (rect.width() * 0.16).clamp(80.0, 200.0);
    let rule_y = center.y + 16.0;
    painter.line_segment(
        [
            Pos2::new(center.x - rule_w, rule_y),
            Pos2::new(center.x + rule_w, rule_y),
        ],
        Stroke::new(
            1.2,
            Color32::from_rgba_unmultiplied(218, 196, 146, (alpha * 190.0).round() as u8),
        ),
    );

    if !card.subtitle.trim().is_empty() {
        let sub_pos = Pos2::new(center.x, center.y + 34.0);
        painter.text(
            sub_pos + Vec2::new(1.0, 1.0),
            Align2::CENTER_CENTER,
            &card.subtitle,
            sub_font.clone(),
            Color32::from_rgba_unmultiplied(0, 0, 0, (alpha * 180.0).round() as u8),
        );
        painter.text(
            sub_pos,
            Align2::CENTER_CENTER,
            &card.subtitle,
            sub_font,
            Color32::from_rgba_unmultiplied(208, 212, 222, a),
        );
    }
}

/// Draws a NarrativeCraft-style world-space typewriter speech bubble anchored above a character
/// (or centered in the lower third if `screen_anchor` is `None`).
pub fn draw_world_speech_bubble(
    ui: &mut Ui,
    rect: Rect,
    bubble: &SpeechBubbleState,
    screen_anchor: Option<Pos2>,
) {
    let visible = bubble.visible_text();
    if visible.is_empty() && bubble.full_text.is_empty() {
        return;
    }

    let painter = ui.painter().with_clip_rect(rect);
    let max_text_w = (rect.width() * 0.34).clamp(180.0, 340.0);
    let font = FontId::monospace(14.0);
    let display_text = if visible.is_empty() {
        " ".to_string()
    } else {
        visible
    };

    let measure_text = if bubble.full_text.is_empty() {
        display_text.as_str()
    } else {
        bubble.full_text.as_str()
    };
    let full_galley = painter.layout(
        measure_text.to_string(),
        font.clone(),
        Color32::WHITE,
        max_text_w,
    );
    let visible_galley = painter.layout(display_text, font, Color32::WHITE, max_text_w);

    let pad_x = 13.0;
    let pad_y = 10.0;
    let speaker_h = if bubble.speaker.trim().is_empty() {
        0.0
    } else {
        15.0
    };
    let box_w = (full_galley.size().x + pad_x * 2.0 + 10.0).max(110.0);
    let box_h = full_galley.size().y + pad_y * 2.0 + speaker_h;

    let anchor = screen_anchor
        .unwrap_or_else(|| Pos2::new(rect.center().x, rect.bottom() - 120.0));

    let margin = 16.0;
    let raw_left = anchor.x - box_w * 0.5;
    let raw_top = anchor.y - box_h - 18.0;
    let clamped_left = raw_left.clamp(
        rect.left() + margin,
        (rect.right() - box_w - margin).max(rect.left() + margin),
    );
    let clamped_top = raw_top.clamp(
        rect.top() + margin,
        (rect.bottom() - box_h - margin - 12.0).max(rect.top() + margin),
    );
    let box_rect = Rect::from_min_size(Pos2::new(clamped_left, clamped_top), Vec2::new(box_w, box_h));

    let bg = Color32::from_rgba_unmultiplied(6, 7, 10, 232);
    let border = Color32::from_rgba_unmultiplied(255, 255, 255, 34);

    painter.rect_filled(box_rect, CornerRadius::same(2), bg);
    painter.rect_stroke(
        box_rect,
        CornerRadius::same(2),
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );

    let tail_x = anchor
        .x
        .clamp(box_rect.left() + 18.0, box_rect.right() - 18.0);
    let tail_pts = vec![
        Pos2::new(tail_x - 6.0, box_rect.bottom() - 0.5),
        Pos2::new(tail_x + 6.0, box_rect.bottom() - 0.5),
        Pos2::new(tail_x, box_rect.bottom() + 9.0),
    ];
    painter.add(Shape::convex_polygon(tail_pts, bg, Stroke::NONE));

    let mut text_top = box_rect.top() + pad_y;
    if !bubble.speaker.trim().is_empty() {
        painter.text(
            Pos2::new(box_rect.left() + pad_x, box_rect.top() + 7.0),
            Align2::LEFT_TOP,
            &bubble.speaker,
            FontId::monospace(10.5),
            Color32::from_rgb(176, 198, 224),
        );
        text_top += speaker_h;
    }

    painter.galley(
        Pos2::new(box_rect.left() + pad_x, text_top),
        visible_galley,
        Color32::WHITE,
    );

    if bubble.waiting_advance {
        let rx = box_rect.right() - 8.0;
        let by = box_rect.bottom() - 7.0;
        let tri = vec![
            Pos2::new(rx - 5.5, by - 3.8),
            Pos2::new(rx + 1.0, by),
            Pos2::new(rx - 5.5, by + 3.8),
        ];
        painter.add(Shape::convex_polygon(tri, Color32::WHITE, Stroke::NONE));
    }
}

/// Draws a floating world interaction prompt pill (e.g. `[E] Talk to Chloe`) centered above the hotbar.
pub fn draw_interaction_prompt(ui: &mut Ui, rect: Rect, label: &str) {
    if label.trim().is_empty() {
        return;
    }
    let painter = ui.painter().with_clip_rect(rect);

    let (key_badge, action_text) = if let Some(rest) = label.trim().strip_prefix('[')
        && let Some((k, tail)) = rest.split_once(']')
    {
        (k.trim(), tail.trim())
    } else {
        ("E", label.trim())
    };

    let font = FontId::proportional(14.0);
    let key_font = FontId::monospace(12.5);
    let action_galley = painter.layout_no_wrap(action_text.to_string(), font, Color32::WHITE);
    let key_galley = painter.layout_no_wrap(key_badge.to_string(), key_font, Color32::BLACK);

    let key_w = (key_galley.size().x + 12.0).max(24.0);
    let key_h = 22.0;
    let pill_w = key_w + action_galley.size().x + 28.0;
    let pill_h = 34.0;
    let pill_center = Pos2::new(rect.center().x, rect.bottom() - 122.0);
    let pill_rect = Rect::from_center_size(pill_center, Vec2::new(pill_w, pill_h));

    painter.rect_filled(
        pill_rect,
        CornerRadius::same(7),
        Color32::from_rgba_unmultiplied(12, 14, 19, 224),
    );
    painter.rect_stroke(
        pill_rect,
        CornerRadius::same(7),
        Stroke::new(1.2, Color32::from_rgba_unmultiplied(91, 194, 54, 210)),
        StrokeKind::Inside,
    );

    let key_rect = Rect::from_min_size(
        Pos2::new(pill_rect.left() + 8.0, pill_rect.center().y - key_h * 0.5),
        Vec2::new(key_w, key_h),
    );
    painter.rect_filled(
        key_rect,
        CornerRadius::same(4),
        Color32::from_rgb(236, 240, 246),
    );
    painter.rect_stroke(
        key_rect,
        CornerRadius::same(4),
        Stroke::new(1.0, Color32::from_rgb(90, 96, 110)),
        StrokeKind::Inside,
    );
    painter.galley(
        Pos2::new(
            key_rect.center().x - key_galley.size().x * 0.5,
            key_rect.center().y - key_galley.size().y * 0.5,
        ),
        key_galley,
        Color32::from_rgb(18, 20, 24),
    );

    painter.galley(
        Pos2::new(
            key_rect.right() + 9.0,
            pill_rect.center().y - action_galley.size().y * 0.5,
        ),
        action_galley,
        Color32::WHITE,
    );
}
