//! Horizon-native Studio Engine Overrides architecture.
//!
//! Defaults to 100% authentic 1:1 Minecraft 26.3 (`horizon-client`) behavior and lets
//! creators selectively cancel individual Horizon vanilla HUD layers, switch play-mode
//! cameras, control world simulation stepping, and toggle Cinema 4D FX / Live Logic hooks.

use egui::{Color32, CornerRadius, RichText, Stroke, Ui};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use studio_ui_kit::{
    AMBER, AMBER_FILL, ButtonRole, CHIP_RADIUS_U8, PillTone, TEXT_PRIMARY, TEXT_SECONDARY,
    collapsible_section, property_row, property_slider, status_pill, styled_button,
};

/// Key used inside `Sequence.extensions` when persisting [`EngineOverrides`].
pub const EXTENSION_KEY: &str = "studio_engine_overrides";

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
    OverTheShoulderFishing,
    IsometricArpg,
    DirectorCinematic,
}

impl CameraOverrideMode {
    pub const ALL: [Self; 9] = [
        Self::VanillaPlayer,
        Self::ThirdPersonLocked,
        Self::TopDownRpg,
        Self::SideScroller2D,
        Self::LaneRunner3D,
        Self::FirstPersonDoom,
        Self::OverTheShoulderFishing,
        Self::IsometricArpg,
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
            Self::OverTheShoulderFishing => "Over-Shoulder Fishing",
            Self::IsometricArpg => "Isometric ARPG (Dungeons)",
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
            Self::OverTheShoulderFishing => {
                "Cozy third-person over-the-shoulder fishing camera overlooking the river."
            }
            Self::IsometricArpg => {
                "Minecraft Dungeons 3/4 isometric ARPG camera with configurable yaw, pitch, distance, FOV, and lookahead."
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

/// Default Minecraft gamemode automatically applied when entering Play Mode for an experience.
///
/// Leaving this as [`PlayGamemode::VanillaDefault`] keeps 1:1 Vanilla behavior; choosing
/// [`PlayGamemode::Adventure`] or [`PlayGamemode::CustomLocked`] stops players from breaking
/// blocks or opening the Creative inventory by accident during Narrative, RPG, or Arcade games.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum PlayGamemode {
    /// Keep the world's existing gamemode untouched (1:1 Vanilla default).
    #[default]
    VanillaDefault,
    /// Authentic Minecraft Adventure mode — cannot break or place blocks accidentally.
    Adventure,
    /// Authentic Minecraft Survival mode.
    Survival,
    /// Creative mode — intended for Animation Sandbox & live building experiences.
    Creative,
    /// Spectator fly-through mode.
    Spectator,
    /// Custom locked experience mode (Adventure + vanilla inventory, item drop & hotbar keys disabled).
    /// Ideal for Arcade Runners (Subway Surfer), Fishing, and Classic FPS experiences.
    CustomLocked,
}

impl PlayGamemode {
    pub const ALL: [Self; 6] = [
        Self::VanillaDefault,
        Self::Adventure,
        Self::Survival,
        Self::Creative,
        Self::Spectator,
        Self::CustomLocked,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::VanillaDefault => "Vanilla Default",
            Self::Adventure => "Adventure",
            Self::Survival => "Survival",
            Self::Creative => "Creative",
            Self::Spectator => "Spectator",
            Self::CustomLocked => "Custom Locked",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::VanillaDefault => "Leave the world's current Minecraft gamemode untouched.",
            Self::Adventure => {
                "Minecraft Adventure mode — prevents accidental block breaking/placing during RPG & Narrative play."
            }
            Self::Survival => "Standard Minecraft Survival mode with health, hunger, and gathering.",
            Self::Creative => "Minecraft Creative mode — flight and full creative block building.",
            Self::Spectator => "Minecraft Spectator mode — no-clip camera fly-through.",
            Self::CustomLocked => {
                "Adventure mode with vanilla inventory (E), item drops (Q), and unused hotbar controls disabled."
            }
        }
    }

    /// Returns the underlying Minecraft 26.3 `/gamemode` token when an override is requested.
    pub fn mc_gamemode_token(self) -> Option<&'static str> {
        match self {
            Self::VanillaDefault => None,
            Self::Adventure | Self::CustomLocked => Some("adventure"),
            Self::Survival => Some("survival"),
            Self::Creative => Some("creative"),
            Self::Spectator => Some("spectator"),
        }
    }

    pub fn is_vanilla(self) -> bool {
        self == Self::VanillaDefault
    }
}

