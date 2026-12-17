//! Visual node-graph data model, typed port schema, validation, JSON persistence, and demo graph.
//!
//! All node metadata (title, category, color, icon, input/output ports) flows from
//! [`NodeKind::schema`], keeping the UI editor, runtime, validation, and AI tooling in lockstep.

use egui::Color32;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// Key used inside `Sequence.extensions` when persisting a [`NodeGraph`].
pub const EXTENSION_KEY: &str = "logic_graph";

/// Unique identifier for a node inside a [`NodeGraph`].
pub type NodeId = u64;

/// Data/execution type of a node port.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PortKind {
    Exec,
    Bool,
    Number,
    Text,
    Entity,
}

impl PortKind {
    /// Returns whether an output port of type `self` may connect to an input port of type `target`.
    ///
    /// Rules:
    /// - `Exec` only connects to `Exec`.
    /// - Identical types always connect.
    /// - Scalar/entity values (`Bool`, `Number`, `Entity`) may implicitly coerce to `Text`
    ///   so dialogue and subtitle nodes can display live values without boilerplate cast nodes.
    pub fn can_connect_to(self, target: Self) -> bool {
        match (self, target) {
            (Self::Exec, Self::Exec) => true,
            (a, b) if a == b => true,
            (Self::Bool | Self::Number | Self::Entity, Self::Text) => true,
            _ => false,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Exec => "Exec",
            Self::Bool => "Bool",
            Self::Number => "Number",
            Self::Text => "Text",
            Self::Entity => "Entity",
        }
    }

    /// RGB color associated with this port type in the node editor.
    pub fn color(self) -> [u8; 3] {
        match self {
            Self::Exec => [242, 245, 250],
            Self::Bool => [235, 87, 87],
            Self::Number => [76, 209, 134],
            Self::Text => [86, 174, 248],
            Self::Entity => [245, 184, 65],
        }
    }

    pub fn color32(self) -> Color32 {
        let [r, g, b] = self.color();
        Color32::from_rgb(r, g, b)
    }
}

/// Typed runtime variable / literal value stored in [`NodeGraph::variables`] and node fields.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "value")]
pub enum Value {
    Bool(bool),
    Number(f64),
    Text(String),
    Entity(String),
}

impl Default for Value {
    fn default() -> Self {
        Self::Text(String::new())
    }
}

impl Value {
    pub fn port_kind(&self) -> PortKind {
        match self {
            Self::Bool(_) => PortKind::Bool,
            Self::Number(_) => PortKind::Number,
            Self::Text(_) => PortKind::Text,
            Self::Entity(_) => PortKind::Entity,
        }
    }

    pub fn default_for(kind: PortKind) -> Self {
        match kind {
            PortKind::Bool => Self::Bool(false),
            PortKind::Number => Self::Number(0.0),
            PortKind::Entity => Self::Entity(String::new()),
            PortKind::Text | PortKind::Exec => Self::Text(String::new()),
        }
    }

    pub fn as_bool(&self) -> bool {
        match self {
            Self::Bool(b) => *b,
            Self::Number(n) => *n != 0.0,
            Self::Text(s) | Self::Entity(s) => {
                !s.is_empty() && !s.eq_ignore_ascii_case("false") && s != "0"
            }
        }
    }

    pub fn as_number(&self) -> f64 {
        match self {
            Self::Bool(b) => {
                if *b {
                    1.0
                } else {
                    0.0
                }
            }
            Self::Number(n) => *n,
            Self::Text(s) | Self::Entity(s) => s.trim().parse::<f64>().unwrap_or(0.0),
        }
    }

    pub fn as_text(&self) -> String {
        match self {
            Self::Bool(b) => b.to_string(),
            Self::Number(n) => {
                if (n.fract()).abs() < 1e-9 {
                    format!("{}", *n as i64)
                } else {
                    format!("{n:.3}")
                        .trim_end_matches('0')
                        .trim_end_matches('.')
                        .to_string()
                }
            }
            Self::Text(s) | Self::Entity(s) => s.clone(),
        }
    }

    pub fn as_entity(&self) -> String {
        self.as_text()
    }
}

/// Comparison operator used by [`NodeKind::CompareVar`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum CompareOp {
    #[default]
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

impl CompareOp {
    pub const ALL: [Self; 6] = [Self::Eq, Self::Ne, Self::Lt, Self::Le, Self::Gt, Self::Ge];

    pub fn symbol(self) -> &'static str {
        match self {
            Self::Eq => "==",
            Self::Ne => "!=",
            Self::Lt => "<",
            Self::Le => "<=",
            Self::Gt => ">",
            Self::Ge => ">=",
        }
    }

    pub fn eval(self, lhs: &Value, rhs: &Value) -> bool {
        match (lhs, rhs) {
            (Value::Number(a), Value::Number(b)) => match self {
                Self::Eq => (a - b).abs() < 1e-6,
                Self::Ne => (a - b).abs() >= 1e-6,
                Self::Lt => a < b,
                Self::Le => a <= b,
                Self::Gt => a > b,
                Self::Ge => a >= b,
            },
            (Value::Bool(a), Value::Bool(b)) => match self {
                Self::Eq => a == b,
                Self::Ne => a != b,
                Self::Lt => !a && *b,
                Self::Le => !a || *b,
                Self::Gt => *a && !b,
                Self::Ge => *a || !b,
            },
            (Value::Text(a) | Value::Entity(a), Value::Text(b) | Value::Entity(b)) => match self {
                Self::Eq => a == b,
                Self::Ne => a != b,
                Self::Lt => a < b,
                Self::Le => a <= b,
                Self::Gt => a > b,
                Self::Ge => a >= b,
            },
            // Mixed types: compare numerically for ordering ops, textually for equality.
            _ => match self {
                Self::Eq => lhs.as_text() == rhs.as_text(),
                Self::Ne => lhs.as_text() != rhs.as_text(),
                Self::Lt => lhs.as_number() < rhs.as_number(),
                Self::Le => lhs.as_number() <= rhs.as_number(),
                Self::Gt => lhs.as_number() > rhs.as_number(),
                Self::Ge => lhs.as_number() >= rhs.as_number(),
            },
        }
    }
}

/// Arithmetic operator used by [`NodeKind::MathOp`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum MathOperator {
    #[default]
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Min,
    Max,
}

impl MathOperator {
    pub const ALL: [Self; 7] = [
        Self::Add,
        Self::Sub,
        Self::Mul,
        Self::Div,
        Self::Mod,
        Self::Min,
        Self::Max,
    ];

    pub fn symbol(self) -> &'static str {
        match self {
            Self::Add => "+",
            Self::Sub => "-",
            Self::Mul => "*",
            Self::Div => "/",
            Self::Mod => "%",
            Self::Min => "min",
            Self::Max => "max",
        }
    }

    pub fn eval(self, a: f64, b: f64) -> f64 {
        match self {
            Self::Add => a + b,
            Self::Sub => a - b,
            Self::Mul => a * b,
            Self::Div => {
                if b.abs() < 1e-12 {
                    0.0
                } else {
                    a / b
                }
            }
            Self::Mod => {
                if b.abs() < 1e-12 {
                    0.0
                } else {
                    a % b
                }
            }
            Self::Min => a.min(b),
            Self::Max => a.max(b),
        }
    }
}

/// High-level node category used for palette grouping and header coloring.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum NodeCategory {
    Event,
    Dialogue,
    Flow,
    Data,
    Action,
}

impl NodeCategory {
    pub const ALL: [Self; 5] = [
        Self::Event,
        Self::Dialogue,
        Self::Flow,
        Self::Data,
        Self::Action,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Event => "Event",
            Self::Dialogue => "Dialogue",
            Self::Flow => "Flow",
            Self::Data => "Data",
            Self::Action => "Action",
        }
    }

    pub fn color(self) -> [u8; 3] {
        match self {
            Self::Event => [198, 66, 66],    // Crimson
            Self::Dialogue => [52, 134, 212], // Royal blue
            Self::Flow => [146, 86, 206],     // Violet
            Self::Data => [48, 158, 114],     // Emerald
            Self::Action => [206, 132, 46],   // Amber
        }
    }

    pub fn color32(self) -> Color32 {
        let [r, g, b] = self.color();
        Color32::from_rgb(r, g, b)
    }

    pub fn icon(self) -> &'static str {
        match self {
            Self::Event => "⚡",
            Self::Dialogue => ">>",
            Self::Flow => "🔀",
            Self::Data => "$",
            Self::Action => ">",
        }
    }
}

