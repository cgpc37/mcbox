//! Horizon-native Studio Engine Overrides architecture.
//!
//! Defaults to 100% authentic 1:1 Minecraft 26.3 (`horizon-client`) behavior and lets
//! creators selectively cancel individual Horizon vanilla HUD layers, switch play-mode
//! cameras, control world simulation stepping, and toggle Cinema 4D FX / Live Logic hooks.

use crate::panels::ACCENT_GREEN;
use egui::{Color32, CornerRadius, RichText, Stroke, Ui};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Key used inside `Sequence.extensions` when persisting [`EngineOverrides`].
pub const EXTENSION_KEY: &str = "studio_engine_overrides";

const OVERRIDE_AMBER: Color32 = Color32::from_rgb(236, 174, 58);

/// All 15 authentic vanilla HUD layers emitted by Horizon's `Hooks::gui_layer_pre`
/// (`vendor/horizon/crates/horizon-client/src/gui_layers.rs`), paired with display labels.
pub const HORIZON_VANILLA_HUD_LAYERS: [(&str, &str); 15] = [
    ("minecraft:crosshair", "Crosshair"),
    ("minecraft:hotbar", "Hotbar"),
    ("minecraft:effects", "Status Effects"),
    ("minecraft:boss_overlay", "Boss Bar"),
    ("minecraft:vehicle_health", "Mount / Vehicle Health"),
    ("minecraft:contextual_info_bar", "XP / Jump / Locator Bar"),
    ("minecraft:player_health", "Health / Armor / Food / Air"),
    ("minecraft:selected_item_name", "Selected Item Name"),
    ("minecraft:sleep_overlay", "Sleep Overlay"),
    ("minecraft:overlay_message", "Action Bar Message"),
    ("minecraft:title", "Title & Subtitle Banner"),
    ("minecraft:scoreboard_sidebar", "Scoreboard Sidebar"),
    ("minecraft:subtitle_overlay", "Subtitles / Captions"),
    ("minecraft:chat", "Chat"),
    ("minecraft:tab_list", "Player Tab List"),
];

/// Controls how Horizon's native vanilla HUD layers and Studio custom overlays compose.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum HudOverrideMode {
    #[default]
    Vanilla1To1,
    SelectiveLayers,
    CustomOnly,
    HiddenForCutscene,
}

impl HudOverrideMode {
    pub const ALL: [Self; 4] = [
        Self::Vanilla1To1,
        Self::SelectiveLayers,
        Self::CustomOnly,
        Self::HiddenForCutscene,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Vanilla1To1 => "Vanilla 1:1",
            Self::SelectiveLayers => "Selective Layers",
            Self::CustomOnly => "Custom Studio Only",
            Self::HiddenForCutscene => "Hidden (Cutscene)",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::Vanilla1To1 => {
                "Render all 15 authentic Horizon Minecraft 26.3 vanilla HUD layers untouched."
            }
            Self::SelectiveLayers => {
                "Cancel specific Horizon vanilla HUD layers individually via gui_layer_pre."
            }
            Self::CustomOnly => {
                "Hide all vanilla HUD layers while keeping Studio custom overlays active."
            }
            Self::HiddenForCutscene => {
                "Hide both vanilla HUD and Studio overlays for clean cinematic framing."
            }
        }
    }

    pub fn is_vanilla(self) -> bool {
        self == Self::Vanilla1To1
    }
}

/// Camera override applied through Horizon's `Hooks::camera_pose` / `StudioCameraOverride`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum CameraOverrideMode {
    #[default]
    VanillaPlayer,
    ThirdPersonLocked,
    TopDownRpg,
    SideScroller2D,
    LaneRunner3D,
    FirstPersonDoom,
    DirectorCinematic,
}

impl CameraOverrideMode {
    pub const ALL: [Self; 7] = [
        Self::VanillaPlayer,
        Self::ThirdPersonLocked,
        Self::TopDownRpg,
        Self::SideScroller2D,
        Self::LaneRunner3D,
        Self::FirstPersonDoom,
        Self::DirectorCinematic,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::VanillaPlayer => "Vanilla Player",
            Self::ThirdPersonLocked => "Third-Person Locked",
            Self::TopDownRpg => "Top-Down RPG",
            Self::SideScroller2D => "Side-Scroller 2D",
            Self::LaneRunner3D => "Lane Runner 3D",
            Self::FirstPersonDoom => "Classic DOOM FPS",
            Self::DirectorCinematic => "Director Cinematic",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::VanillaPlayer => "Authentic Minecraft first/third-person player camera (F5).",
            Self::ThirdPersonLocked => "Locked over-the-shoulder chase camera behind the player.",
            Self::TopDownRpg => "Overhead isometric RPG camera following the player.",
            Self::SideScroller2D => "2.5D side-scrolling platformer camera along the X/Y plane.",
            Self::LaneRunner3D => "Dynamic 3-lane arcade runner chase camera.",
            Self::FirstPersonDoom => {
                "Classic DOOM first-person combat camera with weapon bob and 78° FOV."
            }
            Self::DirectorCinematic => "Studio timeline-keyframed Director camera.",
        }
    }

    pub fn is_vanilla(self) -> bool {
        self == Self::VanillaPlayer
    }
}