/// Primary key used to trigger NPC dialogues and world interaction prompts in Play Mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum InteractKey {
    /// `[F]` — dedicated Adventure/RPG interact key (zero clash with Minecraft's `[E]` inventory!).
    #[default]
    KeyF,
    /// `[E]` — classic interact key (automatically consumed when a prompt is active or vanilla inventory is disabled).
    KeyE,
    /// Right-click directly on the NPC/entity (pure Minecraft interaction).
    RightClick,
}

impl InteractKey {
    pub const ALL: [Self; 3] = [Self::KeyF, Self::KeyE, Self::RightClick];

    pub fn label(self) -> &'static str {
        match self {
            Self::KeyF => "[F] Interact (No E Clash)",
            Self::KeyE => "[E] Interact",
            Self::RightClick => "Right-Click Entity",
        }
    }

    pub fn prompt_badge(self) -> &'static str {
        match self {
            Self::KeyF => "[F]",
            Self::KeyE => "[E]",
            Self::RightClick => "[RMB]",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::KeyF => {
                "Press [F] near NPCs or markers to interact — never collides with Minecraft's [E] inventory."
            }
            Self::KeyE => {
                "Press [E] near NPCs or markers to interact (consumed before vanilla inventory opens)."
            }
            Self::RightClick => {
                "Right-click live Minecraft NPCs directly with no extra keyboard prompt key."
            }
        }
    }

    pub fn is_vanilla(self) -> bool {
        self == Self::KeyF
    }
}

fn default_true() -> bool {
    true
}

fn default_sidescroller_ortho_half_height() -> f32 {
    7.5
}

fn default_sidescroller_camera_distance() -> f32 {
    18.0
}

fn default_sidescroller_lookahead() -> f32 {
    2.2
}

fn default_iso_yaw_deg() -> f32 {
    -135.0
}

fn default_iso_pitch_deg() -> f32 {
    40.0
}

fn default_iso_distance() -> f32 {
    15.5
}

fn default_iso_fov_deg() -> f32 {
    36.0
}

fn default_iso_lookahead() -> f32 {
    1.6
}

/// Complete Horizon-native Studio override configuration.
///
/// Defaults cleanly to pure 1:1 Minecraft 26.3 behavior (`EngineOverrides::vanilla_1to1`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EngineOverrides {
    pub hud_mode: HudOverrideMode,
    pub hidden_vanilla_layers: Vec<String>,
    pub camera_mode: CameraOverrideMode,
    pub world_simulation: WorldSimMode,
    pub play_gamemode: PlayGamemode,
    #[serde(default = "default_true")]
    pub allow_vanilla_inventory: bool,
    /// When `false`, right-clicking `minecraft:villager` or `minecraft:wandering_trader`
    /// never opens Minecraft's vanilla trading GUI (Studio Dialogues & RPG Shops still fire!).
    #[serde(default = "default_true")]
    pub allow_villager_trading: bool,
    /// When `false`, right-clicking vanilla container/workstation blocks (Chests, Barrels,
    /// Crafting Tables, Furnaces, Anvils, Enchanting Tables, Lecterns, Beds) never opens vanilla GUIs.
    #[serde(default = "default_true")]
    pub allow_vanilla_containers: bool,
    /// When `false`, cancels all vanilla entity right-click actions (mounts, boats, item frames, etc.)
    /// while still forwarding `EntityInteracted` to Studio Logic/Dialogues.
    #[serde(default = "default_true")]
    pub allow_vanilla_entity_interact: bool,
    /// When `false`, blocks tossing items (`[Q]` / `item_toss`) in Play Mode.
    #[serde(default = "default_true")]
    pub allow_item_drop: bool,
    /// When `false`, cancels block breaking at the server hook level in Play Mode.
    #[serde(default = "default_true")]
    pub allow_block_breaking: bool,
    /// When `false`, cancels block placing at the server hook level in Play Mode.
    #[serde(default = "default_true")]
    pub allow_block_placing: bool,
    pub interact_key: InteractKey,
    /// Uses true reversed-Z orthographic projection (`WorldView::with_ortho_half_height`) when
    /// `camera_mode == CameraOverrideMode::SideScroller2D` for crisp 2D Mario-style visuals.
    #[serde(default = "default_true")]
    pub sidescroller_orthographic: bool,
    /// Orthographic vertical half-height in world blocks for `SideScroller2D` (`4.0..=18.0`).
    #[serde(default = "default_sidescroller_ortho_half_height")]
    pub sidescroller_ortho_half_height: f32,
    /// Camera Z standoff distance in blocks for `SideScroller2D` (`8.0..=40.0`).
    #[serde(default = "default_sidescroller_camera_distance")]
    pub sidescroller_camera_distance: f32,
    /// Horizontal camera lookahead in facing direction for `SideScroller2D` (`0.0..=6.0`).
    #[serde(default = "default_sidescroller_lookahead")]
    pub sidescroller_lookahead: f32,
    /// Horizontal azimuth yaw in degrees for `IsometricArpg` (default `-135.0`).
    #[serde(default = "default_iso_yaw_deg")]
    pub iso_yaw_deg: f32,
    /// Downward pitch angle in degrees for `IsometricArpg` (default `40.0`).
    #[serde(default = "default_iso_pitch_deg")]
    pub iso_pitch_deg: f32,
    /// Camera standoff distance in blocks for `IsometricArpg` (default `15.5`).
    #[serde(default = "default_iso_distance")]
    pub iso_distance: f32,
    /// Vertical field of view in degrees for `IsometricArpg` (default `36.0`).
    #[serde(default = "default_iso_fov_deg")]
    pub iso_fov_deg: f32,
    /// Cursor/movement lookahead distance in blocks for `IsometricArpg` (default `1.6`).
    #[serde(default = "default_iso_lookahead")]
    pub iso_lookahead: f32,
    pub cinematics_fx: bool,
    pub logic_and_scripts: bool,
}

