//! Deterministic, renderer-agnostic execution engine for [`NodeGraph`].
//!
//! Drive the runtime from a host game loop or preview panel via [`GraphRuntime::fire`],
//! [`GraphRuntime::tick`], and [`GraphRuntime::choose`]. Every interaction returns a pure
//! `Vec<LogicEffect>` describing side effects for the host to execute.

use crate::blackboard::Blackboard;
use crate::event_bus::{GameSignal, to_logic_event};
use crate::graph::{DEFAULT_ANIM_BLEND_IN, NodeGraph, NodeId, NodeKind, PortKind, Value};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

const DEFAULT_RNG_SEED: u64 = 0x57AD_1008_CAFE_BABEu64;

/// Default duration (seconds) a recently executed node stays highlighted in the live trail.
pub const DEFAULT_TRAIL_SECONDS: f32 = 1.25;

/// Default maximum node evaluations per `fire` / `tick` / `choose` call to prevent infinite loops.
pub const DEFAULT_MAX_STEPS_PER_TICK: usize = 256;

fn default_effect_blend_in() -> f32 {
    DEFAULT_ANIM_BLEND_IN
}

/// External event fed into [`GraphRuntime::fire`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum LogicEvent {
    Start,
    TriggerEnter {
        zone: String,
        #[serde(default)]
        entity: String,
    },
    NpcInteract {
        npc: String,
    },
    BlockPlaced {
        block: String,
        #[serde(default)]
        pos: [i32; 3],
    },
    BlockBroken {
        block: String,
        #[serde(default)]
        pos: [i32; 3],
    },
    EntityInteracted {
        entity: String,
        #[serde(default)]
        custom_name: String,
    },
    ItemUsed {
        item: String,
    },
    EntityDamaged {
        #[serde(default)]
        entity: String,
        #[serde(default)]
        amount: f32,
        #[serde(default)]
        cause: String,
    },
    EntityDied {
        #[serde(default)]
        entity: String,
        #[serde(default)]
        killer: String,
    },
    ItemPickedUp {
        #[serde(default)]
        item: String,
        #[serde(default)]
        count: u32,
    },
    KeyPressed {
        #[serde(default)]
        key: String,
    },
    VarChanged {
        #[serde(default)]
        name: String,
    },
    QuestUpdated {
        #[serde(default)]
        quest: String,
        #[serde(default)]
        stage: String,
    },
    Custom {
        #[serde(default)]
        name: String,
        #[serde(default)]
        payload: BTreeMap<String, Value>,
    },
    SequencerMarker {
        #[serde(default)]
        sequence: String,
        #[serde(default)]
        marker: String,
    },
    TriggerExit {
        #[serde(default)]
        zone: String,
        #[serde(default)]
        entity: String,
    },
    PlayerRespawned,
    AnimNotify {
        #[serde(default)]
        actor: String,
        #[serde(default)]
        event_name: String,
    },
    HitboxHit {
        #[serde(default)]
        attacker: String,
        #[serde(default)]
        target: String,
        #[serde(default)]
        damage: f32,
    },
}

/// Active dialogue box state exposed by [`GraphRuntime::pending_dialogue`] and [`LogicEffect::ShowDialogue`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DialogueView {
    pub node_id: NodeId,
    pub speaker: String,
    pub portrait_skin: String,
    pub text: String,
    pub choices: Vec<String>,
}

/// Side effect emitted by [`GraphRuntime`] for the host engine (editor, Horizon, or play mode).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum LogicEffect {
    ShowDialogue(DialogueView),
    HideDialogue,
    PlayCutscene {
        sequence: String,
    },
    SwitchCamera {
        camera: String,
    },
    MoveNpc {
        npc: String,
        target: [f32; 3],
        speed: f32,
    },
    PlayAnimation {
        #[serde(default)]
        actor: String,
        #[serde(default)]
        clip: String,
        #[serde(default = "default_effect_blend_in")]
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
    ApplyCombatHit {
        #[serde(default)]
        target: String,
        #[serde(default)]
        damage: f32,
        #[serde(default)]
        knockback: [f32; 3],
    },
    SetTimeOfDay {
        time: f32,
    },
    GiveItem {
        item: String,
        count: u32,
    },
    PlaceBlock {
        pos: [i32; 3],
        state: String,
    },
    RunRhaiScript {
        source: String,
    },
    ShowSubtitle {
        text: String,
        seconds: f32,
    },
    FadeScreen {
        to_black: f32,
        seconds: f32,
    },
    SetObjective {
        text: String,
    },
    SetPostFx {
        preset: String,
        intensity: f32,
    },
    NpcFollow {
        npc: String,
        follow_player: bool,
    },
    SetPlayerMode {
        mode: String,
    },
    ShowTitleCard {
        title: String,
        subtitle: String,
        seconds: f32,
    },
    WorldSpeechBubble {
        speaker: String,
        text: String,
        seconds: f32,
    },
    PlaySound {
        sound: String,
        volume: f32,
        pitch: f32,
    },
    RunMcCommand {
        command: String,
    },
    SetBlock {
        pos: [i32; 3],
        block_state: String,
    },
    PasteSchematic {
        schematic: String,
        origin: [i32; 3],
        rotation: u8,
        flip_x: bool,
        flip_z: bool,
        skip_air: bool,
    },
    SummonEntity {
        kind: String,
        pos: [f32; 3],
        custom_name: String,
    },
    SetGamerule {
        rule: String,
        value: String,
    },
    SetVanillaHudVisible {
        layer: String,
        visible: bool,
    },
    VarChanged {
        name: String,
        value: Value,
    },
    EmitEvent {
        #[serde(default)]
        name: String,
        #[serde(default)]
        args: BTreeMap<String, Value>,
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
        #[serde(default)]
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
        #[serde(default)]
        count: u32,
    },
}

#[derive(Clone, Debug)]
struct PendingDialogue {
    view: DialogueView,
    /// Node whose output exec port should be resumed on `choose` / `advance_dialogue`.
    continue_node: NodeId,
    /// Optional preceding `Dialogue` node when fused with a `Choice` node.
    dialogue_node: Option<NodeId>,
    is_choice: bool,
}

#[derive(Clone, Debug)]
struct PendingWait {
    node_id: NodeId,
    remaining: f32,
}

#[derive(Clone, Debug)]
struct PendingMove {
    node_id: NodeId,
    npc: String,
    target: [f32; 3],
    remaining: f32,
}

#[derive(Clone, Debug)]
struct TimerState {
    node_id: NodeId,
    elapsed: f32,
    fired_once: bool,
}

