//! Unified reactive signal bus ([`GameSignal`] + [`SignalBus`]) connecting Horizon hooks,
//! viewport triggers, visual node graphs, Rhai scripts, behaviors, sequencer markers, and RPG.

use crate::graph::Value;
use crate::runtime::LogicEvent;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, VecDeque};

/// Origin subsystem that produced a [`GameSignal`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SignalSource {
    Horizon,
    Viewport,
    Graph,
    Script,
    Behavior,
    Sequencer,
    Rpg,
    #[default]
    Editor,
}

/// Well-known canonical [`GameSignal::name`] identifiers shared across all Studio subsystems.
pub mod names {
    pub const START: &str = "start";
    pub const NPC_INTERACT: &str = "npc.interact";
    pub const BLOCK_BROKEN: &str = "block.broken";
    pub const BLOCK_PLACED: &str = "block.placed";
    pub const BLOCK_USED: &str = "block.used";
    pub const ENTITY_INTERACT: &str = "entity.interact";
    pub const ENTITY_DAMAGED: &str = "entity.damaged";
    pub const ENTITY_DIED: &str = "entity.died";
    pub const ENTITY_HEALED: &str = "entity.healed";
    pub const ITEM_USED: &str = "item.used";
    pub const ITEM_PICKED_UP: &str = "item.picked_up";
    pub const ITEM_DROPPED: &str = "item.dropped";
    pub const ZONE_ENTER: &str = "zone.enter";
    pub const ZONE_EXIT: &str = "zone.exit";
    pub const KEY_PRESSED: &str = "key.pressed";
    pub const VAR_CHANGED: &str = "var.changed";
    pub const QUEST_UPDATED: &str = "quest.updated";
    pub const OBJECTIVE_COMPLETED: &str = "objective.completed";
    pub const TIMER: &str = "timer";
    pub const SEQ_MARKER: &str = "seq.marker";
    pub const PLAYER_RESPAWNED: &str = "player.respawned";
    pub const PLAYER_LEVEL_UP: &str = "player.level_up";
    pub const PLAYER_ATTACK: &str = "player.attack";
    pub const SCENE_LOADED: &str = "scene.loaded";
    pub const ANIM_NOTIFY: &str = "anim.notify";
    pub const HITBOX_HIT: &str = "combat.hitbox_hit";
}

/// Canonical event envelope routed through [`SignalBus`].
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GameSignal {
    pub name: String,
    pub source: SignalSource,
    #[serde(default)]
    pub args: BTreeMap<String, Value>,
}

impl GameSignal {
    /// Creates a new signal with an empty argument map.
    pub fn new(name: impl Into<String>, source: SignalSource) -> Self {
        Self {
            name: name.into(),
            source,
            args: BTreeMap::new(),
        }
    }

    /// Appends a typed argument to this signal (builder style).
    pub fn with(mut self, k: impl Into<String>, v: Value) -> Self {
        self.args.insert(k.into(), v);
        self
    }

    /// Reads argument `k` coerced to `String`, returning `""` if missing.
    pub fn arg_str(&self, k: &str) -> String {
        self.args.get(k).map_or_else(String::new, Value::as_text)
    }

    /// Reads argument `k` coerced to `f64`, returning `0.0` if missing.
    pub fn arg_f64(&self, k: &str) -> f64 {
        self.args.get(k).map_or(0.0, Value::as_number)
    }

    /// Reads argument `k` coerced to `i64` (truncating toward zero), returning `0` if missing.
    pub fn arg_i64(&self, k: &str) -> i64 {
        self.args
            .get(k)
            .map_or(0, |v| v.as_number().trunc() as i64)
    }

    /// Reads argument `k` coerced to `bool`, returning `false` if missing.
    pub fn arg_bool(&self, k: &str) -> bool {
        self.args.get(k).is_some_and(Value::as_bool)
    }

    /// Converts all signal arguments to a string map suitable for Rhai `on_event(name, args)`.
    pub fn to_string_args(&self) -> BTreeMap<String, String> {
        self.args
            .iter()
            .map(|(k, v)| (k.clone(), v.as_text()))
            .collect()
    }
}

