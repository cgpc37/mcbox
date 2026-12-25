//! Reusable WYSIWYG Visual UI & Menu Designer for all MC Rust Studio game projects.
//!
//! Persists cleanly in `Sequence.extensions[UI_DESIGNER_EXTENSION_KEY]` as JSON and exposes
//! three modular Blender 4.2-styled dockable panes:
//! - [`draw_ui_designer_hierarchy`]: project context, theme/template loader, screen tabs,
//!   widget palette, and layer list.
//! - [`draw_ui_designer_canvas`]: centered 16:9 (`1280x720` reference) interactive stage with
//!   custom miniature `egui::Painter` widget artwork, alignment grid, 90% title-safe guide,
//!   9-anchor tether visualization, click-to-select, snapped drag-to-move, and corner resizing.
//! - [`draw_ui_designer_inspector`]: live global HUD/Minimap overrides (synced to Dungeons HUD)
//!   and per-widget 3x3 anchor grid, transform, binding, action, and color controls.

#![forbid(unsafe_code)]

use crate::ui_anim::{
    UiAnimPhase, UiEasing, UiMotionPreset, UiReactionConfig, UiReactiveAnimator, UiTransform2D,
    paint_select_burst, paint_sheen_sweep,
};
use egui::{
    Align2, Color32, CornerRadius, CursorIcon, FontId, Frame, Id, Margin, Painter, PointerButton,
    Pos2, Rect, RichText, Sense, Shape, Stroke, StrokeKind, Ui, Vec2,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use studio_ui_kit::{
    ACCENT_BLUE, ACCENT_GREEN_BRIGHT, AMBER, BG_ELEVATED, BG_HOVER, BG_PANEL, BG_SURFACE, BG_VOID,
    BORDER_STRONG, BORDER_SUBTLE, CORNER_RADIUS_U8, CYAN, DANGER_RED, TEXT_MUTED, TEXT_PRIMARY,
    TEXT_SECONDARY, ButtonRole, PillTone, collapsible_section, empty_state_card, property_row,
    property_slider, status_pill, styled_button,
};

/// JSON extension key inside `Sequence.extensions` storing [`UiStudioDocument`].
pub const UI_DESIGNER_EXTENSION_KEY: &str = "ui_studio_layout";

/// Reference logical canvas width (16:9 HD layout space).
pub const REFERENCE_CANVAS_W: f32 = 1280.0;
/// Reference logical canvas height (16:9 HD layout space).
pub const REFERENCE_CANVAS_H: f32 = 720.0;

const DATA_BINDING_PRESETS: &[(&str, &str)] = &[
    ("(None)", ""),
    ("Player HP", "player.hp"),
    ("Player XP", "player.xp"),
    ("Dungeons Emeralds", "dungeons.emeralds"),
    ("Dungeons Zone", "dungeons.zone"),
    ("Dungeons Artifacts", "dungeons.artifacts"),
    ("Dungeons Minimap", "dungeons.minimap"),
    ("Dungeons Difficulty", "dungeons.difficulty"),
    ("Dungeons Inventory", "dungeons.inventory"),
    ("Dungeons Selected Item", "dungeons.selected_item"),
    ("Dungeons Summary", "dungeons.summary"),
    ("Hero Skin", "hero.skin"),
    ("Arcade Score", "arcade.score"),
];

const CLICK_ACTION_PRESETS: &[(&str, &str)] = &[
    ("(None)", ""),
    ("Start Run / Mission", "start_run"),
    ("Open Inventory", "open_inventory"),
    ("Open Controls", "open_controls"),
    ("Switch Hero", "switch_hero"),
    ("Cycle Difficulty", "cycle_difficulty"),
    ("Use Artifact", "use_artifact"),
    ("Enchant Selected Item", "enchant_item"),
    ("Fire Play Event", "fire_event:play"),
    ("Quit to Editor", "quit_to_editor"),
];

/// Editable UI screen layer inside a [`UiStudioDocument`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum UiScreenKind {
    #[default]
    TitleScreen,
    GameplayHud,
    InventoryModal,
    PauseOverlay,
}

impl UiScreenKind {
    pub const ALL: [Self; 4] = [
        Self::TitleScreen,
        Self::GameplayHud,
        Self::InventoryModal,
        Self::PauseOverlay,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::TitleScreen => "Title Screen",
            Self::GameplayHud => "Gameplay HUD",
            Self::InventoryModal => "Inventory Modal",
            Self::PauseOverlay => "Pause Overlay",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::TitleScreen => "Title",
            Self::GameplayHud => "HUD",
            Self::InventoryModal => "Inventory",
            Self::PauseOverlay => "Pause",
        }
    }
}

/// Visual theme preset driving canvas widget palettes and template styling.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum UiThemePreset {
    #[default]
    MinecraftDungeons,
    VanillaMinecraft,
    FantasyRpg,
    ArcadeNeon,
    MinimalModern,
}

impl UiThemePreset {
    pub const ALL: [Self; 5] = [
        Self::MinecraftDungeons,
        Self::VanillaMinecraft,
        Self::FantasyRpg,
        Self::ArcadeNeon,
        Self::MinimalModern,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::MinecraftDungeons => "Minecraft Dungeons",
            Self::VanillaMinecraft => "Vanilla Minecraft",
            Self::FantasyRpg => "Fantasy RPG",
            Self::ArcadeNeon => "Arcade Neon",
            Self::MinimalModern => "Minimal Modern",
        }
    }

    /// Returns `(bg_panel, border, accent, text_primary, button_cta)` for this theme.
    pub fn palette(self) -> (Color32, Color32, Color32, Color32, Color32) {
        match self {
            Self::MinecraftDungeons => (
                Color32::from_rgb(24, 21, 28),
                Color32::from_rgb(112, 95, 70),
                Color32::from_rgb(238, 184, 62),
                Color32::from_rgb(244, 240, 228),
                Color32::from_rgb(72, 174, 58),
            ),
            Self::VanillaMinecraft => (
                Color32::from_rgb(46, 46, 50),
                Color32::from_rgb(138, 138, 144),
                Color32::from_rgb(126, 212, 68),
                Color32::from_rgb(245, 245, 245),
                Color32::from_rgb(90, 148, 72),
            ),
            Self::FantasyRpg => (
                Color32::from_rgb(31, 24, 36),
                Color32::from_rgb(172, 136, 76),
                Color32::from_rgb(222, 176, 76),
                Color32::from_rgb(245, 236, 216),
                Color32::from_rgb(172, 64, 64),
            ),
            Self::ArcadeNeon => (
                Color32::from_rgb(14, 16, 30),
                Color32::from_rgb(56, 214, 238),
                Color32::from_rgb(244, 72, 182),
                Color32::from_rgb(232, 248, 255),
                Color32::from_rgb(44, 206, 152),
            ),
            Self::MinimalModern => (
                Color32::from_rgb(28, 30, 34),
                Color32::from_rgb(86, 92, 102),
                Color32::from_rgb(76, 134, 214),
                Color32::from_rgb(236, 238, 242),
                Color32::from_rgb(66, 126, 208),
            ),
        }
    }
}

/// 9-point normalized screen anchor for responsive UI layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum UiAnchor {
    TopLeft,
    TopCenter,
    TopRight,
    MidLeft,
    #[default]
    Center,
    MidRight,
    BottomLeft,
    BottomCenter,
    BottomRight,
}

impl UiAnchor {
    pub const ALL: [Self; 9] = [
        Self::TopLeft,
        Self::TopCenter,
        Self::TopRight,
        Self::MidLeft,
        Self::Center,
        Self::MidRight,
        Self::BottomLeft,
        Self::BottomCenter,
        Self::BottomRight,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::TopLeft => "Top Left",
            Self::TopCenter => "Top Center",
            Self::TopRight => "Top Right",
            Self::MidLeft => "Mid Left",
            Self::Center => "Center",
            Self::MidRight => "Mid Right",
            Self::BottomLeft => "Bottom Left",
            Self::BottomCenter => "Bottom Center",
            Self::BottomRight => "Bottom Right",
        }
    }

    /// Returns normalized `(x, y)` anchor coordinates in `{0.0, 0.5, 1.0}`.
    pub fn norm_pos(self) -> (f32, f32) {
        match self {
            Self::TopLeft => (0.0, 0.0),
            Self::TopCenter => (0.5, 0.0),
            Self::TopRight => (1.0, 0.0),
            Self::MidLeft => (0.0, 0.5),
            Self::Center => (0.5, 0.5),
            Self::MidRight => (1.0, 0.5),
            Self::BottomLeft => (0.0, 1.0),
            Self::BottomCenter => (0.5, 1.0),
            Self::BottomRight => (1.0, 1.0),
        }
    }

    /// Clean default logical inset offset from the chosen anchor point.
    pub fn default_inset_offset(self) -> [f32; 2] {
        let (nx, ny) = self.norm_pos();
        let ox = if nx < 0.25 {
            24.0
        } else if nx > 0.75 {
            -24.0
        } else {
            0.0
        };
        let oy = if ny < 0.25 {
            24.0
        } else if ny > 0.75 {
            -24.0
        } else {
            0.0
        };
        [ox, oy]
    }
}

/// Visual widget archetypes supported by the WYSIWYG designer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum UiWidgetKind {
    #[default]
    TitleBanner,
    ActionButton,
    HealthHeartBar,
    ArtifactHotbar,
    MinimapBox,
    CurrencyStrip,
    HeroPortrait3D,
    ObjectivePill,
    PanelFrame,
    TextLabel,
}

impl UiWidgetKind {
    pub const ALL: [Self; 10] = [
        Self::TitleBanner,
        Self::ActionButton,
        Self::HealthHeartBar,
        Self::ArtifactHotbar,
        Self::MinimapBox,
        Self::CurrencyStrip,
        Self::HeroPortrait3D,
        Self::ObjectivePill,
        Self::PanelFrame,
        Self::TextLabel,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::TitleBanner => "Title Banner",
            Self::ActionButton => "Action Button",
            Self::HealthHeartBar => "Health Heart Bar",
            Self::ArtifactHotbar => "Artifact Hotbar",
            Self::MinimapBox => "Minimap Box",
            Self::CurrencyStrip => "Currency Strip",
            Self::HeroPortrait3D => "Hero Portrait 3D",
            Self::ObjectivePill => "Objective Pill",
            Self::PanelFrame => "Panel Frame",
            Self::TextLabel => "Text Label",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::TitleBanner => "Title Banner",
            Self::ActionButton => "Action Btn",
            Self::HealthHeartBar => "Heart Bar",
            Self::ArtifactHotbar => "Artifact Bar",
            Self::MinimapBox => "Minimap",
            Self::CurrencyStrip => "Currency",
            Self::HeroPortrait3D => "Hero 3D",
            Self::ObjectivePill => "Objective",
            Self::PanelFrame => "Panel",
            Self::TextLabel => "Text Label",
        }
    }

    /// Default logical `[width, height]` in the `1280x720` reference canvas.
    pub fn default_size(self) -> [f32; 2] {
        match self {
            Self::TitleBanner => [440.0, 92.0],
            Self::ActionButton => [220.0, 52.0],
            Self::HealthHeartBar => [172.0, 82.0],
            Self::ArtifactHotbar => [472.0, 74.0],
            Self::MinimapBox => [224.0, 156.0],
            Self::CurrencyStrip => [300.0, 42.0],
            Self::HeroPortrait3D => [210.0, 140.0],
            Self::ObjectivePill => [320.0, 54.0],
            Self::PanelFrame => [360.0, 260.0],
            Self::TextLabel => [240.0, 34.0],
        }
    }

    fn default_anchor(self) -> UiAnchor {
        match self {
            Self::TitleBanner => UiAnchor::TopCenter,
            Self::ActionButton => UiAnchor::Center,
            Self::HealthHeartBar => UiAnchor::BottomCenter,
            Self::ArtifactHotbar => UiAnchor::BottomCenter,
            Self::MinimapBox => UiAnchor::BottomLeft,
            Self::CurrencyStrip => UiAnchor::TopRight,
            Self::HeroPortrait3D => UiAnchor::TopRight,
            Self::ObjectivePill => UiAnchor::TopLeft,
            Self::PanelFrame => UiAnchor::Center,
            Self::TextLabel => UiAnchor::Center,
        }
    }
}

/// Live HUD minimap corner override synchronized with gameplay overlays.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum UiMinimapCorner {
    #[default]
    BottomLeft,
    TopRight,
    TopLeft,
    BottomRight,
    Hidden,
}

impl UiMinimapCorner {
    pub const ALL: [Self; 5] = [
        Self::BottomLeft,
        Self::TopRight,
        Self::TopLeft,
        Self::BottomRight,
        Self::Hidden,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::BottomLeft => "Bottom Left",
            Self::TopRight => "Top Right",
            Self::TopLeft => "Top Left",
            Self::BottomRight => "Bottom Right",
            Self::Hidden => "Hidden",
        }
    }

    pub fn to_anchor(self) -> Option<UiAnchor> {
        match self {
            Self::BottomLeft => Some(UiAnchor::BottomLeft),
            Self::TopRight => Some(UiAnchor::TopRight),
            Self::TopLeft => Some(UiAnchor::TopLeft),
            Self::BottomRight => Some(UiAnchor::BottomRight),
            Self::Hidden => None,
        }
    }
}

fn default_true() -> bool {
    true
}

fn default_grid_size() -> f32 {
    16.0
}

fn default_minimap_opacity() -> f32 {
    0.78
}

fn default_hud_scale() -> f32 {
    1.0
}

fn default_widget_opacity() -> f32 {
    0.92
}

fn default_font_scale() -> f32 {
    1.0
}

fn default_next_id() -> u32 {
    1
}

/// Single authorable UI widget node placed on a [`UiScreenKind`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct UiWidgetNode {
    pub id: u32,
    pub name: String,
    pub screen: UiScreenKind,
    pub kind: UiWidgetKind,
    pub anchor: UiAnchor,
    /// Logical pixel offset from `anchor` in the `1280x720` reference canvas.
    pub offset: [f32; 2],
    /// Logical `[width, height]` in the `1280x720` reference canvas.
    pub size: [f32; 2],
    #[serde(default = "default_true")]
    pub visible: bool,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub subtitle: String,
    #[serde(default)]
    pub data_binding: String,
    #[serde(default)]
    pub on_click_action: String,
    #[serde(default)]
    pub accent_rgb: [f32; 3],
    #[serde(default = "default_widget_opacity")]
    pub opacity: f32,
    #[serde(default = "default_font_scale")]
    pub font_scale: f32,
    #[serde(default)]
    pub animation: UiReactionConfig,
}

/// Complete serializable UI & Menu Studio layout document for any Studio project.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct UiStudioDocument {
    #[serde(default)]
    pub active_screen: UiScreenKind,
    #[serde(default)]
    pub theme: UiThemePreset,
    #[serde(default = "default_true")]
    pub show_grid: bool,
    #[serde(default = "default_true")]
    pub snap_to_grid: bool,
    #[serde(default = "default_grid_size")]
    pub grid_size: f32,
    #[serde(default = "default_true")]
    pub show_safe_area: bool,
    #[serde(default)]
    pub overlay_on_viewport: bool,
    #[serde(default)]
    pub minimap_corner: UiMinimapCorner,
    #[serde(default = "default_minimap_opacity")]
    pub minimap_opacity: f32,
    #[serde(default = "default_hud_scale")]
    pub hud_scale: f32,
    #[serde(default)]
    pub selected_widget_id: Option<u32>,
    #[serde(default)]
    pub widgets: Vec<UiWidgetNode>,
    #[serde(default = "default_next_id")]
    pub next_id: u32,
}

impl Default for UiStudioDocument {
    fn default() -> Self {
        Self::vanilla_preset()
    }
}

#[inline]
fn color32_to_rgb_f32(c: Color32) -> [f32; 3] {
    [
        c.r() as f32 / 255.0,
        c.g() as f32 / 255.0,
        c.b() as f32 / 255.0,
    ]
}

#[inline]
fn rgb_f32_to_color32(rgb: [f32; 3], alpha: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(
        (rgb[0].clamp(0.0, 1.0) * 255.0).round() as u8,
        (rgb[1].clamp(0.0, 1.0) * 255.0).round() as u8,
        (rgb[2].clamp(0.0, 1.0) * 255.0).round() as u8,
        (alpha.clamp(0.0, 1.0) * 255.0).round() as u8,
    )
}

#[inline]
fn with_alpha(c: Color32, alpha: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(
        c.r(),
        c.g(),
        c.b(),
        (alpha.clamp(0.0, 1.0) * 255.0).round() as u8,
    )
}

#[inline]
fn shift_brightness(c: Color32, delta: i16) -> Color32 {
    Color32::from_rgba_unmultiplied(
        (i16::from(c.r()) + delta).clamp(0, 255) as u8,
        (i16::from(c.g()) + delta).clamp(0, 255) as u8,
        (i16::from(c.b()) + delta).clamp(0, 255) as u8,
        c.a(),
    )
}

#[inline]
fn default_animation_for_widget(kind: UiWidgetKind, name: &str) -> UiReactionConfig {
    match kind {
        UiWidgetKind::ActionButton => UiReactionConfig::action_button(),
        UiWidgetKind::TitleBanner => UiReactionConfig::banner_punch(),
        UiWidgetKind::PanelFrame
            if name.to_ascii_lowercase().contains("card")
                || name.to_ascii_lowercase().contains("upgrade") =>
        {
            UiReactionConfig::upgrade_card(0)
        }
        _ => UiReactionConfig::default(),
    }
}

struct PresetBuilder {
    doc: UiStudioDocument,
    default_accent: [f32; 3],
    default_cta: [f32; 3],
}