impl Default for EngineOverrides {
    fn default() -> Self {
        Self {
            hud_mode: HudOverrideMode::Vanilla1To1,
            hidden_vanilla_layers: Vec::new(),
            camera_mode: CameraOverrideMode::VanillaPlayer,
            world_simulation: WorldSimMode::LiveRealTime,
            play_gamemode: PlayGamemode::VanillaDefault,
            allow_vanilla_inventory: true,
            allow_villager_trading: true,
            allow_vanilla_containers: true,
            allow_vanilla_entity_interact: true,
            allow_item_drop: true,
            allow_block_breaking: true,
            allow_block_placing: true,
            interact_key: InteractKey::KeyF,
            sidescroller_orthographic: true,
            sidescroller_ortho_half_height: default_sidescroller_ortho_half_height(),
            sidescroller_camera_distance: default_sidescroller_camera_distance(),
            sidescroller_lookahead: default_sidescroller_lookahead(),
            iso_yaw_deg: default_iso_yaw_deg(),
            iso_pitch_deg: default_iso_pitch_deg(),
            iso_distance: default_iso_distance(),
            iso_fov_deg: default_iso_fov_deg(),
            iso_lookahead: default_iso_lookahead(),
            cinematics_fx: false,
            logic_and_scripts: false,
        }
    }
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
        if !self.play_gamemode.is_vanilla() {
            count += 1;
        }
        if !self.allow_vanilla_inventory
            || !self.allow_villager_trading
            || !self.allow_vanilla_containers
            || !self.allow_vanilla_entity_interact
            || !self.allow_item_drop
            || !self.allow_block_breaking
            || !self.allow_block_placing
        {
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

    /// Returns `true` when vanilla Minecraft's `[E]` inventory screen should be blocked in Play Mode.
    pub fn vanilla_inventory_blocked(&self) -> bool {
        !self.allow_vanilla_inventory || self.play_gamemode == PlayGamemode::CustomLocked
    }

    /// Returns `true` when unused vanilla hotbar/drop/offhand keys (`Q`, `1..9`, `F`) should be blocked.
    pub fn vanilla_hotbar_blocked(&self) -> bool {
        self.play_gamemode == PlayGamemode::CustomLocked
    }

    /// Returns `true` when vanilla Villager / Wandering Trader trade screens should be suppressed.
    pub fn villager_trading_blocked(&self) -> bool {
        !self.allow_villager_trading
            || !self.allow_vanilla_entity_interact
            || self.play_gamemode == PlayGamemode::CustomLocked
    }

    /// Returns `true` when vanilla Chest / Barrel / Furnace / Crafting Table screens should be suppressed.
    pub fn vanilla_containers_blocked(&self) -> bool {
        !self.allow_vanilla_containers || self.play_gamemode == PlayGamemode::CustomLocked
    }

    /// Returns `true` when all vanilla entity right-click actions should be suppressed.
    pub fn vanilla_entity_interact_blocked(&self) -> bool {
        !self.allow_vanilla_entity_interact || self.play_gamemode == PlayGamemode::CustomLocked
    }

    /// Returns `true` when dropping items (`[Q]` / `item_toss`) should be cancelled in Play Mode.
    pub fn item_drop_blocked(&self) -> bool {
        !self.allow_item_drop || self.play_gamemode == PlayGamemode::CustomLocked
    }

    /// Returns `true` when block breaking should be cancelled at the server hook in Play Mode.
    pub fn block_breaking_blocked(&self) -> bool {
        !self.allow_block_breaking || self.play_gamemode == PlayGamemode::CustomLocked
    }

    /// Returns `true` when block placing should be cancelled at the server hook in Play Mode.
    pub fn block_placing_blocked(&self) -> bool {
        !self.allow_block_placing || self.play_gamemode == PlayGamemode::CustomLocked
    }

    /// Replaces `[E]` / `[F]` / `[RMB]` prompt tags in an authored interaction label with the
    /// active [`InteractKey`] badge so HUD prompts always match the live input binding.
    pub fn format_interaction_prompt(&self, raw_label: &str) -> String {
        let badge = self.interact_key.prompt_badge();
        if raw_label.contains("[E]") {
            raw_label.replace("[E]", badge)
        } else if raw_label.contains("[F]") {
            raw_label.replace("[F]", badge)
        } else if raw_label.contains("[RMB]") {
            raw_label.replace("[RMB]", badge)
        } else {
            format!("{badge} {raw_label}")
        }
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

/// Renders the Horizon-native Studio Overrides inspector with responsive 2-column property rows,
/// amber modified indicators, collapsible sub-sections, and a one-click `"Reset to 1:1 Vanilla"` button.
///
/// Returns `true` if any override changed.
pub fn engine_overrides_panel(ui: &mut Ui, overrides: &mut EngineOverrides) -> bool {
    let mut changed = false;
    let custom_count = overrides.custom_override_count();

    ui.horizontal(|ui| {
        ui.label(
            RichText::new("Horizon Engine Overrides")
                .strong()
                .size(12.5)
                .color(TEXT_PRIMARY),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if custom_count == 0 {
                status_pill(ui, "1:1 Vanilla", PillTone::Success);
            } else {
                status_pill(ui, &format!("{custom_count} Modified"), PillTone::Warn);
            }
        });
    });
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        let reset_resp = ui
            .add_enabled_ui(custom_count > 0, |ui| {
                styled_button(ui, "Reset to 1:1 Vanilla", ButtonRole::Secondary)
            })
            .inner
            .on_hover_text("Restore every override to authentic 1:1 Minecraft 26.3 defaults");
        if reset_resp.clicked() {
            *overrides = EngineOverrides::vanilla_1to1();
            changed = true;
        }
    });
    ui.add_space(4.0);
    ui.separator();
    ui.add_space(4.0);

