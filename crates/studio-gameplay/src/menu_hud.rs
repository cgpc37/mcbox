//! Modular Main Menu, custom Studio HUD overlays (Objective Tracker & Arcade Score/Coins/Speed),
//! cinematic title cards, NarrativeCraft world-space typewriter speech bubbles,
//! and interaction prompts rendered over real Horizon (`horizon-client`).

use crate::controller_modes::{LaneRunnerConfig, PlayerControllerMode};
use crate::panels::ACCENT_GREEN;
use egui::{
    Align2, Color32, CornerRadius, FontId, Painter, Pos2, Rect, RichText, Sense, Shape, Stroke,
    StrokeKind, Ui, Vec2,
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

/// Screen anchor for styled typewriter dialogue and narrative text overlays.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum TextAnchor {
    #[default]
    BottomLeft,
    BottomCenter,
    BottomRight,
    TopCenter,
    Center,
    Custom,
}

impl TextAnchor {
    pub const ALL: [Self; 6] = [
        Self::BottomLeft,
        Self::BottomCenter,
        Self::BottomRight,
        Self::TopCenter,
        Self::Center,
        Self::Custom,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::BottomLeft => "Bottom Left",
            Self::BottomCenter => "Bottom Center",
            Self::BottomRight => "Bottom Right",
            Self::TopCenter => "Top Center",
            Self::Center => "Center",
            Self::Custom => "Custom (%)",
        }
    }
}

/// Font family styling for dialogue boxes and overlays.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum TextFontStyle {
    #[default]
    PixelMonospace,
    CleanSans,
    CinematicSerif,
}

impl TextFontStyle {
    pub const ALL: [Self; 3] = [Self::PixelMonospace, Self::CleanSans, Self::CinematicSerif];

    pub fn label(self) -> &'static str {
        match self {
            Self::PixelMonospace => "Pixel Monospace",
            Self::CleanSans => "Clean Sans",
            Self::CinematicSerif => "Cinematic Serif",
        }
    }

    /// Resolves this font style and point size to an `egui::FontId`.
    pub fn font_id(self, size: f32) -> FontId {
        let clamped = size.clamp(10.0, 52.0);
        match self {
            Self::PixelMonospace => FontId::monospace(clamped),
            Self::CleanSans => FontId::proportional(clamped),
            Self::CinematicSerif => FontId::proportional((clamped * 1.04).clamp(10.0, 54.0)),
        }
    }
}

/// Curated visual presets for [`TextStyleConfig`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum TextStylePreset {
    #[default]
    CinematicTypewriter,
    ClassicRpgBox,
    MinimalSubtitle,
    EpicTitleCard,
    NeonArcade,
    Custom,
}

impl TextStylePreset {
    pub const ALL: [Self; 6] = [
        Self::CinematicTypewriter,
        Self::ClassicRpgBox,
        Self::MinimalSubtitle,
        Self::EpicTitleCard,
        Self::NeonArcade,
        Self::Custom,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::CinematicTypewriter => "Cinematic Typewriter",
            Self::ClassicRpgBox => "Classic RPG Box",
            Self::MinimalSubtitle => "Minimal Subtitle",
            Self::EpicTitleCard => "Epic Title Card",
            Self::NeonArcade => "Neon Arcade",
            Self::Custom => "Custom",
        }
    }

    /// Parses a preset name (e.g. from a passage's `text_preset_override`).
    pub fn from_name(name: &str) -> Option<Self> {
        let norm = name
            .trim()
            .to_ascii_lowercase()
            .replace([' ', '_', '-'], "");
        match norm.as_str() {
            "cinematictypewriter" | "typewriter" | "cinematic" => Some(Self::CinematicTypewriter),
            "classicrpgbox" | "classicrpg" | "rpg" => Some(Self::ClassicRpgBox),
            "minimalsubtitle" | "subtitle" | "minimal" => Some(Self::MinimalSubtitle),
            "epictitlecard" | "titlecard" | "epic" => Some(Self::EpicTitleCard),
            "neonarcade" | "arcade" | "neon" => Some(Self::NeonArcade),
            "custom" => Some(Self::Custom),
            _ => None,
        }
    }
}

/// Extensive customizable typewriter & text-box appearance configuration persisted per experience.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TextStyleConfig {
    pub preset: TextStylePreset,
    pub font_style: TextFontStyle,
    pub font_size: f32,
    pub text_rgb: [u8; 3],
    pub speaker_rgb: [u8; 3],
    pub box_rgb: [u8; 3],
    pub box_opacity: f32,
    pub border_opacity: f32,
    pub corner_radius: f32,
    pub padding_x: f32,
    pub padding_y: f32,
    pub max_width: f32,
    pub anchor: TextAnchor,
    pub offset_x_pct: f32,
    pub offset_y_pct: f32,
    pub drop_shadow: bool,
    pub typewriter_enabled: bool,
    pub chars_per_sec: f32,
    pub show_advance_arrow: bool,
    pub show_speaker_header: bool,
    pub show_portrait: bool,
    pub typewriter_blip_sound: bool,
}