impl PresetBuilder {
    fn new(theme: UiThemePreset, active_screen: UiScreenKind) -> Self {
        let (_, _, accent, _, cta) = theme.palette();
        Self {
            doc: UiStudioDocument {
                active_screen,
                theme,
                show_grid: true,
                snap_to_grid: true,
                grid_size: default_grid_size(),
                show_safe_area: true,
                overlay_on_viewport: false,
                minimap_corner: UiMinimapCorner::BottomLeft,
                minimap_opacity: default_minimap_opacity(),
                hud_scale: default_hud_scale(),
                selected_widget_id: None,
                widgets: Vec::new(),
                next_id: 1,
            },
            default_accent: color32_to_rgb_f32(accent),
            default_cta: color32_to_rgb_f32(cta),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn push(
        &mut self,
        screen: UiScreenKind,
        kind: UiWidgetKind,
        name: &str,
        anchor: UiAnchor,
        offset: [f32; 2],
        size: [f32; 2],
        label: &str,
        subtitle: &str,
        data_binding: &str,
        on_click_action: &str,
        accent_override: Option<[f32; 3]>,
        opacity: f32,
        font_scale: f32,
    ) -> u32 {
        let id = self.doc.next_id;
        self.doc.next_id += 1;
        let accent_rgb = accent_override.unwrap_or_else(|| {
            if kind == UiWidgetKind::ActionButton {
                self.default_cta
            } else {
                self.default_accent
            }
        });
        let animation = default_animation_for_widget(kind, name);
        self.doc.widgets.push(UiWidgetNode {
            id,
            name: name.to_owned(),
            screen,
            kind,
            anchor,
            offset,
            size,
            visible: true,
            label: label.to_owned(),
            subtitle: subtitle.to_owned(),
            data_binding: data_binding.to_owned(),
            on_click_action: on_click_action.to_owned(),
            accent_rgb,
            opacity,
            font_scale,
            animation,
        });
        id
    }

    fn finish(mut self) -> UiStudioDocument {
        self.doc.selected_widget_id = self
            .doc
            .widgets
            .iter()
            .find(|w| w.screen == self.doc.active_screen)
            .map(|w| w.id);
        self.doc
    }
}

impl UiStudioDocument {
    /// Authentic Minecraft Dungeons preset spanning Title, Gameplay HUD, Inventory Modal, and Pause Overlay.
    pub fn dungeons_preset() -> Self {
        let mut b = PresetBuilder::new(UiThemePreset::MinecraftDungeons, UiScreenKind::GameplayHud);
        let mc_green = [0.28, 0.68, 0.23];
        let slate_btn = [0.30, 0.31, 0.36];
        let gold = [0.93, 0.72, 0.24];
        let crimson = [0.86, 0.22, 0.24];
        let emerald = [0.22, 0.78, 0.42];
        let diamond_cyan = [0.32, 0.78, 0.88];

        // ── TitleScreen (Campfire Lobby) ───────────────────────────────────────
        b.push(
            UiScreenKind::TitleScreen,
            UiWidgetKind::TitleBanner,
            "Dungeons Title Banner",
            UiAnchor::TopLeft,
            [36.0, 28.0],
            [436.0, 92.0],
            "MINECRAFT DUNGEONS",
            "CREEPER WOODS EXPEDITION",
            "",
            "",
            Some(gold),
            0.94,
            1.1,
        );
        b.push(
            UiScreenKind::TitleScreen,
            UiWidgetKind::CurrencyStrip,
            "Hero Currency Strip",
            UiAnchor::TopRight,
            [-36.0, 32.0],
            [316.0, 42.0],
            "LV 12 | PWR 48 | 420 EM",
            "Campfire Profile",
            "dungeons.emeralds",
            "",
            Some(emerald),
            0.90,
            1.0,
        );
        b.push(
            UiScreenKind::TitleScreen,
            UiWidgetKind::HeroPortrait3D,
            "Campfire Hero Nameplate",
            UiAnchor::Center,
            [0.0, -24.0],
            [252.0, 224.0],
            "VALE THE EXPLORER",
            "LV 12  PWR 48",
            "hero.skin",
            "switch_hero",
            Some(gold),
            0.92,
            1.0,
        );
        b.push(
            UiScreenKind::TitleScreen,
            UiWidgetKind::ActionButton,
            "Switch Hero Button",
            UiAnchor::Center,
            [0.0, 120.0],
            [196.0, 42.0],
            "SWITCH HERO",
            "Change Campfire Skin",
            "",
            "switch_hero",
            Some(slate_btn),
            0.94,
            0.95,
        );
        b.push(
            UiScreenKind::TitleScreen,
            UiWidgetKind::ObjectivePill,
            "Difficulty Pill",
            UiAnchor::BottomLeft,
            [36.0, -108.0],
            [296.0, 52.0],
            "DIFFICULTY: ADVENTURE",
            "Recommended Power 40+",
            "dungeons.difficulty",
            "cycle_difficulty",
            Some(gold),
            0.92,
            0.95,
        );
        b.push(
            UiScreenKind::TitleScreen,
            UiWidgetKind::ActionButton,
            "Play Mission CTA",
            UiAnchor::BottomLeft,
            [36.0, -34.0],
            [296.0, 62.0],
            "PLAY MISSION",
            "Launch Creeper Woods",
            "",
            "start_run",
            Some(mc_green),
            0.98,
            1.15,
        );
        b.push(
            UiScreenKind::TitleScreen,
            UiWidgetKind::ActionButton,
            "Camp & Gear Button",
            UiAnchor::BottomRight,
            [-280.0, -34.0],
            [148.0, 46.0],
            "CAMP & GEAR",
            "",
            "",
            "open_inventory",
            Some(slate_btn),
            0.94,
            0.95,
        );
        b.push(
            UiScreenKind::TitleScreen,
            UiWidgetKind::ActionButton,
            "Controls Button",
            UiAnchor::BottomRight,
            [-152.0, -34.0],
            [116.0, 46.0],
            "CONTROLS",
            "",
            "",
            "open_controls",
            Some(slate_btn),
            0.94,
            0.95,
        );
        b.push(
            UiScreenKind::TitleScreen,
            UiWidgetKind::ActionButton,
            "Exit Button",
            UiAnchor::BottomRight,
            [-36.0, -34.0],
            [104.0, 46.0],
            "EXIT",
            "",
            "",
            "quit_to_editor",
            Some(slate_btn),
            0.94,
            0.95,
        );

        // ── GameplayHud ────────────────────────────────────────────────────────
        b.push(
            UiScreenKind::GameplayHud,
            UiWidgetKind::ObjectivePill,
            "Zone Objective",
            UiAnchor::TopLeft,
            [24.0, 22.0],
            [332.0, 54.0],
            "DEFEAT THE REDSTONE GOLEM",
            "Creeper Woods - Gate 2 Open",
            "dungeons.zone",
            "",
            Some(gold),
            0.90,
            0.95,
        );
        b.push(
            UiScreenKind::GameplayHud,
            UiWidgetKind::CurrencyStrip,
            "Resource Counters",
            UiAnchor::TopCenter,
            [0.0, 22.0],
            [316.0, 40.0],
            "420 EM | 36 ARR | 3 EP",
            "Emeralds / Arrows / Ench Pts",
            "dungeons.emeralds",
            "",
            Some(emerald),
            0.88,
            0.95,
        );
        b.push(
            UiScreenKind::GameplayHud,
            UiWidgetKind::HeroPortrait3D,
            "Hero Portrait Plate",
            UiAnchor::TopRight,
            [-24.0, 22.0],
            [208.0, 128.0],
            "VALE",
            "LV 12  PWR 48",
            "hero.skin",
            "",
            Some(gold),
            0.90,
            0.95,
        );
        b.push(
            UiScreenKind::GameplayHud,
            UiWidgetKind::MinimapBox,
            "Architectural Minimap",
            UiAnchor::BottomLeft,
            [24.0, -24.0],
            [228.0, 156.0],
            "CAMP / CREEPER WOODS",
            "3 Secrets  12 Mobs",
            "dungeons.minimap",
            "",
            Some(diamond_cyan),
            0.78,
            0.9,
        );
        b.push(
            UiScreenKind::GameplayHud,
            UiWidgetKind::ArtifactHotbar,
            "Obsidian Artifact Bar",
            UiAnchor::BottomCenter,
            [0.0, -18.0],
            [476.0, 74.0],
            "1:BOOTS  2:SHROOM  3:GONG",
            "Q:POTION  SPC:ROLL",
            "dungeons.artifacts",
            "use_artifact",
            Some(gold),
            0.94,
            0.9,
        );
        b.push(
            UiScreenKind::GameplayHud,
            UiWidgetKind::HealthHeartBar,
            "Shield Heart Vitality",
            UiAnchor::BottomCenter,
            [0.0, -96.0],
            [176.0, 82.0],
            "180 / 180",
            "LV 12  XP 68%",
            "player.hp",
            "",
            Some(crimson),
            0.96,
            1.0,
        );

        // ── InventoryModal (3-Column Dungeons Stage) ───────────────────────────
        b.push(
            UiScreenKind::InventoryModal,
            UiWidgetKind::CurrencyStrip,
            "Inventory Tabs & Currency",
            UiAnchor::TopCenter,
            [0.0, 24.0],
            [680.0, 44.0],
            "ALL | MELEE | ARMOR | BOW | ARTIFACTS",
            "420 EM | 3 ENCH PTS",
            "dungeons.emeralds",
            "",
            Some(emerald),
            0.94,
            0.95,
        );
        b.push(
            UiScreenKind::InventoryModal,
            UiWidgetKind::HeroPortrait3D,
            "Hero Paper-Doll Stage",
            UiAnchor::MidLeft,
            [36.0, 20.0],
            [300.0, 480.0],
            "VALE LOADOUT",
            "PWR 48  HP 180  LV 12",
            "hero.skin",
            "",
            Some(gold),
            0.94,
            1.0,
        );
        b.push(
            UiScreenKind::InventoryModal,
            UiWidgetKind::PanelFrame,
            "Gear Inventory Grid",
            UiAnchor::Center,
            [-40.0, 20.0],
            [480.0, 480.0],
            "GEAR STASH (18 / 48)",
            "Whirlwind Axe | Wither Armor | Harp Crossbow",
            "dungeons.inventory",
            "",
            Some(gold),
            0.94,
            1.0,
        );
        b.push(
            UiScreenKind::InventoryModal,
            UiWidgetKind::PanelFrame,
            "Inspector & Enchantments",
            UiAnchor::MidRight,
            [-36.0, 20.0],
            [380.0, 480.0],
            "WHIRLWIND AXE [UNIQUE]",
            "Diamond Enchants: Sharpness III | Crit II | Swirling I",
            "dungeons.selected_item",
            "enchant_item",
            Some(diamond_cyan),
            0.94,
            1.0,
        );

        // ── PauseOverlay ───────────────────────────────────────────────────────
        b.push(
            UiScreenKind::PauseOverlay,
            UiWidgetKind::TitleBanner,
            "Pause Overlay Banner",
            UiAnchor::TopCenter,
            [0.0, 56.0],
            [460.0, 88.0],
            "MISSION PAUSED",
            "CREEPER WOODS EXPEDITION",
            "",
            "",
            Some(gold),
            0.95,
            1.05,
        );
        b.push(
            UiScreenKind::PauseOverlay,
            UiWidgetKind::PanelFrame,
            "Run Summary Card",
            UiAnchor::Center,
            [0.0, -8.0],
            [560.0, 256.0],
            "VICTORY / DEFEAT / PAUSE SUMMARY",
            "24 Mobs Slain | 140 Emeralds | 3 Chests Opened",
            "dungeons.summary",
            "",
            Some(gold),
            0.94,
            1.0,
        );
        b.push(
            UiScreenKind::PauseOverlay,
            UiWidgetKind::ActionButton,
            "Play Again Button",
            UiAnchor::BottomCenter,
            [-210.0, -84.0],
            [192.0, 52.0],
            "PLAY AGAIN",
            "Restart Mission",
            "",
            "start_run",
            Some(mc_green),
            0.96,
            1.0,
        );
        b.push(
            UiScreenKind::PauseOverlay,
            UiWidgetKind::ActionButton,
            "Camp & Gear Pause Button",
            UiAnchor::BottomCenter,
            [0.0, -84.0],
            [192.0, 52.0],
            "CAMP & GEAR",
            "Open Inventory",
            "",
            "open_inventory",
            Some(slate_btn),
            0.95,
            1.0,
        );
        b.push(
            UiScreenKind::PauseOverlay,
            UiWidgetKind::ActionButton,
            "Back to Editor Button",
            UiAnchor::BottomCenter,
            [210.0, -84.0],
            [192.0, 52.0],
            "BACK TO EDITOR",
            "Return to Studio",
            "",
            "quit_to_editor",
            Some(slate_btn),
            0.95,
            1.0,
        );

        b.finish()
    }

    /// Classic Vanilla Minecraft UI template across all 4 screens.
    pub fn vanilla_preset() -> Self {
        let mut b = PresetBuilder::new(UiThemePreset::VanillaMinecraft, UiScreenKind::TitleScreen);
        let stone_btn = [0.46, 0.48, 0.50];
        let grass_cta = [0.35, 0.62, 0.28];
        let heart_red = [0.85, 0.20, 0.20];

        // TitleScreen
        b.push(
            UiScreenKind::TitleScreen,
            UiWidgetKind::TitleBanner,
            "Vanilla World Title",
            UiAnchor::TopCenter,
            [0.0, 56.0],
            [480.0, 96.0],
            "MINECRAFT HORIZON",
            "STUDIO EXPERIENCE EDITION",
            "",
            "",
            None,
            0.92,
            1.1,
        );
        b.push(
            UiScreenKind::TitleScreen,
            UiWidgetKind::ActionButton,
            "Play World Button",
            UiAnchor::Center,
            [0.0, -16.0],
            [300.0, 52.0],
            "PLAY WORLD",
            "Enter Survival Sandbox",
            "",
            "start_run",
            Some(grass_cta),
            0.96,
            1.05,
        );
        b.push(
            UiScreenKind::TitleScreen,
            UiWidgetKind::ActionButton,
            "Options Button",
            UiAnchor::Center,
            [0.0, 50.0],
            [300.0, 46.0],
            "OPTIONS & CONTROLS",
            "",
            "",
            "open_controls",
            Some(stone_btn),
            0.94,
            1.0,
        );
        b.push(
            UiScreenKind::TitleScreen,
            UiWidgetKind::ActionButton,
            "Quit to Studio Button",
            UiAnchor::Center,
            [0.0, 110.0],
            [300.0, 46.0],
            "BACK TO EDITOR",
            "",
            "",
            "quit_to_editor",
            Some(stone_btn),
            0.94,
            1.0,
        );
        b.push(
            UiScreenKind::TitleScreen,
            UiWidgetKind::TextLabel,
            "Version Watermark",
            UiAnchor::BottomLeft,
            [20.0, -16.0],
            [260.0, 28.0],
            "MC Rust Studio 26.3",
            "Horizon Native Runtime",
            "",
            "",
            None,
            0.85,
            0.85,
        );

        // GameplayHud
        b.push(
            UiScreenKind::GameplayHud,
            UiWidgetKind::ObjectivePill,
            "World Objective",
            UiAnchor::TopLeft,
            [24.0, 22.0],
            [300.0, 50.0],
            "EXPLORE THE OVERWORLD",
            "Gather Wood & Craft Shelter",
            "dungeons.zone",
            "",
            None,
            0.88,
            0.95,
        );
        b.push(
            UiScreenKind::GameplayHud,
            UiWidgetKind::MinimapBox,
            "Biome Minimap",
            UiAnchor::BottomLeft,
            [24.0, -24.0],
            [204.0, 144.0],
            "OVERWORLD PLAINS",
            "Spawn X:0 Z:0",
            "dungeons.minimap",
            "",
            None,
            0.78,
            0.9,
        );
        b.push(
            UiScreenKind::GameplayHud,
            UiWidgetKind::ArtifactHotbar,
            "Vanilla Hotbar",
            UiAnchor::BottomCenter,
            [0.0, -18.0],
            [452.0, 66.0],
            "1:SWORD  2:PICK  3:TORCH",
            "9-Slot Action Hotbar",
            "dungeons.artifacts",
            "",
            None,
            0.92,
            0.9,
        );
        b.push(
            UiScreenKind::GameplayHud,
            UiWidgetKind::HealthHeartBar,
            "Survival Hearts & XP",
            UiAnchor::BottomCenter,
            [0.0, -90.0],
            [176.0, 74.0],
            "20 / 20 HP",
            "XP Level 7",
            "player.hp",
            "",
            Some(heart_red),
            0.94,
            0.95,
        );

        // InventoryModal
        b.push(
            UiScreenKind::InventoryModal,
            UiWidgetKind::HeroPortrait3D,
            "Player Preview",
            UiAnchor::MidLeft,
            [64.0, 0.0],
            [260.0, 420.0],
            "STEVE",
            "Armor 12  HP 20",
            "hero.skin",
            "",
            None,
            0.92,
            1.0,
        );
        b.push(
            UiScreenKind::InventoryModal,
            UiWidgetKind::PanelFrame,
            "Crafting & Backpack Grid",
            UiAnchor::Center,
            [140.0, 0.0],
            [560.0, 420.0],
            "SURVIVAL INVENTORY",
            "2x2 Crafting | 27 Backpack Slots",
            "dungeons.inventory",
            "",
            None,
            0.94,
            1.0,
        );

        // PauseOverlay
        b.push(
            UiScreenKind::PauseOverlay,
            UiWidgetKind::PanelFrame,
            "Game Menu Frame",
            UiAnchor::Center,
            [0.0, -24.0],
            [420.0, 260.0],
            "GAME PAUSED",
            "World Simulation Paused",
            "",
            "",
            None,
            0.92,
            1.0,
        );
        b.push(
            UiScreenKind::PauseOverlay,
            UiWidgetKind::ActionButton,
            "Resume Button",
            UiAnchor::BottomCenter,
            [-115.0, -110.0],
            [200.0, 48.0],
            "RESUME GAME",
            "",
            "",
            "start_run",
            Some(grass_cta),
            0.96,
            1.0,
        );
        b.push(
            UiScreenKind::PauseOverlay,
            UiWidgetKind::ActionButton,
            "Return to Studio Button",
            UiAnchor::BottomCenter,
            [115.0, -110.0],
            [200.0, 48.0],
            "BACK TO EDITOR",
            "",
            "",
            "quit_to_editor",
            Some(stone_btn),
            0.94,
            1.0,
        );

        b.finish()
    }

    /// High-fantasy RPG layout preset across all 4 screens.
    pub fn rpg_preset() -> Self {
        let mut b = PresetBuilder::new(UiThemePreset::FantasyRpg, UiScreenKind::GameplayHud);
        let royal_gold = [0.87, 0.69, 0.30];
        let ruby = [0.76, 0.24, 0.28];

        // TitleScreen
        b.push(
            UiScreenKind::TitleScreen,
            UiWidgetKind::TitleBanner,
            "Chronicle Title Crest",
            UiAnchor::TopCenter,
            [0.0, 48.0],
            [520.0, 102.0],
            "CHRONICLES OF EMBERFALL",
            "AN ORIGINAL VOXEL RPG",
            "",
            "",
            Some(royal_gold),
            0.95,
            1.1,
        );
        b.push(
            UiScreenKind::TitleScreen,
            UiWidgetKind::HeroPortrait3D,
            "Champion Showcase",
            UiAnchor::MidRight,
            [-64.0, 10.0],
            [260.0, 280.0],
            "PALADIN LYRA",
            "LV 18  CHAPTER III",
            "hero.skin",
            "switch_hero",
            Some(royal_gold),
            0.92,
            1.0,
        );
        b.push(
            UiScreenKind::TitleScreen,
            UiWidgetKind::ActionButton,
            "Continue Quest CTA",
            UiAnchor::MidLeft,
            [64.0, -24.0],
            [280.0, 56.0],
            "CONTINUE QUEST",
            "Load Campfire Save",
            "",
            "start_run",
            Some(ruby),
            0.96,
            1.1,
        );
        b.push(
            UiScreenKind::TitleScreen,
            UiWidgetKind::ActionButton,
            "Inventory & Grimoire",
            UiAnchor::MidLeft,
            [64.0, 48.0],
            [280.0, 48.0],
            "CHARACTER & GEAR",
            "",
            "",
            "open_inventory",
            None,
            0.92,
            0.95,
        );

        // GameplayHud
        b.push(
            UiScreenKind::GameplayHud,
            UiWidgetKind::ObjectivePill,
            "Active Quest Log",
            UiAnchor::TopLeft,
            [24.0, 24.0],
            [336.0, 58.0],
            "QUEST: SPEAK WITH ELDER ROWAN",
            "Follow Lantern Path to Keep",
            "dungeons.zone",
            "",
            Some(royal_gold),
            0.90,
            0.95,
        );
        b.push(
            UiScreenKind::GameplayHud,
            UiWidgetKind::CurrencyStrip,
            "Gold & Shards Strip",
            UiAnchor::TopRight,
            [-24.0, 24.0],
            [288.0, 40.0],
            "1,240 G | 14 SHARDS | 4 SP",
            "Royal Treasury",
            "dungeons.emeralds",
            "",
            Some(royal_gold),
            0.90,
            0.95,
        );
        b.push(
            UiScreenKind::GameplayHud,
            UiWidgetKind::MinimapBox,
            "Realm Compass Map",
            UiAnchor::BottomLeft,
            [24.0, -24.0],
            [220.0, 152.0],
            "EMBERFALL CITADEL",
            "2 Quests Nearby",
            "dungeons.minimap",
            "",
            Some(royal_gold),
            0.78,
            0.9,
        );
        b.push(
            UiScreenKind::GameplayHud,
            UiWidgetKind::ArtifactHotbar,
            "Spell & Skill Bar",
            UiAnchor::BottomCenter,
            [0.0, -18.0],
            [464.0, 72.0],
            "1:SMITE  2:AEGIS  3:BLINK",
            "Q:ELIXIR  SPC:DASH",
            "dungeons.artifacts",
            "use_artifact",
            Some(royal_gold),
            0.94,
            0.9,
        );
        b.push(
            UiScreenKind::GameplayHud,
            UiWidgetKind::HealthHeartBar,
            "Vitality Crest",
            UiAnchor::BottomCenter,
            [0.0, -96.0],
            [176.0, 80.0],
            "320 / 320 HP",
            "MP 120  LV 18",
            "player.hp",
            "",
            Some(ruby),
            0.96,
            1.0,
        );

        // InventoryModal
        b.push(
            UiScreenKind::InventoryModal,
            UiWidgetKind::HeroPortrait3D,
            "Character Sheet",
            UiAnchor::MidLeft,
            [40.0, 0.0],
            [292.0, 460.0],
            "PALADIN LYRA",
            "STR 24  ARC 18  DEF 30",
            "hero.skin",
            "",
            Some(royal_gold),
            0.94,
            1.0,
        );
        b.push(
            UiScreenKind::InventoryModal,
            UiWidgetKind::PanelFrame,
            "Adventurer Satchel",
            UiAnchor::Center,
            [-24.0, 0.0],
            [456.0, 460.0],
            "SATCHEL & RELICS",
            "Sunblade | Tower Shield | Runed Ring",
            "dungeons.inventory",
            "",
            Some(royal_gold),
            0.94,
            1.0,
        );
        b.push(
            UiScreenKind::InventoryModal,
            UiWidgetKind::PanelFrame,
            "Relic Lore Inspector",
            UiAnchor::MidRight,
            [-40.0, 0.0],
            [364.0, 460.0],
            "SUNBLADE [LEGENDARY]",
            "+24 Radiant Damage | +12% Crit",
            "dungeons.selected_item",
            "enchant_item",
            Some(royal_gold),
            0.94,
            1.0,
        );

        // PauseOverlay
        b.push(
            UiScreenKind::PauseOverlay,
            UiWidgetKind::PanelFrame,
            "Chronicle Pause Card",
            UiAnchor::Center,
            [0.0, -24.0],
            [480.0, 240.0],
            "QUEST PAUSED",
            "Emberfall Citadel - Chapter III",
            "dungeons.summary",
            "",
            Some(royal_gold),
            0.94,
            1.0,
        );
        b.push(
            UiScreenKind::PauseOverlay,
            UiWidgetKind::ActionButton,
            "Resume Quest Button",
            UiAnchor::BottomCenter,
            [-116.0, -100.0],
            [204.0, 50.0],
            "RESUME QUEST",
            "",
            "",
            "start_run",
            Some(ruby),
            0.96,
            1.0,
        );
        b.push(
            UiScreenKind::PauseOverlay,
            UiWidgetKind::ActionButton,
            "Exit to Studio Button",
            UiAnchor::BottomCenter,
            [116.0, -100.0],
            [204.0, 50.0],
            "BACK TO EDITOR",
            "",
            "",
            "quit_to_editor",
            None,
            0.94,
            1.0,
        );

        b.finish()
    }

    /// High-contrast Arcade Neon preset across all 4 screens.
    pub fn arcade_preset() -> Self {
        let mut b = PresetBuilder::new(UiThemePreset::ArcadeNeon, UiScreenKind::GameplayHud);
        let neon_cyan = [0.22, 0.84, 0.93];
        let neon_pink = [0.96, 0.28, 0.71];
        let neon_mint = [0.17, 0.81, 0.60];

        // TitleScreen
        b.push(
            UiScreenKind::TitleScreen,
            UiWidgetKind::TitleBanner,
            "Arcade Title Banner",
            UiAnchor::TopCenter,
            [0.0, 56.0],
            [500.0, 96.0],
            "HYPER VOXEL RUNNER",
            "ENDLESS NEON OVERDRIVE",
            "",
            "",
            Some(neon_pink),
            0.94,
            1.15,
        );
        b.push(
            UiScreenKind::TitleScreen,
            UiWidgetKind::CurrencyStrip,
            "High Score Strip",
            UiAnchor::TopRight,
            [-32.0, 28.0],
            [276.0, 40.0],
            "HI 98,400 | 320 CR",
            "Best Run Record",
            "arcade.score",
            "",
            Some(neon_cyan),
            0.90,
            0.95,
        );
        b.push(
            UiScreenKind::TitleScreen,
            UiWidgetKind::ActionButton,
            "Start Run CTA",
            UiAnchor::Center,
            [0.0, 20.0],
            [284.0, 60.0],
            "START RUN",
            "Press Space or Click",
            "",
            "start_run",
            Some(neon_mint),
            0.98,
            1.15,
        );
        b.push(
            UiScreenKind::TitleScreen,
            UiWidgetKind::ActionButton,
            "Loadout Bay CTA",
            UiAnchor::Center,
            [0.0, 96.0],
            [240.0, 44.0],
            "UPGRADES & SKINS",
            "",
            "",
            "open_inventory",
            Some(neon_cyan),
            0.92,
            0.95,
        );

        // GameplayHud
        b.push(
            UiScreenKind::GameplayHud,
            UiWidgetKind::CurrencyStrip,
            "Score Combo Speed Strip",
            UiAnchor::TopCenter,
            [0.0, 20.0],
            [380.0, 44.0],
            "SCORE 14,820 | x4 | 21.4 m/s",
            "Arcade Telemetry",
            "arcade.score",
            "",
            Some(neon_cyan),
            0.92,
            1.0,
        );
        b.push(
            UiScreenKind::GameplayHud,
            UiWidgetKind::ObjectivePill,
            "Wave Sector Pill",
            UiAnchor::TopLeft,
            [24.0, 20.0],
            [272.0, 50.0],
            "SECTOR 04: DEEP DARK",
            "Dodge Trains & Grab Coins",
            "dungeons.zone",
            "",
            Some(neon_pink),
            0.90,
            0.95,
        );
        b.push(
            UiScreenKind::GameplayHud,
            UiWidgetKind::MinimapBox,
            "Sector Radar",
            UiAnchor::BottomLeft,
            [24.0, -24.0],
            [208.0, 140.0],
            "TRACK RADAR",
            "Warden 12m Behind",
            "dungeons.minimap",
            "",
            Some(neon_cyan),
            0.78,
            0.9,
        );
        b.push(
            UiScreenKind::GameplayHud,
            UiWidgetKind::ArtifactHotbar,
            "Powerup Deck",
            UiAnchor::BottomCenter,
            [0.0, -18.0],
            [436.0, 68.0],
            "1:MAGNET  2:JETPACK  3:SHIELD",
            "Q:OVERCLOCK  SPC:JUMP",
            "dungeons.artifacts",
            "use_artifact",
            Some(neon_pink),
            0.92,
            0.9,
        );
        b.push(
            UiScreenKind::GameplayHud,
            UiWidgetKind::HealthHeartBar,
            "Shield Integrity",
            UiAnchor::TopRight,
            [-24.0, 20.0],
            [180.0, 74.0],
            "SHIELD 100%",
            "3 Lives Remaining",
            "player.hp",
            "",
            Some(neon_mint),
            0.94,
            0.95,
        );

        // InventoryModal
        b.push(
            UiScreenKind::InventoryModal,
            UiWidgetKind::HeroPortrait3D,
            "Runner Avatar",
            UiAnchor::MidLeft,
            [48.0, 0.0],
            [280.0, 440.0],
            "NEON RUNNER",
            "Speed Tier III",
            "hero.skin",
            "",
            Some(neon_cyan),
            0.94,
            1.0,
        );
        b.push(
            UiScreenKind::InventoryModal,
            UiWidgetKind::PanelFrame,
            "Upgrades Deck",
            UiAnchor::Center,
            [140.0, 0.0],
            [580.0, 440.0],
            "ARCADE UPGRADES",
            "Coin Magnet IV | Hoverboard II | Score Mult x4",
            "dungeons.inventory",
            "",
            Some(neon_pink),
            0.94,
            1.0,
        );

        // PauseOverlay
        b.push(
            UiScreenKind::PauseOverlay,
            UiWidgetKind::PanelFrame,
            "Arcade Pause Card",
            UiAnchor::Center,
            [0.0, -24.0],
            [460.0, 224.0],
            "RUN PAUSED",
            "Score 14,820 | 64 Coins Collected",
            "dungeons.summary",
            "",
            Some(neon_cyan),
            0.94,
            1.0,
        );
        b.push(
            UiScreenKind::PauseOverlay,
            UiWidgetKind::ActionButton,
            "Retry Run Button",
            UiAnchor::BottomCenter,
            [-116.0, -104.0],
            [200.0, 50.0],
            "RETRY RUN",
            "",
            "",
            "start_run",
            Some(neon_mint),
            0.96,
            1.0,
        );
        b.push(
            UiScreenKind::PauseOverlay,
            UiWidgetKind::ActionButton,
            "Exit Arcade Button",
            UiAnchor::BottomCenter,
            [116.0, -104.0],
            [200.0, 50.0],
            "BACK TO EDITOR",
            "",
            "",
            "quit_to_editor",
            Some(neon_pink),
            0.94,
            1.0,
        );

        b.finish()
    }

    /// Loads a [`UiStudioDocument`] from a `Sequence.extensions[UI_DESIGNER_EXTENSION_KEY]` JSON value.
    pub fn from_extension_value(val: &serde_json::Value) -> Self {
        let mut doc: Self = serde_json::from_value(val.clone()).unwrap_or_default();
        doc.grid_size = doc.grid_size.clamp(4.0, 64.0);
        doc.minimap_opacity = doc.minimap_opacity.clamp(0.15, 1.0);
        doc.hud_scale = doc.hud_scale.clamp(0.65, 1.5);
        let max_id = doc.widgets.iter().map(|w| w.id).max().unwrap_or(0);
        if doc.next_id <= max_id {
            doc.next_id = max_id + 1;
        }
        if let Some(sel) = doc.selected_widget_id
            && !doc.widgets.iter().any(|w| w.id == sel)
        {
            doc.selected_widget_id = None;
        }
        doc
    }

    /// Serializes this document for storage in `Sequence.extensions[UI_DESIGNER_EXTENSION_KEY]`.
    pub fn to_extension_value(&self) -> serde_json::Value {
        serde_json::to_value(self).unwrap_or(serde_json::Value::Null)
    }

    /// Adds a new widget of `kind` onto [`Self::active_screen`], selects it, and returns its ID.
    pub fn add_widget(&mut self, kind: UiWidgetKind) -> u32 {
        let id = self.next_id.max(
            self.widgets
                .iter()
                .map(|w| w.id)
                .max()
                .unwrap_or(0)
                .saturating_add(1),
        );
        self.next_id = id.saturating_add(1);

        let (_, _, accent, _, cta) = self.theme.palette();
        let accent_rgb = if kind == UiWidgetKind::ActionButton {
            color32_to_rgb_f32(cta)
        } else {
            color32_to_rgb_f32(accent)
        };
        let anchor = kind.default_anchor();
        let mut offset = anchor.default_inset_offset();
        // Cascade gently when adding multiple widgets to the same anchor.
        let same_anchor_count = self
            .widgets
            .iter()
            .filter(|w| w.screen == self.active_screen && w.anchor == anchor)
            .count() as f32;
        if same_anchor_count > 0.0 {
            let step = (self.grid_size.max(8.0) * 1.5).min(28.0);
            offset[0] += (same_anchor_count % 4.0) * step * 0.5;
            offset[1] += (same_anchor_count % 4.0) * step * 0.5;
        }

        let (label, subtitle, binding, action) = match kind {
            UiWidgetKind::TitleBanner => ("STUDIO EXPERIENCE", "CUSTOM TITLE BANNER", "", ""),
            UiWidgetKind::ActionButton => ("ACTION BUTTON", "", "", "fire_event:play"),
            UiWidgetKind::HealthHeartBar => ("100 / 100", "LV 1  XP 40%", "player.hp", ""),
            UiWidgetKind::ArtifactHotbar => (
                "1:SLOT A  2:SLOT B  3:SLOT C",
                "Q:POTION  SPC:ROLL",
                "dungeons.artifacts",
                "use_artifact",
            ),
            UiWidgetKind::MinimapBox => ("WORLD MINIMAP", "Live Radar", "dungeons.minimap", ""),
            UiWidgetKind::CurrencyStrip => (
                "100 EM | 24 ARR | 1 EP",
                "Resources",
                "dungeons.emeralds",
                "",
            ),
            UiWidgetKind::HeroPortrait3D => ("HERO", "LV 1  PWR 10", "hero.skin", ""),
            UiWidgetKind::ObjectivePill => {
                ("CURRENT OBJECTIVE", "Explore the area", "dungeons.zone", "")
            }
            UiWidgetKind::PanelFrame => ("PANEL TITLE", "Panel contents & slots", "", ""),
            UiWidgetKind::TextLabel => ("Custom Label", "", "", ""),
        };

        let opacity = if kind == UiWidgetKind::MinimapBox {
            self.minimap_opacity
        } else {
            default_widget_opacity()
        };

        let node = UiWidgetNode {
            id,
            name: format!("{} {}", kind.label(), id),
            screen: self.active_screen,
            kind,
            anchor,
            offset,
            size: kind.default_size(),
            visible: true,
            label: label.to_owned(),
            subtitle: subtitle.to_owned(),
            data_binding: binding.to_owned(),
            on_click_action: action.to_owned(),
            accent_rgb,
            opacity,
            font_scale: 1.0,
            animation: default_animation_for_widget(kind, kind.label()),
        };
        self.widgets.push(node);
        self.selected_widget_id = Some(id);
        id
    }

    /// Removes widget `id` if present. Returns `true` if a widget was deleted.
    pub fn remove_widget(&mut self, id: u32) -> bool {
        let Some(pos) = self.widgets.iter().position(|w| w.id == id) else {
            return false;
        };
        let removed_screen = self.widgets[pos].screen;
        self.widgets.remove(pos);
        if self.selected_widget_id == Some(id) {
            self.selected_widget_id = self
                .widgets
                .iter()
                .find(|w| w.screen == removed_screen)
                .map(|w| w.id);
        }
        true
    }

    /// Duplicates the currently selected widget, selects the copy, and returns its new ID.
    pub fn duplicate_selected(&mut self) -> Option<u32> {
        let sel_id = self.selected_widget_id?;
        let source = self.widgets.iter().find(|w| w.id == sel_id)?.clone();
        let new_id = self.next_id.max(
            self.widgets
                .iter()
                .map(|w| w.id)
                .max()
                .unwrap_or(0)
                .saturating_add(1),
        );
        self.next_id = new_id.saturating_add(1);

        let nudge = self.grid_size.clamp(8.0, 32.0);
        let mut copy = source;
        copy.id = new_id;
        copy.name = format!("{} Copy", copy.name);
        copy.offset[0] += nudge;
        copy.offset[1] += nudge;
        self.widgets.push(copy);
        self.selected_widget_id = Some(new_id);
        Some(new_id)
    }

    /// Applies `preset` to the document and harmonizes widget accents with the theme palette.
    pub fn apply_theme_preset(&mut self, preset: UiThemePreset) {
        self.theme = preset;
        let (_, _, accent, _, cta) = preset.palette();
        let accent_rgb = color32_to_rgb_f32(accent);
        let cta_rgb = color32_to_rgb_f32(cta);
        for w in &mut self.widgets {
            match w.kind {
                UiWidgetKind::ActionButton => {
                    if w.on_click_action == "start_run" || w.on_click_action == "fire_event:play" {
                        w.accent_rgb = cta_rgb;
                    }
                }
                UiWidgetKind::HealthHeartBar => {}
                _ => {
                    w.accent_rgb = accent_rgb;
                }
            }
        }
    }

    /// Computes the screen-space [`Rect`] of widget `w` inside a 16:9 `canvas` stage rect.
    pub fn widget_rect_in_canvas(&self, w: &UiWidgetNode, canvas: Rect) -> Rect {
        let sx = (canvas.width() / REFERENCE_CANVAS_W).max(1e-4);
        let sy = (canvas.height() / REFERENCE_CANVAS_H).max(1e-4);
        let (nx, ny) = w.anchor.norm_pos();
        let scale_mult = if w.screen == UiScreenKind::GameplayHud {
            self.hud_scale.clamp(0.5, 1.75)
        } else {
            1.0
        };
        let anchor_x = canvas.left() + canvas.width() * nx;
        let anchor_y = canvas.top() + canvas.height() * ny;
        let ww = (w.size[0].max(16.0) * sx * scale_mult).max(8.0);
        let wh = (w.size[1].max(16.0) * sy * scale_mult).max(8.0);
        let min_x = anchor_x + w.offset[0] * sx - ww * nx;
        let min_y = anchor_y + w.offset[1] * sy - wh * ny;
        Rect::from_min_size(Pos2::new(min_x, min_y), Vec2::new(ww, wh))
    }

    /// Returns an immutable reference to the currently selected widget, if any.
    pub fn selected_widget(&self) -> Option<&UiWidgetNode> {
        let id = self.selected_widget_id?;
        self.widgets.iter().find(|w| w.id == id)
    }

    /// Returns a mutable reference to the currently selected widget, if any.
    pub fn selected_widget_mut(&mut self) -> Option<&mut UiWidgetNode> {
        let id = self.selected_widget_id?;
        self.widgets.iter_mut().find(|w| w.id == id)
    }

    /// Reorders widget `id` up (`delta < 0`) or down (`delta > 0`) within its screen's layer stack.
    pub fn move_widget_layer(&mut self, id: u32, delta: isize) -> bool {
        let Some(cur_idx) = self.widgets.iter().position(|w| w.id == id) else {
            return false;
        };
        let screen = self.widgets[cur_idx].screen;
        let screen_indices: Vec<usize> = self
            .widgets
            .iter()
            .enumerate()
            .filter_map(|(i, w)| (w.screen == screen).then_some(i))
            .collect();
        let Some(pos_in_screen) = screen_indices.iter().position(|&i| i == cur_idx) else {
            return false;
        };
        let target_pos = pos_in_screen as isize + delta;
        if target_pos < 0 || target_pos >= screen_indices.len() as isize {
            return false;
        }
        let swap_idx = screen_indices[target_pos as usize];
        self.widgets.swap(cur_idx, swap_idx);
        true
    }

    /// Resets only the active screen's widgets back to the matching theme template defaults.
    pub fn reset_active_screen_to_theme_default(&mut self) {
        let screen = self.active_screen;
        let template = match self.theme {
            UiThemePreset::MinecraftDungeons => Self::dungeons_preset(),
            UiThemePreset::VanillaMinecraft | UiThemePreset::MinimalModern => {
                Self::vanilla_preset()
            }
            UiThemePreset::FantasyRpg => Self::rpg_preset(),
            UiThemePreset::ArcadeNeon => Self::arcade_preset(),
        };
        self.widgets.retain(|w| w.screen != screen);
        let mut next_id = self
            .next_id
            .max(self.widgets.iter().map(|w| w.id).max().unwrap_or(0) + 1);
        let mut first_added = None;
        for mut w in template.widgets.into_iter().filter(|w| w.screen == screen) {
            w.id = next_id;
            next_id += 1;
            if first_added.is_none() {
                first_added = Some(w.id);
            }
            self.widgets.push(w);
        }
        self.next_id = next_id;
        self.selected_widget_id = first_added;
        if self.theme == UiThemePreset::MinimalModern {
            self.apply_theme_preset(UiThemePreset::MinimalModern);
        }
    }

    /// Synchronizes any `MinimapBox` widget on `GameplayHud` with `minimap_corner` & `minimap_opacity`.
    pub fn sync_minimap_widget_from_overrides(&mut self) {
        for w in &mut self.widgets {
            if w.screen == UiScreenKind::GameplayHud && w.kind == UiWidgetKind::MinimapBox {
                w.opacity = self.minimap_opacity.clamp(0.15, 1.0);
                match self.minimap_corner.to_anchor() {
                    Some(anchor) => {
                        w.visible = true;
                        w.anchor = anchor;
                        w.offset = anchor.default_inset_offset();
                    }
                    None => {
                        w.visible = false;
                    }
                }
            }
        }
    }
}

// ============================================================================
//  PANE 1: HIERARCHY, TEMPLATE LOADER, SCREEN TABS & WIDGET PALETTE
// ============================================================================

/// Renders the dockable Hierarchy & Palette pane for the UI & Menu Designer.
///
/// Returns `true` when `doc` was modified.
pub fn draw_ui_designer_hierarchy(
    ui: &mut Ui,
    doc: &mut UiStudioDocument,
    project_name: &str,
) -> bool {
    let mut changed = false;
    let display_project = if project_name.trim().is_empty() {
        "Untitled"
    } else {
        project_name.trim()
    };

    ui.horizontal_wrapped(|ui| {
        status_pill(
            ui,
            &format!("Project UI: {display_project}"),
            PillTone::Info,
        );
    });
    ui.add_space(4.0);

    egui::ScrollArea::vertical()
        .id_salt("ui_designer_hierarchy_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            // ── Theme & 1-Click Templates ──────────────────────────────────────
            collapsible_section(
                ui,
                "ui_designer_theme_templates",
                "Theme & Templates",
                Some((doc.theme.label(), PillTone::Neutral)),
                true,
                |ui| {
                    property_row(ui, "Theme", Some("Color palette for canvas & HUD widgets"), |ui, w| {
                        let mut theme = doc.theme;
                        egui::ComboBox::from_id_salt("ui_designer_theme_combo")
                            .selected_text(theme.label())
                            .width(w)
                            .truncate()
                            .show_ui(ui, |ui| {
                                for preset in UiThemePreset::ALL {
                                    ui.selectable_value(&mut theme, preset, preset.label());
                                }
                            });
                        if theme != doc.theme {
                            doc.apply_theme_preset(theme);
                            changed = true;
                        }
                    });

                    ui.add_space(3.0);
                    ui.label(
                        RichText::new("Load 1-Click Template:")
                            .size(10.5)
                            .color(TEXT_MUTED),
                    );
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
                        let active_screen = doc.active_screen;
                        if styled_button(ui, "Dungeons", ButtonRole::Secondary).clicked() {
                            *doc = UiStudioDocument::dungeons_preset();
                            doc.active_screen = active_screen;
                            doc.selected_widget_id = doc
                                .widgets
                                .iter()
                                .find(|w| w.screen == active_screen)
                                .map(|w| w.id);
                            changed = true;
                        }
                        if styled_button(ui, "Vanilla", ButtonRole::Secondary).clicked() {
                            *doc = UiStudioDocument::vanilla_preset();
                            doc.active_screen = active_screen;
                            doc.selected_widget_id = doc
                                .widgets
                                .iter()
                                .find(|w| w.screen == active_screen)
                                .map(|w| w.id);
                            changed = true;
                        }
                        if styled_button(ui, "RPG", ButtonRole::Secondary).clicked() {
                            *doc = UiStudioDocument::rpg_preset();
                            doc.active_screen = active_screen;
                            doc.selected_widget_id = doc
                                .widgets
                                .iter()
                                .find(|w| w.screen == active_screen)
                                .map(|w| w.id);
                            changed = true;
                        }
                        if styled_button(ui, "Arcade", ButtonRole::Secondary).clicked() {
                            *doc = UiStudioDocument::arcade_preset();
                            doc.active_screen = active_screen;
                            doc.selected_widget_id = doc
                                .widgets
                                .iter()
                                .find(|w| w.screen == active_screen)
                                .map(|w| w.id);
                            changed = true;
                        }
                    });
                },
            );

            ui.add_space(4.0);

            // ── Screen Selector Tabs ───────────────────────────────────────────
            collapsible_section(
                ui,
                "ui_designer_screens",
                "Screens",
                Some((doc.active_screen.short_label(), PillTone::Success)),
                true,
                |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
                        for screen in UiScreenKind::ALL {
                            let is_active = doc.active_screen == screen;
                            let role = if is_active {
                                ButtonRole::Primary
                            } else {
                                ButtonRole::Secondary
                            };
                            if styled_button(ui, screen.short_label(), role).clicked() && !is_active
                            {
                                doc.active_screen = screen;
                                // Keep selection aligned with newly focused screen
                                let selected_on_screen = doc.selected_widget_id.is_some_and(|id| {
                                    doc.widgets
                                        .iter()
                                        .any(|w| w.id == id && w.screen == screen)
                                });
                                if !selected_on_screen {
                                    doc.selected_widget_id = doc
                                        .widgets
                                        .iter()
                                        .find(|w| w.screen == screen)
                                        .map(|w| w.id);
                                }
                                changed = true;
                            }
                        }
                    });
                },
            );

            ui.add_space(4.0);

            // ── + Add Widget Compact 2-Column Palette ──────────────────────────
            collapsible_section(
                ui,
                "ui_designer_add_widget",
                "+ Add Widget",
                Some(("10 Kinds", PillTone::Neutral)),
                true,
                |ui| {
                    let avail = ui.available_width().max(120.0);
                    let col_w = ((avail - 6.0) * 0.5).max(56.0);
                    egui::Grid::new("ui_designer_widget_palette_grid")
                        .num_columns(2)
                        .spacing([4.0, 4.0])
                        .show(ui, |ui| {
                            for (idx, kind) in UiWidgetKind::ALL.iter().enumerate() {
                                let btn = egui::Button::new(
                                    RichText::new(format!("+ {}", kind.short_label()))
                                        .size(11.0)
                                        .color(TEXT_PRIMARY),
                                )
                                .fill(BG_ELEVATED)
                                .stroke(Stroke::new(1.0, BORDER_SUBTLE))
                                .corner_radius(CornerRadius::same(CORNER_RADIUS_U8))
                                .min_size(Vec2::new(col_w, 22.0));
                                if ui
                                    .add(btn)
                                    .on_hover_text(format!("Add {} to {}", kind.label(), doc.active_screen.label()))
                                    .clicked()
                                {
                                    doc.add_widget(*kind);
                                    changed = true;
                                }
                                if idx % 2 == 1 {
                                    ui.end_row();
                                }
                            }
                        });
                },
            );

            ui.add_space(4.0);

            // ── Active Screen Widget Layer List ────────────────────────────────
            let screen_widget_ids: Vec<u32> = doc
                .widgets
                .iter()
                .filter(|w| w.screen == doc.active_screen)
                .map(|w| w.id)
                .collect();
            let count_badge = format!("{} items", screen_widget_ids.len());

            collapsible_section(
                ui,
                "ui_designer_layers",
                "Screen Layers",
                Some((count_badge.as_str(), PillTone::Info)),
                true,
                |ui| {
                    if screen_widget_ids.is_empty() {
                        ui.label(
                            RichText::new("No widgets on this screen. Add one from the palette above.")
                                .size(11.0)
                                .color(TEXT_MUTED),
                        );
                        return;
                    }

                    let mut action_select: Option<u32> = None;
                    let mut action_toggle_vis: Option<u32> = None;
                    let mut action_move: Option<(u32, isize)> = None;
                    let mut action_duplicate: Option<u32> = None;
                    let mut action_delete: Option<u32> = None;

                    for (layer_pos, &wid) in screen_widget_ids.iter().enumerate() {
                        let Some(w) = doc.widgets.iter().find(|item| item.id == wid) else {
                            continue;
                        };
                        let is_selected = doc.selected_widget_id == Some(wid);
                        let row_bg = if is_selected {
                            Color32::from_rgb(50, 68, 96)
                        } else {
                            BG_SURFACE
                        };
                        let row_border = if is_selected {
                            ACCENT_BLUE
                        } else {
                            BORDER_SUBTLE
                        };

                        Frame::new()
                            .fill(row_bg)
                            .stroke(Stroke::new(1.0, row_border))
                            .corner_radius(CornerRadius::same(CORNER_RADIUS_U8))
                            .inner_margin(Margin::symmetric(5, 3))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 3.0;

                                    // Visibility toggle ([V] / [-])
                                    let vis_text = if w.visible { "[V]" } else { "[-]" };
                                    let vis_col = if w.visible {
                                        ACCENT_GREEN_BRIGHT
                                    } else {
                                        TEXT_MUTED
                                    };
                                    let vis_btn = egui::Button::new(
                                        RichText::new(vis_text).monospace().size(10.5).color(vis_col),
                                    )
                                    .fill(BG_VOID)
                                    .stroke(Stroke::new(1.0, BORDER_SUBTLE))
                                    .corner_radius(CornerRadius::same(2));
                                    if ui
                                        .add(vis_btn)
                                        .on_hover_text("Toggle widget visibility")
                                        .clicked()
                                    {
                                        action_toggle_vis = Some(wid);
                                    }

                                    // Clickable name + kind tag
                                    let name_w = (ui.available_width() - 88.0).max(40.0);
                                    let name_color = if w.visible {
                                        TEXT_PRIMARY
                                    } else {
                                        TEXT_MUTED
                                    };
                                    let label_resp = ui.add_sized(
                                        Vec2::new(name_w, 20.0),
                                        egui::Button::new(
                                            RichText::new(&w.name).size(11.0).color(name_color),
                                        )
                                        .fill(Color32::TRANSPARENT)
                                        .stroke(Stroke::NONE)
                                        .truncate(),
                                    );
                                    if label_resp
                                        .on_hover_text(format!("{} ({})", w.name, w.kind.label()))
                                        .clicked()
                                    {
                                        action_select = Some(wid);
                                    }

                                    // Layer ordering + duplicate + delete micro-buttons
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            ui.spacing_mut().item_spacing.x = 2.0;

                                            if mini_layer_btn(ui, "x", DANGER_RED, true, "Delete widget") {
                                                action_delete = Some(wid);
                                            }
                                            if mini_layer_btn(ui, "+", TEXT_SECONDARY, true, "Duplicate widget") {
                                                action_duplicate = Some(wid);
                                            }
                                            let can_down = layer_pos + 1 < screen_widget_ids.len();
                                            if mini_layer_btn(ui, "v", TEXT_SECONDARY, can_down, "Move layer forward") {
                                                action_move = Some((wid, 1));
                                            }
                                            let can_up = layer_pos > 0;
                                            if mini_layer_btn(ui, "^", TEXT_SECONDARY, can_up, "Move layer back") {
                                                action_move = Some((wid, -1));
                                            }
                                        },
                                    );
                                });
                            });
                    }

                    if let Some(wid) = action_select
                        && doc.selected_widget_id != Some(wid)
                    {
                        doc.selected_widget_id = Some(wid);
                        changed = true;
                    }
                    if let Some(wid) = action_toggle_vis
                        && let Some(w) = doc.widgets.iter_mut().find(|w| w.id == wid)
                    {
                        w.visible = !w.visible;
                        changed = true;
                    }
                    if let Some((wid, delta)) = action_move
                        && doc.move_widget_layer(wid, delta)
                    {
                        changed = true;
                    }
                    if let Some(wid) = action_duplicate {
                        doc.selected_widget_id = Some(wid);
                        if doc.duplicate_selected().is_some() {
                            changed = true;
                        }
                    }
                    if let Some(wid) = action_delete
                        && doc.remove_widget(wid)
                    {
                        changed = true;
                    }
                },
            );
        });

    changed
}

