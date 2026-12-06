//! In-process Horizon `mod_api::Hooks` bridge for MC Rust Studio V4.
//!
//! Captures real Minecraft 26.3 server/client events (`break_block`, `entity_place`,
//! `entity_interact`) from the authoritative `horizon-client` integrated server and queues
//! them lock-safely for the main Studio render loop to dispatch into `studio-logic`
//! (`GraphRuntime`), `studio-scripting` (Rhai), and `studio-gameplay` (`BehaviorRegistry`).
//!
//! Zero WASM runtime required; strictly read-only capture inside hooks so singleplayer
//! `Game::held_out` invariants are never violated.

use mod_api::{
    BreakBlockEvent, EntityInteractEvent, EntityPlaceEvent, Flow, Hand, Hooks, HostSide,
    InteractionResult, ServerHost,
};
use std::sync::{Arc, Mutex};
use studio_logic::LogicEvent;

/// Thread-safe queue bridging Horizon's `"Server thread"` hooks to the Studio render thread.
pub type StudioEventQueue = Arc<Mutex<Vec<LogicEvent>>>;

/// Creates an empty shared event queue.
pub fn new_event_queue() -> StudioEventQueue {
    Arc::new(Mutex::new(Vec::new()))
}

/// Drains all pending real-Minecraft events accumulated since the last Studio frame.
pub fn drain_events(queue: &StudioEventQueue) -> Vec<LogicEvent> {
    let mut guard = queue
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    std::mem::take(&mut *guard)
}

/// In-process `mod_api::Hooks` listener registered under mod id `"mc_rust_studio"`.
pub struct StudioHooks {
    events: StudioEventQueue,
}

impl StudioHooks {
    pub fn new(events: StudioEventQueue) -> Self {
        Self { events }
    }

    fn push(&self, event: LogicEvent) {
        let mut guard = self
            .events
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        // Bound queue growth if the UI is paused or suspended.
        if guard.len() < 512 {
            guard.push(event);
        }
    }
}

#[mod_api::__subscriptions]
impl Hooks for StudioHooks {
    fn break_block(&self, _host: &mut dyn ServerHost, event: &mut BreakBlockEvent<'_>) -> Flow {
        let block = mod_api::__private::block_key_id(event.state.block())
            .unwrap_or("minecraft:air")
            .to_owned();
        self.push(LogicEvent::BlockBroken {
            block,
            pos: event.pos,
        });
        Flow::Continue
    }

    fn entity_place(&self, _host: &mut dyn ServerHost, event: &mut EntityPlaceEvent) -> Flow {
        let block = mod_api::__private::block_key_id(event.state.block())
            .unwrap_or("minecraft:air")
            .to_owned();
        let pos = [event.pos.x, event.pos.y, event.pos.z];
        self.push(LogicEvent::BlockPlaced { block, pos });
        Flow::Continue
    }

    fn entity_interact(
        &self,
        host: HostSide<'_>,
        event: &mut EntityInteractEvent<'_>,
    ) -> Option<InteractionResult> {
        // Fire once per right-click (Server side + Main hand) to avoid duplicate events.
        if matches!(host, HostSide::Server(_)) && event.hand == Hand::Main {
            self.push(LogicEvent::EntityInteracted {
                entity: event.kind.to_owned(),
                custom_name: String::new(),
            });
        }
        None
    }
}