    // Primary 2-column responsive override dropdowns (zero clipped 3rd status column)
    let hud_modified =
        !overrides.hud_mode.is_vanilla() || !overrides.hidden_vanilla_layers.is_empty();
    changed |= override_combo_row(
        ui,
        "HUD Composition",
        "override_hud_mode",
        &mut overrides.hud_mode,
        &HudOverrideMode::ALL,
        HudOverrideMode::label,
        HudOverrideMode::description,
        hud_modified,
    );
    let cam_modified = !overrides.camera_mode.is_vanilla();
    changed |= override_combo_row(
        ui,
        "Camera",
        "override_camera_mode",
        &mut overrides.camera_mode,
        &CameraOverrideMode::ALL,
        CameraOverrideMode::label,
        CameraOverrideMode::description,
        cam_modified,
    );
    let sim_modified = !overrides.world_simulation.is_vanilla();
    changed |= override_combo_row(
        ui,
        "World Sim",
        "override_world_sim",
        &mut overrides.world_simulation,
        &WorldSimMode::ALL,
        WorldSimMode::label,
        WorldSimMode::description,
        sim_modified,
    );
    let gm_modified = !overrides.play_gamemode.is_vanilla();
    changed |= override_combo_row(
        ui,
        "Play Gamemode",
        "override_play_gamemode",
        &mut overrides.play_gamemode,
        &PlayGamemode::ALL,
        PlayGamemode::label,
        PlayGamemode::description,
        gm_modified,
    );
    let key_modified = !overrides.interact_key.is_vanilla();
    changed |= override_combo_row(
        ui,
        "Interact Key",
        "override_interact_key",
        &mut overrides.interact_key,
        &InteractKey::ALL,
        InteractKey::label,
        InteractKey::description,
        key_modified,
    );

    ui.add_space(6.0);