fn mini_layer_btn(ui: &mut Ui, label: &str, color: Color32, enabled: bool, tooltip: &str) -> bool {
    let fg = if enabled { color } else { TEXT_MUTED };
    let btn = egui::Button::new(RichText::new(label).monospace().size(10.0).color(fg))
        .fill(if enabled { BG_ELEVATED } else { BG_PANEL })
        .stroke(Stroke::new(1.0, BORDER_SUBTLE))
        .corner_radius(CornerRadius::same(2))
        .min_size(Vec2::new(18.0, 18.0));
    ui.add_enabled(enabled, btn)
        .on_hover_text(tooltip)
        .clicked()
}

// ============================================================================
//  PANE 2: INTERACTIVE 16:9 WYSIWYG CANVAS STAGE + CUSTOM PAINTER ARTWORK
// ============================================================================

// ============================================================================
//  LIVE REACTIVE ANIMATION PREVIEW BANK (STORED IN EGUI CONTEXT DATA)
// ============================================================================

const UI_STUDIO_PREVIEW_ANIM_KEY: &str = "mcbox_ui_studio_preview_anim_state";

#[derive(Clone, Copy, Debug, PartialEq)]
enum UiPreviewForcedMode {
    Select { elapsed_s: f32 },
    Exit { elapsed_s: f32 },
}