/// Pure, deterministic execution runtime for a [`NodeGraph`].
#[derive(Clone, Debug)]
pub struct GraphRuntime {
    graph: NodeGraph,
    /// Live variable store initialized from [`NodeGraph::variables`].
    pub vars: BTreeMap<String, Value>,
    /// Optional host-updated item counts used by [`NodeKind::HasItem`] when no callback is passed.
    pub inventory_snapshot: BTreeMap<String, u32>,
    /// Optional tracked NPC world positions used to estimate [`NodeKind::MoveNpc`] travel durations.
    pub npc_positions: BTreeMap<String, [f32; 3]>,
    /// Active animation timing/combat windows per actor (e.g. `"cancel"`, `"hitbox"`,
    /// `"invulnerable"`, `"guard"`, `"parry"`) queried by [`NodeKind::IsInAnimWindow`].
    pub active_anim_windows: BTreeMap<String, BTreeSet<String>>,
    /// Safety cap on node executions per step to prevent infinite loops.
    pub max_steps_per_tick: usize,
    /// Set to `true` if the most recent `fire`/`tick`/`choose` hit `max_steps_per_tick`.
    pub loop_guard_tripped: bool,
    /// Seconds that executed nodes remain lit in [`Self::recent_trail`] / [`Self::active_nodes`].
    pub trail_duration: f32,

    pending_dialogue: Option<PendingDialogue>,
    pending_waits: Vec<PendingWait>,
    pending_moves: Vec<PendingMove>,
    timers: Vec<TimerState>,
    trail: Vec<(NodeId, f32)>,
    /// Cached data outputs from the most recently triggered event nodes (`(node_id, port) -> Value`).
    event_outputs: BTreeMap<(NodeId, usize), Value>,
    /// Deterministic PRNG state for [`NodeKind::RandomChance`].
    rng_state: u64,
}

impl GraphRuntime {
    /// Creates a fresh runtime bound to a snapshot of `graph`.
    pub fn new(graph: &NodeGraph) -> Self {
        let mut rt = Self {
            graph: graph.clone(),
            vars: graph.variables.clone(),
            inventory_snapshot: BTreeMap::new(),
            npc_positions: BTreeMap::new(),
            active_anim_windows: BTreeMap::new(),
            max_steps_per_tick: DEFAULT_MAX_STEPS_PER_TICK,
            loop_guard_tripped: false,
            trail_duration: DEFAULT_TRAIL_SECONDS,
            pending_dialogue: None,
            pending_waits: Vec::new(),
            pending_moves: Vec::new(),
            timers: Vec::new(),
            trail: Vec::new(),
            event_outputs: BTreeMap::new(),
            rng_state: DEFAULT_RNG_SEED,
        };
        rt.init_timers();
        rt
    }

    /// Replaces the graph snapshot and resets runtime execution state.
    pub fn reload_graph(&mut self, graph: &NodeGraph) {
        self.graph = graph.clone();
        self.reset();
    }

    /// Resets variables, pending waits/dialogues, timers, and highlight trails.
    pub fn reset(&mut self) {
        self.vars = self.graph.variables.clone();
        self.pending_dialogue = None;
        self.pending_waits.clear();
        self.pending_moves.clear();
        self.active_anim_windows.clear();
        self.trail.clear();
        self.event_outputs.clear();
        self.loop_guard_tripped = false;
        self.rng_state = DEFAULT_RNG_SEED;
        self.init_timers();
    }

    /// Sets the deterministic RNG seed used by [`NodeKind::RandomChance`].
    pub fn set_rng_seed(&mut self, seed: u64) {
        self.rng_state = seed;
    }

    /// Synchronizes variables from a shared [`Blackboard`] into this runtime's [`Self::vars`].
    pub fn bind_blackboard(&mut self, bb: &Blackboard) {
        for (k, v) in &bb.vars {
            self.vars.insert(k.clone(), v.clone());
        }
    }

    /// Returns a read-only view of this runtime's live variable map for syncing back to a [`Blackboard`].
    pub fn export_vars(&self) -> &BTreeMap<String, Value> {
        &self.vars
    }

    /// Fires a canonical [`GameSignal`] from the unified event bus into this graph runtime.
    pub fn fire_signal(&mut self, s: &GameSignal) -> Vec<LogicEffect> {
        let Some(event) = to_logic_event(s) else {
            return Vec::new();
        };
        let is_custom = matches!(event, LogicEvent::Custom { .. });
        let mut effects = self.fire(event);

        // If the signal mapped to a dedicated built-in LogicEvent, also allow explicit
        // `OnCustomEvent { name }` listeners that name the signal directly to receive it.
        if !is_custom && !s.name.is_empty() {
            let snap = self.inventory_snapshot.clone();
            let has_item = |item: &str, count: u32| snap.get(item).copied().unwrap_or(0) >= count;
            let custom_nodes: Vec<NodeId> = self
                .graph
                .nodes
                .iter()
                .filter_map(|node| match &node.kind {
                    NodeKind::OnCustomEvent { name } if !name.is_empty() && name == &s.name => {
                        Some(node.id)
                    }
                    _ => None,
                })
                .collect();
            let mut steps = 0usize;
            for node_id in custom_nodes {
                self.event_outputs
                    .insert((node_id, 1), Value::Text(s.name.clone()));
                self.touch_trail(node_id);
                self.follow_exec_from(node_id, 0, &has_item, &mut effects, &mut steps);
                if self.loop_guard_tripped {
                    break;
                }
            }
        }
        effects
    }

    /// Returns the graph snapshot currently loaded into this runtime.
    pub fn graph(&self) -> &NodeGraph {
        &self.graph
    }

    /// Replaces the cached inventory snapshot used by `HasItem` nodes when no callback is provided.
    pub fn set_inventory_snapshot(&mut self, counts: BTreeMap<String, u32>) {
        self.inventory_snapshot = counts;
    }

    /// Sets the cached count of a single item in [`Self::inventory_snapshot`].
    pub fn set_item_count(&mut self, item: impl Into<String>, count: u32) {
        self.inventory_snapshot.insert(item.into(), count);
    }

    /// Updates a tracked NPC's world position for `MoveNpc` duration calculations.
    pub fn set_npc_position(&mut self, npc: impl Into<String>, pos: [f32; 3]) {
        self.npc_positions.insert(npc.into(), pos);
    }

    /// Replaces the set of currently active animation windows for `actor`
    /// (e.g. `"cancel"`, `"hitbox"`, `"invulnerable"`, `"guard"`, `"parry"`).
    /// Passing an empty iterator clears all active windows for `actor`.
    pub fn set_actor_anim_windows(
        &mut self,
        actor: &str,
        windows: impl IntoIterator<Item = String>,
    ) {
        let actor_key = actor.trim();
        let set: BTreeSet<String> = windows
            .into_iter()
            .map(|w| w.trim().to_ascii_lowercase())
            .filter(|w| !w.is_empty())
            .collect();
        if set.is_empty() {
            self.active_anim_windows.remove(actor_key);
        } else {
            self.active_anim_windows.insert(actor_key.to_string(), set);
        }
    }

