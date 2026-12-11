//! Declarative gameplay event bus and JSON-editable [`BehaviorRegistry`] bridged to
//! real Horizon Minecraft 26.3 hooks (`break_block`, `entity_place`, `use_item`,
//! `entity_interact`, `living_damage_pre`, `server_tick`).
//!
//! All enums use `#[serde(tag = "type")]` so behaviors stored in `Sequence.extensions["behaviors"]`
//! are human-readable and easy for both authors and AI tools to generate or diff.

use crate::rules::{GameRules, RuleValue};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Key used inside `Sequence.extensions` when persisting [`BehaviorRegistry`].
pub const EXTENSION_KEY: &str = "behaviors";

/// Gameplay event dispatched through [`BehaviorRegistry::dispatch`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum GameEvent {
    BlockPlaced { pos: [i32; 3], state: String },
    BlockBroken { pos: [i32; 3], state: String },
    ItemUsed { item: String },
    NpcInteract { npc: String },
    EnterZone { zone: String },
    Tick { dt: f32 },
    Damage { amount: f32, cause: String },
    FallDamage { distance: f32, damage: f32 },
    EntityDied { entity: String, killer: String },
    ItemPickedUp { item: String, count: u32 },
    Custom {
        name: String,
        #[serde(default)]
        payload: BTreeMap<String, String>,
    },
}

/// Discriminant matching [`GameEvent`] variants for declarative trigger filtering.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum GameEventKind {
    BlockPlaced,
    BlockBroken,
    ItemUsed,
    NpcInteract,
    EnterZone,
    Tick,
    Damage,
    FallDamage,
    EntityDied,
    ItemPickedUp,
    Custom,
}

impl GameEventKind {
    pub const ALL: [Self; 11] = [
        Self::BlockPlaced,
        Self::BlockBroken,
        Self::ItemUsed,
        Self::NpcInteract,
        Self::EnterZone,
        Self::Tick,
        Self::Damage,
        Self::FallDamage,
        Self::EntityDied,
        Self::ItemPickedUp,
        Self::Custom,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::BlockPlaced => "BlockPlaced",
            Self::BlockBroken => "BlockBroken",
            Self::ItemUsed => "ItemUsed",
            Self::NpcInteract => "NpcInteract",
            Self::EnterZone => "EnterZone",
            Self::Tick => "Tick",
            Self::Damage => "Damage",
            Self::FallDamage => "FallDamage",
            Self::EntityDied => "EntityDied",
            Self::ItemPickedUp => "ItemPickedUp",
            Self::Custom => "Custom",
        }
    }
}

impl GameEvent {
    pub fn kind(&self) -> GameEventKind {
        match self {
            Self::BlockPlaced { .. } => GameEventKind::BlockPlaced,
            Self::BlockBroken { .. } => GameEventKind::BlockBroken,
            Self::ItemUsed { .. } => GameEventKind::ItemUsed,
            Self::NpcInteract { .. } => GameEventKind::NpcInteract,
            Self::EnterZone { .. } => GameEventKind::EnterZone,
            Self::Tick { .. } => GameEventKind::Tick,
            Self::Damage { .. } => GameEventKind::Damage,
            Self::FallDamage { .. } => GameEventKind::FallDamage,
            Self::EntityDied { .. } => GameEventKind::EntityDied,
            Self::ItemPickedUp { .. } => GameEventKind::ItemPickedUp,
            Self::Custom { .. } => GameEventKind::Custom,
        }
    }
}

/// Declarative predicate evaluated against a [`GameEvent`] and [`BehaviorContext`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum Condition {
    BlockStateContains { pattern: String },
    ItemEquals { item: String },
    NpcEquals { npc: String },
    ZoneEquals { zone: String },
    DamageCauseEquals { cause: String },
    MinDamage { amount: f32 },
    HealthBelow { value: f32 },
    HealthAbove { value: f32 },
    FlagEquals { key: String, value: String },
    RuleEnabled { key: String },
    StatBelow { stat: String, value: f64 },
    StatAbove { stat: String, value: f64 },
    QuestState { quest: String, state: String },
    HasCustomItem { item: String, count: u32 },
}