/// Single port descriptor in a [`NodeSchema`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PortSpec {
    pub name: String,
    pub kind: PortKind,
}

impl PortSpec {
    pub fn new(name: impl Into<String>, kind: PortKind) -> Self {
        Self {
            name: name.into(),
            kind,
        }
    }
}

/// Schema metadata for a [`NodeKind`] instance — the single source of truth for UI,
/// validation, and AI node generation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NodeSchema {
    pub title: &'static str,
    pub category: NodeCategory,
    pub color: [u8; 3],
    pub icon: &'static str,
    pub inputs: Vec<PortSpec>,
    pub outputs: Vec<PortSpec>,
}

impl NodeSchema {
    pub fn color32(&self) -> Color32 {
        let [r, g, b] = self.color;
        Color32::from_rgb(r, g, b)
    }
}

fn default_one_u32() -> u32 {
    1
}

fn default_speed() -> f32 {
    3.5
}

fn default_subtitle_seconds() -> f32 {
    3.0
}

fn default_wait_seconds() -> f32 {
    1.0
}

fn default_timer_seconds() -> f32 {
    5.0
}

fn default_time_of_day() -> f32 {
    0.25
}

fn default_fade_seconds() -> f32 {
    1.0
}

fn default_intensity() -> f32 {
    0.8
}

fn default_true() -> bool {
    true
}

fn default_title_seconds() -> f32 {
    4.0
}

fn default_bubble_seconds() -> f32 {
    3.5
}

fn default_volume() -> f32 {
    1.0
}

fn default_pitch() -> f32 {
    1.0
}

fn default_chance() -> f32 {
    0.5
}

/// Default cross-fade blend-in duration (seconds) for [`NodeKind::PlayAnimation`].
pub const DEFAULT_ANIM_BLEND_IN: f32 = 0.15;

/// Canonical animation combat/timing window kinds checked by [`NodeKind::IsInAnimWindow`].
pub const ANIM_WINDOW_KINDS: [&str; 5] = [
    "cancel",
    "hitbox",
    "invulnerable",
    "guard",
    "parry",
];

fn default_blend_in() -> f32 {
    DEFAULT_ANIM_BLEND_IN
}

fn default_window_kind() -> String {
    "cancel".to_string()
}

fn default_paste_skip_air() -> bool {
    true
}

/// Discriminated node behavior & inline parameters.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum NodeKind {
    // ── Events ───────────────────────────────────────────────────────────────
    OnStart,
    OnTriggerEnter {
        #[serde(default)]
        zone: String,
    },
    OnNpcInteract {
        #[serde(default)]
        npc: String,
    },
    OnBlockPlaced {
        #[serde(default)]
        block: String,
    },
    OnBlockBreak {
        #[serde(default)]
        block_filter: String,
    },
    OnBlockPlace {
        #[serde(default)]
        block_filter: String,
    },
    OnEntityInteract {
        #[serde(default)]
        entity_filter: String,
    },
    OnItemUsed {
        #[serde(default)]
        item: String,
    },
    OnTimer {
        #[serde(default = "default_timer_seconds")]
        seconds: f32,
        #[serde(default)]
        repeat: bool,
    },
    OnEntityDamaged {
        #[serde(default)]
        entity_filter: String,
    },
    OnEntityDied {
        #[serde(default)]
        entity_filter: String,
    },
    OnItemPickedUp {
        #[serde(default)]
        item: String,
    },
    OnKeyPressed {
        #[serde(default)]
        key: String,
    },
    OnVarChanged {
        #[serde(default)]
        name: String,
    },
    OnQuestUpdated {
        #[serde(default)]
        quest: String,
        #[serde(default)]
        stage: String,
    },
    OnCustomEvent {
        #[serde(default)]
        name: String,
    },
    OnSequencerMarker {
        #[serde(default)]
        marker: String,
    },
    OnTriggerExit {
        #[serde(default)]
        zone: String,
    },
    OnPlayerRespawned,
    OnAnimNotify {
        #[serde(default)]
        actor: String,
        #[serde(default)]
        event_name: String,
    },
    OnHitboxHit {
        #[serde(default)]
        actor: String,
    },

    // ── Dialogue ─────────────────────────────────────────────────────────────
    Dialogue {
        #[serde(default)]
        speaker: String,
        #[serde(default)]
        portrait_skin: String,
        #[serde(default)]
        text: String,
    },
    Choice {
        #[serde(default)]
        prompt: String,
        #[serde(default)]
        options: Vec<String>,
    },

    // ── Data & Flow ──────────────────────────────────────────────────────────
    GetVar {
        #[serde(default)]
        name: String,
    },
    SetVar {
        #[serde(default)]
        name: String,
        #[serde(default)]
        value: Value,
    },
    CompareVar {
        #[serde(default)]
        name: String,
        #[serde(default)]
        op: CompareOp,
        #[serde(default)]
        value: Value,
    },
    HasItem {
        #[serde(default)]
        item: String,
        #[serde(default = "default_one_u32")]
        count: u32,
    },
    Branch,
    IsInAnimWindow {
        #[serde(default)]
        actor: String,
        #[serde(default = "default_window_kind")]
        window_kind: String,
    },
    Wait {
        #[serde(default = "default_wait_seconds")]
        seconds: f32,
    },

    // ── Actions ──────────────────────────────────────────────────────────────
    PlayCutscene {
        #[serde(default)]
        sequence: String,
    },
    SwitchCamera {
        #[serde(default)]
        camera: String,
    },
    MoveNpc {
        #[serde(default)]
        npc: String,
        #[serde(default)]
        target: [f32; 3],
        #[serde(default = "default_speed")]
        speed: f32,
    },
    PlayAnimation {
        #[serde(default)]
        actor: String,
        #[serde(default)]
        clip: String,
        #[serde(default = "default_blend_in")]
        blend_in: f32,
        #[serde(default)]
        looping: bool,
    },
    TriggerAction {
        #[serde(default)]
        actor: String,
        #[serde(default)]
        action: String,
    },
    SetMoveset {
        #[serde(default)]
        actor: String,
        #[serde(default)]
        moveset: String,
    },
    SetTimeOfDay {
        #[serde(default = "default_time_of_day")]
        time: f32,
    },
    GiveItem {
        #[serde(default)]
        item: String,
        #[serde(default = "default_one_u32")]
        count: u32,
    },
    PlaceBlock {
        #[serde(default)]
        pos: [i32; 3],
        #[serde(default)]
        state: String,
    },
    RunRhaiScript {
        #[serde(default)]
        source: String,
    },
    ShowSubtitle {
        #[serde(default)]
        text: String,
        #[serde(default = "default_subtitle_seconds")]
        seconds: f32,
    },
    FadeScreen {
        #[serde(default)]
        to_black: f32,
        #[serde(default = "default_fade_seconds")]
        seconds: f32,
    },
    SetObjective {
        #[serde(default)]
        text: String,
    },
    SetPostFx {
        #[serde(default)]
        preset: String,
        #[serde(default = "default_intensity")]
        intensity: f32,
    },
    NpcFollow {
        #[serde(default)]
        npc: String,
        #[serde(default = "default_true")]
        follow_player: bool,
    },
    SetPlayerMode {
        #[serde(default)]
        mode: String,
    },
    ShowTitleCard {
        #[serde(default)]
        title: String,
        #[serde(default)]
        subtitle: String,
        #[serde(default = "default_title_seconds")]
        seconds: f32,
    },
    WorldSpeechBubble {
        #[serde(default)]
        speaker: String,
        #[serde(default)]
        text: String,
        #[serde(default = "default_bubble_seconds")]
        seconds: f32,
    },
    PlaySound {
        #[serde(default)]
        sound: String,
        #[serde(default = "default_volume")]
        volume: f32,
        #[serde(default = "default_pitch")]
        pitch: f32,
    },

    // ── Real Minecraft 26.3 Actions ──────────────────────────────────────────
    RunMcCommand {
        #[serde(default)]
        command: String,
    },
    SetBlock {
        #[serde(default)]
        pos: [i32; 3],
        #[serde(default)]
        block_state: String,
    },
    PasteSchematic {
        #[serde(default)]
        schematic: String,
        #[serde(default)]
        x: i32,
        #[serde(default)]
        y: i32,
        #[serde(default)]
        z: i32,
        #[serde(default)]
        rotation: u8,
        #[serde(default)]
        flip_x: bool,
        #[serde(default)]
        flip_z: bool,
        #[serde(default = "default_paste_skip_air")]
        skip_air: bool,
    },
    SummonEntity {
        #[serde(default)]
        kind: String,
        #[serde(default)]
        pos: [f32; 3],
        #[serde(default)]
        custom_name: String,
    },
    SetGamerule {
        #[serde(default)]
        rule: String,
        #[serde(default)]
        value: String,
    },
    SetVanillaHudVisible {
        #[serde(default)]
        layer: String,
        #[serde(default = "default_true")]
        visible: bool,
    },

    // ── V8 Reactive Bus, RPG, Scene, Save & Flow/Math Nodes ─────────────────
    EmitEvent {
        #[serde(default)]
        name: String,
    },
    ModifyStat {
        #[serde(default)]
        target: String,
        #[serde(default)]
        stat: String,
        #[serde(default)]
        delta: f64,
    },
    StartQuest {
        #[serde(default)]
        quest: String,
    },
    AdvanceObjective {
        #[serde(default)]
        quest: String,
        #[serde(default)]
        objective: String,
        #[serde(default = "default_one_u32")]
        amount: u32,
    },
    SpawnPrefab {
        #[serde(default)]
        prefab: String,
        #[serde(default)]
        pos: [f32; 3],
    },
    LoadScene {
        #[serde(default)]
        scene: String,
        #[serde(default)]
        spawn: String,
    },
    SaveGame {
        #[serde(default)]
        slot: u8,
    },
    LoadGame {
        #[serde(default)]
        slot: u8,
    },
    GiveCustomItem {
        #[serde(default)]
        item: String,
        #[serde(default = "default_one_u32")]
        count: u32,
    },
    RandomChance {
        #[serde(default = "default_chance")]
        p: f32,
    },
    MathOp {
        #[serde(default)]
        op: MathOperator,
        #[serde(default)]
        a: f64,
        #[serde(default)]
        b: f64,
    },
}