impl Default for TextStyleConfig {
    fn default() -> Self {
        Self::from_preset(TextStylePreset::CinematicTypewriter)
    }
}

impl TextStyleConfig {
    /// Constructs a fully configured [`TextStyleConfig`] matching `preset`.
    pub fn from_preset(preset: TextStylePreset) -> Self {
        match preset {
            TextStylePreset::CinematicTypewriter => Self {
                preset: TextStylePreset::CinematicTypewriter,
                font_style: TextFontStyle::PixelMonospace,
                font_size: 19.0,
                text_rgb: [246, 248, 252],
                speaker_rgb: [122, 232, 134],
                box_rgb: [8, 10, 14],
                box_opacity: 0.78,
                border_opacity: 0.25,
                corner_radius: 2.0,
                padding_x: 14.0,
                padding_y: 9.0,
                max_width: 560.0,
                anchor: TextAnchor::BottomLeft,
                offset_x_pct: 0.0,
                offset_y_pct: 0.0,
                drop_shadow: true,
                typewriter_enabled: true,
                chars_per_sec: 34.0,
                show_advance_arrow: true,
                show_speaker_header: false,
                show_portrait: false,
                typewriter_blip_sound: true,
            },
            TextStylePreset::ClassicRpgBox => Self {
                preset: TextStylePreset::ClassicRpgBox,
                font_style: TextFontStyle::CleanSans,
                font_size: 17.0,
                text_rgb: [244, 246, 252],
                speaker_rgb: [122, 232, 134],
                box_rgb: [12, 16, 26],
                box_opacity: 0.90,
                border_opacity: 0.62,
                corner_radius: 8.0,
                padding_x: 18.0,
                padding_y: 12.0,
                max_width: 660.0,
                anchor: TextAnchor::BottomCenter,
                offset_x_pct: 0.0,
                offset_y_pct: 0.0,
                drop_shadow: true,
                typewriter_enabled: true,
                chars_per_sec: 42.0,
                show_advance_arrow: true,
                show_speaker_header: true,
                show_portrait: true,
                typewriter_blip_sound: true,
            },
            TextStylePreset::MinimalSubtitle => Self {
                preset: TextStylePreset::MinimalSubtitle,
                font_style: TextFontStyle::CleanSans,
                font_size: 18.0,
                text_rgb: [252, 252, 252],
                speaker_rgb: [232, 212, 142],
                box_rgb: [0, 0, 0],
                box_opacity: 0.45,
                border_opacity: 0.0,
                corner_radius: 4.0,
                padding_x: 12.0,
                padding_y: 6.0,
                max_width: 640.0,
                anchor: TextAnchor::BottomCenter,
                offset_x_pct: 0.0,
                offset_y_pct: 0.0,
                drop_shadow: true,
                typewriter_enabled: false,
                chars_per_sec: 60.0,
                show_advance_arrow: false,
                show_speaker_header: false,
                show_portrait: false,
                typewriter_blip_sound: false,
            },
            TextStylePreset::EpicTitleCard => Self {
                preset: TextStylePreset::EpicTitleCard,
                font_style: TextFontStyle::CinematicSerif,
                font_size: 32.0,
                text_rgb: [250, 244, 228],
                speaker_rgb: [224, 194, 128],
                box_rgb: [6, 7, 10],
                box_opacity: 0.68,
                border_opacity: 0.40,
                corner_radius: 0.0,
                padding_x: 26.0,
                padding_y: 16.0,
                max_width: 720.0,
                anchor: TextAnchor::Center,
                offset_x_pct: 0.0,
                offset_y_pct: 0.0,
                drop_shadow: true,
                typewriter_enabled: true,
                chars_per_sec: 22.0,
                show_advance_arrow: false,
                show_speaker_header: true,
                show_portrait: false,
                typewriter_blip_sound: false,
            },
            TextStylePreset::NeonArcade => Self {
                preset: TextStylePreset::NeonArcade,
                font_style: TextFontStyle::PixelMonospace,
                font_size: 20.0,
                text_rgb: [110, 248, 255],
                speaker_rgb: [255, 86, 206],
                box_rgb: [14, 10, 36],
                box_opacity: 0.86,
                border_opacity: 0.85,
                corner_radius: 6.0,
                padding_x: 16.0,
                padding_y: 11.0,
                max_width: 600.0,
                anchor: TextAnchor::TopCenter,
                offset_x_pct: 0.0,
                offset_y_pct: 0.0,
                drop_shadow: true,
                typewriter_enabled: true,
                chars_per_sec: 52.0,
                show_advance_arrow: true,
                show_speaker_header: true,
                show_portrait: false,
                typewriter_blip_sound: true,
            },
            TextStylePreset::Custom => Self {
                preset: TextStylePreset::Custom,
                ..Self::from_preset(TextStylePreset::CinematicTypewriter)
            },
        }
    }

