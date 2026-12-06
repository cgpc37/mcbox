//! Schema-driven Minecraft-style [`GameRules`] with Survival/Creative/Adventure presets.
//!
//! Adding a new rule requires adding one field to [`GameRules`], one row to [`RULE_FIELDS`],
//! and matching arms in [`GameRules::get`] / [`GameRules::set`]; UI panels and JSON persistence
//! update automatically.

use serde::{Deserialize, Serialize};

/// Key used inside `Sequence.extensions` when persisting [`GameRules`].
pub const EXTENSION_KEY: &str = "game_rules";

/// Built-in gameplay rule presets.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum GameModePreset {
    Survival,
    Creative,
    Adventure,
}

impl GameModePreset {
    pub const ALL: [Self; 3] = [Self::Survival, Self::Creative, Self::Adventure];

    pub fn label(self) -> &'static str {
        match self {
            Self::Survival => "Survival",
            Self::Creative => "Creative",
            Self::Adventure => "Adventure",
        }
    }
}

/// Typed widget / constraint specification for a single rule field.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum RuleFieldKind {
    Float { min: f32, max: f32, step: f32 },
    Bool,
    Int { min: i32, max: i32 },
}

/// Static schema descriptor for one [`GameRules`] property.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RuleField {
    pub key: &'static str,
    pub label: &'static str,
    pub group: &'static str,
    pub kind: RuleFieldKind,
    pub tooltip: &'static str,
}

/// Dynamically typed value used with [`GameRules::get`] and [`GameRules::set`].
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "value")]
pub enum RuleValue {
    Float(f32),
    Bool(bool),
    Int(i32),
}

impl RuleValue {
    pub fn as_f32(self) -> Option<f32> {
        match self {
            Self::Float(v) => Some(v),
            Self::Int(v) => Some(v as f32),
            Self::Bool(_) => None,
        }
    }

    pub fn as_bool(self) -> Option<bool> {
        match self {
            Self::Bool(v) => Some(v),
            _ => None,
        }
    }

    pub fn as_i32(self) -> Option<i32> {
        match self {
            Self::Int(v) => Some(v),
            _ => None,
        }
    }
}

fn def_gravity() -> f32 {
    28.0
}
fn def_walk_speed() -> f32 {
    4.317
}
fn def_sprint_speed() -> f32 {
    5.612
}
fn def_sneak_speed() -> f32 {
    1.3
}
fn def_jump_height() -> f32 {
    1.25
}
fn def_fly_speed() -> f32 {
    10.9
}
fn def_true() -> bool {
    true
}
fn def_fall_threshold() -> f32 {
    3.0
}
fn def_reach() -> f32 {
    4.5
}
fn def_day_length() -> f32 {
    1200.0
}
fn def_max_health() -> f32 {
    20.0
}
fn def_max_hunger() -> f32 {
    20.0
}
fn def_hunger_drain() -> f32 {
    1.5
}
fn def_difficulty() -> i32 {
    2
}

/// Complete gameplay rule set with vanilla-inspired survival defaults.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GameRules {
    #[serde(default = "def_gravity")]
    pub gravity: f32,
    #[serde(default = "def_walk_speed")]
    pub walk_speed: f32,
    #[serde(default = "def_sprint_speed")]
    pub sprint_speed: f32,
    #[serde(default = "def_sneak_speed")]
    pub sneak_speed: f32,
    #[serde(default = "def_jump_height")]
    pub jump_height: f32,
    #[serde(default)]
    pub fly_allowed: bool,
    #[serde(default = "def_fly_speed")]
    pub fly_speed: f32,

    #[serde(default = "def_true")]
    pub fall_damage: bool,
    #[serde(default = "def_fall_threshold")]
    pub fall_damage_threshold: f32,
    #[serde(default = "def_max_health")]
    pub max_health: f32,
    #[serde(default = "def_max_hunger")]
    pub max_hunger: f32,
    #[serde(default = "def_hunger_drain")]
    pub hunger_drain_per_minute: f32,
    #[serde(default = "def_true")]
    pub natural_regen: bool,
    #[serde(default)]
    pub keep_inventory: bool,
    #[serde(default = "def_difficulty")]
    pub difficulty: i32,

    #[serde(default = "def_reach")]
    pub reach: f32,
    #[serde(default = "def_true")]
    pub can_break: bool,
    #[serde(default = "def_true")]
    pub can_place: bool,
    #[serde(default)]
    pub instant_break: bool,

    #[serde(default = "def_day_length")]
    pub day_length_seconds: f32,
    #[serde(default = "def_true")]
    pub daylight_cycle: bool,
}