impl NodeKind {
    /// Returns true if this node is an entry-point Event node.
    pub fn is_event(&self) -> bool {
        matches!(
            self,
            Self::OnStart
                | Self::OnTriggerEnter { .. }
                | Self::OnTriggerExit { .. }
                | Self::OnNpcInteract { .. }
                | Self::OnBlockPlaced { .. }
                | Self::OnBlockBreak { .. }
                | Self::OnBlockPlace { .. }
                | Self::OnEntityInteract { .. }
                | Self::OnEntityDamaged { .. }
                | Self::OnEntityDied { .. }
                | Self::OnItemUsed { .. }
                | Self::OnItemPickedUp { .. }
                | Self::OnKeyPressed { .. }
                | Self::OnVarChanged { .. }
                | Self::OnQuestUpdated { .. }
                | Self::OnCustomEvent { .. }
                | Self::OnSequencerMarker { .. }
                | Self::OnPlayerRespawned
                | Self::OnAnimNotify { .. }
                | Self::OnHitboxHit { .. }
                | Self::OnTimer { .. }
        )
    }

    /// Single source of truth for title, category, color, icon, and input/output ports.
    pub fn schema(&self) -> NodeSchema {
        let make = |title: &'static str,
                    category: NodeCategory,
                    icon: &'static str,
                    inputs: Vec<PortSpec>,
                    outputs: Vec<PortSpec>| NodeSchema {
            title,
            category,
            color: category.color(),
            icon,
            inputs,
            outputs,
        };

        match self {
            Self::OnStart => make(
                "On Start",
                NodeCategory::Event,
                "⚡",
                vec![],
                vec![PortSpec::new("exec", PortKind::Exec)],
            ),
            Self::OnTriggerEnter { .. } => make(
                "On Trigger Enter",
                NodeCategory::Event,
                "⚡",
                vec![],
                vec![
                    PortSpec::new("exec", PortKind::Exec),
                    PortSpec::new("entity", PortKind::Entity),
                ],
            ),
            Self::OnNpcInteract { .. } => make(
                "On NPC Interact",
                NodeCategory::Event,
                "⚡",
                vec![],
                vec![
                    PortSpec::new("exec", PortKind::Exec),
                    PortSpec::new("npc", PortKind::Entity),
                ],
            ),
            Self::OnBlockPlaced { .. } => make(
                "On Block Placed",
                NodeCategory::Event,
                "⚡",
                vec![],
                vec![
                    PortSpec::new("exec", PortKind::Exec),
                    PortSpec::new("block", PortKind::Text),
                ],
            ),
            Self::OnBlockBreak { .. } => make(
                "On Block Break",
                NodeCategory::Event,
                "⚡",
                vec![],
                vec![
                    PortSpec::new("exec", PortKind::Exec),
                    PortSpec::new("block", PortKind::Text),
                ],
            ),
            Self::OnBlockPlace { .. } => make(
                "On Block Place",
                NodeCategory::Event,
                "⚡",
                vec![],
                vec![
                    PortSpec::new("exec", PortKind::Exec),
                    PortSpec::new("block", PortKind::Text),
                ],
            ),
            Self::OnEntityInteract { .. } => make(
                "On Entity Interact",
                NodeCategory::Event,
                "⚡",
                vec![],
                vec![
                    PortSpec::new("exec", PortKind::Exec),
                    PortSpec::new("entity", PortKind::Entity),
                    PortSpec::new("name", PortKind::Text),
                ],
            ),
            Self::OnItemUsed { .. } => make(
                "On Item Used",
                NodeCategory::Event,
                "⚡",
                vec![],
                vec![
                    PortSpec::new("exec", PortKind::Exec),
                    PortSpec::new("item", PortKind::Text),
                ],
            ),
            Self::OnTimer { .. } => make(
                "On Timer",
                NodeCategory::Event,
                "⏱",
                vec![],
                vec![PortSpec::new("exec", PortKind::Exec)],
            ),
            Self::OnEntityDamaged { .. } => make(
                "On Entity Damaged",
                NodeCategory::Event,
                "⚡",
                vec![],
                vec![
                    PortSpec::new("exec", PortKind::Exec),
                    PortSpec::new("entity", PortKind::Entity),
                    PortSpec::new("amount", PortKind::Number),
                    PortSpec::new("cause", PortKind::Text),
                ],
            ),
            Self::OnEntityDied { .. } => make(
                "On Entity Died",
                NodeCategory::Event,
                "⚡",
                vec![],
                vec![
                    PortSpec::new("exec", PortKind::Exec),
                    PortSpec::new("entity", PortKind::Entity),
                    PortSpec::new("killer", PortKind::Entity),
                ],
            ),
            Self::OnItemPickedUp { .. } => make(
                "On Item Picked Up",
                NodeCategory::Event,
                "⚡",
                vec![],
                vec![
                    PortSpec::new("exec", PortKind::Exec),
                    PortSpec::new("item", PortKind::Text),
                    PortSpec::new("count", PortKind::Number),
                ],
            ),
            Self::OnKeyPressed { .. } => make(
                "On Key Pressed",
                NodeCategory::Event,
                "⚡",
                vec![],
                vec![
                    PortSpec::new("exec", PortKind::Exec),
                    PortSpec::new("key", PortKind::Text),
                ],
            ),
            Self::OnVarChanged { .. } => make(
                "On Var Changed",
                NodeCategory::Event,
                "⚡",
                vec![],
                vec![
                    PortSpec::new("exec", PortKind::Exec),
                    PortSpec::new("name", PortKind::Text),
                ],
            ),
            Self::OnQuestUpdated { .. } => make(
                "On Quest Updated",
                NodeCategory::Event,
                "⚡",
                vec![],
                vec![
                    PortSpec::new("exec", PortKind::Exec),
                    PortSpec::new("quest", PortKind::Text),
                    PortSpec::new("stage", PortKind::Text),
                ],
            ),
            Self::OnCustomEvent { .. } => make(
                "On Custom Event",
                NodeCategory::Event,
                "⚡",
                vec![],
                vec![
                    PortSpec::new("exec", PortKind::Exec),
                    PortSpec::new("name", PortKind::Text),
                ],
            ),
            Self::OnSequencerMarker { .. } => make(
                "On Sequencer Marker",
                NodeCategory::Event,
                "⚡",
                vec![],
                vec![
                    PortSpec::new("exec", PortKind::Exec),
                    PortSpec::new("sequence", PortKind::Text),
                    PortSpec::new("marker", PortKind::Text),
                ],
            ),
            Self::OnTriggerExit { .. } => make(
                "On Trigger Exit",
                NodeCategory::Event,
                "⚡",
                vec![],
                vec![
                    PortSpec::new("exec", PortKind::Exec),
                    PortSpec::new("entity", PortKind::Entity),
                ],
            ),
            Self::OnPlayerRespawned => make(
                "On Player Respawned",
                NodeCategory::Event,
                "⚡",
                vec![],
                vec![PortSpec::new("exec", PortKind::Exec)],
            ),
            Self::OnAnimNotify { .. } => make(
                "On Anim Notify",
                NodeCategory::Event,
                "⚡",
                vec![],
                vec![
                    PortSpec::new("exec", PortKind::Exec),
                    PortSpec::new("actor", PortKind::Entity),
                    PortSpec::new("event", PortKind::Text),
                ],
            ),
            Self::OnHitboxHit { .. } => make(
                "On Hitbox Hit",
                NodeCategory::Event,
                "⚡",
                vec![],
                vec![
                    PortSpec::new("exec", PortKind::Exec),
                    PortSpec::new("target", PortKind::Entity),
                    PortSpec::new("damage", PortKind::Number),
                ],
            ),
            Self::Dialogue { .. } => make(
                "Dialogue",
                NodeCategory::Dialogue,
                ">>",
                vec![
                    PortSpec::new("in", PortKind::Exec),
                    PortSpec::new("text", PortKind::Text),
                ],
                vec![PortSpec::new("out", PortKind::Exec)],
            ),
            Self::Choice { options, .. } => {
                let outputs = options
                    .iter()
                    .enumerate()
                    .map(|(i, label)| {
                        let name = if label.trim().is_empty() {
                            format!("Option {}", i + 1)
                        } else {
                            label.clone()
                        };
                        PortSpec::new(name, PortKind::Exec)
                    })
                    .collect();
                make(
                    "Choice",
                    NodeCategory::Dialogue,
                    "?",
                    vec![PortSpec::new("in", PortKind::Exec)],
                    outputs,
                )
            }
            Self::GetVar { .. } => make(
                "Get Variable",
                NodeCategory::Data,
                "$",
                vec![],
                vec![
                    PortSpec::new("text", PortKind::Text),
                    PortSpec::new("number", PortKind::Number),
                    PortSpec::new("bool", PortKind::Bool),
                ],
            ),
            Self::SetVar { .. } => make(
                "Set Variable",
                NodeCategory::Data,
                "$=",
                vec![PortSpec::new("in", PortKind::Exec)],
                vec![PortSpec::new("out", PortKind::Exec)],
            ),
            Self::CompareVar { .. } => make(
                "Compare Variable",
                NodeCategory::Data,
                "==",
                vec![],
                vec![PortSpec::new("result", PortKind::Bool)],
            ),
            Self::HasItem { .. } => make(
                "Has Item",
                NodeCategory::Data,
                "[+]",
                vec![],
                vec![PortSpec::new("has", PortKind::Bool)],
            ),
            Self::Branch => make(
                "Branch",
                NodeCategory::Flow,
                "🔀",
                vec![
                    PortSpec::new("in", PortKind::Exec),
                    PortSpec::new("condition", PortKind::Bool),
                ],
                vec![
                    PortSpec::new("true", PortKind::Exec),
                    PortSpec::new("false", PortKind::Exec),
                ],
            ),
            Self::IsInAnimWindow { .. } => make(
                "Is In Anim Window",
                NodeCategory::Flow,
                "?",
                vec![
                    PortSpec::new("in", PortKind::Exec),
                    PortSpec::new("actor", PortKind::Entity),
                ],
                vec![
                    PortSpec::new("true", PortKind::Exec),
                    PortSpec::new("false", PortKind::Exec),
                ],
            ),
            Self::Wait { .. } => make(
                "Wait",
                NodeCategory::Flow,
                "⏱",
                vec![PortSpec::new("in", PortKind::Exec)],
                vec![PortSpec::new("out", PortKind::Exec)],
            ),
            Self::PlayCutscene { .. } => make(
                "Play Cutscene",
                NodeCategory::Action,
                ">",
                vec![PortSpec::new("in", PortKind::Exec)],
                vec![PortSpec::new("out", PortKind::Exec)],
            ),
            Self::SwitchCamera { .. } => make(
                "Switch Camera",
                NodeCategory::Action,
                "[C]",
                vec![PortSpec::new("in", PortKind::Exec)],
                vec![PortSpec::new("out", PortKind::Exec)],
            ),
            Self::MoveNpc { .. } => make(
                "Move NPC",
                NodeCategory::Action,
                "->",
                vec![
                    PortSpec::new("in", PortKind::Exec),
                    PortSpec::new("npc", PortKind::Entity),
                ],
                vec![PortSpec::new("out", PortKind::Exec)],
            ),
            Self::PlayAnimation { .. } => make(
                "Play Animation",
                NodeCategory::Action,
                "*",
                vec![
                    PortSpec::new("in", PortKind::Exec),
                    PortSpec::new("actor", PortKind::Entity),
                ],
                vec![PortSpec::new("out", PortKind::Exec)],
            ),
            Self::TriggerAction { .. } => make(
                "Trigger Action",
                NodeCategory::Action,
                "ACT",
                vec![
                    PortSpec::new("in", PortKind::Exec),
                    PortSpec::new("actor", PortKind::Entity),
                ],
                vec![PortSpec::new("out", PortKind::Exec)],
            ),
            Self::SetMoveset { .. } => make(
                "Set Moveset",
                NodeCategory::Action,
                "MS",
                vec![
                    PortSpec::new("in", PortKind::Exec),
                    PortSpec::new("actor", PortKind::Entity),
                ],
                vec![PortSpec::new("out", PortKind::Exec)],
            ),
            Self::SetTimeOfDay { .. } => make(
                "Set Time of Day",
                NodeCategory::Action,
                "☀",
                vec![
                    PortSpec::new("in", PortKind::Exec),
                    PortSpec::new("time", PortKind::Number),
                ],
                vec![PortSpec::new("out", PortKind::Exec)],
            ),
            Self::GiveItem { .. } => make(
                "Give Item",
                NodeCategory::Action,
                "+",
                vec![PortSpec::new("in", PortKind::Exec)],
                vec![PortSpec::new("out", PortKind::Exec)],
            ),
            Self::PlaceBlock { .. } => make(
                "Place Block",
                NodeCategory::Action,
                "#",
                vec![PortSpec::new("in", PortKind::Exec)],
                vec![PortSpec::new("out", PortKind::Exec)],
            ),
            Self::RunRhaiScript { .. } => make(
                "Run Rhai Script",
                NodeCategory::Action,
                "{}",
                vec![PortSpec::new("in", PortKind::Exec)],
                vec![PortSpec::new("out", PortKind::Exec)],
            ),
            Self::ShowSubtitle { .. } => make(
                "Show Subtitle",
                NodeCategory::Action,
                "\"\"",
                vec![
                    PortSpec::new("in", PortKind::Exec),
                    PortSpec::new("text", PortKind::Text),
                ],
                vec![PortSpec::new("out", PortKind::Exec)],
            ),
            Self::FadeScreen { .. } => make(
                "Fade Screen",
                NodeCategory::Action,
                "◐",
                vec![PortSpec::new("in", PortKind::Exec)],
                vec![PortSpec::new("out", PortKind::Exec)],
            ),
            Self::SetObjective { .. } => make(
                "Set Objective",
                NodeCategory::Action,
                "★",
                vec![
                    PortSpec::new("in", PortKind::Exec),
                    PortSpec::new("text", PortKind::Text),
                ],
                vec![PortSpec::new("out", PortKind::Exec)],
            ),
            Self::SetPostFx { .. } => make(
                "Set Post-FX",
                NodeCategory::Action,
                "FX",
                vec![PortSpec::new("in", PortKind::Exec)],
                vec![PortSpec::new("out", PortKind::Exec)],
            ),
            Self::NpcFollow { .. } => make(
                "NPC Follow",
                NodeCategory::Action,
                "~>",
                vec![
                    PortSpec::new("in", PortKind::Exec),
                    PortSpec::new("npc", PortKind::Entity),
                ],
                vec![PortSpec::new("out", PortKind::Exec)],
            ),
            Self::SetPlayerMode { .. } => make(
                "Set Player Mode",
                NodeCategory::Action,
                "[P]",
                vec![PortSpec::new("in", PortKind::Exec)],
                vec![PortSpec::new("out", PortKind::Exec)],
            ),
            Self::ShowTitleCard { .. } => make(
                "Show Title Card",
                NodeCategory::Action,
                "[T]",
                vec![PortSpec::new("in", PortKind::Exec)],
                vec![PortSpec::new("out", PortKind::Exec)],
            ),
            Self::WorldSpeechBubble { .. } => make(
                "World Speech Bubble",
                NodeCategory::Dialogue,
                "...",
                vec![
                    PortSpec::new("in", PortKind::Exec),
                    PortSpec::new("text", PortKind::Text),
                ],
                vec![PortSpec::new("out", PortKind::Exec)],
            ),
            Self::PlaySound { .. } => make(
                "Play Sound",
                NodeCategory::Action,
                "♪",
                vec![
                    PortSpec::new("in", PortKind::Exec),
                    PortSpec::new("sound", PortKind::Text),
                ],
                vec![PortSpec::new("out", PortKind::Exec)],
            ),
            Self::RunMcCommand { .. } => make(
                "Run MC Command",
                NodeCategory::Action,
                "/",
                vec![
                    PortSpec::new("in", PortKind::Exec),
                    PortSpec::new("command", PortKind::Text),
                ],
                vec![PortSpec::new("out", PortKind::Exec)],
            ),
            Self::SetBlock { .. } => make(
                "Set Block",
                NodeCategory::Action,
                "[]",
                vec![
                    PortSpec::new("in", PortKind::Exec),
                    PortSpec::new("block_state", PortKind::Text),
                ],
                vec![PortSpec::new("out", PortKind::Exec)],
            ),
            Self::PasteSchematic { .. } => make(
                "Paste Schematic",
                NodeCategory::Action,
                "[S]",
                vec![PortSpec::new("in", PortKind::Exec)],
                vec![PortSpec::new("out", PortKind::Exec)],
            ),
            Self::SummonEntity { .. } => make(
                "Summon Entity",
                NodeCategory::Action,
                "+E",
                vec![PortSpec::new("in", PortKind::Exec)],
                vec![PortSpec::new("out", PortKind::Exec)],
            ),
            Self::SetGamerule { .. } => make(
                "Set Gamerule",
                NodeCategory::Action,
                "GR",
                vec![PortSpec::new("in", PortKind::Exec)],
                vec![PortSpec::new("out", PortKind::Exec)],
            ),
            Self::SetVanillaHudVisible { .. } => make(
                "Set Vanilla HUD Visible",
                NodeCategory::Action,
                "UI",
                vec![
                    PortSpec::new("in", PortKind::Exec),
                    PortSpec::new("visible", PortKind::Bool),
                ],
                vec![PortSpec::new("out", PortKind::Exec)],
            ),
            Self::EmitEvent { .. } => make(
                "Emit Event",
                NodeCategory::Action,
                ">>",
                vec![
                    PortSpec::new("in", PortKind::Exec),
                    PortSpec::new("value", PortKind::Text),
                ],
                vec![PortSpec::new("out", PortKind::Exec)],
            ),
            Self::ModifyStat { .. } => make(
                "Modify Stat",
                NodeCategory::Action,
                "+/-",
                vec![
                    PortSpec::new("in", PortKind::Exec),
                    PortSpec::new("delta", PortKind::Number),
                ],
                vec![PortSpec::new("out", PortKind::Exec)],
            ),
            Self::StartQuest { .. } => make(
                "Start Quest",
                NodeCategory::Action,
                "★",
                vec![PortSpec::new("in", PortKind::Exec)],
                vec![PortSpec::new("out", PortKind::Exec)],
            ),
            Self::AdvanceObjective { .. } => make(
                "Advance Objective",
                NodeCategory::Action,
                "✓",
                vec![PortSpec::new("in", PortKind::Exec)],
                vec![PortSpec::new("out", PortKind::Exec)],
            ),
            Self::SpawnPrefab { .. } => make(
                "Spawn Prefab",
                NodeCategory::Action,
                "+P",
                vec![PortSpec::new("in", PortKind::Exec)],
                vec![PortSpec::new("out", PortKind::Exec)],
            ),
            Self::LoadScene { .. } => make(
                "Load Scene",
                NodeCategory::Action,
                "[]",
                vec![PortSpec::new("in", PortKind::Exec)],
                vec![PortSpec::new("out", PortKind::Exec)],
            ),
            Self::SaveGame { .. } => make(
                "Save Game",
                NodeCategory::Action,
                "S>",
                vec![PortSpec::new("in", PortKind::Exec)],
                vec![PortSpec::new("out", PortKind::Exec)],
            ),
            Self::LoadGame { .. } => make(
                "Load Game",
                NodeCategory::Action,
                "<L",
                vec![PortSpec::new("in", PortKind::Exec)],
                vec![PortSpec::new("out", PortKind::Exec)],
            ),
            Self::GiveCustomItem { .. } => make(
                "Give Custom Item",
                NodeCategory::Action,
                "+I",
                vec![PortSpec::new("in", PortKind::Exec)],
                vec![PortSpec::new("out", PortKind::Exec)],
            ),
            Self::RandomChance { .. } => make(
                "Random Chance",
                NodeCategory::Flow,
                "%",
                vec![PortSpec::new("in", PortKind::Exec)],
                vec![
                    PortSpec::new("pass", PortKind::Exec),
                    PortSpec::new("fail", PortKind::Exec),
                ],
            ),
            Self::MathOp { .. } => make(
                "Math Op",
                NodeCategory::Data,
                "#",
                vec![
                    PortSpec::new("a", PortKind::Number),
                    PortSpec::new("b", PortKind::Number),
                ],
                vec![PortSpec::new("result", PortKind::Number)],
            ),
        }
    }