/// Controls Horizon's integrated server tick & world simulation state.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum WorldSimMode {
    #[default]
    LiveRealTime,
    FrozenEditor,
    CutsceneLocked,
}

impl WorldSimMode {
    pub const ALL: [Self; 3] = [Self::LiveRealTime, Self::FrozenEditor, Self::CutsceneLocked];

    pub fn label(self) -> &'static str {
        match self {
            Self::LiveRealTime => "Live Real-Time",
            Self::FrozenEditor => "Frozen Editor",
            Self::CutsceneLocked => "Cutscene Locked",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::LiveRealTime => "Full 20 TPS real Minecraft simulation, AI, redstone, and fluids.",
            Self::FrozenEditor => {
                "Server ticks paused for safe editing while live block edits still apply."
            }
            Self::CutsceneLocked => {
                "Player movement locked while scripted actors and timeline cameras run."
            }
        }
    }

    pub fn is_vanilla(self) -> bool {
        self == Self::LiveRealTime
    }
}

/// Complete Horizon-native Studio override configuration.
///
/// Defaults cleanly to pure 1:1 Minecraft 26.3 behavior (`EngineOverrides::vanilla_1to1`).
#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct EngineOverrides {
    pub hud_mode: HudOverrideMode,
    pub hidden_vanilla_layers: Vec<String>,
    pub camera_mode: CameraOverrideMode,
    pub world_simulation: WorldSimMode,
    pub cinematics_fx: bool,
    pub logic_and_scripts: bool,
}

impl EngineOverrides {
    /// Returns the pure 1:1 Minecraft 26.3 configuration (identical to [`Default::default`]).
    pub fn vanilla_1to1() -> Self {
        Self::default()
    }

    /// Returns `true` if every setting matches authentic 1:1 Vanilla Minecraft.
    pub fn is_pure_vanilla(&self) -> bool {
        self.custom_override_count() == 0
    }

    /// Counts active overrides deviating from 1:1 Vanilla defaults.
    pub fn custom_override_count(&self) -> usize {
        let mut count = 0;
        if !self.hud_mode.is_vanilla() || !self.hidden_vanilla_layers.is_empty() {
            count += 1;
        }
        if !self.camera_mode.is_vanilla() {
            count += 1;
        }
        if !self.world_simulation.is_vanilla() {
            count += 1;
        }
        if self.cinematics_fx {
            count += 1;
        }
        if self.logic_and_scripts {
            count += 1;
        }
        count
    }

    /// Evaluates whether Horizon's `Hooks::gui_layer_pre` should cancel `layer_id`.
    pub fn should_hide_vanilla_layer(&self, layer_id: &str) -> bool {
        match self.hud_mode {
            HudOverrideMode::Vanilla1To1 => false,
            HudOverrideMode::SelectiveLayers => self.is_layer_hidden(layer_id),
            HudOverrideMode::CustomOnly | HudOverrideMode::HiddenForCutscene => true,
        }
    }

    /// Returns `true` when Studio custom overlays (Objective Tracker, Score HUD, Speech Bubbles)
    /// should render via `Hooks::gui_render_post`.
    pub fn should_draw_custom_hud(&self) -> bool {
        self.hud_mode != HudOverrideMode::HiddenForCutscene
    }

    /// Returns `true` if `layer_id` is listed in [`Self::hidden_vanilla_layers`].
    pub fn is_layer_hidden(&self, layer_id: &str) -> bool {
        self.hidden_vanilla_layers.iter().any(|id| id == layer_id)
    }

    /// Adds or removes `layer_id` from [`Self::hidden_vanilla_layers`] (deduplicated).
    pub fn set_layer_hidden(&mut self, layer_id: &str, hidden: bool) {
        if hidden {
            if !self.is_layer_hidden(layer_id) {
                self.hidden_vanilla_layers.push(layer_id.to_owned());
            }
        } else {
            self.hidden_vanilla_layers.retain(|id| id != layer_id);
        }
    }