    // Play Controls & Vanilla Restrictions (open when any restriction is active, collapsed when all vanilla defaults allowed)
    let restricted_count = [
        !overrides.allow_vanilla_inventory,
        !overrides.allow_villager_trading,
        !overrides.allow_vanilla_containers,
        !overrides.allow_vanilla_entity_interact,
        !overrides.allow_item_drop,
        !overrides.allow_block_breaking,
        !overrides.allow_block_placing,
    ]
    .into_iter()
    .filter(|&restricted| restricted)
    .count();
    let restrictions_badge_text = if restricted_count == 0 {
        "Vanilla".to_string()
    } else {
        format!("{restricted_count} Locked")
    };
    let restrictions_tone = if restricted_count == 0 {
        PillTone::Neutral
    } else {
        PillTone::Warn
    };
    collapsible_section(
        ui,
        "overrides_play_controls_restrictions",
        "Play Controls & Vanilla Restrictions",
        Some((restrictions_badge_text.as_str(), restrictions_tone)),
        restricted_count > 0,
        |ui| {
            changed |= ui
                .checkbox(
                    &mut overrides.allow_vanilla_inventory,
                    "Allow Vanilla Inventory ([E])",
                )
                .on_hover_text(
                    "Uncheck for Narrative, RPG (custom [Tab] inventory), Arcade, or Side-Scroller modes so [E] never opens Minecraft's inventory",
                )
                .changed();
            changed |= ui
                .checkbox(
                    &mut overrides.allow_villager_trading,
                    "Allow Villager / Trader GUI",
                )
                .on_hover_text(
                    "Uncheck to suppress Minecraft's native Villager & Wandering Trader trade screens while keeping Studio Dialogues & RPG Shops active on right-click",
                )
                .changed();
            changed |= ui
                .checkbox(
                    &mut overrides.allow_vanilla_containers,
                    "Allow Container & Workstation GUIs",
                )
                .on_hover_text(
                    "Uncheck to prevent opening vanilla Chest, Barrel, Crafting Table, Furnace, Anvil, Enchanting Table, or Bed screens in custom experiences",
                )
                .changed();
            changed |= ui
                .checkbox(
                    &mut overrides.allow_vanilla_entity_interact,
                    "Allow Other Entity Right-Clicks",
                )
                .on_hover_text(
                    "Uncheck to block mounting horses/boats or editing item frames/armor stands while still emitting EntityInteracted hooks",
                )
                .changed();
            ui.horizontal_wrapped(|ui| {
                changed |= ui
                    .checkbox(&mut overrides.allow_item_drop, "Item Drop ([Q])")
                    .changed();
                changed |= ui
                    .checkbox(&mut overrides.allow_block_breaking, "Block Break")
                    .changed();
                changed |= ui
                    .checkbox(&mut overrides.allow_block_placing, "Block Place")
                    .changed();
            });
        },
    );

    ui.add_space(4.0);

    // Studio Subsystems
    let subsystems_active =
        usize::from(overrides.cinematics_fx) + usize::from(overrides.logic_and_scripts);
    let subsystems_badge = if subsystems_active == 0 {
        "Off".to_string()
    } else {
        format!("{subsystems_active} Active")
    };
    let subsystems_tone = if subsystems_active == 0 {
        PillTone::Neutral
    } else {
        PillTone::Success
    };
    collapsible_section(
        ui,
        "overrides_studio_subsystems",
        "Studio Subsystems",
        Some((subsystems_badge.as_str(), subsystems_tone)),
        subsystems_active > 0,
        |ui| {
            changed |= ui
                .checkbox(
                    &mut overrides.cinematics_fx,
                    "Cinema 4D Lights & WGSL PostFX",
                )
                .on_hover_text(
                    "Composite Studio dynamic colored lights, volumetric cones, and WGSL PostFX (including Retro CRT & Fisheye) over real Horizon",
                )
                .changed();
            changed |= ui
                .checkbox(
                    &mut overrides.logic_and_scripts,
                    "Live Node Graph, Ink & Rhai Hooks",
                )
                .on_hover_text(
                    "Forward Horizon block, entity, interact, damage, and tick hooks to Studio Logic & Rhai",
                )
                .changed();
        },
    );

    ui.add_space(4.0);