    /// Default template instances for every node type (drives the right-click node palette).
    pub fn palette_entries() -> Vec<Self> {
        Self::all_templates()
    }

    /// Default template instances for every node type (drives the right-click node palette).
    pub fn all_templates() -> Vec<Self> {
        vec![
            Self::OnStart,
            Self::OnTriggerEnter {
                zone: "Archway_Encounter_Zone".to_string(),
            },
            Self::OnNpcInteract {
                npc: "NPC_Guardian_02".to_string(),
            },
            Self::OnBlockPlaced {
                block: "minecraft:torch".to_string(),
            },
            Self::OnBlockBreak {
                block_filter: "minecraft:diamond_ore".to_string(),
            },
            Self::OnBlockPlace {
                block_filter: "minecraft:torch".to_string(),
            },
            Self::OnEntityInteract {
                entity_filter: "minecraft:villager".to_string(),
            },
            Self::OnItemUsed {
                item: "minecraft:lantern".to_string(),
            },
            Self::OnTimer {
                seconds: 5.0,
                repeat: false,
            },
            Self::Dialogue {
                speaker: "Guardian".to_string(),
                portrait_skin: "kai".to_string(),
                text: "Hello, traveler!".to_string(),
            },
            Self::Choice {
                prompt: "Choose a response".to_string(),
                options: vec!["Continue".to_string(), "Goodbye".to_string()],
            },
            Self::Branch,
            Self::Wait { seconds: 1.0 },
            Self::GetVar {
                name: "quest_state".to_string(),
            },
            Self::SetVar {
                name: "quest_state".to_string(),
                value: Value::Text("Active".to_string()),
            },
            Self::CompareVar {
                name: "quest_state".to_string(),
                op: CompareOp::Eq,
                value: Value::Text("Active".to_string()),
            },
            Self::HasItem {
                item: "minecraft:lantern".to_string(),
                count: 1,
            },
            Self::PlayCutscene {
                sequence: "Cutscene_01_Intro".to_string(),
            },
            Self::SwitchCamera {
                camera: "DirectorCam".to_string(),
            },
            Self::MoveNpc {
                npc: "NPC_Guardian_02".to_string(),
                target: [0.0, 0.0, 0.0],
                speed: 3.5,
            },
            Self::PlayAnimation {
                actor: "NPC_Guardian_02".to_string(),
                clip: "wave".to_string(),
                blend_in: default_blend_in(),
                looping: false,
            },
            Self::TriggerAction {
                actor: "player".to_string(),
                action: "light_attack".to_string(),
            },
            Self::SetMoveset {
                actor: "player".to_string(),
                moveset: "sword_fighter".to_string(),
            },
            Self::SetTimeOfDay { time: 0.51 },
            Self::GiveItem {
                item: "minecraft:lantern".to_string(),
                count: 1,
            },
            Self::PlaceBlock {
                pos: [0, 1, 0],
                state: "minecraft:lantern".to_string(),
            },
            Self::RunRhaiScript {
                source: "log(\"Triggered from logic graph\");".to_string(),
            },
            Self::ShowSubtitle {
                text: "Objective updated".to_string(),
                seconds: 3.0,
            },
            Self::FadeScreen {
                to_black: 1.0,
                seconds: 1.0,
            },
            Self::SetObjective {
                text: "Explore the Whispering Cave".to_string(),
            },
            Self::SetPostFx {
                preset: "Moody Horror Cave".to_string(),
                intensity: 0.75,
            },
            Self::NpcFollow {
                npc: "Chloe".to_string(),
                follow_player: true,
            },
            Self::SetPlayerMode {
                mode: "VanillaMinecraft".to_string(),
            },
            Self::ShowTitleCard {
                title: "The Whispering Cave".to_string(),
                subtitle: "Chapter I".to_string(),
                seconds: 4.0,
            },
            Self::WorldSpeechBubble {
                speaker: "Chloe".to_string(),
                text: "All right, we are not too far from the cave.".to_string(),
                seconds: 3.5,
            },
            Self::PlaySound {
                sound: "minecraft:ambient.cave".to_string(),
                volume: 0.85,
                pitch: 1.0,
            },
            Self::RunMcCommand {
                command: "say Hello from MC Rust Studio!".to_string(),
            },
            Self::SetBlock {
                pos: [0, 64, 0],
                block_state: "minecraft:diamond_block".to_string(),
            },
            Self::PasteSchematic {
                schematic: "Stone Archway".to_string(),
                x: 0,
                y: 64,
                z: 0,
                rotation: 0,
                flip_x: false,
                flip_z: false,
                skip_air: true,
            },
            Self::SummonEntity {
                kind: "minecraft:villager".to_string(),
                pos: [0.0, 64.0, 0.0],
                custom_name: "Guide".to_string(),
            },
            Self::SetGamerule {
                rule: "doDaylightCycle".to_string(),
                value: "false".to_string(),
            },
            Self::SetVanillaHudVisible {
                layer: "all".to_string(),
                visible: true,
            },
            Self::OnTriggerExit {
                zone: "Archway_Encounter_Zone".to_string(),
            },
            Self::OnEntityDamaged {
                entity_filter: "minecraft:zombie".to_string(),
            },
            Self::OnEntityDied {
                entity_filter: "minecraft:zombie".to_string(),
            },
            Self::OnItemPickedUp {
                item: "minecraft:emerald".to_string(),
            },
            Self::OnKeyPressed {
                key: "k".to_string(),
            },
            Self::OnVarChanged {
                name: "gold".to_string(),
            },
            Self::OnQuestUpdated {
                quest: "restless_crypt".to_string(),
                stage: String::new(),
            },
            Self::OnCustomEvent {
                name: "boss_defeated".to_string(),
            },
            Self::OnSequencerMarker {
                marker: "reveal".to_string(),
            },
            Self::OnPlayerRespawned,
            Self::OnAnimNotify {
                actor: String::new(),
                event_name: "slash_hit".to_string(),
            },
            Self::OnHitboxHit {
                actor: String::new(),
            },
            Self::IsInAnimWindow {
                actor: "player".to_string(),
                window_kind: default_window_kind(),
            },
            Self::EmitEvent {
                name: "custom_signal".to_string(),
            },
            Self::ModifyStat {
                target: "player".to_string(),
                stat: "hp".to_string(),
                delta: -5.0,
            },
            Self::StartQuest {
                quest: "restless_crypt".to_string(),
            },
            Self::AdvanceObjective {
                quest: "restless_crypt".to_string(),
                objective: "kill_zombies".to_string(),
                amount: 1,
            },
            Self::SpawnPrefab {
                prefab: "zombie_grunt".to_string(),
                pos: [0.0, 64.0, 0.0],
            },
            Self::LoadScene {
                scene: "crypt".to_string(),
                spawn: "entry".to_string(),
            },
            Self::SaveGame { slot: 0 },
            Self::LoadGame { slot: 0 },
            Self::GiveCustomItem {
                item: "health_potion".to_string(),
                count: 1,
            },
            Self::RandomChance { p: 0.5 },
            Self::MathOp {
                op: MathOperator::Add,
                a: 1.0,
                b: 1.0,
            },
        ]
    }
}