impl From<LogicEvent> for GameSignal {
    fn from(event: LogicEvent) -> Self {
        match event {
            LogicEvent::Start => GameSignal::new(names::START, SignalSource::Graph),
            LogicEvent::TriggerEnter { zone, entity } => {
                GameSignal::new(names::ZONE_ENTER, SignalSource::Viewport)
                    .with("zone", Value::Text(zone))
                    .with("entity", Value::Entity(entity))
            }
            LogicEvent::TriggerExit { zone, entity } => {
                GameSignal::new(names::ZONE_EXIT, SignalSource::Viewport)
                    .with("zone", Value::Text(zone))
                    .with("entity", Value::Entity(entity))
            }
            LogicEvent::NpcInteract { npc } => {
                GameSignal::new(names::NPC_INTERACT, SignalSource::Viewport)
                    .with("npc", Value::Entity(npc))
            }
            LogicEvent::BlockPlaced { block, pos } => {
                GameSignal::new(names::BLOCK_PLACED, SignalSource::Horizon)
                    .with("block", Value::Text(block))
                    .with("x", Value::Number(f64::from(pos[0])))
                    .with("y", Value::Number(f64::from(pos[1])))
                    .with("z", Value::Number(f64::from(pos[2])))
            }
            LogicEvent::BlockBroken { block, pos } => {
                GameSignal::new(names::BLOCK_BROKEN, SignalSource::Horizon)
                    .with("block", Value::Text(block))
                    .with("x", Value::Number(f64::from(pos[0])))
                    .with("y", Value::Number(f64::from(pos[1])))
                    .with("z", Value::Number(f64::from(pos[2])))
            }
            LogicEvent::EntityInteracted {
                entity,
                custom_name,
            } => GameSignal::new(names::ENTITY_INTERACT, SignalSource::Horizon)
                .with("entity", Value::Entity(entity))
                .with("custom_name", Value::Text(custom_name)),
            LogicEvent::ItemUsed { item } => {
                GameSignal::new(names::ITEM_USED, SignalSource::Horizon)
                    .with("item", Value::Text(item))
            }
            LogicEvent::EntityDamaged {
                entity,
                amount,
                cause,
            } => GameSignal::new(names::ENTITY_DAMAGED, SignalSource::Horizon)
                .with("entity", Value::Entity(entity))
                .with("amount", Value::Number(f64::from(amount)))
                .with("cause", Value::Text(cause)),
            LogicEvent::EntityDied { entity, killer } => {
                GameSignal::new(names::ENTITY_DIED, SignalSource::Horizon)
                    .with("entity", Value::Entity(entity))
                    .with("killer", Value::Entity(killer))
            }
            LogicEvent::ItemPickedUp { item, count } => {
                GameSignal::new(names::ITEM_PICKED_UP, SignalSource::Horizon)
                    .with("item", Value::Text(item))
                    .with("count", Value::Number(f64::from(count)))
            }
            LogicEvent::KeyPressed { key } => {
                GameSignal::new(names::KEY_PRESSED, SignalSource::Horizon)
                    .with("key", Value::Text(key))
            }
            LogicEvent::VarChanged { name } => {
                GameSignal::new(names::VAR_CHANGED, SignalSource::Graph)
                    .with("name", Value::Text(name))
            }
            LogicEvent::QuestUpdated { quest, stage } => {
                GameSignal::new(names::QUEST_UPDATED, SignalSource::Rpg)
                    .with("quest", Value::Text(quest))
                    .with("stage", Value::Text(stage))
            }
            LogicEvent::SequencerMarker { sequence, marker } => {
                GameSignal::new(names::SEQ_MARKER, SignalSource::Sequencer)
                    .with("sequence", Value::Text(sequence))
                    .with("marker", Value::Text(marker))
            }
            LogicEvent::PlayerRespawned => {
                GameSignal::new(names::PLAYER_RESPAWNED, SignalSource::Horizon)
            }
            LogicEvent::AnimNotify { actor, event_name } => {
                GameSignal::new(names::ANIM_NOTIFY, SignalSource::Sequencer)
                    .with("actor", Value::Entity(actor))
                    .with("event_name", Value::Text(event_name))
            }
            LogicEvent::HitboxHit {
                attacker,
                target,
                damage,
            } => GameSignal::new(names::HITBOX_HIT, SignalSource::Viewport)
                .with("attacker", Value::Entity(attacker))
                .with("target", Value::Entity(target))
                .with("damage", Value::Number(f64::from(damage))),
            LogicEvent::Custom { name, payload } => GameSignal {
                name,
                source: SignalSource::Graph,
                args: payload,
            },
        }
    }
}