impl Default for GameRules {
    fn default() -> Self {
        Self::survival()
    }
}

/// Ordered UI groups for [`GameRules::fields`].
pub const RULE_GROUPS: &[&str] = &["Movement", "Survival", "Interaction", "World"];

const RULE_FIELDS: &[RuleField] = &[
    RuleField {
        key: "gravity",
        label: "Gravity",
        group: "Movement",
        kind: RuleFieldKind::Float {
            min: 0.0,
            max: 80.0,
            step: 0.5,
        },
        tooltip: "Downward gravitational acceleration in blocks/s^2 (default 28.0).",
    },
    RuleField {
        key: "walk_speed",
        label: "Walk Speed",
        group: "Movement",
        kind: RuleFieldKind::Float {
            min: 0.5,
            max: 25.0,
            step: 0.1,
        },
        tooltip: "Horizontal walking speed in blocks/s (vanilla ~4.317).",
    },
    RuleField {
        key: "sprint_speed",
        label: "Sprint Speed",
        group: "Movement",
        kind: RuleFieldKind::Float {
            min: 0.5,
            max: 35.0,
            step: 0.1,
        },
        tooltip: "Horizontal sprinting speed in blocks/s (vanilla ~5.612).",
    },
    RuleField {
        key: "sneak_speed",
        label: "Sneak Speed",
        group: "Movement",
        kind: RuleFieldKind::Float {
            min: 0.2,
            max: 10.0,
            step: 0.1,
        },
        tooltip: "Horizontal sneaking speed in blocks/s (vanilla ~1.3).",
    },
    RuleField {
        key: "jump_height",
        label: "Jump Height",
        group: "Movement",
        kind: RuleFieldKind::Float {
            min: 0.0,
            max: 12.0,
            step: 0.05,
        },
        tooltip: "Peak vertical jump height in blocks (vanilla ~1.25 clears 1 full block).",
    },
    RuleField {
        key: "fly_allowed",
        label: "Allow Flight",
        group: "Movement",
        kind: RuleFieldKind::Bool,
        tooltip: "Allow toggling creative-style free flight.",
    },
    RuleField {
        key: "fly_speed",
        label: "Fly Speed",
        group: "Movement",
        kind: RuleFieldKind::Float {
            min: 1.0,
            max: 40.0,
            step: 0.5,
        },
        tooltip: "Free-flight movement speed in blocks/s.",
    },
    RuleField {
        key: "fall_damage",
        label: "Fall Damage",
        group: "Survival",
        kind: RuleFieldKind::Bool,
        tooltip: "Deal damage when landing from a fall exceeding the threshold.",
    },
    RuleField {
        key: "fall_damage_threshold",
        label: "Fall Threshold",
        group: "Survival",
        kind: RuleFieldKind::Float {
            min: 0.5,
            max: 32.0,
            step: 0.5,
        },
        tooltip: "Safe fall height in blocks before fall damage begins (vanilla 3.0).",
    },
    RuleField {
        key: "max_health",
        label: "Max Health",
        group: "Survival",
        kind: RuleFieldKind::Float {
            min: 2.0,
            max: 100.0,
            step: 2.0,
        },
        tooltip: "Maximum player health points (20.0 = 10 full hearts).",
    },
    RuleField {
        key: "max_hunger",
        label: "Max Hunger",
        group: "Survival",
        kind: RuleFieldKind::Float {
            min: 2.0,
            max: 40.0,
            step: 2.0,
        },
        tooltip: "Maximum hunger points (20.0 = 10 full drumsticks).",
    },
    RuleField {
        key: "hunger_drain_per_minute",
        label: "Hunger Drain / min",
        group: "Survival",
        kind: RuleFieldKind::Float {
            min: 0.0,
            max: 20.0,
            step: 0.25,
        },
        tooltip: "Passive hunger/saturation drain per minute (0 disables hunger drain).",
    },
    RuleField {
        key: "natural_regen",
        label: "Natural Regeneration",
        group: "Survival",
        kind: RuleFieldKind::Bool,
        tooltip: "Gradually regenerate health when hunger is nearly full.",
    },
    RuleField {
        key: "keep_inventory",
        label: "Keep Inventory",
        group: "Survival",
        kind: RuleFieldKind::Bool,
        tooltip: "Preserve inventory items on death.",
    },
    RuleField {
        key: "difficulty",
        label: "Difficulty (0-3)",
        group: "Survival",
        kind: RuleFieldKind::Int { min: 0, max: 3 },
        tooltip: "0 = Peaceful, 1 = Easy, 2 = Normal, 3 = Hard.",
    },
    RuleField {
        key: "reach",
        label: "Block Reach",
        group: "Interaction",
        kind: RuleFieldKind::Float {
            min: 1.0,
            max: 16.0,
            step: 0.5,
        },
        tooltip: "Maximum block targeting/interaction distance in blocks (vanilla 4.5).",
    },
    RuleField {
        key: "can_break",
        label: "Can Break Blocks",
        group: "Interaction",
        kind: RuleFieldKind::Bool,
        tooltip: "Allow the player to mine/break blocks.",
    },
    RuleField {
        key: "can_place",
        label: "Can Place Blocks",
        group: "Interaction",
        kind: RuleFieldKind::Bool,
        tooltip: "Allow the player to place blocks from the hotbar.",
    },
    RuleField {
        key: "instant_break",
        label: "Instant Break",
        group: "Interaction",
        kind: RuleFieldKind::Bool,
        tooltip: "Break targeted blocks immediately on click (Creative style).",
    },
    RuleField {
        key: "day_length_seconds",
        label: "Day Length (s)",
        group: "World",
        kind: RuleFieldKind::Float {
            min: 30.0,
            max: 7200.0,
            step: 30.0,
        },
        tooltip: "Real-time seconds for one full 24-hour Minecraft day (vanilla 1200s).",
    },
    RuleField {
        key: "daylight_cycle",
        label: "Daylight Cycle",
        group: "World",
        kind: RuleFieldKind::Bool,
        tooltip: "Automatically advance time of day during play mode.",
    },
];