    /// Serializes this configuration into a JSON value.
    pub fn to_value(&self) -> serde_json::Value {
        serde_json::to_value(self).unwrap_or(serde_json::Value::Null)
    }

    /// Deserializes from a JSON value, filling omitted fields with 1:1 Vanilla defaults.
    pub fn from_value(value: &serde_json::Value) -> Result<Self, serde_json::Error> {
        serde_json::from_value(value.clone())
    }

    /// Persists these overrides into a `Sequence.extensions` map under [`EXTENSION_KEY`].
    pub fn save_to_extensions(&self, ext: &mut BTreeMap<String, serde_json::Value>) {
        if let Ok(val) = serde_json::to_value(self) {
            ext.insert(EXTENSION_KEY.to_string(), val);
        }
    }

    /// Loads overrides from a `Sequence.extensions` map, defaulting to pure 1:1 Vanilla if absent or invalid.
    pub fn load_from_extensions(ext: &BTreeMap<String, serde_json::Value>) -> Self {
        ext.get(EXTENSION_KEY)
            .and_then(|v| serde_json::from_value::<Self>(v.clone()).ok())
            .unwrap_or_default()
    }
}

/// Renders the Horizon-native Studio Overrides inspector with zero-overlap mode dropdowns,
/// individual checkboxes for all 15 Horizon vanilla HUD layers, and a one-click
/// `"Reset All to 1:1 Vanilla"` button.
///
/// Returns `true` if any override changed.
pub fn engine_overrides_panel(ui: &mut Ui, overrides: &mut EngineOverrides) -> bool {
    let mut changed = false;
    let custom_count = overrides.custom_override_count();

    ui.horizontal(|ui| {
        ui.strong("Horizon Engine Overrides");
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if custom_count == 0 {
                draw_status_badge(ui, "1:1 Vanilla", true);
            } else {
                let label = if custom_count == 1 {
                    "1 Override".to_string()
                } else {
                    format!("{custom_count} Overrides")
                };
                draw_status_badge(ui, &label, false);
            }
        });
    });
    ui.add_space(3.0);
    if ui
        .add_enabled(
            custom_count > 0,
            egui::Button::new("Reset All to 1:1 Vanilla").small(),
        )
        .on_hover_text("Restore every override to authentic 1:1 Minecraft 26.3 defaults")
        .clicked()
    {
        *overrides = EngineOverrides::vanilla_1to1();
        changed = true;
    }
    ui.separator();

    egui::ScrollArea::vertical()
        .id_salt("studio_gameplay_engine_overrides_scroll")
        .show(ui, |ui| {
            let combo_w = (ui.available_width() - 135.0).clamp(110.0, 180.0);

            egui::Grid::new("studio_gameplay_engine_overrides_grid")
                .num_columns(3)
                .spacing([8.0, 6.0])
                .striped(true)
                .show(ui, |ui| {
                    ui.strong(RichText::new("Subsystem").small());
                    ui.strong(RichText::new("Active Mode").small());
                    ui.strong(RichText::new("Status").small());
                    ui.end_row();

                    changed |= override_combo_row(
                        ui,
                        "HUD Composition",
                        "override_hud_mode",
                        combo_w,
                        &mut overrides.hud_mode,
                        &HudOverrideMode::ALL,
                        HudOverrideMode::label,
                        HudOverrideMode::description,
                        HudOverrideMode::is_vanilla,
                    );
                    changed |= override_combo_row(
                        ui,
                        "Camera",
                        "override_camera_mode",
                        combo_w,
                        &mut overrides.camera_mode,
                        &CameraOverrideMode::ALL,
                        CameraOverrideMode::label,
                        CameraOverrideMode::description,
                        CameraOverrideMode::is_vanilla,
                    );
                    changed |= override_combo_row(
                        ui,
                        "World Sim",
                        "override_world_sim",
                        combo_w,
                        &mut overrides.world_simulation,
                        &WorldSimMode::ALL,
                        WorldSimMode::label,
                        WorldSimMode::description,
                        WorldSimMode::is_vanilla,
                    );
                });

            ui.add_space(8.0);
            ui.label(RichText::new("Studio Engine Hooks").strong().size(12.0));
            ui.add_space(2.0);
            changed |= ui
                .checkbox(
                    &mut overrides.cinematics_fx,
                    "Cinema 4D Dynamic Lights & WGSL PostFX",
                )
                .on_hover_text(
                    "Composite Studio dynamic colored lights, volumetric cones, and WGSL PostFX over real Horizon",
                )
                .changed();
            changed |= ui
                .checkbox(
                    &mut overrides.logic_and_scripts,
                    "Live Node Graph, Ink Narrative & Rhai Hooks",
                )
                .on_hover_text(
                    "Forward Horizon block, entity, interact, damage, and tick hooks to Studio Logic & Rhai",
                )
                .changed();

            ui.add_space(8.0);
            let hidden_count = overrides.hidden_vanilla_layers.len();
            let layers_title = if hidden_count == 0 {
                "Vanilla HUD Layers (all 15 visible)".to_string()
            } else {
                format!("Vanilla HUD Layers ({hidden_count}/15 hidden)")
            };
            egui::CollapsingHeader::new(RichText::new(layers_title).strong().size(12.0))
                .default_open(overrides.hud_mode == HudOverrideMode::SelectiveLayers)
                .show(ui, |ui| {
                    if overrides.hud_mode != HudOverrideMode::SelectiveLayers {
                        ui.label(
                            RichText::new(
                                "Toggling a layer below automatically switches HUD Composition to Selective Layers.",
                            )
                            .small()
                            .color(Color32::from_rgb(160, 168, 184)),
                        );
                    }
                    ui.horizontal(|ui| {
                        if ui.small_button("Show All").clicked() {
                            overrides.hidden_vanilla_layers.clear();
                            changed = true;
                        }
                        if ui.small_button("Hide All").clicked() {
                            overrides.hud_mode = HudOverrideMode::SelectiveLayers;
                            overrides.hidden_vanilla_layers = HORIZON_VANILLA_HUD_LAYERS
                                .iter()
                                .map(|(id, _)| (*id).to_owned())
                                .collect();
                            changed = true;
                        }
                    });
                    ui.add_space(2.0);

                    for &(layer_id, display_label) in &HORIZON_VANILLA_HUD_LAYERS {
                        let mut visible = !overrides.is_layer_hidden(layer_id);
                        if ui
                            .checkbox(&mut visible, display_label)
                            .on_hover_text(format!("Horizon gui_layer_pre id: {layer_id}"))
                            .changed()
                        {
                            overrides.set_layer_hidden(layer_id, !visible);
                            if !visible && overrides.hud_mode == HudOverrideMode::Vanilla1To1 {
                                overrides.hud_mode = HudOverrideMode::SelectiveLayers;
                            }
                            changed = true;
                        }
                    }
                });
        });

    changed
}