    /// Returns `true` if `actor` is currently inside animation window `window`
    /// (case-insensitive; an empty `actor` matches if any tracked actor is in `window`).
    pub fn is_actor_in_window(&self, actor: &str, window: &str) -> bool {
        let target_window = window.trim();
        if target_window.is_empty() {
            return false;
        }
        let actor_trimmed = actor.trim();
        if actor_trimmed.is_empty() {
            return self.active_anim_windows.values().any(|ws| {
                ws.iter()
                    .any(|w| w.trim().eq_ignore_ascii_case(target_window))
            });
        }
        if let Some(ws) = self.active_anim_windows.get(actor_trimmed) {
            return ws
                .iter()
                .any(|w| w.trim().eq_ignore_ascii_case(target_window));
        }
        self.active_anim_windows.iter().any(|(k, ws)| {
            k.trim().eq_ignore_ascii_case(actor_trimmed)
                && ws
                    .iter()
                    .any(|w| w.trim().eq_ignore_ascii_case(target_window))
        })
    }

    /// Returns the currently displayed dialogue/choice prompt, if execution is waiting on player input.
    pub fn pending_dialogue(&self) -> Option<DialogueView> {
        self.pending_dialogue.as_ref().map(|p| p.view.clone())
    }

    /// Returns nodes that are currently waiting (dialogue, wait, move) OR in the recent execution trail.
    /// Pass this slice directly to [`crate::editor::node_editor`] for live highlight glow.
    pub fn active_nodes(&self) -> Vec<NodeId> {
        let mut set = BTreeSet::new();
        if let Some(p) = &self.pending_dialogue {
            set.insert(p.continue_node);
            if let Some(d) = p.dialogue_node {
                set.insert(d);
            }
        }
        for w in &self.pending_waits {
            set.insert(w.node_id);
        }
        for m in &self.pending_moves {
            set.insert(m.node_id);
        }
        for &(id, ttl) in &self.trail {
            if ttl > 0.0 {
                set.insert(id);
            }
        }
        set.into_iter().collect()
    }

    /// Returns the `(node_id, remaining_seconds)` recently-executed highlight trail.
    pub fn recent_trail(&self) -> &[(NodeId, f32)] {
        &self.trail
    }

    /// Fires a [`LogicEvent`] using the runtime's internal [`Self::inventory_snapshot`].
    pub fn fire(&mut self, event: LogicEvent) -> Vec<LogicEffect> {
        let snap = self.inventory_snapshot.clone();
        self.fire_with_inventory(event, &|item, count| {
            snap.get(item).copied().unwrap_or(0) >= count
        })
    }

    /// Fires a [`LogicEvent`] using a custom `has_item(item_id, required_count)` query callback.
    pub fn fire_with_inventory(
        &mut self,
        event: LogicEvent,
        has_item: &dyn Fn(&str, u32) -> bool,
    ) -> Vec<LogicEffect> {
        self.loop_guard_tripped = false;
        let mut effects = Vec::new();
        let mut steps = 0usize;

        let matching_events: Vec<NodeId> = self
            .graph
            .nodes
            .iter()
            .filter_map(|node| match (&event, &node.kind) {
                (LogicEvent::Start, NodeKind::OnStart) => Some(node.id),
                (LogicEvent::TriggerEnter { zone, .. }, NodeKind::OnTriggerEnter { zone: z })
                    if z.is_empty() || z == zone =>
                {
                    Some(node.id)
                }
                (LogicEvent::NpcInteract { npc }, NodeKind::OnNpcInteract { npc: n })
                    if n.is_empty() || n == npc =>
                {
                    Some(node.id)
                }
                (LogicEvent::BlockPlaced { block, .. }, NodeKind::OnBlockPlaced { block: b })
                    if block_filter_matches(b, block) =>
                {
                    Some(node.id)
                }
                (
                    LogicEvent::BlockPlaced { block, .. },
                    NodeKind::OnBlockPlace { block_filter },
                ) if block_filter_matches(block_filter, block) => Some(node.id),
                (
                    LogicEvent::BlockBroken { block, .. },
                    NodeKind::OnBlockBreak { block_filter },
                ) if block_filter_matches(block_filter, block) => Some(node.id),
                (
                    LogicEvent::EntityInteracted {
                        entity,
                        custom_name,
                    },
                    NodeKind::OnEntityInteract { entity_filter },
                ) if entity_filter_matches(entity_filter, entity, custom_name) => Some(node.id),
                (LogicEvent::ItemUsed { item }, NodeKind::OnItemUsed { item: i })
                    if item_filter_matches(i, item) =>
                {
                    Some(node.id)
                }
                (
                    LogicEvent::EntityDamaged { entity, .. },
                    NodeKind::OnEntityDamaged { entity_filter },
                ) if entity_filter_matches(entity_filter, entity, "") => Some(node.id),
                (
                    LogicEvent::EntityDied { entity, .. },
                    NodeKind::OnEntityDied { entity_filter },
                ) if entity_filter_matches(entity_filter, entity, "") => Some(node.id),
                (LogicEvent::ItemPickedUp { item, .. }, NodeKind::OnItemPickedUp { item: i })
                    if item_filter_matches(i, item) =>
                {
                    Some(node.id)
                }
                (LogicEvent::KeyPressed { key }, NodeKind::OnKeyPressed { key: k })
                    if key_filter_matches(k, key) =>
                {
                    Some(node.id)
                }
                (LogicEvent::VarChanged { name }, NodeKind::OnVarChanged { name: n })
                    if n.is_empty() || n == name =>
                {
                    Some(node.id)
                }
                (
                    LogicEvent::QuestUpdated { quest, stage },
                    NodeKind::OnQuestUpdated {
                        quest: q,
                        stage: s,
                    },
                ) if (q.is_empty() || q == quest) && (s.is_empty() || s == stage) => Some(node.id),
                (LogicEvent::Custom { name, .. }, NodeKind::OnCustomEvent { name: n })
                    if n.is_empty() || n == name =>
                {
                    Some(node.id)
                }
                (
                    LogicEvent::SequencerMarker { marker, .. },
                    NodeKind::OnSequencerMarker { marker: m },
                ) if m.is_empty() || m == marker => Some(node.id),
                (LogicEvent::TriggerExit { zone, .. }, NodeKind::OnTriggerExit { zone: z })
                    if z.is_empty() || z == zone =>
                {
                    Some(node.id)
                }
                (LogicEvent::PlayerRespawned, NodeKind::OnPlayerRespawned) => Some(node.id),
                (
                    LogicEvent::AnimNotify { actor, event_name },
                    NodeKind::OnAnimNotify {
                        actor: actor_filter,
                        event_name: event_filter,
                    },
                ) if actor_filter_matches(actor_filter, actor)
                    && event_name_filter_matches(event_filter, event_name) =>
                {
                    Some(node.id)
                }
                (
                    LogicEvent::HitboxHit { attacker, .. },
                    NodeKind::OnHitboxHit {
                        actor: actor_filter,
                    },
                ) if actor_filter_matches(actor_filter, attacker) => Some(node.id),
                _ => None,
            })
            .collect();

        for event_id in matching_events {
            // Cache data outputs for this firing event node.
            match &event {
                LogicEvent::TriggerEnter { entity, .. } => {
                    self.event_outputs
                        .insert((event_id, 1), Value::Entity(entity.clone()));
                }
                LogicEvent::NpcInteract { npc } => {
                    self.event_outputs
                        .insert((event_id, 1), Value::Entity(npc.clone()));
                }
                LogicEvent::BlockPlaced { block, .. } | LogicEvent::BlockBroken { block, .. } => {
                    self.event_outputs
                        .insert((event_id, 1), Value::Text(block.clone()));
                }
                LogicEvent::EntityInteracted {
                    entity,
                    custom_name,
                } => {
                    self.event_outputs
                        .insert((event_id, 1), Value::Entity(entity.clone()));
                    self.event_outputs
                        .insert((event_id, 2), Value::Text(custom_name.clone()));
                }
                LogicEvent::ItemUsed { item } => {
                    self.event_outputs
                        .insert((event_id, 1), Value::Text(item.clone()));
                }
                LogicEvent::EntityDamaged {
                    entity,
                    amount,
                    cause,
                } => {
                    self.event_outputs
                        .insert((event_id, 1), Value::Entity(entity.clone()));
                    self.event_outputs
                        .insert((event_id, 2), Value::Number(f64::from(*amount)));
                    self.event_outputs
                        .insert((event_id, 3), Value::Text(cause.clone()));
                }
                LogicEvent::EntityDied { entity, killer } => {
                    self.event_outputs
                        .insert((event_id, 1), Value::Entity(entity.clone()));
                    self.event_outputs
                        .insert((event_id, 2), Value::Entity(killer.clone()));
                }
                LogicEvent::ItemPickedUp { item, count } => {
                    self.event_outputs
                        .insert((event_id, 1), Value::Text(item.clone()));
                    self.event_outputs
                        .insert((event_id, 2), Value::Number(f64::from(*count)));
                }
                LogicEvent::KeyPressed { key } => {
                    self.event_outputs
                        .insert((event_id, 1), Value::Text(key.clone()));
                }
                LogicEvent::VarChanged { name } => {
                    self.event_outputs
                        .insert((event_id, 1), Value::Text(name.clone()));
                }
                LogicEvent::QuestUpdated { quest, stage } => {
                    self.event_outputs
                        .insert((event_id, 1), Value::Text(quest.clone()));
                    self.event_outputs
                        .insert((event_id, 2), Value::Text(stage.clone()));
                }
                LogicEvent::Custom { name, .. } => {
                    self.event_outputs
                        .insert((event_id, 1), Value::Text(name.clone()));
                }
                LogicEvent::SequencerMarker { sequence, marker } => {
                    self.event_outputs
                        .insert((event_id, 1), Value::Text(sequence.clone()));
                    self.event_outputs
                        .insert((event_id, 2), Value::Text(marker.clone()));
                }
                LogicEvent::TriggerExit { entity, .. } => {
                    self.event_outputs
                        .insert((event_id, 1), Value::Entity(entity.clone()));
                }
                LogicEvent::AnimNotify { actor, event_name } => {
                    self.event_outputs
                        .insert((event_id, 1), Value::Entity(actor.clone()));
                    self.event_outputs
                        .insert((event_id, 2), Value::Text(event_name.clone()));
                }
                LogicEvent::HitboxHit {
                    target, damage, ..
                } => {
                    self.event_outputs
                        .insert((event_id, 1), Value::Entity(target.clone()));
                    self.event_outputs
                        .insert((event_id, 2), Value::Number(f64::from(*damage)));
                }
                LogicEvent::Start | LogicEvent::PlayerRespawned => {}
            }

            self.touch_trail(event_id);
            self.follow_exec_from(event_id, 0, has_item, &mut effects, &mut steps);
            if self.loop_guard_tripped {
                break;
            }
        }

        effects
    }