/// Losslessly converts a canonical [`GameSignal`] into a [`LogicEvent`] for [`crate::GraphRuntime`].
///
/// Returns `None` only when `sig.name` is empty.
pub fn to_logic_event(sig: &GameSignal) -> Option<LogicEvent> {
    if sig.name.is_empty() {
        return None;
    }
    let ev = match sig.name.as_str() {
        names::START => LogicEvent::Start,
        names::ZONE_ENTER => LogicEvent::TriggerEnter {
            zone: sig.arg_str("zone"),
            entity: sig.arg_str("entity"),
        },
        names::ZONE_EXIT => LogicEvent::TriggerExit {
            zone: sig.arg_str("zone"),
            entity: sig.arg_str("entity"),
        },
        names::NPC_INTERACT => LogicEvent::NpcInteract {
            npc: sig.arg_str("npc"),
        },
        names::BLOCK_PLACED => LogicEvent::BlockPlaced {
            block: sig.arg_str("block"),
            pos: [
                sig.arg_i64("x").clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32,
                sig.arg_i64("y").clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32,
                sig.arg_i64("z").clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32,
            ],
        },
        names::BLOCK_BROKEN => LogicEvent::BlockBroken {
            block: sig.arg_str("block"),
            pos: [
                sig.arg_i64("x").clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32,
                sig.arg_i64("y").clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32,
                sig.arg_i64("z").clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32,
            ],
        },
        names::ENTITY_INTERACT => LogicEvent::EntityInteracted {
            entity: sig.arg_str("entity"),
            custom_name: sig.arg_str("custom_name"),
        },
        names::ITEM_USED => LogicEvent::ItemUsed {
            item: sig.arg_str("item"),
        },
        names::ENTITY_DAMAGED => LogicEvent::EntityDamaged {
            entity: sig.arg_str("entity"),
            amount: sig.arg_f64("amount") as f32,
            cause: sig.arg_str("cause"),
        },
        names::ENTITY_DIED => LogicEvent::EntityDied {
            entity: sig.arg_str("entity"),
            killer: sig.arg_str("killer"),
        },
        names::ITEM_PICKED_UP => LogicEvent::ItemPickedUp {
            item: sig.arg_str("item"),
            count: sig.arg_f64("count").max(0.0).round() as u32,
        },
        names::KEY_PRESSED => LogicEvent::KeyPressed {
            key: sig.arg_str("key"),
        },
        names::VAR_CHANGED => LogicEvent::VarChanged {
            name: sig.arg_str("name"),
        },
        names::QUEST_UPDATED => LogicEvent::QuestUpdated {
            quest: sig.arg_str("quest"),
            stage: sig.arg_str("stage"),
        },
        names::SEQ_MARKER => LogicEvent::SequencerMarker {
            sequence: sig.arg_str("sequence"),
            marker: sig.arg_str("marker"),
        },
        names::PLAYER_RESPAWNED => LogicEvent::PlayerRespawned,
        names::ANIM_NOTIFY => LogicEvent::AnimNotify {
            actor: sig.arg_str("actor"),
            event_name: sig.arg_str("event_name"),
        },
        names::HITBOX_HIT => LogicEvent::HitboxHit {
            attacker: sig.arg_str("attacker"),
            target: sig.arg_str("target"),
            damage: sig.arg_f64("damage") as f32,
        },
        _ => LogicEvent::Custom {
            name: sig.name.clone(),
            payload: sig.args.clone(),
        },
    };
    Some(ev)
}

/// Bounded in-memory event bus with ring-buffered diagnostic history and cascade guard.
#[derive(Clone, Debug, Default)]
pub struct SignalBus {
    queue: VecDeque<GameSignal>,
    /// Ring buffer of recently emitted signals (capped at [`Self::MAX_HISTORY`]).
    pub history: VecDeque<GameSignal>,
}

impl SignalBus {
    /// Maximum number of signals drained/processed in a single reactive cascade pass.
    pub const MAX_CASCADE: usize = 64;
    /// Maximum number of signals retained in [`Self::history`].
    pub const MAX_HISTORY: usize = 256;

    /// Creates an empty [`SignalBus`].
    pub fn new() -> Self {
        Self::default()
    }

    /// Enqueues `s` for dispatch and records it in [`Self::history`] (capped at 256).
    pub fn emit(&mut self, s: GameSignal) {
        if self.history.len() >= Self::MAX_HISTORY {
            self.history.pop_front();
        }
        self.history.push_back(s.clone());
        self.queue.push_back(s);
    }

    /// Drains pending signals up to [`Self::MAX_CASCADE`], dropping excess overflow from the
    /// queue to guarantee bounded per-tick work.
    pub fn drain(&mut self) -> Vec<GameSignal> {
        let count = self.queue.len().min(Self::MAX_CASCADE);
        let mut out = Vec::with_capacity(count);
        for _ in 0..count {
            if let Some(sig) = self.queue.pop_front() {
                out.push(sig);
            }
        }
        // Discard overflow beyond MAX_CASCADE so runaway emitters cannot stall subsequent ticks.
        self.queue.clear();
        out
    }

    /// Pops the next queued signal while `*steps < Self::MAX_CASCADE`.
    ///
    /// Intended for reactive dispatch loops where the handler may call [`Self::emit`] back onto
    /// the same bus. Once `*steps` reaches [`Self::MAX_CASCADE`], remaining queued signals are
    /// dropped and `None` is returned to break infinite cascades cleanly.
    pub fn pop_capped(&mut self, steps: &mut usize) -> Option<GameSignal> {
        if *steps >= Self::MAX_CASCADE {
            self.queue.clear();
            return None;
        }
        let next = self.queue.pop_front()?;
        *steps += 1;
        Some(next)
    }

    /// Runs a pure reactive cascade closure until the queue empties or [`Self::MAX_CASCADE`]
    /// signals have been processed, returning the number of processed signals.
    pub fn drain_cascade(&mut self, mut handler: impl FnMut(GameSignal) -> Vec<GameSignal>) -> usize {
        let mut processed = 0usize;
        while let Some(sig) = self.pop_capped(&mut processed) {
            for spawned in handler(sig) {
                self.emit(spawned);
            }
        }
        processed
    }

    /// Number of currently queued (undrained) signals.
    pub fn len(&self) -> usize {
        self.queue.len()
    }

    /// Returns `true` when no undrained signals are pending.
    pub fn is_empty(&self) -> bool {
        self.queue.is_empty()
    }

    /// Clears both the pending queue and diagnostic history.
    pub fn clear(&mut self) {
        self.queue.clear();
        self.history.clear();
    }
}