#[derive(Clone, Debug, Default)]
struct UiStudioPreviewAnim {
    animator: UiReactiveAnimator,
    last_screen: Option<UiScreenKind>,
    forced_mode: BTreeMap<u32, UiPreviewForcedMode>,
}

impl UiStudioPreviewAnim {
    fn id() -> Id {
        Id::unique(UI_STUDIO_PREVIEW_ANIM_KEY)
    }

    fn key(widget_id: u32) -> String {
        format!("studio_widget_{widget_id}")
    }

    fn take(ctx: &egui::Context) -> Self {
        ctx.data_mut(|d| std::mem::take(d.get_temp_mut_or_default::<Self>(Self::id())))
    }

    fn store(ctx: &egui::Context, state: Self) {
        ctx.data_mut(|d| d.insert_temp(Self::id(), state));
    }

    fn trigger_enter(&mut self, widget_id: u32) {
        self.forced_mode.remove(&widget_id);
        self.animator.trigger_enter(&Self::key(widget_id));
    }

    fn trigger_select(&mut self, widget_id: u32) {
        self.forced_mode
            .insert(widget_id, UiPreviewForcedMode::Select { elapsed_s: 0.0 });
        self.animator.trigger_select(&Self::key(widget_id));
    }

    fn trigger_exit(&mut self, widget_id: u32) {
        self.forced_mode
            .insert(widget_id, UiPreviewForcedMode::Exit { elapsed_s: 0.0 });
        self.animator.trigger_exit(&Self::key(widget_id));
    }

    fn reset_widget(&mut self, widget_id: u32, cfg: &UiReactionConfig) {
        self.forced_mode.remove(&widget_id);
        let st = self.animator.states.entry(Self::key(widget_id)).or_default();
        st.age_s = cfg.enter_delay_s + cfg.enter_duration_s + 1.0;
        st.hover_t = 0.0;
        st.press_t = 0.0;
        st.sheen_t = -1.0;
        st.was_hovered = false;
        st.select_t = 0.0;
        st.exit_t = 0.0;
        st.pulse_t = 0.0;
        st.phase = UiAnimPhase::Idle;
    }
}

#[derive(Clone, Copy, Debug)]
enum CanvasDragMode {
    Move {
        widget_id: u32,
        start_offset: [f32; 2],
        accum_px: Vec2,
    },
    Resize {
        widget_id: u32,
        start_offset: [f32; 2],
        start_size: [f32; 2],
        accum_px: Vec2,
    },
}

/// Renders the centered 16:9 WYSIWYG interactive canvas stage with full direct manipulation.
///
/// Returns `true` when `doc` was modified.
pub fn draw_ui_designer_canvas(ui: &mut Ui, doc: &mut UiStudioDocument) -> bool {
    let mut changed = false;

    // Estimate stage rect size ahead of toolbar so we can display live zoom percentage
    let avail_after_toolbar_w = (ui.available_width() - 24.0).max(200.0);
    let avail_after_toolbar_h = (ui.available_height() - 56.0).max(120.0);
    let preview_stage_w = avail_after_toolbar_w.min(avail_after_toolbar_h * (16.0 / 9.0));
    let zoom_pct = ((preview_stage_w / REFERENCE_CANVAS_W) * 100.0).round() as i32;

    // ── Slim Top Toolbar ───────────────────────────────────────────────────────
    Frame::new()
        .fill(BG_SURFACE)
        .stroke(Stroke::new(1.0, BORDER_SUBTLE))
        .corner_radius(CornerRadius::same(CORNER_RADIUS_U8))
        .inner_margin(Margin::symmetric(6, 4))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(5.0, 4.0);
                status_pill(ui, doc.active_screen.label(), PillTone::Info);

                let grid_role = if doc.show_grid {
                    ButtonRole::Primary
                } else {
                    ButtonRole::Secondary
                };
                if styled_button(ui, "Grid", grid_role).clicked() {
                    doc.show_grid = !doc.show_grid;
                    changed = true;
                }

                let snap_role = if doc.snap_to_grid {
                    ButtonRole::Primary
                } else {
                    ButtonRole::Secondary
                };
                if styled_button(ui, "Snap", snap_role).clicked() {
                    doc.snap_to_grid = !doc.snap_to_grid;
                    changed = true;
                }

                let safe_role = if doc.show_safe_area {
                    ButtonRole::Primary
                } else {
                    ButtonRole::Secondary
                };
                if styled_button(ui, "Safe Area", safe_role).clicked() {
                    doc.show_safe_area = !doc.show_safe_area;
                    changed = true;
                }

                status_pill(
                    ui,
                    &format!("16:9 Stage {}%", zoom_pct.max(10)),
                    PillTone::Neutral,
                );

                let has_selected = doc.selected_widget().is_some();
                if ui
                    .add_enabled(
                        has_selected,
                        egui::Button::new(RichText::new("Duplicate").size(11.5).color(TEXT_PRIMARY))
                            .fill(BG_ELEVATED)
                            .stroke(Stroke::new(1.0, BORDER_SUBTLE))
                            .corner_radius(CornerRadius::same(CORNER_RADIUS_U8)),
                    )
                    .clicked()
                    && doc.duplicate_selected().is_some()
                {
                    changed = true;
                }

                if has_selected {
                    if styled_button(ui, "Delete", ButtonRole::Danger).clicked()
                        && let Some(sel) = doc.selected_widget_id
                        && doc.remove_widget(sel)
                    {
                        changed = true;
                    }
                } else {
                    let _ = ui.add_enabled(
                        false,
                        egui::Button::new(RichText::new("Delete").size(11.5).color(TEXT_MUTED))
                            .fill(BG_PANEL)
                            .stroke(Stroke::new(1.0, BORDER_SUBTLE))
                            .corner_radius(CornerRadius::same(CORNER_RADIUS_U8)),
                    );
                }

                if styled_button(ui, "Reset Screen", ButtonRole::Secondary).clicked() {
                    doc.reset_active_screen_to_theme_default();
                    changed = true;
                }
            });
        });

    ui.add_space(4.0);

    // ── Centered 16:9 WYSIWYG Stage Allocation ─────────────────────────────────
    let avail = ui.available_size();
    let mat_size = Vec2::new(avail.x.max(240.0), avail.y.max(150.0));
    let (mat_rect, _mat_resp) = ui.allocate_exact_size(mat_size, Sense::hover());

    // Paint dark mat surrounding the 16:9 stage
    let painter = ui.painter();
    painter.rect(
        mat_rect,
        CornerRadius::same(CORNER_RADIUS_U8),
        BG_VOID,
        Stroke::new(1.0, BORDER_SUBTLE),
        StrokeKind::Inside,
    );

    let inner_mat = mat_rect.shrink(10.0);
    let aspect = REFERENCE_CANVAS_W / REFERENCE_CANVAS_H;
    let stage_w = inner_mat.width().min(inner_mat.height() * aspect).max(160.0);
    let stage_h = (stage_w / aspect).max(90.0);
    let stage_rect = Rect::from_center_size(inner_mat.center(), Vec2::new(stage_w, stage_h));

    let sx = (stage_rect.width() / REFERENCE_CANVAS_W).max(1e-4);
    let sy = (stage_rect.height() / REFERENCE_CANVAS_H).max(1e-4);

    // ── Direct Manipulation Interaction (Unified Hit-Test) ─────────────────────
    let stage_id = ui.scope_id().with("ui_designer_stage_interact");
    let drag_state_id = stage_id.with("drag_mode");
    let stage_resp = ui.interact(stage_rect, stage_id, Sense::click_and_drag());

    // Compute visible widgets & their canvas rects in draw order
    let visible_widgets: Vec<(u32, Rect)> = doc
        .widgets
        .iter()
        .filter(|w| w.screen == doc.active_screen && w.visible)
        .map(|w| (w.id, doc.widget_rect_in_canvas(w, stage_rect)))
        .collect();

    let selected_handle_rect: Option<(u32, Rect)> = doc.selected_widget_id.and_then(|sel_id| {
        visible_widgets
            .iter()
            .find(|(id, _)| *id == sel_id)
            .map(|(id, r)| {
                (
                    *id,
                    Rect::from_center_size(Pos2::new(r.right(), r.bottom()), Vec2::splat(14.0)),
                )
            })
    });

    // Update hover cursor feedback
    if let Some(hover_pos) = stage_resp.hover_pos() {
        let active_drag: Option<CanvasDragMode> = ui.ctx().data(|d| d.get_temp(drag_state_id));
        if matches!(active_drag, Some(CanvasDragMode::Resize { .. })) {
            ui.ctx().set_cursor_icon(CursorIcon::ResizeNwSe);
        } else if matches!(active_drag, Some(CanvasDragMode::Move { .. })) {
            ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        } else if selected_handle_rect.is_some_and(|(_, hr)| hr.contains(hover_pos)) {
            ui.ctx().set_cursor_icon(CursorIcon::ResizeNwSe);
        } else if visible_widgets
            .iter()
            .rev()
            .any(|(_, r)| r.contains(hover_pos))
        {
            ui.ctx().set_cursor_icon(CursorIcon::Grab);
        }
    }

    // Drag start: priority 1 = selected bottom-right resize handle, priority 2 = topmost widget
    if stage_resp.drag_started_by(PointerButton::Primary) {
        let press_pos = ui
            .input(|i| i.pointer.press_origin())
            .or_else(|| stage_resp.interact_pointer_pos());
        if let Some(pos) = press_pos {
            if let Some((sel_id, handle_rect)) = selected_handle_rect
                && handle_rect.contains(pos)
                && let Some(w) = doc.widgets.iter().find(|w| w.id == sel_id)
            {
                ui.ctx().data_mut(|d| {
                    d.insert_temp(
                        drag_state_id,
                        CanvasDragMode::Resize {
                            widget_id: sel_id,
                            start_offset: w.offset,
                            start_size: w.size,
                            accum_px: Vec2::ZERO,
                        },
                    );
                });
            } else if let Some(&(hit_id, _)) =
                visible_widgets.iter().rev().find(|(_, r)| r.contains(pos))
            {
                if doc.selected_widget_id != Some(hit_id) {
                    doc.selected_widget_id = Some(hit_id);
                    changed = true;
                }
                if let Some(w) = doc.widgets.iter().find(|w| w.id == hit_id) {
                    ui.ctx().data_mut(|d| {
                        d.insert_temp(
                            drag_state_id,
                            CanvasDragMode::Move {
                                widget_id: hit_id,
                                start_offset: w.offset,
                                accum_px: Vec2::ZERO,
                            },
                        );
                    });
                }
            } else if doc.selected_widget_id.is_some() {
                doc.selected_widget_id = None;
                changed = true;
            }
        }
    }

    // Active drag move / resize
    if stage_resp.dragged_by(PointerButton::Primary) {
        let delta = stage_resp.drag_delta();
        if delta != Vec2::ZERO
            && let Some(mut mode) = ui.ctx().data(|d| d.get_temp::<CanvasDragMode>(drag_state_id))
        {
            let grid = doc.grid_size.clamp(4.0, 64.0);
            let snap = doc.snap_to_grid;
            let hud_scale = doc.hud_scale.clamp(0.5, 1.75);
            match &mut mode {
                CanvasDragMode::Move {
                    widget_id,
                    start_offset,
                    accum_px,
                } => {
                    *accum_px += delta;
                    if let Some(w) = doc.widgets.iter_mut().find(|w| w.id == *widget_id) {
                        let mut ox = start_offset[0] + accum_px.x / sx;
                        let mut oy = start_offset[1] + accum_px.y / sy;
                        if snap {
                            ox = (ox / grid).round() * grid;
                            oy = (oy / grid).round() * grid;
                        }
                        let new_off = [
                            ox.clamp(-REFERENCE_CANVAS_W, REFERENCE_CANVAS_W),
                            oy.clamp(-REFERENCE_CANVAS_H, REFERENCE_CANVAS_H),
                        ];
                        if new_off != w.offset {
                            w.offset = new_off;
                            changed = true;
                        }
                    }
                }
                CanvasDragMode::Resize {
                    widget_id,
                    start_offset,
                    start_size,
                    accum_px,
                } => {
                    *accum_px += delta;
                    if let Some(w) = doc.widgets.iter_mut().find(|w| w.id == *widget_id) {
                        let scale_mult = if w.screen == UiScreenKind::GameplayHud {
                            hud_scale
                        } else {
                            1.0
                        };
                        let mut nw = (start_size[0] + accum_px.x / (sx * scale_mult))
                            .clamp(32.0, REFERENCE_CANVAS_W);
                        let mut nh = (start_size[1] + accum_px.y / (sy * scale_mult))
                            .clamp(20.0, REFERENCE_CANVAS_H);
                        if snap {
                            nw = ((nw / grid).round() * grid).clamp(32.0, REFERENCE_CANVAS_W);
                            nh = ((nh / grid).round() * grid).clamp(20.0, REFERENCE_CANVAS_H);
                        }
                        let (nx, ny) = w.anchor.norm_pos();
                        let dw = nw - start_size[0];
                        let dh = nh - start_size[1];
                        let new_size = [nw, nh];
                        let new_off = [
                            start_offset[0] + dw * scale_mult * nx,
                            start_offset[1] + dh * scale_mult * ny,
                        ];
                        if new_size != w.size || new_off != w.offset {
                            w.size = new_size;
                            w.offset = new_off;
                            changed = true;
                        }
                    }
                }
            }
            ui.ctx().data_mut(|d| d.insert_temp(drag_state_id, mode));
        }
    }

    if stage_resp.drag_stopped() {
        ui.ctx()
            .data_mut(|d| d.remove::<CanvasDragMode>(drag_state_id));
    }

    // Simple click without drag -> select topmost widget or clear selection
    if stage_resp.clicked_by(PointerButton::Primary)
        && let Some(pos) = stage_resp.interact_pointer_pos()
    {
        if let Some(&(hit_id, _)) = visible_widgets.iter().rev().find(|(_, r)| r.contains(pos)) {
            if doc.selected_widget_id != Some(hit_id) {
                doc.selected_widget_id = Some(hit_id);
                changed = true;
            }
        } else if doc.selected_widget_id.is_some() {
            doc.selected_widget_id = None;
            changed = true;
        }
    }

    // ── Paint Stage Backdrop, Grid, Safe Area & Anchor Ticks ───────────────────
    if ui.is_rect_visible(stage_rect) {
        let stage_painter = ui.painter().with_clip_rect(stage_rect);
        paint_minecraft_dusk_backdrop(&stage_painter, stage_rect, doc.theme);

        if doc.show_grid {
            paint_canvas_grid(&stage_painter, stage_rect, doc.grid_size, sx, sy);
        }
        if doc.show_safe_area {
            paint_title_safe_guide(&stage_painter, stage_rect);
        }
        paint_nine_anchor_ticks(&stage_painter, stage_rect);

        // Step live reactive UI animations for every visible widget on the active screen
        let dt = ui.input(|i| i.stable_dt.max(1.0 / 120.0)).min(0.05);
        let time_s = ui.input(|i| i.time as f32);
        let active_drag: Option<CanvasDragMode> = ui.ctx().data(|d| d.get_temp(drag_state_id));
        let hovered_widget_id: Option<u32> = if active_drag.is_none() {
            stage_resp.hover_pos().and_then(|hp| {
                visible_widgets
                    .iter()
                    .rev()
                    .find(|(_, r)| r.contains(hp))
                    .map(|(id, _)| *id)
            })
        } else {
            None
        };
        let primary_down = ui.input(|i| i.pointer.primary_down());

        let mut preview = UiStudioPreviewAnim::take(ui.ctx());
        if preview.last_screen != Some(doc.active_screen) {
            preview.last_screen = Some(doc.active_screen);
            preview.animator.reset_all();
            preview.forced_mode.clear();
        }

        let stage_s = sx.min(sy);
        let mut any_animating = false;

        // Paint every visible widget on the active screen with custom artwork + live reactions
        for w in doc
            .widgets
            .iter()
            .filter(|w| w.screen == doc.active_screen && w.visible)
        {
            let wrect = doc.widget_rect_in_canvas(w, stage_rect);
            let key = UiStudioPreviewAnim::key(w.id);

            let mut forced_selected = false;
            let mut forced_exiting = false;
            let mut clear_mode_to_enter = false;
            let mut clear_mode_to_idle = false;

            if let Some(mode) = preview.forced_mode.get_mut(&w.id) {
                match mode {
                    UiPreviewForcedMode::Select { elapsed_s } => {
                        *elapsed_s += dt;
                        forced_selected = true;
                        if *elapsed_s >= (w.animation.select_duration_s + 0.35).max(0.55) {
                            clear_mode_to_idle = true;
                        }
                    }
                    UiPreviewForcedMode::Exit { elapsed_s } => {
                        *elapsed_s += dt;
                        forced_exiting = true;
                        if *elapsed_s >= (w.animation.exit_duration_s + 0.45).max(0.65) {
                            clear_mode_to_enter = true;
                        }
                    }
                }
            }

            let should_step = w.animation.is_animated()
                || forced_selected
                || forced_exiting
                || preview.animator.states.contains_key(&key);

            let mut tr = if should_step {
                let is_hovered = hovered_widget_id == Some(w.id);
                let is_pressed = is_hovered && primary_down;
                preview.animator.step_widget(
                    &key,
                    dt,
                    is_hovered,
                    is_pressed,
                    forced_selected,
                    forced_exiting,
                    false,
                    &w.animation,
                )
            } else {
                UiTransform2D::default()
            };

            if clear_mode_to_idle {
                preview.reset_widget(w.id, &w.animation);
            } else if clear_mode_to_enter {
                if w.animation.enter_preset != UiMotionPreset::None {
                    preview.trigger_enter(w.id);
                } else {
                    preview.reset_widget(w.id, &w.animation);
                }
            }

            if should_step {
                let state_busy = preview.animator.states.get(&key).is_some_and(|st| {
                    st.hover_t > 0.005
                        || st.press_t > 0.005
                        || st.pulse_t > 0.005
                        || (st.sheen_t >= -0.25 && st.sheen_t <= 1.25)
                });
                if matches!(
                    tr.phase,
                    UiAnimPhase::Entering
                        | UiAnimPhase::Hovered
                        | UiAnimPhase::Pressed
                        | UiAnimPhase::Selected
                        | UiAnimPhase::Exiting
                ) || forced_selected
                    || forced_exiting
                    || tr.flash > 0.01
                    || w.animation.enter_preset == UiMotionPreset::GlowPulse
                    || state_busy
                {
                    any_animating = true;
                }
            }

            tr.offset *= stage_s;
            let anim_rect = tr.apply_to_rect(wrect);
            if tr.alpha > 0.01 {
                if tr.glow > 0.05 {
                    let glow_col = tr.apply_alpha(rgb_f32_to_color32(
                        w.accent_rgb,
                        (tr.glow * 0.55).clamp(0.0, 0.7),
                    ));
                    stage_painter.rect_stroke(
                        anim_rect.expand(2.0),
                        CornerRadius::same(4),
                        Stroke::new(2.0, glow_col),
                        StrokeKind::Outside,
                    );
                }
                let widget_painter = stage_painter.with_clip_rect(anim_rect.intersect(stage_rect));
                paint_widget_artwork(&widget_painter, anim_rect, w, doc.theme, stage_s, tr);

                if tr.sheen_t >= -0.25 && tr.sheen_t <= 1.25 {
                    paint_sheen_sweep(
                        &stage_painter,
                        anim_rect.intersect(stage_rect),
                        tr.sheen_t,
                        tr.alpha,
                    );
                }
                if tr.flash > 0.01 {
                    paint_select_burst(&stage_painter, anim_rect, tr.flash, time_s);
                }
            }
        }

        UiStudioPreviewAnim::store(ui.ctx(), preview);
        if any_animating {
            ui.ctx().request_repaint();
        }

        // Paint crisp selection overlay, anchor tether line, and 4 corner resize handles on top
        if let Some(sel) = doc
            .selected_widget()
            .filter(|w| w.screen == doc.active_screen && w.visible)
        {
            let wrect = doc.widget_rect_in_canvas(sel, stage_rect);
            paint_selection_gizmo(&stage_painter, stage_rect, wrect, sel);
        }

        // Crisp stage border frame
        ui.painter().rect(
            stage_rect,
            CornerRadius::ZERO,
            Color32::TRANSPARENT,
            Stroke::new(1.5, BORDER_STRONG),
            StrokeKind::Inside,
        );
    }

    changed
}