/// A single node instance positioned on the 2D logic canvas.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Node {
    pub id: NodeId,
    #[serde(default)]
    pub pos: [f32; 2],
    pub kind: NodeKind,
    #[serde(default)]
    pub comment: String,
}

/// Directed wire from `(source_node, output_port_index)` to `(target_node, input_port_index)`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Link {
    pub from: (NodeId, usize),
    pub to: (NodeId, usize),
}

/// Severity of a graph validation finding.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DiagnosticSeverity {
    Error,
    Warning,
}

/// Validation diagnostic produced by [`NodeGraph::validate`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Diagnostic {
    pub severity: DiagnosticSeverity,
    pub node: Option<NodeId>,
    pub link_index: Option<usize>,
    pub message: String,
}

fn default_next_id() -> NodeId {
    1
}

/// Complete serializable visual logic graph.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NodeGraph {
    #[serde(default)]
    pub nodes: Vec<Node>,
    #[serde(default)]
    pub links: Vec<Link>,
    #[serde(default)]
    pub variables: BTreeMap<String, Value>,
    #[serde(default = "default_next_id")]
    pub next_id: NodeId,
}

impl Default for NodeGraph {
    fn default() -> Self {
        Self {
            nodes: Vec::new(),
            links: Vec::new(),
            variables: BTreeMap::new(),
            next_id: 1,
        }
    }
}