#[allow(clippy::too_many_arguments)]
fn override_combo_row<T: Copy + PartialEq>(
    ui: &mut Ui,
    subsystem_name: &str,
    id_salt: &str,
    combo_width: f32,
    current: &mut T,
    all: &[T],
    label_fn: fn(T) -> &'static str,
    desc_fn: fn(T) -> &'static str,
    is_vanilla_fn: fn(T) -> bool,
) -> bool {
    let mut changed = false;
    let desc = desc_fn(*current);
    ui.label(RichText::new(subsystem_name).size(11.5))
        .on_hover_text(desc);

    egui::ComboBox::from_id_salt(id_salt)
        .selected_text(label_fn(*current))
        .width(combo_width)
        .show_ui(ui, |ui| {
            for &variant in all {
                let resp = ui
                    .selectable_value(current, variant, label_fn(variant))
                    .on_hover_text(desc_fn(variant));
                if resp.changed() {
                    changed = true;
                }
            }
        });

    let is_vanilla = is_vanilla_fn(*current);
    draw_status_badge(ui, if is_vanilla { "1:1" } else { "Mod" }, is_vanilla);
    ui.end_row();
    changed
}

fn draw_status_badge(ui: &mut Ui, text: &str, is_vanilla: bool) {
    let (fg, bg) = if is_vanilla {
        (
            ACCENT_GREEN,
            Color32::from_rgba_unmultiplied(91, 194, 54, 34),
        )
    } else {
        (
            OVERRIDE_AMBER,
            Color32::from_rgba_unmultiplied(236, 174, 58, 36),
        )
    };
    egui::Frame::NONE
        .fill(bg)
        .stroke(Stroke::new(1.0, fg.linear_multiply(0.75)))
        .corner_radius(CornerRadius::same(4))
        .inner_margin(egui::Margin::symmetric(6, 2))
        .show(ui, |ui| {
            ui.label(RichText::new(text).small().strong().color(fg));
        });
}