fn paint_minecraft_dusk_backdrop(painter: &Painter, rect: Rect, theme: UiThemePreset) {
    let (sky_top, sky_mid, horizon, hill_far, hill_near, campfire_glow) = match theme {
        UiThemePreset::MinecraftDungeons => (
            Color32::from_rgb(16, 17, 29),
            Color32::from_rgb(28, 25, 44),
            Color32::from_rgb(56, 38, 48),
            Color32::from_rgb(24, 28, 36),
            Color32::from_rgb(17, 21, 24),
            Color32::from_rgba_unmultiplied(238, 140, 48, 38),
        ),
        UiThemePreset::VanillaMinecraft => (
            Color32::from_rgb(24, 34, 52),
            Color32::from_rgb(38, 52, 72),
            Color32::from_rgb(66, 78, 86),
            Color32::from_rgb(34, 48, 38),
            Color32::from_rgb(24, 34, 28),
            Color32::from_rgba_unmultiplied(128, 204, 92, 24),
        ),
        UiThemePreset::FantasyRpg => (
            Color32::from_rgb(20, 16, 32),
            Color32::from_rgb(36, 26, 48),
            Color32::from_rgb(68, 46, 52),
            Color32::from_rgb(28, 22, 34),
            Color32::from_rgb(20, 16, 24),
            Color32::from_rgba_unmultiplied(226, 168, 66, 34),
        ),
        UiThemePreset::ArcadeNeon => (
            Color32::from_rgb(9, 10, 22),
            Color32::from_rgb(18, 14, 38),
            Color32::from_rgb(46, 18, 64),
            Color32::from_rgb(14, 20, 38),
            Color32::from_rgb(10, 14, 26),
            Color32::from_rgba_unmultiplied(56, 214, 238, 32),
        ),
        UiThemePreset::MinimalModern => (
            Color32::from_rgb(22, 24, 28),
            Color32::from_rgb(28, 30, 36),
            Color32::from_rgb(36, 40, 48),
            Color32::from_rgb(26, 28, 33),
            Color32::from_rgb(20, 22, 26),
            Color32::from_rgba_unmultiplied(76, 134, 214, 24),
        ),
    };

    // Sky horizon bands
    let h = rect.height();
    let w = rect.width();
    painter.rect_filled(
        Rect::from_min_size(rect.min, Vec2::new(w, h * 0.42)),
        CornerRadius::ZERO,
        sky_top,
    );
    painter.rect_filled(
        Rect::from_min_size(Pos2::new(rect.left(), rect.top() + h * 0.36), Vec2::new(w, h * 0.28)),
        CornerRadius::ZERO,
        sky_mid,
    );
    painter.rect_filled(
        Rect::from_min_size(Pos2::new(rect.left(), rect.top() + h * 0.56), Vec2::new(w, h * 0.14)),
        CornerRadius::ZERO,
        horizon,
    );

    // Subtle square moon / lantern stars
    let star_col = Color32::from_rgba_unmultiplied(228, 232, 248, 52);
    for &(nx, ny, sz) in &[
        (0.14_f32, 0.16_f32, 2.5_f32),
        (0.28, 0.11, 2.0),
        (0.42, 0.22, 2.0),
        (0.68, 0.14, 3.0),
        (0.82, 0.20, 2.0),
        (0.91, 0.12, 2.5),
    ] {
        painter.rect_filled(
            Rect::from_center_size(
                Pos2::new(rect.left() + w * nx, rect.top() + h * ny),
                Vec2::splat(sz),
            ),
            CornerRadius::ZERO,
            star_col,
        );
    }

    // Blocky Minecraft voxel silhouette ridge (far)
    let ridge_steps: &[(f32, f32)] = &[
        (0.00, 0.64),
        (0.12, 0.58),
        (0.22, 0.62),
        (0.36, 0.54),
        (0.50, 0.60),
        (0.66, 0.55),
        (0.80, 0.61),
        (0.92, 0.56),
        (1.00, 0.64),
    ];
    for pair in ridge_steps.windows(2) {
        let x0 = rect.left() + w * pair[0].0;
        let x1 = rect.left() + w * pair[1].0;
        let y_top = rect.top() + h * pair[0].1;
        painter.rect_filled(
            Rect::from_min_max(Pos2::new(x0, y_top), Pos2::new(x1 + 1.0, rect.bottom())),
            CornerRadius::ZERO,
            hill_far,
        );
    }

    // Foreground ground plane
    painter.rect_filled(
        Rect::from_min_max(
            Pos2::new(rect.left(), rect.top() + h * 0.72),
            rect.max,
        ),
        CornerRadius::ZERO,
        hill_near,
    );

    // Subtle warm campfire ambient glow near center-lower stage
    let glow_center = Pos2::new(rect.center().x, rect.top() + h * 0.70);
    painter.circle_filled(glow_center, (w * 0.16).max(24.0), campfire_glow);
    painter.circle_filled(
        glow_center,
        (w * 0.07).max(12.0),
        with_alpha(campfire_glow, 0.22),
    );
}

fn paint_canvas_grid(painter: &Painter, rect: Rect, grid_size: f32, sx: f32, sy: f32) {
    let step_x = (grid_size.clamp(4.0, 64.0) * sx).max(6.0);
    let step_y = (grid_size.clamp(4.0, 64.0) * sy).max(6.0);
    let minor = Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 14));
    let major = Stroke::new(1.0, Color32::from_rgba_unmultiplied(112, 168, 224, 42));

    let mut x = rect.left() + step_x;
    while x < rect.right() {
        painter.line_segment([Pos2::new(x, rect.top()), Pos2::new(x, rect.bottom())], minor);
        x += step_x;
    }
    let mut y = rect.top() + step_y;
    while y < rect.bottom() {
        painter.line_segment([Pos2::new(rect.left(), y), Pos2::new(rect.right(), y)], minor);
        y += step_y;
    }

    // Center alignment crosshairs
    let c = rect.center();
    painter.line_segment([Pos2::new(c.x, rect.top()), Pos2::new(c.x, rect.bottom())], major);
    painter.line_segment([Pos2::new(rect.left(), c.y), Pos2::new(rect.right(), c.y)], major);
}

fn paint_dashed_line(painter: &Painter, a: Pos2, b: Pos2, dash: f32, gap: f32, stroke: Stroke) {
    let diff = b - a;
    let total = diff.length();
    if total < 1e-3 {
        return;
    }
    let dir = diff / total;
    let mut dist = 0.0;
    while dist < total {
        let end = (dist + dash).min(total);
        painter.line_segment([a + dir * dist, a + dir * end], stroke);
        dist += dash + gap;
    }
}

fn paint_title_safe_guide(painter: &Painter, rect: Rect) {
    let inset_x = rect.width() * 0.05;
    let inset_y = rect.height() * 0.05;
    let safe = Rect::from_min_max(
        Pos2::new(rect.left() + inset_x, rect.top() + inset_y),
        Pos2::new(rect.right() - inset_x, rect.bottom() - inset_y),
    );
    let stroke = Stroke::new(1.0, Color32::from_rgba_unmultiplied(228, 176, 68, 92));
    paint_dashed_line(painter, safe.left_top(), safe.right_top(), 6.0, 5.0, stroke);
    paint_dashed_line(painter, safe.right_top(), safe.right_bottom(), 6.0, 5.0, stroke);
    paint_dashed_line(painter, safe.right_bottom(), safe.left_bottom(), 6.0, 5.0, stroke);
    paint_dashed_line(painter, safe.left_bottom(), safe.left_top(), 6.0, 5.0, stroke);
    painter.text(
        Pos2::new(safe.left() + 4.0, safe.top() + 2.0),
        Align2::LEFT_TOP,
        "90% SAFE",
        FontId::monospace(9.0),
        Color32::from_rgba_unmultiplied(228, 176, 68, 145),
    );
}

fn paint_nine_anchor_ticks(painter: &Painter, rect: Rect) {
    let tick_col = Color32::from_rgba_unmultiplied(180, 196, 214, 96);
    let stroke = Stroke::new(1.0, tick_col);
    for anchor in UiAnchor::ALL {
        let (nx, ny) = anchor.norm_pos();
        let p = Pos2::new(
            rect.left() + rect.width() * nx,
            rect.top() + rect.height() * ny,
        );
        let r = 4.0;
        painter.line_segment([Pos2::new(p.x - r, p.y), Pos2::new(p.x + r, p.y)], stroke);
        painter.line_segment([Pos2::new(p.x, p.y - r), Pos2::new(p.x, p.y + r)], stroke);
    }
}

fn paint_selection_gizmo(painter: &Painter, stage: Rect, wrect: Rect, w: &UiWidgetNode) {
    let (nx, ny) = w.anchor.norm_pos();
    let anchor_pt = Pos2::new(
        stage.left() + stage.width() * nx,
        stage.top() + stage.height() * ny,
    );
    let widget_pivot = Pos2::new(
        wrect.left() + wrect.width() * nx,
        wrect.top() + wrect.height() * ny,
    );

    // Anchor tether dashed line + amber diamond anchor marker
    paint_dashed_line(
        painter,
        anchor_pt,
        widget_pivot,
        4.0,
        3.0,
        Stroke::new(1.25, Color32::from_rgba_unmultiplied(228, 176, 68, 210)),
    );
    let d = 4.5;
    let diamond = vec![
        Pos2::new(anchor_pt.x, anchor_pt.y - d),
        Pos2::new(anchor_pt.x + d, anchor_pt.y),
        Pos2::new(anchor_pt.x, anchor_pt.y + d),
        Pos2::new(anchor_pt.x - d, anchor_pt.y),
    ];
    painter.add(Shape::convex_polygon(
        diamond,
        AMBER,
        Stroke::new(1.0, BG_VOID),
    ));

    // Bright cyan selection frame
    painter.rect(
        wrect.expand(1.0),
        CornerRadius::same(2),
        Color32::TRANSPARENT,
        Stroke::new(1.75, CYAN),
        StrokeKind::Outside,
    );

    // 4 corner resize handles (bottom-right highlighted in AMBER as active resize handle)
    let corners = [
        (wrect.left_top(), Color32::WHITE),
        (wrect.right_top(), Color32::WHITE),
        (wrect.left_bottom(), Color32::WHITE),
        (wrect.right_bottom(), AMBER),
    ];
    for (pt, fill) in corners {
        let hrect = Rect::from_center_size(pt, Vec2::splat(7.0));
        painter.rect(
            hrect,
            CornerRadius::same(1),
            fill,
            Stroke::new(1.0, BG_VOID),
            StrokeKind::Inside,
        );
    }

    // Compact live dimension + offset badge
    let badge_text = format!(
        "{:.0}x{:.0} | ({:.0},{:.0}) | {}",
        w.size[0],
        w.size[1],
        w.offset[0],
        w.offset[1],
        w.anchor.label()
    );
    let font = FontId::monospace(9.5);
    let galley = painter.layout_no_wrap(badge_text, font, Color32::WHITE);
    let pad = Vec2::new(5.0, 2.0);
    let badge_size = galley.size() + pad * 2.0;
    let above_y = wrect.top() - badge_size.y - 4.0;
    let badge_y = if above_y >= stage.top() + 2.0 {
        above_y
    } else {
        (wrect.bottom() + 4.0).min(stage.bottom() - badge_size.y - 2.0)
    };
    let badge_x = wrect
        .left()
        .clamp(stage.left() + 2.0, (stage.right() - badge_size.x - 2.0).max(stage.left() + 2.0));
    let badge_rect = Rect::from_min_size(Pos2::new(badge_x, badge_y), badge_size);
    painter.rect(
        badge_rect,
        CornerRadius::same(2),
        Color32::from_rgba_unmultiplied(18, 22, 28, 225),
        Stroke::new(1.0, CYAN),
        StrokeKind::Inside,
    );
    painter.galley(badge_rect.min + pad, galley, Color32::WHITE);
}

// ── Custom Miniature Painter Artwork per UiWidgetKind ──────────────────────────

fn paint_widget_artwork(
    painter: &Painter,
    rect: Rect,
    w: &UiWidgetNode,
    theme: UiThemePreset,
    scale: f32,
    tr: UiTransform2D,
) {
    let (bg_panel, border, theme_accent, text_primary, button_cta) = theme.palette();
    let alpha = (w.opacity.clamp(0.12, 1.0) * tr.alpha.clamp(0.0, 1.0)).clamp(0.0, 1.0);
    if alpha <= 0.01 {
        return;
    }
    let accent = rgb_f32_to_color32(w.accent_rgb, alpha);
    let panel_fill = with_alpha(bg_panel, alpha);
    let border_col = tr.apply_alpha(with_alpha(border, (w.opacity + 0.08).min(1.0)));
    let text_col = tr.apply_alpha(with_alpha(text_primary, (w.opacity + 0.08).min(1.0)));
    let scale_avg = ((tr.scale.x + tr.scale.y) * 0.5).clamp(0.35, 1.6);
    let font_k = (scale * scale_avg * w.font_scale.clamp(0.6, 2.2)).clamp(0.45, 2.4);

    match w.kind {
        UiWidgetKind::HealthHeartBar => {
            paint_health_heart_bar(painter, rect, w, panel_fill, border_col, accent, text_col, font_k);
        }
        UiWidgetKind::ArtifactHotbar => {
            paint_artifact_hotbar(painter, rect, w, panel_fill, border_col, accent, text_col, font_k);
        }
        UiWidgetKind::MinimapBox => {
            paint_minimap_box(painter, rect, w, panel_fill, border_col, accent, text_col, font_k);
        }
        UiWidgetKind::ActionButton => {
            let cta_fill = if w.accent_rgb == [0.0, 0.0, 0.0] {
                with_alpha(button_cta, alpha)
            } else {
                accent
            };
            paint_action_button(painter, rect, w, cta_fill, text_col, font_k);
        }
        UiWidgetKind::HeroPortrait3D => {
            paint_hero_portrait(painter, rect, w, panel_fill, border_col, accent, text_col, font_k);
        }
        UiWidgetKind::CurrencyStrip => {
            paint_currency_strip(painter, rect, w, panel_fill, border_col, accent, text_col, font_k);
        }
        UiWidgetKind::TitleBanner => {
            paint_title_banner(painter, rect, w, panel_fill, border_col, accent, text_col, font_k);
        }
        UiWidgetKind::ObjectivePill => {
            paint_objective_pill(painter, rect, w, panel_fill, border_col, accent, text_col, font_k);
        }
        UiWidgetKind::PanelFrame => {
            paint_panel_frame(
                painter,
                rect,
                w,
                panel_fill,
                border_col,
                accent,
                with_alpha(theme_accent, alpha),
                text_col,
                font_k,
            );
        }
        UiWidgetKind::TextLabel => {
            paint_text_label(painter, rect, w, accent, text_col, font_k);
        }
    }
}

fn paint_shadowed_text(
    painter: &Painter,
    pos: Pos2,
    align: Align2,
    text: &str,
    font: FontId,
    color: Color32,
) {
    if text.is_empty() {
        return;
    }
    painter.text(
        pos + Vec2::new(1.0, 1.0),
        align,
        text,
        font.clone(),
        Color32::from_rgba_unmultiplied(0, 0, 0, (color.a() as f32 * 0.78) as u8),
    );
    painter.text(pos, align, text, font, color);
}

#[allow(clippy::too_many_arguments)]
fn paint_health_heart_bar(
    painter: &Painter,
    rect: Rect,
    w: &UiWidgetNode,
    panel_fill: Color32,
    border_col: Color32,
    accent: Color32,
    text_col: Color32,
    font_k: f32,
) {
    // Dark beveled shield crest container
    painter.rect(
        rect,
        CornerRadius::same(4),
        panel_fill,
        Stroke::new(1.5, border_col),
        StrokeKind::Inside,
    );

    let heart_size = (rect.height() * 0.62).min(rect.width() * 0.42).max(16.0);
    let hc = Pos2::new(rect.left() + heart_size * 0.72 + 4.0, rect.top() + rect.height() * 0.40);
    let r = heart_size * 0.5;

    // Beveled metallic outer shield-heart silhouette
    let outer_pts = vec![
        Pos2::new(hc.x, hc.y + r * 0.96),
        Pos2::new(hc.x - r * 0.92, hc.y + r * 0.06),
        Pos2::new(hc.x - r * 0.92, hc.y - r * 0.46),
        Pos2::new(hc.x - r * 0.44, hc.y - r * 0.88),
        Pos2::new(hc.x, hc.y - r * 0.46),
        Pos2::new(hc.x + r * 0.44, hc.y - r * 0.88),
        Pos2::new(hc.x + r * 0.92, hc.y - r * 0.46),
        Pos2::new(hc.x + r * 0.92, hc.y + r * 0.06),
    ];
    let crimson = if accent.r() > 140 {
        accent
    } else {
        Color32::from_rgba_unmultiplied(214, 46, 52, accent.a())
    };
    painter.add(Shape::convex_polygon(
        outer_pts,
        shift_brightness(crimson, -50),
        Stroke::new(1.5, Color32::from_rgb(208, 198, 184)),
    ));

    // Inner bright crimson heart fill + top-left specular gleam
    let ir = r * 0.76;
    let inner_pts = vec![
        Pos2::new(hc.x, hc.y + ir * 0.92),
        Pos2::new(hc.x - ir * 0.88, hc.y + ir * 0.06),
        Pos2::new(hc.x - ir * 0.88, hc.y - ir * 0.42),
        Pos2::new(hc.x - ir * 0.42, hc.y - ir * 0.82),
        Pos2::new(hc.x, hc.y - ir * 0.42),
        Pos2::new(hc.x + ir * 0.42, hc.y - ir * 0.82),
        Pos2::new(hc.x + ir * 0.88, hc.y - ir * 0.42),
        Pos2::new(hc.x + ir * 0.88, hc.y + ir * 0.06),
    ];
    painter.add(Shape::convex_polygon(inner_pts, crimson, Stroke::NONE));
    painter.rect_filled(
        Rect::from_center_size(
            Pos2::new(hc.x - ir * 0.36, hc.y - ir * 0.38),
            Vec2::splat((ir * 0.34).max(2.0)),
        ),
        CornerRadius::same(1),
        Color32::from_rgba_unmultiplied(255, 210, 210, 170),
    );

    // HP readout to the right of the heart
    let text_x = hc.x + r + 8.0;
    paint_shadowed_text(
        painter,
        Pos2::new(text_x, rect.top() + rect.height() * 0.34),
        Align2::LEFT_CENTER,
        &w.label,
        FontId::proportional((15.0 * font_k).clamp(8.0, 24.0)),
        text_col,
    );
    paint_shadowed_text(
        painter,
        Pos2::new(text_x, rect.top() + rect.height() * 0.58),
        Align2::LEFT_CENTER,
        &w.subtitle,
        FontId::monospace((10.0 * font_k).clamp(7.0, 15.0)),
        Color32::from_rgb(176, 224, 140),
    );

    // Bottom XP progress bar
    let xp_h = (rect.height() * 0.13).clamp(4.0, 10.0);
    let xp_bg = Rect::from_min_max(
        Pos2::new(rect.left() + 6.0, rect.bottom() - xp_h - 5.0),
        Pos2::new(rect.right() - 6.0, rect.bottom() - 5.0),
    );
    painter.rect(
        xp_bg,
        CornerRadius::same(2),
        Color32::from_rgb(18, 22, 18),
        Stroke::new(1.0, Color32::from_rgb(66, 84, 58)),
        StrokeKind::Inside,
    );
    let xp_fill = Rect::from_min_size(
        xp_bg.min + Vec2::splat(1.0),
        Vec2::new(((xp_bg.width() - 2.0) * 0.68).max(2.0), (xp_bg.height() - 2.0).max(1.0)),
    );
    painter.rect_filled(xp_fill, CornerRadius::same(1), Color32::from_rgb(112, 222, 74));
}