    /// Advances timers (`OnTimer`), `Wait` nodes, `MoveNpc` travel durations, and highlight trails.
    pub fn tick(&mut self, dt: f32) -> Vec<LogicEffect> {
        let snap = self.inventory_snapshot.clone();
        self.tick_with_inventory(dt, &|item, count| {
            snap.get(item).copied().unwrap_or(0) >= count
        })
    }

    /// Advances timers/waits/moves using a custom `has_item` query callback.
    pub fn tick_with_inventory(
        &mut self,
        dt: f32,
        has_item: &dyn Fn(&str, u32) -> bool,
    ) -> Vec<LogicEffect> {
        self.loop_guard_tripped = false;
        let dt = dt.max(0.0);
        if dt == 0.0 {
            return Vec::new();
        }

        // Decay trail highlights
        for (_, ttl) in &mut self.trail {
            *ttl -= dt;
        }
        self.trail.retain(|(_, ttl)| *ttl > 0.0);

        let mut effects = Vec::new();
        let mut steps = 0usize;

        // 1. Complete Wait nodes whose countdown reached zero
        let mut completed_waits = Vec::new();
        let mut remaining_waits = Vec::with_capacity(self.pending_waits.len());
        for mut w in self.pending_waits.drain(..) {
            w.remaining -= dt;
            if w.remaining <= 0.0 {
                completed_waits.push(w.node_id);
            } else {
                remaining_waits.push(w);
            }
        }
        self.pending_waits = remaining_waits;

        for node_id in completed_waits {
            self.touch_trail(node_id);
            self.follow_exec_from(node_id, 0, has_item, &mut effects, &mut steps);
            if self.loop_guard_tripped {
                return effects;
            }
        }

        // 2. Complete MoveNpc durations
        let mut completed_moves = Vec::new();
        let mut remaining_moves = Vec::with_capacity(self.pending_moves.len());
        for mut m in self.pending_moves.drain(..) {
            m.remaining -= dt;
            if m.remaining <= 0.0 {
                completed_moves.push(m);
            } else {
                remaining_moves.push(m);
            }
        }
        self.pending_moves = remaining_moves;

        for m in completed_moves {
            self.npc_positions.insert(m.npc, m.target);
            self.touch_trail(m.node_id);
            self.follow_exec_from(m.node_id, 0, has_item, &mut effects, &mut steps);
            if self.loop_guard_tripped {
                return effects;
            }
        }

        // 3. Fire OnTimer event nodes
        let mut timer_triggers = Vec::new();
        for timer in &mut self.timers {
            let Some(node) = self.graph.node(timer.node_id) else {
                continue;
            };
            let NodeKind::OnTimer { seconds, repeat } = node.kind else {
                continue;
            };
            if seconds <= 0.0 || (!repeat && timer.fired_once) {
                continue;
            }
            timer.elapsed += dt;
            let mut fires_this_tick = 0usize;
            while timer.elapsed >= seconds {
                timer_triggers.push(timer.node_id);
                fires_this_tick += 1;
                if repeat {
                    timer.elapsed -= seconds;
                    if fires_this_tick >= self.max_steps_per_tick {
                        self.loop_guard_tripped = true;
                        break;
                    }
                } else {
                    timer.fired_once = true;
                    timer.elapsed = 0.0;
                    break;
                }
            }
        }

        for timer_id in timer_triggers {
            self.touch_trail(timer_id);
            self.follow_exec_from(timer_id, 0, has_item, &mut effects, &mut steps);
            if self.loop_guard_tripped {
                break;
            }
        }

        effects
    }