impl NodeGraph {
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a node at `pos` and returns its newly assigned [`NodeId`].
    pub fn add_node(&mut self, pos: [f32; 2], kind: NodeKind) -> NodeId {
        self.add_node_with_comment(pos, kind, "")
    }

    /// Adds a node with an initial comment.
    pub fn add_node_with_comment(
        &mut self,
        pos: [f32; 2],
        kind: NodeKind,
        comment: impl Into<String>,
    ) -> NodeId {
        // Ensure next_id never collides even after manual deserialization.
        let max_existing = self.nodes.iter().map(|n| n.id).max().unwrap_or(0);
        if self.next_id <= max_existing {
            self.next_id = max_existing + 1;
        }
        let id = self.next_id;
        self.next_id += 1;
        self.nodes.push(Node {
            id,
            pos,
            kind,
            comment: comment.into(),
        });
        id
    }

    pub fn node(&self, id: NodeId) -> Option<&Node> {
        self.nodes.iter().find(|n| n.id == id)
    }

    pub fn node_mut(&mut self, id: NodeId) -> Option<&mut Node> {
        self.nodes.iter_mut().find(|n| n.id == id)
    }

    /// Removes a node and all links connected to it.
    pub fn remove_node(&mut self, id: NodeId) -> bool {
        let before = self.nodes.len();
        self.nodes.retain(|n| n.id != id);
        if self.nodes.len() != before {
            self.links.retain(|l| l.from.0 != id && l.to.0 != id);
            true
        } else {
            false
        }
    }

    /// Connects `(from_node, out_port)` -> `(to_node, in_port)` after validating existence and port
    /// type compatibility. Replaces any existing link targeting `(to_node, in_port)`.
    pub fn connect(&mut self, from: (NodeId, usize), to: (NodeId, usize)) -> Result<(), String> {
        if from.0 == to.0 {
            return Err("Cannot connect a node to itself".to_string());
        }
        let from_node = self
            .node(from.0)
            .ok_or_else(|| format!("Source node {} does not exist", from.0))?;
        let to_node = self
            .node(to.0)
            .ok_or_else(|| format!("Target node {} does not exist", to.0))?;

        let from_schema = from_node.kind.schema();
        let to_schema = to_node.kind.schema();

        let from_port = from_schema
            .outputs
            .get(from.1)
            .ok_or_else(|| format!("Output port {} out of bounds on node {}", from.1, from.0))?;
        let to_port = to_schema
            .inputs
            .get(to.1)
            .ok_or_else(|| format!("Input port {} out of bounds on node {}", to.1, to.0))?;

        if !from_port.kind.can_connect_to(to_port.kind) {
            return Err(format!(
                "Incompatible port types: {} cannot connect to {}",
                from_port.kind.label(),
                to_port.kind.label()
            ));
        }

        // Replace any existing incoming link on the target input port (both exec and data inputs).
        self.links.retain(|l| l.to != to);
        self.links.push(Link { from, to });
        Ok(())
    }