    // 2D Orthographic Side-Scroller Camera (open by default in SideScroller2D, collapsed otherwise)
    let is_sidescroller = overrides.camera_mode == CameraOverrideMode::SideScroller2D;
    let ss_badge = if is_sidescroller {
        Some((
            if overrides.sidescroller_orthographic {
                "Ortho"
            } else {
                "2.5D"
            },
            PillTone::Info,
        ))
    } else {
        None
    };
    collapsible_section(
        ui,
        "overrides_sidescroller_ortho_cam",
        "2D Orthographic Side-Scroller Camera",
        ss_badge,
        is_sidescroller,
        |ui| {
            changed |= ui
                .checkbox(
                    &mut overrides.sidescroller_orthographic,
                    "True Orthographic 2D Projection",
                )
                .on_hover_text(
                    "Render Side-Scroller 2D with a distortion-free orthographic lens (uncheck for 2.5D perspective with shader packs)",
                )
                .changed();
            changed |= property_slider(
                ui,
                "Ortho Zoom (Half-H)",
                &mut overrides.sidescroller_ortho_half_height,
                4.0..=18.0,
                " blk",
                Some("Orthographic vertical half-height in world blocks for SideScroller2D"),
            )
            .changed();
            changed |= property_slider(
                ui,
                "Camera Distance",
                &mut overrides.sidescroller_camera_distance,
                8.0..=40.0,
                " blk",
                Some("Camera Z standoff distance in world blocks for SideScroller2D"),
            )
            .changed();
            changed |= property_slider(
                ui,
                "Lookahead",
                &mut overrides.sidescroller_lookahead,
                0.0..=6.0,
                " blk",
                Some("Horizontal camera lookahead in the player's facing direction"),
            )
            .changed();
        },
    );

    ui.add_space(4.0);

    // Isometric ARPG Camera (Dungeons) — auto-open when IsometricArpg is selected
    let is_iso_arpg = overrides.camera_mode == CameraOverrideMode::IsometricArpg;
    let iso_badge = if is_iso_arpg {
        Some(("ARPG", PillTone::Info))
    } else {
        None
    };
    collapsible_section(
        ui,
        "overrides_isometric_arpg_cam",
        "Isometric ARPG Camera (Dungeons)",
        iso_badge,
        is_iso_arpg,
        |ui| {
            changed |= property_slider(
                ui,
                "Iso Yaw",
                &mut overrides.iso_yaw_deg,
                -180.0..=180.0,
                "°",
                Some("Isometric horizontal camera angle in degrees (default -135°)"),
            )
            .changed();
            changed |= property_slider(
                ui,
                "Iso Pitch",
                &mut overrides.iso_pitch_deg,
                20.0..=68.0,
                "°",
                Some("Isometric downward tilt angle in degrees (default 40°)"),
            )
            .changed();
            changed |= property_slider(
                ui,
                "Iso Distance",
                &mut overrides.iso_distance,
                8.0..=30.0,
                " blk",
                Some("Camera distance from the hero in world blocks (default 15.5)"),
            )
            .changed();
            changed |= property_slider(
                ui,
                "Iso FOV",
                &mut overrides.iso_fov_deg,
                24.0..=60.0,
                "°",
                Some("Telephoto isometric vertical field of view (default 36°)"),
            )
            .changed();
            changed |= property_slider(
                ui,
                "Lookahead",
                &mut overrides.iso_lookahead,
                0.0..=4.5,
                " blk",
                Some("Cursor/movement camera lead in world blocks (default 1.6)"),
            )
            .changed();
        },
    );

    ui.add_space(4.0);

    // Vanilla HUD Layers (all 15 Horizon gui_layer_pre hooks)
    let hidden_count = overrides.hidden_vanilla_layers.len();
    let layers_badge = if hidden_count == 0 {
        "15/15 Visible".to_string()
    } else {
        format!("{hidden_count}/15 Hidden")
    };
    let layers_tone = if hidden_count == 0 {
        PillTone::Neutral
    } else {
        PillTone::Warn
    };
    collapsible_section(
        ui,
        "overrides_vanilla_hud_layers",
        "Vanilla HUD Layers",
        Some((layers_badge.as_str(), layers_tone)),
        overrides.hud_mode == HudOverrideMode::SelectiveLayers,
        |ui| {
            if overrides.hud_mode != HudOverrideMode::SelectiveLayers {
                ui.label(
                    RichText::new(
                        "Toggling a layer below automatically switches HUD Composition to Selective Layers.",
                    )
                    .small()
                    .color(TEXT_SECONDARY),
                );
                ui.add_space(2.0);
            }
            ui.horizontal(|ui| {
                if styled_button(ui, "Show All", ButtonRole::Secondary).clicked() {
                    overrides.hidden_vanilla_layers.clear();
                    changed = true;
                }
                if styled_button(ui, "Hide All", ButtonRole::Secondary).clicked() {
                    overrides.hud_mode = HudOverrideMode::SelectiveLayers;
                    overrides.hidden_vanilla_layers = HORIZON_VANILLA_HUD_LAYERS
                        .iter()
                        .map(|(id, _)| (*id).to_owned())
                        .collect();
                    changed = true;
                }
            });
            ui.add_space(4.0);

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
        },
    );

    changed
}