    /// Selects `option_idx` when a `Choice` (or single-continue `Dialogue`) is pending.
    pub fn choose(&mut self, option_idx: usize) -> Vec<LogicEffect> {
        let snap = self.inventory_snapshot.clone();
        self.choose_with_inventory(option_idx, &|item, count| {
            snap.get(item).copied().unwrap_or(0) >= count
        })
    }

    /// Selects `option_idx` with a custom `has_item` query callback.
    pub fn choose_with_inventory(
        &mut self,
        option_idx: usize,
        has_item: &dyn Fn(&str, u32) -> bool,
    ) -> Vec<LogicEffect> {
        self.loop_guard_tripped = false;
        let Some(pending) = self.pending_dialogue.clone() else {
            return Vec::new();
        };

        let out_port = if pending.is_choice {
            if option_idx >= pending.view.choices.len() {
                return Vec::new();
            }
            option_idx
        } else {
            if option_idx != 0 {
                return Vec::new();
            }
            0
        };

        self.pending_dialogue = None;
        let mut effects = Vec::new();
        let mut steps = 0usize;
        self.touch_trail(pending.continue_node);
        self.follow_exec_from(
            pending.continue_node,
            out_port,
            has_item,
            &mut effects,
            &mut steps,
        );

        // Only emit HideDialogue when no subsequent Dialogue/Choice took over the box.
        if self.pending_dialogue.is_none() {
            effects.insert(0, LogicEffect::HideDialogue);
        }

        effects
    }

    /// Advances a pending choice-less `Dialogue` node (equivalent to `choose(0)`).
    pub fn advance_dialogue(&mut self) -> Vec<LogicEffect> {
        self.choose(0)
    }

    fn init_timers(&mut self) {
        self.timers.clear();
        for node in &self.graph.nodes {
            if matches!(node.kind, NodeKind::OnTimer { .. }) {
                self.timers.push(TimerState {
                    node_id: node.id,
                    elapsed: 0.0,
                    fired_once: false,
                });
            }
        }
    }

    fn touch_trail(&mut self, node_id: NodeId) {
        if let Some(entry) = self.trail.iter_mut().find(|(id, _)| *id == node_id) {
            entry.1 = self.trail_duration;
        } else {
            self.trail.push((node_id, self.trail_duration));
        }
    }

    fn follow_exec_from(
        &mut self,
        from_node: NodeId,
        from_port: usize,
        has_item: &dyn Fn(&str, u32) -> bool,
        effects: &mut Vec<LogicEffect>,
        steps: &mut usize,
    ) {
        let targets: Vec<NodeId> = self
            .graph
            .links
            .iter()
            .filter(|l| l.from == (from_node, from_port))
            .filter(|l| {
                self.graph
                    .node(l.to.0)
                    .and_then(|n| n.kind.schema().inputs.get(l.to.1).map(|p| p.kind))
                    == Some(PortKind::Exec)
            })
            .map(|l| l.to.0)
            .collect();

        for target in targets {
            self.exec_node(target, has_item, effects, steps);
            if self.loop_guard_tripped {
                return;
            }
        }
    }