    /// Connects an execution output `(from_node, out_port)` to an execution input
    /// `(to_node, in_port)` while preserving other incoming exec links on the target port
    /// (allowing multiple story branches or knots to converge onto a shared node).
    pub fn connect_exec_fan_in(
        &mut self,
        from: (NodeId, usize),
        to: (NodeId, usize),
    ) -> Result<(), String> {
        if from.0 == to.0 {
            return Err("Cannot connect a node to itself".to_string());
        }
        let from_node = self
            .node(from.0)
            .ok_or_else(|| format!("Source node {} does not exist", from.0))?;
        let to_node = self
            .node(to.0)
            .ok_or_else(|| format!("Target node {} does not exist", to.0))?;

        let from_schema = from_node.kind.schema();
        let to_schema = to_node.kind.schema();

        let from_port = from_schema
            .outputs
            .get(from.1)
            .ok_or_else(|| format!("Output port {} out of bounds on node {}", from.1, from.0))?;
        let to_port = to_schema
            .inputs
            .get(to.1)
            .ok_or_else(|| format!("Input port {} out of bounds on node {}", to.1, to.0))?;

        if from_port.kind != PortKind::Exec || to_port.kind != PortKind::Exec {
            return Err("connect_exec_fan_in requires Exec ports on both ends".to_string());
        }

        let link = Link { from, to };
        if !self.links.contains(&link) {
            self.links.push(link);
        }
        Ok(())
    }

    /// Removes a specific link if present.
    pub fn disconnect(&mut self, from: (NodeId, usize), to: (NodeId, usize)) -> bool {
        let before = self.links.len();
        self.links.retain(|l| !(l.from == from && l.to == to));
        self.links.len() != before
    }

    /// Removes a link by index.
    pub fn remove_link_at(&mut self, index: usize) -> Option<Link> {
        if index < self.links.len() {
            Some(self.links.remove(index))
        } else {
            None
        }
    }

    /// Duplicates `ids` offset by `offset`, preserving internal links among duplicated nodes.
    pub fn duplicate_nodes(&mut self, ids: &[NodeId], offset: [f32; 2]) -> Vec<NodeId> {
        let mut id_map: BTreeMap<NodeId, NodeId> = BTreeMap::new();
        let mut created = Vec::new();
        let snapshots: Vec<Node> = ids
            .iter()
            .filter_map(|id| self.node(*id).cloned())
            .collect();

        for orig in snapshots {
            let new_pos = [orig.pos[0] + offset[0], orig.pos[1] + offset[1]];
            let new_id = self.add_node_with_comment(new_pos, orig.kind, orig.comment);
            id_map.insert(orig.id, new_id);
            created.push(new_id);
        }

        let existing_links = self.links.clone();
        for link in existing_links {
            if let (Some(&new_from), Some(&new_to)) =
                (id_map.get(&link.from.0), id_map.get(&link.to.0))
            {
                let _ = self.connect((new_from, link.from.1), (new_to, link.to.1));
            }
        }
        created
    }

    /// Validates all links, port types, node parameters, and reachability from Event nodes.
    pub fn validate(&self) -> Vec<Diagnostic> {
        let mut diags = Vec::new();
        let node_map: BTreeMap<NodeId, (&Node, NodeSchema)> = self
            .nodes
            .iter()
            .map(|n| (n.id, (n, n.kind.schema())))
            .collect();

        let mut seen_links: BTreeSet<Link> = BTreeSet::new();

        for (idx, link) in self.links.iter().enumerate() {
            if !seen_links.insert(link.clone()) {
                diags.push(Diagnostic {
                    severity: DiagnosticSeverity::Warning,
                    node: Some(link.from.0),
                    link_index: Some(idx),
                    message: format!(
                        "Duplicate link ({}:{} -> {}:{})",
                        link.from.0, link.from.1, link.to.0, link.to.1
                    ),
                });
            }

            if link.from.0 == link.to.0 {
                diags.push(Diagnostic {
                    severity: DiagnosticSeverity::Error,
                    node: Some(link.from.0),
                    link_index: Some(idx),
                    message: format!("Node #{} cannot link to itself", link.from.0),
                });
                continue;
            }

            let Some((_, from_schema)) = node_map.get(&link.from.0) else {
                diags.push(Diagnostic {
                    severity: DiagnosticSeverity::Error,
                    node: None,
                    link_index: Some(idx),
                    message: format!("Dangling link: source node #{} does not exist", link.from.0),
                });
                continue;
            };
            let Some((_, to_schema)) = node_map.get(&link.to.0) else {
                diags.push(Diagnostic {
                    severity: DiagnosticSeverity::Error,
                    node: Some(link.from.0),
                    link_index: Some(idx),
                    message: format!("Dangling link: target node #{} does not exist", link.to.0),
                });
                continue;
            };

            let Some(from_port) = from_schema.outputs.get(link.from.1) else {
                diags.push(Diagnostic {
                    severity: DiagnosticSeverity::Error,
                    node: Some(link.from.0),
                    link_index: Some(idx),
                    message: format!(
                        "Dangling link: output port {} out of bounds on node #{} ({})",
                        link.from.1, link.from.0, from_schema.title
                    ),
                });
                continue;
            };
            let Some(to_port) = to_schema.inputs.get(link.to.1) else {
                diags.push(Diagnostic {
                    severity: DiagnosticSeverity::Error,
                    node: Some(link.to.0),
                    link_index: Some(idx),
                    message: format!(
                        "Dangling link: input port {} out of bounds on node #{} ({})",
                        link.to.1, link.to.0, to_schema.title
                    ),
                });
                continue;
            };

            if !from_port.kind.can_connect_to(to_port.kind) {
                diags.push(Diagnostic {
                    severity: DiagnosticSeverity::Error,
                    node: Some(link.to.0),
                    link_index: Some(idx),
                    message: format!(
                        "Type mismatch: #{}:{} ({}) -> #{}:{} ({})",
                        link.from.0,
                        from_port.name,
                        from_port.kind.label(),
                        link.to.0,
                        to_port.name,
                        to_port.kind.label()
                    ),
                });
            }
        }

        // Reachability analysis: start at all Event nodes, traverse forward along valid exec links,
        // and pull in any upstream pure-data dependencies of reachable nodes.
        let mut reachable: BTreeSet<NodeId> = BTreeSet::new();
        let mut queue: VecDeque<NodeId> = VecDeque::new();
        for node in &self.nodes {
            if node.kind.is_event() && reachable.insert(node.id) {
                queue.push_back(node.id);
            }
        }

        // 1. Forward exec traversal
        while let Some(curr) = queue.pop_front() {
            for link in &self.links {
                if link.from.0 != curr {
                    continue;
                }
                let is_valid_exec = node_map
                    .get(&link.from.0)
                    .and_then(|(_, s)| s.outputs.get(link.from.1))
                    .is_some_and(|p| p.kind == PortKind::Exec)
                    && node_map
                        .get(&link.to.0)
                        .and_then(|(_, s)| s.inputs.get(link.to.1))
                        .is_some_and(|p| p.kind == PortKind::Exec);
                if is_valid_exec && reachable.insert(link.to.0) {
                    queue.push_back(link.to.0);
                }
            }
        }

        // 2. Backward data-dependency closure from all exec-reachable nodes
        let mut data_queue: VecDeque<NodeId> = reachable.iter().copied().collect();
        while let Some(curr) = data_queue.pop_front() {
            for link in &self.links {
                if link.to.0 != curr {
                    continue;
                }
                let is_data = node_map
                    .get(&link.to.0)
                    .and_then(|(_, s)| s.inputs.get(link.to.1))
                    .is_some_and(|p| p.kind != PortKind::Exec);
                if is_data && node_map.contains_key(&link.from.0) && reachable.insert(link.from.0) {
                    data_queue.push_back(link.from.0);
                }
            }
        }

        for node in &self.nodes {
            if !reachable.contains(&node.id) {
                let schema = node.kind.schema();
                diags.push(Diagnostic {
                    severity: DiagnosticSeverity::Warning,
                    node: Some(node.id),
                    link_index: None,
                    message: format!(
                        "Node #{} ({}) is unreachable from any Event node",
                        node.id, schema.title
                    ),
                });
            }

            // Node-specific parameter checks
            match &node.kind {
                NodeKind::Choice { options, .. } if options.is_empty() => {
                    diags.push(Diagnostic {
                        severity: DiagnosticSeverity::Warning,
                        node: Some(node.id),
                        link_index: None,
                        message: format!("Choice node #{} has no options", node.id),
                    });
                }
                NodeKind::OnTimer { seconds, .. } if *seconds <= 0.0 => {
                    diags.push(Diagnostic {
                        severity: DiagnosticSeverity::Warning,
                        node: Some(node.id),
                        link_index: None,
                        message: format!(
                            "On Timer node #{} must have seconds > 0 (got {seconds})",
                            node.id
                        ),
                    });
                }
                NodeKind::Wait { seconds } if *seconds < 0.0 => {
                    diags.push(Diagnostic {
                        severity: DiagnosticSeverity::Warning,
                        node: Some(node.id),
                        link_index: None,
                        message: format!(
                            "Wait node #{} has negative duration ({seconds})",
                            node.id
                        ),
                    });
                }
                NodeKind::Branch => {
                    let has_cond = self
                        .links
                        .iter()
                        .any(|l| l.to == (node.id, 1));
                    if !has_cond {
                        diags.push(Diagnostic {
                            severity: DiagnosticSeverity::Warning,
                            node: Some(node.id),
                            link_index: None,
                            message: format!(
                                "Branch node #{} has no condition linked (will evaluate false)",
                                node.id
                            ),
                        });
                    }
                }
                _ => {}
            }
        }

        diags
    }