impl Condition {
    pub fn matches(&self, event: &GameEvent, ctx: &BehaviorContext<'_>) -> bool {
        match self {
            Self::BlockStateContains { pattern } => match event {
                GameEvent::BlockPlaced { state, .. } | GameEvent::BlockBroken { state, .. } => {
                    state.contains(pattern.as_str())
                }
                _ => false,
            },
            Self::ItemEquals { item } => match event {
                GameEvent::ItemUsed { item: used }
                | GameEvent::ItemPickedUp { item: used, .. } => used == item,
                _ => false,
            },
            Self::NpcEquals { npc } => match event {
                GameEvent::NpcInteract { npc: target } => target == npc,
                _ => false,
            },
            Self::ZoneEquals { zone } => match event {
                GameEvent::EnterZone { zone: entered } => entered == zone,
                _ => false,
            },
            Self::DamageCauseEquals { cause } => match event {
                GameEvent::Damage { cause: c, .. } => c == cause,
                _ => false,
            },
            Self::MinDamage { amount } => match event {
                GameEvent::Damage { amount: a, .. } => *a >= *amount,
                GameEvent::FallDamage { damage, .. } => *damage >= *amount,
                _ => false,
            },
            Self::HealthBelow { value } => ctx.player_health.is_some_and(|hp| hp < *value),
            Self::HealthAbove { value } => ctx.player_health.is_some_and(|hp| hp > *value),
            Self::FlagEquals { key, value } => {
                ctx.flags.get(key).map(String::as_str) == Some(value.as_str())
            }
            Self::RuleEnabled { key } => {
                ctx.rules.and_then(|r| r.get(key)) == Some(RuleValue::Bool(true))
            }
            Self::StatBelow { stat, value } => ctx.stats.get(stat).is_some_and(|v| *v < *value),
            Self::StatAbove { stat, value } => ctx.stats.get(stat).is_some_and(|v| *v > *value),
            Self::QuestState { quest, state } => {
                ctx.quest_states.get(quest).map(String::as_str) == Some(state.as_str())
            }
            Self::HasCustomItem { item, count } => {
                ctx.items.get(item).copied().unwrap_or(0) >= *count
            }
        }
    }
}

/// Side effect emitted when a [`BehaviorDef`] matches, executed against Horizon's live engine.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum BehaviorAction {
    ShowMessage { text: String, seconds: f32 },
    GiveItem { item: String, count: u32 },
    RemoveItem { item: String, count: u32 },
    DamagePlayer { amount: f32, cause: String },
    HealPlayer { amount: f32 },
    SetFlag { key: String, value: String },
    PlaceBlock { pos: [i32; 3], state: String },
    SetTimeOfDay { time: f32 },
    PlaySound {
        sound: String,
        #[serde(default = "default_behavior_sound_volume")]
        volume: f32,
        #[serde(default = "default_behavior_sound_pitch")]
        pitch: f32,
    },
    RunRhaiHook { hook: String },
    RunMcCommand { command: String },
    SummonMob { kind: String, offset: [f32; 3] },
    SetGamerule { rule: String, value: String },
    ModifyStat { target: String, stat: String, delta: f64 },
    StartQuest { quest: String },
    GiveCustomItem { item: String, count: u32 },
    EmitEvent { name: String },
    SpawnPrefab { prefab: String, offset: [f32; 3] },
}

fn default_true() -> bool {
    true
}

fn default_behavior_sound_volume() -> f32 {
    1.0
}

fn default_behavior_sound_pitch() -> f32 {
    1.0
}

/// One declarative gameplay behavior rule.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BehaviorDef {
    pub id: String,
    #[serde(default)]
    pub description: String,
    pub trigger: GameEventKind,
    #[serde(default)]
    pub conditions: Vec<Condition>,
    #[serde(default)]
    pub actions: Vec<BehaviorAction>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rhai_hook: Option<String>,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

/// Live Horizon world/player snapshot inspected when evaluating [`Condition`] predicates.
#[derive(Clone, Debug, Default)]
pub struct BehaviorContext<'a> {
    pub rules: Option<&'a GameRules>,
    pub player_health: Option<f32>,
    pub flags: BTreeMap<String, String>,
    pub stats: BTreeMap<String, f64>,
    pub quest_states: BTreeMap<String, String>,
    pub items: BTreeMap<String, u32>,
}

/// Collection of declarative [`BehaviorDef`] rules persisted with the project.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct BehaviorRegistry {
    #[serde(default)]
    pub behaviors: Vec<BehaviorDef>,
}