    fn exec_node(
        &mut self,
        node_id: NodeId,
        has_item: &dyn Fn(&str, u32) -> bool,
        effects: &mut Vec<LogicEffect>,
        steps: &mut usize,
    ) {
        if *steps >= self.max_steps_per_tick {
            self.loop_guard_tripped = true;
            return;
        }
        *steps += 1;

        let Some(node) = self.graph.node(node_id).cloned() else {
            return;
        };
        self.touch_trail(node_id);

        match node.kind {
            // Event & pure-data nodes don't execute via incoming exec links, skip safely.
            NodeKind::OnStart
            | NodeKind::OnTriggerEnter { .. }
            | NodeKind::OnTriggerExit { .. }
            | NodeKind::OnNpcInteract { .. }
            | NodeKind::OnBlockPlaced { .. }
            | NodeKind::OnBlockBreak { .. }
            | NodeKind::OnBlockPlace { .. }
            | NodeKind::OnEntityInteract { .. }
            | NodeKind::OnEntityDamaged { .. }
            | NodeKind::OnEntityDied { .. }
            | NodeKind::OnItemUsed { .. }
            | NodeKind::OnItemPickedUp { .. }
            | NodeKind::OnKeyPressed { .. }
            | NodeKind::OnVarChanged { .. }
            | NodeKind::OnQuestUpdated { .. }
            | NodeKind::OnCustomEvent { .. }
            | NodeKind::OnSequencerMarker { .. }
            | NodeKind::OnPlayerRespawned
            | NodeKind::OnAnimNotify { .. }
            | NodeKind::OnHitboxHit { .. }
            | NodeKind::OnTimer { .. }
            | NodeKind::GetVar { .. }
            | NodeKind::CompareVar { .. }
            | NodeKind::HasItem { .. }
            | NodeKind::MathOp { .. } => {}

            NodeKind::Dialogue {
                speaker,
                portrait_skin,
                text,
            } => {
                let resolved_text = self
                    .eval_input(node_id, 1, has_item, &mut BTreeSet::new())
                    .map(|v| v.as_text())
                    .unwrap_or(text);

                // If directly linked to a single Choice node with options, fuse them into one
                // DialogueView so the UI displays speaker + text + choices together seamlessly.
                let next_exec_targets: Vec<NodeId> = self
                    .graph
                    .links
                    .iter()
                    .filter(|l| l.from == (node_id, 0))
                    .map(|l| l.to.0)
                    .collect();

                if next_exec_targets.len() == 1
                    && let Some(choice_node) = self.graph.node(next_exec_targets[0]).cloned()
                    && let NodeKind::Choice { options, .. } = choice_node.kind
                    && !options.is_empty()
                {
                    self.touch_trail(choice_node.id);
                    let view = DialogueView {
                        node_id: choice_node.id,
                        speaker,
                        portrait_skin,
                        text: resolved_text,
                        choices: options,
                    };
                    self.pending_dialogue = Some(PendingDialogue {
                        view: view.clone(),
                        continue_node: choice_node.id,
                        dialogue_node: Some(node_id),
                        is_choice: true,
                    });
                    effects.push(LogicEffect::ShowDialogue(view));
                } else {
                    let view = DialogueView {
                        node_id,
                        speaker,
                        portrait_skin,
                        text: resolved_text,
                        choices: Vec::new(),
                    };
                    self.pending_dialogue = Some(PendingDialogue {
                        view: view.clone(),
                        continue_node: node_id,
                        dialogue_node: Some(node_id),
                        is_choice: false,
                    });
                    effects.push(LogicEffect::ShowDialogue(view));
                }
            }

            NodeKind::Choice { prompt, options } => {
                if options.is_empty() {
                    return;
                }
                let view = DialogueView {
                    node_id,
                    speaker: String::new(),
                    portrait_skin: String::new(),
                    text: prompt,
                    choices: options,
                };
                self.pending_dialogue = Some(PendingDialogue {
                    view: view.clone(),
                    continue_node: node_id,
                    dialogue_node: None,
                    is_choice: true,
                });
                effects.push(LogicEffect::ShowDialogue(view));
            }

            NodeKind::SetVar { name, value } => {
                self.vars.insert(name.clone(), value.clone());
                effects.push(LogicEffect::VarChanged { name, value });
                self.follow_exec_from(node_id, 0, has_item, effects, steps);
            }

            NodeKind::Branch => {
                let cond = self
                    .eval_input(node_id, 1, has_item, &mut BTreeSet::new())
                    .map(|v| v.as_bool())
                    .unwrap_or(false);
                let out_port = if cond { 0 } else { 1 };
                self.follow_exec_from(node_id, out_port, has_item, effects, steps);
            }

            NodeKind::IsInAnimWindow { actor, window_kind } => {
                let actor_name = self
                    .eval_input(node_id, 1, has_item, &mut BTreeSet::new())
                    .map(|v| v.as_entity())
                    .filter(|s| !s.is_empty())
                    .unwrap_or(actor);
                let out_port = if self.is_actor_in_window(&actor_name, &window_kind) {
                    0
                } else {
                    1
                };
                self.follow_exec_from(node_id, out_port, has_item, effects, steps);
            }

            NodeKind::Wait { seconds } => {
                if seconds <= 0.0 {
                    self.follow_exec_from(node_id, 0, has_item, effects, steps);
                } else {
                    self.pending_waits.push(PendingWait {
                        node_id,
                        remaining: seconds,
                    });
                }
            }

            NodeKind::PlayCutscene { sequence } => {
                effects.push(LogicEffect::PlayCutscene { sequence });
                self.follow_exec_from(node_id, 0, has_item, effects, steps);
            }

            NodeKind::SwitchCamera { camera } => {
                effects.push(LogicEffect::SwitchCamera { camera });
                self.follow_exec_from(node_id, 0, has_item, effects, steps);
            }

            NodeKind::MoveNpc { npc, target, speed } => {
                let npc_name = self
                    .eval_input(node_id, 1, has_item, &mut BTreeSet::new())
                    .map(|v| v.as_entity())
                    .filter(|s| !s.is_empty())
                    .unwrap_or(npc);

                effects.push(LogicEffect::MoveNpc {
                    npc: npc_name.clone(),
                    target,
                    speed,
                });

                let start = self
                    .npc_positions
                    .get(&npc_name)
                    .copied()
                    .unwrap_or([0.0, 0.0, 0.0]);
                let dx = target[0] - start[0];
                let dy = target[1] - start[1];
                let dz = target[2] - start[2];
                let dist = (dx * dx + dy * dy + dz * dz).sqrt();

                if speed > 1e-4 && dist > 1e-4 {
                    self.pending_moves.push(PendingMove {
                        node_id,
                        npc: npc_name,
                        target,
                        remaining: dist / speed,
                    });
                } else {
                    self.npc_positions.insert(npc_name, target);
                    self.follow_exec_from(node_id, 0, has_item, effects, steps);
                }
            }

            NodeKind::PlayAnimation {
                actor,
                clip,
                blend_in,
                looping,
            } => {
                let actor_name = self
                    .eval_input(node_id, 1, has_item, &mut BTreeSet::new())
                    .map(|v| v.as_entity())
                    .filter(|s| !s.is_empty())
                    .unwrap_or(actor);
                effects.push(LogicEffect::PlayAnimation {
                    actor: actor_name,
                    clip,
                    blend_in: blend_in.max(0.0),
                    looping,
                });
                self.follow_exec_from(node_id, 0, has_item, effects, steps);
            }

            NodeKind::TriggerAction { actor, action } => {
                let actor_name = self
                    .eval_input(node_id, 1, has_item, &mut BTreeSet::new())
                    .map(|v| v.as_entity())
                    .filter(|s| !s.is_empty())
                    .unwrap_or(actor);
                effects.push(LogicEffect::TriggerAction {
                    actor: actor_name,
                    action,
                });
                self.follow_exec_from(node_id, 0, has_item, effects, steps);
            }

            NodeKind::SetMoveset { actor, moveset } => {
                let actor_name = self
                    .eval_input(node_id, 1, has_item, &mut BTreeSet::new())
                    .map(|v| v.as_entity())
                    .filter(|s| !s.is_empty())
                    .unwrap_or(actor);
                effects.push(LogicEffect::SetMoveset {
                    actor: actor_name,
                    moveset,
                });
                self.follow_exec_from(node_id, 0, has_item, effects, steps);
            }

            NodeKind::SetTimeOfDay { time } => {
                let resolved_time = self
                    .eval_input(node_id, 1, has_item, &mut BTreeSet::new())
                    .map(|v| v.as_number() as f32)
                    .unwrap_or(time)
                    .clamp(0.0, 1.0);
                effects.push(LogicEffect::SetTimeOfDay {
                    time: resolved_time,
                });
                self.follow_exec_from(node_id, 0, has_item, effects, steps);
            }

            NodeKind::GiveItem { item, count } => {
                effects.push(LogicEffect::GiveItem { item, count });
                self.follow_exec_from(node_id, 0, has_item, effects, steps);
            }

            NodeKind::PlaceBlock { pos, state } => {
                effects.push(LogicEffect::PlaceBlock { pos, state });
                self.follow_exec_from(node_id, 0, has_item, effects, steps);
            }

            NodeKind::RunRhaiScript { source } => {
                effects.push(LogicEffect::RunRhaiScript { source });
                self.follow_exec_from(node_id, 0, has_item, effects, steps);
            }

            NodeKind::ShowSubtitle { text, seconds } => {
                let resolved_text = self
                    .eval_input(node_id, 1, has_item, &mut BTreeSet::new())
                    .map(|v| v.as_text())
                    .unwrap_or(text);
                effects.push(LogicEffect::ShowSubtitle {
                    text: resolved_text,
                    seconds,
                });
                self.follow_exec_from(node_id, 0, has_item, effects, steps);
            }

            NodeKind::FadeScreen { to_black, seconds } => {
                effects.push(LogicEffect::FadeScreen {
                    to_black: to_black.clamp(0.0, 1.0),
                    seconds: seconds.max(0.0),
                });
                self.follow_exec_from(node_id, 0, has_item, effects, steps);
            }

            NodeKind::SetObjective { text } => {
                let resolved_text = self
                    .eval_input(node_id, 1, has_item, &mut BTreeSet::new())
                    .map(|v| v.as_text())
                    .unwrap_or(text);
                effects.push(LogicEffect::SetObjective {
                    text: resolved_text,
                });
                self.follow_exec_from(node_id, 0, has_item, effects, steps);
            }

            NodeKind::SetPostFx { preset, intensity } => {
                effects.push(LogicEffect::SetPostFx {
                    preset,
                    intensity: intensity.clamp(0.0, 1.0),
                });
                self.follow_exec_from(node_id, 0, has_item, effects, steps);
            }

            NodeKind::NpcFollow { npc, follow_player } => {
                let npc_name = self
                    .eval_input(node_id, 1, has_item, &mut BTreeSet::new())
                    .map(|v| v.as_entity())
                    .filter(|s| !s.is_empty())
                    .unwrap_or(npc);
                effects.push(LogicEffect::NpcFollow {
                    npc: npc_name,
                    follow_player,
                });
                self.follow_exec_from(node_id, 0, has_item, effects, steps);
            }

            NodeKind::SetPlayerMode { mode } => {
                effects.push(LogicEffect::SetPlayerMode { mode });
                self.follow_exec_from(node_id, 0, has_item, effects, steps);
            }

            NodeKind::ShowTitleCard {
                title,
                subtitle,
                seconds,
            } => {
                effects.push(LogicEffect::ShowTitleCard {
                    title,
                    subtitle,
                    seconds: seconds.max(0.0),
                });
                self.follow_exec_from(node_id, 0, has_item, effects, steps);
            }

            NodeKind::WorldSpeechBubble {
                speaker,
                text,
                seconds,
            } => {
                let resolved_text = self
                    .eval_input(node_id, 1, has_item, &mut BTreeSet::new())
                    .map(|v| v.as_text())
                    .unwrap_or(text);
                effects.push(LogicEffect::WorldSpeechBubble {
                    speaker,
                    text: resolved_text,
                    seconds: seconds.max(0.0),
                });
                self.follow_exec_from(node_id, 0, has_item, effects, steps);
            }

            NodeKind::PlaySound {
                sound,
                volume,
                pitch,
            } => {
                let resolved_sound = self
                    .eval_input(node_id, 1, has_item, &mut BTreeSet::new())
                    .map(|v| v.as_text())
                    .filter(|s| !s.is_empty())
                    .unwrap_or(sound);
                effects.push(LogicEffect::PlaySound {
                    sound: resolved_sound,
                    volume: volume.clamp(0.0, 2.0),
                    pitch: pitch.clamp(0.25, 2.5),
                });
                self.follow_exec_from(node_id, 0, has_item, effects, steps);
            }

            NodeKind::RunMcCommand { command } => {
                let resolved_cmd = self
                    .eval_input(node_id, 1, has_item, &mut BTreeSet::new())
                    .map(|v| v.as_text())
                    .filter(|s| !s.is_empty())
                    .unwrap_or(command);
                effects.push(LogicEffect::RunMcCommand {
                    command: resolved_cmd,
                });
                self.follow_exec_from(node_id, 0, has_item, effects, steps);
            }

            NodeKind::SetBlock { pos, block_state } => {
                let resolved_state = self
                    .eval_input(node_id, 1, has_item, &mut BTreeSet::new())
                    .map(|v| v.as_text())
                    .filter(|s| !s.is_empty())
                    .unwrap_or(block_state);
                effects.push(LogicEffect::SetBlock {
                    pos,
                    block_state: resolved_state,
                });
                self.follow_exec_from(node_id, 0, has_item, effects, steps);
            }

            NodeKind::PasteSchematic {
                schematic,
                x,
                y,
                z,
                rotation,
                flip_x,
                flip_z,
                skip_air,
            } => {
                effects.push(LogicEffect::PasteSchematic {
                    schematic,
                    origin: [x, y, z],
                    rotation: rotation % 4,
                    flip_x,
                    flip_z,
                    skip_air,
                });
                self.follow_exec_from(node_id, 0, has_item, effects, steps);
            }

            NodeKind::SummonEntity {
                kind,
                pos,
                custom_name,
            } => {
                effects.push(LogicEffect::SummonEntity {
                    kind,
                    pos,
                    custom_name,
                });
                self.follow_exec_from(node_id, 0, has_item, effects, steps);
            }

            NodeKind::SetGamerule { rule, value } => {
                effects.push(LogicEffect::SetGamerule { rule, value });
                self.follow_exec_from(node_id, 0, has_item, effects, steps);
            }

            NodeKind::SetVanillaHudVisible { layer, visible } => {
                let resolved_visible = self
                    .eval_input(node_id, 1, has_item, &mut BTreeSet::new())
                    .map(|v| v.as_bool())
                    .unwrap_or(visible);
                effects.push(LogicEffect::SetVanillaHudVisible {
                    layer,
                    visible: resolved_visible,
                });
                self.follow_exec_from(node_id, 0, has_item, effects, steps);
            }

            NodeKind::EmitEvent { name } => {
                let mut args = BTreeMap::new();
                if let Some(val) = self.eval_input(node_id, 1, has_item, &mut BTreeSet::new()) {
                    args.insert("value".to_owned(), val);
                }
                effects.push(LogicEffect::EmitEvent { name, args });
                self.follow_exec_from(node_id, 0, has_item, effects, steps);
            }

            NodeKind::ModifyStat {
                target,
                stat,
                delta,
            } => {
                let resolved_delta = self
                    .eval_input(node_id, 1, has_item, &mut BTreeSet::new())
                    .map(|v| v.as_number())
                    .unwrap_or(delta);
                effects.push(LogicEffect::ModifyStat {
                    target,
                    stat,
                    delta: resolved_delta,
                });
                self.follow_exec_from(node_id, 0, has_item, effects, steps);
            }

            NodeKind::StartQuest { quest } => {
                effects.push(LogicEffect::StartQuest { quest });
                self.follow_exec_from(node_id, 0, has_item, effects, steps);
            }

            NodeKind::AdvanceObjective {
                quest,
                objective,
                amount,
            } => {
                effects.push(LogicEffect::AdvanceObjective {
                    quest,
                    objective,
                    amount,
                });
                self.follow_exec_from(node_id, 0, has_item, effects, steps);
            }

            NodeKind::SpawnPrefab { prefab, pos } => {
                effects.push(LogicEffect::SpawnPrefab { prefab, pos });
                self.follow_exec_from(node_id, 0, has_item, effects, steps);
            }

            NodeKind::LoadScene { scene, spawn } => {
                effects.push(LogicEffect::LoadScene { scene, spawn });
                self.follow_exec_from(node_id, 0, has_item, effects, steps);
            }

            NodeKind::SaveGame { slot } => {
                effects.push(LogicEffect::SaveGame { slot });
                self.follow_exec_from(node_id, 0, has_item, effects, steps);
            }

            NodeKind::LoadGame { slot } => {
                effects.push(LogicEffect::LoadGame { slot });
                self.follow_exec_from(node_id, 0, has_item, effects, steps);
            }

            NodeKind::GiveCustomItem { item, count } => {
                effects.push(LogicEffect::GiveCustomItem { item, count });
                self.follow_exec_from(node_id, 0, has_item, effects, steps);
            }

            NodeKind::RandomChance { p } => {
                let prob = p.clamp(0.0, 1.0);
                let pass = if prob <= 0.0 {
                    false
                } else if prob >= 1.0 {
                    true
                } else {
                    self.next_random_f32() < prob
                };
                let out_port = if pass { 0 } else { 1 };
                self.follow_exec_from(node_id, out_port, has_item, effects, steps);
            }
        }
    }