#[allow(clippy::too_many_arguments)]
fn override_combo_row<T: Copy + PartialEq>(
    ui: &mut Ui,
    subsystem_name: &str,
    id_salt: &str,
    current: &mut T,
    all: &[T],
    label_fn: fn(T) -> &'static str,
    desc_fn: fn(T) -> &'static str,
    is_modified: bool,
) -> bool {
    let mut changed = false;
    let desc = desc_fn(*current);
    let tip = if is_modified {
        format!("{desc}\nModified from 1:1 Vanilla")
    } else {
        desc.to_string()
    };

    let row_fill = if is_modified {
        AMBER_FILL
    } else {
        Color32::TRANSPARENT
    };
    let frame_resp = egui::Frame::NONE
        .fill(row_fill)
        .corner_radius(CornerRadius::same(CHIP_RADIUS_U8))
        .inner_margin(egui::Margin {
            left: 6,
            right: 2,
            top: 2,
            bottom: 2,
        })
        .show(ui, |ui| {
            property_row(ui, subsystem_name, Some(&tip), |ui, control_w| {
                if is_modified {
                    ui.visuals_mut().widgets.inactive.bg_stroke = Stroke::new(1.0, AMBER);
                }
                egui::ComboBox::from_id_salt(id_salt)
                    .selected_text(label_fn(*current))
                    .width(control_w)
                    .truncate()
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
            });
        });

    if is_modified {
        let r = frame_resp.response.rect;
        let bar = egui::Rect::from_min_max(
            egui::pos2(r.left() + 1.0, r.top() + 2.0),
            egui::pos2(r.left() + 3.5, r.bottom() - 2.0),
        );
        ui.painter().rect_filled(bar, CornerRadius::same(1), AMBER);
    }

    changed
}

#[cfg(test)]
mod narrow_dock_tests {
    use super::*;
    use crate::behavior::BehaviorRegistry;
    use crate::controller_modes::PlayerControllerMode;
    use crate::menu_hud::ExperienceUiConfig;
    use crate::npc_ai::{InteractionKind, NpcAgentState, NpcBehaviorKind, NpcWorldState, WorldInteraction};
    use crate::panels::{
        BehaviorsPanelState, GameDataPanelState, GameDataSubTab, behaviors_panel, game_data_panel,
        rules_panel, ui_menu_editor_panel,
    };
    use crate::physics_sim::{PhysicsSimWorld, draw_physics_panel};
    use crate::rpg::RpgProject;
    use crate::rules::GameRules;
    use crate::sidescroller::{SideScrollerConfig, draw_sidescroller_config_panel};
    use glam::Vec3;