impl BehaviorRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Built-in starter behaviors illustrating Horizon-native events, commands, mob summoning, and gamerules.
    pub fn default_behaviors() -> Self {
        Self {
            behaviors: vec![
                BehaviorDef {
                    id: "torch_gives_light_message".to_string(),
                    description: "Displays an atmospheric message when placing a torch or lantern."
                        .to_string(),
                    trigger: GameEventKind::BlockPlaced,
                    conditions: vec![Condition::BlockStateContains {
                        pattern: "torch".to_string(),
                    }],
                    actions: vec![BehaviorAction::ShowMessage {
                        text: "The torch casts a warm glow across the stone.".to_string(),
                        seconds: 3.0,
                    }],
                    rhai_hook: None,
                    enabled: true,
                },
                BehaviorDef {
                    id: "arena_zone_ambush".to_string(),
                    description: "Summons a skeleton guard and locks time to night on entering the arena zone."
                        .to_string(),
                    trigger: GameEventKind::EnterZone,
                    conditions: vec![Condition::ZoneEquals {
                        zone: "arena".to_string(),
                    }],
                    actions: vec![
                        BehaviorAction::SetGamerule {
                            rule: "advance_time".to_string(),
                            value: "false".to_string(),
                        },
                        BehaviorAction::RunMcCommand {
                            command: "/time set midnight".to_string(),
                        },
                        BehaviorAction::SummonMob {
                            kind: "minecraft:skeleton".to_string(),
                            offset: [0.0, 0.0, 6.0],
                        },
                        BehaviorAction::ShowMessage {
                            text: "Ambush! Defend the courtyard!".to_string(),
                            seconds: 3.0,
                        },
                    ],
                    rhai_hook: None,
                    enabled: true,
                },
                BehaviorDef {
                    id: "diamond_pickup_reward".to_string(),
                    description: "Awards a bonus diamond and celebration message when mining diamond ore."
                        .to_string(),
                    trigger: GameEventKind::BlockBroken,
                    conditions: vec![Condition::BlockStateContains {
                        pattern: "diamond_ore".to_string(),
                    }],
                    actions: vec![
                        BehaviorAction::GiveItem {
                            item: "minecraft:diamond".to_string(),
                            count: 1,
                        },
                        BehaviorAction::ShowMessage {
                            text: "Found a Diamond!".to_string(),
                            seconds: 3.0,
                        },
                    ],
                    rhai_hook: None,
                    enabled: true,
                },
                BehaviorDef {
                    id: "fall_damage_feedback".to_string(),
                    description: "Notifies the player after taking significant fall damage."
                        .to_string(),
                    trigger: GameEventKind::FallDamage,
                    conditions: vec![Condition::MinDamage { amount: 1.0 }],
                    actions: vec![BehaviorAction::ShowMessage {
                        text: "Ouch! That was a hard landing.".to_string(),
                        seconds: 2.0,
                    }],
                    rhai_hook: None,
                    enabled: true,
                },
            ],
        }
    }

    /// Evaluates all enabled behaviors matching `event` and returns every emitted [`BehaviorAction`].
    pub fn dispatch(&self, event: &GameEvent, ctx: &BehaviorContext<'_>) -> Vec<BehaviorAction> {
        let kind = event.kind();
        let mut out = Vec::new();
        for def in &self.behaviors {
            if !def.enabled || def.trigger != kind {
                continue;
            }
            if def.conditions.iter().all(|c| c.matches(event, ctx)) {
                out.extend(def.actions.iter().cloned());
                if let Some(hook) = &def.rhai_hook
                    && !hook.trim().is_empty()
                {
                    out.push(BehaviorAction::RunRhaiHook { hook: hook.clone() });
                }
            }
        }
        out
    }

    pub fn add(&mut self, def: BehaviorDef) {
        self.behaviors.push(def);
    }

    pub fn remove(&mut self, id: &str) -> bool {
        let before = self.behaviors.len();
        self.behaviors.retain(|b| b.id != id);
        self.behaviors.len() != before
    }

    pub fn to_value(&self) -> serde_json::Value {
        serde_json::to_value(self).unwrap_or(serde_json::Value::Null)
    }

    pub fn from_value(value: &serde_json::Value) -> Result<Self, serde_json::Error> {
        serde_json::from_value(value.clone())
    }
}