    fn eval_input(
        &mut self,
        node_id: NodeId,
        input_port: usize,
        has_item: &dyn Fn(&str, u32) -> bool,
        visited: &mut BTreeSet<NodeId>,
    ) -> Option<Value> {
        let link = self
            .graph
            .links
            .iter()
            .find(|l| l.to == (node_id, input_port))?
            .clone();
        self.eval_output(link.from.0, link.from.1, has_item, visited)
    }

    fn eval_output(
        &mut self,
        node_id: NodeId,
        output_port: usize,
        has_item: &dyn Fn(&str, u32) -> bool,
        visited: &mut BTreeSet<NodeId>,
    ) -> Option<Value> {
        if !visited.insert(node_id) {
            return None;
        }
        let node = self.graph.node(node_id)?.clone();
        self.touch_trail(node_id);

        let result = match node.kind {
            NodeKind::GetVar { name } => {
                let raw = self
                    .vars
                    .get(&name)
                    .cloned()
                    .unwrap_or_else(|| Value::Text(String::new()));
                match output_port {
                    0 => Some(Value::Text(raw.as_text())),
                    1 => Some(Value::Number(raw.as_number())),
                    2 => Some(Value::Bool(raw.as_bool())),
                    _ => Some(raw),
                }
            }
            NodeKind::CompareVar { name, op, value } => {
                let current = self
                    .vars
                    .get(&name)
                    .cloned()
                    .unwrap_or_else(|| Value::default_for(value.port_kind()));
                Some(Value::Bool(op.eval(&current, &value)))
            }
            NodeKind::HasItem { item, count } => Some(Value::Bool(has_item(&item, count))),
            NodeKind::MathOp { op, a, b } => {
                let lhs = self
                    .eval_input(node_id, 0, has_item, visited)
                    .map(|v| v.as_number())
                    .unwrap_or(a);
                let rhs = self
                    .eval_input(node_id, 1, has_item, visited)
                    .map(|v| v.as_number())
                    .unwrap_or(b);
                Some(Value::Number(op.eval(lhs, rhs)))
            }
            NodeKind::OnTriggerEnter { .. }
            | NodeKind::OnTriggerExit { .. }
            | NodeKind::OnNpcInteract { .. }
            | NodeKind::OnBlockPlaced { .. }
            | NodeKind::OnBlockBreak { .. }
            | NodeKind::OnBlockPlace { .. }
            | NodeKind::OnEntityInteract { .. }
            | NodeKind::OnEntityDamaged { .. }
            | NodeKind::OnEntityDied { .. }
            | NodeKind::OnItemUsed { .. }
            | NodeKind::OnItemPickedUp { .. }
            | NodeKind::OnKeyPressed { .. }
            | NodeKind::OnVarChanged { .. }
            | NodeKind::OnQuestUpdated { .. }
            | NodeKind::OnCustomEvent { .. }
            | NodeKind::OnSequencerMarker { .. }
            | NodeKind::OnAnimNotify { .. }
            | NodeKind::OnHitboxHit { .. } => {
                self.event_outputs.get(&(node_id, output_port)).cloned()
            }
            _ => None,
        };

        visited.remove(&node_id);
        result
    }