impl GameRules {
    /// Vanilla-like Survival preset (also [`Default`]).
    pub fn survival() -> Self {
        Self {
            gravity: def_gravity(),
            walk_speed: def_walk_speed(),
            sprint_speed: def_sprint_speed(),
            sneak_speed: def_sneak_speed(),
            jump_height: def_jump_height(),
            fly_allowed: false,
            fly_speed: def_fly_speed(),
            fall_damage: true,
            fall_damage_threshold: def_fall_threshold(),
            max_health: def_max_health(),
            max_hunger: def_max_hunger(),
            hunger_drain_per_minute: def_hunger_drain(),
            natural_regen: true,
            keep_inventory: false,
            difficulty: def_difficulty(),
            reach: def_reach(),
            can_break: true,
            can_place: true,
            instant_break: false,
            day_length_seconds: def_day_length(),
            daylight_cycle: true,
        }
    }

    /// Creative building preset: flight, instant break, no fall damage or hunger drain.
    pub fn creative() -> Self {
        Self {
            fly_allowed: true,
            fall_damage: false,
            hunger_drain_per_minute: 0.0,
            keep_inventory: true,
            reach: 5.5,
            can_break: true,
            can_place: true,
            instant_break: true,
            ..Self::survival()
        }
    }

    /// Adventure/narrative preset: block breaking and placing disabled, keep inventory on.
    pub fn adventure() -> Self {
        Self {
            fly_allowed: false,
            fall_damage: true,
            keep_inventory: true,
            can_break: false,
            can_place: false,
            instant_break: false,
            ..Self::survival()
        }
    }