    fn run_in_narrow_dock(width: f32, mut draw: impl FnMut(&mut egui::Ui)) -> f32 {
        let ctx = egui::Context::default();
        studio_ui_kit::apply_studio_theme(&ctx);
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::pos2(0.0, 0.0),
                egui::vec2(width, 960.0),
            )),
            ..Default::default()
        };
        let mut max_right = 0.0f32;
        let mut out = ctx.run_ui(raw, |ui| {
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE.inner_margin(egui::Margin::same(8)))
                .show(ui, |ui| {
                    ui.set_max_width(width - 16.0);
                    draw(ui);
                    max_right = ui.min_rect().right();
                });
        });
        out.textures_delta.clear();
        max_right
    }

    #[test]
    fn narrow_dock_280px_overrides_sidescroller_and_game_data_do_not_overflow() {
        const DOCK_W: f32 = 280.0;
        const TOLERANCE: f32 = 4.0;

        // 1. EngineOverrides with SideScroller2D, SelectiveLayers, restrictions, and subsystems open
        let mut ov = EngineOverrides {
            hud_mode: HudOverrideMode::SelectiveLayers,
            camera_mode: CameraOverrideMode::SideScroller2D,
            play_gamemode: PlayGamemode::CustomLocked,
            allow_vanilla_inventory: false,
            allow_villager_trading: false,
            cinematics_fx: true,
            logic_and_scripts: true,
            ..EngineOverrides::default()
        };
        ov.set_layer_hidden("minecraft:crosshair", true);
        let ov_right = run_in_narrow_dock(DOCK_W, |ui| {
            let _ = engine_overrides_panel(ui, &mut ov);
        });
        assert!(
            ov_right <= DOCK_W + TOLERANCE,
            "engine_overrides_panel overflowed 280px dock: right={ov_right}"
        );

        ov.camera_mode = CameraOverrideMode::IsometricArpg;
        let iso_right = run_in_narrow_dock(DOCK_W, |ui| {
            let _ = engine_overrides_panel(ui, &mut ov);
        });
        assert!(
            iso_right <= DOCK_W + TOLERANCE,
            "engine_overrides_panel(IsometricArpg) overflowed 280px dock: right={iso_right}"
        );

        // 2. Side-Scroller config panel
        let mut ss_cfg = SideScrollerConfig::default();
        let ss_right = run_in_narrow_dock(DOCK_W, |ui| {
            let _ = draw_sidescroller_config_panel(ui, &mut ss_cfg);
        });
        assert!(
            ss_right <= DOCK_W + TOLERANCE,
            "draw_sidescroller_config_panel overflowed 280px dock: right={ss_right}"
        );

        // 3. Game Data panel across all 8 sub-tabs (populated Starter Fantasy + empty states)
        let mut project = RpgProject::starter_fantasy();
        let mut gd_state = GameDataPanelState::default();
        for tab in GameDataSubTab::ALL {
            gd_state.sub_tab = tab;
            gd_state.selected = Some(0);
            let gd_right = run_in_narrow_dock(DOCK_W, |ui| {
                let _ = game_data_panel(ui, &mut project, &mut gd_state);
            });
            assert!(
                gd_right <= DOCK_W + TOLERANCE,
                "game_data_panel({tab:?}) overflowed 280px dock: right={gd_right}"
            );
        }

        let mut empty_project = RpgProject::default();
        let mut empty_state = GameDataPanelState::default();
        for tab in GameDataSubTab::ALL {
            empty_state.sub_tab = tab;
            empty_state.selected = None;
            let right = run_in_narrow_dock(DOCK_W, |ui| {
                let _ = game_data_panel(ui, &mut empty_project, &mut empty_state);
            });
            assert!(
                right <= DOCK_W + TOLERANCE,
                "empty game_data_panel({tab:?}) overflowed 280px dock: right={right}"
            );
        }

        // 4. Physics Sim (collapsed & expanded), Rules, Behaviors, and UI Menu Editor at 280px
        let mut physics = PhysicsSimWorld::new();
        let _ = run_in_narrow_dock(DOCK_W, |ui| {
            draw_physics_panel(&mut physics, Vec3::ZERO, ui);
        });
        physics.config.enabled = true;
        physics.spawn_block_pile(Vec3::new(0.0, 65.0, 0.0), 4);
        let phys_right = run_in_narrow_dock(DOCK_W, |ui| {
            draw_physics_panel(&mut physics, Vec3::ZERO, ui);
        });
        assert!(
            phys_right <= DOCK_W + TOLERANCE,
            "draw_physics_panel overflowed 280px dock: right={phys_right}"
        );

        let mut rules = GameRules::default();
        let rules_right = run_in_narrow_dock(DOCK_W, |ui| {
            let _ = rules_panel(ui, &mut rules);
        });
        assert!(
            rules_right <= DOCK_W + TOLERANCE,
            "rules_panel overflowed 280px dock: right={rules_right}"
        );

        let mut behaviors = BehaviorRegistry::default_behaviors();
        let mut beh_state = BehaviorsPanelState::default();
        let beh_right = run_in_narrow_dock(DOCK_W, |ui| {
            let _ = behaviors_panel(ui, &mut behaviors, &mut beh_state);
        });
        assert!(
            beh_right <= DOCK_W + TOLERANCE,
            "behaviors_panel overflowed 280px dock: right={beh_right}"
        );

        let mut empty_behaviors = BehaviorRegistry::new();
        let mut empty_beh_state = BehaviorsPanelState::default();
        let _ = run_in_narrow_dock(DOCK_W, |ui| {
            let _ = behaviors_panel(ui, &mut empty_behaviors, &mut empty_beh_state);
        });

        let mut ui_cfg = ExperienceUiConfig {
            player_mode: PlayerControllerMode::LaneRunner3D,
            ..ExperienceUiConfig::default()
        };
        let mut npcs = NpcWorldState {
            agents: vec![NpcAgentState::new(
                "ElderRowan",
                Vec3::new(1.0, 64.0, 2.0),
                NpcBehaviorKind::FollowPlayer {
                    min_dist: 2.5,
                    speed: 3.5,
                },
            )],
            interactions: vec![WorldInteraction {
                id: "talk_elder".to_string(),
                label: "[F] Talk to Elder".to_string(),
                kind: InteractionKind::NpcTalk {
                    npc_name: "ElderRowan".to_string(),
                },
                ..WorldInteraction::default()
            }],
        };
        let mut preview_menu = true;
        let menu_right = run_in_narrow_dock(DOCK_W, |ui| {
            let _ = ui_menu_editor_panel(ui, &mut ui_cfg, &mut npcs, &mut preview_menu);
        });
        assert!(
            menu_right <= DOCK_W + TOLERANCE,
            "ui_menu_editor_panel overflowed 280px dock: right={menu_right}"
        );
    }
}