    fn next_random_f32(&mut self) -> f32 {
        self.rng_state = self.rng_state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.rng_state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^= z >> 31;
        // Take top 24 bits for uniform [0.0, 1.0) f32.
        ((z >> 40) as f32) / ((1u32 << 24) as f32)
    }
}

fn block_filter_matches(filter: &str, block: &str) -> bool {
    let filter = filter.trim();
    if filter.is_empty() || filter == block {
        return true;
    }
    if block
        .strip_prefix(filter)
        .is_some_and(|rest| rest.starts_with('['))
    {
        return true;
    }
    if !filter.contains(':') {
        let canonical = format!("minecraft:{filter}");
        if canonical == block
            || block
                .strip_prefix(canonical.as_str())
                .is_some_and(|rest| rest.starts_with('['))
        {
            return true;
        }
    }
    false
}

fn entity_filter_matches(filter: &str, entity: &str, custom_name: &str) -> bool {
    let filter = filter.trim();
    if filter.is_empty() || filter == entity || (!custom_name.is_empty() && filter == custom_name) {
        return true;
    }
    if !filter.contains(':') {
        let canonical = format!("minecraft:{filter}");
        if canonical == entity {
            return true;
        }
    }
    false
}

fn item_filter_matches(filter: &str, item: &str) -> bool {
    let filter = filter.trim();
    if filter.is_empty() || filter == item {
        return true;
    }
    if !filter.contains(':') {
        let canonical = format!("minecraft:{filter}");
        if canonical == item {
            return true;
        }
    }
    false
}

fn key_filter_matches(filter: &str, key: &str) -> bool {
    fn norm(s: &str) -> &str {
        let s = s.trim();
        if s.len() >= 13 && s[..13].eq_ignore_ascii_case("key.keyboard.") {
            &s[13..]
        } else {
            s
        }
    }
    let f = norm(filter);
    f.is_empty() || f.eq_ignore_ascii_case(norm(key))
}

fn actor_filter_matches(filter: &str, actor: &str) -> bool {
    let f = filter.trim();
    f.is_empty() || f.eq_ignore_ascii_case(actor.trim())
}

fn event_name_filter_matches(filter: &str, event_name: &str) -> bool {
    let f = filter.trim();
    f.is_empty() || f.eq_ignore_ascii_case(event_name.trim())
}