    pub fn preset(mode: GameModePreset) -> Self {
        match mode {
            GameModePreset::Survival => Self::survival(),
            GameModePreset::Creative => Self::creative(),
            GameModePreset::Adventure => Self::adventure(),
        }
    }

    /// Static schema describing every rule field for UI auto-generation and AI tooling.
    pub fn fields() -> &'static [RuleField] {
        RULE_FIELDS
    }

    /// Ordered section group labels.
    pub fn groups() -> &'static [&'static str] {
        RULE_GROUPS
    }

    /// Reads a rule value dynamically by schema key.
    pub fn get(&self, key: &str) -> Option<RuleValue> {
        match key {
            "gravity" => Some(RuleValue::Float(self.gravity)),
            "walk_speed" => Some(RuleValue::Float(self.walk_speed)),
            "sprint_speed" => Some(RuleValue::Float(self.sprint_speed)),
            "sneak_speed" => Some(RuleValue::Float(self.sneak_speed)),
            "jump_height" => Some(RuleValue::Float(self.jump_height)),
            "fly_allowed" => Some(RuleValue::Bool(self.fly_allowed)),
            "fly_speed" => Some(RuleValue::Float(self.fly_speed)),
            "fall_damage" => Some(RuleValue::Bool(self.fall_damage)),
            "fall_damage_threshold" => Some(RuleValue::Float(self.fall_damage_threshold)),
            "max_health" => Some(RuleValue::Float(self.max_health)),
            "max_hunger" => Some(RuleValue::Float(self.max_hunger)),
            "hunger_drain_per_minute" => Some(RuleValue::Float(self.hunger_drain_per_minute)),
            "natural_regen" => Some(RuleValue::Bool(self.natural_regen)),
            "keep_inventory" => Some(RuleValue::Bool(self.keep_inventory)),
            "difficulty" => Some(RuleValue::Int(self.difficulty)),
            "reach" => Some(RuleValue::Float(self.reach)),
            "can_break" => Some(RuleValue::Bool(self.can_break)),
            "can_place" => Some(RuleValue::Bool(self.can_place)),
            "instant_break" => Some(RuleValue::Bool(self.instant_break)),
            "day_length_seconds" => Some(RuleValue::Float(self.day_length_seconds)),
            "daylight_cycle" => Some(RuleValue::Bool(self.daylight_cycle)),
            _ => None,
        }
    }

    /// Writes a rule value dynamically by schema key, clamping numeric fields to schema bounds.
    pub fn set(&mut self, key: &str, value: RuleValue) -> Result<(), String> {
        let field = RULE_FIELDS
            .iter()
            .find(|f| f.key == key)
            .ok_or_else(|| format!("Unknown game rule key: '{key}'"))?;

        match (field.kind, value) {
            (RuleFieldKind::Float { min, max, .. }, RuleValue::Float(v)) => {
                let clamped = v.clamp(min, max);
                match key {
                    "gravity" => self.gravity = clamped,
                    "walk_speed" => self.walk_speed = clamped,
                    "sprint_speed" => self.sprint_speed = clamped,
                    "sneak_speed" => self.sneak_speed = clamped,
                    "jump_height" => self.jump_height = clamped,
                    "fly_speed" => self.fly_speed = clamped,
                    "fall_damage_threshold" => self.fall_damage_threshold = clamped,
                    "max_health" => self.max_health = clamped,
                    "max_hunger" => self.max_hunger = clamped,
                    "hunger_drain_per_minute" => self.hunger_drain_per_minute = clamped,
                    "reach" => self.reach = clamped,
                    "day_length_seconds" => self.day_length_seconds = clamped,
                    _ => return Err(format!("Unhandled float rule '{key}'")),
                }
                Ok(())
            }
            (RuleFieldKind::Bool, RuleValue::Bool(b)) => {
                match key {
                    "fly_allowed" => self.fly_allowed = b,
                    "fall_damage" => self.fall_damage = b,
                    "natural_regen" => self.natural_regen = b,
                    "keep_inventory" => self.keep_inventory = b,
                    "can_break" => self.can_break = b,
                    "can_place" => self.can_place = b,
                    "instant_break" => self.instant_break = b,
                    "daylight_cycle" => self.daylight_cycle = b,
                    _ => return Err(format!("Unhandled bool rule '{key}'")),
                }
                Ok(())
            }
            (RuleFieldKind::Int { min, max }, RuleValue::Int(i)) => {
                let clamped = i.clamp(min, max);
                match key {
                    "difficulty" => self.difficulty = clamped,
                    _ => return Err(format!("Unhandled int rule '{key}'")),
                }
                Ok(())
            }
            _ => Err(format!(
                "Type mismatch setting rule '{key}': expected {:?}, got {:?}",
                field.kind, value
            )),
        }
    }

    /// Translates these Studio [`GameRules`] directly into authentic Minecraft 26.3 / Horizon
    /// `/gamemode`, `/difficulty`, `/gamerule`, and `/attribute` commands.
    pub fn to_horizon_commands(&self) -> Vec<String> {
        let gamemode = if self.fly_allowed && self.instant_break {
            "creative"
        } else if !self.can_break && !self.can_place {
            "adventure"
        } else {
            "survival"
        };

        let difficulty = match self.difficulty.clamp(0, 3) {
            0 => "peaceful",
            1 => "easy",
            2 => "normal",
            _ => "hard",
        };

        // Map Studio physical units onto authentic Minecraft 26.3 player base attributes.
        let vanilla_movement_speed = (0.1 * (self.walk_speed / def_walk_speed())).clamp(0.01, 1.0);
        let vanilla_gravity = (0.08 * (self.gravity / def_gravity())).clamp(0.0, 1.0);
        let vanilla_jump_strength =
            (0.42 * (self.jump_height / def_jump_height()).max(0.0).sqrt()).clamp(0.0, 2.0);

        vec![
            format!("/gamemode {gamemode} @p"),
            format!("/difficulty {difficulty}"),
            format!("/gamerule keep_inventory {}", self.keep_inventory),
            format!("/gamerule fall_damage {}", self.fall_damage),
            format!(
                "/gamerule natural_health_regeneration {}",
                self.natural_regen
            ),
            format!("/gamerule advance_time {}", self.daylight_cycle),
            format!(
                "/attribute @p minecraft:max_health base set {:.2}",
                self.max_health
            ),
            format!(
                "/attribute @p minecraft:movement_speed base set {:.4}",
                vanilla_movement_speed
            ),
            format!(
                "/attribute @p minecraft:gravity base set {:.4}",
                vanilla_gravity
            ),
            format!(
                "/attribute @p minecraft:jump_strength base set {:.4}",
                vanilla_jump_strength
            ),
            format!(
                "/attribute @p minecraft:safe_fall_distance base set {:.2}",
                self.fall_damage_threshold
            ),
            format!(
                "/attribute @p minecraft:block_interaction_range base set {:.2}",
                self.reach
            ),
        ]
    }

    pub fn to_value(&self) -> serde_json::Value {
        serde_json::to_value(self).unwrap_or(serde_json::Value::Null)
    }

    pub fn from_value(value: &serde_json::Value) -> Result<Self, serde_json::Error> {
        serde_json::from_value(value.clone())
    }
}