    /// Serializes this graph to a `serde_json::Value` for `Sequence.extensions["logic_graph"]`.
    pub fn to_value(&self) -> serde_json::Value {
        serde_json::to_value(self).unwrap_or(serde_json::Value::Null)
    }

    /// Deserializes a graph from `Sequence.extensions["logic_graph"]`.
    pub fn from_value(value: &serde_json::Value) -> Result<Self, serde_json::Error> {
        serde_json::from_value(value.clone())
    }
}

/// Builds the built-in Guardian NPC interactive story demo graph, laid out neatly left-to-right.
///
/// Includes:
/// - **Guardian Story**: `OnNpcInteract("NPC_Guardian_02")` → `Dialogue` → `Choice`
///   (`"Tell me about the ruins"`, `"Give me a quest"`, `"Goodbye"`) →
///   `SetVar` / `GiveItem` / `PlayCutscene` / `ShowSubtitle`.
/// - **Archway Trigger Zone**: `OnTriggerEnter("Archway_Encounter_Zone")` + `CompareVar` → `Branch`
///   → `ShowSubtitle` or `MoveNpc` → `ShowSubtitle`.
/// - **Ambient Timer**: `OnTimer(30s, repeat)` → `SetTimeOfDay` → `ShowSubtitle`.
pub fn demo_graph() -> NodeGraph {
    let mut g = NodeGraph::new();
    g.variables
        .insert("quest_state".to_string(), Value::Text("Unstarted".to_string()));
    g.variables
        .insert("heard_lore".to_string(), Value::Bool(false));

    // ── Track 1: Guardian NPC interaction ────────────────────────────────────
    let on_interact = g.add_node_with_comment(
        [40.0, 170.0],
        NodeKind::OnNpcInteract {
            npc: "NPC_Guardian_02".to_string(),
        },
        "Entry point when player talks to the courtyard Guardian",
    );
    let intro_dialogue = g.add_node(
        [310.0, 150.0],
        NodeKind::Dialogue {
            speaker: "Guardian".to_string(),
            portrait_skin: "kai".to_string(),
            text: "Welcome, traveler! These ancient stones remember every builder who walked here."
                .to_string(),
        },
    );
    let choice = g.add_node(
        [620.0, 140.0],
        NodeKind::Choice {
            prompt: "How do you reply?".to_string(),
            options: vec![
                "Tell me about the ruins".to_string(),
                "Give me a quest".to_string(),
                "Goodbye".to_string(),
            ],
        },
    );

    // Branch 0: Tell me about the ruins
    let set_lore = g.add_node(
        [940.0, 40.0],
        NodeKind::SetVar {
            name: "heard_lore".to_string(),
            value: Value::Bool(true),
        },
    );
    let lore_sub = g.add_node(
        [1230.0, 40.0],
        NodeKind::ShowSubtitle {
            text: "The ruins were raised by the First Architects centuries ago.".to_string(),
            seconds: 4.0,
        },
    );

    // Branch 1: Give me a quest
    let set_quest = g.add_node(
        [940.0, 195.0],
        NodeKind::SetVar {
            name: "quest_state".to_string(),
            value: Value::Text("Active".to_string()),
        },
    );
    let give_lantern = g.add_node(
        [1230.0, 195.0],
        NodeKind::GiveItem {
            item: "minecraft:lantern".to_string(),
            count: 1,
        },
    );
    let play_intro = g.add_node(
        [1510.0, 195.0],
        NodeKind::PlayCutscene {
            sequence: "Cutscene_01_Intro".to_string(),
        },
    );

    // Branch 2: Goodbye
    let bye_sub = g.add_node(
        [940.0, 355.0],
        NodeKind::ShowSubtitle {
            text: "Safe travels through the courtyard.".to_string(),
            seconds: 3.0,
        },
    );

    let _ = g.connect((on_interact, 0), (intro_dialogue, 0));
    let _ = g.connect((intro_dialogue, 0), (choice, 0));
    let _ = g.connect((choice, 0), (set_lore, 0));
    let _ = g.connect((set_lore, 0), (lore_sub, 0));
    let _ = g.connect((choice, 1), (set_quest, 0));
    let _ = g.connect((set_quest, 0), (give_lantern, 0));
    let _ = g.connect((give_lantern, 0), (play_intro, 0));
    let _ = g.connect((choice, 2), (bye_sub, 0));

    // ── Track 2: Spatial Trigger Zone with Branch ────────────────────────────
    let on_zone = g.add_node_with_comment(
        [40.0, 520.0],
        NodeKind::OnTriggerEnter {
            zone: "Archway_Encounter_Zone".to_string(),
        },
        "Fires when player crosses the courtyard archway",
    );
    let check_quest = g.add_node(
        [40.0, 650.0],
        NodeKind::CompareVar {
            name: "quest_state".to_string(),
            op: CompareOp::Eq,
            value: Value::Text("Active".to_string()),
        },
    );
    let branch = g.add_node([340.0, 530.0], NodeKind::Branch);
    let active_sub = g.add_node(
        [620.0, 485.0],
        NodeKind::ShowSubtitle {
            text: "Your lantern glows brighter beneath the archway!".to_string(),
            seconds: 3.5,
        },
    );
    let move_guardian = g.add_node(
        [620.0, 635.0],
        NodeKind::MoveNpc {
            npc: "NPC_Guardian_02".to_string(),
            target: [0.6, 0.0, -2.0],
            speed: 3.0,
        },
    );
    let beckon_sub = g.add_node(
        [940.0, 635.0],
        NodeKind::ShowSubtitle {
            text: "The Guardian steps forward and gestures toward the courtyard.".to_string(),
            seconds: 3.5,
        },
    );

    let _ = g.connect((on_zone, 0), (branch, 0));
    let _ = g.connect((check_quest, 0), (branch, 1));
    let _ = g.connect((branch, 0), (active_sub, 0));
    let _ = g.connect((branch, 1), (move_guardian, 0));
    let _ = g.connect((move_guardian, 0), (beckon_sub, 0));

    // ── Track 3: Ambient Timer ───────────────────────────────────────────────
    let on_timer = g.add_node_with_comment(
        [40.0, 810.0],
        NodeKind::OnTimer {
            seconds: 30.0,
            repeat: true,
        },
        "Shifts lighting to sunset on a gentle cycle",
    );
    let set_sunset = g.add_node([340.0, 810.0], NodeKind::SetTimeOfDay { time: 0.51 });
    let dusk_sub = g.add_node(
        [620.0, 810.0],
        NodeKind::ShowSubtitle {
            text: "A golden twilight settles over the ruins.".to_string(),
            seconds: 3.0,
        },
    );

    let _ = g.connect((on_timer, 0), (set_sunset, 0));
    let _ = g.connect((set_sunset, 0), (dusk_sub, 0));

    g
}