    /// Applies `preset` to `self`. Selecting [`TextStylePreset::Custom`] preserves existing tweaks.
    pub fn apply_preset(&mut self, preset: TextStylePreset) {
        if preset == TextStylePreset::Custom {
            self.preset = TextStylePreset::Custom;
        } else {
            *self = Self::from_preset(preset);
        }
    }
}

/// Interactive user result emitted by [`draw_styled_typewriter_box`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StyledDialogueAction {
    None,
    AdvanceOrComplete,
    Choose(usize),
    Dismiss,
}

/// Returns the UTF-8 character-safe prefix of `full_text` for the typewriter reveal.
pub fn slice_typewriter_text(
    full_text: &str,
    revealed_chars: usize,
    typewriter_enabled: bool,
) -> String {
    if !typewriter_enabled {
        return full_text.to_string();
    }
    full_text.chars().take(revealed_chars).collect()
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
    #[serde(default)]
    pub text_style: TextStyleConfig,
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

/// Renders a deeply customizable typewriter dialogue box with optional speaker header, avatar
/// portrait badge, bouncing advance arrow `▸`, and clickable branching choice rows `[1] ...`.
#[allow(clippy::too_many_arguments)]
pub fn draw_styled_typewriter_box(
    ui: &mut Ui,
    rect: Rect,
    speaker: &str,
    full_text: &str,
    revealed_chars: usize,
    choices: &[String],
    style: &TextStyleConfig,
    time_s: f32,
) -> StyledDialogueAction {
    let mut action = StyledDialogueAction::None;
    let painter = ui.painter().with_clip_rect(rect);

    let total_chars = full_text.chars().count();
    let is_complete = !style.typewriter_enabled || revealed_chars >= total_chars;
    let visible_text = slice_typewriter_text(full_text, revealed_chars, style.typewriter_enabled);

    let font_size = style.font_size.clamp(10.0, 52.0);
    let body_font = style.font_style.font_id(font_size);
    let pad_x = style.padding_x.clamp(4.0, 48.0);
    let pad_y = style.padding_y.clamp(4.0, 40.0);
    let show_speaker = style.show_speaker_header && !speaker.trim().is_empty();
    let show_portrait = style.show_portrait && !speaker.trim().is_empty();

    let portrait_size = if show_portrait {
        (font_size * 2.1).clamp(32.0, 56.0)
    } else {
        0.0
    };
    let portrait_gap = if show_portrait { 12.0 } else { 0.0 };
    let arrow_reserve = if style.show_advance_arrow { 18.0 } else { 0.0 };

    let outer_max_w = style
        .max_width
        .clamp(140.0, (rect.width() - 32.0).max(140.0));
    let text_wrap_w = (outer_max_w - pad_x * 2.0 - portrait_size - portrait_gap - arrow_reserve)
        .max(80.0);

    let text_col = Color32::from_rgb(style.text_rgb[0], style.text_rgb[1], style.text_rgb[2]);
    let speaker_col = Color32::from_rgb(
        style.speaker_rgb[0],
        style.speaker_rgb[1],
        style.speaker_rgb[2],
    );
    let box_alpha = (style.box_opacity.clamp(0.0, 1.0) * 255.0).round() as u8;
    let box_fill = Color32::from_rgba_unmultiplied(
        style.box_rgb[0],
        style.box_rgb[1],
        style.box_rgb[2],
        box_alpha,
    );
    let border_alpha = (style.border_opacity.clamp(0.0, 1.0) * 255.0).round() as u8;
    let border_col = if style.preset == TextStylePreset::NeonArcade {
        Color32::from_rgba_unmultiplied(
            style.speaker_rgb[0],
            style.speaker_rgb[1],
            style.speaker_rgb[2],
            border_alpha,
        )
    } else {
        Color32::from_rgba_unmultiplied(235, 240, 250, border_alpha)
    };
    let rounding = CornerRadius::same(style.corner_radius.clamp(0.0, 18.0).round() as u8);

    // Measure full text so box dimensions stay steady while the typewriter reveals characters
    let measure_source = if full_text.is_empty() { " " } else { full_text };
    let full_galley = painter.layout(
        measure_source.to_string(),
        body_font.clone(),
        text_col,
        text_wrap_w,
    );
    let display_source = if visible_text.is_empty() {
        " ".to_string()
    } else {
        visible_text
    };
    let visible_galley = painter.layout(
        display_source.clone(),
        body_font.clone(),
        text_col,
        text_wrap_w,
    );
    let shadow_galley = if style.drop_shadow {
        Some(painter.layout(
            display_source,
            body_font,
            Color32::from_black_alpha(205),
            text_wrap_w,
        ))
    } else {
        None
    };

    let speaker_h = if show_speaker {
        (font_size * 0.78).clamp(13.0, 22.0) + 4.0
    } else {
        0.0
    };
    let choice_font_preview = style.font_style.font_id((font_size * 0.84).clamp(11.0, 24.0));
    let max_choice_w = choices
        .iter()
        .enumerate()
        .map(|(idx, label)| {
            let full_choice = format!("[{}] {}", idx + 1, label);
            painter
                .layout_no_wrap(full_choice, choice_font_preview.clone(), text_col)
                .size()
                .x
                + 34.0
        })
        .fold(0.0f32, f32::max);
    let content_w = full_galley.size().x + arrow_reserve;
    let content_h = (full_galley.size().y + speaker_h).max(portrait_size);
    let box_w = (content_w + portrait_size + portrait_gap + pad_x * 2.0)
        .max(max_choice_w)
        .clamp(120.0, outer_max_w);
    let box_h = content_h + pad_y * 2.0;

    let choice_row_h = (font_size * 1.45).clamp(24.0, 38.0);
    let choice_gap = 6.0;
    let choices_total_h = if choices.is_empty() {
        0.0
    } else {
        8.0 + choices.len() as f32 * choice_row_h
            + choices.len().saturating_sub(1) as f32 * choice_gap
    };
    let total_block_h = box_h + choices_total_h;

    let edge_x = (rect.width() * 0.045).clamp(16.0, 48.0);
    let edge_y = (rect.height() * 0.065).clamp(16.0, 46.0);
    let (mut left, mut top) = match style.anchor {
        TextAnchor::BottomLeft => (rect.left() + edge_x, rect.bottom() - edge_y - total_block_h),
        TextAnchor::BottomCenter => (
            rect.center().x - box_w * 0.5,
            rect.bottom() - edge_y - total_block_h,
        ),
        TextAnchor::BottomRight => (
            rect.right() - edge_x - box_w,
            rect.bottom() - edge_y - total_block_h,
        ),
        TextAnchor::TopCenter => (rect.center().x - box_w * 0.5, rect.top() + edge_y),
        TextAnchor::Center => (
            rect.center().x - box_w * 0.5,
            rect.center().y - total_block_h * 0.5,
        ),
        TextAnchor::Custom => {
            let avail_x = (rect.width() - box_w - 16.0).max(0.0);
            let avail_y = (rect.height() - total_block_h - 16.0).max(0.0);
            (
                rect.left() + 8.0 + avail_x * style.offset_x_pct.clamp(0.0, 1.0),
                rect.top() + 8.0 + avail_y * style.offset_y_pct.clamp(0.0, 1.0),
            )
        }
    };

    if style.anchor != TextAnchor::Custom {
        left += rect.width() * style.offset_x_pct.clamp(-0.4, 0.4);
        top += rect.height() * style.offset_y_pct.clamp(-0.4, 0.4);
    }

    let min_x = rect.left() + 8.0;
    let max_x = (rect.right() - box_w - 8.0).max(min_x);
    let min_y = rect.top() + 8.0;
    let max_y = (rect.bottom() - total_block_h - 8.0).max(min_y);
    left = left.clamp(min_x, max_x);
    top = top.clamp(min_y, max_y);

    let box_rect = Rect::from_min_size(Pos2::new(left, top), Vec2::new(box_w, box_h));
    let box_resp = ui.interact(
        box_rect,
        ui.scope_id().with("styled_typewriter_box"),
        Sense::click(),
    );

    // Paint background box with crisp Minecraft tooltip / pixel-art border when corner_radius <= 1.0
    if box_alpha > 0 {
        painter.rect_filled(box_rect, rounding, box_fill);
        if style.corner_radius <= 1.5 {
            // Subtle authentic Minecraft tooltip inner pixel border (2px inset dark frame + crisp outer edge)
            let inner_frame = Color32::from_rgba_unmultiplied(
                style.box_rgb[0].saturating_add(44),
                style.box_rgb[1].saturating_add(48),
                style.box_rgb[2].saturating_add(64),
                box_alpha.min(205),
            );
            painter.rect_stroke(
                box_rect.shrink(2.0),
                CornerRadius::ZERO,
                Stroke::new(2.0, inner_frame),
                StrokeKind::Inside,
            );
            painter.rect_stroke(
                box_rect,
                CornerRadius::ZERO,
                Stroke::new(2.0, Color32::from_rgba_unmultiplied(0, 0, 0, box_alpha)),
                StrokeKind::Outside,
            );
        }
    }
    if border_alpha > 0 {
        painter.rect_stroke(
            box_rect,
            rounding,
            Stroke::new(2.0, border_col),
            StrokeKind::Inside,
        );
    }

    // Optional avatar portrait tile
    let mut text_left = box_rect.left() + pad_x;
    if show_portrait {
        let avatar_rect = Rect::from_min_size(
            Pos2::new(text_left, box_rect.center().y - portrait_size * 0.5),
            Vec2::splat(portrait_size),
        );
        painter.rect_filled(
            avatar_rect,
            CornerRadius::same(4),
            Color32::from_rgba_unmultiplied(
                style.speaker_rgb[0] / 4,
                style.speaker_rgb[1] / 4,
                style.speaker_rgb[2] / 4,
                220,
            ),
        );
        painter.rect_stroke(
            avatar_rect,
            CornerRadius::same(4),
            Stroke::new(1.2, speaker_col),
            StrokeKind::Inside,
        );
        let initial = speaker
            .trim()
            .chars()
            .next()
            .map(|c| c.to_ascii_uppercase().to_string())
            .unwrap_or_else(|| "?".to_string());
        painter.text(
            avatar_rect.center(),
            Align2::CENTER_CENTER,
            initial,
            FontId::monospace((portrait_size * 0.54).clamp(14.0, 30.0)),
            speaker_col,
        );
        text_left += portrait_size + portrait_gap;
    }

    // Optional speaker header
    let mut text_top = box_rect.top() + pad_y;
    if show_speaker {
        let spk_font = FontId::monospace((font_size * 0.68).clamp(11.0, 20.0));
        if style.drop_shadow {
            painter.text(
                Pos2::new(text_left + 1.0, text_top + 1.0),
                Align2::LEFT_TOP,
                speaker.trim(),
                spk_font.clone(),
                Color32::from_black_alpha(190),
            );
        }
        painter.text(
            Pos2::new(text_left, text_top),
            Align2::LEFT_TOP,
            speaker.trim(),
            spk_font,
            speaker_col,
        );
        text_top += speaker_h;
    }

    // Drop shadow + typewriter-sliced body text
    if let Some(sh) = shadow_galley {
        painter.galley(
            Pos2::new(text_left + 1.5, text_top + 1.5),
            sh,
            Color32::from_black_alpha(205),
        );
    }
    painter.galley(Pos2::new(text_left, text_top), visible_galley, text_col);

    // Bouncing crisp PIXEL-ART advance arrow `▸` at bottom-right (4 stacked pixel columns!)
    if style.show_advance_arrow {
        if is_complete {
            let bounce = ((time_s * 5.2).sin() * 2.0).round();
            let px = 2.0f32;
            let base_x = (box_rect.right() - 14.0 + bounce).floor();
            let mid_y = (box_rect.bottom() - (pad_y * 0.85).clamp(8.0, 14.0)).floor();
            // 4-column pixel-stepped right-pointing triangle (heights: 5px, 3px, 2px, 1px)
            let cols: [(f32, f32, f32); 4] = [
                (0.0, -2.0, 5.0),
                (1.0, -1.5, 4.0),
                (2.0, -1.0, 3.0),
                (3.0, -0.5, 1.5),
            ];
            for (cx, y_off, h_px) in cols {
                let r = Rect::from_min_size(
                    Pos2::new(base_x + cx * px, mid_y + y_off * px),
                    Vec2::new(px, h_px * px),
                );
                if style.drop_shadow {
                    painter.rect_filled(
                        r.translate(Vec2::new(px, px)),
                        CornerRadius::ZERO,
                        Color32::from_black_alpha(200),
                    );
                }
                painter.rect_filled(r, CornerRadius::ZERO, text_col);
            }
        } else {
            let blink = ((time_s * 6.0).sin() * 0.5 + 0.5).clamp(0.15, 0.85);
            let cur_col = Color32::from_rgba_unmultiplied(
                text_col.r(),
                text_col.g(),
                text_col.b(),
                (blink * 210.0) as u8,
            );
            let cx = (box_rect.right() - 11.0).floor();
            let cy = (box_rect.bottom() - (pad_y * 0.85).clamp(8.0, 14.0)).floor();
            painter.rect_filled(
                Rect::from_min_size(Pos2::new(cx, cy), Vec2::new(6.0, 3.0)),
                CornerRadius::ZERO,
                cur_col,
            );
        }
    }

    if box_resp.clicked() {
        action = StyledDialogueAction::AdvanceOrComplete;
    } else if box_resp.secondary_clicked() {
        action = StyledDialogueAction::Dismiss;
    }

    // Clickable choice rows `[1] ...` beneath the dialogue box
    if !choices.is_empty() {
        let mut cy = box_rect.bottom() + 8.0;
        let choice_font = style.font_style.font_id((font_size * 0.84).clamp(11.0, 24.0));
        let num_font = FontId::monospace((font_size * 0.78).clamp(10.5, 20.0));
        for (idx, choice_label) in choices.iter().enumerate() {
            let row_rect = Rect::from_min_size(Pos2::new(left, cy), Vec2::new(box_w, choice_row_h));
            let resp = ui.interact(
                row_rect,
                ui.scope_id().with(("styled_dialogue_choice", idx)),
                Sense::click(),
            );
            let hovered = resp.hovered();
            let row_fill = if hovered {
                Color32::from_rgba_unmultiplied(
                    style.box_rgb[0].saturating_add(28),
                    style.box_rgb[1].saturating_add(34),
                    style.box_rgb[2].saturating_add(46),
                    box_alpha.max(210),
                )
            } else {
                box_fill
            };
            let row_stroke = if hovered {
                Stroke::new(1.4, speaker_col)
            } else if border_alpha > 0 {
                Stroke::new(1.0, border_col)
            } else {
                Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 42))
            };

            painter.rect_filled(row_rect, rounding, row_fill);
            if style.corner_radius <= 1.5 {
                // Crisp Minecraft dark button pixel bevels
                painter.rect_filled(
                    Rect::from_min_size(row_rect.min, Vec2::new(row_rect.width(), 2.0)),
                    CornerRadius::ZERO,
                    if hovered {
                        speaker_col
                    } else {
                        Color32::from_rgba_unmultiplied(92, 98, 114, 150)
                    },
                );
                painter.rect_filled(
                    Rect::from_min_size(
                        Pos2::new(row_rect.left(), row_rect.bottom() - 2.0),
                        Vec2::new(row_rect.width(), 2.0),
                    ),
                    CornerRadius::ZERO,
                    Color32::from_rgba_unmultiplied(0, 0, 0, 210),
                );
                painter.rect_stroke(
                    row_rect,
                    CornerRadius::ZERO,
                    Stroke::new(2.0, Color32::from_rgba_unmultiplied(0, 0, 0, 225)),
                    StrokeKind::Outside,
                );
            } else {
                painter.rect_stroke(row_rect, rounding, row_stroke, StrokeKind::Inside);
            }

            let badge = format!("[{}]", idx + 1);
            if style.drop_shadow {
                painter.text(
                    Pos2::new(row_rect.left() + 12.0, row_rect.center().y + 1.5),
                    Align2::LEFT_CENTER,
                    &badge,
                    num_font.clone(),
                    Color32::from_black_alpha(200),
                );
                painter.text(
                    Pos2::new(row_rect.left() + 44.0, row_rect.center().y + 1.5),
                    Align2::LEFT_CENTER,
                    choice_label,
                    choice_font.clone(),
                    Color32::from_black_alpha(200),
                );
            }
            painter.text(
                Pos2::new(row_rect.left() + 10.0, row_rect.center().y),
                Align2::LEFT_CENTER,
                badge,
                num_font.clone(),
                speaker_col,
            );
            painter.text(
                Pos2::new(row_rect.left() + 42.0, row_rect.center().y),
                Align2::LEFT_CENTER,
                choice_label,
                choice_font.clone(),
                if hovered { Color32::WHITE } else { text_col },
            );

            if resp.clicked() {
                action = StyledDialogueAction::Choose(idx);
            }
            cy += choice_row_h + choice_gap;
        }
    }

    action
}