#[allow(clippy::too_many_arguments)]
fn paint_artifact_hotbar(
    painter: &Painter,
    rect: Rect,
    w: &UiWidgetNode,
    panel_fill: Color32,
    border_col: Color32,
    accent: Color32,
    text_col: Color32,
    font_k: f32,
) {
    // Obsidian stone chassis with top bevel
    let obsidian = shift_brightness(panel_fill, -4);
    painter.rect(
        rect,
        CornerRadius::same(4),
        obsidian,
        Stroke::new(1.75, border_col),
        StrokeKind::Inside,
    );
    painter.line_segment(
        [
            Pos2::new(rect.left() + 3.0, rect.top() + 2.0),
            Pos2::new(rect.right() - 3.0, rect.top() + 2.0),
        ],
        Stroke::new(1.25, shift_brightness(border_col, 35)),
    );

    let pad = (rect.height() * 0.14).clamp(4.0, 10.0);
    let slot_sz = (rect.height() - pad * 2.4).clamp(16.0, rect.width() * 0.13);
    let slot_y = rect.center().y - slot_sz * 0.5;
    let gap = (slot_sz * 0.18).clamp(3.0, 10.0);

    // Center arched heart notch cradle
    let notch_w = (slot_sz * 1.18).min(rect.width() * 0.18);
    let notch = Rect::from_center_size(
        Pos2::new(rect.center().x, rect.center().y - 1.0),
        Vec2::new(notch_w, slot_sz * 0.94),
    );
    painter.rect(
        notch,
        CornerRadius::same(6),
        Color32::from_rgba_unmultiplied(14, 12, 18, 220),
        Stroke::new(1.25, accent),
        StrokeKind::Inside,
    );
    // Tiny mini heart indicator inside notch
    let nc = notch.center();
    let nr = (notch_w * 0.22).max(3.0);
    painter.circle_filled(Pos2::new(nc.x - nr * 0.5, nc.y - nr * 0.2), nr * 0.6, Color32::from_rgb(206, 48, 56));
    painter.circle_filled(Pos2::new(nc.x + nr * 0.5, nc.y - nr * 0.2), nr * 0.6, Color32::from_rgb(206, 48, 56));
    painter.add(Shape::convex_polygon(
        vec![
            Pos2::new(nc.x - nr * 1.05, nc.y),
            Pos2::new(nc.x + nr * 1.05, nc.y),
            Pos2::new(nc.x, nc.y + nr * 1.15),
        ],
        Color32::from_rgb(206, 48, 56),
        Stroke::NONE,
    ));

    // Left 3 beveled artifact slots ([1] Boots, [2] Death Cap Shroom, [3] Gong)
    let left_art_colors = [
        ("1", Color32::from_rgb(104, 188, 232)),
        ("2", Color32::from_rgb(174, 98, 236)),
        ("3", Color32::from_rgb(236, 186, 66)),
    ];
    let left_start_x = (notch.left() - gap * 1.4 - 3.0 * slot_sz - 2.0 * gap).max(rect.left() + pad);
    for (idx, &(key, col)) in left_art_colors.iter().enumerate() {
        let sx_pos = left_start_x + idx as f32 * (slot_sz + gap);
        let srect = Rect::from_min_size(Pos2::new(sx_pos, slot_y), Vec2::splat(slot_sz));
        painter.rect(
            srect,
            CornerRadius::same(3),
            Color32::from_rgb(34, 32, 40),
            Stroke::new(1.25, shift_brightness(border_col, 24)),
            StrokeKind::Inside,
        );
        // Inner artifact vector glyph
        let ir = srect.shrink(slot_sz * 0.22);
        match idx {
            0 => {
                // Winged swiftness boot block
                painter.rect_filled(
                    Rect::from_min_max(Pos2::new(ir.left(), ir.center().y - 1.0), ir.max),
                    CornerRadius::same(1),
                    col,
                );
                painter.rect_filled(
                    Rect::from_min_max(ir.min, Pos2::new(ir.center().x + 1.0, ir.bottom())),
                    CornerRadius::same(1),
                    shift_brightness(col, 25),
                );
            }
            1 => {
                // Glowing mushroom cap + stem
                painter.rect_filled(
                    Rect::from_min_max(ir.min, Pos2::new(ir.right(), ir.center().y + 1.0)),
                    CornerRadius::same(3),
                    col,
                );
                painter.rect_filled(
                    Rect::from_center_size(
                        Pos2::new(ir.center().x, ir.bottom() - ir.height() * 0.24),
                        Vec2::new(ir.width() * 0.36, ir.height() * 0.46),
                    ),
                    CornerRadius::same(1),
                    Color32::from_rgb(228, 218, 200),
                );
            }
            _ => {
                // Golden gong ring
                painter.circle_filled(ir.center(), ir.width().min(ir.height()) * 0.44, col);
                painter.circle_stroke(
                    ir.center(),
                    ir.width().min(ir.height()) * 0.24,
                    Stroke::new(1.2, Color32::from_rgb(76, 48, 16)),
                );
            }
        }
        paint_shadowed_text(
            painter,
            Pos2::new(srect.left() + 3.0, srect.top() + 1.0),
            Align2::LEFT_TOP,
            key,
            FontId::monospace((9.0 * font_k).clamp(6.5, 13.0)),
            text_col,
        );
    }

    // Right 3 utility slots: [Q] Health Potion, [SPC] Roll, Quiver (36 arrows)
    let right_start_x = notch.right() + gap * 1.4;
    let right_items = [
        ("Q", Color32::from_rgb(220, 56, 66)),
        ("R", Color32::from_rgb(102, 204, 146)),
        ("36", Color32::from_rgb(218, 176, 108)),
    ];
    for (idx, &(badge, col)) in right_items.iter().enumerate() {
        let sx_pos = right_start_x + idx as f32 * (slot_sz + gap);
        if sx_pos + slot_sz > rect.right() - 2.0 {
            break;
        }
        let srect = Rect::from_min_size(Pos2::new(sx_pos, slot_y), Vec2::splat(slot_sz));
        painter.rect(
            srect,
            CornerRadius::same(3),
            Color32::from_rgb(34, 32, 40),
            Stroke::new(1.25, shift_brightness(border_col, 24)),
            StrokeKind::Inside,
        );
        let ir = srect.shrink(slot_sz * 0.24);
        match idx {
            0 => {
                // Potion flask
                painter.circle_filled(
                    Pos2::new(ir.center().x, ir.bottom() - ir.height() * 0.34),
                    ir.width() * 0.38,
                    col,
                );
                painter.rect_filled(
                    Rect::from_center_size(
                        Pos2::new(ir.center().x, ir.top() + ir.height() * 0.16),
                        Vec2::new(ir.width() * 0.32, ir.height() * 0.28),
                    ),
                    CornerRadius::same(1),
                    Color32::from_rgb(208, 222, 232),
                );
            }
            1 => {
                // Dodge roll chevron arrow
                let pts = vec![
                    Pos2::new(ir.left(), ir.top()),
                    Pos2::new(ir.right(), ir.center().y),
                    Pos2::new(ir.left(), ir.bottom()),
                ];
                painter.add(Shape::convex_polygon(pts, col, Stroke::NONE));
            }
            _ => {
                // Diagonal quiver arrow
                painter.line_segment(
                    [Pos2::new(ir.left(), ir.bottom()), Pos2::new(ir.right(), ir.top())],
                    Stroke::new(2.0, col),
                );
                painter.circle_filled(Pos2::new(ir.right() - 1.0, ir.top() + 1.0), 2.5, Color32::WHITE);
            }
        }
        paint_shadowed_text(
            painter,
            Pos2::new(srect.right() - 2.0, srect.bottom() - 1.0),
            Align2::RIGHT_BOTTOM,
            badge,
            FontId::monospace((8.5 * font_k).clamp(6.5, 13.0)),
            text_col,
        );
    }

    // Subtle bottom hint line if enough vertical space
    if !w.label.is_empty() && rect.height() > 54.0 {
        painter.text(
            Pos2::new(rect.center().x, rect.bottom() - 2.0),
            Align2::CENTER_BOTTOM,
            &w.subtitle,
            FontId::monospace((8.0 * font_k).clamp(6.0, 11.0)),
            with_alpha(text_col, 0.55),
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_minimap_box(
    painter: &Painter,
    rect: Rect,
    w: &UiWidgetNode,
    panel_fill: Color32,
    border_col: Color32,
    accent: Color32,
    text_col: Color32,
    font_k: f32,
) {
    // Semi-transparent architectural map backdrop
    painter.rect(
        rect,
        CornerRadius::same(4),
        with_alpha(panel_fill, (w.opacity * 0.86).clamp(0.15, 0.92)),
        Stroke::new(1.5, border_col),
        StrokeKind::Inside,
    );

    let header_h = (rect.height() * 0.19).clamp(14.0, 26.0);
    let header_rect = Rect::from_min_size(rect.min, Vec2::new(rect.width(), header_h));
    painter.rect_filled(
        header_rect,
        CornerRadius::same(2),
        with_alpha(shift_brightness(panel_fill, 14), (w.opacity + 0.08).min(0.96)),
    );
    paint_shadowed_text(
        painter,
        Pos2::new(header_rect.left() + 6.0, header_rect.center().y),
        Align2::LEFT_CENTER,
        &w.label,
        FontId::monospace((10.0 * font_k).clamp(6.5, 14.0)),
        text_col,
    );

    // Architectural block-grid rooms & corridors inside map body
    let map = Rect::from_min_max(
        Pos2::new(rect.left() + 6.0, header_rect.bottom() + 4.0),
        Pos2::new(rect.right() - 6.0, rect.bottom() - 14.0),
    );
    if map.width() > 12.0 && map.height() > 12.0 {
        let cell_fill = with_alpha(Color32::from_rgb(76, 94, 112), (w.opacity * 0.72).clamp(0.2, 0.8));
        let wall_stroke = Stroke::new(1.0, with_alpha(accent, 0.72));

        // Courtyard plaza + corridor + boss chamber blueprint shapes
        let rooms: &[(f32, f32, f32, f32)] = &[
            (0.08, 0.56, 0.30, 0.34), // Camp courtyard
            (0.36, 0.66, 0.24, 0.14), // Bridge path
            (0.54, 0.26, 0.20, 0.54), // Woodland trail
            (0.68, 0.12, 0.26, 0.34), // Boss arena
            (0.20, 0.18, 0.24, 0.24), // Secret crypt
        ];
        for &(rx, ry, rw, rh) in rooms {
            let rr = Rect::from_min_size(
                Pos2::new(map.left() + map.width() * rx, map.top() + map.height() * ry),
                Vec2::new(map.width() * rw, map.height() * rh),
            );
            painter.rect(rr, CornerRadius::same(1), cell_fill, wall_stroke, StrokeKind::Inside);
        }

        // Hero dot (bright cyan/white)
        let hero_pt = Pos2::new(map.left() + map.width() * 0.44, map.top() + map.height() * 0.72);
        painter.circle_filled(hero_pt, 4.0, Color32::WHITE);
        painter.circle_stroke(hero_pt, 5.5, Stroke::new(1.25, CYAN));

        // NPC / Quest golden pins
        for &(nx, ny) in &[(0.20_f32, 0.70_f32), (0.31, 0.29)] {
            let np = Pos2::new(map.left() + map.width() * nx, map.top() + map.height() * ny);
            painter.circle_filled(np, 3.0, AMBER);
        }

        // Boss / enemy red pips
        for &(ex, ey) in &[(0.81_f32, 0.28_f32), (0.64, 0.44), (0.62, 0.58)] {
            let ep = Pos2::new(map.left() + map.width() * ex, map.top() + map.height() * ey);
            painter.circle_filled(ep, 2.5, DANGER_RED);
        }
    }

    // Footer metadata line
    paint_shadowed_text(
        painter,
        Pos2::new(rect.left() + 6.0, rect.bottom() - 3.0),
        Align2::LEFT_BOTTOM,
        &w.subtitle,
        FontId::monospace((8.5 * font_k).clamp(6.0, 12.0)),
        with_alpha(text_col, 0.72),
    );
}

fn paint_action_button(
    painter: &Painter,
    rect: Rect,
    w: &UiWidgetNode,
    fill: Color32,
    text_col: Color32,
    font_k: f32,
) {
    let highlight = shift_brightness(fill, 46);
    let shadow = shift_brightness(fill, -56);
    let outline = Color32::from_rgba_unmultiplied(12, 12, 14, fill.a());

    // 3D beveled Minecraft button chassis
    painter.rect_filled(rect, CornerRadius::same(3), outline);
    let body = rect.shrink(1.5);
    if body.width() <= 2.0 || body.height() <= 2.0 {
        return;
    }
    painter.rect_filled(body, CornerRadius::same(2), fill);

    let lip = (body.height() * 0.12).clamp(2.0, 5.0);
    // Top + left highlight bevel
    painter.rect_filled(
        Rect::from_min_size(body.min, Vec2::new(body.width(), lip)),
        CornerRadius::ZERO,
        highlight,
    );
    painter.rect_filled(
        Rect::from_min_size(body.min, Vec2::new(lip * 0.75, body.height())),
        CornerRadius::ZERO,
        with_alpha(highlight, 0.75),
    );
    // Bottom + right deep shadow bevel
    painter.rect_filled(
        Rect::from_min_max(Pos2::new(body.left(), body.bottom() - lip * 1.25), body.max),
        CornerRadius::ZERO,
        shadow,
    );
    painter.rect_filled(
        Rect::from_min_max(Pos2::new(body.right() - lip * 0.75, body.top()), body.max),
        CornerRadius::ZERO,
        with_alpha(shadow, 0.8),
    );

    let has_sub = !w.subtitle.is_empty() && rect.height() >= 36.0;
    let main_y = if has_sub {
        rect.center().y - rect.height() * 0.12
    } else {
        rect.center().y
    };
    paint_shadowed_text(
        painter,
        Pos2::new(rect.center().x, main_y),
        Align2::CENTER_CENTER,
        &w.label,
        FontId::proportional((14.5 * font_k).clamp(8.0, 24.0)),
        text_col,
    );
    if has_sub {
        paint_shadowed_text(
            painter,
            Pos2::new(rect.center().x, rect.center().y + rect.height() * 0.22),
            Align2::CENTER_CENTER,
            &w.subtitle,
            FontId::proportional((9.5 * font_k).clamp(6.5, 14.0)),
            with_alpha(text_col, 0.82),
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_hero_portrait(
    painter: &Painter,
    rect: Rect,
    w: &UiWidgetNode,
    panel_fill: Color32,
    border_col: Color32,
    accent: Color32,
    text_col: Color32,
    font_k: f32,
) {
    // Dark studio card with corner bracket ticks
    painter.rect(
        rect,
        CornerRadius::same(4),
        panel_fill,
        Stroke::new(1.5, border_col),
        StrokeKind::Inside,
    );

    let cx = rect.center().x;
    let footer_h = (rect.height() * 0.26).clamp(22.0, 44.0);
    let stage = Rect::from_min_max(
        rect.min + Vec2::splat(4.0),
        Pos2::new(rect.right() - 4.0, (rect.bottom() - footer_h).max(rect.top() + 10.0)),
    );

    // Subtle studio spotlight
    painter.circle_filled(
        stage.center(),
        stage.width().min(stage.height()) * 0.44,
        with_alpha(accent, 0.16),
    );

    // Stylized blocky Minecraft hero silhouette
    let u = (stage.height() * 0.11).min(stage.width() * 0.14).max(3.5);
    let head = Rect::from_center_size(
        Pos2::new(cx, stage.top() + stage.height() * 0.28),
        Vec2::splat(u * 2.1),
    );
    let torso = Rect::from_center_size(
        Pos2::new(cx, head.bottom() + u * 1.45),
        Vec2::new(u * 2.2, u * 2.6),
    );
    let left_arm = Rect::from_min_size(
        Pos2::new(torso.left() - u * 0.95, torso.top()),
        Vec2::new(u * 0.85, u * 2.3),
    );
    let right_arm = Rect::from_min_size(
        Pos2::new(torso.right() + u * 0.10, torso.top()),
        Vec2::new(u * 0.85, u * 2.3),
    );
    let legs = Rect::from_min_size(
        Pos2::new(torso.left(), torso.bottom() + 1.0),
        Vec2::new(torso.width(), (stage.bottom() - torso.bottom() - 2.0).max(u * 0.8).min(u * 2.2)),
    );

    // Cape silhouette behind torso
    painter.rect_filled(
        torso.expand2(Vec2::new(u * 0.3, u * 0.2)),
        CornerRadius::same(1),
        Color32::from_rgb(138, 36, 44),
    );
    painter.rect_filled(legs, CornerRadius::same(1), Color32::from_rgb(56, 68, 92));
    painter.rect_filled(torso, CornerRadius::same(1), Color32::from_rgb(76, 134, 146));
    painter.rect_filled(left_arm, CornerRadius::same(1), Color32::from_rgb(98, 114, 132));
    painter.rect_filled(right_arm, CornerRadius::same(1), Color32::from_rgb(98, 114, 132));
    // Sword held in right hand
    painter.line_segment(
        [
            Pos2::new(right_arm.center().x, right_arm.bottom() - 2.0),
            Pos2::new(right_arm.right() + u * 1.1, right_arm.top() - u * 0.6),
        ],
        Stroke::new((u * 0.34).clamp(1.5, 4.0), Color32::from_rgb(196, 224, 238)),
    );
    // Blocky head + visor eyes
    painter.rect_filled(head, CornerRadius::same(1), Color32::from_rgb(206, 162, 128));
    painter.rect_filled(
        Rect::from_min_size(head.min, Vec2::new(head.width(), head.height() * 0.34)),
        CornerRadius::ZERO,
        Color32::from_rgb(78, 52, 34),
    );
    let eye_y = head.center().y + head.height() * 0.04;
    painter.rect_filled(
        Rect::from_center_size(Pos2::new(cx - u * 0.42, eye_y), Vec2::splat((u * 0.32).max(1.5))),
        CornerRadius::ZERO,
        Color32::from_rgb(42, 74, 138),
    );
    painter.rect_filled(
        Rect::from_center_size(Pos2::new(cx + u * 0.42, eye_y), Vec2::splat((u * 0.32).max(1.5))),
        CornerRadius::ZERO,
        Color32::from_rgb(42, 74, 138),
    );

    // Bottom nameplate + LV/PWR badge strip
    let plate = Rect::from_min_max(
        Pos2::new(rect.left() + 2.0, rect.bottom() - footer_h),
        Pos2::new(rect.right() - 2.0, rect.bottom() - 2.0),
    );
    painter.rect_filled(plate, CornerRadius::same(2), Color32::from_rgba_unmultiplied(12, 12, 16, 210));
    paint_shadowed_text(
        painter,
        Pos2::new(plate.center().x, plate.top() + plate.height() * 0.34),
        Align2::CENTER_CENTER,
        &w.label,
        FontId::proportional((11.5 * font_k).clamp(7.0, 18.0)),
        text_col,
    );
    paint_shadowed_text(
        painter,
        Pos2::new(plate.center().x, plate.top() + plate.height() * 0.74),
        Align2::CENTER_CENTER,
        &w.subtitle,
        FontId::monospace((9.5 * font_k).clamp(6.5, 14.0)),
        accent,
    );
}

#[allow(clippy::too_many_arguments)]
fn paint_currency_strip(
    painter: &Painter,
    rect: Rect,
    w: &UiWidgetNode,
    panel_fill: Color32,
    border_col: Color32,
    accent: Color32,
    text_col: Color32,
    font_k: f32,
) {
    painter.rect(
        rect,
        CornerRadius::same(4),
        panel_fill,
        Stroke::new(1.25, border_col),
        StrokeKind::Inside,
    );

    let tokens: Vec<&str> = w
        .label
        .split('|')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    let count = tokens.len().clamp(1, 5);
    let seg_w = rect.width() / count as f32;
    let icon_r = (rect.height() * 0.26).clamp(4.0, 9.0);

    for (i, token) in tokens.iter().take(5).enumerate() {
        let seg_left = rect.left() + i as f32 * seg_w;
        let cy = rect.center().y;
        let ix = seg_left + icon_r + 8.0;

        // Paint distinct vector icons for emerald crystal, gold chevron, purple swirl
        match i % 3 {
            0 => {
                // Emerald crystal octagon
                let pts = vec![
                    Pos2::new(ix, cy - icon_r),
                    Pos2::new(ix + icon_r * 0.75, cy - icon_r * 0.35),
                    Pos2::new(ix + icon_r * 0.75, cy + icon_r * 0.35),
                    Pos2::new(ix, cy + icon_r),
                    Pos2::new(ix - icon_r * 0.75, cy + icon_r * 0.35),
                    Pos2::new(ix - icon_r * 0.75, cy - icon_r * 0.35),
                ];
                painter.add(Shape::convex_polygon(
                    pts,
                    Color32::from_rgb(46, 204, 108),
                    Stroke::new(1.0, Color32::from_rgb(164, 250, 194)),
                ));
            }
            1 => {
                // Gold chevron / power emblem
                let pts = vec![
                    Pos2::new(ix, cy - icon_r),
                    Pos2::new(ix + icon_r * 0.9, cy + icon_r * 0.2),
                    Pos2::new(ix, cy + icon_r * 0.85),
                    Pos2::new(ix - icon_r * 0.9, cy + icon_r * 0.2),
                ];
                painter.add(Shape::convex_polygon(
                    pts,
                    Color32::from_rgb(238, 188, 62),
                    Stroke::new(1.0, Color32::from_rgb(255, 236, 168)),
                ));
            }
            _ => {
                // Purple enchantment diamond swirl
                let pts = vec![
                    Pos2::new(ix, cy - icon_r),
                    Pos2::new(ix + icon_r, cy),
                    Pos2::new(ix, cy + icon_r),
                    Pos2::new(ix - icon_r, cy),
                ];
                painter.add(Shape::convex_polygon(
                    pts,
                    Color32::from_rgb(174, 88, 242),
                    Stroke::new(1.0, Color32::from_rgb(230, 190, 255)),
                ));
            }
        }

        paint_shadowed_text(
            painter,
            Pos2::new(ix + icon_r + 5.0, cy),
            Align2::LEFT_CENTER,
            token,
            FontId::monospace((11.0 * font_k).clamp(7.0, 16.0)),
            if i == 0 { text_col } else { with_alpha(text_col, 0.94) },
        );

        if i > 0 {
            painter.line_segment(
                [
                    Pos2::new(seg_left, rect.top() + 5.0),
                    Pos2::new(seg_left, rect.bottom() - 5.0),
                ],
                Stroke::new(1.0, with_alpha(accent, 0.28)),
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_title_banner(
    painter: &Painter,
    rect: Rect,
    w: &UiWidgetNode,
    panel_fill: Color32,
    border_col: Color32,
    accent: Color32,
    text_col: Color32,
    font_k: f32,
) {
    painter.rect(
        rect,
        CornerRadius::same(4),
        panel_fill,
        Stroke::new(1.75, border_col),
        StrokeKind::Inside,
    );
    // Accent top and bottom trim bars
    painter.rect_filled(
        Rect::from_min_size(rect.min + Vec2::new(6.0, 3.0), Vec2::new((rect.width() - 12.0).max(2.0), 2.5)),
        CornerRadius::ZERO,
        accent,
    );
    painter.rect_filled(
        Rect::from_min_size(
            Pos2::new(rect.left() + 18.0, rect.bottom() - 5.5),
            Vec2::new((rect.width() - 36.0).max(2.0), 2.0),
        ),
        CornerRadius::ZERO,
        with_alpha(accent, 0.7),
    );

    paint_shadowed_text(
        painter,
        Pos2::new(rect.center().x, rect.top() + rect.height() * 0.42),
        Align2::CENTER_CENTER,
        &w.label,
        FontId::proportional((21.0 * font_k).clamp(10.0, 34.0)),
        text_col,
    );
    paint_shadowed_text(
        painter,
        Pos2::new(rect.center().x, rect.top() + rect.height() * 0.76),
        Align2::CENTER_CENTER,
        &w.subtitle,
        FontId::monospace((10.5 * font_k).clamp(6.5, 16.0)),
        accent,
    );
}

#[allow(clippy::too_many_arguments)]
fn paint_objective_pill(
    painter: &Painter,
    rect: Rect,
    w: &UiWidgetNode,
    panel_fill: Color32,
    border_col: Color32,
    accent: Color32,
    text_col: Color32,
    font_k: f32,
) {
    painter.rect(
        rect,
        CornerRadius::same(4),
        panel_fill,
        Stroke::new(1.25, border_col),
        StrokeKind::Inside,
    );
    // Left vertical glowing accent bar
    painter.rect_filled(
        Rect::from_min_size(rect.min + Vec2::splat(2.0), Vec2::new(4.0, (rect.height() - 4.0).max(2.0))),
        CornerRadius::same(1),
        accent,
    );
    // Diamond quest marker icon
    let dc = Pos2::new(rect.left() + 16.0, rect.center().y);
    let dr = (rect.height() * 0.16).clamp(3.5, 7.0);
    let diamond = vec![
        Pos2::new(dc.x, dc.y - dr),
        Pos2::new(dc.x + dr, dc.y),
        Pos2::new(dc.x, dc.y + dr),
        Pos2::new(dc.x - dr, dc.y),
    ];
    painter.add(Shape::convex_polygon(diamond, accent, Stroke::NONE));

    let text_x = dc.x + dr + 8.0;
    paint_shadowed_text(
        painter,
        Pos2::new(text_x, rect.top() + rect.height() * 0.36),
        Align2::LEFT_CENTER,
        &w.label,
        FontId::proportional((12.0 * font_k).clamp(7.5, 18.0)),
        text_col,
    );
    paint_shadowed_text(
        painter,
        Pos2::new(text_x, rect.top() + rect.height() * 0.72),
        Align2::LEFT_CENTER,
        &w.subtitle,
        FontId::proportional((9.5 * font_k).clamp(6.5, 14.0)),
        with_alpha(text_col, 0.72),
    );
}

#[allow(clippy::too_many_arguments)]
fn paint_panel_frame(
    painter: &Painter,
    rect: Rect,
    w: &UiWidgetNode,
    panel_fill: Color32,
    border_col: Color32,
    accent: Color32,
    theme_accent: Color32,
    text_col: Color32,
    font_k: f32,
) {
    painter.rect(
        rect,
        CornerRadius::same(4),
        panel_fill,
        Stroke::new(1.5, border_col),
        StrokeKind::Inside,
    );

    let header_h = (rect.height() * 0.14).clamp(18.0, 34.0);
    let header_rect = Rect::from_min_size(rect.min, Vec2::new(rect.width(), header_h));
    painter.rect_filled(header_rect, CornerRadius::same(3), shift_brightness(panel_fill, 12));
    painter.line_segment(
        [
            Pos2::new(rect.left() + 4.0, header_rect.bottom()),
            Pos2::new(rect.right() - 4.0, header_rect.bottom()),
        ],
        Stroke::new(1.5, accent),
    );
    paint_shadowed_text(
        painter,
        Pos2::new(header_rect.left() + 8.0, header_rect.center().y),
        Align2::LEFT_CENTER,
        &w.label,
        FontId::proportional((12.5 * font_k).clamp(7.5, 19.0)),
        text_col,
    );

    let body = Rect::from_min_max(
        Pos2::new(rect.left() + 8.0, header_rect.bottom() + 6.0),
        Pos2::new(rect.right() - 8.0, rect.bottom() - 8.0),
    );
    if body.width() < 20.0 || body.height() < 20.0 {
        return;
    }

    paint_shadowed_text(
        painter,
        Pos2::new(body.left() + 2.0, body.top() + 2.0),
        Align2::LEFT_TOP,
        &w.subtitle,
        FontId::proportional((10.0 * font_k).clamp(6.5, 14.0)),
        with_alpha(text_col, 0.78),
    );

    let sub_lower = w.subtitle.to_ascii_lowercase();
    let grid_top = body.top() + 20.0;
    if grid_top + 20.0 < body.bottom() {
        if sub_lower.contains("enchant") {
            // Paint 3 diamond enchantment slots
            let slot_y = grid_top + (body.bottom() - grid_top) * 0.45;
            let r = ((body.width() * 0.11).min((body.bottom() - grid_top) * 0.24)).clamp(8.0, 24.0);
            for i in 0..3 {
                let cx = body.left() + body.width() * (0.22 + i as f32 * 0.28);
                let pts = vec![
                    Pos2::new(cx, slot_y - r),
                    Pos2::new(cx + r, slot_y),
                    Pos2::new(cx, slot_y + r),
                    Pos2::new(cx - r, slot_y),
                ];
                let fill = if i == 0 {
                    with_alpha(accent, 0.55)
                } else {
                    Color32::from_rgb(34, 30, 44)
                };
                painter.add(Shape::convex_polygon(pts, fill, Stroke::new(1.5, accent)));
            }
        } else {
            // Paint neat miniature item slot grid preview
            let cols = if body.width() > 220.0 { 4 } else { 3 };
            let rows = if body.height() > 140.0 { 3 } else { 2 };
            let gap = 5.0;
            let cell_w = ((body.width() - gap * (cols - 1) as f32) / cols as f32).max(10.0);
            let cell_h =
                (((body.bottom() - grid_top) - gap * (rows - 1) as f32) / rows as f32).max(10.0);
            let cell_sz = cell_w.min(cell_h);
            for row in 0..rows {
                for col in 0..cols {
                    let cx = body.left() + col as f32 * (cell_sz + gap);
                    let cy = grid_top + row as f32 * (cell_sz + gap);
                    let cell = Rect::from_min_size(Pos2::new(cx, cy), Vec2::splat(cell_sz));
                    let rarity_stroke = match (row * cols + col) % 4 {
                        0 => theme_accent,
                        1 => accent,
                        _ => border_col,
                    };
                    painter.rect(
                        cell,
                        CornerRadius::same(2),
                        Color32::from_rgba_unmultiplied(18, 18, 24, 190),
                        Stroke::new(1.0, rarity_stroke),
                        StrokeKind::Inside,
                    );
                }
            }
        }
    }
}

fn paint_text_label(
    painter: &Painter,
    rect: Rect,
    w: &UiWidgetNode,
    accent: Color32,
    text_col: Color32,
    font_k: f32,
) {
    // Subtle hairline guide so pure text labels remain visibly framed on stage
    painter.rect(
        rect,
        CornerRadius::same(2),
        Color32::from_rgba_unmultiplied(0, 0, 0, 32),
        Stroke::new(1.0, with_alpha(accent, 0.35)),
        StrokeKind::Inside,
    );
    paint_shadowed_text(
        painter,
        Pos2::new(rect.left() + 4.0, rect.center().y),
        Align2::LEFT_CENTER,
        &w.label,
        FontId::proportional((13.0 * font_k).clamp(8.0, 24.0)),
        text_col,
    );
}

// ============================================================================
//  PANE 3: GLOBAL HUD/MINIMAP OVERRIDES + SELECTED WIDGET INSPECTOR
// ============================================================================

/// Renders the dockable Inspector pane (Global HUD/Minimap Overrides + Selected Widget Inspector).
///
/// Returns `true` when `doc` was modified.
pub fn draw_ui_designer_inspector(ui: &mut Ui, doc: &mut UiStudioDocument) -> bool {
    let mut changed = false;

    egui::ScrollArea::vertical()
        .id_salt("ui_designer_inspector_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            // ── Section 1: Global HUD & Minimap Overrides (Live-synced!) ───────
            collapsible_section(
                ui,
                "ui_designer_global_hud_overrides",
                "Global HUD & Minimap Overrides",
                Some((doc.minimap_corner.label(), PillTone::Success)),
                true,
                |ui| {
                    property_row(
                        ui,
                        "Minimap Corner",
                        Some("Live-synced with Dungeons & Gameplay HUD minimap corner"),
                        |ui, w| {
                            let mut corner = doc.minimap_corner;
                            egui::ComboBox::from_id_salt("ui_designer_minimap_corner_combo")
                                .selected_text(corner.label())
                                .width(w)
                                .truncate()
                                .show_ui(ui, |ui| {
                                    for c in UiMinimapCorner::ALL {
                                        ui.selectable_value(&mut corner, c, c.label());
                                    }
                                });
                            if corner != doc.minimap_corner {
                                doc.minimap_corner = corner;
                                doc.sync_minimap_widget_from_overrides();
                                changed = true;
                            }
                        },
                    );

                    if property_slider(
                        ui,
                        "Minimap Opacity",
                        &mut doc.minimap_opacity,
                        0.15..=1.0,
                        "",
                        Some("Transparency of the live architectural HUD minimap"),
                    )
                    .changed()
                    {
                        doc.sync_minimap_widget_from_overrides();
                        changed = true;
                    }

                    if property_slider(
                        ui,
                        "HUD Scale",
                        &mut doc.hud_scale,
                        0.65..=1.50,
                        "x",
                        Some("Global scale factor applied to Gameplay HUD widgets"),
                    )
                    .changed()
                    {
                        changed = true;
                    }

                    if property_slider(
                        ui,
                        "Grid Size",
                        &mut doc.grid_size,
                        4.0..=64.0,
                        " px",
                        Some("Canvas alignment grid & snap increment in logical 1280x720 px"),
                    )
                    .changed()
                    {
                        changed = true;
                    }

                    property_row(
                        ui,
                        "Overlay on Viewport",
                        Some("Preview this UI screen live over the 3D scene viewport"),
                        |ui, _| {
                            if ui.checkbox(&mut doc.overlay_on_viewport, "Active").changed() {
                                changed = true;
                            }
                        },
                    );
                },
            );

            ui.add_space(6.0);

            // ── Section 2: Selected Widget Inspector ───────────────────────────
            let selected_id = doc.selected_widget_id;
            let theme = doc.theme;
            let badge_label = doc
                .selected_widget()
                .map(|w| w.kind.short_label())
                .unwrap_or("None");
            let badge_tone = if selected_id.is_some() && doc.selected_widget().is_some() {
                PillTone::Info
            } else {
                PillTone::Neutral
            };

            collapsible_section(
                ui,
                "ui_designer_selected_widget_inspector",
                "Selected Widget Inspector",
                Some((badge_label, badge_tone)),
                true,
                |ui| {
                    let Some(w) = doc.selected_widget_mut() else {
                        let _ = empty_state_card(
                            ui,
                            "No Widget Selected",
                            "Click any widget on the 16:9 stage or in the Hierarchy list to edit its anchor, layout, data binding, action, and styling.",
                            None,
                        );
                        return;
                    };

                    property_row(ui, "Name", None, |ui, width| {
                        if ui
                            .add(egui::TextEdit::singleline(&mut w.name).desired_width(width))
                            .changed()
                        {
                            changed = true;
                        }
                    });

                    property_row(ui, "Kind", None, |ui, width| {
                        let mut kind = w.kind;
                        egui::ComboBox::from_id_salt("ui_designer_widget_kind_combo")
                            .selected_text(kind.label())
                            .width(width)
                            .truncate()
                            .show_ui(ui, |ui| {
                                for k in UiWidgetKind::ALL {
                                    ui.selectable_value(&mut kind, k, k.label());
                                }
                            });
                        if kind != w.kind {
                            w.kind = kind;
                            changed = true;
                        }
                    });

                    property_row(ui, "Visible", None, |ui, _| {
                        if ui.checkbox(&mut w.visible, "Render on Screen").changed() {
                            changed = true;
                        }
                    });

                    ui.add_space(4.0);

                    // ── Visual 3x3 Anchor Picker Grid ──────────────────────────
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Anchor Grid")
                                .size(11.5)
                                .color(TEXT_SECONDARY),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(
                                RichText::new(w.anchor.label())
                                    .monospace()
                                    .size(10.5)
                                    .color(TEXT_PRIMARY),
                            );
                        });
                    });
                    if draw_anchor_picker_3x3(ui, &mut w.anchor, &mut w.offset) {
                        changed = true;
                    }

                    ui.add_space(4.0);

                    // ── Offset X/Y & Size W/H DragValues ───────────────────────
                    property_row(ui, "Offset X / Y", Some("Logical px from anchor in 1280x720"), |ui, _| {
                        ui.label(RichText::new("X").size(10.5).color(TEXT_MUTED));
                        changed |= ui
                            .add(
                                egui::DragValue::new(&mut w.offset[0])
                                    .speed(1.0)
                                    .range(-REFERENCE_CANVAS_W..=REFERENCE_CANVAS_W)
                                    .suffix(" px"),
                            )
                            .changed();
                        ui.label(RichText::new("Y").size(10.5).color(TEXT_MUTED));
                        changed |= ui
                            .add(
                                egui::DragValue::new(&mut w.offset[1])
                                    .speed(1.0)
                                    .range(-REFERENCE_CANVAS_H..=REFERENCE_CANVAS_H)
                                    .suffix(" px"),
                            )
                            .changed();
                    });

                    property_row(ui, "Width / Height", Some("Logical size in 1280x720"), |ui, _| {
                        ui.label(RichText::new("W").size(10.5).color(TEXT_MUTED));
                        changed |= ui
                            .add(
                                egui::DragValue::new(&mut w.size[0])
                                    .speed(1.0)
                                    .range(32.0..=REFERENCE_CANVAS_W)
                                    .suffix(" px"),
                            )
                            .changed();
                        ui.label(RichText::new("H").size(10.5).color(TEXT_MUTED));
                        changed |= ui
                            .add(
                                egui::DragValue::new(&mut w.size[1])
                                    .speed(1.0)
                                    .range(20.0..=REFERENCE_CANVAS_H)
                                    .suffix(" px"),
                            )
                            .changed();
                    });

                    ui.add_space(4.0);

                    // ── Text Content ───────────────────────────────────────────
                    property_row(ui, "Label", None, |ui, width| {
                        if ui
                            .add(egui::TextEdit::singleline(&mut w.label).desired_width(width))
                            .changed()
                        {
                            changed = true;
                        }
                    });

                    property_row(ui, "Subtitle", None, |ui, width| {
                        if ui
                            .add(egui::TextEdit::singleline(&mut w.subtitle).desired_width(width))
                            .changed()
                        {
                            changed = true;
                        }
                    });

                    // ── Data Binding (preset dropdown + free text edit) ────────
                    property_row(
                        ui,
                        "Data Binding",
                        Some("Live runtime data key (e.g. player.hp, dungeons.emeralds)"),
                        |ui, width| {
                            let combo_w = 24.0;
                            let edit_w = (width - combo_w - 4.0).max(40.0);
                            if ui
                                .add(
                                    egui::TextEdit::singleline(&mut w.data_binding)
                                        .hint_text("player.hp")
                                        .desired_width(edit_w),
                                )
                                .changed()
                            {
                                changed = true;
                            }
                            egui::ComboBox::from_id_salt("ui_designer_binding_preset")
                                .selected_text("...")
                                .width(combo_w)
                                .show_ui(ui, |ui| {
                                    for &(desc, key) in DATA_BINDING_PRESETS {
                                        let label = if key.is_empty() {
                                            desc.to_owned()
                                        } else {
                                            format!("{desc} ({key})")
                                        };
                                        if ui.selectable_label(w.data_binding == key, label).clicked() {
                                            w.data_binding = key.to_owned();
                                            changed = true;
                                        }
                                    }
                                });
                        },
                    );

                    // ── OnClick Action (preset dropdown + free text edit) ──────
                    property_row(
                        ui,
                        "OnClick Action",
                        Some("Command dispatched when button/widget is clicked"),
                        |ui, width| {
                            let combo_w = 24.0;
                            let edit_w = (width - combo_w - 4.0).max(40.0);
                            if ui
                                .add(
                                    egui::TextEdit::singleline(&mut w.on_click_action)
                                        .hint_text("start_run")
                                        .desired_width(edit_w),
                                )
                                .changed()
                            {
                                changed = true;
                            }
                            egui::ComboBox::from_id_salt("ui_designer_action_preset")
                                .selected_text("...")
                                .width(combo_w)
                                .show_ui(ui, |ui| {
                                    for &(desc, key) in CLICK_ACTION_PRESETS {
                                        let label = if key.is_empty() {
                                            desc.to_owned()
                                        } else {
                                            format!("{desc} ({key})")
                                        };
                                        if ui
                                            .selectable_label(w.on_click_action == key, label)
                                            .clicked()
                                        {
                                            w.on_click_action = key.to_owned();
                                            changed = true;
                                        }
                                    }
                                });
                        },
                    );

                    ui.add_space(4.0);

                    // ── Accent Color (sRGB picker) + Opacity + Font Scale ──────
                    property_row(ui, "Accent Color", None, |ui, _| {
                        let mut srgb = [
                            (w.accent_rgb[0].clamp(0.0, 1.0) * 255.0).round() as u8,
                            (w.accent_rgb[1].clamp(0.0, 1.0) * 255.0).round() as u8,
                            (w.accent_rgb[2].clamp(0.0, 1.0) * 255.0).round() as u8,
                        ];
                        if ui.color_edit_button_srgb(&mut srgb).changed() {
                            w.accent_rgb = [
                                srgb[0] as f32 / 255.0,
                                srgb[1] as f32 / 255.0,
                                srgb[2] as f32 / 255.0,
                            ];
                            changed = true;
                        }
                        if styled_button(ui, "Theme", ButtonRole::Ghost)
                            .on_hover_text("Reset accent color to active theme default")
                            .clicked()
                        {
                            let (_, _, t_accent, _, t_cta) = theme.palette();
                            let c = if w.kind == UiWidgetKind::ActionButton {
                                t_cta
                            } else {
                                t_accent
                            };
                            w.accent_rgb = color32_to_rgb_f32(c);
                            changed = true;
                        }
                    });

                    changed |= property_slider(
                        ui,
                        "Opacity",
                        &mut w.opacity,
                        0.15..=1.0,
                        "",
                        Some("Widget opacity (0.15 - 1.0)"),
                    )
                    .changed();

                    changed |= property_slider(
                        ui,
                        "Font Scale",
                        &mut w.font_scale,
                        0.60..=2.20,
                        "x",
                        Some("Typography scale multiplier for widget labels"),
                    )
                    .changed();
                },
            );

            // ── Section 3: Reactive Animation Authoring & Live Preview ────────
            if let Some(sel_id) = doc.selected_widget_id
                && let Some(anim_badge) = doc.selected_widget().map(|w| {
                    if w.animation.is_animated() {
                        (w.animation.enter_preset.label(), PillTone::Success)
                    } else {
                        ("Static", PillTone::Neutral)
                    }
                })
            {
                ui.add_space(6.0);
                collapsible_section(
                    ui,
                    "ui_designer_reactive_animation",
                    "Reactive Animation",
                    Some(anim_badge),
                    true,
                    |ui| {
                        let Some(w) = doc.selected_widget_mut() else {
                            return;
                        };
                        let mut trigger_enter = false;
                        let mut trigger_select = false;
                        let mut trigger_exit = false;
                        let mut trigger_reset = false;

                        ui.label(
                            RichText::new("Quick Presets:")
                                .size(10.5)
                                .color(TEXT_MUTED),
                        );
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
                            if styled_button(ui, "Card Flip", ButtonRole::Secondary)
                                .on_hover_text("3D staggered card flip, hover lift + sheen, selection pop")
                                .clicked()
                            {
                                w.animation = UiReactionConfig::upgrade_card(0);
                                trigger_enter = true;
                                changed = true;
                            }
                            if styled_button(ui, "Action Button", ButtonRole::Secondary)
                                .on_hover_text("Slide-up spring entrance, hover sheen, press squish")
                                .clicked()
                            {
                                w.animation = UiReactionConfig::action_button();
                                trigger_enter = true;
                                changed = true;
                            }
                            if styled_button(ui, "Banner Punch", ButtonRole::Secondary)
                                .on_hover_text("Explosive bounce-punch banner entrance")
                                .clicked()
                            {
                                w.animation = UiReactionConfig::banner_punch();
                                trigger_enter = true;
                                changed = true;
                            }
                            if styled_button(ui, "Static", ButtonRole::Ghost)
                                .on_hover_text("Disable reactive motion for this widget")
                                .clicked()
                            {
                                w.animation = UiReactionConfig::default();
                                trigger_reset = true;
                                changed = true;
                            }
                        });

                        ui.add_space(4.0);
                        ui.label(
                            RichText::new("Live Canvas Preview:")
                                .size(10.5)
                                .color(TEXT_MUTED),
                        );
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
                            if styled_button(ui, "\u{25b6} Preview Enter", ButtonRole::Primary)
                                .on_hover_text("Replay this widget's entrance animation on the canvas")
                                .clicked()
                            {
                                trigger_enter = true;
                            }
                            if styled_button(ui, "\u{2605} Preview Select", ButtonRole::Secondary)
                                .on_hover_text("Preview celebratory selection pop & sparkle burst")
                                .clicked()
                            {
                                trigger_select = true;
                            }
                            if styled_button(ui, "\u{2715} Preview Exit", ButtonRole::Secondary)
                                .on_hover_text("Preview exit fade & drop animation")
                                .clicked()
                            {
                                trigger_exit = true;
                            }
                            if styled_button(ui, "\u{21ba} Reset", ButtonRole::Ghost)
                                .on_hover_text("Reset widget preview state back to resting Idle")
                                .clicked()
                            {
                                trigger_reset = true;
                            }
                        });

                        ui.add_space(4.0);

                        property_row(
                            ui,
                            "Enter Preset",
                            Some("Entrance motion style when this screen opens"),
                            |ui, width| {
                                let mut preset = w.animation.enter_preset;
                                egui::ComboBox::from_id_salt("ui_designer_anim_enter_preset")
                                    .selected_text(preset.label())
                                    .width(width)
                                    .truncate()
                                    .show_ui(ui, |ui| {
                                        for p in UiMotionPreset::ALL {
                                            ui.selectable_value(&mut preset, p, p.label());
                                        }
                                    });
                                if preset != w.animation.enter_preset {
                                    w.animation.enter_preset = preset;
                                    trigger_enter = true;
                                    changed = true;
                                }
                            },
                        );

                        property_row(
                            ui,
                            "Enter Easing",
                            Some("Easing curve controlling spring / overshoot feel"),
                            |ui, width| {
                                let mut easing = w.animation.enter_easing;
                                egui::ComboBox::from_id_salt("ui_designer_anim_enter_easing")
                                    .selected_text(easing.label())
                                    .width(width)
                                    .truncate()
                                    .show_ui(ui, |ui| {
                                        for e in UiEasing::ALL {
                                            ui.selectable_value(&mut easing, e, e.label());
                                        }
                                    });
                                if easing != w.animation.enter_easing {
                                    w.animation.enter_easing = easing;
                                    trigger_enter = true;
                                    changed = true;
                                }
                            },
                        );

                        changed |= property_slider(
                            ui,
                            "Enter Duration (s)",
                            &mut w.animation.enter_duration_s,
                            0.05..=1.50,
                            " s",
                            Some("Duration of the entrance motion in seconds"),
                        )
                        .changed();

                        changed |= property_slider(
                            ui,
                            "Enter Delay (s)",
                            &mut w.animation.enter_delay_s,
                            0.00..=1.20,
                            " s",
                            Some("Stagger delay before entrance starts"),
                        )
                        .changed();

                        changed |= property_slider(
                            ui,
                            "Hover Scale",
                            &mut w.animation.hover_scale,
                            0.85..=1.35,
                            "x",
                            Some("Scale multiplier when pointer hovers over this widget"),
                        )
                        .changed();

                        changed |= property_slider(
                            ui,
                            "Hover Lift (px)",
                            &mut w.animation.hover_lift_px,
                            -16.0..=32.0,
                            " px",
                            Some("Upward hover float distance in logical pixels"),
                        )
                        .changed();

                        property_row(
                            ui,
                            "Hover Glossy Sheen",
                            Some("Sweep a diagonal glossy highlight stripe across the widget on hover"),
                            |ui, _| {
                                if ui
                                    .checkbox(&mut w.animation.hover_sheen, "Sweep on Hover")
                                    .changed()
                                {
                                    changed = true;
                                }
                            },
                        );

                        changed |= property_slider(
                            ui,
                            "Press Scale",
                            &mut w.animation.press_scale,
                            0.80..=1.05,
                            "x",
                            Some("Tactile squish scale while mouse button is held down"),
                        )
                        .changed();

                        changed |= property_slider(
                            ui,
                            "Select Pop Scale",
                            &mut w.animation.select_pop_scale,
                            1.00..=1.40,
                            "x",
                            Some("Peak scale during selection confirmation burst"),
                        )
                        .changed();

                        property_row(
                            ui,
                            "Exit Preset",
                            Some("Dismissal animation style when screen or sibling closes"),
                            |ui, width| {
                                let mut exit_preset = w.animation.exit_preset;
                                egui::ComboBox::from_id_salt("ui_designer_anim_exit_preset")
                                    .selected_text(exit_preset.label())
                                    .width(width)
                                    .truncate()
                                    .show_ui(ui, |ui| {
                                        for p in UiMotionPreset::ALL {
                                            ui.selectable_value(&mut exit_preset, p, p.label());
                                        }
                                    });
                                if exit_preset != w.animation.exit_preset {
                                    w.animation.exit_preset = exit_preset;
                                    changed = true;
                                }
                            },
                        );

                        changed |= property_slider(
                            ui,
                            "Exit Duration (s)",
                            &mut w.animation.exit_duration_s,
                            0.05..=1.20,
                            " s",
                            Some("Duration of the exit fade/drop animation"),
                        )
                        .changed();

                        if trigger_enter || trigger_select || trigger_exit || trigger_reset {
                            let cfg_snapshot = w.animation.clone();
                            let mut preview = UiStudioPreviewAnim::take(ui.ctx());
                            if trigger_enter {
                                preview.trigger_enter(sel_id);
                            } else if trigger_select {
                                preview.trigger_select(sel_id);
                            } else if trigger_exit {
                                preview.trigger_exit(sel_id);
                            } else if trigger_reset {
                                preview.reset_widget(sel_id, &cfg_snapshot);
                            }
                            UiStudioPreviewAnim::store(ui.ctx(), preview);
                            ui.ctx().request_repaint();
                        }
                    },
                );
            }
        });

    changed
}

fn draw_anchor_picker_3x3(ui: &mut Ui, anchor: &mut UiAnchor, offset: &mut [f32; 2]) -> bool {
    let mut changed = false;
    let rows = [
        [UiAnchor::TopLeft, UiAnchor::TopCenter, UiAnchor::TopRight],
        [UiAnchor::MidLeft, UiAnchor::Center, UiAnchor::MidRight],
        [
            UiAnchor::BottomLeft,
            UiAnchor::BottomCenter,
            UiAnchor::BottomRight,
        ],
    ];

    Frame::new()
        .fill(BG_VOID)
        .stroke(Stroke::new(1.0, BORDER_SUBTLE))
        .corner_radius(CornerRadius::same(CORNER_RADIUS_U8))
        .inner_margin(Margin::same(5))
        .show(ui, |ui| {
            egui::Grid::new("ui_designer_anchor_grid_3x3")
                .num_columns(3)
                .spacing([4.0, 4.0])
                .show(ui, |ui| {
                    for row in rows {
                        for cell_anchor in row {
                            let active = *anchor == cell_anchor;
                            let (rect, resp) =
                                ui.allocate_exact_size(Vec2::new(28.0, 22.0), Sense::click());
                            if ui.is_rect_visible(rect) {
                                let hovered = resp.hovered();
                                let fill = if active {
                                    ACCENT_BLUE
                                } else if hovered {
                                    BG_HOVER
                                } else {
                                    BG_ELEVATED
                                };
                                let stroke = if active {
                                    Stroke::new(1.25, Color32::from_rgb(132, 178, 240))
                                } else if hovered {
                                    Stroke::new(1.0, BORDER_STRONG)
                                } else {
                                    Stroke::new(1.0, BORDER_SUBTLE)
                                };
                                let painter = ui.painter();
                                painter.rect(
                                    rect,
                                    CornerRadius::same(2),
                                    fill,
                                    stroke,
                                    StrokeKind::Inside,
                                );
                                // Paint tiny anchor dot positioned according to normalized (nx, ny)
                                let inner = rect.shrink(5.0);
                                let (nx, ny) = cell_anchor.norm_pos();
                                let dot_pos = Pos2::new(
                                    inner.left() + inner.width() * nx,
                                    inner.top() + inner.height() * ny,
                                );
                                let dot_col = if active { Color32::WHITE } else { TEXT_SECONDARY };
                                painter.circle_filled(dot_pos, 2.6, dot_col);
                            }
                            if resp
                                .on_hover_text(format!(
                                    "Anchor to {} (sets clean inset)",
                                    cell_anchor.label()
                                ))
                                .clicked()
                            {
                                *anchor = cell_anchor;
                                *offset = cell_anchor.default_inset_offset();
                                changed = true;
                            }
                        }
                        ui.end_row();
                    }
                });
        });

    changed
}

// ============================================================================
//  COMBINED 3-PANE HELPER (STANDALONE / SINGLE-PANEL WORKSPACE)
// ============================================================================

/// Renders all three UI & Menu Designer panes together in a responsive 3-column layout
/// (Hierarchy left, 16:9 WYSIWYG Canvas center, Inspector right).
///
/// Returns `true` when `doc` was modified.
pub fn draw_ui_designer_workspace(
    ui: &mut Ui,
    doc: &mut UiStudioDocument,
    project_name: &str,
) -> bool {
    let mut changed = false;
    let total_w = ui.available_width().max(640.0);
    let total_h = ui.available_height().max(320.0);
    let side_w = (total_w * 0.23).clamp(200.0, 276.0);
    let center_w = (total_w - side_w * 2.0 - 16.0).max(220.0);

    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;

        ui.allocate_ui_with_layout(
            Vec2::new(side_w, total_h),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                changed |= draw_ui_designer_hierarchy(ui, doc, project_name);
            },
        );

        ui.allocate_ui_with_layout(
            Vec2::new(center_w, total_h),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                changed |= draw_ui_designer_canvas(ui, doc);
            },
        );

        ui.allocate_ui_with_layout(
            Vec2::new(side_w, total_h),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                changed |= draw_ui_designer_inspector(ui, doc);
            },
        );
    });

    changed
}

// ============================================================================
//  UNIT TESTS
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use egui::RawInput;

    #[test]
    fn all_four_presets_populate_every_screen_with_widgets() {
        let presets = [
            ("dungeons", UiStudioDocument::dungeons_preset()),
            ("vanilla", UiStudioDocument::vanilla_preset()),
            ("rpg", UiStudioDocument::rpg_preset()),
            ("arcade", UiStudioDocument::arcade_preset()),
        ];

        for (name, doc) in presets {
            assert!(!doc.widgets.is_empty(), "{name} preset must have widgets");
            for screen in UiScreenKind::ALL {
                let count = doc.widgets.iter().filter(|w| w.screen == screen).count();
                assert!(
                    count >= 2,
                    "{name} preset screen {:?} should have >= 2 widgets, got {count}",
                    screen
                );
            }
            // All IDs unique and strictly less than next_id
            let mut ids: Vec<u32> = doc.widgets.iter().map(|w| w.id).collect();
            ids.sort_unstable();
            ids.dedup();
            assert_eq!(ids.len(), doc.widgets.len(), "{name} preset has duplicate IDs");
            assert!(doc.next_id > *ids.last().unwrap());
        }

        // Default returns vanilla preset
        assert_eq!(UiStudioDocument::default(), UiStudioDocument::vanilla_preset());
    }

    #[test]
    fn json_extension_roundtrip_preserves_document_and_handles_invalid_gracefully() {
        let mut doc = UiStudioDocument::dungeons_preset();
        doc.minimap_corner = UiMinimapCorner::TopRight;
        doc.minimap_opacity = 0.64;
        doc.hud_scale = 1.15;
        doc.overlay_on_viewport = true;
        doc.sync_minimap_widget_from_overrides();

        let val = doc.to_extension_value();
        let restored = UiStudioDocument::from_extension_value(&val);
        assert_eq!(restored, doc);

        // Invalid JSON falls back cleanly to default preset
        let fallback = UiStudioDocument::from_extension_value(&serde_json::json!("not-an-object"));
        assert_eq!(fallback, UiStudioDocument::default());
    }

    #[test]
    fn add_duplicate_remove_and_theme_lifecycle() {
        let mut doc = UiStudioDocument::vanilla_preset();
        doc.active_screen = UiScreenKind::GameplayHud;
        let initial_len = doc.widgets.len();

        let added_id = doc.add_widget(UiWidgetKind::CurrencyStrip);
        assert_eq!(doc.widgets.len(), initial_len + 1);
        assert_eq!(doc.selected_widget_id, Some(added_id));
        assert_eq!(doc.selected_widget().unwrap().screen, UiScreenKind::GameplayHud);

        let dup_id = doc.duplicate_selected().expect("duplicate should succeed");
        assert_ne!(dup_id, added_id);
        assert_eq!(doc.widgets.len(), initial_len + 2);
        assert_eq!(doc.selected_widget_id, Some(dup_id));
        assert!(doc.selected_widget().unwrap().name.ends_with("Copy"));

        // Re-theme preserves widget count & switches theme
        doc.apply_theme_preset(UiThemePreset::ArcadeNeon);
        assert_eq!(doc.theme, UiThemePreset::ArcadeNeon);
        assert_eq!(doc.widgets.len(), initial_len + 2);

        // Remove duplicate and added widget
        assert!(doc.remove_widget(dup_id));
        assert!(doc.remove_widget(added_id));
        assert!(!doc.remove_widget(999_999));
        assert_eq!(doc.widgets.len(), initial_len);
    }

    #[test]
    fn anchor_and_canvas_rect_calculation_covers_all_nine_anchors() {
        let doc = UiStudioDocument::dungeons_preset();
        let canvas = Rect::from_min_size(Pos2::new(100.0, 50.0), Vec2::new(640.0, 360.0));
        // Scale is exactly 0.5x of 1280x720
        let size = [200.0, 100.0]; // scaled -> 100x50

        for anchor in UiAnchor::ALL {
            let node = UiWidgetNode {
                id: 1,
                name: "Probe".into(),
                screen: UiScreenKind::TitleScreen,
                kind: UiWidgetKind::PanelFrame,
                anchor,
                offset: [0.0, 0.0],
                size,
                visible: true,
                label: "Probe".into(),
                subtitle: String::new(),
                data_binding: String::new(),
                on_click_action: String::new(),
                accent_rgb: [0.5, 0.5, 0.5],
                opacity: 1.0,
                font_scale: 1.0,
                animation: UiReactionConfig::default(),
            };
            let r = doc.widget_rect_in_canvas(&node, canvas);
            assert!((r.width() - 100.0).abs() < 1e-3);
            assert!((r.height() - 50.0).abs() < 1e-3);

            // At zero offset, every anchored widget stays strictly within the canvas
            assert!(r.left() >= canvas.left() - 1e-3);
            assert!(r.right() <= canvas.right() + 1e-3);
            assert!(r.top() >= canvas.top() - 1e-3);
            assert!(r.bottom() <= canvas.bottom() + 1e-3);

            let (nx, ny) = anchor.norm_pos();
            let expected_x = canvas.left() + canvas.width() * nx - r.width() * nx;
            let expected_y = canvas.top() + canvas.height() * ny - r.height() * ny;
            assert!((r.left() - expected_x).abs() < 1e-3);
            assert!((r.top() - expected_y).abs() < 1e-3);
        }
    }

    #[test]
    fn headless_egui_renders_all_three_panes_across_all_four_screens_without_panicking() {
        let ctx = egui::Context::default();
        studio_ui_kit::apply_studio_theme(&ctx);

        let mut doc = UiStudioDocument::dungeons_preset();
        let screen_rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(1440.0, 820.0));

        for screen in UiScreenKind::ALL {
            doc.active_screen = screen;
            doc.selected_widget_id = doc
                .widgets
                .iter()
                .find(|w| w.screen == screen)
                .map(|w| w.id);

            let mut out = ctx.run_ui(
                RawInput {
                    screen_rect: Some(screen_rect),
                    ..Default::default()
                },
                |ui| {
                    egui::CentralPanel::default().show(ui, |ui| {
                        let _ = draw_ui_designer_workspace(ui, &mut doc, "Minecraft Dungeons");
                    });
                },
            );
            assert!(
                !out.shapes.is_empty(),
                "rendering UI designer for screen {:?} should emit shapes",
                screen
            );
            out.textures_delta.clear();
        }

        // Also render each modular pane independently in narrow dock sizes
        for screen in UiScreenKind::ALL {
            doc.active_screen = screen;
            let mut out = ctx.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(260.0, 760.0))),
                    ..Default::default()
                },
                |ui| {
                    egui::CentralPanel::default().show(ui, |ui| {
                        let _ = draw_ui_designer_hierarchy(ui, &mut doc, "Creeper Woods");
                    });
                },
            );
            out.textures_delta.clear();

            let mut out = ctx.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(860.0, 560.0))),
                    ..Default::default()
                },
                |ui| {
                    egui::CentralPanel::default().show(ui, |ui| {
                        let _ = draw_ui_designer_canvas(ui, &mut doc);
                    });
                },
            );
            out.textures_delta.clear();

            let mut out = ctx.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(280.0, 760.0))),
                    ..Default::default()
                },
                |ui| {
                    egui::CentralPanel::default().show(ui, |ui| {
                        let _ = draw_ui_designer_inspector(ui, &mut doc);
                    });
                },
            );
            out.textures_delta.clear();
        }
    }

    #[test]
    fn canvas_direct_manipulation_select_move_and_resize() {
        let ctx = egui::Context::default();
        studio_ui_kit::apply_studio_theme(&ctx);

        let mut doc = UiStudioDocument::dungeons_preset();
        doc.active_screen = UiScreenKind::TitleScreen;
        doc.snap_to_grid = true;
        doc.grid_size = 16.0;
        let target_id = doc
            .widgets
            .iter()
            .find(|w| w.screen == UiScreenKind::TitleScreen && w.kind == UiWidgetKind::TitleBanner)
            .unwrap()
            .id;
        doc.selected_widget_id = None;

        let screen_rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(1320.0, 800.0));

        // Frame 1: initial layout pass
        let mut out = ctx.run_ui(
            RawInput {
                screen_rect: Some(screen_rect),
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    let _ = draw_ui_designer_canvas(ui, &mut doc);
                });
            },
        );
        out.textures_delta.clear();

        // Approximate stage geometry matching draw_ui_designer_canvas layout (top toolbar ~34px + 10px shrink)
        let approx_mat = Rect::from_min_max(Pos2::new(8.0, 48.0), Pos2::new(1312.0, 792.0));
        let inner_mat = approx_mat.shrink(10.0);
        let aspect = REFERENCE_CANVAS_W / REFERENCE_CANVAS_H;
        let stage_w = inner_mat.width().min(inner_mat.height() * aspect);
        let stage_h = stage_w / aspect;
        let approx_stage = Rect::from_center_size(inner_mat.center(), Vec2::new(stage_w, stage_h));
        let probe_w = doc.widgets.iter().find(|w| w.id == target_id).unwrap().clone();
        let stage_widget_rect = doc.widget_rect_in_canvas(&probe_w, approx_stage);
        let click_pt = stage_widget_rect.center();

        // Frame 2: pointer down on banner
        let mut out = ctx.run_ui(
            RawInput {
                screen_rect: Some(screen_rect),
                events: vec![
                    egui::Event::PointerMoved(click_pt),
                    egui::Event::PointerButton {
                        pos: click_pt,
                        button: PointerButton::Primary,
                        pressed: true,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    let _ = draw_ui_designer_canvas(ui, &mut doc);
                });
            },
        );
        out.textures_delta.clear();

        // Frame 3: drag by +48, +32 px
        let drag_to = click_pt + Vec2::new(48.0, 32.0);
        let mut out = ctx.run_ui(
            RawInput {
                screen_rect: Some(screen_rect),
                events: vec![egui::Event::PointerMoved(drag_to)],
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    let _ = draw_ui_designer_canvas(ui, &mut doc);
                });
            },
        );
        out.textures_delta.clear();

        // Release
        let mut out = ctx.run_ui(
            RawInput {
                screen_rect: Some(screen_rect),
                events: vec![egui::Event::PointerButton {
                    pos: drag_to,
                    button: PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    let _ = draw_ui_designer_canvas(ui, &mut doc);
                });
            },
        );
        out.textures_delta.clear();

        assert_eq!(doc.selected_widget_id, Some(target_id));
        let moved = doc.widgets.iter().find(|w| w.id == target_id).unwrap();
        assert!(moved.offset[0] > probe_w.offset[0], "drag right should increase offset X");
        assert!(moved.offset[1] > probe_w.offset[1], "drag down should increase offset Y");
        // Verify grid snap (multiples of 16)
        assert!((moved.offset[0] % 16.0).abs() < 1e-3);
        assert!((moved.offset[1] % 16.0).abs() < 1e-3);
    }

    #[test]
    fn widget_reactive_animation_json_roundtrip_and_legacy_compat() {
        let mut doc = UiStudioDocument::dungeons_preset();
        let target = doc.widgets.first_mut().expect("preset has widgets");
        target.animation = UiReactionConfig::upgrade_card(2);

        let val = doc.to_extension_value();
        let restored = UiStudioDocument::from_extension_value(&val);
        assert_eq!(restored, doc);
        assert_eq!(restored.widgets[0].animation, UiReactionConfig::upgrade_card(2));

        // Legacy JSON missing the `animation` field deserializes cleanly to default!
        let legacy = serde_json::json!({
            "id": 99,
            "name": "Legacy Button",
            "screen": "TitleScreen",
            "kind": "ActionButton",
            "anchor": "Center",
            "offset": [0.0, 0.0],
            "size": [200.0, 48.0]
        });
        let node: UiWidgetNode =
            serde_json::from_value(legacy).expect("legacy widget JSON must deserialize");
        assert_eq!(node.animation, UiReactionConfig::default());
        assert!(!node.animation.is_animated());
    }

    #[test]
    fn reactive_animation_inspector_and_canvas_preview_render_cleanly() {
        let ctx = egui::Context::default();
        studio_ui_kit::apply_studio_theme(&ctx);

        let mut doc = UiStudioDocument::dungeons_preset();
        doc.active_screen = UiScreenKind::TitleScreen;
        let first_id = doc
            .widgets
            .iter()
            .find(|w| w.screen == UiScreenKind::TitleScreen)
            .expect("title screen has widgets")
            .id;
        doc.selected_widget_id = Some(first_id);
        if let Some(w) = doc.selected_widget_mut() {
            w.animation = UiReactionConfig::upgrade_card(0);
        }

        let screen_rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(1440.0, 860.0));

        // Drive Enter, Select, Exit, and Reset preview modes through the live canvas + inspector
        for step in 0..5 {
            if step == 1 {
                let mut prev = UiStudioPreviewAnim::take(&ctx);
                prev.trigger_select(first_id);
                UiStudioPreviewAnim::store(&ctx, prev);
            } else if step == 2 {
                let mut prev = UiStudioPreviewAnim::take(&ctx);
                prev.trigger_exit(first_id);
                UiStudioPreviewAnim::store(&ctx, prev);
            } else if step == 3 {
                let mut prev = UiStudioPreviewAnim::take(&ctx);
                prev.trigger_enter(first_id);
                UiStudioPreviewAnim::store(&ctx, prev);
            } else if step == 4 {
                let mut prev = UiStudioPreviewAnim::take(&ctx);
                prev.reset_widget(first_id, &UiReactionConfig::upgrade_card(0));
                UiStudioPreviewAnim::store(&ctx, prev);
            }

            let mut out = ctx.run_ui(
                RawInput {
                    screen_rect: Some(screen_rect),
                    time: Some(step as f64 * 0.08),
                    ..Default::default()
                },
                |ui| {
                    egui::CentralPanel::default().show(ui, |ui| {
                        let _ = draw_ui_designer_workspace(ui, &mut doc, "Survivors Studio");
                    });
                },
            );
            assert!(
                !out.shapes.is_empty(),
                "reactive animation preview frame {step} must emit shapes"
            );
            out.textures_delta.clear();
        }
    }
}