/// Renders an interactive inspector for customizing [`TextStyleConfig`] with preset chips,
/// live typewriter preview box, sliders, anchor selector, color pickers, and toggles.
pub fn draw_text_style_editor(style: &mut TextStyleConfig, ui: &mut Ui) {
    let mut manual_change = false;

    // 1. Preset Chips
    ui.label(RichText::new("Text Appearance Preset").small().strong());
    ui.horizontal_wrapped(|ui| {
        for preset in TextStylePreset::ALL {
            let selected = style.preset == preset;
            if ui.selectable_label(selected, preset.label()).clicked() {
                style.apply_preset(preset);
            }
        }
    });

    ui.add_space(6.0);

    // 2. Live Interactive Typewriter Preview Box
    let preview_w = ui.available_width().max(220.0);
    let preview_h = 132.0;
    let (preview_rect, _) =
        ui.allocate_exact_size(Vec2::new(preview_w, preview_h), Sense::hover());
    let p_painter = ui.painter().with_clip_rect(preview_rect);
    p_painter.rect_filled(
        preview_rect,
        CornerRadius::same(5),
        Color32::from_rgb(26, 36, 48),
    );
    // Subtle horizon band so dark translucent text box opacity is immediately legible
    p_painter.rect_filled(
        Rect::from_min_max(
            Pos2::new(preview_rect.left(), preview_rect.center().y),
            preview_rect.max,
        ),
        CornerRadius {
            nw: 0,
            ne: 0,
            sw: 5,
            se: 5,
        },
        Color32::from_rgb(38, 52, 42),
    );
    p_painter.rect_stroke(
        preview_rect,
        CornerRadius::same(5),
        Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 36)),
        StrokeKind::Inside,
    );

    let time_s = ui.input(|i| i.time) as f32;
    let sample = "All right, this is here.";
    let sample_chars = sample.chars().count();
    let cycle_secs = (sample_chars as f32 / style.chars_per_sec.max(5.0)) + 2.2;
    let phase = time_s.rem_euclid(cycle_secs.max(0.5));
    let revealed = if style.typewriter_enabled {
        ((phase * style.chars_per_sec.max(5.0)).floor() as usize).min(sample_chars)
    } else {
        sample_chars
    };
    let mut preview_style = style.clone();
    preview_style.font_size = style.font_size.min(24.0);
    preview_style.max_width = style.max_width.min((preview_w - 20.0).max(160.0));
    let _ = draw_styled_typewriter_box(
        ui,
        preview_rect,
        "Chloe",
        sample,
        revealed,
        &[],
        &preview_style,
        time_s,
    );

    ui.add_space(6.0);

    // 3. Typography & Colors
    egui::Grid::new("text_style_editor_grid")
        .num_columns(2)
        .spacing([8.0, 5.0])
        .show(ui, |ui| {
            ui.label("Font Style");
            egui::ComboBox::from_id_salt("text_style_font_combo")
                .selected_text(style.font_style.label())
                .width(160.0)
                .show_ui(ui, |ui| {
                    for fs in TextFontStyle::ALL {
                        if ui
                            .selectable_value(&mut style.font_style, fs, fs.label())
                            .changed()
                        {
                            manual_change = true;
                        }
                    }
                });
            ui.end_row();

            ui.label("Font Size");
            manual_change |= ui
                .add(egui::Slider::new(&mut style.font_size, 10.0..=52.0).suffix(" px"))
                .changed();
            ui.end_row();

            ui.label("Box Opacity");
            manual_change |= ui
                .add(egui::Slider::new(&mut style.box_opacity, 0.0..=1.0))
                .changed();
            ui.end_row();

            ui.label("Border Opacity");
            manual_change |= ui
                .add(egui::Slider::new(&mut style.border_opacity, 0.0..=1.0))
                .changed();
            ui.end_row();

            ui.label("Corner Radius");
            manual_change |= ui
                .add(egui::Slider::new(&mut style.corner_radius, 0.0..=18.0).suffix(" px"))
                .changed();
            ui.end_row();

            ui.label("Padding X / Y");
            ui.horizontal(|ui| {
                manual_change |= ui
                    .add(
                        egui::DragValue::new(&mut style.padding_x)
                            .prefix("X ")
                            .speed(0.5)
                            .range(4.0..=48.0),
                    )
                    .changed();
                manual_change |= ui
                    .add(
                        egui::DragValue::new(&mut style.padding_y)
                            .prefix("Y ")
                            .speed(0.5)
                            .range(4.0..=40.0),
                    )
                    .changed();
            });
            ui.end_row();

            ui.label("Max Width");
            manual_change |= ui
                .add(egui::Slider::new(&mut style.max_width, 180.0..=960.0).suffix(" px"))
                .changed();
            ui.end_row();

            ui.label("Anchor");
            egui::ComboBox::from_id_salt("text_style_anchor_combo")
                .selected_text(style.anchor.label())
                .width(160.0)
                .show_ui(ui, |ui| {
                    for a in TextAnchor::ALL {
                        if ui
                            .selectable_value(&mut style.anchor, a, a.label())
                            .changed()
                        {
                            manual_change = true;
                        }
                    }
                });
            ui.end_row();

            let off_range = if style.anchor == TextAnchor::Custom {
                0.0..=1.0
            } else {
                -0.4..=0.4
            };
            ui.label("Offset X %");
            manual_change |= ui
                .add(egui::Slider::new(&mut style.offset_x_pct, off_range.clone()))
                .changed();
            ui.end_row();

            ui.label("Offset Y %");
            manual_change |= ui
                .add(egui::Slider::new(&mut style.offset_y_pct, off_range))
                .changed();
            ui.end_row();

            ui.label("Typewriter Speed");
            manual_change |= ui
                .add(egui::Slider::new(&mut style.chars_per_sec, 5.0..=140.0).suffix(" ch/s"))
                .changed();
            ui.end_row();

            ui.label("Colors");
            ui.horizontal(|ui| {
                ui.label(RichText::new("Text").small());
                manual_change |= ui.color_edit_button_srgb(&mut style.text_rgb).changed();
                ui.label(RichText::new("Speaker").small());
                manual_change |= ui.color_edit_button_srgb(&mut style.speaker_rgb).changed();
                ui.label(RichText::new("Box").small());
                manual_change |= ui.color_edit_button_srgb(&mut style.box_rgb).changed();
            });
            ui.end_row();
        });

    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        manual_change |= ui
            .checkbox(&mut style.typewriter_enabled, "Typewriter Reveal")
            .changed();
        manual_change |= ui.checkbox(&mut style.drop_shadow, "Drop Shadow").changed();
        manual_change |= ui
            .checkbox(&mut style.show_advance_arrow, "Advance Arrow ▸")
            .changed();
        manual_change |= ui
            .checkbox(&mut style.show_speaker_header, "Speaker Header")
            .changed();
        manual_change |= ui.checkbox(&mut style.show_portrait, "Portrait").changed();
        manual_change |= ui
            .checkbox(&mut style.typewriter_blip_sound, "Blip SFX")
            .changed();
    });

    if manual_change {
        style.preset = TextStylePreset::Custom;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_style_presets_defaults_and_serde_roundtrip() {
        let def = TextStyleConfig::default();
        assert_eq!(def.preset, TextStylePreset::CinematicTypewriter);
        assert_eq!(def.font_style, TextFontStyle::PixelMonospace);
        assert!((def.font_size - 19.0).abs() < 1e-4);
        assert_eq!(def.box_rgb, [8, 10, 14]);
        assert!((def.box_opacity - 0.78).abs() < 1e-4);
        assert_eq!(def.anchor, TextAnchor::BottomLeft);
        assert!(def.typewriter_enabled);
        assert!((def.chars_per_sec - 34.0).abs() < 1e-4);
        assert!(def.show_advance_arrow);
        assert!(!def.show_speaker_header);
        assert!(!def.show_portrait);
        assert!(def.typewriter_blip_sound);

        let rpg = TextStyleConfig::from_preset(TextStylePreset::ClassicRpgBox);
        assert!(rpg.show_speaker_header);
        assert!(rpg.show_portrait);
        assert_eq!(rpg.anchor, TextAnchor::BottomCenter);

        for preset in TextStylePreset::ALL {
            let mut cfg = TextStyleConfig::from_preset(preset);
            assert_eq!(cfg.preset, preset);
            assert!(!preset.label().is_empty());
            cfg.apply_preset(preset);
            assert_eq!(cfg.preset, preset);
        }

        // Verify partial legacy ExperienceUiConfig JSON deserializes text_style with default
        let legacy = serde_json::json!({
            "main_menu": { "enabled": true },
            "hud": { "show_objective": true }
        });
        let loaded = ExperienceUiConfig::from_value(&legacy).expect("legacy ui config");
        assert_eq!(loaded.text_style, TextStyleConfig::default());

        // Full roundtrip with custom preset
        let ui_cfg = ExperienceUiConfig {
            text_style: TextStyleConfig::from_preset(TextStylePreset::NeonArcade),
            ..Default::default()
        };
        let back = ExperienceUiConfig::from_value(&ui_cfg.to_value()).expect("roundtrip ui config");
        assert_eq!(back, ui_cfg);
    }

    #[test]
    fn typewriter_utf8_char_safe_slicing() {
        let line = "All right — café ▸ 日本語!";
        assert_eq!(slice_typewriter_text(line, 0, true), "");
        assert_eq!(slice_typewriter_text(line, 11, true), "All right —");
        assert_eq!(slice_typewriter_text(line, 16, true), "All right — café");
        assert_eq!(slice_typewriter_text(line, 200, true), line);
        assert_eq!(slice_typewriter_text(line, 3, false), line);
    }

    #[test]
    fn headless_typewriter_box_and_text_style_editor_render_cleanly() {
        let ctx = egui::Context::default();
        let mut style = TextStyleConfig::default();
        let choices = vec![
            "Take a lantern".to_string(),
            "Watch sunset fade to midnight".to_string(),
        ];

        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 720.0))),
            ..Default::default()
        };
        let mut out = ctx.run_ui(raw, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let viewport = Rect::from_min_size(Pos2::ZERO, Vec2::new(720.0, 420.0));
                for preset in TextStylePreset::ALL {
                    let s = TextStyleConfig::from_preset(preset);
                    let act = draw_styled_typewriter_box(
                        ui,
                        viewport,
                        "Chloe",
                        "All right, this is here.",
                        24,
                        &choices,
                        &s,
                        1.25,
                    );
                    assert_eq!(act, StyledDialogueAction::None);
                }
                // Partial typing state
                let act2 = draw_styled_typewriter_box(
                    ui,
                    viewport,
                    "Chloe",
                    "All right, this is here.",
                    10,
                    &[],
                    &style,
                    0.5,
                );
                assert_eq!(act2, StyledDialogueAction::None);

                draw_text_style_editor(&mut style, ui);
            });
        });
        out.textures_delta.clear();
    }
}
